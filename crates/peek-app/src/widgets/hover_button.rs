//! Unified micro-elastic hover & press scale wrapper (`H1`) for buttons, pills, and medallions.
//! Uses self-contained widget state + native `iced_wgpu` `Transformation` with zero idle redraws.
//! `magnetic(max_offset)` opts a button into `PeekMagneticButton` parity (the control drifts up to
//! `max_offset` px towards the pointer); it is off by default so existing buttons are unchanged.

use std::time::Instant;

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Renderer as _};
use iced::advanced::widget::{self, Tree, Widget};
use iced::advanced::{Clipboard, Shell};
use iced::mouse;
use iced::window;
use iced::{Element, Event, Length, Rectangle, Size, Transformation, Vector};

use crate::messages::Message;

#[derive(Debug, Clone, Copy)]
struct HoverState {
    scale: f32,
    velocity: f32,
    target: f32,
    hovered: bool,
    pressed: bool,
    last_tick: Option<Instant>,
    /// Current / target magnetic drift towards the pointer (px).
    offset: Vector,
    offset_target: Vector,
}

impl Default for HoverState {
    fn default() -> Self {
        Self {
            scale: 1.0,
            velocity: 0.0,
            target: 1.0,
            hovered: false,
            pressed: false,
            last_tick: None,
            offset: Vector::ZERO,
            offset_target: Vector::ZERO,
        }
    }
}

/// Euclidean length (iced's `Vector` has no `length()`).
fn vlen(v: Vector) -> f32 {
    (v.x * v.x + v.y * v.y).sqrt()
}

impl HoverState {
    const OMEGA: f32 = 28.0;
    const ZETA: f32 = 0.82;

    fn set_target(&mut self, next: f32, shell: &mut Shell<'_, Message>) {
        if (self.target - next).abs() > 0.0005 {
            self.target = next;
            if self.last_tick.is_none() {
                self.last_tick = Some(Instant::now());
            }
            shell.request_redraw();
        }
    }

    fn set_offset_target(&mut self, next: Vector, shell: &mut Shell<'_, Message>) {
        if vlen(self.offset_target - next) > 0.05 {
            self.offset_target = next;
            if self.last_tick.is_none() {
                self.last_tick = Some(Instant::now());
            }
            shell.request_redraw();
        }
    }

    fn is_settled(&self) -> bool {
        (self.scale - self.target).abs() < 0.001
            && self.velocity.abs() < 0.002
            && vlen(self.offset - self.offset_target) < 0.05
    }

    fn tick(&mut self, now: Instant) -> bool {
        let dt = self
            .last_tick
            .map(|prev| now.duration_since(prev).as_secs_f32().clamp(0.001, 0.05))
            .unwrap_or(1.0 / 60.0);
        self.last_tick = Some(now);

        let steps = ((dt * 240.0).ceil() as usize).clamp(2, 16);
        let sub = dt / steps as f32;
        for _ in 0..steps {
            let x = self.scale - self.target;
            let acc = -Self::OMEGA * Self::OMEGA * x - 2.0 * Self::ZETA * Self::OMEGA * self.velocity;
            self.velocity += acc * sub;
            self.scale += self.velocity * sub;
        }
        // Magnetic drift trails the pointer with a ~180ms settle (`PeekMagneticButton`).
        let blend = 1.0 - (-dt * 22.0).exp();
        self.offset = self.offset + (self.offset_target - self.offset) * blend;
        if self.is_settled() {
            self.scale = self.target;
            self.velocity = 0.0;
            self.offset = self.offset_target;
            self.last_tick = None;
            false
        } else {
            true
        }
    }
}

pub struct PeekHoverButton<'a> {
    hover_scale: f32,
    press_scale: f32,
    max_offset: f32,
    content: Element<'a, Message>,
}

impl<'a> PeekHoverButton<'a> {
    pub fn new(content: impl Into<Element<'a, Message>>) -> Self {
        Self {
            hover_scale: 1.035,
            press_scale: 0.965,
            max_offset: 0.0,
            content: content.into(),
        }
    }

    #[allow(dead_code)]
    pub fn scales(mut self, hover: f32, press: f32) -> Self {
        self.hover_scale = hover;
        self.press_scale = press;
        self
    }

    /// `PeekMagneticButton` parity: while hovered the button drifts at most `max_offset` px
    /// towards the pointer and springs back on leave.
    #[allow(dead_code)]
    pub fn magnetic(mut self, max_offset: f32) -> Self {
        self.max_offset = max_offset.max(0.0);
        self
    }
}

impl Widget<Message, iced::Theme, iced::Renderer> for PeekHoverButton<'_> {
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<HoverState>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(HoverState::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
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
        let state = tree.state.downcast_ref::<HoverState>();
        if (state.scale - 1.0).abs() > 0.001 || vlen(state.offset) > 0.01 {
            let bounds = layout.bounds();
            let cx = bounds.x + bounds.width * 0.5;
            let cy = bounds.y + bounds.height * 0.5;
            let t = Transformation::translate(cx + state.offset.x, cy + state.offset.y)
                * Transformation::scale(state.scale)
                * Transformation::translate(-cx, -cy);
            renderer.with_transformation(t, |renderer| {
                self.content.as_widget().draw(
                    &tree.children[0],
                    renderer,
                    theme,
                    style,
                    layout,
                    cursor,
                    viewport,
                );
            });
        } else {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout,
                cursor,
                viewport,
            );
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
        let state = tree.state.downcast_mut::<HoverState>();
        let bounds = layout.bounds();
        let over = cursor.is_over(bounds);

        match event {
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                state.hovered = over;
                let drift = if over && self.max_offset > 0.0 {
                    let hw = (bounds.width * 0.5).max(1.0);
                    let hh = (bounds.height * 0.5).max(1.0);
                    let dx = (position.x - (bounds.x + hw)) / hw;
                    let dy = (position.y - (bounds.y + hh)) / hh;
                    let mut v = Vector::new(dx, dy) * self.max_offset;
                    let len = vlen(v);
                    if len.is_finite() && len > self.max_offset {
                        v = v * (self.max_offset / len);
                    } else if !len.is_finite() {
                        v = Vector::ZERO;
                    }
                    v
                } else {
                    Vector::ZERO
                };
                state.set_offset_target(drift, shell);
            }
            Event::Mouse(mouse::Event::CursorLeft)
            | Event::Window(window::Event::Unfocused) => {
                state.hovered = false;
                state.pressed = false;
                state.set_offset_target(Vector::ZERO, shell);
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if over {
                    state.pressed = true;
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                state.pressed = false;
                state.hovered = over;
                if !over {
                    state.set_offset_target(Vector::ZERO, shell);
                }
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                if !state.is_settled() && state.tick(*now) {
                    shell.request_redraw();
                }
            }
            _ => {}
        }

        let desired = if state.pressed {
            self.press_scale
        } else if state.hovered {
            self.hover_scale
        } else {
            1.0
        };
        state.set_target(desired, shell);

        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: iced::Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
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
        self.content.as_widget_mut().operate(
            &mut tree.children[0],
            layout,
            renderer,
            operation,
        );
    }
}

impl<'a> From<PeekHoverButton<'a>> for Element<'a, Message> {
    fn from(btn: PeekHoverButton<'a>) -> Self {
        Element::new(btn)
    }
}

pub fn hover_btn<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    PeekHoverButton::new(content).into()
}
