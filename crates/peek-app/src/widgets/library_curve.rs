//! Keep layout/scroll extents native while projecting the whole card surface.
//! The outer wrapper supplies the real viewport and widens only column culling;
//! each visible row stages its content before the GPU projects it back in place.
use crate::messages::Message;
use iced::advanced::{
    Clipboard, Shell,
    layout::{self, Layout},
    renderer::{self, Renderer as _},
    widget::{self, Tree, Widget},
};
use iced::{Element, Event, Length, Point, Rectangle, Size, Transformation, Vector, mouse, window};
use peek_gpu::library_curve::{self as gpu, Layer, Surface};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Default)]
pub struct Viewport(Rc<Cell<Rectangle>>);
impl Viewport {
    pub fn grid<'a>(&self, content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
        Element::new(Curve {
            content: content.into(),
            viewport: self.clone(),
            row_gap: None,
        })
    }
    pub fn row<'a>(
        &self,
        gap: f32,
        content: impl Into<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        Element::new(Curve {
            content: content.into(),
            viewport: self.clone(),
            row_gap: Some(gap),
        })
    }
}
#[derive(Default)]
struct State {
    layer: Layer,
}
struct Curve<'a> {
    content: Element<'a, Message>,
    viewport: Viewport,
    row_gap: Option<f32>,
}
fn expanded(v: Rectangle) -> Rectangle {
    Rectangle {
        y: v.y - gpu::CULL_MARGIN,
        height: v.height + gpu::CULL_MARGIN * 2.0,
        ..v
    }
}
impl Curve<'_> {
    fn surface(&self) -> Surface {
        let v = self.viewport.0.get();
        // Chrome overlays the scrollable; measure the upper lip below its 54px strip.
        Surface {
            viewport: Rectangle {
                y: v.y + 54.0,
                height: (v.height - 54.0).max(1.0),
                ..v
            },
        }
    }
    fn hit(&self, layout: Layout<'_>, point: Point) -> Option<(Point, Rectangle)> {
        let surface = self.surface();
        if !self.viewport.0.get().contains(point)
            || layout
                .bounds()
                .intersection(&expanded(self.viewport.0.get()))
                .is_none()
        {
            return None;
        }
        layout.children().find_map(|child| {
            let card = child.bounds();
            surface.unproject(card, point).map(|p| (p, card))
        })
    }
    fn cursor(&self, layout: Layout<'_>, cursor: mouse::Cursor) -> mouse::Cursor {
        cursor
            .position()
            .and_then(|p| self.hit(layout, p))
            .map_or(mouse::Cursor::Unavailable, |(p, _)| {
                mouse::Cursor::Available(p)
            })
    }
    fn visible(&self, layout: Layout<'_>) -> bool {
        if layout
            .bounds()
            .intersection(&expanded(self.viewport.0.get()))
            .is_none()
        {
            return false;
        }
        layout.children().any(|c| {
            self.surface()
                .bounds(c.bounds(), c.bounds())
                .intersection(&self.viewport.0.get())
                .is_some()
        })
    }
}
impl Widget<Message, iced::Theme, iced::Renderer> for Curve<'_> {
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
        let Some(gap) = self.row_gap else {
            self.viewport.0.set(*viewport);
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout,
                cursor,
                &expanded(*viewport),
            );
            return;
        };
        if !self.visible(layout) {
            return;
        }
        let v = self.viewport.0.get();
        let b = layout.bounds();
        // A tall card still fits its staging surface in a short window. This scale
        // only affects the intermediate texture, never the projected geometry.
        let scale = ((v.height - 64.0).max(1.0) / b.height.max(1.0)).min(1.0);
        let dx = v.center_x() * (1.0 - scale);
        let dy = v.y + 32.0 - b.y * scale;
        let stage = Transformation::translate(dx, dy) * Transformation::scale(scale);
        let cards = layout.children().map(|c| c.bounds()).collect();
        gpu::draw(
            renderer,
            v,
            self.surface(),
            cards,
            gap * 0.5,
            [scale, dx, dy],
            &tree.state.downcast_ref::<State>().layer,
            |r| {
                r.with_transformation(stage, |r| {
                    self.content.as_widget().draw(
                        &tree.children[0],
                        r,
                        theme,
                        style,
                        layout,
                        self.cursor(layout, cursor),
                        &(v * stage.inverse()),
                    )
                });
            },
        );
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
        if self.row_gap.is_none() {
            self.viewport.0.set(*viewport);
            self.content.as_widget_mut().update(
                &mut tree.children[0],
                event,
                layout,
                cursor,
                renderer,
                clipboard,
                shell,
                &expanded(*viewport),
            );
            return;
        }
        if matches!(event, Event::Window(window::Event::RedrawRequested(_)))
            && !self.visible(layout)
        {
            tree.state.downcast_ref::<State>().layer.release();
        }
        // Iced buttons also consult Cursor for touch activation. Use this
        // finger's position so touch works without a mouse in the window.
        let pointer = match event {
            Event::Touch(iced::touch::Event::FingerPressed { position, .. })
            | Event::Touch(iced::touch::Event::FingerMoved { position, .. })
            | Event::Touch(iced::touch::Event::FingerLifted { position, .. })
            | Event::Touch(iced::touch::Event::FingerLost { position, .. }) => {
                mouse::Cursor::Available(*position)
            }
            _ => cursor,
        };
        let mapped_cursor = self.cursor(layout, pointer);
        let map = |p| {
            self.hit(layout, p)
                .map(|(p, _)| p)
                .unwrap_or(Point::new(-100000.0, -100000.0))
        };
        let mapped = match event {
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                Event::Mouse(mouse::Event::CursorMoved {
                    position: map(*position),
                })
            }
            Event::Touch(iced::touch::Event::FingerPressed { id, position }) => {
                Event::Touch(iced::touch::Event::FingerPressed {
                    id: *id,
                    position: map(*position),
                })
            }
            Event::Touch(iced::touch::Event::FingerMoved { id, position }) => {
                Event::Touch(iced::touch::Event::FingerMoved {
                    id: *id,
                    position: map(*position),
                })
            }
            Event::Touch(iced::touch::Event::FingerLifted { id, position }) => {
                Event::Touch(iced::touch::Event::FingerLifted {
                    id: *id,
                    position: map(*position),
                })
            }
            Event::Touch(iced::touch::Event::FingerLost { id, position }) => {
                Event::Touch(iced::touch::Event::FingerLost {
                    id: *id,
                    position: map(*position),
                })
            }
            _ => event.clone(),
        };
        let anchor_map = pointer
            .position()
            .and_then(|p| self.hit(layout, p).map(|(local, card)| (p, local, card)));
        let mut messages = Vec::new();
        let mut local_shell = Shell::new(&mut messages);
        // Widen reveal visibility only for a row whose curved tail is visible.
        let child_view = if self.visible(layout) {
            expanded(self.viewport.0.get())
        } else {
            self.viewport.0.get()
        };
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            &mapped,
            layout,
            mapped_cursor,
            renderer,
            clipboard,
            &mut local_shell,
            &child_view,
        );
        let surface = self.surface();
        shell.merge(local_shell, |message| match message {
            Message::OpenDetail(item, Some(mut anchor)) => {
                if let Some((screen, original, card)) = anchor_map {
                    let artwork = Rectangle::new(original - anchor.offset, anchor.size);
                    let projected = surface.bounds(card, artwork);
                    anchor.offset = screen - projected.position();
                    anchor.size = projected.size();
                }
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
        if self.row_gap.is_none() {
            self.viewport.0.set(*viewport);
        }
        let cursor = if self.row_gap.is_some() {
            self.cursor(layout, cursor)
        } else {
            cursor
        };
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            &expanded(*viewport),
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
            .operate(&mut tree.children[0], layout, renderer, operation);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{anchor_card::AnchorCard, motion::PosterSource};
    use iced::{
        advanced::{layout::Limits, renderer::Headless},
        widget::{Space, button, row},
    };
    struct ClipboardStub;
    impl Clipboard for ClipboardStub {
        fn read(&self, _: iced::advanced::clipboard::Kind) -> Option<String> {
            None
        }
        fn write(&mut self, _: iced::advanced::clipboard::Kind, _: String) {}
    }
    #[test]
    fn curved_card_click_touch_gap_and_detail_anchor_follow_the_visible_pixels() {
        let renderer = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(iced::Renderer::new(
                iced::Font::DEFAULT,
                16.0.into(),
                Some("tiny-skia"),
            ))
            .unwrap();
        let context = Viewport::default();
        let viewport = Rectangle::new(Point::ORIGIN, Size::new(1280.0, 800.0));
        context.0.set(viewport);
        let card = AnchorCard::new(
            button(Space::new().width(200).height(330))
                .padding(0)
                .on_press(Message::OpenDetail(peek_domain::MediaItem::default(), None)),
            PosterSource::Grid,
            |layout| Some(layout.bounds()),
        );
        let mut row = Curve {
            content: row![card].into(),
            viewport: context,
            row_gap: Some(20.0),
        };
        let mut tree = Tree::new(&row as &dyn Widget<Message, iced::Theme, iced::Renderer>);
        let node = row
            .layout(
                &mut tree,
                &renderer,
                &Limits::new(Size::ZERO, viewport.size()),
            )
            .move_to(Point::new(32.0, 8.0));
        let layout = Layout::new(&node);
        let card = layout.children().next().unwrap().bounds();
        let surface = row.surface();
        let original = Point::new(card.x + 15.0, card.y + 140.0);
        let point = surface.project(card, original).point;
        let artwork = surface.bounds(card, card);
        let mut messages = Vec::new();
        for event in [
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        ] {
            row.update(
                &mut tree,
                &event,
                layout,
                mouse::Cursor::Available(point),
                &renderer,
                &mut ClipboardStub,
                &mut Shell::new(&mut messages),
                &viewport,
            );
        }
        let anchor = messages
            .iter()
            .find_map(|m| match m {
                Message::OpenDetail(_, Some(a)) => Some(a),
                _ => None,
            })
            .expect("visible click opens detail");
        assert!(((point - anchor.offset).x - artwork.x).abs() < 0.02);
        assert!(((point - anchor.offset).y - artwork.y).abs() < 0.02);
        assert!((anchor.size.height - artwork.height).abs() < 0.02);
        messages.clear();
        let gap = Point::new(artwork.x + artwork.width + 20.0, point.y);
        for event in [
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        ] {
            row.update(
                &mut tree,
                &event,
                layout,
                mouse::Cursor::Available(gap),
                &renderer,
                &mut ClipboardStub,
                &mut Shell::new(&mut messages),
                &viewport,
            );
        }
        assert!(
            !messages
                .iter()
                .any(|m| matches!(m, Message::OpenDetail(..)))
        );
        messages.clear();
        for event in [
            Event::Touch(iced::touch::Event::FingerPressed {
                id: iced::touch::Finger(7),
                position: point,
            }),
            Event::Touch(iced::touch::Event::FingerLifted {
                id: iced::touch::Finger(7),
                position: point,
            }),
        ] {
            row.update(
                &mut tree,
                &event,
                layout,
                mouse::Cursor::Unavailable,
                &renderer,
                &mut ClipboardStub,
                &mut Shell::new(&mut messages),
                &viewport,
            );
        }
        let touch_anchor = messages
            .iter()
            .find_map(|m| match m {
                Message::OpenDetail(_, Some(anchor)) => Some(anchor),
                _ => None,
            })
            .expect("visible touch opens detail with a projected anchor");
        assert!(((point - touch_anchor.offset).y - artwork.y).abs() < 0.02);
        assert!((touch_anchor.size.height - artwork.height).abs() < 0.02);
    }
}
