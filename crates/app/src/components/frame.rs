//! Content laid out at its own place and size, seen through a window cut in
//! its parent. What moves (a sliding page, a folding card, the growing
//! player) moves its frame, so its contents keep their own layout. Both
//! rectangles are relative to the parent, which the frame fills.

use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{Clipboard, Layout, Renderer as _, Shell, Widget};
use iced::advanced::{layout, mouse, overlay, renderer};
use iced::{Element, Event, Length, Rectangle, Size, Theme, Vector};

/// `content` laid out in `place` and cut off at the edges of `shown`. Glass
/// is cut off too: `shown` is a drawing layer of its own.
pub fn frame<'a, Message: 'a>(
    shown: Rectangle,
    place: Rectangle,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(Frame {
        shown,
        place,
        content: content.into(),
    })
}

/// `layer`, or an empty one in its place. A stack drops `None` (a 0×0
/// widget) instead of keeping its slot, so the layers above would move down
/// and iced would give them fresh state: a lost focus, a lost press.
pub fn kept<'a, Message: 'a>(layer: Option<Element<'a, Message>>) -> Element<'a, Message> {
    // Filling, as layers are: a stack takes its size from its first one.
    layer.unwrap_or_else(|| {
        iced::widget::Space::new()
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    })
}

/// `content` in `rect`, all of it showing.
pub fn at<'a, Message: 'a>(
    rect: Rectangle,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    frame(rect, rect, content)
}

/// The rectangle `t` of the way from `a` to `b`.
pub fn between(a: Rectangle, b: Rectangle, t: f32) -> Rectangle {
    let mix = |a: f32, b: f32| a + (b - a) * t;
    Rectangle {
        x: mix(a.x, b.x),
        y: mix(a.y, b.y),
        width: mix(a.width, b.width),
        height: mix(a.height, b.height),
    }
}

/// `rect` without its edges, so that nothing in it reaches past its round
/// corners.
pub fn inside_corners(rect: Rectangle, radius: f32) -> Rectangle {
    rect.shrink(radius * (1.0 - std::f32::consts::FRAC_1_SQRT_2))
}

struct Frame<'a, Message> {
    shown: Rectangle,
    place: Rectangle,
    content: Element<'a, Message>,
}

impl<Message> Frame<'_, Message> {
    /// The part of the window `shown` covers.
    fn clip(&self, layout: Layout<'_>, viewport: &Rectangle) -> Option<Rectangle> {
        (self.shown + (layout.position() - iced::Point::ORIGIN)).intersection(viewport)
    }

    /// The pointer as the content sees it: not at all outside `shown`.
    fn cursor(clip: Option<Rectangle>, cursor: mouse::Cursor) -> mouse::Cursor {
        match clip {
            Some(clip) if cursor.is_over(clip) => cursor,
            _ => mouse::Cursor::Unavailable,
        }
    }
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Frame<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let size = Size::new(self.place.width.max(0.0), self.place.height.max(0.0));
        let child = self.content.as_widget_mut().layout(
            &mut tree.children[0],
            renderer,
            &layout::Limits::new(size, size),
        );
        layout::Node::with_children(limits.max(), vec![child.move_to(self.place.position())])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content.as_widget_mut().operate(
            &mut tree.children[0],
            layout.children().next().unwrap(),
            renderer,
            operation,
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
        let clip = self.clip(layout, viewport);
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout.children().next().unwrap(),
            Self::cursor(clip, cursor),
            renderer,
            clipboard,
            shell,
            &clip.unwrap_or_default(),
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
        let clip = self.clip(layout, viewport);
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout.children().next().unwrap(),
            Self::cursor(clip, cursor),
            &clip.unwrap_or_default(),
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let Some(clip) = self.clip(layout, viewport) else {
            return;
        };
        renderer.with_layer(clip, |renderer| {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout.children().next().unwrap(),
                Self::cursor(Some(clip), cursor),
                &clip,
            );
        });
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout.children().next().unwrap(),
            renderer,
            viewport,
            translation,
        )
    }
}
