//! Search glass deforms around a fixed content layout, retaining spring velocity when
//! the closed button becomes a focused input. The real refract shader receives the
//! animated bounds directly; text, icons, hit targets and neighbouring chrome stay put.

use std::time::Instant;

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Renderer as _};
use iced::advanced::widget::{self, Tree, Widget};
use iced::advanced::{Clipboard, Shell};
use iced::widget::container;
use iced::widget::shader::Shader;
use iced::{Alignment, Element, Event, Length, Point, Rectangle, Size, mouse, window};

use crate::messages::Message;
use crate::motion::SpringAxis;
use crate::ui_motion::SearchAnchor;
use crate::theme::PeekPalette;
use crate::widgets::controls::RealGlassPillProgram;

#[derive(Debug)]
struct JellyState {
    x: SpringAxis,
    y: SpringAxis,
    pressed: bool,
    window_focused: bool,
    last_tick: Option<Instant>,
}

impl Default for JellyState {
    fn default() -> Self {
        Self {
            x: SpringAxis::new(1.0, 22.0, 0.34),
            y: SpringAxis::new(1.0, 26.0, 0.34),
            pressed: false,
            window_focused: true,
            last_tick: None,
        }
    }
}

impl JellyState {
    fn retarget(&mut self, hovered: bool, focused: bool) -> bool {
        let (x, y) = if self.window_focused && (focused || self.pressed) {
            (1.040, 1.130)
        } else if self.window_focused && hovered {
            (1.020, 1.065)
        } else {
            (1.0, 1.0)
        };
        let changed = self.x.target != x || self.y.target != y;
        self.x.set_target(x);
        self.y.set_target(y);
        changed
    }

    fn moving(&self) -> bool {
        !self.x.is_settled() || !self.y.is_settled()
    }

    fn tick(&mut self, now: Instant) {
        let dt = self.last_tick.map_or(1.0 / 60.0, |previous| {
            now.saturating_duration_since(previous).as_secs_f32()
        });
        self.x.tick(dt);
        self.y.tick(dt);
        self.last_tick = self.moving().then_some(now);
    }

    fn glass_bounds(&self, bounds: Rectangle) -> Rectangle {
        let width = bounds.width * self.x.value;
        let height = bounds.height * self.y.value;
        Rectangle {
            x: bounds.center_x() - width * 0.5,
            y: bounds.center_y() - height * 0.5,
            width,
            height,
        }
    }
}

#[derive(Default)]
struct FocusProbe(bool);

impl widget::Operation for FocusProbe {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn widget::Operation)) {
        operate(self);
    }

    fn focusable(
        &mut self,
        _: Option<&widget::Id>,
        _: Rectangle,
        state: &mut dyn widget::operation::Focusable,
    ) {
        self.0 |= state.is_focused();
    }
}

pub struct JellySearch<'a> {
    glass: Element<'a, Message>,
    content: Element<'a, Message>,
    anchor: Option<SearchAnchor>,
}

impl<'a> JellySearch<'a> {
    pub fn new(
        content: Element<'a, Message>,
        width: f32,
        palette: PeekPalette,
        opacity: f32,
    ) -> Self {
        let tint = palette.glass_tint;
        Self {
            anchor: None,
            glass: Shader::new(RealGlassPillProgram {
                slot: 1,
                // The primitive clamps this to the animated half-height, preserving
                // round ends throughout both stretch and rebound.
                radius: 40.0,
                bevel: 10.5,
                refract: 10.5,
                dispersion: 0.125,
                opacity: opacity.clamp(0.0, 1.0),
                is_light: palette.is_light,
                accent: [palette.accent.r, palette.accent.g, palette.accent.b, 0.34],
                base_tint: [tint.r, tint.g, tint.b, 0.30],
            })
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
            content: container(content)
                .width(Length::Fixed(width))
                .height(40.0)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .into(),
        }
    }

    pub fn anchor(mut self, anchor: SearchAnchor) -> Self {
        self.anchor = Some(anchor);
        self
    }
}

impl Widget<Message, iced::Theme, iced::Renderer> for JellySearch<'_> {
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<JellyState>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(JellyState::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.glass), Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.glass, &self.content]);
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
            .layout(&mut tree.children[1], renderer, limits)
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
        if let Some(anchor) = &self.anchor {
            if let Ok(mut anchor) = anchor.lock() {
                *anchor = Some(layout.bounds());
            }
        }
        let bounds = tree
            .state
            .downcast_ref::<JellyState>()
            .glass_bounds(layout.bounds());
        let glass_node = layout::Node::new(bounds.size()).move_to(Point::new(bounds.x, bounds.y));
        self.glass.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            Layout::new(&glass_node),
            cursor,
            viewport,
        );
        // Keep foreground quads (including keycaps) above the custom glass primitive.
        renderer.with_layer(*viewport, |renderer| {
            self.content.as_widget().draw(
                &tree.children[1],
                renderer,
                theme,
                style,
                layout,
                cursor,
                viewport,
            );
        });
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
        // Observe the resulting input focus, including keyboard focus and outside clicks.
        self.content.as_widget_mut().update(
            &mut tree.children[1],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        let mut focus = FocusProbe::default();
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[1], layout, renderer, &mut focus);

        let state = tree.state.downcast_mut::<JellyState>();
        let hovered = cursor.is_over(layout.bounds())
            && !matches!(event, Event::Mouse(mouse::Event::CursorLeft));
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                state.pressed = hovered;
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Mouse(mouse::Event::CursorLeft) => state.pressed = false,
            Event::Window(window::Event::Unfocused) => {
                state.window_focused = false;
                state.pressed = false;
            }
            Event::Window(window::Event::Focused) => state.window_focused = true,
            _ => {}
        }
        if state.retarget(hovered, focus.0) && state.last_tick.is_none() {
            state.last_tick = Some(Instant::now());
        }
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            state.tick(*now);
        }
        if state.moving() {
            shell.request_redraw();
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
        self.content.as_widget().mouse_interaction(
            &tree.children[1],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[1], layout, renderer, operation);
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
            &mut tree.children[1],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a> From<JellySearch<'a>> for Element<'a, Message> {
    fn from(search: JellySearch<'a>) -> Self {
        Element::new(search)
    }
}

#[cfg(test)]
mod tests;
