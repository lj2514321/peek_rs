//! `PeekLiquidSlider` parity (`f:\embyplayer\lib\src\core\presentation\peek_liquid_controls.dart:360-546`):
//! a glass-well track (`white@14%`) with an optional buffered segment (`white@28%`), the active fill,
//! chapter ticks and the frosted white pill thumb that swells into a clear lens while dragged
//! (`20×12 → 34×20`, compact `14×9 → 22×14`, hover lift `1.08×`).
//!
//! Values are normalized `0..1`; the owning view maps them to milliseconds / volume percent.
//! The seek variant additionally reports the hovered position so the HUD can show a time bubble.

use std::time::{Duration, Instant};

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad, Renderer as _};
use iced::advanced::widget::{self, Tree, Widget};
use iced::advanced::{Clipboard, Shell};
use iced::mouse;
use iced::window;
use iced::{Background, Border, Color, Element, Event, Length, Rectangle, Shadow, Size, Vector};

use crate::messages::Message;

/// Lens open / close tween duration (the Flutter spring settles in roughly the same time).
const LENS: Duration = Duration::from_millis(140);
/// Minimum normalized delta that counts as a new hover position (well below one pixel of track).
const HOVER_EPSILON: f32 = 0.0005;

#[derive(Debug, Clone, Copy, Default)]
struct SliderState {
    dragging: bool,
    hovered: bool,
    /// Eased `0..1` opening of the clear lens thumb.
    lens: f32,
    lens_from: f32,
    lens_target: f32,
    lens_started: Option<Instant>,
    last_hover: Option<f32>,
}

impl SliderState {
    fn retarget_lens(&mut self, open: bool) {
        self.lens_from = self.lens;
        self.lens_target = if open { 1.0 } else { 0.0 };
        self.lens_started = Some(Instant::now());
    }

    fn tick_lens(&mut self, now: Instant) -> bool {
        let Some(started) = self.lens_started else {
            return false;
        };
        let raw = now.duration_since(started).as_secs_f32() / LENS.as_secs_f32();
        if raw >= 1.0 {
            self.lens = self.lens_target;
            self.lens_started = None;
            return false;
        }
        let eased = 1.0 - (1.0 - raw).powi(3);
        self.lens = self.lens_from + (self.lens_target - self.lens_from) * eased;
        true
    }
}

pub struct PeekLiquidSlider<'a> {
    value: f32,
    secondary: Option<f32>,
    marks: Vec<f32>,
    active_color: Color,
    track_height: f32,
    inset: f32,
    compact: bool,
    height: f32,
    on_change: Box<dyn Fn(f32) -> Message + 'a>,
    on_release: Option<Message>,
    on_hover: Option<Box<dyn Fn(Option<f32>) -> Message + 'a>>,
}

impl<'a> PeekLiquidSlider<'a> {
    pub fn new(value: f32, on_change: impl Fn(f32) -> Message + 'a) -> Self {
        Self {
            value: value.clamp(0.0, 1.0),
            secondary: None,
            marks: Vec::new(),
            active_color: Color::WHITE,
            track_height: 4.0,
            inset: 8.0,
            compact: false,
            height: 26.0,
            on_change: Box::new(on_change),
            on_release: None,
            on_hover: None,
        }
    }

    /// Buffered (secondary) track end, normalized `0..1`.
    pub fn secondary(mut self, end: Option<f32>) -> Self {
        self.secondary = end.map(|v| v.clamp(0.0, 1.0));
        self
    }

    /// Chapter tick positions, normalized `0..1`.
    pub fn marks(mut self, marks: Vec<f32>) -> Self {
        self.marks = marks;
        self
    }

    pub fn active_color(mut self, color: Color) -> Self {
        self.active_color = color;
        self
    }

    pub fn track_height(mut self, h: f32) -> Self {
        self.track_height = h;
        self
    }

    /// Horizontal padding between the widget edge and the track ends.
    pub fn inset(mut self, inset: f32) -> Self {
        self.inset = inset;
        self
    }

    pub fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    pub fn on_release(mut self, message: Message) -> Self {
        self.on_release = Some(message);
        self
    }

    /// Reports the hovered normalized position (`None` when the pointer leaves the track).
    pub fn on_hover(mut self, on_hover: impl Fn(Option<f32>) -> Message + 'a) -> Self {
        self.on_hover = Some(Box::new(on_hover));
        self
    }

    fn track(&self, bounds: Rectangle) -> (f32, f32) {
        let left = bounds.x + self.inset;
        let width = (bounds.width - self.inset * 2.0).max(4.0);
        (left, width)
    }

    fn value_at(&self, bounds: Rectangle, x: f32) -> f32 {
        let (left, width) = self.track(bounds);
        ((x - left) / width).clamp(0.0, 1.0)
    }
}

impl Widget<Message, iced::Theme, iced::Renderer> for PeekLiquidSlider<'_> {
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<SliderState>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(SliderState::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fixed(self.height))
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.resolve(Length::Fill, Length::Fixed(self.height), Size::ZERO))
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<SliderState>();
        let bounds = layout.bounds();
        let cy = bounds.y + bounds.height * 0.5;
        let half = self.track_height * 0.5;
        let (left, width) = self.track(bounds);

        let capsule = |renderer: &mut iced::Renderer, x0: f32, x1: f32, color: Color| {
            let w = (x1 - x0).max(0.0);
            if w <= 0.0 {
                return;
            }
            renderer.fill_quad(
                Quad {
                    bounds: Rectangle {
                        x: x0,
                        y: cy - half,
                        width: w,
                        height: self.track_height,
                    },
                    border: Border {
                        radius: half.min(w * 0.5).into(),
                        ..Default::default()
                    },
                    shadow: Shadow::default(),
                    snap: false,
                },
                Background::Color(color),
            );
        };

        // Base glass well → buffered segment → active fill.
        capsule(renderer, left, left + width, Color::from_rgba(1.0, 1.0, 1.0, 0.14));
        if let Some(sec) = self.secondary {
            if sec > 0.002 {
                capsule(renderer, left, left + width * sec, Color::from_rgba(1.0, 1.0, 1.0, 0.28));
            }
        }
        capsule(renderer, left, left + width * self.value, self.active_color);

        // Chapter ticks (`2×8`, spotlight once passed, otherwise `white@72%`).
        let mark_top = cy - 4.0;
        for ratio in &self.marks {
            if !(0.0..=1.0).contains(ratio) {
                continue;
            }
            let color = if *ratio <= self.value {
                self.active_color
            } else {
                Color::from_rgba(1.0, 1.0, 1.0, 0.72)
            };
            renderer.fill_quad(
                Quad {
                    bounds: Rectangle {
                        x: left + width * ratio - 1.0,
                        y: mark_top,
                        width: 2.0,
                        height: 8.0,
                    },
                    border: Border {
                        radius: 2.0.into(),
                        ..Default::default()
                    },
                    shadow: Shadow {
                        color: Color::from_rgba(0.0, 0.0, 0.0, 0.40),
                        offset: Vector::ZERO,
                        blur_radius: 3.0,
                    },
                    snap: false,
                },
                Background::Color(color),
            );
        }

        // Frosted white pill at rest → clear swollen lens while dragged.
        let (rest_w, rest_h) = if self.compact { (14.0, 9.0) } else { (20.0, 12.0) };
        let (open_w, open_h) = if self.compact { (22.0, 14.0) } else { (34.0, 20.0) };
        let lens = state.lens;
        let hover_lift = if state.hovered {
            1.0 + 0.08 * (1.0 - lens).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let thumb_w = (rest_w + (open_w - rest_w) * lens) * hover_lift;
        let thumb_h = (rest_h + (open_h - rest_h) * lens) * hover_lift;
        let thumb_x = left + width * self.value;
        let frost_alpha = (0.94 - 0.78 * lens).clamp(0.14, 0.96);
        let rim = Color {
            r: 1.0 + (self.active_color.r - 1.0) * lens,
            g: 1.0 + (self.active_color.g - 1.0) * lens,
            b: 1.0 + (self.active_color.b - 1.0) * lens,
            a: 0.78 - 0.28 * lens,
        };
        renderer.fill_quad(
            Quad {
                bounds: Rectangle {
                    x: thumb_x - thumb_w * 0.5,
                    y: cy - thumb_h * 0.5,
                    width: thumb_w,
                    height: thumb_h,
                },
                border: Border {
                    color: rim,
                    width: 1.0 + 0.35 * lens,
                    radius: (thumb_h * 0.5).into(),
                },
                // Soft contact shadow under the thumb.
                shadow: Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, 0.28),
                    offset: Vector::new(0.0, 2.0),
                    blur_radius: 5.0,
                },
                snap: false,
            },
            Background::Color(Color::from_rgba(1.0, 1.0, 1.0, frost_alpha)),
        );
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<SliderState>();
        let bounds = layout.bounds();
        let position = cursor.position_over(bounds);

        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if state.dragging {
                    if let Some(pos) = cursor.position() {
                        let v = self.value_at(bounds, pos.x);
                        shell.publish((self.on_change)(v));
                    }
                } else {
                    state.hovered = cursor.is_over(bounds);
                    let hover_v = position.map(|pos| self.value_at(bounds, pos.x));
                    if let Some(on_hover) = &self.on_hover {
                        let changed = match (hover_v, state.last_hover) {
                            (Some(a), Some(b)) => (a - b).abs() > HOVER_EPSILON,
                            (None, None) => false,
                            _ => true,
                        };
                        if changed {
                            state.last_hover = hover_v;
                            shell.publish(on_hover(hover_v));
                        }
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(pos) = position {
                    state.dragging = true;
                    state.retarget_lens(true);
                    shell.capture_event();
                    shell.request_redraw();
                    shell.publish((self.on_change)(self.value_at(bounds, pos.x)));
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if state.dragging {
                    state.dragging = false;
                    state.retarget_lens(false);
                    shell.capture_event();
                    shell.request_redraw();
                    if let Some(message) = &self.on_release {
                        shell.publish(message.clone());
                    }
                }
            }
            Event::Mouse(mouse::Event::CursorLeft) => {
                state.hovered = false;
                if let Some(on_hover) = &self.on_hover {
                    if state.last_hover.take().is_some() {
                        shell.publish(on_hover(None));
                    }
                }
            }
            Event::Window(window::Event::Unfocused) => {
                state.hovered = false;
                if state.dragging {
                    state.dragging = false;
                    state.retarget_lens(false);
                    shell.request_redraw();
                }
                if let Some(on_hover) = &self.on_hover {
                    if state.last_hover.take().is_some() {
                        shell.publish(on_hover(None));
                    }
                }
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                if state.tick_lens(*now) {
                    shell.request_redraw();
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
}

impl<'a> From<PeekLiquidSlider<'a>> for Element<'a, Message> {
    fn from(slider: PeekLiquidSlider<'a>) -> Self {
        Element::new(slider)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::renderer::Headless;
    use iced::Point;

    struct DummyClipboard;
    impl Clipboard for DummyClipboard {
        fn read(&self, _: iced::advanced::clipboard::Kind) -> Option<String> {
            None
        }
        fn write(&mut self, _: iced::advanced::clipboard::Kind, _: String) {}
    }

    fn headless_renderer() -> iced::Renderer {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(iced::Renderer::new(iced::Font::DEFAULT, 16.0.into(), Some("tiny-skia")))
            .expect("tiny-skia renderer")
    }

    /// Lays `slider` out at `width` and feeds it `events`, returning the published messages
    /// together with the widget tree (so callers can inspect the internal state).
    fn pump(
        slider: PeekLiquidSlider<'_>,
        width: f32,
        events: &[(Event, Point)],
    ) -> (Vec<Message>, Tree) {
        let renderer = headless_renderer();
        let mut el: Element<Message> = slider.into();
        let mut tree = Tree::new(el.as_widget());
        let node = el.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(width, 48.0)),
        );
        let layout = Layout::new(&node);
        let bounds = layout.bounds();
        let mut msgs = Vec::new();
        let mut clipboard = DummyClipboard;
        for (event, at) in events {
            let mut shell = Shell::new(&mut msgs);
            el.as_widget_mut().update(
                &mut tree,
                event,
                layout,
                iced::mouse::Cursor::Available(*at),
                &renderer,
                &mut clipboard,
                &mut shell,
                &bounds,
            );
        }
        (msgs, tree)
    }

    #[test]
    fn press_drag_release_emit_preview_then_commit() {
        // Track spans x = 24 .. 856 (832 px) inside an 880 px widget.
        let quarter = Point::new(24.0 + 832.0 * 0.25, 24.0);
        let three_quarter = Point::new(24.0 + 832.0 * 0.75, 24.0);
        let slider = PeekLiquidSlider::new(0.0, |_| Message::PlayerSeekPreview(0))
            .inset(24.0)
            .height(48.0)
            .on_release(Message::PlayerSeekCommit);
        let (msgs, tree) = pump(
            slider,
            880.0,
            &[
                (Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)), quarter),
                (Event::Mouse(mouse::Event::CursorMoved { position: three_quarter }), three_quarter),
                (Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)), three_quarter),
            ],
        );
        assert!(
            matches!(msgs.as_slice(), [Message::PlayerSeekPreview(_), Message::PlayerSeekPreview(_), Message::PlayerSeekCommit]),
            "press preview, drag preview, then commit; got {msgs:?}"
        );
        assert!(!tree.state.downcast_ref::<SliderState>().dragging);
    }

    #[test]
    fn release_outside_still_commits_and_clears_drag() {
        let inside = Point::new(24.0 + 100.0, 24.0);
        let slider = PeekLiquidSlider::new(0.0, |_| Message::PlayerSeekPreview(0))
            .inset(24.0)
            .on_release(Message::PlayerSeekCommit);
        let (msgs, tree) = pump(
            slider,
            400.0,
            &[
                (Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)), inside),
                (Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)), Point::new(-300.0, 400.0)),
            ],
        );
        assert!(matches!(msgs.as_slice(), [Message::PlayerSeekPreview(_), Message::PlayerSeekCommit]));
        assert!(!tree.state.downcast_ref::<SliderState>().dragging);
    }

    #[test]
    fn hover_reports_position_once_per_spot_and_clears_on_leave() {
        // Track spans x = 24 .. 400 (376 px) inside a 424 px widget; half-way = 188 px → 500 ms of 1000 ms.
        let half = Point::new(24.0 + 188.0, 10.0);
        let slider = PeekLiquidSlider::new(0.0, |_| Message::PlayerWakeHud)
            .inset(24.0)
            .height(48.0)
            .on_hover(|v| Message::PlayerSeekHover(v.map(|r| (r * 1000.0).round() as u64)));
        let (msgs, _) = pump(
            slider,
            424.0,
            &[
                (Event::Mouse(mouse::Event::CursorMoved { position: half }), half),
                // Same x, different y → same normalized position: no duplicate.
                (Event::Mouse(mouse::Event::CursorMoved { position: Point::new(half.x, 11.0) }), Point::new(half.x, 11.0)),
                (Event::Mouse(mouse::Event::CursorLeft), Point::new(-40.0, -40.0)),
                (Event::Mouse(mouse::Event::CursorLeft), Point::new(-40.0, -40.0)),
            ],
        );
        assert!(
            matches!(msgs.as_slice(), [Message::PlayerSeekHover(Some(ms)), Message::PlayerSeekHover(None)] if *ms == 500),
            "got {msgs:?}"
        );
    }

    #[test]
    fn value_at_clamps_outside_track() {
        let slider = PeekLiquidSlider::new(0.5, |_| Message::PlayerWakeHud).inset(24.0);
        let bounds = Rectangle {
            x: 100.0,
            y: 0.0,
            width: 200.0,
            height: 48.0,
        };
        assert_eq!(slider.value_at(bounds, -50.0), 0.0);
        assert_eq!(slider.value_at(bounds, 124.0), 0.0);
        assert!((slider.value_at(bounds, 200.0) - 76.0 / 152.0).abs() < 1e-6);
        assert_eq!(slider.value_at(bounds, 999.0), 1.0);
    }
}
