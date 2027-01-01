//! Daily recommendations belong to one server account and one local calendar day.
use peek_api::EmbyClient;
use peek_domain::{AuthenticatedServer, MediaItem, MediaItemKind, MediaLibraryError};
use peek_storage::PeekStorage;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::time::Instant;
use crate::image_cache::cache_key_for_url;

const LIMIT: usize = 5;

#[derive(Default)]
pub struct DailyPicks {
    pub items: Vec<MediaItem>,
    pub day: String,
    pub loading: bool,
    pub pending: Option<PendingPicks>,
}

/// Keep the visible batch intact while the front and its two neighbors load.
pub struct PendingPicks {
    pub items: Vec<MediaItem>,
    pub day: String,
    pub started: Instant,
    waiting: HashSet<String>,
}

impl PendingPicks {
    pub fn new(items: Vec<MediaItem>, day: String, cached: impl Fn(&str) -> bool) -> Self {
        let waiting = items.iter().take(2).chain(items.last())
            .filter_map(|item| item.image_uri.as_ref().map(cache_key_for_url))
            .filter(|key| !cached(key))
            .collect();
        Self { items, day, started: Instant::now(), waiting }
    }

    pub fn ready(&self) -> bool {
        self.waiting.is_empty()
    }

    pub fn finished(&mut self, key: &str) -> bool {
        self.waiting.remove(key) && self.ready()
    }
}

#[derive(Debug, Clone)]
pub struct PicksResult {
    pub day: String,
    pub items: Result<Vec<MediaItem>, String>,
}

pub struct PicksRequest {
    day: String,
    previous: Vec<String>,
    restore: bool,
    seed: String,
}

impl PicksRequest {
    pub fn new(storage: &PeekStorage, profile: &str, shuffle: bool) -> Self {
        let day = storage.local_day().unwrap_or_default();
        let (saved_day, previous) = storage
            .daily_picks(profile)
            .ok()
            .flatten()
            .unwrap_or_default();
        let restore = !shuffle
            && !day.is_empty()
            && saved_day == day
            && (1..=LIMIT).contains(&previous.len());
        let nonce = if shuffle { crate::now_millis() } else { 0 };
        let seed = format!("{profile}/{day}/{nonce}");
        Self {
            day,
            previous,
            restore,
            seed,
        }
    }

    pub async fn load(
        self,
        client: &EmbyClient,
        session: &AuthenticatedServer,
        resume: &[MediaItem],
    ) -> PicksResult {
        let items = self
            .fetch(client, session, resume)
            .await
            .map_err(|e| e.to_string());
        PicksResult {
            day: self.day,
            items,
        }
    }

    async fn fetch(
        &self,
        client: &EmbyClient,
        session: &AuthenticatedServer,
        resume: &[MediaItem],
    ) -> Result<Vec<MediaItem>, MediaLibraryError> {
        let mut picks = Vec::new();
        if self.restore {
            let cached = match client.fetch_recommendations(session, &self.previous).await {
                Ok(items) => items,
                Err(MediaLibraryError::NotFound(_))
                | Err(MediaLibraryError::Http { status: 400 | 404, .. }) => Vec::new(),
                Err(err) => return Err(err),
            };
            // Servers may ignore the order (or even the filter) of an Ids query.
            for id in self.previous.iter().take(LIMIT) {
                if let Some(item) = cached.iter().find(|item| &item.id == id) {
                    add(&mut picks, item.clone(), resume);
                }
            }
            if picks.len() == self.previous.len() {
                return Ok(picks);
            }
        }
        let candidates = match client.fetch_recommendations(session, &[]).await {
            Ok(items) => items,
            Err(MediaLibraryError::Unauthorized) => return Err(MediaLibraryError::Unauthorized),
            Err(_) if !picks.is_empty() => return Ok(picks),
            Err(err) => return Err(err),
        };
        self.fill(&mut picks, candidates, resume);
        Ok(picks)
    }

    fn fill(&self, picks: &mut Vec<MediaItem>, mut pool: Vec<MediaItem>, resume: &[MediaItem]) {
        // Prefer a fresh batch even on servers returning a fixed order for SortBy=Random.
        pool.sort_by_cached_key(|item| {
            let rank = Sha256::new()
                .chain_update(&self.seed)
                .chain_update(&item.id)
                .finalize();
            (self.previous.contains(&item.id), rank)
        });
        for item in pool {
            add(picks, item, resume);
            if picks.len() == LIMIT {
                break;
            }
        }
        if !self.restore && picks.len() > 1 && self.previous.first() == Some(&picks[0].id) {
            picks.rotate_left(1);
        }
    }
}

fn add(picks: &mut Vec<MediaItem>, item: MediaItem, resume: &[MediaItem]) {
    if matches!(
        item.kind,
        MediaItemKind::Movie | MediaItemKind::Episode | MediaItemKind::Video
    ) && !item.id.is_empty()
        && !item.name.trim().is_empty()
        && item.resume_position_ms == 0
        && !resume
            .iter()
            .chain(picks.iter())
            .any(|other| other.id == item.id)
    {
        picks.push(item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use peek_api::SessionExpiryCoordinator;
    use peek_domain::{DiscoveredServer, ServerKind};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn movie(id: &str) -> MediaItem {
        MediaItem {
            id: id.into(),
            name: id.into(),
            ..Default::default()
        }
    }

    #[test]
    fn day_rollover_shuffle_and_account_switch_bypass_the_saved_order() {
        let db = PeekStorage::open_in_memory().unwrap();
        let day = db.local_day().unwrap();
        let user = "server::a";
        db.save_daily_picks(user, "1999-12-31", &["a", "b"])
            .unwrap();
        assert!(!PicksRequest::new(&db, user, false).restore);
        db.save_daily_picks(user, &day, &["b", "a"]).unwrap();
        db.cache_clear(true).unwrap();
        let today = PicksRequest::new(&db, user, false);
        assert!(today.restore);
        assert_eq!(today.previous, ["b", "a"]);
        assert!(
            PicksRequest::new(&db, "server::b", false)
                .previous
                .is_empty()
        );
        assert!(
            PicksRequest::new(&db, "other::a", false)
                .previous
                .is_empty()
        );
        assert!(!PicksRequest::new(&db, user, true).restore);
        assert_eq!(db.cache_count().unwrap(), 1);
    }

    #[test]
    fn shuffle_favors_new_titles_and_handles_a_small_or_empty_library() {
        let request = PicksRequest {
            day: String::new(),
            previous: vec!["a".into(), "b".into()],
            restore: false,
            seed: "day".into(),
        };
        let mut out = vec![];
        let pool = ["a", "b", "c", "d", "e", "f", "g", "g"].map(movie);
        request.fill(&mut out, pool.into(), &[]);
        assert_eq!(out.len(), LIMIT);
        assert!(out.iter().all(|m| !request.previous.contains(&m.id)));
        out.clear();
        request.fill(&mut out, vec![movie("a"), movie("b"), movie("a")], &[]);
        assert_eq!(out, [movie("b"), movie("a")]);
        out.clear();
        request.fill(&mut out, vec![movie(""), movie("b")], &[movie("b")]);
        assert!(out.is_empty());
    }

    #[tokio::test]
    async fn restore_uses_live_data_in_saved_order_then_refills_missing_or_resumable_items() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let session = AuthenticatedServer {
            server: DiscoveredServer {
                kind: ServerKind::Jellyfin,
                api_base_uri: format!("http://{}/", listener.local_addr().unwrap())
                    .parse()
                    .unwrap(),
                name: String::new(),
                version: String::new(),
                server_id: "s".into(),
            },
            user_id: "u".into(),
            user_name: String::new(),
            device_id: "test".into(),
            access_token: "test".into(),
        };
        let server = tokio::spawn(async move {
            for saved in [true, false] {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = [0; 4096];
                let n = socket.read(&mut buf).await.unwrap();
                let req = std::str::from_utf8(&buf[..n])
                    .unwrap()
                    .lines()
                    .next()
                    .unwrap();
                assert!(req.starts_with("GET /Users/u/Items?"));
                assert!(req.contains("Recursive=true"));
                assert_eq!(req.contains("SortBy=Random"), !saved);
                let body = if saved {
                    assert!(req.contains("Ids=b%2Ca%2Cc%2Cd%2Ce"));
                    r#"{"Items":[{"Id":"a","Name":"a","Type":"Movie"},
                        {"Id":"b","Name":"b","Type":"Movie","UserData":{"IsFavorite":true}},
                        {"Id":"c","Name":"c","Type":"Video","UserData":{"PlaybackPositionTicks":500000}},
                        {"Id":"d","Name":"d","Type":"Episode"}]}"#
                } else {
                    r#"{"Items":[{"Id":"x","Name":"x","Type":"Video"},
                        {"Id":"x","Name":"x","Type":"Video"},{"Id":"y","Name":"y","Type":"Folder"},
                        {"Id":"a","Name":"a","Type":"Movie"},{"Id":"d","Name":"d","Type":"Episode"}]}"#
                };
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(reply.as_bytes()).await.unwrap();
            }
        });
        let client = EmbyClient::new(SessionExpiryCoordinator::default()).unwrap();
        let db = PeekStorage::open_in_memory().unwrap();
        let profile = session.profile_id();
        db.save_daily_picks(
            &profile,
            &db.local_day().unwrap(),
            &["b", "a", "c", "d", "e"],
        )
        .unwrap();
        let request = PicksRequest::new(&db, &profile, false);
        let result = request
            .load(&client, &session, &[movie("d")])
            .await
            .items
            .unwrap();
        server.await.unwrap();
        assert_eq!(
            result.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
            ["b", "a", "x"]
        );
        assert!(result[0].favorite);
    }
}
