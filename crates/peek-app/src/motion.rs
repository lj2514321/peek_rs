//! Zero-rest-cost spring physics, fluid card hover glide (`Glide`), dock drag-to-scrub,
//! dome page transition, Option 2 dock retraction, and Scheme A shared poster flight state.
//! Mirrors `PeekSprings`, `HomeShellFloatingDock`, and `PeekAnchorMorphTransition`.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use iced::widget::image::Handle;
use crate::dock::{COUNT, DockLayout};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollAxis {
    Vertical,
    Horizontal,
}

/// Velocity-continuous critically damped scroll spring with damped rubber-band overscroll bounce.
#[derive(Debug, Clone, Copy, Default)]
pub struct ScrollSpring {
    pub pos: f32,
    pub target: f32,
    pub velocity: f32,
    pub max_extent: f32,
    pub overscroll: f32,
    pub overscroll_vel: f32,
    pub active: bool,
    pub first_tick: bool,
}

impl ScrollSpring {
    const OMEGA: f32 = 15.5;
    const STIFFNESS: f32 = Self::OMEGA * Self::OMEGA;
    const DAMPING: f32 = 2.0 * Self::OMEGA;
    const OVERSCROLL_OMEGA: f32 = 16.5;
    const OVERSCROLL_ZETA: f32 = 0.84;
    const SUBSTEP: f32 = 1.0 / 240.0;
    const NOMINAL_FIRST_DT: f32 = 1.0 / 60.0;

    pub fn impulse(&mut self, delta: f32, max_extent: f32, is_wheel: bool, max_stretch: f32) {
        if delta == 0.0 {
            return;
        }
        self.max_extent = max_extent.max(0.0);
        let scaled = if is_wheel { delta * 1.45 } else { delta };
        let heading = self.target - self.pos;
        let reversing = (heading > 0.0 && scaled < 0.0) || (heading < 0.0 && scaled > 0.0);
        let raw = if reversing {
            if (self.velocity > 0.0 && scaled < 0.0) || (self.velocity < 0.0 && scaled > 0.0) {
                self.velocity *= 0.2;
            }
            self.pos + scaled
        } else {
            self.target + scaled
        };

        if raw < 0.0 {
            let excess = -raw;
            self.target = 0.0;
            let res = 0.22 * (1.0 - (self.overscroll.abs() / max_stretch.max(1.0)).min(0.92));
            self.overscroll = (self.overscroll + excess * res).clamp(-max_stretch, max_stretch);
            self.overscroll_vel = (self.overscroll_vel + excess * 2.2).clamp(-650.0, 650.0);
        } else if raw > self.max_extent {
            let excess = self.max_extent - raw; // negative visual pull
            self.target = self.max_extent;
            let res = 0.22 * (1.0 - (self.overscroll.abs() / max_stretch.max(1.0)).min(0.92));
            self.overscroll = (self.overscroll + excess * res).clamp(-max_stretch, max_stretch);
            self.overscroll_vel = (self.overscroll_vel + excess * 2.2).clamp(-650.0, 650.0);
        } else {
            self.target = raw;
        }

        if !self.active {
            self.active = true;
            self.first_tick = true;
        }
    }

    pub fn scroll_by_smooth(&mut self, delta: f32, max_extent: f32, max_stretch: f32) {
        self.impulse(delta, max_extent, false, max_stretch);
    }

    /// Advances scroll & overscroll springs; returns `true` if `pos` moved by > 0.05px.
    pub fn tick(&mut self, dt: f32, max_stretch: f32) -> bool {
        if !self.active {
            return false;
        }
        let step_dt = if self.first_tick {
            self.first_tick = false;
            Self::NOMINAL_FIRST_DT
        } else {
            dt.clamp(0.001, 1.0 / 24.0)
        };
        let prev_pos = self.pos;
        self.target = self.target.clamp(0.0, self.max_extent);

        let k_over = Self::OVERSCROLL_OMEGA * Self::OVERSCROLL_OMEGA;
        let c_over = 2.0 * Self::OVERSCROLL_ZETA * Self::OVERSCROLL_OMEGA;
        let mut remaining = step_dt;
        while remaining > 0.0 {
            let h = remaining.min(Self::SUBSTEP);
            remaining -= h;

            let acc = Self::STIFFNESS * (self.target - self.pos) - Self::DAMPING * self.velocity;
            self.velocity += acc * h;
            self.pos += self.velocity * h;

            if self.pos <= 0.0 {
                self.pos = 0.0;
                if self.velocity < 0.0 {
                    // Convert downward impact speed into positive rubber-band pull.
                    self.overscroll_vel = (self.overscroll_vel - self.velocity * 0.14).clamp(-650.0, 650.0);
                    self.velocity = 0.0;
                }
            } else if self.pos >= self.max_extent {
                self.pos = self.max_extent;
                if self.velocity > 0.0 {
                    // Convert bottom impact speed into negative rubber-band pull.
                    self.overscroll_vel = (self.overscroll_vel - self.velocity * 0.14).clamp(-650.0, 650.0);
                    self.velocity = 0.0;
                }
            }

            let acc_over = -k_over * self.overscroll - c_over * self.overscroll_vel;
            self.overscroll_vel += acc_over * h;
            self.overscroll = (self.overscroll + self.overscroll_vel * h).clamp(-max_stretch, max_stretch);
        }

        if (self.target - self.pos).abs() <= 0.5
            && self.velocity.abs() <= 18.0
            && self.overscroll.abs() <= 0.25
            && self.overscroll_vel.abs() <= 8.0
        {
            self.pos = self.target;
            self.velocity = 0.0;
            self.overscroll = 0.0;
            self.overscroll_vel = 0.0;
            self.active = false;
        }

        (self.pos - prev_pos).abs() > 0.05
    }

    pub fn on_viewport_reported(&mut self, offset: f32, max_extent: f32) {
        self.max_extent = max_extent.max(0.0);
        let offset = offset.clamp(0.0, self.max_extent);
        if !self.active || (offset - self.pos).abs() > 36.0 {
            self.pos = offset;
            self.target = offset;
            self.velocity = 0.0;
            self.overscroll = 0.0;
            self.overscroll_vel = 0.0;
            self.active = false;
        }
    }

    pub fn jump_to(&mut self, offset: f32) {
        let clamped = offset.max(0.0);
        self.pos = clamped;
        self.target = clamped;
        self.velocity = 0.0;
        self.overscroll = 0.0;
        self.overscroll_vel = 0.0;
        self.active = false;
        self.first_tick = false;
    }
}

pub const MAIN_OVERSCROLL_MAX: f32 = 42.0;
pub const RAIL_OVERSCROLL_MAX: f32 = 34.0;

/// Critically/under-damped harmonic spring axis (auto-stops when settled).
#[derive(Debug, Clone, Copy)]
pub struct SpringAxis {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    pub omega: f32,
    pub zeta: f32,
}

impl SpringAxis {
    pub fn new(initial: f32, omega: f32, zeta: f32) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
            omega,
            zeta,
        }
    }

    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    pub fn is_settled(&self) -> bool {
        (self.value - self.target).abs() < 0.0015 && self.velocity.abs() < 0.0025
    }

    pub fn tick(&mut self, dt: f32) {
        let dt = dt.clamp(0.0, 0.05);
        if dt <= 0.0 || self.is_settled() {
            if self.is_settled() {
                self.value = self.target;
                self.velocity = 0.0;
            }
            return;
        }
        // Adaptive sub-stepping keeps stiff springs (e.g. Magic UI ω=38.73) stable across 50ms hitches.
        let steps = ((dt * 360.0).ceil() as usize).clamp(4, 24);
        let sub = dt / steps as f32;
        for _ in 0..steps {
            let x = self.value - self.target;
            let acc = -self.omega * self.omega * x - 2.0 * self.zeta * self.omega * self.velocity;
            self.velocity += acc * sub;
            self.value += self.velocity * sub;
        }
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
        }
    }
}

/// Critically damped, overshoot-free follower (`SmoothDamp`).
/// Velocity is carried across retargets, so an interrupted glide continues from its
/// current motion instead of restarting from rest — the "fluid" counterpart to `SpringAxis`.
#[derive(Debug, Clone, Copy)]
pub struct Glide {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    /// Seconds the glide is tuned to converge over (set per retarget: quick in, lazy out).
    pub smooth_time: f32,
}

impl Glide {
    /// Card hover: scale glides in quickly and settles with a long viscous tail.
    pub const HOVER_IN: f32 = 0.22;
    /// Card hover release drifts back slower than it arrived.
    pub const HOVER_OUT: f32 = 0.42;
    /// Shadow / stroke / quick-play trail the scale by this much (layered follow-through).
    pub const FOLLOW: f32 = 0.12;
    /// Press sinks fast; release floats back up without a bounce.
    pub const PRESS_IN: f32 = 0.09;
    pub const PRESS_OUT: f32 = 0.34;

    /// Pointer speed (px/s) to initial hover velocity; a fast sweep carries momentum in.
    pub const MOMENTUM_GAIN: f32 = 0.0015;
    pub const MOMENTUM_MAX: f32 = 4.0;
    /// Cursor samples older than this no longer count as motion.
    pub const CURSOR_STALE: Duration = Duration::from_millis(80);

    pub fn new(initial: f32) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
            smooth_time: Self::HOVER_IN,
        }
    }

    pub fn retarget(&mut self, target: f32, smooth_time: f32) {
        self.target = target;
        self.smooth_time = smooth_time;
    }

    pub fn is_settled(&self) -> bool {
        (self.value - self.target).abs() < 0.008 && self.velocity.abs() < 0.06
    }

    /// Advance by `dt` seconds; returns `true` while still moving.
    pub fn tick(&mut self, dt: f32) -> bool {
        let dt = dt.clamp(0.0, 0.05);
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        if dt <= 0.0 {
            return true;
        }
        // Sub-step stiff glides so the cubic `exp` approximation stays overshoot-free.
        let omega = 2.0 / self.smooth_time.max(0.02);
        let steps = ((omega * dt / 0.5).ceil() as usize).clamp(1, 8);
        let sub = dt / steps as f32;
        for _ in 0..steps {
            let x = omega * sub;
            let exp = 1.0 / (1.0 + x + 0.48 * x * x + 0.235 * x * x * x);
            let change = self.value - self.target;
            let temp = (self.velocity + omega * change) * sub;
            self.velocity = (self.velocity - omega * temp) * exp;
            self.value = self.target + (change + temp) * exp;
        }
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        true
    }
}

/// Fluid card hover: the scale leads on `hover`, the shadow / stroke / quick-play layer
/// trail it on `follow`, and `press` sinks in fast then floats back up without a bounce.
#[derive(Debug, Clone, Copy)]
pub struct CardGlide {
    pub hover: Glide,
    pub follow: Glide,
    pub press: Glide,
}

impl CardGlide {
    fn new() -> Self {
        Self {
            hover: Glide::new(0.0),
            follow: Glide::new(0.0),
            press: Glide::new(0.0),
        }
    }

    fn is_settled(&self) -> bool {
        self.hover.is_settled() && self.follow.is_settled() && self.press.is_settled()
    }
}

/// Logical rect `(x, y, w, h)` for shared poster flight geometry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl FRect {
    pub fn lerp(self, to: FRect, t: f32) -> FRect {
        FRect {
            x: self.x + (to.x - self.x) * t,
            y: self.y + (to.y - self.y) * t,
            w: self.w + (to.w - self.w) * t,
            h: self.h + (to.h - self.h) * t,
        }
    }

    pub fn center(self) -> [f32; 2] {
        [self.x + self.w * 0.5, self.y + self.h * 0.5]
    }
}

/// The same item can be visible in the hero and several rails at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PosterSource {
    Hero,
    Rail(&'static str),
    Grid,
}

/// Scrollables translate the cursor and artwork together. Their difference
/// stays valid even when the pointer is outside the poster itself.
#[derive(Debug, Clone, Copy)]
pub struct PosterAnchor {
    pub source: PosterSource,
    pub offset: iced::Vector,
    pub size: iced::Size,
}

impl PosterAnchor {
    pub fn window_rect(self, cursor: [f32; 2]) -> FRect {
        FRect {
            x: cursor[0] - self.offset.x,
            y: cursor[1] - self.offset.y,
            w: self.size.width,
            h: self.size.height,
        }
    }
}

/// Scheme A floating shared poster flight (`660ms` expand / `500ms` retract).
#[derive(Debug, Clone)]
pub struct PosterFlight {
    pub source: PosterSource,
    pub item_id: String,
    pub handle: Option<Handle>,
    pub label: String,
    pub origin: FRect,
    pub dest: FRect,
    // Progress at which Back was pressed, including an interrupted opening.
    reverse_from: Option<f32>,
    pub active: bool,
    /// Raw linear animation progress (`0.0 = on card`, `1.0 = on detail poster slot`).
    pub raw: f32,
    pub duration_s: f32,
}

impl PosterFlight {
    /// Forward curve matching `PeekAnchorMorphTransition.morphCurve = Cubic(0.22, 0.86, 0.24, 1.0)`.
    pub fn eased(&self) -> f32 {
        let p = self.raw.clamp(0.0, 1.0);
        let forward = |t| cubic_ease(t, 0.22, 0.86, 0.24, 1.0);
        if let Some(start) = self.reverse_from {
            let elapsed = 1.0 - p / start.max(f32::EPSILON);
            forward(start) * (1.0 - cubic_ease(elapsed, 0.22, 0.68, 0.18, 1.0))
        } else {
            forward(p)
        }
    }

    pub fn current_rect(&self) -> FRect {
        self.origin.lerp(self.dest, self.eased())
    }

    pub fn bell_lift(&self) -> f32 {
        (self.raw.clamp(0.0, 1.0) * std::f32::consts::PI).sin().max(0.0)
    }
}

fn cubic_ease(t: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    // Newton-Raphson solve for parameter u where bezier_x(u) = t.
    let mut u = t;
    for _ in 0..5 {
        let inv = 1.0 - u;
        let bx = 3.0 * inv * inv * u * x1 + 3.0 * inv * u * u * x2 + u * u * u - t;
        let dx = 3.0 * inv * inv * x1 + 6.0 * inv * u * (x2 - x1) + 3.0 * u * u * (1.0 - x2);
        if dx.abs() < 1e-5 {
            break;
        }
        u = (u - bx / dx).clamp(0.0, 1.0);
    }
    let inv = 1.0 - u;
    3.0 * inv * inv * u * y1 + 3.0 * inv * u * u * y2 + u * u * u
}

#[derive(Debug, Clone)]
pub struct HeroTurn {
    pub progress: f32,
    pub direction: i8,
    pub outgoing: Option<Handle>,
    pub trailing: Option<Handle>,
    pub replacement: bool,
}

/// Complete live animation state for `PeekApp`.
/// Whenever `is_active()` returns `false`, no animation timer runs (0% idle CPU/GPU cost).
#[derive(Debug, Clone)]
pub struct MotionState {
    pub reveals: crate::widgets::card_reveal::RevealBook,
    pub reveal_scope: String,
    pub ui: crate::ui_motion::UiMotion,
    pub last_tick: Instant,
    pub hero_turn: Option<HeroTurn>,
    pub queued_hero_step: i8,

    // Floating dock traveling droplet lens (`ω=14, ζ=0.75`) + drag-to-scrub.
    pub dock_zoom: [SpringAxis; COUNT],
    pub dock_lens_slot: SpringAxis,
    pub dock_lens_lift: f32,
    pub dock_glow: f32,
    pub dock_glow_slot: f32,
    pub dock_light: f32,
    pub dock_active_slot: usize,
    pub dock_press_origin_x: Option<f32>,
    pub dock_scrubbing: bool,
    pub dock_scrub_slot: Option<usize>,

    // Option 2 dock micro-stagger retraction (`0.0` visible, `1.0` sunk out of view).
    pub dock_retract: SpringAxis,
    // Symmetric top bar avoidance & return during window/detail open-close transitions.
    pub top_bar_retract: SpringAxis,

    // Page liquid dome transition (`liquid_dome_transition.wgsl` on real old/new pages).
    pub dome_active: bool,
    pub dome_progress: f32,
    pub dome_duration_s: f32,
    pub dome_direction: f32,
    pub dome_is_radial: bool,
    pub dome_origin: [f32; 2],
    pub cur_glow_a: [f32; 3],
    pub cur_glow_b: [f32; 3],
    pub target_glow_a: [f32; 3],
    pub target_glow_b: [f32; 3],

    // Scheme A shared poster flight.
    pub poster_flight: Option<PosterFlight>,

    // Lightweight card hover feedback (fluid glide + follow), skeleton breathing phase & live cursor position.
    pub hovered_card: Option<String>,
    pub pending_hovered_card: Option<String>,
    pub pressed_card: Option<String>,
    pub card_glides: HashMap<String, CardGlide>,

    // Continuous elastic scroll springs & hover-revealed floating rail arrows.
    pub main_scroll: ScrollSpring,
    pub rail_springs: HashMap<&'static str, ScrollSpring>,
    pub rail_hover_id: Option<&'static str>,
    pub rail_hover_alpha: HashMap<&'static str, SpringAxis>,

    pub cursor_pos: [f32; 2],
    /// Smoothed pointer velocity (px/s) feeding card hover momentum.
    pub cursor_vel: [f32; 2],
    cursor_moved_at: Option<Instant>,
    pub skeleton_phase: f32,
}

impl MotionState {
    pub fn new(glow_a: [f32; 3], glow_b: [f32; 3]) -> Self {
        Self {
            ui: crate::ui_motion::UiMotion::default(),
            reveals: Default::default(),
            reveal_scope: String::new(),
            last_tick: Instant::now(),
            // Magic UI spring: mass=0.1, stiffness=150, damping=12 => ω=√(k/m)=38.73, ζ=c/(2√(km))=1.55.
            hero_turn: None,
            queued_hero_step: 0,
            dock_zoom: [SpringAxis::new(0.0, 38.73, 1.55); COUNT],
            dock_lens_slot: SpringAxis::new(0.0, 17.0, 0.82),
            dock_lens_lift: 0.0,
            dock_glow: 0.0,
            dock_glow_slot: 0.0,
            dock_light: 0.0,
            dock_active_slot: 0,
            dock_press_origin_x: None,
            dock_scrubbing: false,
            dock_scrub_slot: None,
            dock_retract: SpringAxis::new(0.0, 12.5, 0.90),
            top_bar_retract: SpringAxis::new(0.0, 13.5, 0.90),
            dome_active: false,
            dome_progress: 1.0,
            dome_duration_s: 0.48,
            dome_direction: 1.0,
            dome_is_radial: false,
            dome_origin: [0.5, 0.5],
            cur_glow_a: glow_a,
            cur_glow_b: glow_b,
            target_glow_a: glow_a,
            target_glow_b: glow_b,
            poster_flight: None,
            hovered_card: None,
            pending_hovered_card: None,
            pressed_card: None,
            card_glides: HashMap::new(),
            main_scroll: ScrollSpring::default(),
            rail_springs: HashMap::new(),
            rail_hover_id: None,
            rail_hover_alpha: HashMap::new(),
            cursor_pos: [640.0, 400.0],
            cursor_vel: [0.0, 0.0],
            cursor_moved_at: None,
            skeleton_phase: 0.0,
        }
    }

    pub fn is_scroll_active(&self) -> bool {
        self.main_scroll.active || self.rail_springs.values().any(|s| s.active)
    }

    pub fn is_active(&self) -> bool {
        self.ui.active() || self.is_scroll_active()
            || self.hero_turn.is_some()
            || self.dock_scrubbing
            || self.dock_zoom.iter().any(|spring| !spring.is_settled())
            || !self.dock_lens_slot.is_settled()
            || !self.dock_retract.is_settled()
            || !self.top_bar_retract.is_settled()
            || self.dock_lens_lift > 0.008
            || self.dock_glow > 0.008
            || self.dock_light > 0.008
            || self.dome_active
            || self.poster_flight.as_ref().is_some_and(|f| f.active)
            || self.rail_hover_alpha.values().any(|s| !s.is_settled())
            || self.card_glides.values().any(|g| !g.is_settled())
            || color_dist(self.cur_glow_a, self.target_glow_a) > 0.004
            || color_dist(self.cur_glow_b, self.target_glow_b) > 0.004
    }

    /// Leading card hover progress (drives the center-anchored scale).
    pub fn card_hover_t(&self, id: &str) -> f32 {
        self.card_glides
            .get(id)
            .map(|g| g.hover.value.clamp(0.0, 1.0))
            .unwrap_or(0.0)
    }

    /// Trailing card hover progress (shadow, stroke, title tint, quick-play layer).
    pub fn card_follow_t(&self, id: &str) -> f32 {
        self.card_glides
            .get(id)
            .map(|g| g.follow.value.clamp(0.0, 1.0))
            .unwrap_or(0.0)
    }

    pub fn card_press_t(&self, id: &str) -> f32 {
        self.card_glides
            .get(id)
            .map(|g| g.press.value.clamp(0.0, 1.0))
            .unwrap_or(0.0)
    }

    /// Live pointer position plus smoothed velocity for hover momentum.
    pub fn set_cursor_pos(&mut self, pos: [f32; 2], now: Instant) {
        if let Some(prev_at) = self.cursor_moved_at {
            let dt = now.duration_since(prev_at).as_secs_f32();
            if dt > 0.0 {
                let raw = [(pos[0] - self.cursor_pos[0]) / dt, (pos[1] - self.cursor_pos[1]) / dt];
                let a = 1.0 - (-dt / 0.025).exp();
                for i in 0..2 {
                    self.cursor_vel[i] += (raw[i] - self.cursor_vel[i]) * a;
                }
            }
        }
        self.cursor_pos = pos;
        self.cursor_moved_at = Some(now);
    }

    /// Pointer speed (px/s) if the last sample is fresh, else `0.0`.
    pub fn cursor_speed(&self, now: Instant) -> f32 {
        let fresh = self
            .cursor_moved_at
            .is_none_or(|at| now.duration_since(at) <= Glide::CURSOR_STALE);
        if fresh {
            self.cursor_vel[0].hypot(self.cursor_vel[1])
        } else {
            0.0
        }
    }

    pub fn rail_hover_t(&self, rail_id: &'static str) -> f32 {
        self.rail_hover_alpha
            .get(rail_id)
            .map(|s| s.value.clamp(0.0, 1.0))
            .unwrap_or(0.0)
    }

    pub fn rail_overscroll(&self, rail_id: &'static str) -> f32 {
        self.rail_springs
            .get(rail_id)
            .map(|s| s.overscroll)
            .unwrap_or(0.0)
    }

    pub fn set_card_hovered(&mut self, id: Option<String>) {
        // A fast sweep carries its momentum into (or out of) the hover; a slow approach glides from rest.
        let speed = self.cursor_speed(Instant::now());
        if self.is_scroll_active() {
            if let Some(prev) = self.hovered_card.take() {
                self.retarget_card_hover(prev, 0.0, speed);
            }
            self.pending_hovered_card = id;
            return;
        }
        self.pending_hovered_card = None;
        if self.hovered_card == id {
            return;
        }
        if let Some(prev) = self.hovered_card.take() {
            self.retarget_card_hover(prev, 0.0, speed);
        }
        if let Some(next) = id {
            self.retarget_card_hover(next.clone(), 1.0, speed);
            self.hovered_card = Some(next);
        }
    }

    fn retarget_card_hover(&mut self, id: String, target: f32, pointer_speed: f32) {
        self.wake();
        let glide = self.card_glides.entry(id).or_insert_with(CardGlide::new);
        let smooth_time = if target > 0.5 {
            Glide::HOVER_IN
        } else {
            Glide::HOVER_OUT
        };
        let distance = (target - glide.hover.value).abs();
        glide.hover.retarget(target, smooth_time);
        // Keep the seeded speed below what critical damping can absorb, so it never overshoots.
        let momentum = (pointer_speed * Glide::MOMENTUM_GAIN)
            .clamp(0.0, Glide::MOMENTUM_MAX)
            .min(0.85 * 2.0 / smooth_time * distance);
        glide.hover.velocity += momentum.copysign(target - glide.hover.value);
        // Entering fast pulls the follower along too, so the layers stay visibly connected.
        glide.follow.velocity += 0.5 * momentum.copysign(target - glide.hover.value);
    }

    pub fn set_card_pressed(&mut self, id: Option<String>) {
        if self.pressed_card == id {
            return;
        }
        if let Some(prev) = self.pressed_card.take() {
            self.wake();
            self.card_glides
                .entry(prev)
                .or_insert_with(CardGlide::new)
                .press
                .retarget(0.0, Glide::PRESS_OUT);
        }
        if let Some(next) = id {
            self.wake();
            self.card_glides
                .entry(next.clone())
                .or_insert_with(CardGlide::new)
                .press
                .retarget(1.0, Glide::PRESS_IN);
            self.pressed_card = Some(next);
        }
    }

    pub fn set_rail_hovered(&mut self, rail_id: Option<&'static str>) {
        if self.rail_hover_id == rail_id {
            return;
        }
        self.wake();
        if let Some(prev) = self.rail_hover_id.take() {
            self.rail_hover_alpha
                .entry(prev)
                .or_insert_with(|| SpringAxis::new(0.0, 20.0, 0.95))
                .set_target(0.0);
        }
        if let Some(next) = rail_id {
            self.rail_hover_alpha
                .entry(next)
                .or_insert_with(|| SpringAxis::new(0.0, 20.0, 0.95))
                .set_target(1.0);
            self.rail_hover_id = Some(next);
        }
    }

    pub fn scroll_wheel(
        &mut self,
        id: &'static str,
        axis: ScrollAxis,
        delta_px: f32,
        max_extent: f32,
        is_wheel: bool,
    ) {
        self.wake();
        // Defer card hover while scrolling to prevent stationary-cursor flicker.
        if let Some(prev) = self.hovered_card.take() {
            self.pending_hovered_card = Some(prev.clone());
            self.retarget_card_hover(prev, 0.0, 0.0);
        }
        match axis {
            ScrollAxis::Vertical => {
                self.main_scroll
                    .impulse(delta_px, max_extent, is_wheel, MAIN_OVERSCROLL_MAX);
            }
            ScrollAxis::Horizontal => {
                self.rail_springs
                    .entry(id)
                    .or_default()
                    .impulse(delta_px, max_extent, is_wheel, RAIL_OVERSCROLL_MAX);
            }
        }
    }

    pub fn scroll_rail_by(&mut self, rail_id: &'static str, delta_x: f32, max_extent: f32) {
        self.wake();
        self.rail_springs
            .entry(rail_id)
            .or_default()
            .scroll_by_smooth(delta_x, max_extent, RAIL_OVERSCROLL_MAX);
    }

    pub fn start_hero_turn(&mut self, turn: HeroTurn) {
        self.wake();
        self.hero_turn = Some(turn);
        self.queued_hero_step = 0;
    }

    pub fn dock_layout(&self, window: iced::Size, compact: bool) -> DockLayout {
        DockLayout::new(window, compact, self.dock_zoom.map(|s| s.value), self.dock_retract.value)
    }

    /// A collapsing spring still has a nonzero value after focus loss. Only
    /// live targets or an active drag should resample the last cursor position.
    pub fn dock_needs_tracking(&self) -> bool {
        self.dock_scrubbing || self.dock_zoom.iter().any(|s| s.target > 0.0)
    }

    pub fn update_dock_pointer(&mut self, window: iced::Size, compact: bool) {
        let layout = self.dock_layout(window, compact);
        self.update_dock_scrub(&layout, self.cursor_pos[0]);
        self.set_dock_zoom(layout.magnification(self.cursor_pos, self.dock_scrubbing));
    }

    fn set_dock_zoom(&mut self, targets: [f32; COUNT]) {
        if self.dock_zoom.iter().zip(targets).any(|(s, t)| s.target != t) {
            self.wake();
            for (spring, target) in self.dock_zoom.iter_mut().zip(targets) {
                spring.set_target(target);
            }
        }
    }

    pub fn cancel_dock_pointer(&mut self) {
        self.set_dock_zoom([0.0; COUNT]);
        self.finish_dock_scrub(false);
    }

    pub fn begin_dock_press(&mut self, window_x: f32) {
        // Keep the drag threshold in window coordinates while the dock expands.
        self.dock_press_origin_x = Some(window_x);
    }

    fn update_dock_scrub(&mut self, layout: &DockLayout, window_x: f32) {
        if !self.dock_scrubbing {
            let Some(origin_x) = self.dock_press_origin_x else {
                return;
            };
            if (window_x - origin_x).abs() < 6.0 {
                return;
            }
            self.wake();
            self.dock_scrubbing = true;
        }
        let slot = layout.slot_at(window_x);
        self.dock_scrub_slot = Some(layout.scrub_index(window_x));
        self.dock_lens_slot.value = slot;
        self.dock_lens_slot.velocity = 0.0;
        self.dock_lens_slot.set_target(slot);
        self.dock_lens_lift = 1.0;
        self.dock_glow_slot = slot;
        self.dock_glow = 0.50;
    }

    /// Ends press/drag; returns the committed slot index ONLY when a real scrub drag finished.
    pub fn finish_dock_scrub(&mut self, commit: bool) -> Option<usize> {
        self.dock_press_origin_x = None;
        if !self.dock_scrubbing {
            return None;
        }
        self.dock_scrubbing = false;
        let slot = self.dock_scrub_slot.take();
        if let Some(target_slot) = slot {
            let dest = if commit {
                target_slot
            } else {
                self.dock_active_slot
            };
            self.dock_lens_slot.set_target(dest as f32);
            if commit {
                self.dock_glow = 0.85;
                self.dock_glow_slot = dest as f32;
                self.dock_light = 0.55;
                return Some(dest);
            }
        }
        None
    }

    /// Triggers a tilted directional dome sweep for bottom-dock tab switches.
    pub fn start_tab_transition(&mut self, from_idx: usize, to_idx: usize, glow_a: [f32; 3], glow_b: [f32; 3]) {
        self.wake();
        let dir = if to_idx >= from_idx { 1.0 } else { -1.0 };
        self.dock_active_slot = to_idx.min(COUNT - 1);
        self.dock_lens_slot.set_target(self.dock_active_slot as f32);
        self.dock_lens_lift = 1.0;
        self.dock_glow = 0.85;
        self.dock_light = 0.55;
        self.dock_glow_slot = self.dock_active_slot as f32;
        self.dock_retract.set_target(0.0);
        self.top_bar_retract.set_target(0.0);

        self.target_glow_a = glow_a;
        self.target_glow_b = glow_b;

        self.dome_active = true;
        self.dome_progress = 0.0;
        self.dome_duration_s = 0.48;
        self.dome_direction = dir;
        self.dome_is_radial = false;
        self.dome_origin = [0.5, 0.5];
        self.poster_flight = None;
    }

    pub fn active_flight(&self) -> Option<&PosterFlight> {
        self.poster_flight.as_ref().filter(|flight| flight.active)
    }

    pub fn hidden_card(&self, source: PosterSource) -> Option<&str> {
        let flight = self.active_flight()?;
        (flight.source == source).then_some(flight.item_id.as_str())
    }

    /// Triggers Scheme A: radial liquid crystal dome + floating shared poster + dock retraction.
    pub fn start_detail_flight(
        &mut self,
        item_id: String,
        handle: Option<Handle>,
        label: String,
        anchor: PosterAnchor,
        dest: FRect,
        win_w: f32,
        win_h: f32,
        glow_a: [f32; 3],
        glow_b: [f32; 3],
    ) {
        self.wake();
        let origin = anchor.window_rect(self.cursor_pos);
        let c = origin.center();
        let origin_uv = [
            (c[0] / win_w.max(1.0)).clamp(0.05, 0.95),
            (c[1] / win_h.max(1.0)).clamp(0.05, 0.95),
        ];
        self.poster_flight = Some(PosterFlight {
            source: anchor.source,
            item_id,
            handle,
            label,
            origin,
            dest,
            reverse_from: None,
            active: true,
            raw: 0.0,
            duration_s: 0.66,
        });
        // Option 2 micro-stagger: retract floating bottom dock and top bar smoothly.
        self.dock_retract.set_target(1.0);
        self.top_bar_retract.set_target(1.0);

        self.target_glow_a = glow_a;
        self.target_glow_b = glow_b;
        self.dome_active = true;
        self.dome_progress = 0.0;
        self.dome_duration_s = 0.66;
        self.dome_direction = 1.0;
        self.dome_is_radial = true;
        self.dome_origin = origin_uv;
    }

    /// Triggers reverse Scheme A collapse back onto the origin card; returns true if flying.
    pub fn start_reverse_flight(
        &mut self,
        returning_to_tab: bool,
        win_w: f32,
        win_h: f32,
        glow_a: [f32; 3],
        glow_b: [f32; 3],
    ) -> bool {
        self.wake();
        self.target_glow_a = glow_a;
        self.target_glow_b = glow_b;

        if let Some(mut flight) = self.poster_flight.take().filter(|f| f.reverse_from.is_none()) {
            flight.reverse_from = Some(flight.raw);
            flight.active = true;
            flight.duration_s = 0.50;
            let c = flight.origin.center();
            self.dome_active = true;
            self.dome_progress = 0.0;
            self.dome_duration_s = (flight.duration_s * flight.raw).max(0.12);
            self.dome_direction = -1.0;
            self.dome_is_radial = true;
            self.dome_origin = [
                (c[0] / win_w.max(1.0)).clamp(0.05, 0.95),
                (c[1] / win_h.max(1.0)).clamp(0.05, 0.95),
            ];
            // Wait until `raw <= 0.14` to bring the dock and top bar back (Option 2 micro-stagger!).
            if returning_to_tab {
                self.dock_retract.set_target(1.0);
            }
            self.top_bar_retract.set_target(1.0);
            self.poster_flight = Some(flight);
            return true;
        }

        if returning_to_tab {
            self.dock_retract.set_target(0.0);
        }
        self.top_bar_retract.set_target(1.0);
        self.dome_active = true;
        self.dome_progress = 0.0;
        self.dome_duration_s = 0.44;
        self.dome_direction = -1.0;
        self.dome_is_radial = false;
        self.dome_origin = [0.5, 0.5];
        false
    }

    /// Triggers a radial liquid crystal dome reveal for non-poster routes (search / person works).
    pub fn start_radial_transition(&mut self, origin: [f32; 2], glow_a: [f32; 3], glow_b: [f32; 3], retract_dock: bool) {
        self.wake();
        self.target_glow_a = glow_a;
        self.target_glow_b = glow_b;
        self.dock_retract.set_target(if retract_dock { 1.0 } else { 0.0 });
        self.top_bar_retract.set_target(1.0);
        self.dome_active = true;
        self.dome_progress = 0.0;
        self.dome_duration_s = 0.50;
        self.dome_direction = 1.0;
        self.dome_is_radial = true;
        self.dome_origin = origin;
        self.poster_flight = None;
    }

    pub fn set_ambient_target(&mut self, glow_a: [f32; 3], glow_b: [f32; 3]) {
        if color_dist(self.target_glow_a, glow_a) > 0.015
            || color_dist(self.target_glow_b, glow_b) > 0.015
        {
            self.wake();
            self.target_glow_a = glow_a;
            self.target_glow_b = glow_b;
        }
    }

    pub fn wake(&mut self) {
        if !self.is_active() {
            self.last_tick = Instant::now();
        }
    }

    /// Advance the springs, transition, shared poster, and scroll springs on the same clock.
    /// Returns `(scroll_id, axis, new_offset)` pairs for axes that moved and need `operation::scroll_to`.
    pub fn tick(&mut self, now: Instant, on_tab_page: bool) -> Vec<(&'static str, ScrollAxis, f32)> {
        self.ui.tick(now);
        let dt = now.duration_since(self.last_tick).as_secs_f32().clamp(0.001, 0.05);
        self.last_tick = now;
        if let Some(turn) = &mut self.hero_turn {
            let duration = if self.queued_hero_step == 0 { 0.56 } else { 0.32 };
            turn.progress += dt / duration;
            if turn.progress >= 1.0 {
                self.hero_turn = None;
            }
        }

        let was_scrolling = self.is_scroll_active();
        let mut scroll_updates = Vec::new();
        if self.main_scroll.tick(dt, MAIN_OVERSCROLL_MAX) {
            scroll_updates.push(("main_scroll", ScrollAxis::Vertical, self.main_scroll.pos));
        }
        for (&rail_id, spring) in self.rail_springs.iter_mut() {
            if spring.tick(dt, RAIL_OVERSCROLL_MAX) {
                scroll_updates.push((rail_id, ScrollAxis::Horizontal, spring.pos));
            }
        }
        if was_scrolling && !self.is_scroll_active() {
            if let Some(pending) = self.pending_hovered_card.take() {
                self.retarget_card_hover(pending.clone(), 1.0, 0.0);
                self.hovered_card = Some(pending);
            }
        }

        for spring in self.rail_hover_alpha.values_mut() {
            spring.tick(dt);
        }
        self.rail_hover_alpha
            .retain(|_, s| s.target > 0.0 || !s.is_settled());

        // The follower tracks the leader's live value, so shadow / stroke trail the scale
        // instead of arriving in lockstep (layered follow-through).
        for glide in self.card_glides.values_mut() {
            glide.follow.retarget(glide.hover.value, Glide::FOLLOW);
            glide.hover.tick(dt);
            glide.follow.tick(dt);
            glide.press.tick(dt);
        }
        self.card_glides
            .retain(|_, g| g.hover.target > 0.0 || !g.is_settled());

        for spring in &mut self.dock_zoom {
            spring.tick(dt);
        }
        self.dock_lens_slot.tick(dt);
        self.dock_retract.tick(dt);
        self.top_bar_retract.tick(dt);

        if !self.dock_scrubbing {
            self.dock_glow *= (-5.5 * dt).exp();
            self.dock_light *= (-7.2 * dt).exp();
            self.dock_lens_lift *= (-4.8 * dt).exp();
            if self.dock_glow < 0.008 {
                self.dock_glow = 0.0;
            }
            if self.dock_light < 0.008 {
                self.dock_light = 0.0;
            }
            if self.dock_lens_lift < 0.008 {
                self.dock_lens_lift = 0.0;
            }
        }

        if self.dome_active {
            self.dome_progress = (self.dome_progress + dt / self.dome_duration_s).min(1.0);
            if self.dome_is_radial && self.dome_direction > 0.0 && self.dome_progress >= 0.65 && self.poster_flight.is_none() {
                self.top_bar_retract.set_target(0.0);
            }
            if self.dome_progress >= 1.0 {
                self.dome_active = false;
                if self.poster_flight.as_ref().is_none_or(|f| !f.active) {
                    self.top_bar_retract.set_target(0.0);
                }
            }
        }

        if let Some(flight) = &mut self.poster_flight {
            if flight.active {
                if flight.reverse_from.is_some() {
                    flight.raw = (flight.raw - dt / flight.duration_s).max(0.0);
                    // Option 2 micro-stagger: release dock and top bar back into view at raw <= 0.14 (~430ms).
                    if flight.raw <= 0.14 {
                        if on_tab_page {
                            self.dock_retract.set_target(0.0);
                        }
                        self.top_bar_retract.set_target(0.0);
                    }
                    if flight.raw <= 0.0 {
                        flight.active = false;
                    }
                } else {
                    flight.raw = (flight.raw + dt / flight.duration_s).min(1.0);
                    if flight.raw >= 0.72 {
                        self.top_bar_retract.set_target(0.0);
                    }
                    if flight.raw >= 1.0 {
                        flight.active = false;
                    }
                }
            }
        }

        // Smooth 420ms ambient color cross-fade.
        let alpha = (dt / 0.42).clamp(0.0, 1.0);
        self.cur_glow_a = lerp3(self.cur_glow_a, self.target_glow_a, alpha);
        self.cur_glow_b = lerp3(self.cur_glow_b, self.target_glow_b, alpha);
        self.skeleton_phase = (self.skeleton_phase + dt * 2.2) % std::f32::consts::TAU;
        scroll_updates
    }
}

fn color_dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs()
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// Distinct cinema lighting wash per top-level tab so dome transitions feel palpable and calm.
#[cfg(test)]
pub fn tab_ambient_colors(tab_idx: usize, poster_accent: Option<[f32; 3]>) -> ([f32; 3], [f32; 3]) {
    let warm = poster_accent.unwrap_or([0.89, 0.74, 0.45]);
    let cool = [0.37, 0.62, 0.88];
    match tab_idx {
        0 => (warm, cool),
        1 => ([0.44, 0.68, 0.94], [0.68, 0.56, 0.40]),
        2 => ([0.92, 0.46, 0.58], [0.46, 0.52, 0.86]),
        3 => ([0.62, 0.72, 0.88], [0.84, 0.68, 0.46]),
        4 => ([0.26, 0.76, 0.62], [0.36, 0.54, 0.82]),
        _ => ([0.52, 0.58, 0.70], [0.34, 0.40, 0.52]),
    }
}

/// Extracts a pleasant, cinema-balanced dominant RGB color from RGBA image bytes
/// using a lightweight 12-hue bucket histogram (inspired by `AmbientPaletteExtractor`).
pub fn extract_dominant_rgb(rgba: &[u8], w: u32, h: u32) -> [f32; 3] {
    let step = ((w * h) / 600).max(1) as usize;
    let mut bucket_w = [0.0f32; 12];
    let mut bucket_r = [0.0f32; 12];
    let mut bucket_g = [0.0f32; 12];
    let mut bucket_b = [0.0f32; 12];

    let total_px = (w * h) as usize;
    for i in (0..total_px).step_by(step) {
        let idx = i * 4;
        if idx + 3 >= rgba.len() {
            break;
        }
        let r = rgba[idx] as f32 / 255.0;
        let g = rgba[idx + 1] as f32 / 255.0;
        let b = rgba[idx + 2] as f32 / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let lum = (max + min) * 0.5;
        let sat = if (max - min) < 1e-4 {
            0.0
        } else {
            (max - min) / (1.0 - (2.0 * lum - 1.0).abs()).max(0.05)
        };
        if lum < 0.12 || lum > 0.88 || sat < 0.15 {
            continue;
        }
        let delta = max - min;
        let mut hue = if (max - r).abs() < 1e-4 {
            ((g - b) / delta).rem_euclid(6.0)
        } else if (max - g).abs() < 1e-4 {
            (b - r) / delta + 2.0
        } else {
            (r - g) / delta + 4.0
        };
        hue /= 6.0;
        let b_idx = ((hue * 12.0).floor() as usize).min(11);
        let weight = sat * (1.0 - (lum - 0.52).abs());
        bucket_w[b_idx] += weight;
        bucket_r[b_idx] += r * weight;
        bucket_g[b_idx] += g * weight;
        bucket_b[b_idx] += b * weight;
    }

    let Some((best, &best_w)) = bucket_w
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
    else {
        return [0.89, 0.74, 0.45];
    };
    if best_w <= 0.01 {
        return [0.89, 0.74, 0.45];
    }
    let avg = [
        bucket_r[best] / best_w,
        bucket_g[best] / best_w,
        bucket_b[best] / best_w,
    ];
    [
        (avg[0] * 0.78 + 0.18).clamp(0.18, 0.96),
        (avg[1] * 0.78 + 0.16).clamp(0.18, 0.96),
        (avg[2] * 0.78 + 0.18).clamp(0.18, 0.96),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_card(source: PosterSource, width: f32, height: f32) -> MotionState {
        let (a, b) = tab_ambient_colors(0, None);
        let mut motion = MotionState::new(a, b);
        motion.cursor_pos = [946.0, 710.0];
        motion.start_detail_flight(
            "movie".into(), None, "Movie".into(),
            PosterAnchor {
                source,
                offset: iced::Vector::new(40.0, 81.0),
                size: iced::Size::new(width, height),
            },
            crate::views::detail::poster_rect(1280.0, 0.0), 1280.0, 800.0, a, b,
        );
        motion
    }

    #[test]
    fn opening_never_overshoots_and_lands_without_a_shadow() {
        for (source, w, h) in [
            (PosterSource::Grid, 186.0, 300.0),
            (PosterSource::Grid, 136.0, 219.0),
            (PosterSource::Rail("rail_resume"), 158.0, 255.0),
            (PosterSource::Hero, 188.0, 282.0),
        ] {
            let mut motion = open_card(source, w, h);
            let first = motion.active_flight().unwrap();
            let mut prev = first.origin;
            let dest = first.dest;
            assert_eq!(first.current_rect(), prev);
            for _ in 0..50 {
                motion.tick(motion.last_tick + std::time::Duration::from_millis(16), false);
                let flight = motion.poster_flight.as_ref().unwrap();
                let rect = flight.current_rect();
                assert!((prev.w..=dest.w).contains(&rect.w));
                assert!((prev.h..=dest.h).contains(&rect.h));
                assert_eq!(flight.active, flight.raw < 1.0);
                prev = rect;
            }
            assert_eq!(prev, dest);
            assert_eq!(motion.poster_flight.as_ref().unwrap().bell_lift(), 0.0);
            assert!(motion.active_flight().is_none());
        }
    }

    #[test]
    fn interrupted_opening_reverses_without_jumping_to_detail() {
        let mut motion = open_card(PosterSource::Grid, 158.0, 255.0);
        motion.tick(motion.last_tick + std::time::Duration::from_millis(48), false);
        let before = motion.active_flight().unwrap().current_rect();
        let (a, b) = tab_ambient_colors(0, None);
        assert!(motion.start_reverse_flight(true, 1280.0, 800.0, a, b));
        assert_eq!(motion.active_flight().unwrap().current_rect(), before);
        assert_eq!(motion.hidden_card(PosterSource::Grid), Some("movie"));
        motion.tick(motion.last_tick + std::time::Duration::from_millis(50), true);
        assert!(motion.active_flight().is_none());
        assert_eq!(motion.hidden_card(PosterSource::Grid), None);
    }

    #[test]
    fn reverse_flight_keeps_the_clicked_rail_and_leaves_duplicate_posters_visible() {
        let (a, b) = tab_ambient_colors(0, None);
        let mut motion = MotionState::new(a, b);
        let source = PosterSource::Rail("rail_resume");
        let anchor = PosterAnchor {
            source,
            offset: iced::Vector::new(24.0, 268.0),
            size: iced::Size::new(158.0, 255.0),
        };
        motion.cursor_pos = [150.0, 417.0];
        motion.start_detail_flight(
            "movie".into(), None, "Movie".into(), anchor,
            crate::views::detail::poster_rect(1280.0, 0.0), 1280.0, 800.0, a, b,
        );
        motion.cursor_pos = [44.0, 22.0];
        assert!(motion.start_reverse_flight(true, 1280.0, 800.0, a, b));
        let origin = motion.poster_flight.as_ref().unwrap().origin;
        assert_eq!((origin.x, origin.y), (126.0, 149.0));
        assert_eq!(motion.hidden_card(source), Some("movie"));
        assert_eq!(motion.hidden_card(PosterSource::Hero), None);
        assert_eq!(motion.hidden_card(PosterSource::Rail("rail_shelf_0")), None);
    }

    #[test]
    fn spring_axis_settles_to_target() {
        let mut s = SpringAxis::new(0.0, 14.0, 0.75);
        s.set_target(1.0);
        for _ in 0..120 {
            s.tick(1.0 / 60.0);
        }
        assert!(s.is_settled());
        assert!((s.value - 1.0).abs() < 0.002);
    }

    #[test]
    fn dominant_rgb_detects_warm_poster() {
        let rgba: Vec<u8> = [210u8, 120, 40, 255].repeat(100);
        let rgb = extract_dominant_rgb(&rgba, 10, 10);
        assert!(rgb[0] > rgb[2]);
    }

    #[test]
    fn dock_magnifies_neighbors_stays_centered_and_returns_to_idle() {
        let window = iced::Size::new(1280.0, 800.0);
        let mut m = MotionState::new([0.0; 3], [0.0; 3]);
        let rest = m.dock_layout(window, false);
        m.cursor_pos = [rest.bounds.x + rest.centers[2], rest.bounds.center_y()];
        let frame = std::time::Duration::from_millis(16);
        for _ in 0..80 {
            m.update_dock_pointer(window, false);
            m.tick(m.last_tick + frame, true);
            let center = m.dock_layout(window, false).bounds.center_x();
            assert!((center - window.width * 0.5).abs() < 0.001);
        }
        let zoom = m.dock_layout(window, false);
        assert!(zoom.widths[2] > zoom.bar_height, "peak circle must bloom past glass bar");
        assert!(zoom.widths[2] > zoom.widths[1] && zoom.widths[1] > zoom.widths[0]);
        assert!(zoom.widths[0] > rest.base);
        assert_eq!(zoom.widths[5], rest.base);
        assert!(!m.is_active());
        m.cancel_dock_pointer();
        assert!(m.is_active());
        for _ in 0..80 {
            m.tick(m.last_tick + frame, true);
            assert!(!m.dock_needs_tracking(), "stale cursor would restart hover after focus loss");
        }
        assert_eq!(m.dock_layout(window, false).bounds, rest.bounds);
        assert!(!m.is_active());
    }

    #[test]
    fn magic_ui_stiff_spring_stays_stable_under_50ms_frame_hitches() {
        let mut s = SpringAxis::new(0.0, 38.73, 1.55);
        s.set_target(1.0);
        for _ in 0..60 {
            s.tick(0.05);
            assert!(
                s.value.is_finite() && (0.0..=1.01).contains(&s.value),
                "spring diverged or overshot: {}",
                s.value
            );
        }
        assert!(s.is_settled());
        assert!((s.value - 1.0).abs() < 0.002);
    }

    #[test]
    fn dock_scrub_respects_both_edges_of_each_magnified_button() {
        let window = iced::Size::new(1280.0, 800.0);
        for compact in [false, true] {
            for i in 0..COUNT {
                let mut zoom = [0.0; COUNT];
                zoom[i] = 1.0;
                let layout = DockLayout::new(window, compact, zoom, 0.0);
                let center = layout.bounds.x + layout.centers[i];
                for side in [-1.0, 1.0] {
                    let mut m = MotionState::new([0.0; 3], [0.0; 3]);
                    m.begin_dock_press(center);
                    let x = center + side * (layout.widths[i] * 0.5 - 0.2);
                    m.update_dock_scrub(&layout, x);
                    let lens_x = layout.sample(&layout.centers, m.dock_lens_slot.value);
                    let clamped = (x - layout.bounds.x).clamp(layout.centers[0], layout.centers[COUNT - 1]);
                    assert!((lens_x - clamped).abs() < 0.001);
                    assert_eq!(m.finish_dock_scrub(true), Some(i));
                }
            }
        }
    }

    #[test]
    fn dock_diagonal_drag_keeps_zoom_from_the_first_frame_until_release() {
        let window = iced::Size::new(800.0, 600.0);
        let mut m = MotionState::new([0.0; 3], [0.0; 3]);
        let layout = m.dock_layout(window, false);
        let x = layout.bounds.x + layout.centers[1];
        m.begin_dock_press(x);
        m.cursor_pos = [x + 6.0, layout.bounds.y - 4.0];
        m.update_dock_pointer(window, false);
        assert!(m.dock_zoom[1].target > 0.99);
        assert_eq!(m.finish_dock_scrub(true), Some(1));
        m.update_dock_pointer(window, false);
        assert!(!m.dock_needs_tracking());
    }

    #[test]
    fn dock_scrub_requires_drag_threshold_and_commits() {
        let mut m = MotionState::new([0.8, 0.7, 0.4], [0.4, 0.6, 0.9]);
        let window = iced::Size::new(1280.0, 800.0);
        let rest = m.dock_layout(window, true);
        let x = rest.bounds.x + rest.centers[0];
        m.begin_dock_press(x);
        let expanded = DockLayout::new(window, true, [1.0, 0.5, 0.0, 0.0, 0.0, 0.0], 0.0);
        let mag_scrub = expanded.magnification([expanded.bounds.x + expanded.centers[0], 0.0], true);
        assert!(mag_scrub[0] > 0.99, "scrubbing should preserve horizontal magnification");
        m.update_dock_scrub(&expanded, x + 5.9);
        assert!(!m.dock_scrubbing);
        m.update_dock_scrub(&expanded, x + 6.0);
        assert!(m.dock_scrubbing);
        m.update_dock_scrub(&expanded, expanded.bounds.x + expanded.centers[5]);
        assert_eq!(m.dock_scrub_slot, Some(5));
        assert_eq!(m.finish_dock_scrub(true), Some(5));
        assert_eq!(m.finish_dock_scrub(true), None);
        assert!(!m.dock_scrubbing);
    }

    #[test]
    fn leaving_the_window_cancels_scrubbing_and_restores_the_lens() {
        let mut m = MotionState::new([0.0; 3], [0.0; 3]);
        let layout = m.dock_layout(iced::Size::new(800.0, 600.0), false);
        m.begin_dock_press(layout.bounds.x + layout.centers[0]);
        m.update_dock_scrub(&layout, layout.bounds.x + layout.centers[4]);
        m.cancel_dock_pointer();
        assert_eq!(m.finish_dock_scrub(true), None);
        assert_eq!(m.dock_lens_slot.target, 0.0);
    }

    #[test]
    fn scroll_spring_preserves_velocity_reanchors_on_reverse_and_settles() {
        let mut s = ScrollSpring::default();
        s.impulse(100.0, 1000.0, true, MAIN_OVERSCROLL_MAX);
        assert!(s.active);
        assert!((s.target - 145.0).abs() < 0.01);
        assert!(s.tick(1.0 / 60.0, MAIN_OVERSCROLL_MAX));
        let v1 = s.velocity;
        assert!(v1 > 0.0);
        // Extending in same direction keeps velocity intact.
        s.impulse(100.0, 1000.0, true, MAIN_OVERSCROLL_MAX);
        assert_eq!(s.velocity, v1);
        assert!((s.target - 290.0).abs() < 0.01);
        // Reversing re-anchors near current pos and damps opposing velocity.
        let pos_before = s.pos;
        s.impulse(-50.0, 1000.0, true, MAIN_OVERSCROLL_MAX);
        assert!((s.velocity - v1 * 0.2).abs() < 0.01);
        assert!((s.target - (pos_before - 72.5).max(0.0)).abs() < 0.01);
        for _ in 0..160 {
            s.tick(1.0 / 60.0, MAIN_OVERSCROLL_MAX);
        }
        assert!(!s.active);
        assert_eq!(s.overscroll, 0.0);
        assert!((s.pos - s.target).abs() < 0.01);
    }

    #[test]
    fn scroll_spring_rubber_bands_at_boundaries_and_returns_to_zero() {
        let mut s = ScrollSpring::default();
        s.impulse(-120.0, 800.0, true, MAIN_OVERSCROLL_MAX);
        assert!(s.overscroll > 0.0, "pulling past top shifts content down");
        assert!(s.overscroll <= MAIN_OVERSCROLL_MAX);
        assert_eq!(s.target, 0.0);
        for _ in 0..160 {
            s.tick(1.0 / 60.0, MAIN_OVERSCROLL_MAX);
        }
        assert!(!s.active);
        assert_eq!(s.overscroll, 0.0);
        assert_eq!(s.pos, 0.0);

        // Pulling past bottom shifts content up (negative overscroll).
        s.jump_to(800.0);
        s.impulse(120.0, 800.0, true, MAIN_OVERSCROLL_MAX);
        assert!(s.overscroll < 0.0);
        assert!(s.overscroll >= -MAIN_OVERSCROLL_MAX);
        for _ in 0..160 {
            s.tick(1.0 / 60.0, MAIN_OVERSCROLL_MAX);
        }
        assert!(!s.active);
        assert_eq!(s.overscroll, 0.0);
        assert_eq!(s.pos, 800.0);
    }

    #[test]
    fn scroll_defers_card_hover_and_promotes_on_settle() {
        let mut m = MotionState::new([0.0; 3], [0.0; 3]);
        m.scroll_wheel("main_scroll", ScrollAxis::Vertical, 120.0, 800.0, true);
        assert!(m.is_scroll_active());
        m.set_card_hovered(Some("card-42".into()));
        assert_eq!(m.hovered_card, None);
        assert_eq!(m.pending_hovered_card.as_deref(), Some("card-42"));
        let frame = std::time::Duration::from_millis(16);
        for _ in 0..180 {
            m.tick(m.last_tick + frame, true);
        }
        assert!(!m.is_scroll_active());
        assert_eq!(m.hovered_card.as_deref(), Some("card-42"));
        assert!(m.card_hover_t("card-42") > 0.95);
    }

    fn tick_frames(m: &mut MotionState, frames: usize, ms: u64) {
        let frame = std::time::Duration::from_millis(ms);
        for _ in 0..frames {
            m.tick(m.last_tick + frame, true);
        }
    }

    #[test]
    fn card_hover_glides_without_overshoot_and_follow_trails() {
        let mut m = MotionState::new([0.0; 3], [0.0; 3]);
        m.set_card_hovered(Some("card-7".into()));
        let mut prev = 0.0;
        let mut lag_seen = false;
        for _ in 0..60 {
            tick_frames(&mut m, 1, 16);
            let (t, f) = (m.card_hover_t("card-7"), m.card_follow_t("card-7"));
            assert!(t <= 1.0, "hover glide must never overshoot: {t}");
            assert!(t + 1e-4 >= prev, "hover glide must be monotonic: {t} after {prev}");
            assert!(f <= t + 1e-4, "follower must trail the leading scale: {f} vs {t}");
            if (0.3..0.9).contains(&t) && f < t - 0.08 {
                lag_seen = true;
            }
            prev = t;
        }
        assert!(lag_seen, "shadow / stroke should visibly trail the scale");
        assert!((m.card_hover_t("card-7") - 1.0).abs() < 0.01);
        assert!((m.card_follow_t("card-7") - 1.0).abs() < 0.01);
    }

    #[test]
    fn card_release_is_lazy_and_never_bounces() {
        let mut m = MotionState::new([0.0; 3], [0.0; 3]);
        m.set_card_hovered(Some("card-1".into()));
        tick_frames(&mut m, 60, 16);
        m.set_card_hovered(None);
        let mut prev = 1.0;
        let mut still_lifted_at = 0;
        for i in 0..150 {
            tick_frames(&mut m, 1, 16);
            let t = m.card_hover_t("card-1");
            assert!((0.0..=1.0).contains(&t), "release must stay in range: {t}");
            assert!(t <= prev + 1e-4, "release must be monotonic: {t} after {prev}");
            prev = t;
            if t > 0.1 {
                still_lifted_at = i + 1;
            }
        }
        assert!(m.card_hover_t("card-1") < 0.01);
        // Lazy viscous out: still visibly lifted well past 0.5s, unlike the bouncy spring it replaces.
        assert!(still_lifted_at > 30, "release should be slow: {still_lifted_at} frames above 10%");
    }

    #[test]
    fn card_press_sinks_fast_and_floats_back_without_bounce() {
        let mut m = MotionState::new([0.0; 3], [0.0; 3]);
        m.set_card_hovered(Some("card-1".into()));
        m.set_card_pressed(Some("card-1".into()));
        tick_frames(&mut m, 12, 16);
        assert!(m.card_press_t("card-1") > 0.9, "press sinks in within ~0.2s");
        tick_frames(&mut m, 30, 16);
        m.set_card_pressed(None);
        let mut prev = 1.0;
        for _ in 0..120 {
            tick_frames(&mut m, 1, 16);
            let p = m.card_press_t("card-1");
            assert!((0.0..=1.0).contains(&p), "release must not bounce: {p}");
            assert!(p <= prev + 1e-4, "release must be monotonic: {p} after {prev}");
            prev = p;
        }
        assert!(m.card_press_t("card-1") < 0.01);
        // Releasing mid-sink keeps its velocity (no restart), yet still never bounces past rest.
        let mut early = MotionState::new([0.0; 3], [0.0; 3]);
        early.set_card_pressed(Some("card-2".into()));
        tick_frames(&mut early, 3, 16);
        early.set_card_pressed(None);
        for _ in 0..120 {
            tick_frames(&mut early, 1, 16);
            assert!((0.0..=1.0).contains(&early.card_press_t("card-2")));
        }
        assert!(early.card_press_t("card-2") < 0.01);
    }

    #[test]
    fn fast_pointer_sweep_seeds_hover_momentum_without_overshoot() {
        let mut m = MotionState::new([0.0; 3], [0.0; 3]);
        m.cursor_vel = [2400.0, 0.0];
        m.set_card_hovered(Some("card-1".into()));
        tick_frames(&mut m, 1, 16);
        let seeded = m.card_hover_t("card-1");
        let mut from_rest = MotionState::new([0.0; 3], [0.0; 3]);
        from_rest.set_card_hovered(Some("card-1".into()));
        tick_frames(&mut from_rest, 1, 16);
        let rest = from_rest.card_hover_t("card-1");
        assert!(seeded > rest * 2.0, "sweep should carry momentum in: {seeded} vs {rest}");
        for _ in 0..60 {
            tick_frames(&mut m, 1, 16);
            assert!(m.card_hover_t("card-1") <= 1.0);
        }
        assert!((m.card_hover_t("card-1") - 1.0).abs() < 0.01);
    }

    #[test]
    fn interrupted_card_hover_keeps_its_velocity() {
        let mut m = MotionState::new([0.0; 3], [0.0; 3]);
        m.set_card_hovered(Some("card-1".into()));
        tick_frames(&mut m, 6, 16);
        let before = m.card_glides["card-1"].hover.velocity;
        assert!(before > 0.1, "mid-glide velocity expected: {before}");
        m.set_card_hovered(None);
        let after = m.card_glides["card-1"].hover.velocity;
        assert!((after - before).abs() < 1e-5, "retarget must not reset velocity");
        let v0 = m.card_hover_t("card-1");
        tick_frames(&mut m, 1, 16);
        assert!(
            m.card_hover_t("card-1") > v0,
            "momentum carries the lift a little further before turning"
        );
    }
}
