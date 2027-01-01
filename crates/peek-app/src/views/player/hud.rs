//! Time-driven HUD choreography for the immersive player
//! (`f:\embyplayer\lib\src\features\player\presentation\playback_controls.dart:135-145, 270-272`
//! and `playback_interaction_coordinator.dart:27`): the top bar slides in from `-16px` and the
//! control island from `+16px` while both fade, shown over `240ms` on `Cubic(0.16, 1, 0.3, 1)` and
//! hidden over `160ms` on `easeInCubic`; the HUD auto-hides `3000ms` after the last interaction.

use std::time::{Duration, Instant};

pub const SHOW: Duration = Duration::from_millis(240);
pub const HIDE: Duration = Duration::from_millis(160);
pub const AUTO_HIDE: Duration = Duration::from_millis(3000);
pub const SLIDE_PX: f32 = 16.0;

/// CSS `cubic-bezier(x1, y1, x2, y2)` solver (Flutter `Cubic` parity): Newton–Raphson with a
/// bisection fallback for the flat portions of the curve.
pub fn cubic_bezier(x: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    let cx = 3.0 * x1;
    let bx = 3.0 * (x2 - x1) - cx;
    let ax = 1.0 - cx - bx;
    let cy = 3.0 * y1;
    let by = 3.0 * (y2 - y1) - cy;
    let ay = 1.0 - cy - by;
    let sample_x = |t: f32| ((ax * t + bx) * t + cx) * t;
    let sample_y = |t: f32| ((ay * t + by) * t + cy) * t;
    let sample_dx = |t: f32| (3.0 * ax * t + 2.0 * bx) * t + cx;

    let mut t = x;
    for _ in 0..8 {
        let err = sample_x(t) - x;
        if err.abs() < 1e-6 {
            return sample_y(t);
        }
        let d = sample_dx(t);
        if d.abs() < 1e-6 {
            break;
        }
        t -= err / d;
    }
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    t = x;
    while hi - lo > 1e-6 {
        if sample_x(t) < x {
            lo = t;
        } else {
            hi = t;
        }
        t = (lo + hi) * 0.5;
    }
    sample_y(t)
}

/// `Cubic(0.16, 1.0, 0.3, 1.0)` — the spatial enter curve shared by HUD, sheets and feedback.
pub fn ease_out_spatial(x: f32) -> f32 {
    cubic_bezier(x, 0.16, 1.0, 0.3, 1.0)
}

pub fn ease_in_cubic(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * x
}

/// Multiplies a colour's alpha by the HUD fade progress.
pub fn fade(color: iced::Color, t: f32) -> iced::Color {
    iced::Color {
        a: color.a * t.clamp(0.0, 1.0),
        ..color
    }
}

#[derive(Debug, Clone)]
pub struct HudAnim {
    /// Whether the HUD is logically shown (hit-testing is only wired up while shown).
    pub visible: bool,
    /// Eased progress `0..1` driving opacity and slide offset.
    pub t: f32,
    from: f32,
    started: Option<Instant>,
    /// Last interaction; the auto-hide countdown is measured from here.
    pub active_at: Instant,
}

impl Default for HudAnim {
    fn default() -> Self {
        Self::shown()
    }
}

impl HudAnim {
    pub fn shown() -> Self {
        Self {
            visible: true,
            t: 1.0,
            from: 1.0,
            started: None,
            active_at: Instant::now(),
        }
    }

    /// Registers user interaction: refreshes the auto-hide countdown and reveals the HUD.
    pub fn wake(&mut self) {
        self.active_at = Instant::now();
        self.set_visible(true);
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.set_visible_at(visible, Instant::now());
    }

    pub fn set_visible_at(&mut self, visible: bool, now: Instant) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        self.from = self.t;
        self.started = Some(now);
    }

    /// Advances the tween to `now`; returns `true` while it is still animating.
    pub fn tick(&mut self, now: Instant) -> bool {
        let Some(started) = self.started else {
            return false;
        };
        let (duration, target, ease) = if self.visible {
            (SHOW, 1.0, ease_out_spatial as fn(f32) -> f32)
        } else {
            (HIDE, 0.0, ease_in_cubic as fn(f32) -> f32)
        };
        let raw = now.duration_since(started).as_secs_f32() / duration.as_secs_f32();
        if raw >= 1.0 {
            self.t = target;
            self.started = None;
            return false;
        }
        self.t = self.from + (target - self.from) * ease(raw);
        true
    }

    pub fn auto_hide_expired(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.active_at) >= AUTO_HIDE
    }

    /// Travel still owed by the top bar (positive = downwards); the island uses the negation.
    pub fn slide(&self) -> f32 {
        SLIDE_PX * (1.0 - self.t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spatial_curve_hits_endpoints_and_is_monotonic() {
        assert!((ease_out_spatial(0.0) - 0.0).abs() < 1e-4);
        assert!((ease_out_spatial(1.0) - 1.0).abs() < 1e-4);
        let mut prev = -1.0;
        for i in 0..=100 {
            let y = ease_out_spatial(i as f32 / 100.0);
            assert!(y >= prev - 1e-4, "curve must be monotonic at {i}");
            prev = y;
        }
        // Front-loaded: most of the travel happens in the first third.
        assert!(ease_out_spatial(0.33) > 0.8);
    }

    #[test]
    fn ease_in_cubic_matches_reference() {
        assert_eq!(ease_in_cubic(0.5), 0.125);
        assert_eq!(ease_in_cubic(-1.0), 0.0);
        assert_eq!(ease_in_cubic(2.0), 1.0);
    }

    #[test]
    fn hud_tween_follows_show_and_hide_durations() {
        let t0 = Instant::now();
        let mut hud = HudAnim::shown();
        assert_eq!(hud.t, 1.0);

        hud.set_visible_at(false, t0);
        assert!(!hud.visible);
        assert!(hud.tick(t0 + Duration::from_millis(80)));
        let mid = hud.t;
        assert!(mid > 0.0 && mid < 1.0);
        assert!(!hud.tick(t0 + Duration::from_millis(160)));
        assert_eq!(hud.t, 0.0);
        assert!((hud.slide() - SLIDE_PX).abs() < 1e-6);

        hud.set_visible_at(true, t0 + Duration::from_millis(200));
        assert!(hud.tick(t0 + Duration::from_millis(200 + 120)));
        let half = hud.t;
        assert!(half > 0.9, "spatial curve is front-loaded: {half}");
        assert!(!hud.tick(t0 + Duration::from_millis(200 + 240)));
        assert_eq!(hud.t, 1.0);
        assert_eq!(hud.slide(), 0.0);
    }

    #[test]
    fn mid_flight_reversal_starts_from_current_progress() {
        let t0 = Instant::now();
        let mut hud = HudAnim::shown();
        hud.set_visible_at(false, t0);
        hud.tick(t0 + Duration::from_millis(60));
        let partial = hud.t;
        hud.set_visible_at(true, t0 + Duration::from_millis(60));
        assert!(hud.visible);
        // Immediately after reversal the progress is unchanged (no snap).
        assert!((hud.t - partial).abs() < 1e-6);
        assert!(!hud.tick(t0 + Duration::from_millis(60 + 240)));
        assert_eq!(hud.t, 1.0);
    }

    #[test]
    fn auto_hide_counts_three_seconds_from_last_interaction() {
        let t0 = Instant::now();
        let mut hud = HudAnim::shown();
        hud.active_at = t0;
        assert!(!hud.auto_hide_expired(t0 + Duration::from_millis(2999)));
        assert!(hud.auto_hide_expired(t0 + Duration::from_millis(3000)));
        hud.wake();
        assert!(!hud.auto_hide_expired(Instant::now()));
    }
}
