#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod anchor_card;
mod dock;
mod gpu_backend;
mod icons;
mod image_cache;
mod local_library;
mod library_cache;
mod messages;
mod motion;
mod recommendations;
#[cfg(test)]
mod regression_tests;
mod theme;
mod toast;
mod ui_motion;
mod updater;
mod views;
mod widgets;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use iced::keyboard::{self, key::Named, Key, Modifiers};
use iced::mouse;
use iced::widget::image::Handle;
use iced::{window, Element, Size, Subscription, Task};
use peek_api::{EmbyClient, SessionExpiryCoordinator};
use peek_domain::{
    AuthenticatedServer, DiscoveredServer, LocalMediaLibrary, MediaChapter, MediaItem,
    MediaItemKind, MediaLibraryKindFilter, MediaLibraryQuery, MediaLibrarySort,
    MediaLibraryStatusFilter, PlaybackMethod, PlaybackPlan, PlaybackSettings, ServerProfile,
    CARD_WIDTH_DEFAULT, CARD_WIDTH_MAX, CARD_WIDTH_MIN,
};
use peek_mpv::{locate_libmpv, FrameSnapshot, MpvRenderSession, TrackInfo};
use peek_storage::credentials::{delete_secret, read_secret, token_target_name, write_secret};
use peek_storage::importer::import_legacy_dir;
use peek_storage::PeekStorage;
use peek_win32::{ProcessAudioSession, SmtcMetadata, SmtcSession, WindowFrame};

use dock::tab_index;
use gpu_backend::{select_gpu_backend, BackendChoice};
use image_cache::{cache_key_for_url, load_image_rgba, prune_default_disk_cache, ImageCache};
use local_library::LibraryDraft;
use messages::{HomeFeed, LibraryShelf, Message, Page, PlayerPopover, SettingsMenu, SettingsSection, Tab};
use motion::MotionState;
use recommendations::{DailyPicks, PicksRequest, PicksResult};
use theme::PeekPalette;
use toast::Toast;
use views::player::HudAnim;
use views::ViewState;

fn load_window_icon() -> Option<window::Icon> {
    const ICON_PNG: &[u8] = include_bytes!("../../../assets/icons/peek-64.png");
    let img = image::load_from_memory_with_format(ICON_PNG, image::ImageFormat::Png).ok()?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    window::icon::from_rgba(rgba.into_raw(), w, h).ok()
}

#[cfg(all(windows, not(debug_assertions)))]
fn attach_parent_console_if_needed(wants_console: bool) {
    if !wants_console {
        return;
    }
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Console::{
        AttachConsole, GetStdHandle, ATTACH_PARENT_PROCESS, STD_OUTPUT_HANDLE,
    };
    unsafe {
        let h = GetStdHandle(STD_OUTPUT_HANDLE);
        if h.is_null() || h == INVALID_HANDLE_VALUE {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

#[cfg(not(all(windows, not(debug_assertions))))]
fn attach_parent_console_if_needed(_wants_console: bool) {}

fn main() -> iced::Result {
    let start = Instant::now();
    let smoke = std::env::args().any(|a| a == "--smoke");
    let test_player = std::env::args().any(|a| a == "--test-player");
    let debug_scroll = std::env::var_os("PEEK_DEBUG_SCROLL").is_some();
    attach_parent_console_if_needed(smoke || test_player || debug_scroll);

    // Vulkan default, DX12 automatic fallback (must run before iced initializes wgpu).
    let backend = select_gpu_backend();
    println!(
        "{{\"event\":\"gpu_backend_selected\",\"backend\":\"{}\",\"adapter\":\"{}\",\"fallback\":{},\"reason\":\"{}\"}}",
        backend.backend,
        backend.adapter_name.replace('"', "\\\""),
        backend.fallback_used,
        backend.reason
    );

    iced::application(
        move || PeekApp::boot(start, smoke, test_player, backend.clone()),
        PeekApp::update,
        PeekApp::view,
    )
    .title(|_: &PeekApp| String::from("PEeK"))
    .theme(|app: &PeekApp| PeekPalette::for_preset(app.settings.theme_preset).iced_theme())
    .default_font(theme::FONT_BODY)
    .subscription(PeekApp::subscription)
    .window(window::Settings {
        size: Size::new(1280.0, 800.0),
        min_size: Some(Size::new(720.0, 520.0)),
        decorations: false,
        exit_on_close_request: false,
        icon: load_window_icon(),
        // WindowFrame applies the design radius to the whole native window.
        platform_specific: window::settings::PlatformSpecific {
            corner_preference: window::settings::platform::CornerPreference::DoNotRound,
            ..Default::default()
        },
        ..Default::default()
    })
    .run()
}

struct PeekApp {
    client: EmbyClient,
    storage: PeekStorage,
    image_cache: ImageCache,
    image_handles: HashMap<String, Handle>,
    backend: BackendChoice,
    device_id: String,

    page: Page,
    history_stack: Vec<Page>,
    session: Option<AuthenticatedServer>,
    saved_servers: Vec<ServerProfile>,
    settings: PlaybackSettings,
    cache_count: usize,
    toast: Toast,

    // Auth
    server_url_input: String,
    discovered: Option<DiscoveredServer>,
    username_input: String,
    password_input: String,
    auth_error: Option<String>,
    auth_busy: bool,

    // Home
    home_loading: bool,
    home_generation: u64,
    daily: DailyPicks,
    resume_items: Vec<MediaItem>,
    home_shelves: Vec<LibraryShelf>,
    library_views: Vec<MediaItem>,

    // Library
    lib_parent_id: Option<String>,
    lib_path: Vec<MediaItem>,
    lib_sort: MediaLibrarySort,
    lib_kind: MediaLibraryKindFilter,
    lib_status: MediaLibraryStatusFilter,
    lib_bulk_mode: bool,
    lib_selected: HashSet<String>,
    lib_year: String,
    lib_search: String,
    lib_items: Vec<MediaItem>,
    lib_total: usize,
    lib_loading: bool,
    lib_sort_menu_open: bool,
    lib_filter_dialog_open: bool,
    lib_filter_draft_kind: MediaLibraryKindFilter,
    lib_filter_draft_status: MediaLibraryStatusFilter,
    lib_filter_draft_year: String,
    lib_filter_draft_search: String,
    lib_filter_year_error: Option<String>,
    library: library_cache::LibraryState,

    // Search
    search_input: String,
    search_history: Vec<String>,
    search_results: Vec<MediaItem>,
    search_loading: bool,

    // Favorites
    favorites: Vec<MediaItem>,
    favorites_loading: bool,
    last_unfav_id: Option<String>,

    // Actors
    actors: Vec<MediaItem>,
    actors_total: usize,
    actors_loading: bool,
    person_works: Vec<MediaItem>,

    // Detail
    detail_item: Option<MediaItem>,
    detail_seasons: Vec<MediaItem>,
    detail_episodes: Vec<MediaItem>,
    detail_similar: Vec<MediaItem>,
    detail_selected_season: Option<String>,
    detail_selected_source: Option<String>,
    detail_overview_expanded: bool,
    detail_loading: bool,

    // Local library
    local_libraries: Vec<LocalMediaLibrary>,
    local_draft: LibraryDraft,
    local_active_root: Option<LocalMediaLibrary>,
    local_current_dir: Option<String>,
    local_entries: Vec<MediaItem>,
    local_error: Option<String>,
    local_strm_preview: Option<String>,

    // In-app zero-copy Render API playback (`vo=libmpv` -> `wgpu::Texture` + SMTC + WASAPI)
    mpv_session: Option<MpvRenderSession>,
    /// Invalidates playback plans and background MPV init jobs after closing or replacing the player.
    player_request_id: u64,
    pending_playback: Option<(u64, MediaItem, PlaybackPlan)>,
    player_mpv_init_in_flight: bool,
    player_play_started: Option<Instant>,
    mpv_available: bool,
    active_plan: Option<PlaybackPlan>,
    active_item: Option<MediaItem>,
    active_title: Option<String>,
    video_frame: FrameSnapshot,
    player_paused: bool,
    player_pos_ms: u64,
    player_dur_ms: u64,
    player_seek_preview_ms: Option<u64>,
    player_volume: f64,
    player_muted: bool,
    player_prev_volume: f64,
    player_speed: f64,
    player_show_diag: bool,
    player_diag_text: String,
    player_tracks: Vec<TrackInfo>,
    player_popover: PlayerPopover,
    player_fullscreen: bool,
    /// Eased show/hide progress (`240ms` in / `160ms` out) plus the 3s auto-hide countdown.
    player_hud: HudAnim,
    player_loading_stage: Option<String>,
    player_buffer_started: Option<Instant>,
    player_error: Option<String>,
    player_last_click: Option<Instant>,
    /// Timestamp under the pointer on the timeline (hover bubble).
    player_hover_ms: Option<u64>,
    player_chapters: Vec<MediaChapter>,
    /// Demuxer buffer head in ms (secondary timeline track).
    player_buffered_ms: u64,
    /// Delivery method of the active plan (drives the top-bar method / local badge).
    player_method: Option<PlaybackMethod>,
    /// Top-bar press bookkeeping: double-click toggles maximize, and that second click must not
    /// also start a window drag.
    player_topbar_last_press: Option<Instant>,
    player_topbar_suppress_drag: bool,
    last_progress_report: Instant,
    audio_session: Option<ProcessAudioSession>,
    smtc: Option<SmtcSession>,
    window_frame: Option<WindowFrame>,
    window_size: Size,
    scale_factor: f32,

    // Phase 6 UI/UX & Motion
    motion: MotionState,
    hero_index: usize,
    hero_hovered: bool,
    poster_accent: Option<[f32; 3]>,
    compact_dock: bool,
    search_dropdown_open: bool,
    shortcuts_modal_open: bool,
    context_menu: Option<(MediaItem, [f32; 2])>,
    confirm_remove_local: Option<(String, String)>,
    qc_modal_open: bool,
    qc_request_id: u64,
    qc_secret: Option<String>,
    qc_code: Option<String>,
    qc_status: String,
    qc_busy: bool,
    current_scroll_y: f32,
    scroll_stack: Vec<f32>,
    home_rail_offsets: HashMap<&'static str, f32>,
    home_rail_max_extents: HashMap<&'static str, f32>,
    shift_held: bool,

    // Settings page 2-level navigation & session-only advanced disclosure
    settings_section: SettingsSection,
    settings_menu: Option<(SettingsMenu, iced::Rectangle)>,
    settings_menu_index: usize,
    settings_storage_advanced: bool,
    settings_updates_advanced: bool,

    // Self-update state
    update_state: updater::UpdateState,
    update_download: Option<Arc<updater::UpdateDownloadHandle>>,
}

fn preferred_video_size(item: &MediaItem, media_source_id: Option<&str>) -> Option<(u32, u32)> {
    let source = media_source_id
        .filter(|id| !id.is_empty())
        .and_then(|id| item.media_sources.iter().find(|s| s.id == id))
        .or_else(|| item.media_sources.first());
    let (w, h) = source
        .and_then(|s| s.width.zip(s.height))
        .or_else(|| item.width.zip(item.height))?;
    if w >= 16 && h >= 16 {
        Some((w as u32, h as u32))
    } else {
        None
    }
}

impl PeekApp {
    fn boot(start: Instant, smoke: bool, test_player: bool, backend: BackendChoice) -> (Self, Task<Message>) {
        let data_dir = peek_storage::data_dir()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("Data"));
        let legacy_dir = peek_storage::app_data_dir().unwrap_or_else(|| data_dir.clone());
        updater::cleanup_stale_backup();
        Self::boot_in(start, smoke, test_player, backend, data_dir, &legacy_dir)
    }

    fn boot_in(
        start: Instant, smoke: bool, test_player: bool, backend: BackendChoice,
        data_dir: PathBuf, legacy_dir: &std::path::Path,
    ) -> (Self, Task<Message>) {
        let db_path = data_dir.join("peek_rs.sqlite");
        let mut storage = PeekStorage::open(&db_path)
            .unwrap_or_else(|_| PeekStorage::open_in_memory().expect("sqlite init"));

        // The old Flutter profile is independent of the active Rust data directory.
        let import_report = import_legacy_dir(&mut storage, legacy_dir).unwrap_or_default();
        let mut settings = storage.load_playback_settings().unwrap_or_default();
        if !settings.card_width_px.is_finite() {
            settings.card_width_px = CARD_WIDTH_DEFAULT;
        } else {
            settings.card_width_px = settings
                .card_width_px
                .clamp(CARD_WIDTH_MIN, CARD_WIDTH_MAX);
        }
        let saved_servers = storage.list_servers().unwrap_or_default();
        let search_history = storage.list_search_history().unwrap_or_default();
        let local_libraries = storage.list_local_libraries().unwrap_or_default();
        let cache_count = storage.cache_count().unwrap_or(0);
        let device_id = storage
            .get_device_id()
            .ok()
            .flatten()
            .unwrap_or_else(|| {
                let id = format!("peek-rs-{}", now_millis());
                let _ = storage.set_device_id(&id);
                id
            });

        // Try restoring the most recent saved server session from Windows Credential Manager.
        let session = saved_servers.first().and_then(|prof| {
            let target = token_target_name(&prof.server_id, &prof.user_id);
            let token = read_secret(&target).ok().flatten()?;
            Some(AuthenticatedServer {
                server: prof.server(),
                user_id: prof.user_id.clone(),
                user_name: prof.user_name.clone(),
                device_id: prof.device_id.clone(),
                access_token: token,
            })
        });

        let expiry = SessionExpiryCoordinator::default();
        let client = EmbyClient::new(expiry).expect("reqwest client init");
        let image_cache = ImageCache::new(&data_dir);

        let mpv_available = locate_libmpv().is_some();
        let boot_ms = start.elapsed().as_secs_f32() * 1000.0;
        let mem = sample_memory();
        println!(
            "{{\"event\":\"peek_app_boot\",\"smoke\":{},\"boot_ms\":{:.2},\"backend\":\"{}\",\"fallback\":{},\"signed_in\":{},\"legacy_imported\":{},\"cache_count\":{},\"search_history\":{},\"local_libs\":{},\"mpv_found\":{},\"ws_mb\":{:.1},\"priv_mb\":{:.1}}}",
            smoke,
            boot_ms,
            backend.backend,
            backend.fallback_used,
            session.is_some(),
            !import_report.already_imported,
            cache_count,
            search_history.len(),
            local_libraries.len(),
            mpv_available,
            mem.0,
            mem.1
        );

        let init_palette = PeekPalette::for_preset(settings.theme_preset);
        let (init_a, init_b) = init_palette.tab_ambient_pair(0, None);
        let mut app = Self {
            client,
            storage,
            image_cache,
            image_handles: HashMap::new(),
            backend,
            device_id,
            page: Page::Tab(Tab::Home),
            history_stack: Vec::new(),
            session,
            saved_servers,
            settings,
            cache_count,
            toast: Toast::Hidden,
            server_url_input: String::new(),
            discovered: None,
            username_input: String::new(),
            password_input: String::new(),
            auth_error: None,
            auth_busy: false,
            home_loading: false,
            home_generation: 0,
            daily: DailyPicks::default(),
            resume_items: Vec::new(),
            home_shelves: Vec::new(),
            library_views: Vec::new(),
            lib_parent_id: None,
            lib_path: Vec::new(),
            lib_sort: MediaLibrarySort::SortName,
            lib_kind: MediaLibraryKindFilter::All,
            lib_status: MediaLibraryStatusFilter::All,
            lib_bulk_mode: false,
            lib_selected: HashSet::new(),
            lib_year: String::new(),
            lib_search: String::new(),
            lib_items: Vec::new(),
            lib_total: 0,
            lib_loading: false,
            lib_sort_menu_open: false,
            lib_filter_dialog_open: false,
            lib_filter_draft_kind: MediaLibraryKindFilter::All,
            lib_filter_draft_status: MediaLibraryStatusFilter::All,
            lib_filter_draft_year: String::new(),
            lib_filter_draft_search: String::new(),
            lib_filter_year_error: None,
            library: library_cache::LibraryState::default(),
            search_input: String::new(),
            search_history,
            search_results: Vec::new(),
            search_loading: false,
            favorites: Vec::new(),
            favorites_loading: false,
            last_unfav_id: None,
            actors: Vec::new(),
            actors_total: 0,
            actors_loading: false,
            person_works: Vec::new(),
            detail_item: None,
            detail_seasons: Vec::new(),
            detail_episodes: Vec::new(),
            detail_similar: Vec::new(),
            detail_selected_season: None,
            detail_selected_source: None,
            detail_overview_expanded: false,
            detail_loading: false,
            local_libraries,
            local_draft: LibraryDraft::default(),
            local_active_root: None,
            local_current_dir: None,
            local_entries: Vec::new(),
            local_error: None,
            local_strm_preview: None,
            mpv_session: None,
            player_request_id: 0,
            pending_playback: None,
            player_mpv_init_in_flight: false,
            player_play_started: None,
            mpv_available,
            active_plan: None,
            active_item: None,
            active_title: None,
            video_frame: FrameSnapshot::default(),
            player_paused: false,
            player_pos_ms: 0,
            player_dur_ms: 0,
            player_seek_preview_ms: None,
            player_volume: 85.0,
            player_muted: false,
            player_prev_volume: 85.0,
            player_speed: 1.0,
            player_show_diag: false,
            player_diag_text: String::new(),
            player_tracks: Vec::new(),
            player_popover: PlayerPopover::None,
            player_fullscreen: false,
            player_hud: HudAnim::shown(),
            player_loading_stage: None,
            player_buffer_started: None,
            player_error: None,
            player_last_click: None,
            player_hover_ms: None,
            player_chapters: Vec::new(),
            player_buffered_ms: 0,
            player_method: None,
            player_topbar_last_press: None,
            player_topbar_suppress_drag: false,
            last_progress_report: Instant::now(),
            audio_session: None,
            smtc: None,
            window_frame: None,
            window_size: Size::new(1280.0, 800.0),
            scale_factor: 1.0,
            motion: MotionState::new(init_a, init_b),
            hero_index: 0,
            hero_hovered: false,
            poster_accent: None,
            compact_dock: false,
            search_dropdown_open: false,
            shortcuts_modal_open: false,
            context_menu: None,
            confirm_remove_local: None,
            qc_modal_open: false,
            qc_request_id: 0,
            qc_secret: None,
            qc_code: None,
            qc_status: String::new(),
            qc_busy: false,
            current_scroll_y: 0.0,
            scroll_stack: Vec::new(),
            home_rail_offsets: HashMap::new(),
            home_rail_max_extents: HashMap::new(),
            shift_held: false,
            settings_section: SettingsSection::default(),
            settings_menu: None,
            settings_menu_index: 0,
            settings_storage_advanced: false,
            settings_updates_advanced: false,
            update_state: updater::UpdateState::new(updater::detect_install_kind()),
            update_download: None,
        };

        app.motion.ui = ui_motion::UiMotion::new(app.compact_dock, app.settings.auto_check_updates);
        app.restore_library_browse();

        let hwnd_task = window::oldest()
            .and_then(window::raw_id::<Message>)
            .map(Message::WindowRawId);
        let scale_task = window::oldest()
            .and_then(window::scale_factor)
            .map(Message::WindowScaleFactor);
        let prune_dir = app.image_cache.disk_dir().to_path_buf();
        let prune_task = Task::future(async move {
            let _ = tokio::task::spawn_blocking(move || prune_default_disk_cache(&prune_dir)).await;
        })
        .discard();

        if smoke {
            return (
                app,
                Task::batch([
                    hwnd_task,
                    scale_task,
                    Task::perform(
                        async {
                            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                        },
                        |_| Message::WindowClose,
                    ),
                ]),
            );
        }

        if test_player {
            // Offline SMPTE test frame QA mode (NO real media playback!). Seeded with fake
            // episodes / chapters / tracks so every HUD state is reachable without a server.
            app.page = Page::Player;
            app.active_title = Some("PEeK 离线测试画面 · Liquid Glass 实时折射校验".into());
            app.player_dur_ms = 142 * 60 * 1000;
            app.player_pos_ms = 754_000;
            app.player_paused = false;
            app.player_show_diag = true;
            app.player_hud = HudAnim::shown();
            app.player_hud.active_at = Instant::now() + Duration::from_secs(60);
            seed_test_player_media(&mut app);
            match MpvRenderSession::new(None) {
                Ok(sess) => {
                    sess.render_test_pattern();
                    app.video_frame = sess.mailbox().snapshot();
                    println!(
                        "{{\"event\":\"test_player_ready\",\"mode\":\"{}\",\"res\":\"{}x{}\"}}",
                        sess.transport_mode().label(),
                        app.video_frame.width,
                        app.video_frame.height
                    );
                    app.mpv_session = Some(sess);
                }
                Err(e) => {
                    app.player_error = Some(format!("libmpv Render API 初始化失败：{e}"));
                }
            }
            return (app, Task::batch([hwnd_task, scale_task]));
        }

        let mut init_tasks = vec![hwnd_task, scale_task, prune_task];
        if app.session.is_some() {
            init_tasks.push(app.load_home_task());
        }
        if app.settings.auto_check_updates {
            init_tasks.push(Task::perform(
                async {
                    tokio::time::sleep(Duration::from_secs(4)).await;
                },
                |_| Message::UpdateCheckAuto,
            ));
        }
        (app, Task::batch(init_tasks))
    }

    fn sync_window_frame(&mut self) {
        if let Some(frame) = &mut self.window_frame {
            let radius = (theme::RADIUS_WINDOW * self.scale_factor).round() as i32;
            if let Err(e) = frame.sync(self.player_fullscreen, radius) {
                eprintln!("[peek-app] Failed to update window corners: {e}");
            }
        }
    }

    fn sync_detail_poster(&mut self) {
        if matches!(self.page, Page::Detail) {
            if let Some(flight) = &mut self.motion.poster_flight {
                flight.dest = views::detail::poster_rect(self.window_size.width, self.current_scroll_y);
            }
        }
    }

    fn dock_accepts_pointer(&self) -> bool {
        matches!(self.page, Page::Tab(_))
            && !self.motion.ui.blocks_body()
            && self.motion.dock_retract.value < 0.25
            && !self.shortcuts_modal_open
            && !self.qc_modal_open
            && !self.lib_filter_dialog_open
            && !self.lib_sort_menu_open
            && self.confirm_remove_local.is_none()
            && self.context_menu.is_none()
            && !self.search_dropdown_open
    }

    fn track_dock_pointer(&mut self) {
        if !self.dock_accepts_pointer() {
            self.motion.cancel_dock_pointer();
            return;
        }
        self.motion.update_dock_pointer(self.window_size, self.compact_dock);
    }

    fn update(&mut self, msg: Message) -> Task<Message> {
        let task = self.update_inner(msg);
        self.motion.reveal_scope = match &self.page {
            Page::Tab(Tab::Library) => format!("library/{}", self.library.key),
            Page::Tab(tab) => format!("{tab:?}"),
            Page::PersonWorks(person) => format!("person/{}", person.id),
            Page::Search => "search".into(),
            Page::Detail => "detail".into(),
            Page::Player => "player".into(),
        };
        self.sync_ui_motion(Instant::now());
        task
    }

    fn sync_ui_motion(&mut self, now: Instant) {
        let ui = &mut self.motion.ui;
        ui.section.select(self.settings_section, now);
        for (i, tween) in ui.nav.iter_mut().enumerate() {
            tween.retarget(if i == ui_motion::section_index(self.settings_section) { 1.0 } else { 0.0 }, ui_motion::MICRO, now);
        }
        for (tween, on, seconds) in [
            (&mut ui.compact_dock, self.compact_dock, ui_motion::MICRO),
            (&mut ui.auto_check, self.settings.auto_check_updates, ui_motion::MICRO),
            (&mut ui.storage_advanced, self.settings_storage_advanced, ui_motion::DISCLOSURE),
            (&mut ui.updates_advanced, self.settings_updates_advanced, ui_motion::DISCLOSURE),
        ] { tween.retarget(if on { 1.0 } else { 0.0 }, seconds, now); }
        ui.search.set(self.search_dropdown_open.then_some(()), now);
        ui.shortcuts.set(self.shortcuts_modal_open.then_some(()), now);
        ui.sort.set(self.lib_sort_menu_open.then_some(()), now);
        ui.filter.set(self.lib_filter_dialog_open.then_some(()), now);
        ui.update.set(self.update_state.modal_open.then_some(()), now);
        ui.settings_menu.set(self.settings_menu, now);
        ui.context.reconcile(self.context_menu.as_ref(), now);
        ui.confirm.reconcile(self.confirm_remove_local.as_ref(), now);
        ui.quick_connect.set(self.qc_modal_open.then(|| ui_motion::QuickConnectVisual {
            code: self.qc_code.clone(), status: self.qc_status.clone(), busy: self.qc_busy,
        }), now);
        ui.toast.set(self.toast.text().map(str::to_owned), now);
    }

    fn update_inner(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::WindowDrag => return window::oldest().and_then(window::drag),
            Message::WindowMinimize => {
                return window::oldest().and_then(|id| window::minimize(id, true));
            }
            Message::WindowToggleMaximize => {
                return window::oldest().and_then(window::toggle_maximize);
            }
            Message::WindowClose => {
                if let Some(frame) = &self.window_frame {
                    frame.hide_for_exit();
                }
                self.persist_library_browse();
                self.release_player_session();
                return iced::exit();
            }
            Message::WindowRawId(raw) => {
                if raw != 0 {
                    let hwnd = raw as isize;
                    self.window_frame = Some(WindowFrame::new(hwnd));
                    self.sync_window_frame();
                    if self.smtc.is_none() {
                        self.smtc = SmtcSession::create_for_hwnd(hwnd);
                    }
                    println!(
                        "{{\"event\":\"window_hwnd_ready\",\"hwnd_nonzero\":true,\"smtc_bound\":{}}}",
                        self.smtc.is_some()
                    );
                }
            }
            Message::WindowMoved => self.sync_window_frame(),
            Message::WindowUnfocused => {
                self.shift_held = false;
                self.settings_menu = None;
                self.context_menu = None;
                self.search_dropdown_open = false;
                self.lib_sort_menu_open = false;
            }
            Message::WindowResized(size) => {
                self.window_size = size;
                self.settings_menu = None;
                self.motion.cancel_dock_pointer();
                self.sync_detail_poster();
                self.sync_window_frame();
            }
            Message::WindowScaleFactor(sf) => {
                self.settings_menu = None;
                if sf.is_finite() && sf > 0.0 {
                    self.scale_factor = sf;
                    self.sync_window_frame();
                }
            }

            Message::SwitchTab(tab) => {
                self.settings_menu = None;
                if matches!(self.page, Page::Player) {
                    let stopped = self.update(Message::PlayerStop);
                    let navigate = self.update(Message::SwitchTab(tab));
                    return Task::batch([stopped, navigate]);
                }
                if matches!(self.page, Page::Tab(cur) if cur == tab) {
                    return Task::none();
                }
                if matches!(self.page, Page::Tab(Tab::Library)) { self.persist_library_browse(); }
                let from_idx = self.motion.dock_active_slot;
                let to_idx = tab_index(tab);
                let pal = PeekPalette::for_preset(self.settings.theme_preset);
                let (ga, gb) = pal.tab_ambient_pair(to_idx, self.poster_accent);
                self.motion.start_tab_transition(from_idx, to_idx, ga, gb);
                self.history_stack.clear();
                self.scroll_stack.clear();
                self.home_rail_offsets.clear();
                self.home_rail_max_extents.clear();
                self.motion.rail_springs.clear();
                self.motion.rail_hover_id = None;
                self.motion.main_scroll.jump_to(0.0);
                self.current_scroll_y = 0.0;
                self.hero_hovered = false;
                self.motion.queued_hero_step = 0;
                self.page = Page::Tab(tab);
                let reset_scroll = iced::widget::operation::scroll_to(
                    iced::widget::Id::new("main_scroll"),
                    iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: 0.0 },
                );
                let load_task = match tab {
                    Tab::Home if self.session.is_some() && self.daily.day.is_empty() => {
                        self.load_home_task()
                    }
                    Tab::Home => self.check_daily_picks(),
                    Tab::Library if self.session.is_some() => {
                        self.load_library_task(false)
                    }
                    Tab::Favorites if self.session.is_some() => self.load_favorites_task(),
                    Tab::Actors if self.session.is_some() && self.actors.is_empty() => {
                        self.load_actors_task(false)
                    }
                    _ => Task::none(),
                };
                return if tab == Tab::Library { load_task } else { Task::batch([reset_scroll, load_task]) };
            }
            Message::ToggleCompactDock => {
                self.compact_dock = !self.compact_dock;
                self.motion.cancel_dock_pointer();
                self.track_dock_pointer();
            }
            Message::ToggleSearchDropdown => {
                self.search_dropdown_open = !self.search_dropdown_open;
                self.context_menu = None;
                self.shortcuts_modal_open = false;
                if self.search_dropdown_open {
                    // The top-bar capsule is the search input; focus it once it is mounted.
                    return iced::widget::operation::focus(iced::widget::Id::new(
                        crate::views::shell::SEARCH_INPUT_ID,
                    ));
                }
            }
            Message::OpenShortcutsModal => {
                self.shortcuts_modal_open = true;
                self.search_dropdown_open = false;
                self.context_menu = None;
            }
            Message::OpenContextMenu(item) => {
                self.context_menu = Some((item, self.motion.cursor_pos));
                self.search_dropdown_open = false;
            }
            Message::OpenConfirmRemoveLocal { id, name } => {
                self.confirm_remove_local = Some((id, name));
            }
            Message::ConfirmRemoveLocal => {
                if let Some((id, _)) = self.confirm_remove_local.take() {
                    let _ = self.storage.remove_local_library(&id);
                    self.local_libraries = self.storage.list_local_libraries().unwrap_or_default();
                    self.toast = Toast::status("已移除本地媒体库索引（原文件未删除）");
                }
            }
            Message::CloseOverlays => {
                self.settings_menu = None;
                self.qc_request_id = self.qc_request_id.wrapping_add(1);
                self.qc_modal_open = false;
                self.qc_secret = None;
                self.qc_code = None;
                self.qc_busy = false;
                self.search_dropdown_open = false;
                self.shortcuts_modal_open = false;
                self.context_menu = None;
                self.confirm_remove_local = None;
                self.lib_sort_menu_open = false;
                self.lib_filter_dialog_open = false;
                if !matches!(self.update_state.status, updater::UpdateStatus::Installing(_)) {
                    self.update_state.modal_open = false;
                }
            }
            Message::OpenSearch => {
                self.search_dropdown_open = false;
                let pal = PeekPalette::for_preset(self.settings.theme_preset);
                let (ga, gb) = pal.tab_ambient_pair(1, self.poster_accent);
                let origin = [
                    (self.motion.cursor_pos[0] / self.window_size.width.max(1.0)).clamp(0.05, 0.95),
                    (self.motion.cursor_pos[1] / self.window_size.height.max(1.0)).clamp(0.05, 0.95),
                ];
                self.motion.start_radial_transition(origin, ga, gb, true);
                self.push_page(Page::Search);
            }
            Message::OpenDetail(item, anchor) => {
                let id = item.id.clone();
                let is_local = item.is_local();
                let img_key = item.image_uri.as_ref().map(cache_key_for_url);
                let handle = img_key
                    .as_ref()
                    .and_then(|k| self.image_handles.get(k).cloned());
                let accent = img_key
                    .as_ref()
                    .and_then(|k| self.image_cache.accent_for(k))
                    .or(self.poster_accent);
                let pal = PeekPalette::for_preset(self.settings.theme_preset);
                let (ga, gb) = pal.tab_ambient_pair(0, accent);

                if let Some(anchor) = anchor {
                    let win_w = self.window_size.width.max(1.0);
                    self.motion.start_detail_flight(
                        id.clone(),
                        handle,
                        item.name.clone(),
                        anchor,
                        views::detail::poster_rect(win_w, 0.0),
                        win_w,
                        self.window_size.height.max(1.0),
                        ga,
                        gb,
                    );
                } else {
                    self.motion.start_radial_transition([0.5, 0.5], ga, gb, true);
                }

                // Remember source page scroll offset and reset Detail scroll to top so dest slot is exact!
                self.scroll_stack.push(self.current_scroll_y);
                self.current_scroll_y = 0.0;
                self.motion.main_scroll.jump_to(0.0);
                self.motion.rail_hover_id = None;
                let reset_scroll = iced::widget::operation::scroll_to(
                    iced::widget::Id::new("main_scroll"),
                    iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: 0.0 },
                );

                let mut init_tasks = vec![reset_scroll];
                if let Some(bd) = item.backdrop_uri.clone() {
                    if let Some(t) = self.queue_url_image(&bd, 1200) {
                        init_tasks.push(t);
                    }
                }
                self.detail_selected_source = item.media_sources.first().map(|s| s.id.clone());
                self.detail_overview_expanded = false;
                self.detail_item = Some(item);
                self.detail_seasons.clear();
                self.detail_episodes.clear();
                self.detail_similar.clear();
                self.detail_selected_season = None;
                self.context_menu = None;
                self.search_dropdown_open = false;
                self.push_page(Page::Detail);
                if !is_local {
                    if let Some(sess) = self.session.clone() {
                        self.detail_loading = true;
                        let client = self.client.clone();
                        let sess_sim = sess.clone();
                        let client_sim = self.client.clone();
                        let id_sim = id.clone();
                        let fetch = Task::perform(
                            async move {
                                let detail = client
                                    .fetch_item_detail(&sess, &id)
                                    .await
                                    .map_err(|e| e.to_string())?;
                                let (seasons, episodes) = if detail.kind == MediaItemKind::Series {
                                    let s = client
                                        .fetch_seasons(&sess, &id)
                                        .await
                                        .unwrap_or_default();
                                    let first = s.first().map(|x| x.id.as_str());
                                    let e = client
                                        .fetch_episodes(&sess, &id, first)
                                        .await
                                        .unwrap_or_default();
                                    (s, e)
                                } else {
                                    (Vec::new(), Vec::new())
                                };
                                Ok((detail, seasons, episodes))
                            },
                            Message::DetailLoaded,
                        );
                        let fetch_sim = Task::perform(
                            async move {
                                client_sim
                                    .fetch_similar_items(&sess_sim, &id_sim, 12)
                                    .await
                                    .map_err(|e| e.to_string())
                            },
                            Message::SimilarLoaded,
                        );
                        init_tasks.push(fetch);
                        init_tasks.push(fetch_sim);
                        return Task::batch(init_tasks);
                    }
                }
                return Task::batch(init_tasks);
            }
            Message::OpenPersonWorks(person) => {
                let pid = person.id.clone();
                let pal = PeekPalette::for_preset(self.settings.theme_preset);
                let (ga, gb) = pal.tab_ambient_pair(3, self.poster_accent);
                let origin = [
                    (self.motion.cursor_pos[0] / self.window_size.width.max(1.0)).clamp(0.05, 0.95),
                    (self.motion.cursor_pos[1] / self.window_size.height.max(1.0)).clamp(0.05, 0.95),
                ];
                self.motion.start_radial_transition(origin, ga, gb, true);
                self.person_works.clear();
                self.push_page(Page::PersonWorks(person));
                if let Some(sess) = self.session.clone() {
                    let client = self.client.clone();
                    return Task::perform(
                        async move {
                            client
                                .fetch_person_works(&sess, &pid, 48)
                                .await
                                .map_err(|e| e.to_string())
                        },
                        Message::PersonWorksLoaded,
                    );
                }
            }
            Message::GoBack => {
                if matches!(self.page, Page::Player) {
                    return self.update(Message::PlayerStop);
                }
                let target_page = self.history_stack.pop().unwrap_or(Page::Tab(Tab::Home));
                let restore_y = self.scroll_stack.pop().unwrap_or(0.0);
                self.current_scroll_y = restore_y;
                self.motion.main_scroll.jump_to(restore_y);
                self.motion.rail_hover_id = None;
                let returning_to_tab = matches!(target_page, Page::Tab(_));
                let t_idx = match &target_page {
                    Page::Tab(t) => tab_index(*t),
                    _ => 0,
                };
                let pal = PeekPalette::for_preset(self.settings.theme_preset);
                let (ga, gb) = pal.tab_ambient_pair(t_idx, self.poster_accent);
                self.motion.start_reverse_flight(
                    returning_to_tab,
                    self.window_size.width,
                    self.window_size.height,
                    ga,
                    gb,
                );
                self.page = target_page;
                if matches!(self.page, Page::Tab(Tab::Library)) {
                    self.library.scroll = restore_y;
                    return self.load_library_task(false);
                }
                let restore_main = iced::widget::operation::scroll_to(
                    iced::widget::Id::new("main_scroll"),
                    iced::widget::scrollable::AbsoluteOffset {
                        x: 0.0,
                        y: restore_y,
                    },
                );
                if matches!(self.page, Page::Tab(Tab::Home)) {
                    let rails = self.home_rail_offsets.iter().map(|(&rail_id, &x)| {
                        iced::widget::operation::scroll_to(
                            iced::widget::Id::new(rail_id),
                            iced::widget::scrollable::AbsoluteOffset { x, y: 0.0 },
                        )
                    });
                    return Task::batch(std::iter::once(restore_main).chain(rails));
                }
                return restore_main;
            }

            // Auth
            Message::ServerUrlChanged(s) => self.server_url_input = s,
            Message::UsernameChanged(s) => self.username_input = s,
            Message::PasswordChanged(s) => self.password_input = s,
            Message::DiscoverServer => {
                let url = self.server_url_input.trim().to_string();
                if url.is_empty() {
                    return Task::none();
                }
                self.auth_busy = true;
                self.auth_error = None;
                let client = self.client.clone();
                return Task::perform(
                    async move {
                        client
                            .discover_server(&url)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    Message::ServerDiscovered,
                );
            }
            Message::ServerDiscovered(res) => {
                self.auth_busy = false;
                match res {
                    Ok(srv) => self.discovered = Some(srv),
                    Err(e) => self.auth_error = Some(e),
                }
            }
            Message::SignIn => {
                let Some(srv) = self.discovered.clone() else {
                    return Task::none();
                };
                self.auth_busy = true;
                self.auth_error = None;
                let client = self.client.clone();
                let u = self.username_input.clone();
                let p = self.password_input.clone();
                let dev = self.device_id.clone();
                return Task::perform(
                    async move {
                        client
                            .authenticate(&srv, &u, &p, &dev)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    Message::SignedIn,
                );
            }
            Message::SignedIn(res) => {
                self.auth_busy = false;
                self.password_input.clear();
                match res {
                    Ok(sess) => {
                        let prof = ServerProfile::from_session(&sess);
                        let _ = self.storage.upsert_server(&prof);
                        let target = token_target_name(&prof.server_id, &prof.user_id);
                        let _ = write_secret(&target, &sess.access_token);
                        self.saved_servers = self.storage.list_servers().unwrap_or_default();
                        self.reset_home();
                        self.session = Some(sess);
                        self.toast = Toast::status("登录成功");
                        return self.load_home_task();
                    }
                    Err(e) => self.auth_error = Some(e),
                }
            }
            Message::SwitchSavedAccount(prof) => {
                let target = token_target_name(&prof.server_id, &prof.user_id);
                if let Ok(Some(token)) = read_secret(&target) {
                    self.reset_home();
                    self.session = Some(AuthenticatedServer {
                        server: prof.server(),
                        user_id: prof.user_id,
                        user_name: prof.user_name,
                        device_id: prof.device_id,
                        access_token: token,
                    });
                    if !matches!(self.page, Page::Tab(Tab::Home)) {
                        return self.update(Message::SwitchTab(Tab::Home));
                    }
                    return self.load_home_task();
                } else {
                    self.server_url_input = prof.api_base_uri.to_string();
                    self.discovered = Some(prof.server());
                    self.username_input = prof.user_name;
                    self.auth_error = Some("凭据已失效，请重新输入密码".into());
                }
            }
            Message::SignOut => {
                if let Some(sess) = self.session.take() {
                    let target = token_target_name(&sess.server.server_id, &sess.user_id);
                    let _ = delete_secret(&target);
                }
                self.reset_home();
                self.lib_items.clear();
                self.favorites.clear();
                self.actors.clear();
                self.image_cache.clear_memory();
                self.image_handles.clear();
                self.toast = Toast::status("已退出登录");
                return self.update(Message::SwitchTab(Tab::Home));
            }
            Message::SessionExpired => {
                self.session = None;
                self.reset_home();
                self.toast = Toast::Error("会话已失效，请重新登录".into());
            }

            // Home
            Message::RefreshHome => return self.load_home_task(),
            Message::CheckDailyPicks => return self.check_daily_picks(),
            Message::ShufflePicks => return self.load_picks_task(true),
            Message::PicksLoaded(generation, result) => {
                if generation == self.home_generation {
                    return self.apply_picks(result);
                }
            }
            Message::PicksTimeout(started) => {
                if self.daily.pending.as_ref().is_some_and(|p| p.started == started) {
                    self.finish_pending_picks();
                }
            }
            Message::HomeLoaded(generation, res) => {
                if generation != self.home_generation {
                    return Task::none();
                }
                self.home_loading = false;
                match res {
                    Ok(HomeFeed { resume, shelves, views, picks }) => {
                        let picks_task = self.apply_picks(picks);
                        if generation != self.home_generation {
                            // The recommendations request may have expired this session.
                            return picks_task;
                        }
                        let mut tasks = vec![picks_task];
                        tasks.extend(self.queue_images_for(&resume, 440));
                        for shelf in &shelves {
                            tasks.extend(self.queue_images_for(&shelf.items, 440));
                        }
                        self.resume_items = resume;
                        self.home_shelves = shelves;
                        if self.lib_parent_id.is_none() {
                            if let Some(first) = views.first() {
                                self.lib_parent_id = Some(first.id.clone());
                                self.lib_path = vec![first.clone()];
                            }
                        }
                        self.library_views = views;
                        return Task::batch(tasks);
                    }
                    Err(e) => return self.handle_api_err("首页加载失败", e),
                }
            }

            // Library
            Message::LibrarySelectView(pid) => {
                self.lib_parent_id = pid.clone();
                self.lib_path = pid
                    .as_deref()
                    .and_then(|id| self.library_views.iter().find(|v| v.id == id).cloned())
                    .into_iter()
                    .collect();
                self.lib_sort_menu_open = false;
                return self.load_library_task(false);
            }
            Message::LibraryBreadcrumbSelect(idx) => {
                if idx < self.lib_path.len() {
                    self.lib_path.truncate(idx + 1);
                    self.lib_parent_id = self.lib_path.last().map(|m| m.id.clone());
                    return self.load_library_task(false);
                }
            }
            Message::LibraryToggleSortMenu => {
                self.lib_sort_menu_open = !self.lib_sort_menu_open;
                self.lib_filter_dialog_open = false;
            }
            Message::LibraryOpenFilterDialog => {
                self.lib_filter_dialog_open = true;
                self.lib_sort_menu_open = false;
                self.lib_filter_draft_kind = self.lib_kind;
                self.lib_filter_draft_status = self.lib_status;
                self.lib_filter_draft_year = self.lib_year.clone();
                self.lib_filter_draft_search = self.lib_search.clone();
                self.lib_filter_year_error = None;
            }
            Message::LibraryFilterDraftKind(k) => self.lib_filter_draft_kind = k,
            Message::LibraryFilterDraftStatus(st) => self.lib_filter_draft_status = st,
            Message::LibraryFilterDraftYear(y) => {
                self.lib_filter_draft_year = y;
                self.lib_filter_year_error = None;
            }
            Message::LibraryFilterDraftSearch(q) => self.lib_filter_draft_search = q,
            Message::LibraryFilterResetDraft => {
                self.lib_filter_draft_kind = MediaLibraryKindFilter::All;
                self.lib_filter_draft_status = MediaLibraryStatusFilter::All;
                self.lib_filter_draft_year.clear();
                self.lib_filter_draft_search.clear();
                self.lib_filter_year_error = None;
            }
            Message::LibraryFilterApplyDraft => {
                let trimmed = self.lib_filter_draft_year.trim();
                if !trimmed.is_empty() {
                    match trimmed.parse::<i32>() {
                        Ok(y) if (1888..=2027).contains(&y) => {}
                        _ => {
                            self.lib_filter_year_error = Some("请输入 1888–2027 之间的年份".into());
                            return Task::none();
                        }
                    }
                }
                self.lib_kind = self.lib_filter_draft_kind;
                self.lib_status = self.lib_filter_draft_status;
                self.lib_year = trimmed.to_string();
                self.lib_search = self.lib_filter_draft_search.clone();
                self.lib_filter_dialog_open = false;
                self.lib_filter_year_error = None;
                return self.load_library_task(false);
            }
            Message::LibrarySetSort(sort) => {
                self.lib_sort = sort;
                self.lib_sort_menu_open = false;
                return self.load_library_task(false);
            }
            Message::LibrarySetKind(kind) => {
                self.lib_kind = if self.lib_kind == kind {
                    MediaLibraryKindFilter::All
                } else {
                    kind
                };
                return self.load_library_task(false);
            }
            Message::LibrarySetStatus(st) => {
                self.lib_status = if self.lib_status == st {
                    MediaLibraryStatusFilter::All
                } else {
                    st
                };
                return self.load_library_task(false);
            }
            Message::LibraryYearChanged(y) => self.lib_year = y,
            Message::LibrarySearchChanged(q) => self.lib_search = q,
            Message::LibraryApplyFilters => return self.load_library_task(false),
            Message::LibraryClearFilters => {
                self.lib_sort = MediaLibrarySort::SortName;
                self.lib_kind = MediaLibraryKindFilter::All;
                self.lib_status = MediaLibraryStatusFilter::All;
                self.lib_year.clear();
                self.lib_search.clear();
                return self.load_library_task(false);
            }
            Message::LibraryLoadMore => return self.load_library_task(true),
            Message::LibraryLoaded(ticket, res) => return self.apply_library(ticket, res),

            // Search
            Message::SearchInputChanged(s) => self.search_input = s,
            Message::SearchPickHistory(q) => {
                self.search_input = q;
                return self.run_search_task();
            }
            Message::SearchSubmit => return self.run_search_task(),
            Message::SearchLoaded(res) => {
                self.search_loading = false;
                match res {
                    Ok(items) => {
                        let tasks = self.queue_images_for(&items, 440);
                        self.search_results = items;
                        return Task::batch(tasks);
                    }
                    Err(e) => return self.handle_api_err("搜索失败", e),
                }
            }

            // Favorites
            Message::FavoritesLoaded(res) => {
                self.favorites_loading = false;
                match res {
                    Ok(items) => {
                        let tasks = self.queue_images_for(&items, 440);
                        self.favorites = items;
                        return Task::batch(tasks);
                    }
                    Err(e) => return self.handle_api_err("收藏加载失败", e),
                }
            }
            Message::ToggleFavorite(item) => {
                let Some(sess) = self.session.clone() else {
                    return Task::none();
                };
                let new_val = !item.favorite;
                let id = item.id.clone();
                if !new_val {
                    self.last_unfav_id = Some(id.clone());
                    self.favorites.retain(|x| x.id != id);
                }
                if let Some(d) = &mut self.detail_item {
                    if d.id == id {
                        d.favorite = new_val;
                    }
                }
                let client = self.client.clone();
                return Task::perform(
                    async move {
                        client
                            .set_favorite(&sess, &id, new_val)
                            .await
                            .map_err(|e| e.to_string())?;
                        Ok((id, new_val))
                    },
                    Message::FavoriteToggled,
                );
            }
            Message::UndoUnfavorite => {
                if let (Some(id), Some(sess)) = (self.last_unfav_id.take(), self.session.clone()) {
                    let client = self.client.clone();
                    return Task::perform(
                        async move {
                            client
                                .set_favorite(&sess, &id, true)
                                .await
                                .map_err(|e| e.to_string())?;
                            Ok((id, true))
                        },
                        Message::FavoriteToggled,
                    );
                }
            }
            Message::FavoriteToggled(res) => match res {
                Ok((id, fav)) => {
                    for item in self.daily.items.iter_mut()
                        .chain(&mut self.resume_items)
                        .chain(self.home_shelves.iter_mut().flat_map(|s| &mut s.items))
                    {
                        if item.id == id {
                            item.favorite = fav;
                        }
                    }
                    self.toast = Toast::status(if fav { "已加入收藏" } else { "已取消收藏（可撤销）" });
                    if matches!(self.page, Page::Tab(Tab::Favorites)) && fav {
                        return self.load_favorites_task();
                    }
                }
                Err(e) => self.toast = Toast::Error(format!("收藏操作失败：{e}")),
            },

            // Actors / Person Works
            Message::ActorsLoadMore => return self.load_actors_task(true),
            Message::ActorsLoaded(res) => {
                self.actors_loading = false;
                match res {
                    Ok((items, total, append)) => {
                        let tasks = self.queue_images_for(&items, 400);
                        if append {
                            self.actors.extend(items);
                        } else {
                            self.actors = items;
                        }
                        self.actors_total = total;
                        return Task::batch(tasks);
                    }
                    Err(e) => return self.handle_api_err("演员加载失败", e),
                }
            }
            Message::PersonWorksLoaded(res) => match res {
                Ok(items) => {
                    let tasks = self.queue_images_for(&items, 440);
                    self.person_works = items;
                    return Task::batch(tasks);
                }
                Err(e) => self.toast = Toast::Error(format!("作品加载失败：{e}")),
            },

            // Detail
            Message::DetailLoaded(res) => {
                self.detail_loading = false;
                match res {
                    Ok((item, seasons, episodes)) => {
                        let tasks = self.queue_detail_assets(&item, &episodes);
                        self.detail_selected_source = item.media_sources.first().map(|s| s.id.clone());
                        self.detail_selected_season = seasons.first().map(|s| s.id.clone());
                        self.detail_item = Some(item);
                        self.detail_seasons = seasons;
                        self.detail_episodes = episodes;
                        return Task::batch(tasks);
                    }
                    Err(e) => return self.handle_api_err("详情加载失败", e),
                }
            }
            Message::DetailSelectMediaSource(sid) => {
                self.detail_selected_source = Some(sid);
            }
            Message::DetailToggleOverviewExpanded => {
                self.detail_overview_expanded = !self.detail_overview_expanded;
            }
            Message::DetailSearchTag(tag) => {
                self.search_input = tag;
                self.search_dropdown_open = false;
                let pal = PeekPalette::for_preset(self.settings.theme_preset);
                let (ga, gb) = pal.tab_ambient_pair(1, self.poster_accent);
                let origin = [
                    (self.motion.cursor_pos[0] / self.window_size.width.max(1.0)).clamp(0.05, 0.95),
                    (self.motion.cursor_pos[1] / self.window_size.height.max(1.0)).clamp(0.05, 0.95),
                ];
                self.motion.start_radial_transition(origin, ga, gb, true);
                if !matches!(self.page, Page::Search) {
                    self.push_page(Page::Search);
                }
                self.current_scroll_y = 0.0;
                self.motion.main_scroll.jump_to(0.0);
                let reset_scroll = iced::widget::operation::scroll_to(
                    iced::widget::Id::new("main_scroll"),
                    iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: 0.0 },
                );
                let search_task = self.run_search_task();
                return Task::batch([reset_scroll, search_task]);
            }
            Message::DetailTogglePlayed => {
                if let (Some(sess), Some(item)) = (self.session.clone(), self.detail_item.as_mut()) {
                    let new_val = !item.played;
                    item.played = new_val;
                    let id = item.id.clone();
                    let client = self.client.clone();
                    return Task::perform(
                        async move {
                            client
                                .set_played(&sess, &id, new_val)
                                .await
                                .map_err(|e| e.to_string())?;
                            Ok((id, new_val))
                        },
                        Message::PlayedToggled,
                    );
                }
            }
            Message::PlayedToggled(res) => match res {
                Ok((_, played)) => {
                    self.toast = Toast::status(if played { "已标记为观看" } else { "已标记为未看" });
                }
                Err(e) => self.toast = Toast::Error(format!("状态更新失败：{e}")),
            },
            Message::DetailSelectSeason(sid) => {
                self.detail_selected_season = Some(sid.clone());
                if let (Some(sess), Some(series)) = (self.session.clone(), self.detail_item.clone()) {
                    let client = self.client.clone();
                    return Task::perform(
                        async move {
                            client
                                .fetch_episodes(&sess, &series.id, Some(&sid))
                                .await
                                .map_err(|e| e.to_string())
                        },
                        Message::EpisodesLoaded,
                    );
                }
            }
            Message::EpisodesLoaded(res) => match res {
                Ok(eps) => {
                    let mut tasks = Vec::new();
                    for ep in &eps {
                        if let Some(u) = ep.backdrop_uri.as_ref().or(ep.image_uri.as_ref()) {
                            if let Some(t) = self.queue_url_image(u, 480) {
                                tasks.push(t);
                            }
                        }
                    }
                    self.detail_episodes = eps;
                    return Task::batch(tasks);
                }
                Err(e) => self.toast = Toast::Error(format!("剧集加载失败：{e}")),
            },
            Message::DetailPlayFromStart(item) => {
                let src = self.detail_selected_source.clone();
                return self.start_playback_task(item, Some(0), src);
            }
            Message::DetailPlayAt { item, start_ms } => {
                let src = self.detail_selected_source.clone();
                return self.start_playback_task(item, Some(start_ms), src);
            }
            Message::TriggerPlayPlaceholder(item) => {
                let src = if self.detail_item.as_ref().is_some_and(|d| d.id == item.id) {
                    self.detail_selected_source.clone()
                } else {
                    None
                };
                return self.start_playback_task(item, None, src);
            }
            Message::MpvSessionReady {
                request_id,
                result,
                init_ms,
                initial_size,
            } => {
                if request_id != self.player_request_id || !matches!(self.page, Page::Player) {
                    if let Ok(slot) = result {
                        if let Some(stale) = slot.take() {
                            return Task::future(async move {
                                let _ = tokio::task::spawn_blocking(move || drop(stale)).await;
                            })
                            .discard();
                        }
                    }
                    return Task::none();
                }
                self.player_mpv_init_in_flight = false;
                match result {
                    Ok(slot) => {
                        let Some(sess) = slot.take() else {
                            return Task::none();
                        };
                        let snap = sess.mailbox().snapshot();
                        peek_mpv::append_diagnostic_log(
                            &format!(
                                "mpv_init elapsed_ms={} mode={} init_res={}x{} ok=true",
                                init_ms,
                                sess.transport_mode().label(),
                                snap.width,
                                snap.height
                            ),
                            &[],
                        );
                        println!(
                            "{{\"event\":\"mpv_render_session_ready\",\"mode\":\"{}\",\"fallback_reason\":{:?}}}",
                            sess.transport_mode().label(),
                            sess.fallback_reason()
                        );
                        self.video_frame = snap;
                        self.mpv_session = Some(sess);
                        if let Some((pid, item, plan)) = self.pending_playback.take() {
                            if pid == request_id {
                                return self.open_resolved_plan(item, plan);
                            }
                        }
                    }
                    Err(e) => {
                        let res_label = match initial_size {
                            Some((w, h)) => format!("{w}x{h}"),
                            None => "default".into(),
                        };
                        peek_mpv::append_diagnostic_log(
                            &format!(
                                "mpv_init elapsed_ms={init_ms} mode=err init_res={res_label} ok=false"
                            ),
                            &[],
                        );
                        self.pending_playback = None;
                        self.player_loading_stage = None;
                        self.player_error = Some(format!("libmpv Render API 初始化失败：{e}"));
                        self.wake_player_hud();
                    }
                }
            }
            Message::PlaybackPlanReady {
                request_id,
                result,
                resolve_ms: _,
            } => {
                if request_id != self.player_request_id || !matches!(self.page, Page::Player) {
                    return Task::none();
                }
                if self.player_error.is_some() {
                    return Task::none();
                }
                match result {
                    Ok((item, plan, _source)) => {
                        // Immediately enter immersive Page::Player and hide floating dock.
                        if !matches!(self.page, Page::Player) {
                            self.push_page(Page::Player);
                        }
                        self.active_item = Some(item.clone());
                        self.active_title = Some(item.name.clone());
                        self.player_paused = false;
                        self.player_pos_ms = plan.start_position_ms;
                        self.player_dur_ms = item.run_time_ms.unwrap_or(0);
                        self.player_seek_preview_ms = None;
                        self.player_hover_ms = None;
                        self.player_popover = PlayerPopover::None;
                        self.player_error = None;
                        self.player_chapters = item.chapters.clone();
                        self.player_buffered_ms = plan.start_position_ms;
                        self.player_method = Some(plan.method);
                        self.wake_player_hud();

                        if self.mpv_session.is_some() {
                            return self.open_resolved_plan(item, plan);
                        }
                        let initial_size = preferred_video_size(&item, plan.media_source_id.as_deref());
                        self.pending_playback = Some((request_id, item, plan));
                        self.player_loading_stage = Some("正在初始化播放器…".into());
                        if !self.player_mpv_init_in_flight {
                            return self.spawn_mpv_init_task(request_id, initial_size);
                        }
                    }
                    Err(e) => {
                        if !matches!(self.page, Page::Player) {
                            self.push_page(Page::Player);
                        }
                        self.mpv_session = None;
                        self.pending_playback = None;
                        self.player_loading_stage = None;
                        self.player_error = Some(format!("播放计划失败：{e}"));
                        self.wake_player_hud();
                    }
                }
            }
            Message::PlayerRetry => {
                if let Some(item) = self.active_item.clone() {
                    self.player_error = None;
                    return self.update(Message::TriggerPlayPlaceholder(item));
                }
            }
            Message::PlayerTogglePause => {
                self.player_paused = !self.player_paused;
                self.wake_player_hud();
                if let Some(sess) = &self.mpv_session {
                    let _ = sess.set_paused(self.player_paused);
                }
                self.update_smtc();
                return self.report_progress_if_remote(false);
            }
            Message::PlayerSeekDelta(delta) => {
                self.wake_player_hud();
                if let Some(sess) = &self.mpv_session {
                    let _ = sess.seek_relative_sec(delta);
                }
            }
            Message::PlayerSeekPreview(ms) => {
                self.wake_player_hud();
                self.player_seek_preview_ms = Some(ms);
            }
            Message::PlayerSeekCommit => {
                self.wake_player_hud();
                if let Some(ms) = self.player_seek_preview_ms.take() {
                    return self.update(Message::PlayerSeekAbsMs(ms));
                }
            }
            Message::PlayerSeekHover(ms) => {
                // Hovering the timeline only moves the time bubble; it does not reset the
                // auto-hide countdown (the phase-two interaction rule owns that).
                self.player_hover_ms = ms;
            }
            Message::PlayerSeekChapter(idx) => {
                self.wake_player_hud();
                if let Some(ch) = self.player_chapters.get(idx) {
                    let ms = ch.start_position_ms;
                    self.player_popover = PlayerPopover::None;
                    self.player_hover_ms = None;
                    return self.update(Message::PlayerSeekAbsMs(ms));
                }
            }
            Message::PlayerTopBarPressed => {
                let now = Instant::now();
                if let Some(prev) = self.player_topbar_last_press {
                    if now.duration_since(prev) <= Duration::from_millis(320) {
                        self.player_topbar_last_press = None;
                        self.player_topbar_suppress_drag = true;
                        return self.update(Message::WindowToggleMaximize);
                    }
                }
                self.player_topbar_last_press = Some(now);
            }
            Message::PlayerTopBarReleased => {
                if self.player_topbar_suppress_drag {
                    self.player_topbar_suppress_drag = false;
                } else {
                    return self.update(Message::WindowDrag);
                }
            }
            Message::PlayerSeekAbsMs(ms) => {
                self.wake_player_hud();
                self.player_pos_ms = ms;
                if let Some(sess) = &self.mpv_session {
                    let _ = sess.seek_absolute_ms(ms);
                }
                self.update_smtc();
            }
            Message::PlayerSelectAudio(id) => {
                self.wake_player_hud();
                if let Some(sess) = &self.mpv_session {
                    let _ = sess.set_audio_track(id);
                    self.player_tracks = sess.read_tracks();
                }
                self.player_popover = PlayerPopover::None;
            }
            Message::PlayerSelectSub(id) => {
                self.wake_player_hud();
                if let Some(sess) = &self.mpv_session {
                    let _ = sess.set_subtitle_track(id);
                    self.player_tracks = sess.read_tracks();
                }
                self.player_popover = PlayerPopover::None;
            }
            Message::PlayerPlayEpisode(ep) => {
                return self.update(Message::TriggerPlayPlaceholder(ep));
            }
            Message::PlayerSetVolume(v) => {
                self.wake_player_hud();
                self.player_volume = v.clamp(0.0, 100.0);
                if self.player_volume > 0.5 {
                    self.player_muted = false;
                }
                self.apply_volume();
            }
            Message::PlayerAdjustVolume(delta) => {
                let next = (self.player_volume + delta).clamp(0.0, 100.0);
                return self.update(Message::PlayerSetVolume(next));
            }
            Message::PlayerToggleMute => {
                self.wake_player_hud();
                if self.player_muted {
                    self.player_muted = false;
                    self.player_volume = self.player_prev_volume.max(10.0);
                } else {
                    self.player_prev_volume = self.player_volume;
                    self.player_muted = true;
                }
                self.apply_volume();
            }
            Message::PlayerSetSpeed(s) => {
                self.wake_player_hud();
                self.player_speed = s;
                if let Some(sess) = &self.mpv_session {
                    let _ = sess.set_speed(s);
                }
                self.player_popover = PlayerPopover::None;
            }
            Message::PlayerTogglePopover(pop) => {
                self.wake_player_hud();
                self.player_popover = if self.player_popover == pop {
                    PlayerPopover::None
                } else {
                    pop
                };
            }
            Message::PlayerToggleDiagnostics => {
                self.wake_player_hud();
                self.player_show_diag = !self.player_show_diag;
                if self.player_show_diag {
                    self.refresh_diag_text();
                }
            }
            Message::PlayerToggleFullscreen => {
                self.wake_player_hud();
                self.player_fullscreen = !self.player_fullscreen;
                self.sync_window_frame();
                let mode = if self.player_fullscreen {
                    window::Mode::Fullscreen
                } else {
                    window::Mode::Windowed
                };
                return window::oldest().and_then(move |id| window::set_mode(id, mode));
            }
            Message::PlayerVideoClicked => {
                self.wake_player_hud();
                self.player_popover = PlayerPopover::None;
                let now = Instant::now();
                if let Some(prev) = self.player_last_click {
                    if now.duration_since(prev) <= Duration::from_millis(320) {
                        self.player_last_click = None;
                        return self.update(Message::PlayerToggleFullscreen);
                    }
                }
                self.player_last_click = Some(now);
                if self.active_plan.is_some() {
                    return self.update(Message::PlayerTogglePause);
                }
            }
            Message::PlayerEscape => {
                if self.player_fullscreen {
                    return self.update(Message::PlayerToggleFullscreen);
                }
                if self.player_popover != PlayerPopover::None {
                    self.player_popover = PlayerPopover::None;
                    self.wake_player_hud();
                    return Task::none();
                }
                return self.update(Message::PlayerStop);
            }
            Message::PlayerWakeHud => {
                self.wake_player_hud();
            }
            Message::PlayerFrameTick => {
                if self.player_loading_stage.is_some() {
                    self.motion.skeleton_phase =
                        (self.motion.skeleton_phase + 0.075) % std::f32::consts::TAU;
                }
                if let Some(sess) = &self.mpv_session {
                    let snap = sess.mailbox().snapshot();
                    if snap.frame_seq != self.video_frame.frame_seq
                        || snap.generation != self.video_frame.generation
                    {
                        self.video_frame = snap;
                        if self.video_frame.has_video_frame {
                            self.player_loading_stage = None;
                            let open_ms = self
                                .player_buffer_started
                                .take()
                                .map(|s| s.elapsed().as_millis());
                            let total_ms = self
                                .player_play_started
                                .take()
                                .map(|s| s.elapsed().as_millis());
                            if let Some(elapsed) = open_ms {
                                let total = total_ms.unwrap_or(elapsed);
                                peek_mpv::append_diagnostic_log(
                                    &format!(
                                        "playback_first_frame elapsed_ms={elapsed} total_ms={total}"
                                    ),
                                    &[],
                                );
                            }
                        }
                    }
                }
                // 3s auto-hide HUD while playing; stays visible while paused, while a popover /
                // diagnostics / error / loading state is up and while scrubbing
                // (`canAutoHideControls`, `playback_page.dart:269-273`).
                let now = Instant::now();
                let keep_open = self.player_paused
                    || self.player_popover != PlayerPopover::None
                    || self.player_loading_stage.is_some()
                    || self.player_error.is_some()
                    || self.player_seek_preview_ms.is_some()
                    || self.player_show_diag;
                if keep_open {
                    self.player_hud.active_at = now;
                } else if self.player_hud.visible && self.player_hud.auto_hide_expired(now) {
                    self.player_hud.set_visible(false);
                    self.player_hover_ms = None;
                }
                self.player_hud.tick(now);
            }
            Message::PlayerTick => {
                if !matches!(self.page, Page::Player) || self.active_plan.is_none() {
                    return Task::none();
                }
                if let Some(sess) = &self.mpv_session {
                    self.player_pos_ms = sess.position_ms();
                    let dur = sess.duration_ms();
                    if dur > 0 {
                        self.player_dur_ms = dur;
                    }
                    self.player_paused = sess.is_paused();
                    self.player_tracks = sess.read_tracks();
                    self.player_buffered_ms = sess.runtime().buffered_ms();
                    // Server items carry chapters; local files fall back to the container's list.
                    if self.player_chapters.is_empty() {
                        self.player_chapters = sess
                            .runtime()
                            .read_chapters()
                            .into_iter()
                            .map(|c| MediaChapter {
                                name: c.title,
                                start_position_ms: (c.start_sec * 1000.0).round() as u64,
                            })
                            .collect();
                    }
                }
                if self.audio_session.is_none() {
                    self.audio_session = ProcessAudioSession::try_bind_current_process();
                }
                if self.player_show_diag {
                    self.refresh_diag_text();
                }
                self.update_smtc();
                if self.last_progress_report.elapsed() >= Duration::from_secs(10) {
                    self.last_progress_report = Instant::now();
                    return self.report_progress_if_remote(false);
                }
            }
            Message::PlayerStop => {
                let stop_task = self.report_progress_if_remote(true);
                self.release_player_session();
                let exit_fs = if self.player_fullscreen {
                    self.player_fullscreen = false;
                    self.sync_window_frame();
                    window::oldest().and_then(|id| window::set_mode(id, window::Mode::Windowed))
                } else {
                    Task::none()
                };
                if matches!(self.page, Page::Player) {
                    self.page = self.history_stack.pop().unwrap_or(Page::Tab(Tab::Home));
                }
                return Task::batch([exit_fs, stop_task]);
            }

            // Local library
            Message::LocalNewNameChanged(s) => self.local_draft.edit_name(s),
            Message::LocalNewPathChanged(s) => self.local_draft.edit_path(s),
            Message::LocalPickFolder => {
                if let Some(frame) = &self.window_frame {
                    return self.local_draft.pick(frame.hwnd());
                }
                self.local_error = Some("主窗口尚未就绪，请稍后重试".into());
            }
            Message::LocalFolderPicked(result) => {
                self.local_draft.finish_pick(result, &mut self.local_error);
            }
            Message::LocalAddLibrary => {
                if self.local_draft.picking {
                    return Task::none();
                }
                let name = self.local_draft.name().trim().to_owned();
                let path = self.local_draft.path.trim().to_owned();
                if name.is_empty() || !std::path::Path::new(&path).is_absolute() {
                    self.local_error = Some("请填写名称和绝对路径".into());
                    return Task::none();
                }
                let lib = LocalMediaLibrary {
                    id: format!("local-{}", now_millis()),
                    name,
                    path,
                    added_at: format!("{}", now_millis()),
                };
                match peek_local::browse_directory(&lib, None) {
                    Ok(_) => {
                        if let Err(e) = self.storage.upsert_local_library(&lib) {
                            self.local_error = Some(format!("无法保存本地目录：{e}"));
                            return Task::none();
                        }
                        self.local_libraries = self.storage.list_local_libraries().unwrap_or_default();
                        self.local_draft = LibraryDraft::default();
                        self.local_error = None;
                    }
                    Err(e) => self.local_error = Some(e.to_string()),
                }
            }
            Message::LocalRemoveLibrary(id) => {
                let _ = self.storage.remove_local_library(&id);
                self.local_libraries = self.storage.list_local_libraries().unwrap_or_default();
            }
            Message::LocalOpenRoot(lib) => {
                self.local_strm_preview = None;
                match peek_local::browse_directory(&lib, None) {
                    Ok(entries) => {
                        let tasks = self.queue_images_for(&entries, 440);
                        self.local_current_dir = Some(lib.path.clone());
                        self.local_active_root = Some(lib);
                        self.local_entries = entries;
                        self.local_error = None;
                        return Task::batch(tasks);
                    }
                    Err(e) => self.local_error = Some(e.to_string()),
                }
            }
            Message::LocalOpenFolder(path) => {
                if let Some(root) = self.local_active_root.clone() {
                    self.local_strm_preview = None;
                    match peek_local::browse_directory(&root, Some(std::path::Path::new(&path))) {
                        Ok(entries) => {
                            let tasks = self.queue_images_for(&entries, 440);
                            self.local_current_dir = Some(path);
                            self.local_entries = entries;
                            self.local_error = None;
                            return Task::batch(tasks);
                        }
                        Err(e) => self.local_error = Some(e.to_string()),
                    }
                }
            }
            Message::LocalNavigateUp => {
                if let Some(root) = self.local_active_root.clone() {
                    let cur = self.local_current_dir.as_deref().unwrap_or(&root.path);
                    let root_p = std::path::Path::new(&root.path);
                    let cur_p = std::path::Path::new(cur);
                    if cur_p == root_p {
                        self.local_active_root = None;
                        self.local_current_dir = None;
                        self.local_entries.clear();
                    } else if let Some(parent) = cur_p.parent() {
                        if let Ok(entries) = peek_local::browse_directory(&root, Some(parent)) {
                            self.local_current_dir = Some(parent.display().to_string());
                            self.local_entries = entries;
                        }
                    }
                }
            }
            Message::LocalResolveStrm(path) => {
                if let Some(root) = &self.local_active_root {
                    match peek_local::parse_strm_file(root, std::path::Path::new(&path)) {
                        Ok(target) => self.local_strm_preview = Some(format!("{target:?}")),
                        Err(e) => self.local_error = Some(e.to_string()),
                    }
                }
            }

            // Settings
            Message::QuickConnectStart => {
                let Some(srv) = self.discovered.clone() else {
                    return Task::none();
                };
                self.qc_modal_open = true;
                self.qc_request_id = self.qc_request_id.wrapping_add(1);
                let request_id = self.qc_request_id;
                self.qc_secret = None;
                self.qc_code = None;
                self.qc_busy = true;
                self.qc_status = "正在向服务器申请验证码...".into();
                let client = self.client.clone();
                let dev = self.device_id.clone();
                return Task::perform(
                    async move {
                        client
                            .initiate_quick_connect(&srv, &dev)
                            .await
                            .map(|st| (st.secret, st.code))
                            .map_err(|e| e.to_string())
                    },
                    move |result| Message::QuickConnectStarted(request_id, result),
                );
            }
            Message::QuickConnectStarted(request_id, res) => {
                if request_id != self.qc_request_id || !self.qc_modal_open {
                    return Task::none();
                }
                self.qc_busy = false;
                match res {
                    Ok((secret, code)) => {
                        self.qc_secret = Some(secret);
                        self.qc_code = Some(code);
                        self.qc_status = "请在手机/网页端输入验证码，等待授权...".into();
                    }
                    Err(e) => {
                        self.qc_status = format!("Quick Connect 不可用：{e}");
                    }
                }
            }
            Message::QuickConnectTick => {
                if !self.qc_modal_open { return Task::none(); }
                if let (Some(srv), Some(secret)) = (self.discovered.clone(), self.qc_secret.clone()) {
                    let client = self.client.clone();
                    let dev = self.device_id.clone();
                    let request_id = self.qc_request_id;
                    return Task::perform(
                        async move {
                            client
                                .poll_quick_connect(&srv, &secret, &dev)
                                .await
                                .map(|st| st.authenticated)
                                .map_err(|e| e.to_string())
                        },
                        move |result| Message::QuickConnectPolled(request_id, result),
                    );
                }
            }
            Message::QuickConnectPolled(request_id, res) => {
                if request_id != self.qc_request_id || !self.qc_modal_open {
                    return Task::none();
                }
                match res {
                    Ok(true) => {
                        if let (Some(srv), Some(secret)) = (self.discovered.clone(), self.qc_secret.clone()) {
                            self.qc_status = "已授权，正在交换会话凭据...".into();
                            let client = self.client.clone();
                            let dev = self.device_id.clone();
                            return Task::perform(
                                async move {
                                    client
                                        .authenticate_quick_connect(&srv, &secret, &dev)
                                        .await
                                        .map_err(|e| e.to_string())
                                },
                                move |result| Message::QuickConnectAuthDone(request_id, result),
                            );
                        }
                    }
                    Ok(false) => {}
                    Err(e) => self.qc_status = format!("轮询异常：{e}"),
                }
            }
            Message::QuickConnectAuthDone(request_id, res) => {
                if request_id != self.qc_request_id || !self.qc_modal_open {
                    return Task::none();
                }
                self.qc_modal_open = false;
                self.qc_busy = false;
                self.qc_secret = None;
                self.qc_code = None;
                return self.update(Message::SignedIn(res));
            }
            Message::QuickConnectCancel => {
                self.qc_request_id = self.qc_request_id.wrapping_add(1);
                self.qc_modal_open = false;
                self.qc_secret = None;
                self.qc_code = None;
                self.qc_busy = false;
            }
            Message::SetCardWidth(w) => {
                self.settings.card_width_px = if w.is_finite() {
                    w.clamp(CARD_WIDTH_MIN, CARD_WIDTH_MAX)
                } else {
                    CARD_WIDTH_DEFAULT
                };
            }
            Message::SetCardWidthPreset(w) => {
                self.settings.card_width_px = w.clamp(CARD_WIDTH_MIN, CARD_WIDTH_MAX);
                let _ = self.storage.save_playback_settings(&self.settings);
            }
            Message::StepCardWidth(dir) => {
                let avail_w = views::shell::browse_avail_width(self.window_size.width);
                self.settings.card_width_px =
                    views::cards::step_card_width(avail_w, self.settings.card_width_px, dir);
                let _ = self.storage.save_playback_settings(&self.settings);
            }
            Message::CommitCardWidth => {
                let _ = self.storage.save_playback_settings(&self.settings);
            }
            Message::ResetCardWidth => {
                self.settings.card_width_px = CARD_WIDTH_DEFAULT;
                let _ = self.storage.save_playback_settings(&self.settings);
            }
            Message::LibraryToggleBulkMode => {
                self.lib_bulk_mode = !self.lib_bulk_mode;
                if !self.lib_bulk_mode {
                    self.lib_selected.clear();
                }
            }
            Message::LibraryToggleSelect(id) => {
                if !self.lib_selected.remove(&id) {
                    self.lib_selected.insert(id);
                }
            }
            Message::LibrarySelectAll => {
                for item in &self.lib_items {
                    self.lib_selected.insert(item.id.clone());
                }
            }
            Message::LibraryBulkFavorite(fav) => {
                let Some(sess) = self.session.clone() else {
                    return Task::none();
                };
                let ids: Vec<String> = self.lib_selected.iter().cloned().collect();
                if ids.is_empty() {
                    return Task::none();
                }
                let client = self.client.clone();
                for it in &mut self.lib_items {
                    if self.lib_selected.contains(&it.id) {
                        it.favorite = fav;
                    }
                }
                self.lib_bulk_mode = false;
                self.lib_selected.clear();
                return Task::perform(
                    async move {
                        let mut ok = 0usize;
                        for id in &ids {
                            if client.set_favorite(&sess, id, fav).await.is_ok() {
                                ok += 1;
                            }
                        }
                        Ok(format!("已批量更新收藏状态：{ok}/{}", ids.len()))
                    },
                    Message::LibraryBulkDone,
                );
            }
            Message::LibraryBulkPlayed(played) => {
                let Some(sess) = self.session.clone() else {
                    return Task::none();
                };
                let ids: Vec<String> = self.lib_selected.iter().cloned().collect();
                if ids.is_empty() {
                    return Task::none();
                }
                let client = self.client.clone();
                for it in &mut self.lib_items {
                    if self.lib_selected.contains(&it.id) {
                        it.played = played;
                    }
                }
                self.lib_bulk_mode = false;
                self.lib_selected.clear();
                return Task::perform(
                    async move {
                        let mut ok = 0usize;
                        for id in &ids {
                            if client.set_played(&sess, id, played).await.is_ok() {
                                ok += 1;
                            }
                        }
                        Ok(format!("已批量更新观看状态：{ok}/{}", ids.len()))
                    },
                    Message::LibraryBulkDone,
                );
            }
            Message::LibraryBulkDone(res) => match res {
                Ok(msg) => self.toast = Toast::status(msg),
                Err(e) => self.toast = Toast::Error(format!("批量操作失败：{e}")),
            },
            Message::SimilarLoaded(res) => {
                if let Ok(items) = res {
                    let tasks = self.queue_images_for(&items, 440);
                    self.detail_similar = items;
                    return Task::batch(tasks);
                }
            }
            Message::HeroHover(hov) => {
                self.hero_hovered = hov;
            }
            Message::HeroAutoTick => {
                if matches!(self.page, Page::Tab(Tab::Home)) && !self.hero_hovered && !self.daily.loading {
                    self.step_hero(1);
                }
            }
            Message::SetThemePreset(preset) => {
                self.settings.theme_preset = preset;
                let pal = PeekPalette::for_preset(preset);
                let (ga, gb) = pal.tab_ambient_pair(self.motion.dock_active_slot, self.poster_accent);
                self.motion.set_ambient_target(ga, gb);
                let _ = self.storage.save_playback_settings(&self.settings);
            }
            Message::SetBitrate(b) => {
                self.settings_menu = None;
                self.settings.max_streaming_bitrate = b;
                let _ = self.storage.save_playback_settings(&self.settings);
                if matches!(self.page, Page::Player) && self.player_popover == PlayerPopover::Quality {
                    self.player_popover = PlayerPopover::None;
                }
            }
            Message::SetHwdec(m) => {
                self.settings_menu = None;
                self.settings.hardware_decoding_mode = m;
                let _ = self.storage.save_playback_settings(&self.settings);
            }
            Message::ClearCache => {
                let _ = self.storage.cache_clear(false);
                self.library.generation = self.library.generation.wrapping_add(1);
                self.lib_loading = false;
                self.image_cache.clear_memory();
                self.image_handles.clear();
                self.cache_count = self.storage.cache_count().unwrap_or(0);
                self.toast = Toast::status("已清理媒体与图片内存缓存");
            }
            Message::SettingsSelectSection(section) => {
                self.settings_menu = None;
                if self.settings_section != section {
                    self.settings_section = section;
                    self.motion.main_scroll.jump_to(0.0);
                    self.current_scroll_y = 0.0;
                    return iced::widget::operation::scroll_to(
                        iced::widget::Id::new("main_scroll"),
                        iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: 0.0 },
                    );
                }
            }
            Message::SettingsOpenMenu(kind, bounds) => {
                if self.settings_menu.is_some_and(|(current, _)| current == kind) {
                    self.settings_menu = None;
                } else {
                    self.settings_menu = Some((kind, bounds));
                    self.settings_menu_index = kind.selected(&self.settings);
                    self.motion.ui.settings_menu_index = self.settings_menu_index;
                }
            }
            Message::SettingsMenuStep(step) => {
                if let Some((kind, _)) = self.settings_menu {
                    let len = kind.options().len() as i32;
                    self.settings_menu_index = (self.settings_menu_index as i32 + step as i32).rem_euclid(len) as usize;
                    self.motion.ui.settings_menu_index = self.settings_menu_index;
                }
            }
            Message::SettingsMenuConfirm => {
                if let Some((kind, _)) = self.settings_menu {
                    let options = kind.options();
                    return self.update(options[self.settings_menu_index.min(options.len() - 1)].1.clone());
                }
            }
            Message::SettingsToggleAdvanced(section) => match section {
                SettingsSection::Storage => {
                    self.settings_storage_advanced = !self.settings_storage_advanced;
                }
                SettingsSection::Updates => {
                    self.settings_updates_advanced = !self.settings_updates_advanced;
                }
                _ => {}
            },

            // Images
            Message::ImageLoaded(key, payload) => {
                let (handle, accent) = match payload {
                    Some((h, rgb)) => (Some(h), Some(rgb)),
                    None => (None, None),
                };
                let pinned = self.pinned_image_keys();
                let evicted = self.image_cache.finish_fetch(key.clone(), handle.clone(), accent, &pinned);
                for old in evicted {
                    self.image_handles.remove(&old);
                }
                if let Some(h) = handle {
                    self.image_handles.insert(key.clone(), h);
                }
                if self.daily.pending.as_mut().is_some_and(|p| p.finished(&key)) {
                    self.finish_pending_picks();
                }
                if let Some(rgb) = accent {
                    let matches_hero = self.daily.items
                        .get(self.hero_index)
                        .and_then(|it| it.image_uri.as_ref())
                        .map(|u| cache_key_for_url(u) == key)
                        .unwrap_or(false);
                    if matches_hero {
                        self.poster_accent = Some(rgb);
                        if matches!(self.page, Page::Tab(Tab::Home)) {
                            let pal = PeekPalette::for_preset(self.settings.theme_preset);
                            let (ga, gb) = pal.tab_ambient_pair(0, Some(rgb));
                            self.motion.set_ambient_target(ga, gb);
                        }
                    }
                }
            }

            // Phase 6 UI/UX & Motion
            Message::MotionTick => {
                let on_tab_page = matches!(self.page, Page::Tab(_));
                let scroll_updates = self.motion.tick(Instant::now(), on_tab_page);
                if self.motion.hero_turn.is_none() && self.motion.queued_hero_step != 0 {
                    let step = std::mem::take(&mut self.motion.queued_hero_step);
                    self.step_hero(step);
                }
                if self.motion.dock_needs_tracking() {
                    self.track_dock_pointer();
                }
                if !scroll_updates.is_empty() {
                    let mut tasks = Vec::with_capacity(scroll_updates.len());
                    for (id, axis, offset) in scroll_updates {
                        match axis {
                            crate::motion::ScrollAxis::Vertical => {
                                self.current_scroll_y = offset.max(0.0);
                                self.sync_detail_poster();
                                tasks.push(iced::widget::operation::scroll_to(
                                    iced::widget::Id::new(id),
                                    iced::widget::scrollable::AbsoluteOffset {
                                        x: 0.0,
                                        y: offset,
                                    },
                                ));
                            }
                            crate::motion::ScrollAxis::Horizontal => {
                                self.home_rail_offsets.insert(id, offset);
                                tasks.push(iced::widget::operation::scroll_to(
                                    iced::widget::Id::new(id),
                                    iced::widget::scrollable::AbsoluteOffset {
                                        x: offset,
                                        y: 0.0,
                                    },
                                ));
                            }
                        }
                    }
                    return Task::batch(tasks);
                }
            }
            Message::CursorMoved(pos) => {
                self.motion.set_cursor_pos(pos, Instant::now());
                self.track_dock_pointer();
            }
            Message::DockPointerLost => {
                self.hero_hovered = false;
                self.motion.cancel_dock_pointer();
                self.motion.set_rail_hovered(None);
                self.motion.set_card_hovered(None);
                self.motion.set_card_pressed(None);
            }
            Message::PointerPressed => {
                let pos = self.motion.cursor_pos;
                if self.dock_accepts_pointer()
                    && self.motion.dock_layout(self.window_size, self.compact_dock).contains(pos)
                {
                    self.motion.begin_dock_press(pos[0]);
                }
            }
            Message::PointerReleased => {
                self.motion.set_card_pressed(None);
                if let Some(slot) = self.motion.finish_dock_scrub(self.dock_accepts_pointer()) {
                    self.track_dock_pointer();
                    let tab = dock::ITEMS[slot].0;
                    if !matches!(self.page, Page::Tab(t) if t == tab) {
                        return self.update(Message::SwitchTab(tab));
                    }
                }
            }
            Message::PageScrolled { y, max_y } => {
                self.library_scrolled(y);
                self.current_scroll_y = y.max(0.0);
                self.motion.main_scroll.on_viewport_reported(y, max_y);
                self.sync_detail_poster();
            }
            Message::SmoothScrollWheel {
                id,
                axis,
                delta_px,
                max_extent,
                is_wheel,
            } => {
                match axis {
                    crate::motion::ScrollAxis::Horizontal => {
                        self.home_rail_max_extents.insert(id, max_extent);
                    }
                    crate::motion::ScrollAxis::Vertical => {}
                }
                self.motion.scroll_wheel(id, axis, delta_px, max_extent, is_wheel);
                if std::env::var_os("PEEK_DEBUG_SCROLL").is_some() {
                    let sp = match axis {
                        crate::motion::ScrollAxis::Vertical => self.motion.main_scroll,
                        crate::motion::ScrollAxis::Horizontal => {
                            self.motion.rail_springs.get(id).copied().unwrap_or_default()
                        }
                    };
                    eprintln!(
                        "[scroll_wheel] id={} axis={:?} delta_px={:.1} max={:.1} is_wheel={} pos={:.2} target={:.2} overscroll={:.2} active={}",
                        id, axis, delta_px, max_extent, is_wheel, sp.pos, sp.target, sp.overscroll, sp.active
                    );
                }
            }
            Message::ShiftModifierChanged(held) => {
                self.shift_held = held;
            }
            Message::CardHovered(id) => {
                self.motion.set_card_hovered(id);
            }
            Message::CardPressed(id) => {
                self.motion.set_card_pressed(id);
            }
            Message::RailHovered(id) => {
                self.motion.set_rail_hovered(id);
            }
            Message::HeroStep(direction) => self.step_hero(direction),
            Message::RailScrolled { rail_id, x, max_x } => {
                self.home_rail_offsets.insert(rail_id, x);
                self.home_rail_max_extents.insert(rail_id, max_x);
                self.motion
                    .rail_springs
                    .entry(rail_id)
                    .or_default()
                    .on_viewport_reported(x, max_x);
            }
            Message::RailScroll { rail_id, delta_x } => {
                let max_x = self
                    .home_rail_max_extents
                    .get(rail_id)
                    .copied()
                    .unwrap_or(4000.0);
                let cur_x = self.home_rail_offsets.get(rail_id).copied().unwrap_or(0.0);
                let spring = self.motion.rail_springs.entry(rail_id).or_default();
                if !spring.active {
                    spring.pos = cur_x;
                    spring.target = cur_x;
                    spring.max_extent = max_x;
                }
                self.motion.scroll_rail_by(rail_id, delta_x, max_x);
            }

            Message::UpdateCheckAuto => {
                if !self.settings.auto_check_updates
                    || !matches!(self.update_state.status, updater::UpdateStatus::Idle)
                {
                    return Task::none();
                }
                let kind = self.update_state.install_kind;
                return Task::perform(
                    updater::check_for_update(updater::APP_VERSION, kind),
                    |result| Message::UpdateCheckResult {
                        manual: false,
                        result,
                    },
                );
            }
            Message::UpdateCheckManual => {
                if self.update_state.is_busy() {
                    return Task::none();
                }
                self.update_state.status = updater::UpdateStatus::Checking;
                let kind = self.update_state.install_kind;
                return Task::perform(
                    updater::check_for_update(updater::APP_VERSION, kind),
                    |result| Message::UpdateCheckResult {
                        manual: true,
                        result,
                    },
                );
            }
            Message::UpdateCheckResult { manual: false, .. }
                if !matches!(self.update_state.status, updater::UpdateStatus::Idle) => {}
            Message::UpdateCheckResult { manual, result } => match result {
                Ok(Some(rel)) => {
                    let skipped = !manual
                        && self.settings.skipped_update_version.as_deref()
                            == Some(rel.tag_name.as_str());
                    if skipped {
                        self.update_state.status = updater::UpdateStatus::UpToDate;
                    } else {
                        self.update_state.banner_dismissed = false;
                        if manual {
                            self.update_state.modal_open = true;
                        }
                        self.update_state.status = updater::UpdateStatus::Available(rel);
                    }
                }
                Ok(None) => {
                    self.update_state.status = updater::UpdateStatus::UpToDate;
                    if manual {
                        self.toast =
                            Toast::status(format!("当前已是最新版本 v{}", updater::APP_VERSION));
                    }
                }
                Err(e) => {
                    if manual {
                        self.update_state.status = updater::UpdateStatus::Error(e);
                    } else {
                        self.update_state.status = updater::UpdateStatus::Idle;
                    }
                }
            },
            Message::UpdateOpenModal => {
                self.update_state.modal_open = true;
            }
            Message::UpdateCloseModal => {
                if !matches!(self.update_state.status, updater::UpdateStatus::Installing(_)) {
                    self.update_state.modal_open = false;
                }
            }
            Message::UpdateDismissBanner => {
                self.update_state.banner_dismissed = true;
            }
            Message::UpdateSkipVersion(tag) => {
                self.settings.skipped_update_version = Some(tag.clone());
                let _ = self.storage.save_playback_settings(&self.settings);
                self.update_state.modal_open = false;
                self.update_state.banner_dismissed = true;
                self.update_state.status = updater::UpdateStatus::Idle;
                self.toast = Toast::status(format!("已跳过版本 {tag}"));
            }
            Message::UpdateStartDownload => {
                let Some(rel) = self.update_state.active_release().cloned() else {
                    return Task::none();
                };
                if self.update_download.is_some() {
                    return Task::none();
                }
                let handle = Arc::new(updater::UpdateDownloadHandle::new(rel.asset_size));
                self.update_download = Some(handle.clone());
                self.update_state.modal_open = true;
                self.update_state.status = updater::UpdateStatus::Downloading {
                    release: rel.clone(),
                    downloaded: 0,
                    total: rel.asset_size,
                    speed_bps: 0,
                };
                let mirror = self.settings.github_mirror_prefix.clone();
                let rel_ret = rel.clone();
                return Task::perform(
                    updater::download_and_verify(rel, mirror, handle),
                    move |res| match res {
                        Ok(path) => Message::UpdateDownloadFinished(Ok((rel_ret, path))),
                        Err(e) => Message::UpdateDownloadFinished(Err(e)),
                    },
                );
            }
            Message::UpdateProgressTick => {
                if let Some(handle) = &self.update_download {
                    if handle.verifying.load(Ordering::Relaxed) {
                        if let Some(rel) = self.update_state.active_release().cloned() {
                            self.update_state.status = updater::UpdateStatus::Verifying(rel);
                        }
                    } else {
                        let downloaded = handle.downloaded.load(Ordering::Relaxed);
                        let total = handle.total.load(Ordering::Relaxed);
                        let elapsed = handle.started_at.elapsed().as_secs_f64().max(0.05);
                        let speed_bps = (downloaded as f64 / elapsed) as u64;
                        if let updater::UpdateStatus::Downloading {
                            downloaded: d,
                            total: t,
                            speed_bps: s,
                            ..
                        } = &mut self.update_state.status
                        {
                            *d = downloaded;
                            if total > 0 {
                                *t = total;
                            }
                            *s = speed_bps;
                        }
                    }
                }
            }
            Message::UpdateCancelDownload => {
                if let Some(handle) = &self.update_download {
                    handle.cancel();
                }
            }
            Message::UpdateDownloadFinished(res) => {
                // Cancellation also wins when a verified result was already in the UI queue.
                let download = self.update_download.take();
                if download.is_none_or(|handle| handle.is_cancelled()) {
                    if let Ok((_, path)) = res {
                        let _ = std::fs::remove_file(path);
                    }
                    if let Some(rel) = self.update_state.active_release().cloned() {
                        self.update_state.status = updater::UpdateStatus::Available(rel);
                    }
                    self.toast = Toast::status("已取消更新");
                    return Task::none();
                }
                match res {
                    Ok((rel, verified_path)) => {
                        self.update_state.status = updater::UpdateStatus::Installing(rel.clone());
                        match updater::launch_update_and_prepare_exit(&rel, &verified_path) {
                            Ok(()) => return iced::exit(),
                            Err(e) => {
                                self.update_state.status = updater::UpdateStatus::Error(e);
                            }
                        }
                    }
                    Err(e) => {
                        self.update_state.status = updater::UpdateStatus::Error(e);
                    }
                }
            }
            Message::UpdateToggleAutoCheck => {
                self.settings.auto_check_updates = !self.settings.auto_check_updates;
                let _ = self.storage.save_playback_settings(&self.settings);
            }
            Message::UpdateMirrorChanged(prefix) => {
                self.settings.github_mirror_prefix = prefix;
                let _ = self.storage.save_playback_settings(&self.settings);
            }
            Message::UpdateOpenReleasePage(url) => {
                let target = url
                    .as_deref()
                    .unwrap_or(updater::RELEASES_PAGE_URL);
                updater::open_in_browser(target);
            }

            Message::ClearToast => self.toast = Toast::Hidden,
            Message::ToastExpired(deadline) => self.toast.expire(deadline),
        }
        Task::none()
    }

    fn push_page(&mut self, next: Page) {
        if matches!(self.page, Page::Tab(Tab::Library)) { self.persist_library_browse(); }
        self.motion.queued_hero_step = 0;
        self.motion.hero_turn = None;
        self.hero_hovered = false;
        self.history_stack.push(self.page.clone());
        self.page = next;
    }

    fn reset_home(&mut self) {
        self.reset_library();
        self.lib_loading = false;
        self.lib_items.clear();
        self.lib_total = 0;
        self.motion.reveals.clear();
        self.home_generation += 1;
        self.home_loading = false;
        self.daily = DailyPicks::default();
        self.motion.hero_turn = None;
        self.motion.queued_hero_step = 0;
        self.hero_index = 0;
        self.hero_hovered = false;
        self.poster_accent = None;
        self.resume_items.clear();
        self.home_shelves.clear();
        self.library_views.clear();
        self.lib_parent_id = None;
        self.lib_path.clear();
    }

    fn load_home_task(&mut self) -> Task<Message> {
        self.restore_library_browse();
        let Some(sess) = self.session.clone() else {
            return Task::none();
        };
        if self.home_loading || self.daily.loading {
            return Task::none();
        }
        self.home_loading = true;
        self.home_generation += 1;
        let generation = self.home_generation;
        let client = self.client.clone();
        let request = PicksRequest::new(&self.storage, &sess.profile_id(), false);
        Task::perform(
            async move {
                let (views, resume) = tokio::join!(
                    client.fetch_views(&sess),
                    client.fetch_resumable(&sess, 12),
                );
                let views = views.map_err(|e| e.to_string())?;
                let resume = resume.unwrap_or_default();
                let shelves = async {
                    let mut shelves = Vec::new();
                    for v in views.iter().take(4) {
                        let ct = v.collection_type.as_deref().unwrap_or("");
                        if !ct.is_empty() && ct != "movies" && ct != "mixed" {
                            continue;
                        }
                        let items = client.fetch_latest_movies(&sess, &v.id, 12).await.unwrap_or_default();
                        if !items.is_empty() {
                            shelves.push(LibraryShelf {
                                title: format!("最近添加 · {}", v.name),
                                items,
                            });
                        }
                    }
                    shelves
                };
                let (picks, shelves) = tokio::join!(request.load(&client, &sess, &resume), shelves);
                Ok(HomeFeed { resume, shelves, views, picks })
            },
            move |result| Message::HomeLoaded(generation, result),
        )
    }

    fn check_daily_picks(&mut self) -> Task<Message> {
        if !self.daily.day.is_empty() && self.storage.local_day().is_ok_and(|d| d != self.daily.day) {
            return self.load_picks_task(false);
        }
        Task::none()
    }

    fn load_picks_task(&mut self, shuffle: bool) -> Task<Message> {
        let Some(sess) = self.session.clone() else {
            return Task::none();
        };
        if self.home_loading || self.daily.loading {
            return Task::none();
        }
        self.daily.loading = true;
        let generation = self.home_generation;
        let client = self.client.clone();
        let resume = self.resume_items.clone();
        let request = PicksRequest::new(&self.storage, &sess.profile_id(), shuffle);
        Task::perform(
            async move { request.load(&client, &sess, &resume).await },
            move |result| Message::PicksLoaded(generation, result),
        )
    }

    fn apply_picks(&mut self, result: PicksResult) -> Task<Message> {
        let requested_change = self.daily.loading && result.day == self.daily.day;
        self.daily.loading = false;
        let items = match result.items {
            Ok(items) => items,
            Err(e) => return self.handle_api_err("每日推荐加载失败", e),
        };
        if self.session.is_none() {
            return Task::none();
        }
        let unchanged = self.daily.items.iter().map(|i| &i.id).eq(items.iter().map(|i| &i.id));
        let mut tasks = self.queue_images_for(&items, 440);
        if requested_change && unchanged {
            self.toast = Toast::status("片库里暂时没有更多推荐");
        }
        if !unchanged && !self.daily.items.is_empty() && !items.is_empty() {
            let pending = recommendations::PendingPicks::new(items, result.day, |k| {
                self.image_handles.contains_key(k)
            });
            let started = pending.started;
            let ready = pending.ready();
            self.daily.pending = Some(pending);
            self.daily.loading = true;
            if ready {
                self.finish_pending_picks();
            } else {
                tasks.push(Task::perform(
                    async { tokio::time::sleep(Duration::from_secs(5)).await },
                    move |_| Message::PicksTimeout(started),
                ));
            }
        } else {
            self.commit_picks(items, result.day, !unchanged);
        }
        Task::batch(tasks)
    }

    fn finish_pending_picks(&mut self) {
        let Some(pending) = self.daily.pending.take() else { return };
        self.daily.loading = false;
        let front = &pending.items[0];
        if front.image_uri.is_some() && !self.has_poster(front) {
            self.toast = Toast::status("新海报暂时无法加载，已保留原推荐");
            return;
        }
        self.commit_picks(pending.items, pending.day, true);
    }

    fn has_poster(&self, item: &MediaItem) -> bool {
        item.image_uri.as_ref().is_some_and(|uri| self.image_handles.contains_key(&cache_key_for_url(uri)))
    }

    fn commit_picks(&mut self, items: Vec<MediaItem>, day: String, changed: bool) {
        let Some(sess) = &self.session else { return };
        let ids: Vec<_> = items.iter().map(|item| item.id.as_str()).collect();
        if !ids.is_empty() && !day.is_empty() {
            if self.storage.save_daily_picks(&sess.profile_id(), &day, &ids).is_err() {
                self.toast = Toast::Error("今日推荐未能保存，重启后可能更换".into());
            }
            self.cache_count = self.storage.cache_count().unwrap_or(self.cache_count);
        }
        if changed {
            self.motion.hero_turn = None;
            self.motion.queued_hero_step = 0;
            if matches!(self.page, Page::Tab(Tab::Home))
                && self.daily.items.get(self.hero_index).is_some_and(|item| self.has_poster(item))
                && items.first().is_some_and(|item| self.has_poster(item))
            {
                self.begin_hero_turn(1, true);
            }
            self.hero_index = 0;
        }
        self.daily.day = day;
        self.daily.items = items;
        self.sync_hero_accent();
    }

    fn begin_hero_turn(&mut self, direction: i8, replacement: bool) {
        let len = self.daily.items.len();
        let art = |idx: usize| self.daily.items[idx].image_uri.as_ref()
            .and_then(|uri| self.image_handles.get(&cache_key_for_url(uri))).cloned();
        let trailing = (self.hero_index as isize - direction as isize).rem_euclid(len as isize) as usize;
        self.motion.start_hero_turn(motion::HeroTurn {
            progress: 0.0,
            direction,
            outgoing: art(self.hero_index),
            trailing: if len > 2 { art(trailing) } else { None },
            replacement,
        });
    }

    fn step_hero(&mut self, direction: i8) {
        let len = self.daily.items.len();
        if len < 2 || !matches!(self.page, Page::Tab(Tab::Home)) {
            return;
        }
        if self.motion.hero_turn.is_some() {
            // Keep the latest intention without interrupting the visible hand-off.
            self.motion.queued_hero_step = direction;
            return;
        }
        let target = (self.hero_index as isize + direction as isize).rem_euclid(len as isize) as usize;
        if self.has_poster(&self.daily.items[target]) && self.has_poster(&self.daily.items[self.hero_index]) {
            self.begin_hero_turn(direction, false);
        }
        self.hero_index = target;
        self.sync_hero_accent();
    }

    fn sync_hero_accent(&mut self) {
        self.poster_accent = self.daily.items.get(self.hero_index)
            .and_then(|item| item.image_uri.as_ref())
            .and_then(|url| self.image_cache.accent_for(&cache_key_for_url(url)));
        if matches!(self.page, Page::Tab(Tab::Home)) {
            let pal = PeekPalette::for_preset(self.settings.theme_preset);
            let (ga, gb) = pal.tab_ambient_pair(0, self.poster_accent);
            self.motion.set_ambient_target(ga, gb);
        }
    }

    fn run_search_task(&mut self) -> Task<Message> {
        let Some(sess) = self.session.clone() else {
            return Task::none();
        };
        let term = self.search_input.trim().to_string();
        if term.is_empty() {
            return Task::none();
        }
        let _ = self.storage.record_search(&term, 16);
        self.search_history = self.storage.list_search_history().unwrap_or_default();
        self.search_loading = true;
        let query = MediaLibraryQuery {
            search_term: Some(term),
            limit: 36,
            ..Default::default()
        };
        let client = self.client.clone();
        Task::perform(
            async move {
                client
                    .fetch_items(&sess, &query)
                    .await
                    .map(|p| p.items)
                    .map_err(|e| e.to_string())
            },
            Message::SearchLoaded,
        )
    }

    fn load_favorites_task(&mut self) -> Task<Message> {
        let Some(sess) = self.session.clone() else {
            return Task::none();
        };
        self.favorites_loading = true;
        let client = self.client.clone();
        Task::perform(
            async move {
                client
                    .fetch_favorites(&sess, 0, 60)
                    .await
                    .map(|p| p.items)
                    .map_err(|e| e.to_string())
            },
            Message::FavoritesLoaded,
        )
    }

    fn load_actors_task(&mut self, append: bool) -> Task<Message> {
        let Some(sess) = self.session.clone() else {
            return Task::none();
        };
        self.actors_loading = true;
        let start = if append { self.actors.len() } else { 0 };
        let client = self.client.clone();
        Task::perform(
            async move {
                let page = client
                    .fetch_actors(&sess, start, 36)
                    .await
                    .map_err(|e| e.to_string())?;
                Ok((page.items, page.total_count, append))
            },
            Message::ActorsLoaded,
        )
    }

    fn release_player_session(&mut self) {
        self.player_request_id = self.player_request_id.wrapping_add(1);
        self.pending_playback = None;
        self.player_mpv_init_in_flight = false;
        self.player_play_started = None;
        // The render thread clears asynchronously. Never retain its last snapshot in the UI.
        self.video_frame = FrameSnapshot::default();
        self.audio_session = None;
        // Drop joins the render thread, frees its render context/textures and destroys libmpv.
        self.mpv_session = None;
        self.active_plan = None;
        self.active_item = None;
        self.active_title = None;
        self.player_paused = false;
        self.player_pos_ms = 0;
        self.player_dur_ms = 0;
        self.player_buffered_ms = 0;
        self.player_show_diag = false;
        self.player_diag_text.clear();
        self.player_tracks.clear();
        self.player_chapters.clear();
        self.player_method = None;
        self.player_last_click = None;
        self.player_hover_ms = None;
        self.player_topbar_last_press = None;
        self.player_topbar_suppress_drag = false;
        self.player_popover = PlayerPopover::None;
        self.player_loading_stage = None;
        self.player_buffer_started = None;
        self.player_error = None;
        self.player_seek_preview_ms = None;
        if let Some(smtc) = &self.smtc {
            smtc.clear();
        }
    }

    fn start_playback_task(
        &mut self,
        item: MediaItem,
        start_ms_override: Option<u64>,
        media_source_id: Option<String>,
    ) -> Task<Message> {
        if !self.mpv_available {
            self.toast = Toast::Error("未找到 libmpv-2.dll，请将其放在可执行文件同目录".into());
            return Task::none();
        }
        if !item.is_local() && self.session.is_none() {
            self.toast = Toast::Error("请先登录服务器".into());
            return Task::none();
        }
        let stopped = self.report_progress_if_remote(true);
        self.release_player_session();
        let request_id = self.player_request_id;
        self.player_play_started = Some(Instant::now());
        let initial_size = preferred_video_size(&item, media_source_id.as_deref());
        if item.is_local() {
            if !matches!(self.page, Page::Player) {
                self.push_page(Page::Player);
            }
            self.active_item = Some(item.clone());
            self.active_title = Some(item.name.clone());
            self.player_paused = false;
            self.player_error = None;
            self.player_popover = PlayerPopover::None;
            self.player_loading_stage = Some("正在解析本地文件…".into());
            self.wake_player_hud();
            let mpv_init = self.spawn_mpv_init_task(request_id, initial_size);
            let path_s = item.source_path.clone().unwrap_or_default();
            let is_strm = item.container.as_deref() == Some("strm");
            let url_res = if is_strm {
                self.local_active_root
                    .as_ref()
                    .ok_or_else(|| "未选择本地库根目录".to_string())
                    .and_then(|root| {
                        peek_local::parse_strm_file(root, std::path::Path::new(&path_s))
                            .map(|t| match t {
                                peek_local::StrmTarget::RemoteUrl(u) => u.to_string(),
                                peek_local::StrmTarget::LocalPath(p) => p.display().to_string(),
                            })
                            .map_err(|e| e.to_string())
                    })
            } else {
                Ok(path_s)
            };
            let hwdec = self.settings.hardware_decoding_mode;
            let start_pos = start_ms_override.unwrap_or(0);
            let item_clone = item.clone();
            return Task::batch([
                stopped,
                mpv_init,
                Task::perform(
                    async move {
                        let started = Instant::now();
                        let res = url_res.map(|stream_url| {
                            (
                                item_clone.clone(),
                                PlaybackPlan {
                                    item_id: item_clone.id,
                                    media_source_id: None,
                                    play_session_id: None,
                                    method: if is_strm {
                                        PlaybackMethod::LocalStrm
                                    } else {
                                        PlaybackMethod::LocalFile
                                    },
                                    stream_url,
                                    http_headers: Vec::new(),
                                    start_position_ms: start_pos,
                                    hwdec,
                                    is_remote: false,
                                },
                                "local",
                            )
                        });
                        (res, started.elapsed().as_millis() as u64)
                    },
                    move |(result, resolve_ms)| Message::PlaybackPlanReady {
                        request_id,
                        result,
                        resolve_ms,
                    },
                ),
            ]);
        }

        let Some(sess) = self.session.clone() else {
            self.toast = Toast::Error("请先登录服务器".into());
            return Task::none();
        };
        if !matches!(self.page, Page::Player) {
            self.push_page(Page::Player);
        }
        self.active_item = Some(item.clone());
        self.active_title = Some(item.name.clone());
        self.player_paused = false;
        self.player_error = None;
        self.player_popover = PlayerPopover::None;
        self.player_loading_stage = Some("正在解析播放地址…".into());
        self.wake_player_hud();
        let mpv_init = self.spawn_mpv_init_task(request_id, initial_size);
        let client = self.client.clone();
        let settings = self.settings.clone();
        let start_ms = start_ms_override.unwrap_or(item.resume_position_ms);
        return Task::batch([
            stopped,
            mpv_init,
            Task::perform(
                async move {
                    let started = Instant::now();
                    let result = client
                        .resolve_playback_plan_for_item_detailed(
                            &sess,
                            &item,
                            media_source_id.as_deref(),
                            start_ms,
                            &settings,
                        )
                        .await;
                    let resolve_ms = started.elapsed().as_millis() as u64;
                    let source = result
                        .as_ref()
                        .map(|r| r.source)
                        .unwrap_or("error");
                    peek_mpv::append_diagnostic_log(
                        &format!(
                            "playback_info elapsed_ms={resolve_ms} source={source} ok={}",
                            result.is_ok()
                        ),
                        &[],
                    );
                    let res = result
                        .map(|resolved| (item, resolved.plan, resolved.source))
                        .map_err(|e| e.to_string());
                    (res, resolve_ms)
                },
                move |(result, resolve_ms)| Message::PlaybackPlanReady {
                    request_id,
                    result,
                    resolve_ms,
                },
            ),
        ]);
    }

    fn spawn_mpv_init_task(
        &mut self,
        request_id: u64,
        initial_size: Option<(u32, u32)>,
    ) -> Task<Message> {
        self.player_mpv_init_in_flight = true;
        Task::perform(
            async move {
                let join = tokio::task::spawn_blocking(move || {
                    let started = Instant::now();
                    let res = MpvRenderSession::new_with_size(None, initial_size)
                        .map(crate::messages::ReadyMpvSession::new)
                        .map_err(|e| e.to_string());
                    (res, started.elapsed().as_millis() as u64)
                })
                .await;
                match join {
                    Ok(pair) => pair,
                    Err(e) => (Err(format!("播放器初始化线程异常：{e}")), 0),
                }
            },
            move |(result, init_ms)| Message::MpvSessionReady {
                request_id,
                result,
                init_ms,
                initial_size,
            },
        )
    }

    fn open_resolved_plan(&mut self, item: MediaItem, plan: PlaybackPlan) -> Task<Message> {
        let open_started = Instant::now();
        let open_res = match self.mpv_session.as_ref() {
            Some(sess) => {
                let _ = sess.set_volume(if self.player_muted {
                    0.0
                } else {
                    self.player_volume
                });
                let _ = sess.set_speed(self.player_speed);
                sess.open_plan(&plan).map_err(|e| e.to_string())
            }
            None => Err("无法初始化 MpvRenderSession".into()),
        };
        if let Err(e) = open_res {
            self.player_loading_stage = None;
            self.player_error = Some(format!("播放启动失败：{e}"));
            return Task::none();
        }
        self.active_item = Some(item);
        self.player_loading_stage = Some("正在缓冲画面…".into());
        self.player_buffer_started = Some(open_started);
        self.audio_session = ProcessAudioSession::try_bind_current_process();
        self.last_progress_report = Instant::now();
        let plan_clone = plan.clone();
        self.active_plan = Some(plan);
        self.update_smtc();
        if plan_clone.is_remote {
            if let Some(sess) = self.session.clone() {
                let client = self.client.clone();
                return Task::future(async move {
                    let _ = client
                        .report_playback(
                            &sess,
                            "Sessions/Playing",
                            &plan_clone,
                            plan_clone.start_position_ms,
                            false,
                        )
                        .await;
                })
                .discard();
            }
        }
        Task::none()
    }
    fn queue_url_image(&mut self, url: &url::Url, max_w: u32) -> Option<Task<Message>> {
        let key = cache_key_for_url(url);
        if !self.image_cache.begin_fetch(&key) {
            return None;
        }
        let url_owned = url.clone();
        let client = self.client.clone();
        let sess = self.session.clone();
        let disk_dir = self.image_cache.disk_dir().to_path_buf();
        let key_clone = key.clone();
        Some(Task::perform(
            async move {
                let h = load_image_rgba(client, sess, disk_dir, url_owned, key_clone.clone(), max_w).await;
                (key_clone, h)
            },
            |(k, h)| Message::ImageLoaded(k, h),
        ))
    }

    fn queue_detail_assets(&mut self, item: &MediaItem, episodes: &[MediaItem]) -> Vec<Task<Message>> {
        let mut tasks = Vec::new();
        if let Some(u) = &item.image_uri {
            if let Some(t) = self.queue_url_image(u, 440) {
                tasks.push(t);
            }
        }
        if let Some(u) = &item.backdrop_uri {
            if let Some(t) = self.queue_url_image(u, 1200) {
                tasks.push(t);
            }
        }
        for person in item.people.iter().take(24) {
            if let Some(u) = &person.image_uri {
                if let Some(t) = self.queue_url_image(u, 240) {
                    tasks.push(t);
                }
            }
        }
        for ep in episodes {
            if let Some(u) = ep.backdrop_uri.as_ref().or(ep.image_uri.as_ref()) {
                if let Some(t) = self.queue_url_image(u, 480) {
                    tasks.push(t);
                }
            }
        }
        tasks
    }

    fn pinned_image_keys(&self) -> std::collections::HashSet<String> {
        let mut pinned = std::collections::HashSet::new();
        let mut add_item = |item: &MediaItem| {
            if let Some(u) = &item.image_uri {
                pinned.insert(cache_key_for_url(u));
            }
        };
        for item in &self.daily.items {
            add_item(item);
        }
        if let Some(pending) = &self.daily.pending {
            for item in &pending.items {
                add_item(item);
            }
        }
        for item in &self.resume_items {
            add_item(item);
        }
        for shelf in &self.home_shelves {
            for item in &shelf.items {
                add_item(item);
            }
        }
        for item in &self.lib_items {
            add_item(item);
        }
        for item in &self.search_results {
            add_item(item);
        }
        for item in &self.favorites {
            add_item(item);
        }
        for item in &self.actors {
            add_item(item);
        }
        for item in &self.person_works {
            add_item(item);
        }
        for item in &self.detail_similar {
            add_item(item);
        }
        if let Some(item) = &self.detail_item {
            add_item(item);
        }
        if let Some(item) = &self.detail_item {
            if let Some(u) = &item.backdrop_uri {
                pinned.insert(cache_key_for_url(u));
            }
            for person in item.people.iter().take(24) {
                if let Some(u) = &person.image_uri {
                    pinned.insert(cache_key_for_url(u));
                }
            }
        }
        for ep in &self.detail_episodes {
            if let Some(u) = ep.backdrop_uri.as_ref().or(ep.image_uri.as_ref()) {
                pinned.insert(cache_key_for_url(u));
            }
        }
        pinned
    }

    fn queue_images_for(&mut self, items: &[MediaItem], max_w: u32) -> Vec<Task<Message>> {
        let mut tasks = Vec::new();
        for item in items {
            if let Some(url) = &item.image_uri {
                if let Some(t) = self.queue_url_image(url, max_w) {
                    tasks.push(t);
                }
            }
        }
        tasks
    }

    fn handle_api_err(&mut self, ctx: &str, err: String) -> Task<Message> {
        if err.contains("会话已失效") {
            return self.update(Message::SessionExpired);
        }
        self.toast = Toast::Error(format!("{ctx}：{err}"));
        Task::none()
    }

    fn wake_player_hud(&mut self) {
        self.player_hud.wake();
    }

    fn apply_volume(&self) {
        let effective = if self.player_muted {
            0.0
        } else {
            self.player_volume
        };
        if let Some(audio) = &self.audio_session {
            let _ = audio.set_volume((effective / 100.0) as f32);
        } else if let Some(sess) = &self.mpv_session {
            let _ = sess.set_volume(effective);
        }
    }

    fn is_loading_view(&self) -> bool {
        match self.page {
            Page::Tab(Tab::Home) => {
                self.home_loading && self.daily.items.is_empty() && self.resume_items.is_empty() && self.home_shelves.is_empty()
            }
            Page::Tab(Tab::Library) => self.lib_loading && self.lib_items.is_empty(),
            Page::Tab(Tab::Favorites) => self.favorites_loading && self.favorites.is_empty(),
            Page::Tab(Tab::Actors) => self.actors_loading && self.actors.is_empty(),
            Page::Search => self.search_loading && self.search_results.is_empty(),
            _ => false,
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        let geometry = window::events().filter_map(|(_, event)| match event {
            window::Event::CloseRequested => Some(Message::WindowClose),
            window::Event::Unfocused => Some(Message::WindowUnfocused),
            window::Event::Moved(_) => Some(Message::WindowMoved),
            window::Event::Resized(size) => Some(Message::WindowResized(size)),
            window::Event::Rescaled(scale) => Some(Message::WindowScaleFactor(scale)),
            _ => None,
        });
        let keys_global = keyboard::listen().filter_map(|event| match event {
            keyboard::Event::ModifiersChanged(modifiers) => {
                Some(Message::ShiftModifierChanged(modifiers.contains(Modifiers::SHIFT)))
            }
            keyboard::Event::KeyPressed { key, modifiers, .. }
                if modifiers.contains(Modifiers::CTRL) =>
            {
                match key {
                    Key::Character(ref c) if c.eq_ignore_ascii_case("f") => Some(Message::ToggleSearchDropdown),
                    Key::Character(ref c) if c.eq_ignore_ascii_case("b") => Some(Message::ToggleCompactDock),
                    Key::Character(ref c) if c == "=" || c == "+" => Some(Message::StepCardWidth(1)),
                    Key::Character(ref c) if c == "-" => Some(Message::StepCardWidth(-1)),
                    Key::Character(ref c) if c == "0" => Some(Message::ResetCardWidth),
                    Key::Character(ref c) if c == "1" => Some(Message::SwitchTab(Tab::Home)),
                    Key::Character(ref c) if c == "2" => Some(Message::SwitchTab(Tab::Library)),
                    Key::Character(ref c) if c == "3" => Some(Message::SwitchTab(Tab::Favorites)),
                    Key::Character(ref c) if c == "4" => Some(Message::SwitchTab(Tab::Actors)),
                    Key::Character(ref c) if c == "5" => Some(Message::SwitchTab(Tab::Local)),
                    Key::Character(ref c) if c == "6" => Some(Message::SwitchTab(Tab::Settings)),
                    _ => None,
                }
            }
            _ => None,
        });

        let pointer = iced::event::listen_with(|event, _status, _window| match event {
            iced::Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                Some(Message::ShiftModifierChanged(modifiers.contains(Modifiers::SHIFT)))
            }
            iced::Event::Mouse(mouse::Event::CursorLeft)
            | iced::Event::Window(window::Event::Unfocused) => Some(Message::DockPointerLost),
            iced::Event::Mouse(mouse::Event::CursorMoved { position }) => {
                Some(Message::CursorMoved([position.x, position.y]))
            }
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                Some(Message::PointerPressed)
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                Some(Message::PointerReleased)
            }
            _ => None,
        });
        let mut subs = vec![geometry, keys_global, pointer];
        subs.extend(self.toast.timeout());
        if self.update_download.is_some() {
            subs.push(
                iced::time::every(Duration::from_millis(120))
                    .map(|_| Message::UpdateProgressTick),
            );
        }
        if self.motion.is_active() {
            subs.push(
                iced::time::every(Duration::from_millis(16)).map(|_| Message::MotionTick),
            );
        } else if self.is_loading_view() {
            // Gentle 30fps breathing wave strictly while skeleton cards are visible.
            subs.push(
                iced::time::every(Duration::from_millis(33)).map(|_| Message::MotionTick),
            );
        }
        if self.qc_modal_open && self.qc_secret.is_some() {
            subs.push(
                iced::time::every(Duration::from_secs(3)).map(|_| Message::QuickConnectTick),
            );
        }
        if matches!(self.page, Page::Tab(Tab::Home)) && self.session.is_some() {
            subs.push(iced::time::every(Duration::from_secs(60)).map(|_| Message::CheckDailyPicks));
            if self.daily.items.len() > 1 && !self.hero_hovered && !self.daily.loading {
                subs.push(iced::time::every(Duration::from_secs(5)).map(|_| Message::HeroAutoTick));
            }
        }

        if matches!(self.page, Page::Player) {
            let keys_playing = keyboard::listen().filter_map(|event| match event {
                keyboard::Event::KeyPressed { key, modifiers, .. } => match key {
                    Key::Named(Named::Escape) => Some(Message::PlayerEscape),
                    Key::Named(Named::Space) => Some(Message::PlayerTogglePause),
                    Key::Named(Named::ArrowLeft) => Some(Message::PlayerSeekDelta(
                        if modifiers.contains(Modifiers::SHIFT) { -30.0 } else { -10.0 },
                    )),
                    Key::Named(Named::ArrowRight) => Some(Message::PlayerSeekDelta(
                        if modifiers.contains(Modifiers::SHIFT) { 30.0 } else { 10.0 },
                    )),
                    Key::Named(Named::ArrowUp) => Some(Message::PlayerAdjustVolume(5.0)),
                    Key::Named(Named::ArrowDown) => Some(Message::PlayerAdjustVolume(-5.0)),
                    Key::Named(Named::F11) => Some(Message::PlayerToggleFullscreen),
                    Key::Character(ref c) if c.eq_ignore_ascii_case("d") && modifiers.contains(Modifiers::CTRL) => {
                        Some(Message::PlayerToggleDiagnostics)
                    }
                    Key::Character(ref c) if c.eq_ignore_ascii_case("f") => {
                        Some(Message::PlayerToggleFullscreen)
                    }
                    Key::Character(ref c) if c.eq_ignore_ascii_case("m") => {
                        Some(Message::PlayerToggleMute)
                    }
                    _ => None,
                },
                _ => None,
            });
            let wheel_vol = iced::event::listen_with(|event, _status, _window| match event {
                iced::Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                    let dy = match delta {
                        mouse::ScrollDelta::Lines { y, .. } => y,
                        mouse::ScrollDelta::Pixels { y, .. } => y / 30.0,
                    };
                    if dy.abs() > 0.1 {
                        Some(Message::PlayerAdjustVolume(if dy > 0.0 { 5.0 } else { -5.0 }))
                    } else {
                        None
                    }
                }
                _ => None,
            });
            subs.push(keys_playing);
            subs.push(wheel_vol);
            subs.push(iced::time::every(Duration::from_millis(16)).map(|_| Message::PlayerFrameTick));
            if self.active_plan.is_some() {
                subs.push(iced::time::every(Duration::from_secs(1)).map(|_| Message::PlayerTick));
            }
        } else if self.motion.ui.blocks_body()
            || self.search_dropdown_open
            || self.shortcuts_modal_open
            || self.context_menu.is_some()
            || self.confirm_remove_local.is_some()
            || self.lib_sort_menu_open
            || self.lib_filter_dialog_open
            || self.update_state.modal_open
        {
            let settings_menu_open = self.settings_menu.is_some();
            let keys_close = keyboard::listen().with(settings_menu_open).filter_map(|(settings_menu_open, event)| match event {
                keyboard::Event::KeyPressed {
                    key: Key::Named(Named::Escape),
                    ..
                } => Some(Message::CloseOverlays),
                keyboard::Event::KeyPressed { key: Key::Named(Named::ArrowDown), .. } if settings_menu_open => Some(Message::SettingsMenuStep(1)),
                keyboard::Event::KeyPressed { key: Key::Named(Named::ArrowUp), .. } if settings_menu_open => Some(Message::SettingsMenuStep(-1)),
                keyboard::Event::KeyPressed { key: Key::Named(Named::Enter), .. } if settings_menu_open => Some(Message::SettingsMenuConfirm),
                _ => None,
            });
            subs.push(keys_close);
        } else {
            let keys_nav = keyboard::listen().filter_map(|event| match event {
                keyboard::Event::KeyPressed {
                    key: Key::Named(Named::Escape),
                    ..
                } => Some(Message::GoBack),
                _ => None,
            });
            subs.push(keys_nav);
        }
        Subscription::batch(subs)
    }

    fn refresh_diag_text(&mut self) {
        if let Some(sess) = &self.mpv_session {
            let d = sess.runtime().read_safe_diagnostics();
            self.player_diag_text = format!(
                "{} / {} | hwdec={} | {}x{} {:.1}fps | drop={} | cache={:.1}s",
                d.video_codec, d.audio_codec, d.hwdec_current, d.width, d.height, d.fps, d.dropped_frames, d.cache_sec
            );
        }
    }

    fn update_smtc(&self) {
        if let (Some(smtc), Some(title)) = (&self.smtc, &self.active_title) {
            smtc.update(&SmtcMetadata {
                title: title.clone(),
                subtitle: "PEeK".into(),
                playing: !self.player_paused,
                position_ms: self.player_pos_ms,
                duration_ms: self.player_dur_ms,
            });
        }
    }

    fn report_progress_if_remote(&self, stopped: bool) -> Task<Message> {
        let (Some(plan), Some(sess)) = (self.active_plan.clone(), self.session.clone()) else {
            return Task::none();
        };
        if !plan.is_remote {
            return Task::none();
        }
        let endpoint = if stopped {
            "Sessions/Playing/Stopped"
        } else {
            "Sessions/Playing/Progress"
        };
        let pos = self.player_pos_ms;
        let paused = self.player_paused;
        let client = self.client.clone();
        Task::future(async move {
            let _ = client.report_playback(&sess, endpoint, &plan, pos, paused).await;
        })
        .discard()
    }

    fn view(&self) -> Element<'_, Message> {
        let palette = PeekPalette::for_preset(self.settings.theme_preset);
        views::build_app(ViewState {
            palette,
            rounded_window: self.window_frame.as_ref().is_some_and(WindowFrame::is_rounded),
            window_size: self.window_size,
            compact_dock: self.compact_dock,
            page: &self.page,
            session: self.session.as_ref(),
            saved_servers: &self.saved_servers,
            settings: &self.settings,
            settings_section: self.settings_section,
            settings_storage_advanced: self.settings_storage_advanced,
            settings_updates_advanced: self.settings_updates_advanced,
            backend: &self.backend,
            cache_count: self.cache_count,
            toast: self.toast.text(),
            search_dropdown_open: self.search_dropdown_open,
            shortcuts_modal_open: self.shortcuts_modal_open,
            context_menu: self.context_menu.as_ref().map(|(it, pos)| (it, *pos)),
            confirm_remove_local: self
                .confirm_remove_local
                .as_ref()
                .map(|(id, name)| (id.as_str(), name.as_str())),
            qc_modal_open: self.qc_modal_open,
            qc_code: self.qc_code.as_deref(),
            qc_status: &self.qc_status,
            qc_busy: self.qc_busy,
            server_url_input: &self.server_url_input,
            discovered: self.discovered.as_ref(),
            username_input: &self.username_input,
            password_input: &self.password_input,
            auth_error: self.auth_error.as_deref(),
            auth_busy: self.auth_busy,
            home_loading: self.home_loading,
            resume_items: &self.resume_items,
            home_shelves: &self.home_shelves,
            library_views: &self.library_views,
            lib_parent_id: self.lib_parent_id.as_deref(),
            lib_path: &self.lib_path,
            lib_sort: self.lib_sort,
            lib_kind: self.lib_kind,
            lib_status: self.lib_status,
            lib_bulk_mode: self.lib_bulk_mode,
            lib_selected: &self.lib_selected,
            lib_year: &self.lib_year,
            lib_search: &self.lib_search,
            lib_items: &self.lib_items,
            lib_total: self.lib_total,
            lib_loading: self.lib_loading,
            lib_sort_menu_open: self.lib_sort_menu_open,
            lib_filter_dialog_open: self.lib_filter_dialog_open,
            lib_filter_draft_kind: self.lib_filter_draft_kind,
            lib_filter_draft_status: self.lib_filter_draft_status,
            lib_filter_draft_year: &self.lib_filter_draft_year,
            lib_filter_draft_search: &self.lib_filter_draft_search,
            lib_filter_year_error: self.lib_filter_year_error.as_deref(),
            search_input: &self.search_input,
            search_history: &self.search_history,
            search_results: &self.search_results,
            search_loading: self.search_loading,
            favorites: &self.favorites,
            favorites_loading: self.favorites_loading,
            has_undo_unfav: self.last_unfav_id.is_some(),
            actors: &self.actors,
            actors_total: self.actors_total,
            actors_loading: self.actors_loading,
            person_works: &self.person_works,
            detail_item: self.detail_item.as_ref(),
            detail_seasons: &self.detail_seasons,
            detail_episodes: &self.detail_episodes,
            detail_similar: &self.detail_similar,
            detail_selected_season: self.detail_selected_season.as_deref(),
            detail_selected_source: self.detail_selected_source.as_deref(),
            detail_overview_expanded: self.detail_overview_expanded,
            detail_loading: self.detail_loading,
            local_libraries: &self.local_libraries,
            local_draft: &self.local_draft,
            local_active_root: self.local_active_root.as_ref(),
            local_current_dir: self.local_current_dir.as_deref(),
            local_entries: &self.local_entries,
            local_error: self.local_error.as_deref(),
            local_strm_preview: self.local_strm_preview.as_deref(),
            images: &self.image_handles,
            active_title: self.active_title.as_deref(),
            active_item_id: self.active_item.as_ref().map(|i| i.id.as_str()),
            player_paused: self.player_paused,
            player_pos_ms: self.player_pos_ms,
            player_dur_ms: self.player_dur_ms,
            player_seek_preview_ms: self.player_seek_preview_ms,
            player_volume: self.player_volume,
            player_muted: self.player_muted,
            player_speed: self.player_speed,
            player_show_diag: self.player_show_diag,
            player_diag_text: &self.player_diag_text,
            player_tracks: &self.player_tracks,
            player_chapters: &self.player_chapters,
            player_hover_ms: self.player_hover_ms,
            player_buffered_ms: self.player_buffered_ms,
            player_method: self.player_method,
            player_popover: self.player_popover,
            player_fullscreen: self.player_fullscreen,
            player_hud_t: self.player_hud.t,
            player_hud_slide: self.player_hud.slide(),
            player_loading_stage: self.player_loading_stage.as_deref(),
            player_error: self.player_error.as_deref(),
            player_episodes: &self.detail_episodes,
            video_frame: &self.video_frame,
            theme_preset: self.settings.theme_preset,
            motion: &self.motion,
            current_scroll_y: self.current_scroll_y,
            hero_index: self.hero_index,
            daily: &self.daily,
            poster_accent: self.poster_accent,
            rail_offsets: &self.home_rail_offsets,
            rail_max_extents: &self.home_rail_max_extents,
            shift_held: self.shift_held,
            update: &self.update_state,
        })
    }
}

fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

/// `--test-player` only: fake episodes, chapters, tracks, buffer head and delivery method so the
/// island / rail / popovers can be screenshotted offline. `PEEK_TEST_PLAYER_PANEL` opens one
/// panel directly (`diag|rate|audio|subs|episodes|chapters|quality|hover`); diagnostics stay on
/// by default so the verify runbook's `interop-d3d11` check keeps working.
fn seed_test_player_media(app: &mut PeekApp) {
    use peek_domain::PlaybackMethod;
    let secs = |m: u64, s: u64| (m * 60 + s) * 1000;
    app.player_chapters = vec![
        MediaChapter { name: "片头".into(), start_position_ms: 0 },
        MediaChapter { name: "第一幕 · 启程".into(), start_position_ms: secs(3, 0) },
        MediaChapter { name: "第二幕 · 穿越".into(), start_position_ms: secs(18, 30) },
        MediaChapter { name: "第三幕 · 归途".into(), start_position_ms: secs(52, 10) },
        MediaChapter { name: "第四幕 · 黎明".into(), start_position_ms: secs(98, 20) },
        MediaChapter { name: "片尾".into(), start_position_ms: secs(136, 0) },
    ];
    let episodes: Vec<MediaItem> = (1..=8)
        .map(|n| MediaItem {
            id: format!("test-ep-{n}"),
            name: format!("离线样例 · 第 {n:02} 集"),
            kind: MediaItemKind::Episode,
            parent_index_number: Some(1),
            index_number: Some(n),
            run_time_ms: Some(142 * 60 * 1000),
            resume_position_ms: if n == 2 { secs(31, 5) } else { 0 },
            played: n == 1,
            ..Default::default()
        })
        .collect();
    app.active_item = episodes.get(2).cloned();
    app.detail_episodes = episodes;
    let track = |id: i64, kind: &str, title: &str, lang: &str, codec: &str, ch: u32, sel: bool, def: bool, ext: bool| -> TrackInfo {
        TrackInfo {
            id,
            kind: kind.into(),
            title: title.into(),
            lang: lang.into(),
            codec: codec.into(),
            selected: sel,
            default: def,
            forced: false,
            external: ext,
            audio_channels: ch,
        }
    };
    app.player_tracks = vec![
        track(1, "audio", "国语 5.1", "chi", "aac", 6, true, true, false),
        track(2, "audio", "English 7.1", "eng", "truehd", 8, false, false, false),
        track(3, "audio", "日语评论音轨", "jpn", "aac", 2, false, false, true),
        track(4, "sub", "简体中文", "chi", "srt", 0, true, true, false),
        track(5, "sub", "English SDH", "eng", "ass", 0, false, false, false),
        track(6, "sub", "繁體中文", "zho", "srt", 0, false, false, true),
    ];
    app.player_buffered_ms = app.player_pos_ms + secs(38, 0);
    app.player_method = Some(PlaybackMethod::DirectPlay);
    let panel = std::env::var("PEEK_TEST_PLAYER_PANEL").unwrap_or_default();
    app.player_show_diag = panel.is_empty() || panel == "diag";
    if panel == "autohide" {
        // Real 3s auto-hide countdown so the slide/fade choreography can be captured offline.
        app.player_hud.active_at = Instant::now();
    }
    app.player_popover = match panel.as_str() {
        "rate" => PlayerPopover::Speed,
        "audio" => PlayerPopover::Audio,
        "subs" => PlayerPopover::Subtitles,
        "episodes" => PlayerPopover::Episodes,
        "chapters" => PlayerPopover::Chapters,
        "quality" => PlayerPopover::Quality,
        "hover" => {
            app.player_hover_ms = Some(secs(62, 45));
            PlayerPopover::None
        }
        _ => PlayerPopover::None,
    };
}

fn sample_memory() -> (f64, f64) {
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    unsafe {
        let mut pmc = std::mem::zeroed::<PROCESS_MEMORY_COUNTERS_EX>();
        pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        if GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&mut pmc as *mut PROCESS_MEMORY_COUNTERS_EX) as *mut _,
            pmc.cb,
        ) != 0
        {
            let mb = 1024.0 * 1024.0;
            (pmc.WorkingSetSize as f64 / mb, pmc.PrivateUsage as f64 / mb)
        } else {
            (0.0, 0.0)
        }
    }
}

#[cfg(test)]
mod icon_tests {
    use super::load_window_icon;

    #[test]
    fn window_icon_decodes_from_embedded_png() {
        assert!(load_window_icon().is_some());
    }
}
