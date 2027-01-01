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
    assert_eq!((app.player_pos_ms, app.player_dur_ms, app.player_buffered_ms), (0, 0, 0));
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
    assert_eq!((app.player_pos_ms, app.player_dur_ms, app.player_buffered_ms), (0, 0, 0));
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
        result: Ok((item("old"), unused_playback_plan())),
    });
    let _ = app.update(Message::PlaybackPlanReady {
        request_id,
        result: Err("late error".into()),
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
        result: Ok((item("old"), unused_playback_plan())),
    });
    let _ = app.update(Message::PlaybackPlanReady {
        request_id: old_request,
        result: Err("old error".into()),
    });
    assert!(app.mpv_session.is_none() && app.active_plan.is_none());
    assert_eq!(app.active_item.as_ref().unwrap().id, "same");
    assert!(app.player_error.is_none() && app.player_loading_stage.is_some());
    let _ = app.update(Message::PlaybackPlanReady {
        request_id,
        result: Err("current error".into()),
    });
    assert!(app.player_error.as_deref().unwrap().contains("current error"));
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
        assert_eq!((released.width, released.height, released.frame_seq), (0, 0, 0));
        assert!(released.sw_rgba.is_none() && !released.has_video_frame);
        let _ = app.update(Message::PlayerFrameTick);
        assert_eq!(app.video_frame.frame_seq, 0);
    }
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
    assert!(matches!(app.update_state.status, UpdateStatus::Verifying(_)));
    let _ = app.update(Message::UpdateCancelDownload);
    let _ = app.update(Message::UpdateDownloadFinished(Ok((rel, path.clone()))));
    assert!(app.update_download.is_none() && !path.exists());
    assert!(matches!(
        app.update_state.status,
        UpdateStatus::Available(_)
    ));
}
