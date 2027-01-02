//! Jellyfin & Emby dual HTTP adapter with strict TLS, single-fire 401/403
//! session expiry coordination, typed JSON parsers, and playback session reporting.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use peek_domain::{
    AuthenticatedServer, DiscoveredServer, MediaChapter, MediaItem, MediaItemKind, MediaItemSource,
    MediaLibraryError, MediaLibraryKindFilter, MediaLibraryQuery, MediaLibraryStatusFilter,
    MediaPage, MediaPerson, MediaSourceInfo, MediaStream, PlaybackBitrate, PlaybackPlan,
    PlaybackSettings, ServerKind,
};
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION};
use reqwest::{Client, StatusCode};
use serde_json::{json, Value};
use tokio::sync::broadcast;
use url::Url;

mod playback;

pub const CLIENT_NAME: &str = "PEeK";
pub const DEVICE_NAME: &str = "Windows";
pub const CLIENT_VERSION: &str = "0.2.0";

const TICKS_PER_MS: i64 = 10_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPlaybackPlan {
    pub plan: PlaybackPlan,
    pub source: &'static str,
}

/// Quick Connect authorization state returned by Jellyfin `/QuickConnect/*`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickConnectState {
    pub secret: String,
    pub code: String,
    pub authenticated: bool,
}

/// Ensures concurrent 401/403 responses trigger exactly one logout event.
#[derive(Clone)]
pub struct SessionExpiryCoordinator {
    triggered: Arc<AtomicBool>,
    tx: broadcast::Sender<()>,
}

impl Default for SessionExpiryCoordinator {
    fn default() -> Self {
        let (tx, _) = broadcast::channel(4);
        Self {
            triggered: Arc::new(AtomicBool::new(false)),
            tx,
        }
    }
}

impl SessionExpiryCoordinator {
    pub fn subscribe(&self) -> broadcast::Receiver<()> {
        self.tx.subscribe()
    }

    pub fn notify_expired(&self) -> bool {
        if self
            .triggered
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            let _ = self.tx.send(());
            true
        } else {
            false
        }
    }

    pub fn reset(&self) {
        self.triggered.store(false, Ordering::SeqCst);
    }
}

#[derive(Clone)]
pub struct EmbyClient {
    http: Client,
    expiry: SessionExpiryCoordinator,
}

impl EmbyClient {
    pub fn new(expiry: SessionExpiryCoordinator) -> Result<Self, MediaLibraryError> {
        // Strict TLS: never disable certificate verification globally.
        let http = Client::builder()
            .timeout(Duration::from_secs(20))
            .connect_timeout(Duration::from_secs(8))
            .build()
            .map_err(|e| MediaLibraryError::Network(e.to_string()))?;
        Ok(Self { http, expiry })
    }

    pub fn expiry(&self) -> &SessionExpiryCoordinator {
        &self.expiry
    }

    /// Probes `{base}/System/Info/Public` then `{base}/emby/System/Info/Public`.
    pub async fn discover_server(&self, raw_url: &str) -> Result<DiscoveredServer, MediaLibraryError> {
        let normalized = normalize_base_url(raw_url)?;
        let candidates = [
            normalized.clone(),
            append_path(&normalized, "emby")?,
        ];

        let mut last_err = None;
        for candidate in candidates {
            let probe_url = append_path(&candidate, "System/Info/Public")?;
            match self.http.get(probe_url).send().await {
                Ok(resp) if resp.status().is_success() => {
                    let body: Value = resp
                        .json()
                        .await
                        .map_err(|e| MediaLibraryError::Parse(e.to_string()))?;
                    let server_name = read_str(&body, "ServerName").unwrap_or_default();
                    let product_name = read_str(&body, "ProductName")
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    let is_emby = product_name.contains("emby")
                        || candidate.path().to_ascii_lowercase().contains("/emby");
                    let kind = if is_emby {
                        ServerKind::Emby
                    } else {
                        ServerKind::Jellyfin
                    };
                    return Ok(DiscoveredServer {
                        kind,
                        name: server_name,
                        version: read_str(&body, "Version").unwrap_or_default(),
                        server_id: read_str(&body, "Id").unwrap_or_default(),
                        api_base_uri: candidate,
                    });
                }
                Ok(resp) => {
                    last_err = Some(MediaLibraryError::Http {
                        status: resp.status().as_u16(),
                        message: format!("probe failed at {candidate}"),
                    });
                }
                Err(e) => {
                    last_err = Some(MediaLibraryError::Network(e.to_string()));
                }
            }
        }
        Err(last_err.unwrap_or_else(|| MediaLibraryError::Network("server unreachable".into())))
    }

    /// Authenticates via `{apiBase}/Users/AuthenticateByName`.
    /// Note: 401 from login never triggers `SessionExpiryCoordinator`.
    pub async fn authenticate(
        &self,
        server: &DiscoveredServer,
        username: &str,
        password: &str,
        device_id: &str,
    ) -> Result<AuthenticatedServer, MediaLibraryError> {
        let url = append_path(&server.api_base_uri, "Users/AuthenticateByName")?;
        let auth_val = authorization_header(server.kind, device_id, None);
        let resp = self
            .http
            .post(url)
            .header(AUTHORIZATION, auth_val.clone())
            .header("X-Emby-Authorization", auth_val)
            .json(&json!({ "Username": username, "Pw": password }))
            .send()
            .await
            .map_err(|e| MediaLibraryError::Network(e.to_string()))?;

        if !resp.status().is_success() {
            return Err(MediaLibraryError::Http {
                status: resp.status().as_u16(),
                message: "authentication failed".into(),
            });
        }
        let body: Value = resp
            .json()
            .await
            .map_err(|e| MediaLibraryError::Parse(e.to_string()))?;
        let user = body.get("User");
        let user_id = user
            .and_then(|u| read_str(u, "Id"))
            .ok_or_else(|| MediaLibraryError::Parse("missing User.Id".into()))?;
        let user_name = user
            .and_then(|u| read_str(u, "Name"))
            .unwrap_or_else(|| username.to_string());
        let access_token = read_str(&body, "AccessToken")
            .ok_or_else(|| MediaLibraryError::Parse("missing AccessToken".into()))?;

        self.expiry.reset();
        Ok(AuthenticatedServer {
            server: server.clone(),
            user_id,
            user_name,
            device_id: device_id.to_string(),
            access_token,
        })
    }

    /// Starts Jellyfin Quick Connect (`POST /QuickConnect/Initiate`).
    pub async fn initiate_quick_connect(
        &self,
        server: &DiscoveredServer,
        device_id: &str,
    ) -> Result<QuickConnectState, MediaLibraryError> {
        let url = append_path(&server.api_base_uri, "QuickConnect/Initiate")?;
        let auth_val = authorization_header(server.kind, device_id, None);
        let resp = self
            .http
            .post(url)
            .header(AUTHORIZATION, auth_val.clone())
            .header("X-Emby-Authorization", auth_val)
            .send()
            .await
            .map_err(|e| MediaLibraryError::Network(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(MediaLibraryError::Http {
                status: resp.status().as_u16(),
                message: "quick connect unavailable".into(),
            });
        }
        let body: Value = resp
            .json()
            .await
            .map_err(|e| MediaLibraryError::Parse(e.to_string()))?;
        let secret = read_str(&body, "Secret")
            .ok_or_else(|| MediaLibraryError::Parse("missing Secret".into()))?;
        let code = read_str(&body, "Code")
            .ok_or_else(|| MediaLibraryError::Parse("missing Code".into()))?;
        let authenticated = body
            .get("Authenticated")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        Ok(QuickConnectState {
            secret,
            code,
            authenticated,
        })
    }

    /// Polls Jellyfin Quick Connect (`GET /QuickConnect/Connect?secret=...`).
    pub async fn poll_quick_connect(
        &self,
        server: &DiscoveredServer,
        secret: &str,
        device_id: &str,
    ) -> Result<QuickConnectState, MediaLibraryError> {
        let url = append_path(&server.api_base_uri, "QuickConnect/Connect")?;
        let auth_val = authorization_header(server.kind, device_id, None);
        let resp = self
            .http
            .get(url)
            .header(AUTHORIZATION, auth_val.clone())
            .header("X-Emby-Authorization", auth_val)
            .query(&[("secret", secret)])
            .send()
            .await
            .map_err(|e| MediaLibraryError::Network(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(MediaLibraryError::Http {
                status: resp.status().as_u16(),
                message: "quick connect poll failed".into(),
            });
        }
        let body: Value = resp
            .json()
            .await
            .map_err(|e| MediaLibraryError::Parse(e.to_string()))?;
        Ok(QuickConnectState {
            secret: read_str(&body, "Secret").unwrap_or_else(|| secret.to_string()),
            code: read_str(&body, "Code").unwrap_or_default(),
            authenticated: body
                .get("Authenticated")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        })
    }

    /// Exchanges an authorized Quick Connect secret for an authenticated session.
    pub async fn authenticate_quick_connect(
        &self,
        server: &DiscoveredServer,
        secret: &str,
        device_id: &str,
    ) -> Result<AuthenticatedServer, MediaLibraryError> {
        let url = append_path(&server.api_base_uri, "Users/AuthenticateWithQuickConnect")?;
        let auth_val = authorization_header(server.kind, device_id, None);
        let resp = self
            .http
            .post(url)
            .header(AUTHORIZATION, auth_val.clone())
            .header("X-Emby-Authorization", auth_val)
            .json(&json!({ "Secret": secret }))
            .send()
            .await
            .map_err(|e| MediaLibraryError::Network(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(MediaLibraryError::Http {
                status: resp.status().as_u16(),
                message: "quick connect auth failed".into(),
            });
        }
        let body: Value = resp
            .json()
            .await
            .map_err(|e| MediaLibraryError::Parse(e.to_string()))?;
        let user = body.get("User");
        let user_id = user
            .and_then(|u| read_str(u, "Id"))
            .ok_or_else(|| MediaLibraryError::Parse("missing User.Id".into()))?;
        let user_name = user
            .and_then(|u| read_str(u, "Name"))
            .unwrap_or_else(|| "User".into());
        let access_token = read_str(&body, "AccessToken")
            .ok_or_else(|| MediaLibraryError::Parse("missing AccessToken".into()))?;
        self.expiry.reset();
        Ok(AuthenticatedServer {
            server: server.clone(),
            user_id,
            user_name,
            device_id: device_id.to_string(),
            access_token,
        })
    }

    /// Fetches similar items for the Detail page (`GET /Items/{id}/Similar`).
    pub async fn fetch_similar_items(
        &self,
        session: &AuthenticatedServer,
        item_id: &str,
        limit: usize,
    ) -> Result<Vec<MediaItem>, MediaLibraryError> {
        let path = format!("Items/{item_id}/Similar");
        let limit_s = limit.to_string();
        let body = self
            .get_json(
                session,
                &path,
                &[
                    ("UserId", &session.user_id),
                    ("Limit", &limit_s),
                    ("Fields", "Overview,CommunityRating,PrimaryImageAspectRatio,MediaSources,Path"),
                ],
            )
            .await?;
        let items = body
            .get("Items")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| parse_media_item(session, v))
                    .collect()
            })
            .unwrap_or_default();
        Ok(items)
    }

    pub async fn fetch_views(
        &self,
        session: &AuthenticatedServer,
    ) -> Result<Vec<MediaItem>, MediaLibraryError> {
        let path = format!("Users/{}/Views", session.user_id);
        let body = self.get_json(session, &path, &[]).await?;
        Ok(parse_items_array(session, body.get("Items")))
    }

    /// Sample playable videos across all visible libraries, or refresh the
    /// current day's saved IDs with live permissions and user data.
    pub async fn fetch_recommendations(
        &self,
        session: &AuthenticatedServer,
        ids: &[String],
    ) -> Result<Vec<MediaItem>, MediaLibraryError> {
        let path = format!("Users/{}/Items", session.user_id);
        let joined = ids.join(",");
        let mut params = vec![
            ("Recursive", "true"),
            ("IncludeItemTypes", "Movie,Episode,Video"),
            ("MediaTypes", "Video"),
            ("Filters", "IsNotFolder"),
            ("Fields", "Overview,ProductionYear,RunTimeTicks,UserData,SeriesName,MediaSources,Path"),
            ("EnableUserData", "true"),
            ("EnableTotalRecordCount", "false"),
            ("Limit", "30"),
        ];
        if ids.is_empty() {
            params.push(("SortBy", "Random"));
        } else {
            params.push(("Ids", joined.as_str()));
        }
        let body = self.get_json(session, &path, &params).await?;
        Ok(parse_items_array(session, body.get("Items")))
    }

    pub async fn fetch_latest_movies(
        &self,
        session: &AuthenticatedServer,
        parent_id: &str,
        limit: usize,
    ) -> Result<Vec<MediaItem>, MediaLibraryError> {
        let path = format!("Users/{}/Items/Latest", session.user_id);
        let limit_s = limit.to_string();
        let params = [
            ("ParentId", parent_id),
            ("IncludeItemTypes", "Movie"),
            ("Limit", limit_s.as_str()),
            ("Fields", "Overview,PrimaryImageAspectRatio,Genres,ProviderIds,MediaSources,Path"),
        ];
        let body = self.get_json(session, &path, &params).await?;
        let arr = body.as_array().or_else(|| body.get("Items").and_then(Value::as_array));
        Ok(arr
            .map(|items| {
                items
                    .iter()
                    .filter_map(|v| parse_media_item(session, v))
                    .collect()
            })
            .unwrap_or_default())
    }

    pub async fn fetch_items(
        &self,
        session: &AuthenticatedServer,
        query: &MediaLibraryQuery,
    ) -> Result<MediaPage<MediaItem>, MediaLibraryError> {
        let path = format!("Users/{}/Items", session.user_id);
        let (sort_by, sort_order) = query.sort.query_params();
        let start = query.start_index.to_string();
        let limit = query.limit.max(1).to_string();
        let mut params: Vec<(&str, String)> = vec![
            ("Recursive", "true".into()),
            ("SortBy", sort_by.into()),
            ("SortOrder", sort_order.into()),
            ("StartIndex", start),
            ("Limit", limit),
            ("Fields", "Overview,Genres,ProviderIds,MediaSources,DateCreated,Path".into()),
        ];
        let include = match query.kind_filter {
            MediaLibraryKindFilter::All => "Movie,Series",
            MediaLibraryKindFilter::Movie => "Movie",
            MediaLibraryKindFilter::Series => "Series",
        };
        params.push(("IncludeItemTypes", include.into()));
        if let Some(pid) = &query.parent_id {
            params.push(("ParentId", pid.clone()));
        }
        if let Some(term) = &query.search_term {
            if !term.trim().is_empty() {
                params.push(("SearchTerm", term.trim().into()));
            }
        }
        if let Some(y) = query.year {
            params.push(("Years", y.to_string()));
        }
        let filter = match query.status_filter {
            MediaLibraryStatusFilter::All => None,
            MediaLibraryStatusFilter::Unplayed => Some("IsUnplayed"),
            MediaLibraryStatusFilter::Played => Some("IsPlayed"),
            MediaLibraryStatusFilter::Resumable => Some("IsResumable"),
            MediaLibraryStatusFilter::Favorite => Some("IsFavorite"),
        };
        if let Some(f) = filter {
            params.push(("Filters", f.into()));
        }

        let refs: Vec<(&str, &str)> = params.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let body = self.get_json(session, &path, &refs).await?;
        let items = parse_items_array(session, body.get("Items"));
        let total_count = body
            .get("TotalRecordCount")
            .and_then(Value::as_u64)
            .map(|n| n as usize)
            .unwrap_or(items.len());
        Ok(MediaPage {
            items,
            total_count,
            start_index: query.start_index,
        })
    }

    pub async fn fetch_favorites(
        &self,
        session: &AuthenticatedServer,
        start_index: usize,
        limit: usize,
    ) -> Result<MediaPage<MediaItem>, MediaLibraryError> {
        let query = MediaLibraryQuery {
            status_filter: MediaLibraryStatusFilter::Favorite,
            start_index,
            limit,
            ..Default::default()
        };
        self.fetch_items(session, &query).await
    }

    pub async fn fetch_resumable(
        &self,
        session: &AuthenticatedServer,
        limit: usize,
    ) -> Result<Vec<MediaItem>, MediaLibraryError> {
        let path = format!("Users/{}/Items/Resume", session.user_id);
        let limit_s = limit.max(1).to_string();
        let body = self
            .get_json(
                session,
                &path,
                &[
                    ("Limit", limit_s.as_str()),
                    ("MediaTypes", "Video"),
                    ("Fields", "Overview,Genres,ProviderIds,MediaSources,Path"),
                ],
            )
            .await?;
        Ok(parse_items_array(session, body.get("Items")))
    }

    pub async fn fetch_item_detail(
        &self,
        session: &AuthenticatedServer,
        item_id: &str,
    ) -> Result<MediaItem, MediaLibraryError> {
        let path = format!("Users/{}/Items/{}", session.user_id, item_id);
        let body = self.get_json(session, &path, &[]).await?;
        parse_media_item(session, &body)
            .ok_or_else(|| MediaLibraryError::Parse("invalid item detail payload".into()))
    }

    pub async fn fetch_seasons(
        &self,
        session: &AuthenticatedServer,
        series_id: &str,
    ) -> Result<Vec<MediaItem>, MediaLibraryError> {
        let path = format!("Shows/{series_id}/Seasons");
        let body = self
            .get_json(session, &path, &[("UserId", session.user_id.as_str())])
            .await?;
        Ok(parse_items_array(session, body.get("Items")))
    }

    pub async fn fetch_episodes(
        &self,
        session: &AuthenticatedServer,
        series_id: &str,
        season_id: Option<&str>,
    ) -> Result<Vec<MediaItem>, MediaLibraryError> {
        let path = format!("Shows/{series_id}/Episodes");
        let mut params = vec![
            ("UserId", session.user_id.as_str()),
            ("Fields", "Overview,MediaSources,Path"),
        ];
        if let Some(sid) = season_id {
            params.push(("SeasonId", sid));
        }
        let body = self.get_json(session, &path, &params).await?;
        Ok(parse_items_array(session, body.get("Items")))
    }

    pub async fn fetch_actors(
        &self,
        session: &AuthenticatedServer,
        start_index: usize,
        limit: usize,
    ) -> Result<MediaPage<MediaItem>, MediaLibraryError> {
        let path = format!("Users/{}/Items", session.user_id);
        let start = start_index.to_string();
        let limit_s = limit.max(1).to_string();
        let body = self
            .get_json(
                session,
                &path,
                &[
                    ("Recursive", "true"),
                    ("IncludeItemTypes", "Person"),
                    ("PersonTypes", "Actor"),
                    ("SortBy", "SortName"),
                    ("SortOrder", "Ascending"),
                    ("StartIndex", start.as_str()),
                    ("Limit", limit_s.as_str()),
                ],
            )
            .await?;
        let items = parse_items_array(session, body.get("Items"));
        let total_count = body
            .get("TotalRecordCount")
            .and_then(Value::as_u64)
            .map(|n| n as usize)
            .unwrap_or(items.len());
        Ok(MediaPage {
            items,
            total_count,
            start_index,
        })
    }

    pub async fn fetch_person_works(
        &self,
        session: &AuthenticatedServer,
        person_id: &str,
        limit: usize,
    ) -> Result<Vec<MediaItem>, MediaLibraryError> {
        let path = format!("Users/{}/Items", session.user_id);
        let limit_s = limit.max(1).to_string();
        let body = self
            .get_json(
                session,
                &path,
                &[
                    ("Recursive", "true"),
                    ("IncludeItemTypes", "Movie,Series"),
                    ("PersonIds", person_id),
                    ("SortBy", "PremiereDate"),
                    ("SortOrder", "Descending"),
                    ("Limit", limit_s.as_str()),
                    ("Fields", "Overview,PrimaryImageAspectRatio,Genres,ProviderIds,MediaSources,Path"),
                ],
            )
            .await?;
        Ok(parse_items_array(session, body.get("Items")))
    }

    /// Downloads authenticated image bytes (token passed strictly via headers, never in URL).
    pub async fn fetch_image_bytes(
        &self,
        session: &AuthenticatedServer,
        image_url: &Url,
    ) -> Result<Vec<u8>, MediaLibraryError> {
        let resp = self
            .http
            .get(image_url.clone())
            .headers(authenticated_headers(session)?)
            .send()
            .await
            .map_err(|e| MediaLibraryError::Network(e.to_string()))?;
        self.check_status(resp.status())?;
        resp.bytes()
            .await
            .map(|b| b.to_vec())
            .map_err(|e| MediaLibraryError::Network(e.to_string()))
    }

    pub async fn set_favorite(
        &self,
        session: &AuthenticatedServer,
        item_id: &str,
        favorite: bool,
    ) -> Result<(), MediaLibraryError> {
        let path = format!("Users/{}/FavoriteItems/{}", session.user_id, item_id);
        let url = append_path(&session.server.api_base_uri, &path)?;
        let req = if favorite {
            self.http.post(url)
        } else {
            self.http.delete(url)
        };
        let resp = req
            .headers(authenticated_headers(session)?)
            .send()
            .await
            .map_err(|e| MediaLibraryError::Network(e.to_string()))?;
        self.check_status(resp.status())?;
        Ok(())
    }

    pub async fn set_played(
        &self,
        session: &AuthenticatedServer,
        item_id: &str,
        played: bool,
    ) -> Result<(), MediaLibraryError> {
        let path = format!("Users/{}/PlayedItems/{}", session.user_id, item_id);
        let url = append_path(&session.server.api_base_uri, &path)?;
        let req = if played {
            self.http.post(url)
        } else {
            self.http.delete(url)
        };
        let resp = req
            .headers(authenticated_headers(session)?)
            .send()
            .await
            .map_err(|e| MediaLibraryError::Network(e.to_string()))?;
        self.check_status(resp.status())?;
        Ok(())
    }

    pub async fn resolve_playback_plan(
        &self,
        session: &AuthenticatedServer,
        item_id: &str,
        start_position_ms: u64,
        settings: &PlaybackSettings,
    ) -> Result<PlaybackPlan, MediaLibraryError> {
        self.resolve_playback_plan_for_source(session, item_id, None, start_position_ms, settings)
            .await
    }

    pub async fn resolve_playback_plan_for_source(
        &self,
        session: &AuthenticatedServer,
        item_id: &str,
        preferred_source_id: Option<&str>,
        start_position_ms: u64,
        settings: &PlaybackSettings,
    ) -> Result<PlaybackPlan, MediaLibraryError> {
        playback::resolve_plan(self, session, item_id, preferred_source_id, start_position_ms, settings, false)
            .await
            .map(|resolved| resolved.plan)
    }

    pub async fn resolve_playback_plan_for_item(
        &self,
        session: &AuthenticatedServer,
        item: &MediaItem,
        preferred_source_id: Option<&str>,
        start_position_ms: u64,
        settings: &PlaybackSettings,
    ) -> Result<PlaybackPlan, MediaLibraryError> {
        self.resolve_playback_plan_for_item_detailed(
            session,
            item,
            preferred_source_id,
            start_position_ms,
            settings,
        )
        .await
        .map(|resolved| resolved.plan)
    }

    pub async fn resolve_playback_plan_for_item_detailed(
        &self,
        session: &AuthenticatedServer,
        item: &MediaItem,
        preferred_source_id: Option<&str>,
        start_position_ms: u64,
        settings: &PlaybackSettings,
    ) -> Result<ResolvedPlaybackPlan, MediaLibraryError> {
        if let Some(plan) = playback::try_direct_http_plan(
            item,
            preferred_source_id,
            start_position_ms,
            settings,
        ) {
            return Ok(ResolvedPlaybackPlan {
                plan,
                source: "cached_http_direct",
            });
        }
        let is_strm = playback::is_strm_source(item, preferred_source_id);
        let needs_detail_refresh = item.media_sources.is_empty()
            || item.media_sources.iter().all(|s| s.protocol.is_none());
        if settings.max_streaming_bitrate == PlaybackBitrate::Original
            && is_strm
            && needs_detail_refresh
        {
            match self.fetch_item_detail(session, &item.id).await {
                Ok(detail) => {
                    if let Some(plan) = playback::try_direct_http_plan(
                        &detail,
                        preferred_source_id,
                        start_position_ms,
                        settings,
                    ) {
                        return Ok(ResolvedPlaybackPlan {
                            plan,
                            source: "detail_http_direct",
                        });
                    }
                }
                Err(MediaLibraryError::Unauthorized) => return Err(MediaLibraryError::Unauthorized),
                Err(_) => {}
            }
        }
        playback::resolve_plan(
            self,
            session,
            &item.id,
            preferred_source_id,
            start_position_ms,
            settings,
            is_strm,
        )
        .await
    }

    pub async fn report_playback(
        &self,
        session: &AuthenticatedServer,
        event: &str, // "Sessions/Playing", "Sessions/Playing/Progress", "Sessions/Playing/Stopped"
        plan: &PlaybackPlan,
        position_ms: u64,
        paused: bool,
    ) -> Result<(), MediaLibraryError> {
        let url = append_path(&session.server.api_base_uri, event)?;
        let resp = self
            .http
            .post(url)
            .headers(authenticated_headers(session)?)
            .json(&json!({
                "ItemId": plan.item_id,
                "MediaSourceId": plan.media_source_id,
                "PlaySessionId": plan.play_session_id,
                "PositionTicks": (position_ms as i64) * TICKS_PER_MS,
                "IsPaused": paused,
            }))
            .send()
            .await
            .map_err(|e| MediaLibraryError::Network(e.to_string()))?;
        self.check_status(resp.status())?;
        Ok(())
    }

    async fn get_json(
        &self,
        session: &AuthenticatedServer,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<Value, MediaLibraryError> {
        let url = append_path(&session.server.api_base_uri, path)?;
        let resp = self
            .http
            .get(url)
            .headers(authenticated_headers(session)?)
            .query(query)
            .send()
            .await
            .map_err(|e| MediaLibraryError::Network(e.to_string()))?;
        self.check_status(resp.status())?;
        resp.json()
            .await
            .map_err(|e| MediaLibraryError::Parse(e.to_string()))
    }

    fn check_status(&self, status: StatusCode) -> Result<(), MediaLibraryError> {
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            self.expiry.notify_expired();
            return Err(MediaLibraryError::Unauthorized);
        }
        if status == StatusCode::NOT_FOUND {
            return Err(MediaLibraryError::NotFound(status.to_string()));
        }
        if !status.is_success() {
            return Err(MediaLibraryError::Http {
                status: status.as_u16(),
                message: status.canonical_reason().unwrap_or("error").to_string(),
            });
        }
        Ok(())
    }
}

pub fn authorization_header(kind: ServerKind, device_id: &str, token: Option<&str>) -> String {
    let mut s = format!(
        "{} Client=\"{CLIENT_NAME}\", Device=\"{DEVICE_NAME}\", DeviceId=\"{device_id}\", Version=\"{CLIENT_VERSION}\"",
        kind.auth_scheme()
    );
    if let Some(t) = token {
        if !t.is_empty() {
            s.push_str(&format!(", Token=\"{t}\""));
        }
    }
    s
}

pub fn authenticated_headers(session: &AuthenticatedServer) -> Result<HeaderMap, MediaLibraryError> {
    let mut map = HeaderMap::new();
    let auth = authorization_header(
        session.server.kind,
        &session.device_id,
        Some(&session.access_token),
    );
    let to_hdr = |v: &str| {
        HeaderValue::from_str(v).map_err(|e| MediaLibraryError::Parse(e.to_string()))
    };
    map.insert(AUTHORIZATION, to_hdr(&auth)?);
    map.insert("X-Emby-Token", to_hdr(&session.access_token)?);
    map.insert("X-MediaBrowser-Token", to_hdr(&session.access_token)?);
    Ok(map)
}

fn normalize_base_url(raw: &str) -> Result<Url, MediaLibraryError> {
    let trimmed = raw.trim().trim_end_matches('/');
    let with_scheme = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };
    Url::parse(&with_scheme).map_err(|e| MediaLibraryError::Parse(e.to_string()))
}

fn append_path(base: &Url, path: &str) -> Result<Url, MediaLibraryError> {
    let mut u = base.clone();
    {
        let mut segs = u
            .path_segments_mut()
            .map_err(|_| MediaLibraryError::Parse("base URL cannot be extended".into()))?;
        segs.pop_if_empty();
        for seg in path.split('/').filter(|s| !s.is_empty()) {
            segs.push(seg);
        }
    }
    Ok(u)
}

fn read_str(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn parse_items_array(session: &AuthenticatedServer, val: Option<&Value>) -> Vec<MediaItem> {
    val.and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| parse_media_item(session, v))
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_media_item(session: &AuthenticatedServer, v: &Value) -> Option<MediaItem> {
    let id = read_str(v, "Id")?;
    let name = read_str(v, "Name").unwrap_or_default();
    let kind = match read_str(v, "Type").as_deref() {
        Some("Movie") => MediaItemKind::Movie,
        Some("Series") => MediaItemKind::Series,
        Some("Season") => MediaItemKind::Season,
        Some("Episode") => MediaItemKind::Episode,
        Some("Audio") => MediaItemKind::Audio,
        Some("Person") => MediaItemKind::Person,
        Some("Folder") | Some("CollectionFolder") | Some("UserView") => MediaItemKind::Folder,
        _ => MediaItemKind::Video,
    };

    let image_tag = v
        .get("ImageTags")
        .and_then(|m| m.get("Primary"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let image_uri = image_tag.as_ref().and_then(|tag| {
        let mut u = append_path(&session.server.api_base_uri, &format!("Items/{id}/Images/Primary")).ok()?;
        u.query_pairs_mut().append_pair("tag", tag).append_pair("maxWidth", "440");
        Some(u)
    });
    let backdrop_uri = v
        .get("BackdropImageTags")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(Value::as_str)
        .and_then(|tag| {
            let mut u = append_path(&session.server.api_base_uri, &format!("Items/{id}/Images/Backdrop/0")).ok()?;
            u.query_pairs_mut().append_pair("tag", tag).append_pair("maxWidth", "960");
            Some(u)
        });

    let user_data = v.get("UserData");
    let played = user_data
        .and_then(|u| u.get("Played"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let favorite = user_data
        .and_then(|u| u.get("IsFavorite"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let resume_position_ms = user_data
        .and_then(|u| u.get("PlaybackPositionTicks"))
        .and_then(Value::as_i64)
        .map(|t| (t / TICKS_PER_MS).max(0) as u64)
        .unwrap_or(0);

    let chapters = v
        .get("Chapters")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|c| MediaChapter {
                    name: read_str(c, "Name").unwrap_or_default(),
                    start_position_ms: c
                        .get("StartPositionTicks")
                        .and_then(Value::as_i64)
                        .map(|t| (t / TICKS_PER_MS).max(0) as u64)
                        .unwrap_or(0),
                })
                .collect()
        })
        .unwrap_or_default();

    let people = v
        .get("People")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|p| {
                    let pid = read_str(p, "Id")?;
                    let tag = read_str(p, "PrimaryImageTag");
                    let p_uri = tag.and_then(|t| {
                        let mut u = append_path(&session.server.api_base_uri, &format!("Items/{pid}/Images/Primary")).ok()?;
                        u.query_pairs_mut().append_pair("tag", &t).append_pair("maxWidth", "280");
                        Some(u)
                    });
                    Some(MediaPerson {
                        id: pid,
                        name: read_str(p, "Name").unwrap_or_default(),
                        kind: read_str(p, "Type").unwrap_or_default(),
                        role: read_str(p, "Role"),
                        image_uri: p_uri,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let media_sources = v
        .get("MediaSources")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().map(parse_media_source).collect())
        .unwrap_or_default();

    let provider_ids = v
        .get("ProviderIds")
        .and_then(Value::as_object)
        .map(|obj| {
            obj.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
        .unwrap_or_default();

    Some(MediaItem {
        id,
        name,
        kind,
        overview: read_str(v, "Overview"),
        production_year: v.get("ProductionYear").and_then(Value::as_i64).map(|n| n as i32),
        run_time_ms: v
            .get("RunTimeTicks")
            .and_then(Value::as_i64)
            .map(|t| (t / TICKS_PER_MS).max(0) as u64),
        image_tag,
        image_uri,
        backdrop_uri,
        chapters,
        people,
        genres: v
            .get("Genres")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default(),
        tags: v
            .get("Tags")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default(),
        community_rating: v.get("CommunityRating").and_then(Value::as_f64),
        official_rating: read_str(v, "OfficialRating"),
        tagline: v
            .get("Taglines")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(Value::as_str)
            .map(str::to_string),
        series_name: read_str(v, "SeriesName"),
        index_number: v.get("IndexNumber").and_then(Value::as_i64).map(|n| n as i32),
        parent_index_number: v
            .get("ParentIndexNumber")
            .and_then(Value::as_i64)
            .map(|n| n as i32),
        parent_id: read_str(v, "ParentId"),
        series_id: read_str(v, "SeriesId"),
        collection_type: read_str(v, "CollectionType"),
        source: MediaItemSource::Remote,
        source_path: read_str(v, "Path"),
        file_size: v.get("Size").and_then(Value::as_u64),
        date_modified: read_str(v, "DateCreated"),
        played,
        favorite,
        resume_position_ms,
        provider_ids,
        video_codec: None,
        container: read_str(v, "Container"),
        width: v.get("Width").and_then(Value::as_i64).map(|n| n as i32),
        height: v.get("Height").and_then(Value::as_i64).map(|n| n as i32),
        bitrate: v.get("Bitrate").and_then(Value::as_u64),
        media_sources,
    })
}

fn parse_media_source(v: &Value) -> MediaSourceInfo {
    let streams: Vec<MediaStream> = v
        .get("MediaStreams")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|s| MediaStream {
                    index: s.get("Index").and_then(Value::as_i64).unwrap_or(0) as i32,
                    kind: read_str(s, "Type").unwrap_or_default(),
                    codec: read_str(s, "Codec"),
                    language: read_str(s, "Language"),
                    display_title: read_str(s, "DisplayTitle"),
                    is_default: s.get("IsDefault").and_then(Value::as_bool).unwrap_or(false),
                    is_external: s.get("IsExternal").and_then(Value::as_bool).unwrap_or(false),
                    channels: s.get("Channels").and_then(Value::as_i64).map(|n| n as i32),
                    width: s.get("Width").and_then(Value::as_i64).map(|n| n as i32),
                    height: s.get("Height").and_then(Value::as_i64).map(|n| n as i32),
                })
                .collect()
        })
        .unwrap_or_default();

    let first_video = streams.iter().find(|s| s.kind == "Video");
    let first_audio = streams.iter().find(|s| s.kind == "Audio");
    let first_video_val = v
        .get("MediaStreams")
        .and_then(Value::as_array)
        .and_then(|arr| arr.iter().find(|s| read_str(s, "Type").as_deref() == Some("Video")));
    let video_range = first_video_val
        .and_then(|s| read_str(s, "VideoRangeType").or_else(|| read_str(s, "VideoRange")))
        .filter(|r| {
            let t = r.trim();
            !t.is_empty() && !t.eq_ignore_ascii_case("sdr")
        });

    MediaSourceInfo {
        id: read_str(v, "Id").unwrap_or_default(),
        name: read_str(v, "Name").unwrap_or_default(),
        container: read_str(v, "Container"),
        file_size: v.get("Size").and_then(Value::as_u64),
        bitrate: v.get("Bitrate").and_then(Value::as_u64),
        width: first_video.and_then(|s| s.width),
        height: first_video.and_then(|s| s.height),
        video_codec: first_video.and_then(|s| s.codec.clone()),
        video_range,
        audio_codec: first_audio.and_then(|s| s.codec.clone()),
        path: read_str(v, "Path"),
        protocol: read_str(v, "Protocol"),
        requires_opening: v
            .get("RequiresOpening")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        required_http_headers: playback::required_headers(v),
        supports_direct_play: v
            .get("SupportsDirectPlay")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        supports_direct_stream: v
            .get("SupportsDirectStream")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        supports_transcoding: v
            .get("SupportsTranscoding")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        streams,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// Real local TCP HTTP integration test (no mocks — real HTTP requests, headers & JSON!).
    #[tokio::test]
    async fn real_http_discover_auth_items_and_single_fire_401_expiry() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req.lines().next().unwrap_or("");
                    let path = first_line.split_whitespace().nth(1).unwrap_or("/");

                    let (status, body) = if path == "/System/Info/Public" {
                        ("404 Not Found", "{}")
                    } else if path == "/emby/System/Info/Public" {
                        (
                            "200 OK",
                            r#"{"ServerName":"Home Emby","ProductName":"Emby Server","Version":"4.8.10","Id":"srv-1"}"#,
                        )
                    } else if path == "/emby/Users/AuthenticateByName" {
                        (
                            "200 OK",
                            r#"{"User":{"Id":"u-42","Name":"Tester"},"AccessToken":"tok-xyz"}"#,
                        )
                    } else if path.starts_with("/emby/Users/u-42/Items?") {
                        if !req.to_ascii_lowercase().contains("x-emby-token: tok-xyz") {
                            ("401 Unauthorized", "{}")
                        } else {
                            (
                                "200 OK",
                                r#"{"TotalRecordCount":1,"Items":[{"Id":"m-1","Name":"Dune","Type":"Movie","ProductionYear":2021,"ImageTags":{"Primary":"tag1"},"UserData":{"Played":false,"IsFavorite":true,"PlaybackPositionTicks":600000000}}]}"#,
                            )
                        }
                    } else if path == "/emby/QuickConnect/Initiate" {
                        (
                            "200 OK",
                            r#"{"Secret":"sec-99","Code":"482917","Authenticated":false}"#,
                        )
                    } else if path.starts_with("/emby/QuickConnect/Connect?secret=sec-99") {
                        (
                            "200 OK",
                            r#"{"Secret":"sec-99","Code":"482917","Authenticated":true}"#,
                        )
                    } else if path == "/emby/Users/AuthenticateWithQuickConnect" {
                        (
                            "200 OK",
                            r#"{"User":{"Id":"u-qc","Name":"QCUser"},"AccessToken":"tok-qc"}"#,
                        )
                    } else if path.starts_with("/emby/Items/m-1/Similar?") {
                        (
                            "200 OK",
                            r#"{"Items":[{"Id":"m-2","Name":"Interstellar","Type":"Movie","ProductionYear":2014,"CommunityRating":8.7}]}"#,
                        )
                    } else {
                        ("401 Unauthorized", "{}")
                    };

                    let resp = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });

        let expiry = SessionExpiryCoordinator::default();
        let mut rx = expiry.subscribe();
        let client = EmbyClient::new(expiry.clone()).unwrap();

        let base = format!("http://{addr}");
        let discovered = client.discover_server(&base).await.unwrap();
        assert_eq!(discovered.kind, ServerKind::Emby);
        assert_eq!(discovered.name, "Home Emby");
        assert_eq!(discovered.api_base_uri.path(), "/emby");

        let session = client
            .authenticate(&discovered, "Tester", "secret", "dev-1")
            .await
            .unwrap();
        assert_eq!(session.user_id, "u-42");
        assert_eq!(session.access_token, "tok-xyz");

        let page = client
            .fetch_items(&session, &MediaLibraryQuery { limit: 20, ..Default::default() })
            .await
            .unwrap();
        assert_eq!(page.total_count, 1);
        assert_eq!(page.items[0].name, "Dune");
        assert!(page.items[0].favorite);
        assert_eq!(page.items[0].resume_position_ms, 60_000);
        assert!(page.items[0].image_uri.is_some());

        // Trigger two concurrent 401 calls and assert expiry fires EXACTLY once!
        let mut bad_session = session.clone();
        bad_session.access_token = "expired".into();
        let q = MediaLibraryQuery { limit: 10, ..Default::default() };
        let (r1, r2) = tokio::join!(
            client.fetch_items(&bad_session, &q),
            client.fetch_items(&bad_session, &q)
        );
        assert!(matches!(r1, Err(MediaLibraryError::Unauthorized)));
        assert!(matches!(r2, Err(MediaLibraryError::Unauthorized)));
        assert!(rx.try_recv().is_ok());
        assert!(rx.try_recv().is_err());

        // Quick Connect full round-trip + similar items
        let qc = client.initiate_quick_connect(&discovered, "dev-1").await.unwrap();
        assert_eq!(qc.code, "482917");
        assert!(!qc.authenticated);
        let polled = client.poll_quick_connect(&discovered, &qc.secret, "dev-1").await.unwrap();
        assert!(polled.authenticated);
        let qc_sess = client
            .authenticate_quick_connect(&discovered, &qc.secret, "dev-1")
            .await
            .unwrap();
        assert_eq!(qc_sess.user_id, "u-qc");
        assert_eq!(qc_sess.access_token, "tok-qc");

        let similar = client.fetch_similar_items(&session, "m-1", 12).await.unwrap();
        assert_eq!(similar.len(), 1);
        assert_eq!(similar[0].id, "m-2");
        assert_eq!(similar[0].name, "Interstellar");
    }

    #[tokio::test]
    async fn resolve_playback_plan_for_source_selects_requested_version_and_parses_hdr() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 4096];
            let _ = sock.read(&mut buf).await;
            let body = r#"{
                "PlaySessionId": "ps-99",
                "MediaSources": [
                    { "Id": "src-sdr", "Name": "1080p SDR", "Container": "mp4", "SupportsDirectPlay": true,
                      "MediaStreams": [{ "Index": 0, "Type": "Video", "Codec": "h264", "Width": 1920, "Height": 1080, "VideoRangeType": "SDR" }] },
                    { "Id": "src-hdr", "Name": "4K HDR10", "Container": "mkv,webm", "SupportsDirectPlay": true,
                      "MediaStreams": [{ "Index": 0, "Type": "Video", "Codec": "hevc", "Width": 3840, "Height": 2160, "VideoRangeType": "HDR10" }] }
                ]
            }"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        });

        let client = EmbyClient::new(SessionExpiryCoordinator::default()).unwrap();
        let session = AuthenticatedServer {
            server: DiscoveredServer {
                kind: ServerKind::Jellyfin,
                name: "Test".into(),
                version: "10.10.0".into(),
                server_id: "srv-1".into(),
                api_base_uri: Url::parse(&format!("http://{addr}")).unwrap(),
            },
            user_id: "u-1".into(),
            user_name: "Tester".into(),
            device_id: "dev-1".into(),
            access_token: "tok-1".into(),
        };

        let sdr = parse_media_source(&json!({
            "Id": "s1",
            "Name": "SDR",
            "MediaStreams": [{ "Index": 0, "Type": "Video", "Codec": "h264", "VideoRangeType": "SDR" }]
        }));
        assert_eq!(sdr.video_range, None);

        let hdr = parse_media_source(&json!({
            "Id": "s2",
            "Name": "HDR",
            "MediaStreams": [{ "Index": 0, "Type": "Video", "Codec": "hevc", "VideoRangeType": "HDR10" }]
        }));
        assert_eq!(hdr.video_range.as_deref(), Some("HDR10"));

        let plan = client
            .resolve_playback_plan_for_source(&session, "m-1", Some("src-hdr"), 12_000, &PlaybackSettings::default())
            .await
            .unwrap();
        assert_eq!(plan.media_source_id.as_deref(), Some("src-hdr"));
        assert_eq!(plan.start_position_ms, 12_000);
        assert!(plan.stream_url.contains("MediaSourceId=src-hdr"));
        assert!(plan.stream_url.contains("stream.mkv"));
    }

    #[tokio::test]
    async fn listing_endpoints_request_media_sources_and_parser_keeps_http_direct_fields() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let seen_srv = std::sync::Arc::clone(&seen);
        tokio::spawn(async move {
            for _ in 0..3 {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 4096];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let line = String::from_utf8_lossy(&buf[..n])
                    .lines()
                    .next()
                    .unwrap_or("")
                    .to_string();
                seen_srv.lock().unwrap().push(line);
                let body = r#"{"Items":[]}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });

        let client = EmbyClient::new(SessionExpiryCoordinator::default()).unwrap();
        let session = AuthenticatedServer {
            server: DiscoveredServer {
                kind: ServerKind::Jellyfin,
                name: "Test".into(),
                version: "12".into(),
                server_id: "srv-1".into(),
                api_base_uri: Url::parse(&format!("http://{addr}")).unwrap(),
            },
            user_id: "u-1".into(),
            user_name: "Tester".into(),
            device_id: "dev-1".into(),
            access_token: "tok-1".into(),
        };

        let _ = client.fetch_recommendations(&session, &[]).await.unwrap();
        let _ = client.fetch_similar_items(&session, "m-1", 6).await.unwrap();
        let _ = client.fetch_person_works(&session, "p-1", 6).await.unwrap();

        let paths = seen.lock().unwrap().clone();
        assert_eq!(paths.len(), 3);
        for line in &paths {
            assert!(
                line.contains("MediaSources") && line.contains("Path"),
                "missing MediaSources/Path in request line: {line}"
            );
        }

        let parsed = parse_media_source(&json!({
            "Id": "ms-http",
            "Protocol": "Http",
            "Path": "https://cdn.example.test/file.mp4",
            "RequiresOpening": false,
            "RequiredHttpHeaders": { "Referer": "https://cdn.example.test/" }
        }));
        assert_eq!(parsed.protocol.as_deref(), Some("Http"));
        assert!(!parsed.requires_opening);
        assert_eq!(
            parsed.required_http_headers,
            [("Referer".into(), "https://cdn.example.test/".into())]
        );
    }
}
