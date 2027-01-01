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
