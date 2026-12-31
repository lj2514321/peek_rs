//! Velocity-continuous spring scroll interceptor + elastic rubber-band overscroll translation.
//! Wraps an `iced::widget::scrollable` without changing its layout node or scrollbar dragging.

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Renderer as _};
use iced::advanced::widget::{self, Tree, Widget};
use iced::advanced::{Clipboard, Shell};
use iced::mouse;
use iced::{Element, Event, Length, Rectangle, Size, Transformation};

use crate::messages::Message;
use crate::motion::ScrollAxis;

pub struct SmoothScrollArea<'a> {
    scroll_id: &'static str,
    axis: ScrollAxis,
    overscroll: f32,
    enabled: bool,
    shift_held: bool,
    content: Element<'a, Message>,
}

impl<'a> SmoothScrollArea<'a> {
    pub fn vertical(
        scroll_id: &'static str,
        overscroll: f32,
        enabled: bool,
        shift_held: bool,
        content: impl Into<Element<'a, Message>>,
    ) -> Self {
        Self {
            scroll_id,
            axis: ScrollAxis::Vertical,
            overscroll,
            enabled,
            shift_held,
            content: content.into(),
        }
    }

    pub fn horizontal(
        scroll_id: &'static str,
        overscroll: f32,
        enabled: bool,
        shift_held: bool,
        content: impl Into<Element<'a, Message>>,
    ) -> Self {
        Self {
            scroll_id,
            axis: ScrollAxis::Horizontal,
            overscroll,
            enabled,
            shift_held,
            content: content.into(),
        }
    }
}

impl Widget<Message, iced::Theme, iced::Renderer> for SmoothScrollArea<'_> {
    fn tag(&self) -> widget::tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> widget::tree::State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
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
        self.content.as_widget_mut().layout(tree, renderer, limits)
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
        if self.overscroll.abs() > 0.05 {
            let (ox, oy) = match self.axis {
                ScrollAxis::Vertical => (0.0, self.overscroll),
                ScrollAxis::Horizontal => (self.overscroll, 0.0),
            };
            let clip = layout.bounds().intersection(viewport).unwrap_or(*viewport);
            if std::env::var_os("PEEK_DEBUG_SCROLL").is_some() {
                eprintln!(
                    "[scroll_draw] id={} axis={:?} overscroll={:.2} clip={:?}",
                    self.scroll_id, self.axis, self.overscroll, clip
                );
            }
            renderer.with_layer(clip, |renderer| {
                renderer.with_transformation(Transformation::translate(ox, oy), |renderer| {
                    self.content.as_widget().draw(
                        tree, renderer, theme, style, layout, cursor, viewport,
                    );
                });
            });
        } else {
            self.content
                .as_widget()
                .draw(tree, renderer, theme, style, layout, cursor, viewport);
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
        if let Event::Mouse(mouse::Event::WheelScrolled { delta }) = event {
            if self.enabled && cursor.is_over(layout.bounds()) {
                let (raw_dx, raw_dy, is_wheel) = match *delta {
                    mouse::ScrollDelta::Lines { x, y } => (-x * 52.0, -y * 52.0, true),
                    mouse::ScrollDelta::Pixels { x, y } => {
                        (-x, -y, x.abs().max(y.abs()) >= 12.0)
                    }
                };
                let vp_size = layout.bounds().size();
                let content_size = layout
                    .children()
                    .next()
                    .map(|c| c.bounds().size())
                    .unwrap_or(vp_size);

                match self.axis {
                    ScrollAxis::Horizontal => {
                        let wants_h = raw_dx.abs() > 0.01 || (self.shift_held && raw_dy.abs() > 0.01);
                        if wants_h {
                            let max_extent = (content_size.width - vp_size.width).max(0.0);
                            if max_extent > 1.0 {
                                let delta_px = if raw_dx.abs() > 0.01 { raw_dx } else { raw_dy };
                                shell.publish(Message::SmoothScrollWheel {
                                    id: self.scroll_id,
                                    axis: ScrollAxis::Horizontal,
                                    delta_px,
                                    max_extent,
                                    is_wheel,
                                });
                                shell.capture_event();
                            }
                        }
                        // Never pass WheelScrolled into horizontal scrollable so vertical wheel
                        // bubbles cleanly up to main_scroll.
                        return;
                    }
                    ScrollAxis::Vertical => {
                        if raw_dx.abs() > raw_dy.abs() * 1.1 || self.shift_held {
                            self.content.as_widget_mut().update(
                                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
                            );
                            if shell.is_event_captured() {
                                return;
                            }
                        }
                        if raw_dy.abs() > 0.01 {
                            let max_extent = (content_size.height - vp_size.height).max(0.0);
                            if max_extent > 1.0 {
                                shell.publish(Message::SmoothScrollWheel {
                                    id: self.scroll_id,
                                    axis: ScrollAxis::Vertical,
                                    delta_px: raw_dy,
                                    max_extent,
                                    is_wheel,
                                });
                                shell.capture_event();
                            }
                        }
                        return;
                    }
                }
            }
        }

        self.content.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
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
        self.content
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: iced::Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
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
            .operate(tree, layout, renderer, operation);
    }
}

impl<'a> From<SmoothScrollArea<'a>> for Element<'a, Message> {
    fn from(area: SmoothScrollArea<'a>) -> Self {
        Element::new(area)
    }
}

/// Translates scrollable inner content strictly for elastic rubber-band overscroll
/// so the outer `scrollable` clip and scrollbar thumb remain cleanly anchored.
pub struct OverscrollTranslate<'a> {
    dx: f32,
    dy: f32,
    content: Element<'a, Message>,
}

impl<'a> OverscrollTranslate<'a> {
    pub fn vertical(dy: f32, content: impl Into<Element<'a, Message>>) -> Self {
        Self {
            dx: 0.0,
            dy,
            content: content.into(),
        }
    }

    pub fn horizontal(dx: f32, content: impl Into<Element<'a, Message>>) -> Self {
        Self {
            dx,
            dy: 0.0,
            content: content.into(),
        }
    }
}

impl Widget<Message, iced::Theme, iced::Renderer> for OverscrollTranslate<'_> {
    fn tag(&self) -> widget::tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> widget::tree::State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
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
        self.content.as_widget_mut().layout(tree, renderer, limits)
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
        if self.dx.abs() > 0.05 || self.dy.abs() > 0.05 {
            if std::env::var_os("PEEK_DEBUG_SCROLL").is_some() {
                eprintln!(
                    "[overscroll_translate] dx={:.2} dy={:.2} bounds={:?} viewport={:?}",
                    self.dx,
                    self.dy,
                    layout.bounds(),
                    viewport
                );
            }
            renderer.with_transformation(Transformation::translate(self.dx, self.dy), |renderer| {
                self.content.as_widget().draw(
                    tree, renderer, theme, style, layout, cursor, viewport,
                );
            });
        } else {
            self.content
                .as_widget()
                .draw(tree, renderer, theme, style, layout, cursor, viewport);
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
        self.content.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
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
        self.content
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: iced::Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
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
            .operate(tree, layout, renderer, operation);
    }
}

impl<'a> From<OverscrollTranslate<'a>> for Element<'a, Message> {
    fn from(t: OverscrollTranslate<'a>) -> Self {
        Element::new(t)
    }
}
