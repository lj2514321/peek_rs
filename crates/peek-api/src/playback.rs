use super::{append_path, authenticated_headers, read_str, EmbyClient, ResolvedPlaybackPlan, TICKS_PER_MS};
use peek_domain::{
    AuthenticatedServer, MediaItem, MediaLibraryError, PlaybackBitrate, PlaybackMethod,
    PlaybackPlan, PlaybackSettings,
};
use reqwest::header::{HeaderName, HeaderValue};
use reqwest::RequestBuilder;
use serde_json::{json, Value};
use std::time::Duration;
use url::Url;

const PLAYBACK_INFO_TIMEOUT: Duration = Duration::from_secs(20);

pub(super) fn try_direct_http_plan(
    item: &MediaItem,
    preferred_source_id: Option<&str>,
    start_position_ms: u64,
    settings: &PlaybackSettings,
) -> Option<PlaybackPlan> {
    if settings.max_streaming_bitrate != PlaybackBitrate::Original {
        return None;
    }
    let preferred_source_id = preferred_source_id.filter(|id| !id.is_empty());
    let is_direct_http = |source: &peek_domain::MediaSourceInfo| -> Option<Url> {
        if source.requires_opening {
            return None;
        }
        let protocol = source.protocol.as_deref()?;
        if !protocol.eq_ignore_ascii_case("http") && !protocol.eq_ignore_ascii_case("https") {
            return None;
        }
        Url::parse(source.path.as_deref()?.trim())
            .ok()
            .filter(is_http)
    };
    let (source, uri) = if let Some(id) = preferred_source_id {
        let source = item.media_sources.iter().find(|s| s.id == id)?;
        let uri = is_direct_http(source)?;
        (source, uri)
    } else {
        item.media_sources
            .iter()
            .find_map(|source| is_direct_http(source).map(|uri| (source, uri)))?
    };
    let media_source_id = if source.id.is_empty() {
        item.id.clone()
    } else {
        source.id.clone()
    };
    Some(PlaybackPlan {
        item_id: item.id.clone(),
        media_source_id: Some(media_source_id),
        play_session_id: None,
        method: PlaybackMethod::DirectPlay,
        stream_url: uri.into(),
        http_headers: source.required_http_headers.clone(),
        start_position_ms,
        hwdec: settings.hardware_decoding_mode,
        is_remote: true,
    })
}

pub(super) fn is_strm_source(item: &MediaItem, preferred_id: Option<&str>) -> bool {
    fn strm(container: Option<&str>, path: Option<&str>) -> bool {
        let strm_container = container.is_some_and(|value| {
            value
                .split(',')
                .any(|c| c.trim().eq_ignore_ascii_case("strm"))
        });
        strm_container
            || path.is_some_and(|path| {
                let path = path.trim();
                path.rsplit_once('.')
                    .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("strm"))
                    || Url::parse(path).is_ok_and(|uri| is_http(&uri))
            })
    }

    let item_is_strm = strm(item.container.as_deref(), item.source_path.as_deref());
    let preferred =
        preferred_id.and_then(|id| item.media_sources.iter().find(|source| source.id == id));
    if let Some(source) = preferred {
        return strm(source.container.as_deref(), source.path.as_deref())
            || (source.path.is_none() && item_is_strm);
    }
    item_is_strm
        || item
            .media_sources
            .iter()
            .any(|source| strm(source.container.as_deref(), source.path.as_deref()))
}

pub(super) async fn resolve_plan(
    client: &EmbyClient,
    session: &AuthenticatedServer,
    item_id: &str,
    preferred_source_id: Option<&str>,
    start_position_ms: u64,
    settings: &PlaybackSettings,
    prefer_get: bool,
) -> Result<ResolvedPlaybackPlan, MediaLibraryError> {
    resolve_plan_with_timeouts(
        client,
        session,
        item_id,
        preferred_source_id,
        start_position_ms,
        settings,
        prefer_get,
        PLAYBACK_INFO_TIMEOUT,
        PLAYBACK_INFO_TIMEOUT,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn resolve_plan_with_timeouts(
    client: &EmbyClient,
    session: &AuthenticatedServer,
    item_id: &str,
    preferred_source_id: Option<&str>,
    start_position_ms: u64,
    settings: &PlaybackSettings,
    prefer_get: bool,
    get_timeout: Duration,
    post_timeout: Duration,
) -> Result<ResolvedPlaybackPlan, MediaLibraryError> {
    let base = &session.server.api_base_uri;
    let url = append_path(base, &format!("Items/{item_id}/PlaybackInfo"))?;
    let headers = authenticated_headers(session)?;
    let start_ticks = start_position_ms
        .saturating_mul(TICKS_PER_MS as u64)
        .min(i64::MAX as u64);
    let max_bitrate = settings.max_streaming_bitrate.bits_per_second();
    let preferred_source_id = preferred_source_id.filter(|id| !id.is_empty());
    let mut body = json!({
        "UserId": session.user_id,
        "StartTimeTicks": start_ticks,
        "MaxStreamingBitrate": max_bitrate,
        "IsPlayback": true,
        "AutoOpenLiveStream": true,
        "EnableDirectPlay": true,
        "EnableDirectStream": true,
        "EnableTranscoding": true,
        "AllowVideoStreamCopy": true,
        "AllowAudioStreamCopy": true,
        "DeviceProfile": {
            "Name": "PEeK Windows",
            "SupportedMediaTypes": "Video,Audio",
            "MaxStreamingBitrate": max_bitrate,
            "MusicStreamingTranscodingBitrate": 320000,
            "DirectPlayProfiles": [
                {"Container": "mkv,mp4,m4v,mov,avi,ts,m2ts,mpeg,mpg,webm,wmv,flv,vob,ogv,3gp", "Type": "Video"},
                {"Container": "mp3,aac,m4a,flac,ogg,opus,wav,wma", "Type": "Audio"}
            ],
            "TranscodingProfiles": [{
                "Container": "ts", "Type": "Video", "VideoCodec": "h264,hevc",
                "AudioCodec": "aac,ac3,eac3,mp3,opus", "Protocol": "hls",
                "Context": "Streaming", "MinSegments": 1, "BreakOnNonKeyFrames": true
            }],
        },
    });
    if let Some(id) = preferred_source_id {
        body["MediaSourceId"] = json!(id);
    }
    let user = [("UserId", session.user_id.as_str())];
    let post = client
        .http
        .post(url.clone())
        .headers(headers.clone())
        .query(&user)
        .timeout(post_timeout)
        .json(&body);
    let mut query = vec![
        ("UserId", session.user_id.clone()),
        ("StartTimeTicks", start_ticks.to_string()),
        ("MaxStreamingBitrate", max_bitrate.to_string()),
        ("IsPlayback", "true".into()),
        ("AutoOpenLiveStream", "true".into()),
    ];
    if let Some(id) = preferred_source_id {
        query.push(("MediaSourceId", id.into()));
    }
    let get = || {
        client
            .http
            .get(url.clone())
            .headers(headers.clone())
            .timeout(get_timeout)
            .query(&query)
    };
    let attempt = |request| async move {
        let info = request_info(client, request).await?;
        build_plan(
            session,
            item_id,
            preferred_source_id,
            start_position_ms,
            settings,
            &info,
        )
        .map_err(|error| RequestInfoError {
            error,
            timed_out: false,
        })
    };

    // A plain GET can expose the external source without going through the
    // POST client profile path. Keep the profile-based result preferred for
    // server-backed streams so their compatibility and quality are preserved.
    // Never cascade into a second request after a timeout or auth failure.
    let early_get = if prefer_get {
        match attempt(get()).await {
            Ok((plan, true))
                if preferred_source_id
                    .is_none_or(|id| plan.media_source_id.as_deref() == Some(id)) =>
            {
                return Ok(ResolvedPlaybackPlan {
                    plan,
                    source: "playback_info_get",
                });
            }
            Err(err) if matches!(err.error, MediaLibraryError::Unauthorized) || err.timed_out => {
                return Err(err.error);
            }
            result => Some(result),
        }
    } else {
        None
    };
    match attempt(post).await {
        Ok((plan, _)) => Ok(ResolvedPlaybackPlan {
            plan,
            source: "playback_info_post",
        }),
        Err(err) if matches!(err.error, MediaLibraryError::Unauthorized) || err.timed_out => {
            Err(err.error)
        }
        Err(err) => match early_get {
            Some(Ok((plan, _))) => Ok(ResolvedPlaybackPlan {
                plan,
                source: "playback_info_get",
            }),
            Some(Err(_)) => Err(err.error),
            None => attempt(get())
                .await
                .map(|(plan, _)| ResolvedPlaybackPlan {
                    plan,
                    source: "playback_info_get",
                })
                .map_err(|e| e.error),
        },
    }
}

fn build_plan(
    session: &AuthenticatedServer,
    item_id: &str,
    preferred_source_id: Option<&str>,
    start_position_ms: u64,
    settings: &PlaybackSettings,
    info: &Value,
) -> Result<(PlaybackPlan, bool), MediaLibraryError> {
    let base = &session.server.api_base_uri;
    let play_session_id = read_str(info, "PlaySessionId");
    let sources = info
        .get("MediaSources")
        .and_then(Value::as_array)
        .filter(|sources| !sources.is_empty())
        .ok_or_else(|| MediaLibraryError::Parse("服务器没有返回可播放的媒体源".into()))?;
    let (source, stream) = sources
        .iter()
        .filter_map(|source| {
            let stream = select_stream(
                base,
                source,
                item_id,
                &session.device_id,
                play_session_id.as_deref(),
            )?;
            Some((source, stream))
        })
        .min_by_key(|(source, stream)| {
            let preferred = preferred_source_id.is_some_and(|id| source["Id"].as_str() == Some(id));
            (!preferred, stream.priority)
        })
        .ok_or_else(|| {
            MediaLibraryError::Parse("服务器没有提供可用的直放、直传或转码地址".into())
        })?;

    let Stream {
        method,
        mut uri,
        external,
        ..
    } = stream;
    let mut http_headers = required_headers(source);
    // Third-party and signed URLs must be passed through without server credentials.
    if !external && uri.origin() == base.origin() && !session.access_token.is_empty() {
        let has_token = uri.query_pairs().any(|(name, _)| {
            name.eq_ignore_ascii_case("api_key") || name.eq_ignore_ascii_case("X-Emby-Token")
        });
        if !has_token {
            uri.query_pairs_mut()
                .append_pair("api_key", &session.access_token);
        }
        if !http_headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("X-Emby-Token"))
        {
            http_headers.push(("X-Emby-Token".into(), session.access_token.clone()));
        }
    }

    let plan = PlaybackPlan {
        item_id: item_id.into(),
        media_source_id: Some(read_str(source, "Id").unwrap_or_else(|| item_id.into())),
        play_session_id,
        method,
        stream_url: uri.into(),
        http_headers,
        start_position_ms,
        hwdec: settings.hardware_decoding_mode,
        is_remote: true,
    };
    Ok((plan, external))
}

struct RequestInfoError {
    error: MediaLibraryError,
    timed_out: bool,
}

async fn request_info(
    client: &EmbyClient,
    request: RequestBuilder,
) -> Result<Value, RequestInfoError> {
    let response = request.send().await.map_err(playback_info_error)?;
    client.check_status(response.status()).map_err(|error| RequestInfoError {
        error,
        timed_out: false,
    })?;
    let info: Value = response.json().await.map_err(playback_info_error)?;
    if !info.is_object() {
        return Err(RequestInfoError {
            error: MediaLibraryError::Parse("服务器返回了无效的播放信息".into()),
            timed_out: false,
        });
    }
    Ok(info)
}

fn playback_info_error(error: reqwest::Error) -> RequestInfoError {
    let timed_out = error.is_timeout();
    let error = if timed_out {
        MediaLibraryError::Network("获取播放信息超时，请确认媒体服务器能够访问 STRM 源地址".into())
    } else if error.is_decode() {
        MediaLibraryError::Parse("服务器返回了无效的播放信息".into())
    } else {
        MediaLibraryError::Network(error.without_url().to_string())
    };
    RequestInfoError { error, timed_out }
}

struct Stream {
    method: PlaybackMethod,
    uri: Url,
    priority: u8,
    external: bool,
}

fn select_stream(
    base: &Url,
    source: &Value,
    item_id: &str,
    device_id: &str,
    play_session_id: Option<&str>,
) -> Option<Stream> {
    let protocol = source["Protocol"].as_str().unwrap_or_default();
    if protocol.eq_ignore_ascii_case("http") || protocol.eq_ignore_ascii_case("https") {
        if let Some(uri) = source["Path"]
            .as_str()
            .and_then(|path| Url::parse(path.trim()).ok())
            .filter(is_http)
        {
            return Some(Stream {
                method: PlaybackMethod::DirectPlay,
                uri,
                priority: 0,
                external: true,
            });
        }
    }
    let direct_play = source["SupportsDirectPlay"].as_bool() == Some(true);
    if source["SupportsDirectStream"].as_bool() == Some(true) {
        if let Some(uri) = stream_uri(base, source, "DirectStreamUrl") {
            return Some(Stream {
                method: PlaybackMethod::DirectStream,
                uri,
                priority: if direct_play { 1 } else { 2 },
                external: false,
            });
        }
    }
    if direct_play {
        let container = source["Container"]
            .as_str()
            .unwrap_or_default()
            .split(',')
            .next()
            .unwrap_or_default()
            .trim();
        let stream_name = if container.is_empty() || container.eq_ignore_ascii_case("strm") {
            "stream".to_string()
        } else {
            format!("stream.{container}")
        };
        let mut uri = append_path(base, &format!("Videos/{item_id}/{stream_name}")).ok()?;
        uri.query_pairs_mut().extend_pairs([
            ("Static", "true"),
            ("DeviceId", device_id),
            ("MediaSourceId", source["Id"].as_str().unwrap_or(item_id)),
        ]);
        if let Some(id) = play_session_id {
            uri.query_pairs_mut().append_pair("PlaySessionId", id);
        }
        return Some(Stream {
            method: PlaybackMethod::DirectPlay,
            uri,
            priority: 1,
            external: false,
        });
    }
    let uri = stream_uri(base, source, "TranscodingUrl")?;
    Some(Stream {
        method: PlaybackMethod::Transcode,
        uri,
        priority: 3,
        external: false,
    })
}

fn is_http(uri: &Url) -> bool {
    matches!(uri.scheme(), "http" | "https") && uri.host_str().is_some()
}

fn stream_uri(base: &Url, source: &Value, key: &str) -> Option<Url> {
    let value = source[key].as_str()?.trim();
    if value.is_empty() {
        return None;
    }
    if let Ok(absolute) = Url::parse(value) {
        return is_http(&absolute).then_some(absolute);
    }
    if value.starts_with("//") {
        return base.join(value).ok().filter(is_http);
    }
    // Servers may return either /Videos/... or /emby/Videos/... behind a proxy.
    let mut dir = base.clone();
    let prefix = base.path().trim_matches('/');
    let relative = value.trim_start_matches('/');
    let path = relative.split(['?', '#']).next().unwrap_or_default();
    if !prefix.is_empty()
        && (path == prefix
            || path
                .strip_prefix(prefix)
                .is_some_and(|p| p.starts_with('/')))
    {
        return base.join(&format!("/{relative}")).ok().filter(is_http);
    }
    dir.path_segments_mut().ok()?.pop_if_empty().push("");
    dir.join(relative).ok().filter(is_http)
}

pub(super) fn required_headers(source: &Value) -> Vec<(String, String)> {
    source["RequiredHttpHeaders"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(name, value)| {
            let value = value.as_str()?;
            HeaderName::from_bytes(name.as_bytes()).ok()?;
            HeaderValue::from_str(value).ok()?;
            Some((name.clone(), value.into()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SessionExpiryCoordinator;
    use peek_domain::{DiscoveredServer, ServerKind};
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    async fn mock_info(
        responses: Vec<(&'static str, Value)>,
    ) -> (
        AuthenticatedServer,
        tokio::task::JoinHandle<Vec<(String, Option<Value>)>>,
    ) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = Url::parse(&format!("http://{}/emby", listener.local_addr().unwrap())).unwrap();
        let server = tokio::spawn(async move {
            let mut requests = Vec::new();
            for (status, body) in responses {
                let (socket, _) = listener.accept().await.unwrap();
                let mut reader = BufReader::new(socket);
                let mut request = String::new();
                reader.read_line(&mut request).await.unwrap();
                let mut len: usize = 0;
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).await.unwrap() == 0 || header == "\r\n" {
                        break;
                    }
                    if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:")
                    {
                        len = value.trim().parse().unwrap();
                    }
                }
                let mut payload = vec![0; len];
                reader.read_exact(&mut payload).await.unwrap();
                let payload = if len > 0 {
                    Some(serde_json::from_slice(&payload).unwrap())
                } else {
                    None
                };
                requests.push((request, payload));
                let body = body.to_string();
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                reader
                    .into_inner()
                    .write_all(response.as_bytes())
                    .await
                    .unwrap();
            }
            requests
        });
        let session = AuthenticatedServer {
            server: DiscoveredServer {
                kind: ServerKind::Emby,
                name: "Test".into(),
                version: "4".into(),
                server_id: "srv".into(),
                api_base_uri: base,
            },
            user_id: "tester".into(),
            user_name: "Test".into(),
            device_id: "dev".into(),
            access_token: "test+token".into(),
        };
        (session, server)
    }

    #[tokio::test]
    async fn playback_info_falls_back_to_get_and_preserves_external_strm_url_and_headers() {
        let path = "https://media.example.test/main.m3u8?sig=a%2Fb%2Bc&exp=9";
        let (session, server) = mock_info(vec![
            ("400 Bad Request", json!({})),
            (
                "200 OK",
                json!({
                    "PlaySessionId": "playsession",
                    "MediaSources": [
                        { "Id": "unavailable", "SupportsDirectPlay": false },
                        {
                            "Id": "external", "Protocol": "Http", "Path": path, "Container": "strm",
                            "SupportsDirectPlay": false,
                            "RequiredHttpHeaders": {
                                "Referer": "https://media.example.test/",
                                "User-Agent": "Projection Booth",
                                "Invalid": "line1\r\nline2",
                            }
                        }
                    ]
                }),
            ),
        ])
        .await;
        let client = EmbyClient::new(SessionExpiryCoordinator::default()).unwrap();
        let plan = client
            .resolve_playback_plan_for_source(
                &session,
                "item",
                Some("external"),
                1234,
                &PlaybackSettings::default(),
            )
            .await
            .unwrap();
        let requests = server.await.unwrap();
        assert!(requests[0]
            .0
            .starts_with("POST /emby/Items/item/PlaybackInfo?"));
        let post = requests[0].1.as_ref().unwrap();
        assert_eq!(post["StartTimeTicks"], 12_340_000);
        assert_eq!(post["MediaSourceId"], "external");
        assert_eq!(
            post["DeviceProfile"]["TranscodingProfiles"][0]["Protocol"],
            "hls"
        );
        assert!(requests[1]
            .0
            .starts_with("GET /emby/Items/item/PlaybackInfo?"));
        assert!(requests[1].0.contains("StartTimeTicks=12340000"));
        assert!(requests[1].0.contains("MediaSourceId=external"));
        assert_eq!(plan.stream_url, path);
        assert_eq!(plan.method, PlaybackMethod::DirectPlay);
        assert!(plan.is_remote);
        assert_eq!(plan.play_session_id.as_deref(), Some("playsession"));
        assert_eq!(
            plan.http_headers,
            [
                ("Referer".into(), "https://media.example.test/".into()),
                ("User-Agent".into(), "Projection Booth".into())
            ]
        );
        assert!(!format!("{plan:?}").contains("sig="));
    }

    #[tokio::test]
    async fn known_strm_uses_a_single_get_with_the_source_headers() {
        let url = "https://media.example.test/main.m3u8?signature=a%2Bb";
        let (session, server) = mock_info(vec![(
            "200 OK",
            json!({
                "MediaSources": [{
                    "Id": "remote",
                    "Protocol": "Http",
                    "Path": url,
                    "RequiredHttpHeaders": {"User-Agent": "PEeK test"}
                }]
            }),
        )])
        .await;
        let client = EmbyClient::new(SessionExpiryCoordinator::default()).unwrap();
        let item = parse_test_item(
            &session,
            json!({"Path": "D:/media/film.STRM", "Container": "mkv"}),
        );
        let plan = resolve_plan(
            &client,
            &session,
            &item.id,
            Some("remote"),
            1234,
            &PlaybackSettings::default(),
            is_strm_source(&item, Some("remote")),
        )
        .await
        .unwrap()
        .plan;
        let requests = server.await.unwrap();
        assert!(requests[0]
            .0
            .starts_with("GET /emby/Items/item/PlaybackInfo?"));
        assert!(requests[0].0.contains("MediaSourceId=remote"));
        assert!(requests[0].0.contains("StartTimeTicks=12340000"));
        assert!(requests[0].1.is_none());
        assert_eq!(plan.stream_url, url);
        assert_eq!(
            plan.http_headers,
            [("User-Agent".into(), "PEeK test".into())]
        );
    }

    #[tokio::test]
    async fn strm_get_without_external_source_keeps_profile_based_post() {
        let (session, server) = mock_info(vec![
            ("200 OK", json!({"MediaSources": [{"Id": "source", "TranscodingUrl": "/Videos/item/master.m3u8"}]})),
            ("200 OK", json!({"MediaSources": [{"Id": "source", "Container": "mp4", "SupportsDirectPlay": true}]})),
        ]).await;
        let client = EmbyClient::new(SessionExpiryCoordinator::default()).unwrap();
        let item = parse_test_item(&session, json!({"Container": "strm"}));
        let plan = resolve_plan(
            &client,
            &session,
            &item.id,
            None,
            0,
            &PlaybackSettings::default(),
            is_strm_source(&item, None),
        )
        .await
        .unwrap()
        .plan;
        let requests = server.await.unwrap();
        assert!(requests[0].0.starts_with("GET "));
        assert!(requests[1].0.starts_with("POST "));
        assert_eq!(plan.method, PlaybackMethod::DirectPlay);
        assert!(plan.stream_url.contains("/stream.mp4?"));
    }

    fn parse_test_item(session: &AuthenticatedServer, mut json: Value) -> MediaItem {
        json["Id"] = json!("item");
        json["Name"] = json!("Film");
        json["Type"] = json!("Movie");
        crate::parse_media_item(session, &json).unwrap()
    }

    #[test]
    fn explicitly_selected_file_does_not_inherit_another_sources_strm_hint() {
        let item = MediaItem {
            source_path: Some("film.strm".into()),
            media_sources: vec![peek_domain::MediaSourceInfo {
                id: "saved-file".into(),
                path: Some("film.mkv".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(is_strm_source(&item, None));
        assert!(!is_strm_source(&item, Some("saved-file")));
    }

    #[tokio::test]
    async fn server_direct_stream_keeps_proxy_prefix_and_server_authentication() {
        let (session, _server) = mock_info(vec![(
            "200 OK",
            json!({
                "MediaSources": [{
                    "Id": "proxied",
                    "SupportsDirectPlay": true,
                    "SupportsDirectStream": true,
                    "DirectStreamUrl": "/emby/Videos/item/stream.mkv?Static=false"
                }]
            }),
        )])
        .await;
        let client = EmbyClient::new(SessionExpiryCoordinator::default()).unwrap();
        let plan = client
            .resolve_playback_plan(&session, "item", 0, &PlaybackSettings::default())
            .await
            .unwrap();
        let url = Url::parse(&plan.stream_url).unwrap();
        assert_eq!(plan.method, PlaybackMethod::DirectStream);
        assert_eq!(url.path(), "/emby/Videos/item/stream.mkv");
        assert!(url
            .query_pairs()
            .any(|(k, v)| k == "Static" && v == "false"));
        assert!(url
            .query_pairs()
            .any(|(k, v)| k == "api_key" && v == session.access_token));
        assert_eq!(
            plan.http_headers,
            [("X-Emby-Token".into(), session.access_token)]
        );
    }

    #[test]
    fn server_relative_url_resolves_under_proxy_and_unsafe_schemes_are_ignored() {
        let base = Url::parse("https://server.example.test/emby").unwrap();
        let source = json!({ "TranscodingUrl": "/Videos/item/list.m3u8?key=a%2Bb" });
        let url = stream_uri(&base, &source, "TranscodingUrl").unwrap();
        assert_eq!(
            url.as_str(),
            "https://server.example.test/emby/Videos/item/list.m3u8?key=a%2Bb"
        );
        let source = json!({ "TranscodingUrl": "file:///foo.mkv" });
        assert!(stream_uri(&base, &source, "TranscodingUrl").is_none());
    }

    #[tokio::test]
    async fn direct_http_media_source_bypasses_playback_info_when_original_bitrate() {
        let (session, _server) = mock_info(vec![]).await;
        let client = EmbyClient::new(SessionExpiryCoordinator::default()).unwrap();
        let external_url = "https://cdn.example.test/video.mp4?sig=x%2By";
        let item = parse_test_item(
            &session,
            json!({
                "Path": "/media/film.strm",
                "MediaSources": [{
                    "Id": "http-src",
                    "Protocol": "Http",
                    "Path": external_url,
                    "RequiresOpening": false,
                    "RequiredHttpHeaders": { "User-Agent": "PEeK-Direct" }
                }]
            }),
        );
        let resolved = client
            .resolve_playback_plan_for_item_detailed(
                &session,
                &item,
                None,
                5500,
                &PlaybackSettings::default(),
            )
            .await
            .unwrap();
        assert_eq!(resolved.source, "cached_http_direct");
        assert_eq!(resolved.plan.method, PlaybackMethod::DirectPlay);
        assert_eq!(resolved.plan.stream_url, external_url);
        assert_eq!(resolved.plan.start_position_ms, 5500);
        assert_eq!(resolved.plan.play_session_id, None);
        assert_eq!(resolved.plan.media_source_id.as_deref(), Some("http-src"));
        assert_eq!(
            resolved.plan.http_headers,
            [("User-Agent".into(), "PEeK-Direct".into())]
        );
        assert!(
            !resolved.plan.http_headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("X-Emby-Token"))
        );
    }

    #[tokio::test]
    async fn direct_http_fast_path_skipped_when_bitrate_capped_or_requires_opening() {
        let (session, server) = mock_info(vec![
            (
                "200 OK",
                json!({
                    "MediaSources": [{
                        "Id": "s1",
                        "Container": "mp4",
                        "SupportsDirectPlay": true
                    }]
                }),
            ),
            (
                "200 OK",
                json!({
                    "MediaSources": [{
                        "Id": "s1",
                        "Container": "mp4",
                        "SupportsDirectPlay": true
                    }]
                }),
            ),
            (
                "200 OK",
                json!({
                    "MediaSources": [{
                        "Id": "s2",
                        "Container": "mp4",
                        "SupportsDirectPlay": true
                    }]
                }),
            ),
            (
                "200 OK",
                json!({
                    "MediaSources": [{
                        "Id": "s2",
                        "Container": "mp4",
                        "SupportsDirectPlay": true
                    }]
                }),
            ),
        ])
        .await;
        let client = EmbyClient::new(SessionExpiryCoordinator::default()).unwrap();
        let capped_item = parse_test_item(
            &session,
            json!({
                "MediaSources": [{
                    "Id": "s1",
                    "Protocol": "Http",
                    "Path": "https://cdn.example.test/a.mp4",
                    "RequiresOpening": false
                }]
            }),
        );
        let capped_settings = PlaybackSettings {
            max_streaming_bitrate: PlaybackBitrate::Mbps10,
            ..Default::default()
        };
        let r1 = client
            .resolve_playback_plan_for_item_detailed(&session, &capped_item, None, 0, &capped_settings)
            .await
            .unwrap();
        assert_eq!(r1.source, "playback_info_post");

        let live_item = parse_test_item(
            &session,
            json!({
                "MediaSources": [{
                    "Id": "s2",
                    "Protocol": "Http",
                    "Path": "https://cdn.example.test/live.m3u8",
                    "RequiresOpening": true
                }]
            }),
        );
        let r2 = client
            .resolve_playback_plan_for_item_detailed(
                &session,
                &live_item,
                None,
                0,
                &PlaybackSettings::default(),
            )
            .await
            .unwrap();
        assert_eq!(r2.source, "playback_info_post");
        let requests = server.await.unwrap();
        assert_eq!(requests.len(), 4);
        assert!(requests[0].0.starts_with("GET /emby/Items/item/PlaybackInfo?"));
        assert!(requests[1].0.starts_with("POST /emby/Items/item/PlaybackInfo?"));
        assert!(requests[2].0.starts_with("GET /emby/Items/item/PlaybackInfo?"));
        assert!(requests[3].0.starts_with("POST /emby/Items/item/PlaybackInfo?"));
    }

    #[tokio::test]
    async fn strm_without_media_sources_fetches_item_detail_before_playback_info() {
        let external_url = "https://cdn.example.test/movie.mp4?token=abc";
        let (session, server) = mock_info(vec![(
            "200 OK",
            json!({
                "Id": "item",
                "Name": "Film",
                "Type": "Movie",
                "Path": "/media/film.strm",
                "MediaSources": [{
                    "Id": "detail-src",
                    "Protocol": "Http",
                    "Path": external_url,
                    "RequiresOpening": false
                }]
            }),
        )])
        .await;
        let client = EmbyClient::new(SessionExpiryCoordinator::default()).unwrap();
        let item = parse_test_item(&session, json!({ "Path": "/media/film.strm" }));
        let resolved = client
            .resolve_playback_plan_for_item_detailed(
                &session,
                &item,
                None,
                2500,
                &PlaybackSettings::default(),
            )
            .await
            .unwrap();
        let requests = server.await.unwrap();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].0.starts_with("GET /emby/Users/tester/Items/item"));
        assert_eq!(resolved.source, "detail_http_direct");
        assert_eq!(resolved.plan.stream_url, external_url);
        assert_eq!(resolved.plan.media_source_id.as_deref(), Some("detail-src"));
    }

    #[tokio::test]
    async fn playback_info_timeout_does_not_cascade_second_request() {
        for prefer_get in [true, false] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base =
                Url::parse(&format!("http://{}/emby", listener.local_addr().unwrap())).unwrap();
            let accepted = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let accepted_srv = std::sync::Arc::clone(&accepted);
            let server = tokio::spawn(async move {
                while let Ok((socket, _)) = listener.accept().await {
                    accepted_srv.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    tokio::spawn(async move {
                        let _hold = socket;
                        tokio::time::sleep(Duration::from_millis(600)).await;
                    });
                }
            });
            let session = AuthenticatedServer {
                server: DiscoveredServer {
                    kind: ServerKind::Jellyfin,
                    name: "Slow".into(),
                    version: "12".into(),
                    server_id: "srv".into(),
                    api_base_uri: base,
                },
                user_id: "u".into(),
                user_name: "U".into(),
                device_id: "d".into(),
                access_token: "t".into(),
            };
            let client = EmbyClient::new(SessionExpiryCoordinator::default()).unwrap();
            let err = resolve_plan_with_timeouts(
                &client,
                &session,
                "item",
                None,
                0,
                &PlaybackSettings::default(),
                prefer_get,
                Duration::from_millis(120),
                Duration::from_millis(120),
            )
            .await
            .unwrap_err();
            assert!(matches!(err, MediaLibraryError::Network(_)));
            // Wait briefly to confirm no second request was fired after timeout.
            tokio::time::sleep(Duration::from_millis(80)).await;
            assert_eq!(
                accepted.load(std::sync::atomic::Ordering::SeqCst),
                1,
                "prefer_get={prefer_get} must not cascade after timeout"
            );
            server.abort();
        }
    }
}
