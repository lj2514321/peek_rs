//! Finite, interruptible motion for local UI changes. Logical actions stay immediate.
//! A presence retains presentation data only until its exit has reached zero.

use std::time::{Duration, Instant};

use iced::Rectangle;
use peek_domain::MediaItem;

use crate::messages::{SettingsMenu, SettingsSection};

mod search;
pub use search::{SearchAnchor, SearchPresence};

pub const MICRO: f32 = 0.15;
pub const ENTER: f32 = 0.20;
pub const EXIT: f32 = 0.14;
pub const DISCLOSURE: f32 = 0.24;

#[derive(Debug, Clone)]
pub struct Tween {
    pub value: f32,
    target: f32,
    from: f32,
    start: Instant,
    duration: Duration,
}

impl Tween {
    pub fn new(value: f32) -> Self {
        Self {
            value,
            target: value,
            from: value,
            start: Instant::now(),
            duration: Duration::ZERO,
        }
    }

    pub fn active(&self) -> bool {
        self.value != self.target
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    pub fn retarget(&mut self, target: f32, seconds: f32, now: Instant) {
        self.tick(now);
        if target == self.target {
            return;
        }
        self.from = self.value;
        self.target = target;
        self.start = now;
        self.duration = Duration::from_secs_f32(seconds.max(0.001));
    }

    pub fn tick(&mut self, now: Instant) {
        if !self.active() {
            return;
        }
        let t = (now.saturating_duration_since(self.start).as_secs_f32()
            / self.duration.as_secs_f32().max(0.001))
        .clamp(0.0, 1.0);
        self.value = if t >= 1.0 {
            self.target
        } else {
            self.from + (self.target - self.from) * (1.0 - (1.0 - t).powi(3))
        };
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SurfaceFrame {
    pub progress: f32,
    pub interactive: bool,
}

impl SurfaceFrame {
    pub const SHOWN: Self = Self {
        progress: 1.0,
        interactive: true,
    };
}

#[derive(Debug, Clone)]
pub struct Presence<T> {
    pub payload: Option<T>,
    pub tween: Tween,
    open: bool,
}

impl<T> Default for Presence<T> {
    fn default() -> Self {
        Self {
            payload: None,
            tween: Tween::new(0.0),
            open: false,
        }
    }
}

impl<T> Presence<T> {
    pub fn reconcile(&mut self, payload: Option<&T>, now: Instant)
    where
        T: Clone + PartialEq,
    {
        self.open = payload.is_some();
        if let Some(payload) = payload {
            if self.payload.as_ref() != Some(payload) {
                self.payload = Some(payload.clone());
            }
        }
        self.tween.retarget(
            if self.open { 1.0 } else { 0.0 },
            if self.open { ENTER } else { EXIT },
            now,
        );
        self.release_hidden();
    }
    pub fn set(&mut self, payload: Option<T>, now: Instant) {
        self.open = payload.is_some();
        if let Some(payload) = payload {
            self.payload = Some(payload);
        }
        self.tween.retarget(
            if self.open { 1.0 } else { 0.0 },
            if self.open { ENTER } else { EXIT },
            now,
        );
        self.release_hidden();
    }

    pub fn mounted(&self) -> bool {
        self.payload.is_some()
    }

    pub fn frame(&self, logical_open: bool) -> SurfaceFrame {
        // View fixtures can render a logical state without running the reconciler.
        if logical_open && !self.mounted() {
            return SurfaceFrame::SHOWN;
        }
        SurfaceFrame {
            progress: self.tween.value.clamp(0.0, 1.0),
            interactive: self.open && logical_open,
        }
    }

    pub fn tick(&mut self, now: Instant) {
        self.tween.tick(now);
        self.release_hidden();
    }

    fn release_hidden(&mut self) {
        if !self.open && !self.tween.active() {
            self.payload = None;
        }
    }
}

#[derive(Debug, Clone)]
pub struct SectionSwitch {
    pub displayed: SettingsSection,
    pub target: SettingsSection,
    pub opacity: Tween,
    pub direction: f32,
}

impl Default for SectionSwitch {
    fn default() -> Self {
        Self {
            displayed: SettingsSection::Appearance,
            target: SettingsSection::Appearance,
            opacity: Tween::new(1.0),
            direction: 1.0,
        }
    }
}

impl SectionSwitch {
    pub fn select(&mut self, section: SettingsSection, now: Instant) {
        if self.target == section {
            return;
        }
        self.direction = if section_index(section) >= section_index(self.displayed) {
            1.0
        } else {
            -1.0
        };
        self.target = section;
        self.opacity.retarget(
            if self.displayed == section { 1.0 } else { 0.0 },
            0.085,
            now,
        );
    }

    pub fn tick(&mut self, now: Instant) {
        self.opacity.tick(now);
        if self.opacity.value == 0.0 && self.displayed != self.target {
            self.displayed = self.target;
            self.opacity.retarget(1.0, ENTER, now);
        }
    }

    pub fn departing(&self) -> bool {
        self.displayed != self.target
    }
}

pub fn section_index(section: SettingsSection) -> usize {
    match section {
        SettingsSection::Appearance => 0,
        SettingsSection::Playback => 1,
        SettingsSection::Account => 2,
        SettingsSection::Storage => 3,
        SettingsSection::Updates => 4,
    }
}

#[derive(Debug, Clone, Default)]
pub struct QuickConnectVisual {
    pub code: Option<String>,
    pub status: String,
    pub busy: bool,
}

#[derive(Debug, Clone)]
pub struct UiMotion {
    pub section: SectionSwitch,
    pub nav: [Tween; 5],
    pub storage_advanced: Tween,
    pub updates_advanced: Tween,
    pub compact_dock: Tween,
    pub auto_check: Tween,
    pub search: SearchPresence,
    pub shortcuts: Presence<()>,
    pub context: Presence<(MediaItem, [f32; 2])>,
    pub confirm: Presence<(String, String)>,
    pub quick_connect: Presence<QuickConnectVisual>,
    pub sort: Presence<()>,
    pub filter: Presence<()>,
    pub update: Presence<()>,
    pub settings_menu: Presence<(SettingsMenu, Rectangle)>,
    pub settings_menu_index: usize,
    pub toast: Presence<String>,
}

impl Default for UiMotion {
    fn default() -> Self {
        Self::new(false, true)
    }
}

impl UiMotion {
    pub fn settings_menu_is_open(&self) -> bool {
        self.settings_menu.open
    }
    pub fn new(compact: bool, auto_check: bool) -> Self {
        Self {
            section: SectionSwitch::default(),
            nav: std::array::from_fn(|i| Tween::new(if i == 0 { 1.0 } else { 0.0 })),
            storage_advanced: Tween::new(0.0),
            updates_advanced: Tween::new(0.0),
            compact_dock: Tween::new(if compact { 1.0 } else { 0.0 }),
            auto_check: Tween::new(if auto_check { 1.0 } else { 0.0 }),
            search: SearchPresence::default(),
            shortcuts: Presence::default(),
            context: Presence::default(),
            confirm: Presence::default(),
            quick_connect: Presence::default(),
            sort: Presence::default(),
            filter: Presence::default(),
            update: Presence::default(),
            settings_menu: Presence::default(),
            settings_menu_index: 0,
            toast: Presence::default(),
        }
    }

    pub fn blocks_body(&self) -> bool {
        self.search.mounted()
            || self.shortcuts.mounted()
            || self.context.mounted()
            || self.confirm.mounted()
            || self.quick_connect.mounted()
            || self.sort.mounted()
            || self.filter.mounted()
            || self.update.mounted()
            || self.settings_menu.mounted()
    }

    pub fn active(&self) -> bool {
        self.section.opacity.active()
            || self.search.active()
            || self.nav.iter().any(Tween::active)
            || [
                &self.storage_advanced,
                &self.updates_advanced,
                &self.compact_dock,
                &self.auto_check,
                &self.shortcuts.tween,
                &self.context.tween,
                &self.confirm.tween,
                &self.quick_connect.tween,
                &self.sort.tween,
                &self.filter.tween,
                &self.update.tween,
                &self.settings_menu.tween,
                &self.toast.tween,
            ]
            .into_iter()
            .any(Tween::active)
    }

    pub fn tick(&mut self, now: Instant) {
        self.section.tick(now);
        for tween in self.nav.iter_mut().chain([
            &mut self.storage_advanced,
            &mut self.updates_advanced,
            &mut self.compact_dock,
            &mut self.auto_check,
        ]) {
            tween.tick(now);
        }
        self.search.tick(now);
        self.shortcuts.tick(now);
        self.context.tick(now);
        self.confirm.tick(now);
        self.quick_connect.tick(now);
        self.sort.tick(now);
        self.filter.tick(now);
        self.update.tick(now);
        self.settings_menu.tick(now);
        self.toast.tick(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reversing_tween_continues_from_current_value_and_stops_exactly() {
        let now = Instant::now();
        let mut tween = Tween::new(0.0);
        tween.retarget(1.0, ENTER, now);
        let mid = now + Duration::from_millis(65);
        tween.tick(mid);
        let value = tween.value;
        tween.retarget(0.0, EXIT, mid);
        assert_eq!(value, tween.value);
        tween.tick(mid + Duration::from_millis(20));
        assert!(tween.value < value && tween.value > 0.0);
        tween.tick(mid + Duration::from_secs(1));
        assert_eq!(tween.value, 0.0);
        assert!(!tween.active());
    }

    #[test]
    fn closing_presence_retains_payload_but_disables_actions_until_unmounted() {
        let now = Instant::now();
        let mut p = Presence::default();
        p.set(Some(String::from("dialog")), now);
        p.tick(now + Duration::from_secs(1));
        p.set(None, now + Duration::from_secs(1));
        assert!(p.mounted());
        assert!(!p.frame(false).interactive);
        p.tick(now + Duration::from_secs(2));
        assert!(!p.mounted());
        assert!(!p.tween.active());
    }

    #[test]
    fn rapid_section_changes_only_mount_latest_target_and_can_reverse() {
        let now = Instant::now();
        let mut switch = SectionSwitch::default();
        switch.select(SettingsSection::Storage, now);
        switch.tick(now + Duration::from_millis(35));
        switch.select(SettingsSection::Playback, now + Duration::from_millis(35));
        switch.tick(now + Duration::from_millis(140));
        assert_eq!(switch.displayed, SettingsSection::Playback);
        switch.tick(now + Duration::from_secs(1));
        assert_eq!(switch.opacity.value, 1.0);
        switch.select(SettingsSection::Updates, now + Duration::from_secs(1));
        switch.select(SettingsSection::Playback, now + Duration::from_millis(1020));
        switch.tick(now + Duration::from_secs(2));
        assert_eq!(switch.displayed, SettingsSection::Playback);
        assert!(!switch.opacity.active());
    }

    #[test]
    fn settled_ui_has_no_animation_timer_or_barrier() {
        let mut motion = UiMotion::default();
        let now = Instant::now();
        assert!(!motion.active());
        motion.shortcuts.set(Some(()), now);
        assert!(motion.active() && motion.blocks_body());
        motion.tick(now + Duration::from_secs(1));
        assert!(!motion.active() && motion.blocks_body());
        motion.shortcuts.set(None, now + Duration::from_secs(1));
        motion.tick(now + Duration::from_secs(2));
        assert!(!motion.active() && !motion.blocks_body());
    }
}
