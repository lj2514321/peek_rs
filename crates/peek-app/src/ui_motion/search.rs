//! The search popover keeps its momentum when open/close is interrupted.
use std::sync::{Arc, Mutex};
use std::time::Instant;

use iced::Rectangle;

use super::SurfaceFrame;

pub type SearchAnchor = Arc<Mutex<Option<Rectangle>>>;

#[derive(Debug, Clone)]
pub struct SearchPresence {
    pub anchor: SearchAnchor,
    position: f32,
    velocity: f32,
    open: bool,
    mounted: bool,
    last_tick: Instant,
}

impl Default for SearchPresence {
    fn default() -> Self {
        Self {
            anchor: SearchAnchor::default(),
            position: 0.0,
            velocity: 0.0,
            open: false,
            mounted: false,
            last_tick: Instant::now(),
        }
    }
}

impl SearchPresence {
    pub fn set(&mut self, payload: Option<()>, now: Instant) {
        self.tick(now);
        self.open = payload.is_some();
        self.mounted |= self.open;
        self.last_tick = now;
        if !self.open && !self.active() {
            self.mounted = false;
        }
    }

    pub fn mounted(&self) -> bool {
        self.mounted
    }

    pub fn active(&self) -> bool {
        self.position != f32::from(self.open) || self.velocity != 0.0
    }

    pub fn frame(&self, logical_open: bool) -> SurfaceFrame {
        if logical_open && !self.mounted {
            return SurfaceFrame::SHOWN;
        }
        SurfaceFrame {
            progress: self.position.max(0.0),
            interactive: self.open && logical_open,
        }
    }

    pub fn tick(&mut self, now: Instant) {
        // Integrate elapsed time with small stable steps. A suspended window can
        // finish the spring in one redraw instead of replaying stale motion.
        let mut remaining = now
            .saturating_duration_since(self.last_tick)
            .as_secs_f32()
            .min(2.0);
        self.last_tick = now;
        let target = f32::from(self.open);
        let omega = if self.open { 15.0 } else { 18.0 };
        while self.active() && remaining > 0.0 {
            let dt = remaining.min(1.0 / 240.0);
            remaining -= dt;
            let acceleration =
                omega * omega * (target - self.position) - 2.0 * 0.80 * omega * self.velocity;
            self.velocity += acceleration * dt;
            self.position += self.velocity * dt;
            if (self.position - target).abs() < 0.0006 && self.velocity.abs() < 0.006 {
                self.position = target;
                self.velocity = 0.0;
            }
        }
        if !self.open && !self.active() {
            self.mounted = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn reversal_preserves_position_and_velocity_and_releases_after_exit() {
        let now = Instant::now();
        let mut search = SearchPresence::default();
        search.set(Some(()), now);
        let mid = now + Duration::from_millis(90);
        search.tick(mid);
        let (position, velocity) = (search.position, search.velocity);
        assert!(position > 0.0 && position < 1.0 && velocity > 0.0);
        search.set(None, mid);
        assert_eq!((search.position, search.velocity), (position, velocity));
        assert!(search.mounted() && !search.frame(false).interactive);
        search.tick(mid + Duration::from_secs(2));
        assert_eq!(search.position, 0.0);
        assert!(!search.active() && !search.mounted());
    }

    #[test]
    fn repeated_reconciliation_does_not_restart_motion_and_rest_is_exact() {
        let now = Instant::now();
        let mut search = SearchPresence::default();
        search.set(Some(()), now);
        for frame in 1..=120 {
            search.set(
                Some(()),
                now + Duration::from_secs_f32(frame as f32 / 120.0),
            );
        }
        assert_eq!(search.frame(true).progress, 1.0);
        assert!(!search.active() && search.mounted());
        search.set(None, now + Duration::from_secs(1));
        search.tick(now + Duration::from_millis(1050));
        let (position, velocity) = (search.position, search.velocity);
        search.set(Some(()), now + Duration::from_millis(1050));
        assert_eq!((search.position, search.velocity), (position, velocity));
        search.tick(now + Duration::from_secs(3));
        assert_eq!(search.frame(true).progress, 1.0);
        assert!(!search.active());
    }
}
