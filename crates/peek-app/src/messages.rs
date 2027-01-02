use iced::widget::image::Handle;
use peek_domain::{
    AppThemePreset, AuthenticatedServer, DiscoveredServer, HardwareDecodingMode,
    LocalMediaLibrary, MediaItem, MediaLibraryKindFilter, MediaLibrarySort,
    MediaLibraryStatusFilter, PlaybackBitrate, ServerProfile,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Home,
    Library,
    Favorites,
    Actors,
    Local,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsSection {
    #[default]
    Appearance,
    Playback,
    Account,
    Storage,
    Updates,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsMenu { HardwareDecoding, Bitrate }

impl SettingsMenu {
    pub fn options(self) -> Vec<(&'static str, Message)> {
        match self {
            Self::HardwareDecoding => vec![
                ("自动 (auto-copy)", Message::SetHwdec(HardwareDecodingMode::Automatic)),
                ("兼容软解 (no)", Message::SetHwdec(HardwareDecodingMode::Software)),
            ],
            Self::Bitrate => vec![
                ("原画", Message::SetBitrate(PlaybackBitrate::Original)),
                ("40 Mbps", Message::SetBitrate(PlaybackBitrate::Mbps40)),
                ("20 Mbps", Message::SetBitrate(PlaybackBitrate::Mbps20)),
                ("10 Mbps", Message::SetBitrate(PlaybackBitrate::Mbps10)),
            ],
        }
    }

    pub fn selected(self, settings: &peek_domain::PlaybackSettings) -> usize {
        self.options().iter().position(|(_, message)| match message {
            Message::SetHwdec(mode) => *mode == settings.hardware_decoding_mode,
            Message::SetBitrate(bitrate) => *bitrate == settings.max_streaming_bitrate,
            _ => false,
        }).unwrap_or(0)
    }

    pub fn label(self, settings: &peek_domain::PlaybackSettings) -> String {
        match self {
            Self::HardwareDecoding => self.options()[self.selected(settings)].0.to_string(),
            Self::Bitrate => match settings.max_streaming_bitrate {
                PlaybackBitrate::Original => "原画".to_string(),
                PlaybackBitrate::Mbps120 => "120 Mbps".to_string(),
                PlaybackBitrate::Mbps80 => "80 Mbps".to_string(),
                PlaybackBitrate::Mbps40 => "40 Mbps".to_string(),
                PlaybackBitrate::Mbps20 => "20 Mbps".to_string(),
                PlaybackBitrate::Mbps10 => "10 Mbps".to_string(),
                PlaybackBitrate::Mbps5 => "5 Mbps".to_string(),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerPopover {
    None,
    Audio,
    Subtitles,
    Speed,
    Episodes,
    Chapters,
    Quality,
}

#[derive(Debug, Clone)]
pub enum Page {
    Tab(Tab),
    Search,
    Detail,
    PersonWorks(MediaItem),
    Player,
}

#[derive(Debug, Clone)]
pub struct LibraryShelf {
    pub title: String,
    pub items: Vec<MediaItem>,
}

#[derive(Debug, Clone)]
pub struct HomeFeed {
    pub resume: Vec<MediaItem>,
    pub shelves: Vec<LibraryShelf>,
    pub views: Vec<MediaItem>,
    pub picks: crate::recommendations::PicksResult,
}

#[derive(Clone)]
pub struct ReadyMpvSession(
    std::sync::Arc<std::sync::Mutex<Option<peek_mpv::MpvRenderSession>>>,
);

impl ReadyMpvSession {
    pub fn new(session: peek_mpv::MpvRenderSession) -> Self {
        Self(std::sync::Arc::new(std::sync::Mutex::new(Some(session))))
    }

    pub fn take(&self) -> Option<peek_mpv::MpvRenderSession> {
        self.0.lock().ok().and_then(|mut slot| slot.take())
    }
}

impl std::fmt::Debug for ReadyMpvSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let present = self
            .0
            .lock()
            .map(|slot| slot.is_some())
            .unwrap_or(false);
        f.debug_struct("ReadyMpvSession")
            .field("present", &present)
            .finish()
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    // Window chrome
    WindowDrag,
    WindowMinimize,
    WindowToggleMaximize,
    WindowClose,
    WindowRawId(u64),
    WindowMoved,
    WindowUnfocused,
    WindowResized(iced::Size),
    WindowScaleFactor(f32),

    // Navigation & Shell Overlays
    SwitchTab(Tab),
    ToggleCompactDock,
    OpenSearch,
    ToggleSearchDropdown,
    OpenShortcutsModal,
    OpenContextMenu(MediaItem),
    OpenConfirmRemoveLocal { id: String, name: String },
    ConfirmRemoveLocal,
    CloseOverlays,
    OpenDetail(MediaItem, Option<crate::motion::PosterAnchor>),
    OpenPersonWorks(MediaItem),
    GoBack,

    // Auth / Servers / Quick Connect
    ServerUrlChanged(String),
    UsernameChanged(String),
    PasswordChanged(String),
    DiscoverServer,
    ServerDiscovered(Result<DiscoveredServer, String>),
    SignIn,
    SignedIn(Result<AuthenticatedServer, String>),
    QuickConnectStart,
    QuickConnectStarted(u64, Result<(String, String), String>),
    QuickConnectTick,
    QuickConnectPolled(u64, Result<bool, String>),
    QuickConnectAuthDone(u64, Result<AuthenticatedServer, String>),
    QuickConnectCancel,
    SwitchSavedAccount(ServerProfile),
    SignOut,
    SessionExpired,

    // Home
    HomeLoaded(u64, Result<HomeFeed, String>),
    RefreshHome,
    CheckDailyPicks,
    ShufflePicks,
    PicksLoaded(u64, crate::recommendations::PicksResult),
    PicksTimeout(std::time::Instant),
    HeroStep(i8),
    HeroAutoTick,
    HeroHover(bool),

    // Library (with card sizing & bulk multi-select)
    LibrarySelectView(Option<String>),
    LibraryToggleSortMenu,
    LibraryOpenFilterDialog,
    LibraryFilterDraftKind(MediaLibraryKindFilter),
    LibraryFilterDraftStatus(MediaLibraryStatusFilter),
    LibraryFilterDraftYear(String),
    LibraryFilterDraftSearch(String),
    LibraryFilterResetDraft,
    LibraryFilterApplyDraft,
    LibraryBreadcrumbSelect(usize),
    LibrarySetSort(MediaLibrarySort),
    LibrarySetKind(MediaLibraryKindFilter),
    LibrarySetStatus(MediaLibraryStatusFilter),
    SetCardWidth(f32),
    SetCardWidthPreset(f32),
    StepCardWidth(i8),
    CommitCardWidth,
    ResetCardWidth,
    LibraryToggleBulkMode,
    LibraryToggleSelect(String),
    LibrarySelectAll,
    LibraryBulkFavorite(bool),
    LibraryBulkPlayed(bool),
    LibraryBulkDone(Result<String, String>),
    LibraryYearChanged(String),
    LibrarySearchChanged(String),
    LibraryApplyFilters,
    LibraryClearFilters,
    LibraryLoadMore,
    LibraryLoaded(crate::library_cache::Ticket, Result<(Vec<MediaItem>, usize), String>),

    // Search
    SearchInputChanged(String),
    SearchSubmit,
    SearchPickHistory(String),
    SearchLoaded(Result<Vec<MediaItem>, String>),

    // Favorites
    FavoritesLoaded(Result<Vec<MediaItem>, String>),
    ToggleFavorite(MediaItem),
    FavoriteToggled(Result<(String, bool), String>),
    UndoUnfavorite,

    // Actors / Person works
    ActorsLoaded(Result<(Vec<MediaItem>, usize, bool), String>),
    ActorsLoadMore,
    PersonWorksLoaded(Result<Vec<MediaItem>, String>),

    // Detail + Similar
    DetailLoaded(Result<(MediaItem, Vec<MediaItem>, Vec<MediaItem>), String>),
    SimilarLoaded(Result<Vec<MediaItem>, String>),
    DetailTogglePlayed,
    PlayedToggled(Result<(String, bool), String>),
    DetailSelectSeason(String),
    DetailSelectMediaSource(String),
    DetailToggleOverviewExpanded,
    DetailPlayFromStart(MediaItem),
    DetailPlayAt { item: MediaItem, start_ms: u64 },
    DetailSearchTag(String),
    EpisodesLoaded(Result<Vec<MediaItem>, String>),
    TriggerPlayPlaceholder(MediaItem),
    PlaybackPlanReady {
        request_id: u64,
        result: Result<(MediaItem, peek_domain::PlaybackPlan, &'static str), String>,
        resolve_ms: u64,
    },
    MpvSessionReady {
        request_id: u64,
        result: Result<ReadyMpvSession, String>,
        init_ms: u64,
        initial_size: Option<(u32, u32)>,
    },
    PlayerRetry,
    PlayerTogglePause,
    PlayerSeekDelta(f64),
    PlayerSeekPreview(u64),
    PlayerSeekCommit,
    PlayerSeekAbsMs(u64),
    PlayerSetVolume(f64),
    PlayerAdjustVolume(f64),
    PlayerToggleMute,
    PlayerSetSpeed(f64),
    PlayerTogglePopover(PlayerPopover),
    PlayerSelectAudio(i64),
    PlayerSelectSub(Option<i64>),
    PlayerPlayEpisode(MediaItem),
    PlayerToggleDiagnostics,
    PlayerToggleFullscreen,
    PlayerVideoClicked,
    PlayerEscape,
    PlayerWakeHud,
    PlayerSeekHover(Option<u64>),
    PlayerSeekChapter(usize),
    PlayerTopBarPressed,
    PlayerTopBarReleased,
    PlayerTick,
    PlayerFrameTick,
    PlayerStop,

    // Local library & STRM
    LocalNewNameChanged(String),
    LocalNewPathChanged(String),
    LocalPickFolder,
    LocalFolderPicked(Result<Option<String>, String>),
    LocalAddLibrary,
    LocalRemoveLibrary(String),
    LocalOpenRoot(LocalMediaLibrary),
    LocalOpenFolder(String),
    LocalNavigateUp,
    LocalResolveStrm(String),

    // Settings
    SettingsSelectSection(SettingsSection),
    SettingsOpenMenu(SettingsMenu, iced::Rectangle),
    SettingsMenuStep(i8),
    SettingsMenuConfirm,
    SettingsToggleAdvanced(SettingsSection),
    SetThemePreset(AppThemePreset),
    SetBitrate(PlaybackBitrate),
    SetHwdec(HardwareDecodingMode),
    ClearCache,

    // Images
    ImageLoaded(String, Option<(Handle, [f32; 3])>),

    // Phase 6 UI/UX & Motion
    MotionTick,
    CursorMoved([f32; 2]),
    DockPointerLost,
    PointerPressed,
    PointerReleased,
    PageScrolled { y: f32, max_y: f32 },
    SmoothScrollWheel {
        id: &'static str,
        axis: crate::motion::ScrollAxis,
        delta_px: f32,
        max_extent: f32,
        is_wheel: bool,
    },
    ShiftModifierChanged(bool),
    CardHovered(Option<String>),
    CardPressed(Option<String>),
    RailHovered(Option<&'static str>),
    RailScroll { rail_id: &'static str, delta_x: f32 },
    RailScrolled { rail_id: &'static str, x: f32, max_x: f32 },

    // Self-update (GitHub Releases)
    UpdateCheckAuto,
    UpdateCheckManual,
    UpdateCheckResult {
        manual: bool,
        result: Result<Option<crate::updater::ReleaseInfo>, String>,
    },
    UpdateOpenModal,
    UpdateCloseModal,
    UpdateDismissBanner,
    UpdateSkipVersion(String),
    UpdateStartDownload,
    UpdateProgressTick,
    UpdateCancelDownload,
    UpdateDownloadFinished(Result<(crate::updater::ReleaseInfo, std::path::PathBuf), String>),
    UpdateToggleAutoCheck,
    UpdateMirrorChanged(String),
    UpdateOpenReleasePage(Option<String>),

    // Dismiss snack / status
    ClearToast,
    ToastExpired(std::time::Instant),
}
