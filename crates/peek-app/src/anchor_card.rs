//! Bind the actual artwork bounds to a successful detail activation, including
//! clicks on the title, metadata, or padding inside a scrolled card.

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::{self, Tree, Widget};
use iced::advanced::{Clipboard, Shell};
use iced::mouse;
use iced::{Element, Event, Length, Rectangle, Size};

use crate::messages::Message;
use crate::motion::{PosterAnchor, PosterSource};

pub struct AnchorCard<'a> {
    content: Element<'a, Message>,
    source: PosterSource,
    artwork: fn(Layout<'_>) -> Option<Rectangle>,
}

impl<'a> AnchorCard<'a> {
    pub fn new(
        content: impl Into<Element<'a, Message>>,
        source: PosterSource,
        artwork: fn(Layout<'_>) -> Option<Rectangle>,
    ) -> Self {
        Self {
            content: content.into(),
            source,
            artwork,
        }
    }
}

impl Widget<Message, iced::Theme, iced::Renderer> for AnchorCard<'_> {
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
        self.content
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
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
        // Let iced handle press/release and cancellation. Never leave an
        // unconsumed anchor behind for a different button or page.
        let mut messages = Vec::new();
        let mut local = Shell::new(&mut messages);
        self.content.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, &mut local, viewport,
        );
        shell.merge(local, |message| match message {
            Message::OpenDetail(item, None) => {
                let anchor = cursor.position().zip((self.artwork)(layout)).map(|(pos, bounds)| {
                    PosterAnchor {
                        source: self.source,
                        offset: pos - bounds.position(),
                        size: bounds.size(),
                    }
                });
                Message::OpenDetail(item, anchor)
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
        self.content
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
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

impl<'a> From<AnchorCard<'a>> for Element<'a, Message> {
    fn from(card: AnchorCard<'a>) -> Self {
        Element::new(card)
    }
}
