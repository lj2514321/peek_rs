//! Core pure domain models for PEeK (zero IO, zero UI).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServerKind {
    Jellyfin,
    Emby,
}

impl ServerKind {
    pub fn label(self) -> &'static str {
        match self {
            ServerKind::Jellyfin => "Jellyfin",
            ServerKind::Emby => "Emby",
        }
    }

    pub fn auth_scheme(self) -> &'static str {
        match self {
            ServerKind::Jellyfin => "MediaBrowser",
            ServerKind::Emby => "Emby",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredServer {
    pub kind: ServerKind,
    pub name: String,
    pub version: String,
    pub server_id: String,
    pub api_base_uri: Url,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerProfile {
    pub id: String,
    pub kind: ServerKind,
    pub name: String,
    pub version: String,
    pub api_base_uri: Url,
    pub server_id: String,
    pub user_id: String,
    pub user_name: String,
    pub device_id: String,
}

impl ServerProfile {
    pub fn from_session(session: &AuthenticatedServer) -> Self {
        Self {
            id: server_profile_id(&session.server.server_id, &session.user_id),
            kind: session.server.kind,
            name: session.server.name.clone(),
            version: session.server.version.clone(),
            api_base_uri: session.server.api_base_uri.clone(),
            server_id: session.server.server_id.clone(),
            user_id: session.user_id.clone(),
            user_name: session.user_name.clone(),
            device_id: session.device_id.clone(),
        }
    }

    pub fn server(&self) -> DiscoveredServer {
        DiscoveredServer {
            kind: self.kind,
            name: self.name.clone(),
            version: self.version.clone(),
            server_id: self.server_id.clone(),
            api_base_uri: self.api_base_uri.clone(),
        }
    }
}

/// Active authenticated session. Note: `access_token` is never persisted in SQLite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthenticatedServer {
    pub server: DiscoveredServer,
    pub user_id: String,
    pub user_name: String,
    pub device_id: String,
    pub access_token: String,
}

impl AuthenticatedServer {
    pub fn profile_id(&self) -> String {
        server_profile_id(&self.server.server_id, &self.user_id)
    }
}

pub fn server_profile_id(server_id: &str, user_id: &str) -> String {
    format!("{server_id}::{user_id}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum MediaItemKind {
    #[default]
    Movie,
    Series,
    Season,
    Episode,
    Video,
    Audio,
    Person,
    Folder,
}

impl MediaItemKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Movie => "电影",
            Self::Series => "剧集",
            Self::Season => "季",
            Self::Episode => "单集",
            Self::Video => "视频",
            Self::Audio => "音乐",
            Self::Person => "人物",
            Self::Folder => "文件夹",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum MediaItemSource {
    #[default]
    Remote,
    Local,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MediaChapter {
    pub name: String,
    pub start_position_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MediaPerson {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub image_uri: Option<Url>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MediaStream {
    pub index: i32,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub codec: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub display_title: Option<String>,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default)]
    pub is_external: bool,
    #[serde(default)]
    pub channels: Option<i32>,
    #[serde(default)]
    pub width: Option<i32>,
    #[serde(default)]
    pub height: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MediaSourceInfo {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub container: Option<String>,
    #[serde(default)]
    pub file_size: Option<u64>,
    #[serde(default)]
    pub bitrate: Option<u64>,
    #[serde(default)]
    pub width: Option<i32>,
    #[serde(default)]
    pub height: Option<i32>,
    #[serde(default)]
    pub video_codec: Option<String>,
    #[serde(default)]
    pub video_range: Option<String>,
    #[serde(default)]
    pub audio_codec: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub protocol: Option<String>,
    #[serde(default)]
    pub requires_opening: bool,
    #[serde(default)]
    pub required_http_headers: Vec<(String, String)>,
    #[serde(default)]
    pub supports_direct_play: bool,
    #[serde(default)]
    pub supports_direct_stream: bool,
    #[serde(default)]
    pub supports_transcoding: bool,
    #[serde(default)]
    pub streams: Vec<MediaStream>,
}

impl MediaSourceInfo {
    pub fn resolution_label(&self) -> &'static str {
        let max_dim = self.width.unwrap_or(0).max(self.height.unwrap_or(0));
        let h = self.height.unwrap_or(0);
        if max_dim >= 3600 || h >= 2000 {
            "4K"
        } else if max_dim >= 1800 || h >= 1000 {
            "1080P"
        } else if max_dim >= 1200 || h >= 700 {
            "720P"
        } else if h > 0 {
            "SD"
        } else {
            ""
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MediaItem {
    pub id: String,
    pub name: String,
    pub kind: MediaItemKind,
    #[serde(default)]
    pub overview: Option<String>,
    #[serde(default)]
    pub production_year: Option<i32>,
    #[serde(default)]
    pub run_time_ms: Option<u64>,
    #[serde(default)]
    pub image_tag: Option<String>,
    #[serde(default)]
    pub image_uri: Option<Url>,
    #[serde(default)]
    pub backdrop_uri: Option<Url>,
    #[serde(default)]
    pub chapters: Vec<MediaChapter>,
    #[serde(default)]
    pub people: Vec<MediaPerson>,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub community_rating: Option<f64>,
    #[serde(default)]
    pub official_rating: Option<String>,
    #[serde(default)]
    pub tagline: Option<String>,
    #[serde(default)]
    pub series_name: Option<String>,
    #[serde(default)]
    pub index_number: Option<i32>,
    #[serde(default)]
    pub parent_index_number: Option<i32>,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub series_id: Option<String>,
    #[serde(default)]
    pub collection_type: Option<String>,
    #[serde(default)]
    pub source: MediaItemSource,
    #[serde(default)]
    pub source_path: Option<String>,
    #[serde(default)]
    pub file_size: Option<u64>,
    #[serde(default)]
    pub date_modified: Option<String>,
    #[serde(default)]
    pub played: bool,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub resume_position_ms: u64,
    #[serde(default)]
    pub provider_ids: BTreeMap<String, String>,
    #[serde(default)]
    pub video_codec: Option<String>,
    #[serde(default)]
    pub container: Option<String>,
    #[serde(default)]
    pub width: Option<i32>,
    #[serde(default)]
    pub height: Option<i32>,
    #[serde(default)]
    pub bitrate: Option<u64>,
    #[serde(default)]
    pub media_sources: Vec<MediaSourceInfo>,
}

impl MediaItem {
    pub fn is_local(&self) -> bool {
        self.source == MediaItemSource::Local
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaPage<T> {
    pub items: Vec<T>,
    pub total_count: usize,
    pub start_index: usize,
}

impl<T> MediaPage<T> {
    pub fn has_more(&self) -> bool {
        self.start_index + self.items.len() < self.total_count
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum MediaLibrarySort {
    #[default]
    SortName,
    DateCreatedDesc,
    PremiereDateDesc,
    CommunityRatingDesc,
    Random,
}

impl MediaLibrarySort {
    pub fn query_params(self) -> (&'static str, &'static str) {
        match self {
            Self::SortName => ("SortName", "Ascending"),
            Self::DateCreatedDesc => ("DateCreated", "Descending"),
            Self::PremiereDateDesc => ("PremiereDate", "Descending"),
            Self::CommunityRatingDesc => ("CommunityRating", "Descending"),
            Self::Random => ("Random", "Ascending"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum MediaLibraryKindFilter {
    #[default]
    All,
    Movie,
    Series,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum MediaLibraryStatusFilter {
    #[default]
    All,
    Unplayed,
    Played,
    Resumable,
    Favorite,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MediaLibraryQuery {
    pub parent_id: Option<String>,
    pub search_term: Option<String>,
    pub sort: MediaLibrarySort,
    pub kind_filter: MediaLibraryKindFilter,
    pub status_filter: MediaLibraryStatusFilter,
    pub year: Option<i32>,
    pub start_index: usize,
    pub limit: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalMediaLibrary {
    pub id: String,
    pub name: String,
    pub path: String,
    pub added_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum PlaybackBitrate {
    #[default]
    Original,
    Mbps120,
    Mbps80,
    Mbps40,
    Mbps20,
    Mbps10,
    Mbps5,
}

impl PlaybackBitrate {
    pub fn bits_per_second(self) -> u64 {
        match self {
            Self::Original => 160_000_000,
            Self::Mbps120 => 120_000_000,
            Self::Mbps80 => 80_000_000,
            Self::Mbps40 => 40_000_000,
            Self::Mbps20 => 20_000_000,
            Self::Mbps10 => 10_000_000,
            Self::Mbps5 => 5_000_000,
        }
    }

    pub const ALL: [Self; 7] = [
        Self::Original,
        Self::Mbps120,
        Self::Mbps80,
        Self::Mbps40,
        Self::Mbps20,
        Self::Mbps10,
        Self::Mbps5,
    ];

    /// Short badge text shown inside the player's method badge (`quality.compactLabel`).
    pub fn compact_label(self) -> &'static str {
        match self {
            Self::Original => "原画",
            Self::Mbps120 => "120M",
            Self::Mbps80 => "80M",
            Self::Mbps40 => "40M",
            Self::Mbps20 => "20M",
            Self::Mbps10 => "10M",
            Self::Mbps5 => "5M",
        }
    }

    /// Row label for the quality sheet (`PlaybackQualitySheet`).
    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "原画优先",
            Self::Mbps120 => "超高画质",
            Self::Mbps80 => "4K 超清",
            Self::Mbps40 => "高画质",
            Self::Mbps20 => "平衡",
            Self::Mbps10 => "流畅",
            Self::Mbps5 => "节省流量",
        }
    }

    pub fn description(self) -> String {
        match self {
            Self::Original => "最高 160 Mbps · 不触发转码".to_string(),
            other => format!("{} Mbps · 超出部分由服务器转码", other.bits_per_second() / 1_000_000),
        }
    }
}

impl PlaybackMethod {
    /// Mono badge text in the player top bar (`_MethodBadge.methodLabel`).
    pub fn badge_label(self) -> &'static str {
        match self {
            Self::DirectPlay => "DIRECT PLAY",
            Self::DirectStream => "DIRECT STREAM",
            Self::Transcode => "TRANSCODE",
            Self::LocalFile | Self::LocalStrm => "本地直放",
        }
    }

    pub fn is_local(self) -> bool {
        matches!(self, Self::LocalFile | Self::LocalStrm)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum HardwareDecodingMode {
    #[default]
    Automatic,
    Software,
}

impl HardwareDecodingMode {
    pub fn mpv_value(self) -> &'static str {
        match self {
            Self::Automatic => "auto-safe",
            Self::Software => "no",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum AppThemePreset {
    #[default]
    MorandiLightSage,
    ChampagneCinema,
    MonochromeCinema,
}

impl AppThemePreset {
    pub fn is_light(self) -> bool {
        matches!(self, Self::MorandiLightSage)
    }
}

pub const CARD_WIDTH_MIN: f32 = 116.0;
pub const CARD_WIDTH_MAX: f32 = 260.0;
pub const CARD_WIDTH_DEFAULT: f32 = 168.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackSettings {
    #[serde(default)]
    pub max_streaming_bitrate: PlaybackBitrate,
    #[serde(default)]
    pub hardware_decoding_mode: HardwareDecodingMode,
    #[serde(default = "default_long_press_speed")]
    pub long_press_speed: f64,
    #[serde(default)]
    pub theme_preset: AppThemePreset,
    #[serde(default = "default_card_width_px")]
    pub card_width_px: f32,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    #[serde(default)]
    pub skipped_update_version: Option<String>,
    #[serde(default)]
    pub github_mirror_prefix: String,
}

fn default_long_press_speed() -> f64 {
    2.0
}

fn default_card_width_px() -> f32 {
    CARD_WIDTH_DEFAULT
}

fn default_true() -> bool {
    true
}

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self {
            max_streaming_bitrate: PlaybackBitrate::Original,
            hardware_decoding_mode: HardwareDecodingMode::Automatic,
            long_press_speed: 2.0,
            theme_preset: AppThemePreset::MorandiLightSage,
            card_width_px: CARD_WIDTH_DEFAULT,
            auto_check_updates: true,
            skipped_update_version: None,
            github_mirror_prefix: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlaybackMethod {
    DirectPlay,
    DirectStream,
    Transcode,
    LocalFile,
    LocalStrm,
}

#[derive(Clone, PartialEq, Eq)]
pub struct PlaybackPlan {
    pub item_id: String,
    pub media_source_id: Option<String>,
    pub play_session_id: Option<String>,
    pub method: PlaybackMethod,
    pub stream_url: String,
    pub http_headers: Vec<(String, String)>,
    pub start_position_ms: u64,
    pub hwdec: HardwareDecodingMode,
    pub is_remote: bool,
}

impl std::fmt::Debug for PlaybackPlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // A signed stream URL and its request headers can contain credentials.
        f.debug_struct("PlaybackPlan")
            .field("method", &self.method)
            .field("start_position_ms", &self.start_position_ms)
            .field("hwdec", &self.hwdec)
            .field("is_remote", &self.is_remote)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Error)]
pub enum MediaLibraryError {
    #[error("会话已失效，请重新登录")]
    Unauthorized,
    #[error("未找到资源: {0}")]
    NotFound(String),
    #[error("网络请求失败: {0}")]
    Network(String),
    #[error("服务端返回异常 ({status}): {message}")]
    Http { status: u16, message: String },
    #[error("数据解析失败: {0}")]
    Parse(String),
    #[error("路径越界或不存在: {0}")]
    InvalidPath(String),
}
