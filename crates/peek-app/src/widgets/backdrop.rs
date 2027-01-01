//! Pairs a fill-sized backdrop (typically a `RealDockRefractPrimitive` shader) with intrinsic-sized
//! content: the content is measured first and the backdrop is stretched to exactly those bounds,
//! drawn underneath. `stack!` cannot do this because its base layer is always the first child.

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Renderer as _};
use iced::advanced::widget::{self, Tree, Widget};
use iced::advanced::{Clipboard, Shell};
use iced::mouse;
use iced::{Element, Length, Rectangle, Size};

use crate::messages::Message;

pub struct Backdrop<'a> {
    backdrop: Element<'a, Message>,
    content: Element<'a, Message>,
}

impl<'a> Backdrop<'a> {
    pub fn new(
        backdrop: impl Into<Element<'a, Message>>,
        content: impl Into<Element<'a, Message>>,
    ) -> Self {
        Self {
            backdrop: backdrop.into(),
            content: content.into(),
        }
    }
}

impl Widget<Message, iced::Theme, iced::Renderer> for Backdrop<'_> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.backdrop), Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.backdrop, &self.content]);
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
        let content = self
            .content
            .as_widget_mut()
            .layout(&mut tree.children[1], renderer, limits);
        let size = content.size();
        let backdrop = self.backdrop.as_widget_mut().layout(
            &mut tree.children[0],
            renderer,
            &layout::Limits::new(size, size),
        );
        layout::Node::with_children(size, vec![backdrop, content])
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
        // iced_wgpu paints each layer as quads → triangles → custom primitives, so the refract
        // shader (a primitive) would swallow every quad of the content drawn in the same layer.
        // Mirror `Stack::draw`: the content goes into a fresh layer above the backdrop.
        let mut children = layout.children();
        let backdrop = children.next().unwrap_or(layout);
        let content = children.next().unwrap_or(layout);
        self.backdrop.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            backdrop,
            cursor,
            viewport,
        );
        renderer.with_layer(*viewport, |renderer| {
            self.content.as_widget().draw(
                &tree.children[1],
                renderer,
                theme,
                style,
                content,
                cursor,
                viewport,
            );
        });
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        // Content first so controls win over the (non-interactive) backdrop.
        self.content.as_widget_mut().update(
            &mut tree.children[1],
            event,
            layout.children().nth(1).unwrap_or(layout),
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        if shell.is_event_captured() {
            return;
        }
        self.backdrop.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout.children().next().unwrap_or(layout),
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
        let mut children = layout.children();
        let backdrop = children.next().unwrap_or(layout);
        let content = children.next().unwrap_or(layout);
        self.content
            .as_widget()
            .mouse_interaction(&tree.children[1], content, cursor, viewport, renderer)
            .max(
                self.backdrop
                    .as_widget()
                    .mouse_interaction(&tree.children[0], backdrop, cursor, viewport, renderer),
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
        let mut children = layout.children();
        let backdrop = children.next().unwrap_or(layout);
        let content = children.next().unwrap_or(layout);
        let (backdrop_tree, content_tree) = tree.children.split_at_mut(1);
        if let Some(overlay) = self.content.as_widget_mut().overlay(
            &mut content_tree[0],
            content,
            renderer,
            viewport,
            translation,
        ) {
            return Some(overlay);
        }
        self.backdrop.as_widget_mut().overlay(
            &mut backdrop_tree[0],
            backdrop,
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
        let mut children = layout.children();
        let backdrop = children.next().unwrap_or(layout);
        let content = children.next().unwrap_or(layout);
        self.backdrop
            .as_widget_mut()
            .operate(&mut tree.children[0], backdrop, renderer, operation);
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[1], content, renderer, operation);
    }
}

impl<'a> From<Backdrop<'a>> for Element<'a, Message> {
    fn from(backdrop: Backdrop<'a>) -> Self {
        Element::new(backdrop)
    }
}

pub fn backdrop<'a>(
    backdrop: impl Into<Element<'a, Message>>,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    Backdrop::new(backdrop, content).into()
}
