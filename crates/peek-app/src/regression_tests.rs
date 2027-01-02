use super::*;
use std::fs;
use updater::{InstallKind, ReleaseInfo, UpdateDownloadHandle, UpdateStatus};

pub struct TestDir(pub PathBuf);

impl TestDir {
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "peek-{name}-{}-{}",
            std::process::id(),
            now_millis()
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn release(base: &str) -> ReleaseInfo {
    ReleaseInfo {
        tag_name: "v1.0.0".into(),
        version: "1.0.0".into(),
        html_url: base.into(),
        body: String::new(),
        asset_name: "test.zip".into(),
        asset_url: format!("{base}/test.zip"),
        asset_size: 3,
        sha256sums_url: Some(format!("{base}/SHA256SUMS.txt")),
        install_kind: InstallKind::Portable,
    }
}

// Drop the startup tasks. Drive the same message handlers as the UI without a window or network.
fn app(dir: &TestDir) -> PeekApp {
    let backend = BackendChoice {
        backend: "vulkan",
        adapter_name: String::new(),
        fallback_used: false,
        reason: "test".into(),
    };
    let (mut app, _) =
        PeekApp::boot_in(Instant::now(), true, false, backend, dir.0.clone(), &dir.0);
    app.session = Some(AuthenticatedServer {
        server: DiscoveredServer {
            kind: peek_domain::ServerKind::Emby,
            name: String::new(),
            version: String::new(),
            server_id: "test".into(),
            api_base_uri: "http://localhost/".parse().unwrap(),
        },
        user_id: "u".into(),
        user_name: String::new(),
        device_id: String::new(),
        access_token: String::new(),
    });
    app
}

fn item(id: &str) -> MediaItem {
    MediaItem {
        id: id.into(),
        name: id.into(),
        image_uri: Some(format!("http://localhost/poster/{id}").parse().unwrap()),
        ..Default::default()
    }
}

fn picks(app: &mut PeekApp, ids: &[&str]) {
    app.daily.loading = true;
    let _ = app.apply_picks(PicksResult {
        day: "2026-01-01".into(),
        items: Ok(ids.iter().map(|id| item(id)).collect()),
    });
}

fn poster(app: &mut PeekApp, id: &str, success: bool) {
    let key = cache_key_for_url(item(id).image_uri.as_ref().unwrap());
    let payload = success.then(|| (Handle::from_rgba(1, 1, vec![0, 0, 0, 255]), [0.0; 3]));
    let _ = app.update(Message::ImageLoaded(key, payload));
}

fn saved(app: &PeekApp) -> Vec<String> {
    let profile = app.session.as_ref().unwrap().profile_id();
    app.storage.daily_picks(&profile).unwrap().unwrap().1
}

fn library_ticket(app: &PeekApp, append: bool) -> crate::library_cache::Ticket {
    crate::library_cache::Ticket { generation: app.library.generation, key: app.library.key.clone(),
        start: if append { app.lib_items.len() } else { 0 }, append }
}

#[test]
fn library_cache_restores_browse_revalidates_and_keeps_cached_items_on_error() {
    let dir = TestDir::new("library-cache");
    {
        let mut a = app(&dir);
        a.restore_library_browse();
        a.lib_search = "archive".into();
        a.lib_year = "2024".into();
        a.lib_sort = MediaLibrarySort::DateCreatedDesc;
        a.page = Page::Tab(Tab::Library);
        let _ = a.load_library_task(false);
        let ticket = library_ticket(&a, false);
        let _ = a.update(Message::LibraryLoaded(ticket, Ok((vec![item("one"), item("two")], 80))));
        a.library_scrolled(415.0);
        a.persist_library_browse();
    }
    let mut a = app(&dir);
    a.restore_library_browse();
    assert_eq!(a.lib_search, "archive");
    assert_eq!(a.lib_year, "2024");
    assert_eq!(a.lib_sort, MediaLibrarySort::DateCreatedDesc);
    assert_eq!(a.library.scroll, 415.0);
    a.page = Page::Tab(Tab::Library);
    let _ = a.load_library_task(false);
    assert!(a.lib_loading);
    assert_eq!(a.lib_items[0].id, "one");
    assert_eq!(a.current_scroll_y, 415.0);
    // A short skeleton viewport report must not erase the restore target.
    a.library_scrolled(0.0);
    assert_eq!(a.library.scroll, 415.0);
    let ticket = library_ticket(&a, false);
    let _ = a.update(Message::LibraryLoaded(ticket, Err("offline".into())));
    assert!(!a.lib_loading);
    assert_eq!(a.lib_items.len(), 2);
}

#[test]
fn library_rejects_stale_queries_deduplicates_pages_and_isolates_accounts() {
    let dir = TestDir::new("library-requests");
    let mut a = app(&dir);
    let _ = a.load_library_task(false);
    let stale = library_ticket(&a, false);
    a.lib_search = "new query".into();
    let _ = a.load_library_task(false);
    let _ = a.update(Message::LibraryLoaded(stale, Ok((vec![item("stale")], 1))));
    assert!(a.lib_items.is_empty());
    assert!(a.lib_loading);
    let ticket = library_ticket(&a, false);
    let _ = a.update(Message::LibraryLoaded(ticket, Ok((vec![item("one")], 3))));
    let _ = a.load_library_task(true);
    let ticket = library_ticket(&a, true);
    let _ = a.update(Message::LibraryLoaded(ticket, Ok((vec![item("one"), item("two")], 3))));
    assert_eq!(a.lib_items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["one", "two"]);
    let previous_scope = a.library.scope.clone();
    a.session.as_mut().unwrap().user_id = "other-user".into();
    let _ = a.load_library_task(false);
    assert_ne!(a.library.scope, previous_scope);
    assert!(a.lib_items.is_empty());
    assert!(a.lib_search.is_empty());
}

#[test]
fn shuffle_waits_only_for_visible_posters_then_commits_and_animates_once() {
    let dir = TestDir::new("shuffle");
    let mut app = app(&dir);
    picks(&mut app, &["old"]);
    poster(&mut app, "old", true);
    picks(&mut app, &["front", "next", "hidden", "last"]);
    let token = app.daily.pending.as_ref().unwrap().started;
    poster(&mut app, "next", true);
    poster(&mut app, "front", true);
    assert!(app.daily.loading && app.motion.hero_turn.is_none());
    assert_eq!(app.daily.items[0].id, "old");
    assert_eq!(saved(&app), ["old"]);
    poster(&mut app, "last", true);
    assert!(!app.daily.loading && app.daily.pending.is_none());
    assert!(app.motion.hero_turn.as_ref().unwrap().replacement);
    assert_eq!(saved(&app), ["front", "next", "hidden", "last"]);

    // A timer from the first batch cannot finalize the next one.
    picks(&mut app, &["late"]);
    let _ = app.update(Message::PicksTimeout(token));
    assert!(app.daily.loading);
    poster(&mut app, "late", false);
    assert!(!app.daily.loading);
    assert_eq!(app.daily.items[0].id, "front");
    assert_eq!(saved(&app)[0], "front");
}

#[test]
fn shuffle_timeout_preserves_old_batch_and_late_art_can_be_reused() {
    let dir = TestDir::new("timeout");
    let mut app = app(&dir);
    picks(&mut app, &["old"]);
    poster(&mut app, "old", true);
    picks(&mut app, &["new"]);
    let token = app.daily.pending.as_ref().unwrap().started;
    let _ = app.update(Message::PicksTimeout(token));
    poster(&mut app, "new", true);
    assert_eq!(saved(&app), ["old"]);
    assert!(!app.daily.loading && app.motion.hero_turn.is_none());
    picks(&mut app, &["new"]);
    assert_eq!(saved(&app), ["new"]);
    assert!(app.motion.hero_turn.is_some() && app.daily.pending.is_none());
}

#[test]
fn side_poster_timeout_does_not_block_a_ready_front() {
    let dir = TestDir::new("side");
    let mut app = app(&dir);
    picks(&mut app, &["old"]);
    poster(&mut app, "old", true);
    picks(&mut app, &["new", "slow"]);
    poster(&mut app, "new", true);
    let token = app.daily.pending.as_ref().unwrap().started;
    let _ = app.update(Message::PicksTimeout(token));
    assert_eq!(saved(&app), ["new", "slow"]);
    assert!(app.motion.hero_turn.is_some());
    app.reset_home();
    poster(&mut app, "slow", true);
    assert!(app.daily.items.is_empty() && app.motion.hero_turn.is_none());
}

#[test]
fn settings_section_and_advanced_disclosure_state_toggle_independently() {
    let dir = TestDir::new("settings_sections");
    let mut app = app(&dir);
    assert_eq!(app.settings_section, SettingsSection::Appearance);
    assert!(!app.settings_storage_advanced);
    assert!(!app.settings_updates_advanced);

    let _ = app.update(Message::SettingsSelectSection(SettingsSection::Updates));
    assert_eq!(app.settings_section, SettingsSection::Updates);

    let _ = app.update(Message::SettingsToggleAdvanced(SettingsSection::Updates));
    assert!(app.settings_updates_advanced && !app.settings_storage_advanced);

    let _ = app.update(Message::SettingsToggleAdvanced(SettingsSection::Storage));
    assert!(app.settings_storage_advanced && app.settings_updates_advanced);

    let _ = app.update(Message::SettingsToggleAdvanced(SettingsSection::Updates));
    assert!(!app.settings_updates_advanced && app.settings_storage_advanced);
}

fn seed_previous_video(app: &mut PeekApp) {
    app.page = Page::Player;
    app.active_item = Some(item("old"));
    app.active_title = Some("Previous video".into());
    app.player_pos_ms = 12_000;
    app.player_dur_ms = 60_000;
    app.player_buffered_ms = 20_000;
    app.player_last_click = Some(Instant::now());
    app.video_frame = FrameSnapshot {
        mode: peek_mpv::TransportMode::SoftwareUpload,
        width: 2,
        height: 1,
        generation: 17,
        frame_seq: 23,
        has_video_frame: true,
        sw_rgba: Some(Arc::new(vec![255; 8])),
        ..Default::default()
    };
}

#[test]
fn player_stop_discards_the_previous_frame_and_media_state() {
    let dir = TestDir::new("player_stop");
    let mut app = app(&dir);
    seed_previous_video(&mut app);
    let _ = app.update(Message::PlayerStop);
    assert!(!matches!(app.page, Page::Player));
    assert!(app.mpv_session.is_none() && app.audio_session.is_none());
    assert_eq!(app.video_frame.frame_seq, 0);
    assert_eq!(app.video_frame.nt_handles, [0, 0]);
    assert!(app.video_frame.sw_rgba.is_none());
    assert_eq!(
        (app.player_pos_ms, app.player_dur_ms, app.player_buffered_ms),
        (0, 0, 0)
    );
    assert!(app.active_item.is_none() && app.active_plan.is_none());
    assert!(app.player_last_click.is_none());
}

#[test]
fn new_playback_starts_with_an_empty_frame_while_resolving_the_plan() {
    let dir = TestDir::new("player_replace");
    let mut app = app(&dir);
    seed_previous_video(&mut app);
    app.mpv_available = true;
    // The task is intentionally dropped, so no network request or media playback occurs.
    let _ = app.start_playback_task(item("next"), None, None);
    assert_eq!(app.video_frame.frame_seq, 0);
    assert!(app.video_frame.sw_rgba.is_none());
    assert!(app.mpv_session.is_none() && app.active_plan.is_none());
    assert_eq!(app.active_item.as_ref().unwrap().id, "next");
    assert_eq!(
        (app.player_pos_ms, app.player_dur_ms, app.player_buffered_ms),
        (0, 0, 0)
    );
    assert!(app.player_last_click.is_none());
    assert!(app.player_loading_stage.is_some());
}

fn unused_playback_plan() -> PlaybackPlan {
    PlaybackPlan {
        item_id: "old".into(),
        media_source_id: None,
        play_session_id: None,
        method: PlaybackMethod::LocalFile,
        stream_url: "unused-test-source".into(),
        http_headers: Vec::new(),
        start_position_ms: 0,
        hwdec: peek_domain::HardwareDecodingMode::Automatic,
        is_remote: false,
    }
}

#[test]
fn closed_player_ignores_late_playback_plans_and_errors() {
    let dir = TestDir::new("player_late_plan");
    let mut app = app(&dir);
    app.mpv_available = true;
    let _ = app.start_playback_task(item("old"), None, None);
    let request_id = app.player_request_id;
    let _ = app.update(Message::PlayerStop);
    let _ = app.update(Message::PlaybackPlanReady {
        request_id,
        result: Ok((item("old"), unused_playback_plan(), "local")),
        resolve_ms: 0,
    });
    let _ = app.update(Message::PlaybackPlanReady {
        request_id,
        result: Err("late error".into()),
        resolve_ms: 0,
    });
    // Accepting either result would reopen the player or create a render session.
    assert!(!matches!(app.page, Page::Player));
    assert!(app.mpv_session.is_none() && app.active_item.is_none());
    assert!(app.player_error.is_none() && app.player_loading_stage.is_none());
    assert_eq!(app.video_frame.frame_seq, 0);
    let _ = app.update(Message::PlayerTick);
    assert!(app.audio_session.is_none());
}

#[test]
fn replacement_player_ignores_previous_requests_including_the_same_item() {
    let dir = TestDir::new("player_request_order");
    let mut app = app(&dir);
    app.mpv_available = true;
    let _ = app.start_playback_task(item("same"), None, None);
    let old_request = app.player_request_id;
    let _ = app.start_playback_task(item("same"), Some(5000), None);
    let request_id = app.player_request_id;
    assert_ne!(request_id, old_request);
    let _ = app.update(Message::PlaybackPlanReady {
        request_id: old_request,
        result: Ok((item("old"), unused_playback_plan(), "local")),
        resolve_ms: 0,
    });
    let _ = app.update(Message::PlaybackPlanReady {
        request_id: old_request,
        result: Err("old error".into()),
        resolve_ms: 0,
    });
    assert!(app.mpv_session.is_none() && app.active_plan.is_none());
    assert_eq!(app.active_item.as_ref().unwrap().id, "same");
    assert!(app.player_error.is_none() && app.player_loading_stage.is_some());
    let _ = app.update(Message::PlaybackPlanReady {
        request_id,
        result: Err("current error".into()),
        resolve_ms: 0,
    });
    assert!(
        app.player_error
            .as_deref()
            .unwrap()
            .contains("current error")
    );
}

#[test]
fn leaving_the_player_through_back_or_tab_navigation_releases_the_frame() {
    for message in [Message::GoBack, Message::SwitchTab(Tab::Settings)] {
        let dir = TestDir::new("player_navigation");
        let mut app = app(&dir);
        seed_previous_video(&mut app);
        let _ = app.update(message);
        assert!(!matches!(app.page, Page::Player));
        assert_eq!(app.video_frame.frame_seq, 0);
        assert!(app.active_item.is_none() && app.mpv_session.is_none());
    }
}

#[test]
fn render_session_inits_gpu_interop_and_draws_test_pattern_then_player_stop_releases_it() {
    let dir = TestDir::new("player_session_release");
    let mut app = app(&dir);
    let mut previous_generation = 0;
    for _ in 0..2 {
        let session = MpvRenderSession::new(None).expect("offline render session");
        let mailbox = session.mailbox();
        let initial = mailbox.snapshot();
        assert_ne!(initial.generation, previous_generation);
        assert!(!initial.has_video_frame);
        previous_generation = initial.generation;
        session.render_test_pattern();
        let deadline = Instant::now() + Duration::from_secs(3);
        while !mailbox.snapshot().has_video_frame && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        app.video_frame = mailbox.snapshot();
        assert!(app.video_frame.has_video_frame);
        app.mpv_session = Some(session);
        app.page = Page::Player;
        let _ = app.update(Message::PlayerStop);
        assert!(app.mpv_session.is_none() && !app.video_frame.has_video_frame);
        // An external mailbox clone must no longer expose closed GPU handles or old pixels.
        let released = mailbox.snapshot();
        assert_eq!(released.nt_handles, [0, 0]);
        assert_eq!(
            (released.width, released.height, released.frame_seq),
            (0, 0, 0)
        );
        assert!(released.sw_rgba.is_none() && !released.has_video_frame);
        let _ = app.update(Message::PlayerFrameTick);
        assert_eq!(app.video_frame.frame_seq, 0);
    }
}

#[test]
fn parallel_mpv_init_handles_arrival_orders_errors_and_stale_sessions() {
    let dir = TestDir::new("parallel_mpv_init");
    let mut app = app(&dir);
    app.mpv_available = true;

    // 3. MpvSessionReady error is surfaced cleanly and blocks late PlaybackPlanReady.
    // Runs unconditionally without requiring libmpv-2.dll (headless CI safe).
    let _ = app.start_playback_task(item("c"), None, None);
    let req3 = app.player_request_id;
    let _ = app.update(Message::MpvSessionReady {
        request_id: req3,
        result: Err("boom".into()),
        init_ms: 10,
        initial_size: None,
    });
    assert!(app.player_error.as_deref().unwrap().contains("boom"));
    assert!(app.player_loading_stage.is_none());
    let _ = app.update(Message::PlaybackPlanReady {
        request_id: req3,
        result: Ok((item("c"), unused_playback_plan(), "cached_http_direct")),
        resolve_ms: 1,
    });
    assert!(app.active_plan.is_none());
    assert!(app.player_error.as_deref().unwrap().contains("boom"));
    let _ = app.update(Message::PlayerStop);

    if peek_mpv::locate_libmpv().is_none() {
        return;
    }

    // 1. PlaybackPlanReady arrives before MpvSessionReady -> buffered in pending_playback.
    let _ = app.start_playback_task(item("a"), None, None);
    let req1 = app.player_request_id;
    let _ = app.update(Message::PlaybackPlanReady {
        request_id: req1,
        result: Ok((item("a"), unused_playback_plan(), "cached_http_direct")),
        resolve_ms: 2,
    });
    assert!(app.pending_playback.is_some());
    assert!(app.active_plan.is_none());
    assert_eq!(app.player_loading_stage.as_deref(), Some("正在初始化播放器…"));

    let sess1 = MpvRenderSession::new_with_size(None, Some((640, 360))).expect("offline session");
    let _ = app.update(Message::MpvSessionReady {
        request_id: req1,
        result: Ok(crate::messages::ReadyMpvSession::new(sess1)),
        init_ms: 100,
        initial_size: Some((640, 360)),
    });
    assert!(app.pending_playback.is_none());
    assert!(app.mpv_session.is_some());
    assert!(app.active_plan.is_some());
    assert_eq!((app.video_frame.width, app.video_frame.height), (640, 360));
    assert_eq!(app.player_loading_stage.as_deref(), Some("正在缓冲画面…"));
    let _ = app.update(Message::PlayerStop);
    assert!(app.mpv_session.is_none());

    // 2. MpvSessionReady arrives before PlaybackPlanReady -> attached immediately, opens on plan.
    let _ = app.start_playback_task(item("b"), None, None);
    let req2 = app.player_request_id;
    let sess2 = MpvRenderSession::new_with_size(None, Some((640, 360))).expect("offline session");
    let _ = app.update(Message::MpvSessionReady {
        request_id: req2,
        result: Ok(crate::messages::ReadyMpvSession::new(sess2)),
        init_ms: 80,
        initial_size: Some((640, 360)),
    });
    assert!(app.mpv_session.is_some());
    assert!(app.active_plan.is_none());
    let _ = app.update(Message::PlaybackPlanReady {
        request_id: req2,
        result: Ok((item("b"), unused_playback_plan(), "detail_http_direct")),
        resolve_ms: 25,
    });
    assert!(app.pending_playback.is_none());
    assert!(app.active_plan.is_some());
    let _ = app.update(Message::PlayerStop);

    // 4. Stale MpvSessionReady after PlayerStop is ignored and does not reattach.
    let _ = app.start_playback_task(item("d"), None, None);
    let req4 = app.player_request_id;
    let _ = app.update(Message::PlayerStop);
    let stale_sess = MpvRenderSession::new_with_size(None, Some((320, 180))).expect("stale session");
    let stale_slot = crate::messages::ReadyMpvSession::new(stale_sess);
    let _ = app.update(Message::MpvSessionReady {
        request_id: req4,
        result: Ok(stale_slot.clone()),
        init_ms: 50,
        initial_size: Some((320, 180)),
    });
    assert!(app.mpv_session.is_none());
    assert!(!matches!(app.page, Page::Player));
    assert!(stale_slot.take().is_none(), "stale session must be taken for cleanup");
}

#[test]
fn cancel_wins_over_queued_download_success() {
    let dir = TestDir::new("cancel");
    let mut app = app(&dir);
    let rel = release("http://localhost");
    let path = dir.0.join("test.zip");
    fs::write(&path, b"abc").unwrap();
    app.update_download = Some(Arc::new(UpdateDownloadHandle::new(3)));
    app.update_state.status = UpdateStatus::Verifying(rel.clone());
    let _ = app.update(Message::UpdateCheckResult {
        manual: false,
        result: Ok(None),
    });
    assert!(matches!(
        app.update_state.status,
        UpdateStatus::Verifying(_)
    ));
    let _ = app.update(Message::UpdateCancelDownload);
    let _ = app.update(Message::UpdateDownloadFinished(Ok((rel, path.clone()))));
    assert!(app.update_download.is_none() && !path.exists());
    assert!(matches!(
        app.update_state.status,
        UpdateStatus::Available(_)
    ));
}

fn finish_ui_motion(app: &mut PeekApp) {
    let now = Instant::now() + Duration::from_secs(1);
    // A section switch has an outgoing and an incoming phase.
    app.motion.ui.tick(now);
    app.motion.ui.tick(now + Duration::from_secs(1));
}

#[test]
fn motion_latest_settings_category_wins_after_rapid_selection() {
    let dir = TestDir::new("motion_settings_latest");
    let mut app = app(&dir);
    app.page = Page::Tab(Tab::Settings);
    for section in [
        SettingsSection::Updates,
        SettingsSection::Playback,
        SettingsSection::Storage,
        SettingsSection::Appearance,
        SettingsSection::Account,
        SettingsSection::Updates,
        SettingsSection::Storage,
        SettingsSection::Playback,
        SettingsSection::Appearance,
        SettingsSection::Storage,
        SettingsSection::Updates,
        SettingsSection::Playback,
    ] {
        let _ = app.update(Message::SettingsSelectSection(section));
        assert_eq!(app.settings_section, section);
        assert_eq!(app.motion.ui.section.target, section);
    }
    finish_ui_motion(&mut app);
    assert_eq!(app.motion.ui.section.displayed, SettingsSection::Playback);
    assert_eq!(app.motion.ui.section.opacity.value, 1.0);
    for (i, tween) in app.motion.ui.nav.iter().enumerate() {
        assert_eq!(tween.value, if i == 1 { 1.0 } else { 0.0 });
    }
    assert!(!app.motion.ui.active());
}

#[test]
fn motion_closed_overlay_keeps_exit_payload_and_blocks_dock_until_unmounted() {
    let dir = TestDir::new("motion_overlay_exit");
    let mut app = app(&dir);
    app.page = Page::Tab(Tab::Settings);
    let _ = app.update(Message::OpenContextMenu(item("menu")));
    finish_ui_motion(&mut app);
    assert!(app.motion.ui.context.frame(true).interactive);

    let _ = app.update(Message::CloseOverlays);
    assert!(app.context_menu.is_none());
    assert_eq!(app.motion.ui.context.payload.as_ref().unwrap().0.id, "menu");
    assert!(!app.motion.ui.context.frame(false).interactive);
    assert!(app.motion.ui.blocks_body());
    assert!(!app.dock_accepts_pointer());
    let _ = app.update(Message::CloseOverlays);
    assert!(matches!(app.page, Page::Tab(Tab::Settings)));

    finish_ui_motion(&mut app);
    assert!(!app.motion.ui.context.mounted());
    assert!(!app.motion.ui.blocks_body());
    assert!(app.dock_accepts_pointer());
    assert!(!app.motion.ui.active());
}

#[test]
fn motion_reopening_a_closing_modal_reuses_its_current_presentation() {
    let dir = TestDir::new("motion_modal_reopen");
    let mut app = app(&dir);
    let _ = app.update(Message::OpenShortcutsModal);
    finish_ui_motion(&mut app);
    let _ = app.update(Message::CloseOverlays);
    assert!(app.motion.ui.shortcuts.mounted());
    let _ = app.update(Message::OpenShortcutsModal);
    assert!(app.shortcuts_modal_open);
    assert!(app.motion.ui.shortcuts.frame(true).interactive);
    assert!(app.motion.ui.shortcuts.mounted());
    finish_ui_motion(&mut app);
    assert_eq!(app.motion.ui.shortcuts.tween.value, 1.0);
    assert!(!app.motion.ui.active());
}

#[test]
fn motion_search_sort_filter_and_update_all_complete_their_exit() {
    let dir = TestDir::new("motion_floating_surface_exits");
    let mut app = app(&dir);
    app.search_dropdown_open = true;
    app.lib_sort_menu_open = true;
    app.lib_filter_dialog_open = true;
    app.update_state.modal_open = true;
    app.sync_ui_motion(Instant::now());
    finish_ui_motion(&mut app);
    let _ = app.update(Message::CloseOverlays);
    assert!(!app.search_dropdown_open && !app.lib_sort_menu_open);
    assert!(!app.lib_filter_dialog_open && !app.update_state.modal_open);
    assert!(app.motion.ui.search.mounted() && app.motion.ui.sort.mounted());
    assert!(app.motion.ui.filter.mounted() && app.motion.ui.update.mounted());
    assert!(!app.motion.ui.search.frame(false).interactive);
    assert!(!app.motion.ui.sort.frame(false).interactive);
    assert!(!app.motion.ui.filter.frame(false).interactive);
    assert!(!app.motion.ui.update.frame(false).interactive);
    finish_ui_motion(&mut app);
    assert!(!app.motion.ui.blocks_body() && !app.motion.ui.active());
}

#[test]
fn motion_installing_update_modal_stays_open_when_dismissal_is_disallowed() {
    let dir = TestDir::new("motion_install_modal_guard");
    let mut app = app(&dir);
    app.update_state.modal_open = true;
    app.update_state.status = UpdateStatus::Installing(release("http://localhost"));
    app.sync_ui_motion(Instant::now());
    finish_ui_motion(&mut app);
    let _ = app.update(Message::CloseOverlays);
    assert!(app.update_state.modal_open);
    assert!(app.motion.ui.update.mounted());
    assert!(app.motion.ui.update.frame(true).interactive);
    assert_eq!(app.motion.ui.update.tween.value, 1.0);
    assert!(!app.motion.ui.update.tween.active());
}

#[test]
fn motion_window_unfocused_clears_temporary_menus_and_preserves_dialogs() {
    let dir = TestDir::new("motion_window_unfocused");
    let mut app = app(&dir);
    app.shift_held = true;
    app.settings_menu = Some((SettingsMenu::Bitrate, iced::Rectangle::default()));
    app.context_menu = Some((item("unfocused-menu"), [300.0, 200.0]));
    app.search_dropdown_open = true;
    app.lib_sort_menu_open = true;
    app.shortcuts_modal_open = true;
    app.confirm_remove_local = Some(("offline-index".into(), "Offline library".into()));
    app.lib_filter_dialog_open = true;
    app.update_state.modal_open = true;
    app.qc_modal_open = true;
    app.qc_secret = Some("offline-unfocused-secret".into());
    app.qc_code = Some("123456".into());
    app.sync_ui_motion(Instant::now());
    finish_ui_motion(&mut app);

    let _ = app.update(Message::WindowUnfocused);
    assert!(!app.shift_held);
    assert!(app.settings_menu.is_none() && app.context_menu.is_none());
    assert!(!app.search_dropdown_open && !app.lib_sort_menu_open);
    assert!(app.motion.ui.settings_menu.mounted() && app.motion.ui.context.mounted());
    assert!(app.motion.ui.search.mounted() && app.motion.ui.sort.mounted());
    assert!(app.shortcuts_modal_open && app.confirm_remove_local.is_some());
    assert!(app.lib_filter_dialog_open && app.update_state.modal_open && app.qc_modal_open);
    assert_eq!(app.qc_secret.as_deref(), Some("offline-unfocused-secret"));
    assert_eq!(app.qc_code.as_deref(), Some("123456"));

    finish_ui_motion(&mut app);
    assert!(!app.motion.ui.settings_menu.mounted() && !app.motion.ui.context.mounted());
    assert!(!app.motion.ui.search.mounted() && !app.motion.ui.sort.mounted());
    assert!(app.motion.ui.shortcuts.mounted() && app.motion.ui.confirm.mounted());
    assert!(app.motion.ui.filter.mounted() && app.motion.ui.update.mounted());
    assert!(app.motion.ui.quick_connect.mounted());
    assert!(!app.motion.ui.active());
}

#[test]
fn motion_confirmation_executes_once_while_visual_exit_continues() {
    let dir = TestDir::new("motion_confirm_once");
    let mut app = app(&dir);
    let _ = app.update(Message::OpenConfirmRemoveLocal {
        id: "missing-test-index".into(),
        name: "Local test library".into(),
    });
    finish_ui_motion(&mut app);
    let _ = app.update(Message::ConfirmRemoveLocal);
    assert!(app.confirm_remove_local.is_none());
    assert!(app.motion.ui.confirm.mounted());
    assert!(!app.motion.ui.confirm.frame(false).interactive);
    let deadline = match &app.toast {
        Toast::Status(_, deadline) => *deadline,
        _ => panic!("expected successful removal status"),
    };
    let _ = app.update(Message::ConfirmRemoveLocal);
    assert!(matches!(&app.toast, Toast::Status(_, current) if *current == deadline));
    finish_ui_motion(&mut app);
    assert!(!app.motion.ui.confirm.mounted());
}

#[test]
fn motion_toast_expiry_keeps_replacement_and_releases_final_presentation() {
    let dir = TestDir::new("motion_toast_expiry");
    let mut app = app(&dir);
    let old_deadline = Instant::now() + Duration::from_secs(3);
    let new_deadline = old_deadline + Duration::from_secs(1);
    app.toast = Toast::Status("First status".into(), old_deadline);
    app.sync_ui_motion(Instant::now());
    finish_ui_motion(&mut app);
    app.toast = Toast::Status("Replacement status".into(), new_deadline);
    app.sync_ui_motion(Instant::now());
    let _ = app.update(Message::ToastExpired(old_deadline));
    assert_eq!(app.toast.text(), Some("Replacement status"));
    assert_eq!(
        app.motion.ui.toast.payload.as_deref(),
        Some("Replacement status")
    );
    assert!(app.toast.timeout().is_some());

    let _ = app.update(Message::ToastExpired(new_deadline));
    assert!(app.toast.text().is_none());
    assert!(app.toast.timeout().is_none());
    assert_eq!(
        app.motion.ui.toast.payload.as_deref(),
        Some("Replacement status")
    );
    assert!(!app.motion.ui.toast.frame(false).interactive);
    finish_ui_motion(&mut app);
    assert!(!app.motion.ui.toast.mounted());
    assert!(!app.motion.ui.active());
}

#[test]
fn motion_settings_menu_keyboard_wrap_and_confirm_apply_immediately() {
    let dir = TestDir::new("motion_settings_menu");
    let mut app = app(&dir);
    app.page = Page::Tab(Tab::Settings);
    let bounds = iced::Rectangle {
        x: 350.0,
        y: 200.0,
        width: 220.0,
        height: 36.0,
    };
    let kind = SettingsMenu::HardwareDecoding;
    let _ = app.update(Message::SettingsOpenMenu(kind, bounds));
    assert_eq!(app.settings_menu, Some((kind, bounds)));
    assert_eq!(app.settings_menu_index, kind.selected(&app.settings));
    let initial = app.settings_menu_index;
    let _ = app.update(Message::SettingsMenuStep(-1));
    assert_eq!(app.settings_menu_index, (initial + 1) % 2);
    let _ = app.update(Message::SettingsMenuStep(1));
    assert_eq!(app.settings_menu_index, initial);
    let _ = app.update(Message::SettingsMenuStep(1));
    finish_ui_motion(&mut app);
    let selected = app.settings_menu_index;
    let _ = app.update(Message::SettingsMenuConfirm);
    assert_eq!(kind.selected(&app.settings), selected);
    assert!(app.settings_menu.is_none());
    assert!(app.motion.ui.settings_menu.mounted());
    assert!(!app.motion.ui.settings_menu.frame(false).interactive);
    finish_ui_motion(&mut app);
    assert!(!app.motion.ui.settings_menu.mounted());
    let _ = app.update(Message::SettingsMenuConfirm);
    assert_eq!(kind.selected(&app.settings), selected);
}

#[test]
fn motion_quick_connect_cancel_clears_secrets_before_exit_finishes() {
    let dir = TestDir::new("motion_quick_connect_cancel");
    let mut app = app(&dir);
    app.qc_modal_open = true;
    app.qc_code = Some("123456".into());
    app.qc_secret = Some("offline-test-secret".into());
    app.qc_status = "Waiting for offline test".into();
    app.qc_busy = true;
    app.sync_ui_motion(Instant::now());
    finish_ui_motion(&mut app);
    let _ = app.update(Message::QuickConnectCancel);
    assert!(!app.qc_modal_open && !app.qc_busy);
    assert!(app.qc_secret.is_none() && app.qc_code.is_none());
    let visual = app.motion.ui.quick_connect.payload.as_ref().unwrap();
    assert_eq!(visual.code.as_deref(), Some("123456"));
    assert!(!app.motion.ui.quick_connect.frame(false).interactive);
    finish_ui_motion(&mut app);
    assert!(!app.motion.ui.quick_connect.mounted());
}

#[test]
fn motion_cancelled_quick_connect_ignores_late_results_from_every_stage() {
    let dir = TestDir::new("motion_qc_cancelled_results");
    let mut app = app(&dir);
    let mut server = app.session.as_ref().unwrap().server.clone();
    server.kind = peek_domain::ServerKind::Jellyfin;
    app.discovered = Some(server);
    let _ = app.update(Message::QuickConnectStart);
    let request_id = app.qc_request_id;
    let _ = app.update(Message::QuickConnectStarted(
        request_id,
        Ok(("offline-first-secret".into(), "111111".into())),
    ));
    finish_ui_motion(&mut app);
    let _ = app.update(Message::QuickConnectCancel);
    let status = app.qc_status.clone();
    assert_ne!(app.qc_request_id, request_id);
    let mut late_session = app.session.clone().unwrap();
    late_session.user_id = "stale-offline-user".into();
    for message in [
        Message::QuickConnectStarted(request_id, Ok(("late-secret".into(), "999999".into()))),
        Message::QuickConnectStarted(request_id, Err("late initiation error".into())),
        Message::QuickConnectPolled(request_id, Ok(true)),
        Message::QuickConnectPolled(request_id, Err("late poll error".into())),
        Message::QuickConnectAuthDone(request_id, Ok(late_session)),
        Message::QuickConnectAuthDone(request_id, Err("late authentication error".into())),
    ] {
        let _ = app.update(message);
        assert!(!app.qc_modal_open && !app.qc_busy);
        assert!(app.qc_secret.is_none() && app.qc_code.is_none());
        assert_eq!(app.qc_status, status);
        assert_eq!(app.session.as_ref().unwrap().user_id, "u");
        assert!(app.auth_error.is_none());
    }
    finish_ui_motion(&mut app);
    assert!(!app.motion.ui.quick_connect.mounted());
}

#[test]
fn motion_quick_connect_reopen_and_refresh_accept_only_the_latest_request() {
    let dir = TestDir::new("motion_qc_newest_request");
    let mut app = app(&dir);
    let mut server = app.session.as_ref().unwrap().server.clone();
    server.kind = peek_domain::ServerKind::Jellyfin;
    app.discovered = Some(server);
    let _ = app.update(Message::QuickConnectStart);
    let cancelled_id = app.qc_request_id;
    let _ = app.update(Message::QuickConnectCancel);
    let _ = app.update(Message::QuickConnectStart);
    let active_id = app.qc_request_id;
    assert_ne!(active_id, cancelled_id);
    let status = app.qc_status.clone();
    let mut old_session = app.session.clone().unwrap();
    old_session.user_id = "outdated-offline-user".into();
    for message in [
        Message::QuickConnectStarted(cancelled_id, Ok(("old-secret".into(), "111111".into()))),
        Message::QuickConnectPolled(cancelled_id, Ok(true)),
        Message::QuickConnectAuthDone(cancelled_id, Ok(old_session.clone())),
        Message::QuickConnectAuthDone(cancelled_id, Err("outdated error".into())),
    ] {
        let _ = app.update(message);
        assert!(app.qc_modal_open && app.qc_busy);
        assert!(app.qc_secret.is_none() && app.qc_code.is_none());
        assert_eq!(app.qc_status, status);
        assert_eq!(app.session.as_ref().unwrap().user_id, "u");
    }
    let _ = app.update(Message::QuickConnectStarted(
        active_id,
        Ok(("active-secret".into(), "222222".into())),
    ));
    assert!(!app.qc_busy);
    assert_eq!(app.qc_code.as_deref(), Some("222222"));

    // Refreshing an already-open dialog also supersedes all old pipeline stages.
    let _ = app.update(Message::QuickConnectStart);
    let refreshed_id = app.qc_request_id;
    assert_ne!(refreshed_id, active_id);
    let status = app.qc_status.clone();
    for message in [
        Message::QuickConnectStarted(active_id, Ok(("late-secret".into(), "999999".into()))),
        Message::QuickConnectPolled(active_id, Err("old poll error".into())),
        Message::QuickConnectAuthDone(active_id, Ok(old_session)),
    ] {
        let _ = app.update(message);
        assert!(app.qc_modal_open && app.qc_busy);
        assert_eq!(app.qc_status, status);
        assert_eq!(app.session.as_ref().unwrap().user_id, "u");
    }
    let _ = app.update(Message::QuickConnectStarted(
        refreshed_id,
        Ok(("newest-secret".into(), "333333".into())),
    ));
    assert!(!app.qc_busy);
    assert_eq!(app.qc_code.as_deref(), Some("333333"));
    assert_eq!(app.qc_secret.as_deref(), Some("newest-secret"));
}

#[test]
fn motion_repeated_switch_and_disclosure_toggles_finish_at_latest_state() {
    let dir = TestDir::new("motion_toggle_last_state");
    let mut app = app(&dir);
    let compact = app.compact_dock;
    let auto_check = app.settings.auto_check_updates;
    for _ in 0..11 {
        let _ = app.update(Message::ToggleCompactDock);
        let _ = app.update(Message::UpdateToggleAutoCheck);
        let _ = app.update(Message::SettingsToggleAdvanced(SettingsSection::Storage));
        let _ = app.update(Message::SettingsToggleAdvanced(SettingsSection::Updates));
    }
    assert_eq!(app.compact_dock, !compact);
    assert_eq!(app.settings.auto_check_updates, !auto_check);
    assert!(app.settings_storage_advanced && app.settings_updates_advanced);
    finish_ui_motion(&mut app);
    assert_eq!(
        app.motion.ui.compact_dock.value,
        if app.compact_dock { 1.0 } else { 0.0 }
    );
    assert_eq!(
        app.motion.ui.auto_check.value,
        if app.settings.auto_check_updates {
            1.0
        } else {
            0.0
        }
    );
    assert_eq!(app.motion.ui.storage_advanced.value, 1.0);
    assert_eq!(app.motion.ui.updates_advanced.value, 1.0);
    assert!(!app.motion.ui.active());
}

#[tokio::test]
async fn motion_escape_subscription_keeps_closing_modal_from_navigating_back() {
    use iced::advanced::subscription::{Event as SubscriptionEvent, into_recipes};
    use iced::futures::{StreamExt, future::join_all, stream};
    use iced::keyboard::{Location, key::Code, key::Physical};

    async fn escape_messages(app: &PeekApp) -> Vec<Message> {
        let event = SubscriptionEvent::Interaction {
            window: iced::window::Id::unique(),
            status: iced::event::Status::Ignored,
            event: iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Named(Named::Escape),
                modified_key: Key::Named(Named::Escape),
                physical_key: Physical::Code(Code::Escape),
                location: Location::Standard,
                modifiers: Modifiers::empty(),
                text: None,
                repeat: false,
            }),
        };
        join_all(into_recipes(app.subscription()).into_iter().map(|recipe| {
            let input = Box::pin(stream::iter([event.clone()]));
            async move {
                let mut output = recipe.stream(input);
                tokio::time::timeout(Duration::from_millis(40), output.next())
                    .await
                    .ok()
                    .flatten()
            }
        }))
        .await
        .into_iter()
        .flatten()
        .collect()
    }

    let dir = TestDir::new("motion_escape_exit");
    let mut app = app(&dir);
    app.page = Page::Detail;
    app.history_stack.push(Page::Tab(Tab::Local));
    let _ = app.update(Message::OpenShortcutsModal);
    finish_ui_motion(&mut app);
    let _ = app.update(Message::CloseOverlays);
    assert!(!app.shortcuts_modal_open && app.motion.ui.shortcuts.mounted());
    let closing = escape_messages(&app).await;
    assert!(
        closing
            .iter()
            .any(|message| matches!(message, Message::CloseOverlays))
    );
    assert!(
        !closing
            .iter()
            .any(|message| matches!(message, Message::GoBack))
    );
    let _ = app.update(Message::CloseOverlays);
    assert!(matches!(app.page, Page::Detail));
    assert_eq!(app.history_stack.len(), 1);

    finish_ui_motion(&mut app);
    let closed = escape_messages(&app).await;
    assert!(
        closed
            .iter()
            .any(|message| matches!(message, Message::GoBack))
    );
    assert!(
        !closed
            .iter()
            .any(|message| matches!(message, Message::CloseOverlays))
    );
}
