//! First-visible entrance, independent of image download and widget-tree reuse.
use crate::messages::Message;
use iced::advanced::{
    layout::{self, Layout},
    renderer::{self, Renderer as _},
    widget::{self, Tree, Widget},
    Clipboard, Shell,
};
use iced::{mouse, window, Element, Event, Length, Rectangle, Size, Transformation, Vector};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Debug, Default)]
struct Seen {
    starts: HashMap<String, Instant>,
    frame: Option<Instant>,
    ordinal: u32,
    visible_frame: Option<Instant>,
    visible: Vec<(String, Rectangle)>,
}
#[derive(Debug, Clone, Default)]
pub struct RevealBook(Arc<Mutex<Seen>>);
impl RevealBook {
    pub fn clear(&self) {
        *self.0.lock().unwrap() = Seen::default();
    }
    fn observe(&self, key: &str, bounds: Rectangle, viewport: Rectangle, now: Instant) {
        let mut seen = self.0.lock().unwrap();
        if seen.visible_frame != Some(now) {
            seen.visible_frame = Some(now);
            seen.visible.clear();
        }
        if bounds.intersection(&viewport).is_some() {
            seen.visible.push((key.to_owned(), bounds));
        }
    }
    pub fn first_visible(&self, prefix: &str) -> Option<String> {
        self.0
            .lock()
            .unwrap()
            .visible
            .iter()
            .filter(|(key, _)| key.starts_with(prefix))
            .min_by(|(_, a), (_, b)| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)))
            .map(|(key, _)| key[prefix.len()..].to_owned())
    }
    fn start(&self, key: &str, now: Instant, stagger: bool) -> Instant {
        let mut seen = self.0.lock().unwrap();
        if let Some(start) = seen.starts.get(key) {
            return *start;
        }
        if seen.frame != Some(now) {
            seen.frame = Some(now);
            seen.ordinal = 0;
        }
        let delay = if stagger {
            let n = seen.ordinal;
            seen.ordinal += 1;
            (n * 42).min(210)
        } else {
            0
        };
        let start = now + Duration::from_millis(delay as u64);
        seen.starts.insert(key.into(), start);
        start
    }
}

fn progress(start: Instant, now: Instant, cover: bool) -> f32 {
    let duration = if cover { 0.24 } else { 0.44 };
    let t = now.saturating_duration_since(start).as_secs_f32() / duration;
    if t >= 1.0 {
        return 1.0;
    }
    if t <= 0.0 {
        return 0.0;
    }
    // Invert CSS cubic-bezier(.16, 1, .3, 1) in f64. The factored Y
    // polynomial stays monotone even in the very flat final frames.
    let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
    for _ in 0..24 {
        let u = (lo + hi) * 0.5;
        let x = 3.0 * (1.0 - u).powi(2) * u * 0.16 + 3.0 * (1.0 - u) * u * u * 0.3 + u * u * u;
        if x < t as f64 {
            lo = u;
        } else {
            hi = u;
        }
    }
    (1.0 - (1.0 - (lo + hi) * 0.5).powi(3)) as f32
}
fn visible(bounds: Rectangle, viewport: Rectangle) -> bool {
    bounds
        .intersection(&viewport)
        .is_some_and(|r| r.area() >= bounds.area() * 0.12)
}
#[derive(Default)]
struct State {
    key: String,
    progress: f32,
    layer: Option<peek_gpu::content_opacity::Layer>,
}
pub struct CardReveal<'a> {
    content: Element<'a, Message>,
    book: RevealBook,
    key: String,
    cover: bool,
}
impl<'a> CardReveal<'a> {
    pub fn new(book: &RevealBook, key: String, content: impl Into<Element<'a, Message>>) -> Self {
        Self {
            content: content.into(),
            book: book.clone(),
            key,
            cover: false,
        }
    }
    pub fn cover(mut self) -> Self {
        self.cover = true;
        self
    }
    fn transform(&self, bounds: Rectangle, progress: f32) -> Transformation {
        let center = bounds.center();
        let scale = if self.cover {
            1.0
        } else {
            0.975 + 0.025 * progress
        };
        let y = if self.cover {
            0.0
        } else {
            20.0 * (1.0 - progress)
        };
        Transformation::translate(center.x, center.y + y)
            * Transformation::scale(scale)
            * Transformation::translate(-center.x, -center.y)
    }
}
impl Widget<Message, iced::Theme, iced::Renderer> for CardReveal<'_> {
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<State>()
    }
    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(State::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if state.key != self.key {
            *state = State {
                key: self.key.clone(),
                ..Default::default()
            };
        }
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        if state.progress == 0.0 {
            return;
        }
        let transform = self.transform(layout.bounds(), state.progress);
        let draw = |r: &mut iced::Renderer| {
            r.with_transformation(transform, |r| {
                self.content.as_widget().draw(
                    &tree.children[0],
                    r,
                    theme,
                    style,
                    layout,
                    cursor * transform.inverse(),
                    &(*viewport * transform.inverse()),
                )
            })
        };
        if let Some(layer) = &state.layer {
            let b = layout.bounds();
            let area = Rectangle {
                x: b.x - 26.0,
                y: b.y - 26.0,
                width: b.width + 52.0,
                height: b.height + 72.0,
            };
            peek_gpu::content_opacity::draw(renderer, *viewport, area, state.progress, layer, draw);
        } else {
            draw(renderer);
        }
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        // iced may reuse a row slot for a different media item after filtering.
        if state.key != self.key {
            *state = State {
                key: self.key.clone(),
                ..Default::default()
            };
        }
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            if !self.cover {
                self.book
                    .observe(&self.key, layout.bounds(), *viewport, *now);
            }
            if visible(layout.bounds(), *viewport) {
                let start = self.book.start(&self.key, *now, !self.cover);
                state.progress = progress(start, *now, self.cover);
                if state.progress < 1.0 {
                    state.layer.get_or_insert_with(Default::default);
                    shell.request_redraw();
                } else {
                    state.layer = None;
                }
            }
        }
        let p = state.progress;
        let inverse = self.transform(layout.bounds(), p).inverse();
        let input = matches!(
            event,
            Event::Mouse(_) | Event::Touch(_) | Event::Keyboard(_) | Event::InputMethod(_)
        );
        if p == 0.0 && input {
            return;
        }
        let mapped = match event {
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                Event::Mouse(mouse::Event::CursorMoved {
                    position: *position * inverse,
                })
            }
            Event::Touch(iced::touch::Event::FingerPressed { id, position }) => {
                Event::Touch(iced::touch::Event::FingerPressed {
                    id: *id,
                    position: *position * inverse,
                })
            }
            Event::Touch(iced::touch::Event::FingerMoved { id, position }) => {
                Event::Touch(iced::touch::Event::FingerMoved {
                    id: *id,
                    position: *position * inverse,
                })
            }
            Event::Touch(iced::touch::Event::FingerLifted { id, position }) => {
                Event::Touch(iced::touch::Event::FingerLifted {
                    id: *id,
                    position: *position * inverse,
                })
            }
            Event::Touch(iced::touch::Event::FingerLost { id, position }) => {
                Event::Touch(iced::touch::Event::FingerLost {
                    id: *id,
                    position: *position * inverse,
                })
            }
            _ => event.clone(),
        };
        let mut messages = Vec::new();
        let mut child_shell = Shell::new(&mut messages);
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            &mapped,
            layout,
            cursor * inverse,
            renderer,
            clipboard,
            &mut child_shell,
            &(*viewport * inverse),
        );
        let scale = if self.cover { 1.0 } else { 0.975 + 0.025 * p };
        shell.merge(child_shell, |message| match message {
            Message::OpenDetail(item, Some(mut anchor)) => {
                anchor.offset = anchor.offset * scale;
                anchor.size = anchor.size * scale;
                Message::OpenDetail(item, Some(anchor))
            }
            other => other,
        });
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        let p = tree.state.downcast_ref::<State>().progress;
        if p == 0.0 {
            return mouse::Interaction::None;
        }
        let inverse = self.transform(layout.bounds(), p).inverse();
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor * inverse,
            &(*viewport * inverse),
            renderer,
        )
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        op: &mut dyn widget::Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, op);
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}
impl<'a> From<CardReveal<'a>> for Element<'a, Message> {
    fn from(value: CardReveal<'a>) -> Self {
        Element::new(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_visible_staggers_caps_and_never_restarts() {
        let book = RevealBook::default();
        let now = Instant::now();
        for i in 0..12 {
            assert_eq!(
                book.start(&i.to_string(), now, true)
                    .duration_since(now)
                    .as_millis(),
                (i * 42).min(210)
            );
        }
        assert_eq!(book.start("0", now + Duration::from_secs(2), true), now);
        assert_eq!(
            book.start("new-page", now + Duration::from_secs(2), true),
            now + Duration::from_secs(2)
        );
        assert_eq!(progress(now, now + Duration::from_millis(440), false), 1.0);
    }
    #[test]
    fn offscreen_does_not_start_and_curve_has_no_overshoot() {
        let b = Rectangle::new(iced::Point::ORIGIN, Size::new(100.0, 200.0));
        assert!(!visible(b, Rectangle { y: 190.0, ..b }));
        assert!(visible(b, Rectangle { y: 170.0, ..b }));
        let now = Instant::now();
        let mut prev = 0.0;
        for ms in 0..700 {
            let p = progress(now, now + Duration::from_millis(ms), false);
            assert!((prev..=1.0).contains(&p));
            prev = p;
        }
    }
    #[test]
    fn visible_anchor_uses_actual_clipping_and_only_the_latest_frame() {
        let book = RevealBook::default();
        let now = Instant::now();
        let viewport = Rectangle::new(iced::Point::ORIGIN, Size::new(600.0, 400.0));
        let card = Rectangle::new(iced::Point::new(20.0, -150.0), Size::new(180.0, 300.0));
        book.observe("library/grid/partly-visible", card, viewport, now);
        book.observe(
            "library/grid/next-row",
            Rectangle { y: 180.0, ..card },
            viewport,
            now,
        );
        book.observe(
            "library/grid/offscreen",
            Rectangle { y: -400.0, ..card },
            viewport,
            now,
        );
        assert_eq!(
            book.first_visible("library/grid/").as_deref(),
            Some("partly-visible")
        );
        book.observe(
            "home/grid/other",
            card,
            viewport,
            now + Duration::from_millis(16),
        );
        assert!(book.first_visible("library/grid/").is_none());
    }
}
