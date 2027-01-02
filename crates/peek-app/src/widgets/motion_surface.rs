//! Presentation transforms, clipped disclosure, height changes and exit input isolation.
//! Hit testing uses the same inverse transform as drawing.

use std::time::Instant;

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Renderer as _};
use iced::advanced::widget::{self, Tree, Widget};
use iced::advanced::{Clipboard, Shell};
use iced::{Element, Event, Length, Rectangle, Size, Transformation, Vector, mouse, window};

use crate::messages::Message;
use crate::ui_motion::{DISCLOSURE, SearchAnchor, Tween};

#[derive(Debug)]
struct SurfaceState {
    height: Option<Tween>,
    resize_key: usize,
    interactive: bool,
    touch: Option<iced::touch::Finger>,
}

pub struct MotionSurface<'a> {
    content: Element<'a, Message>,
    offset: Vector,
    scale: f32,
    reveal: f32,
    interactive: bool,
    barrier: bool,
    resize: bool,
    anchor_menu: bool,
    barrier_top: f32,
    menu_keys: bool,
    resize_key: usize,
    genie: Option<(f32, SearchAnchor)>,
}

impl<'a> MotionSurface<'a> {
    pub fn new(content: impl Into<Element<'a, Message>>) -> Self {
        Self {
            content: content.into(),
            offset: Vector::ZERO,
            scale: 1.0,
            reveal: 1.0,
            interactive: true,
            barrier: false,
            resize: false,
            anchor_menu: false,
            barrier_top: 0.0,
            menu_keys: false,
            resize_key: 0,
            genie: None,
        }
    }
    pub fn translate(mut self, x: f32, y: f32) -> Self {
        self.offset = Vector::new(x, y);
        self
    }
    pub fn genie(mut self, progress: f32, anchor: SearchAnchor) -> Self {
        self.genie = Some((progress, anchor));
        self
    }
    pub fn scale(mut self, scale: f32) -> Self {
        self.scale = scale.max(0.01);
        self
    }
    pub fn reveal(mut self, reveal: f32) -> Self {
        self.reveal = reveal.clamp(0.0, 1.0);
        self
    }
    pub fn interactive(mut self, interactive: bool) -> Self {
        self.interactive = interactive;
        self
    }
    pub fn barrier(mut self) -> Self {
        self.barrier = true;
        self
    }
    pub fn barrier_below(mut self, top: f32) -> Self {
        self.barrier = true;
        self.barrier_top = top;
        self
    }
    pub fn menu_keys(mut self) -> Self {
        self.menu_keys = true;
        self
    }
    pub fn resize_on(mut self, key: usize) -> Self {
        self.resize = true;
        self.resize_key = key;
        self
    }
    pub fn menu_anchor(mut self) -> Self {
        self.anchor_menu = true;
        self
    }

    fn transform(&self, bounds: Rectangle) -> Transformation {
        let center = bounds.center();
        Transformation::translate(center.x + self.offset.x, center.y + self.offset.y)
            * Transformation::scale(self.scale)
            * Transformation::translate(-center.x, -center.y)
    }
}

fn is_input(event: &Event) -> bool {
    matches!(
        event,
        Event::Mouse(_) | Event::Keyboard(_) | Event::Touch(_) | Event::InputMethod(_)
    )
}

fn mapped_event(event: &Event, inverse: Transformation) -> Event {
    match event {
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
    }
}

impl Widget<Message, iced::Theme, iced::Renderer> for MotionSurface<'_> {
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<SurfaceState>()
    }
    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(SurfaceState {
            height: None,
            resize_key: self.resize_key,
            interactive: self.interactive,
            touch: None,
        })
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<SurfaceState>();
        if state.interactive && !self.interactive {
            tree.children = vec![Tree::new(&self.content)];
            state.touch = None;
        } else {
            tree.diff_children(std::slice::from_ref(&self.content));
        }
        tree.state.downcast_mut::<SurfaceState>().interactive = self.interactive;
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
        let child = self
            .content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        let natural = child.size();
        let state = tree.state.downcast_mut::<SurfaceState>();
        let height = if self.resize {
            let tween = state
                .height
                .get_or_insert_with(|| Tween::new(natural.height));
            if state.resize_key != self.resize_key {
                tween.retarget(natural.height, DISCLOSURE, Instant::now());
                state.resize_key = self.resize_key;
            } else if (tween.target() - natural.height).abs() > 0.5 {
                // A disclosure already animates its own height. Do not add another lagging tween.
                *tween = Tween::new(natural.height);
            }
            tween.value
        } else {
            natural.height
        };
        layout::Node::with_children(Size::new(natural.width, height * self.reveal), vec![child])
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
        let child = layout.children().next().expect("surface content");
        let transform = self.transform(child.bounds());
        let inverse = transform.inverse();
        let cursor = if self.interactive {
            cursor * inverse
        } else {
            mouse::Cursor::Unavailable
        };
        let draw = |renderer: &mut iced::Renderer, clip: Rectangle| {
            renderer.with_transformation(transform, |renderer| {
                self.content.as_widget().draw(
                    &tree.children[0],
                    renderer,
                    theme,
                    style,
                    child,
                    cursor,
                    &(clip * inverse),
                )
            });
        };
        if let Some((progress, anchor)) = &self.genie {
            let panel = child.bounds();
            let source = anchor.lock().ok().and_then(|anchor| *anchor).unwrap_or(Rectangle {
                x: panel.center_x() - 159.0,
                y: panel.y - 49.0,
                width: 318.0,
                height: 40.0,
            });
            peek_gpu::search_genie::draw(renderer, *viewport, panel, source, *progress, |renderer| {
                draw(renderer, *viewport)
            });
        } else if self.reveal < 1.0 || self.resize {
            if let Some(clip) = viewport.intersection(&layout.bounds()) {
                renderer.with_layer(clip, |renderer| draw(renderer, clip));
            }
        } else {
            draw(renderer, *viewport);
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
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            if let Some(height) = &mut tree.state.downcast_mut::<SurfaceState>().height {
                if self.resize && height.active() {
                    height.tick(*now);
                    shell.invalidate_layout();
                    if height.active() {
                        shell.request_redraw();
                    }
                }
            }
        }
        let visible = if self.reveal < 1.0 || self.resize {
            layout.bounds()
        } else {
            *viewport
        };
        let touch_was_owned = tree.state.downcast_ref::<SurfaceState>().touch.is_some();
        let touch_allowed = match event {
            Event::Touch(iced::touch::Event::FingerPressed { id, position }) => {
                let inside = visible.contains(*position)
                    && (self.barrier_top == 0.0
                        || position.y >= layout.bounds().y + self.barrier_top);
                if inside {
                    tree.state.downcast_mut::<SurfaceState>().touch = Some(*id);
                }
                inside
            }
            Event::Touch(iced::touch::Event::FingerMoved { id, .. }) => {
                tree.state.downcast_ref::<SurfaceState>().touch == Some(*id)
            }
            Event::Touch(
                iced::touch::Event::FingerLifted { id, .. }
                | iced::touch::Event::FingerLost { id, .. },
            ) => {
                let state = tree.state.downcast_mut::<SurfaceState>();
                let owned = state.touch == Some(*id);
                if owned {
                    state.touch = None;
                }
                owned
            }
            _ => true,
        };
        if (self.interactive || !is_input(event)) && touch_allowed {
            let child = layout.children().next().expect("surface content");
            let transform = self.transform(child.bounds());
            let inverse = transform.inverse();
            let bounds = if self.reveal < 1.0 || self.resize {
                layout.bounds()
            } else {
                *viewport
            };
            let cursor =
                if bounds.contains(cursor.position().unwrap_or(iced::Point::new(-1.0, -1.0))) {
                    cursor * inverse
                } else {
                    mouse::Cursor::Unavailable
                };
            let event = mapped_event(event, inverse);
            let mut messages = Vec::new();
            let mut child_shell = Shell::new(&mut messages);
            self.content.as_widget_mut().update(
                &mut tree.children[0],
                &event,
                child,
                cursor,
                renderer,
                clipboard,
                &mut child_shell,
                &(*viewport * inverse),
            );
            let anchor = child.bounds() * transform;
            shell.merge(child_shell, |message| match message {
                Message::SettingsOpenMenu(kind, _) if self.anchor_menu => {
                    Message::SettingsOpenMenu(kind, anchor)
                }
                Message::SettingsOpenMenu(kind, bounds) => {
                    Message::SettingsOpenMenu(kind, bounds * transform)
                }
                other => other,
            });
        }
        // A closing modal continues to consume input until its final presentation frame.
        if self.barrier && is_input(event) {
            if let Event::Keyboard(iced::keyboard::Event::KeyPressed { key, .. }) = event {
                use iced::keyboard::{Key, key::Named};
                match key {
                    Key::Named(Named::Escape) => shell.publish(Message::CloseOverlays),
                    Key::Named(Named::ArrowDown) if self.menu_keys && self.interactive => {
                        shell.publish(Message::SettingsMenuStep(1))
                    }
                    Key::Named(Named::ArrowUp) if self.menu_keys && self.interactive => {
                        shell.publish(Message::SettingsMenuStep(-1))
                    }
                    Key::Named(Named::Enter) if self.menu_keys && self.interactive => {
                        shell.publish(Message::SettingsMenuConfirm)
                    }
                    _ => {}
                }
                if self.barrier_top == 0.0 || matches!(key, Key::Named(Named::Escape)) {
                    shell.capture_event();
                }
            } else if matches!(event, Event::Keyboard(_) | Event::InputMethod(_)) {
                if self.barrier_top == 0.0 {
                    shell.capture_event();
                }
            } else if let Event::Touch(
                iced::touch::Event::FingerPressed { position, .. }
                | iced::touch::Event::FingerMoved { position, .. }
                | iced::touch::Event::FingerLifted { position, .. }
                | iced::touch::Event::FingerLost { position, .. },
            ) = event
            {
                if self.barrier_top == 0.0
                    || touch_was_owned
                    || position.y >= layout.bounds().y + self.barrier_top
                {
                    shell.capture_event();
                }
            } else if self.barrier_top == 0.0
                || cursor
                    .position()
                    .is_some_and(|p| p.y >= layout.bounds().y + self.barrier_top)
            {
                shell.capture_event();
            }
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if !self.interactive
            || ((self.reveal < 1.0 || self.resize) && !cursor.is_over(layout.bounds()))
        {
            return mouse::Interaction::None;
        }
        let child = layout.children().next().expect("surface content");
        let inverse = self.transform(child.bounds()).inverse();
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            child,
            cursor * inverse,
            &(*viewport * inverse),
            renderer,
        )
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        if !self.interactive
            || self.reveal < 0.999
            || self.scale != 1.0
            || self.offset != Vector::ZERO
        {
            return None;
        }
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout.children().next().expect("surface content"),
            renderer,
            viewport,
            translation,
        )
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        if self.interactive {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout.children().next().expect("surface content"),
                renderer,
                operation,
            );
        }
    }
}

impl<'a> From<MotionSurface<'a>> for Element<'a, Message> {
    fn from(surface: MotionSurface<'a>) -> Self {
        Element::new(surface)
    }
}

#[cfg(test)]
#[path = "motion_surface_tests.rs"]
mod tests;
