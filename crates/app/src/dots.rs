//! A shelf that scrolls sideways with dots under it instead of a scrollbar.
//! Each dot is a screenful of the shelf; scrolling fills them from the left.

use iced::advanced::widget::{Id, Operation, Tree, operation, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::widget::scrollable;
use iced::{Border, Color, Element, Event, Length, Rectangle, Size, Vector};

use crate::theme;

const DOT: f32 = 6.0;
const GAP: f32 = 6.0;
/// Room under the shelf for the dots.
const STRIP: f32 = 22.0;
/// More screens than this share the last dot.
const MOST: usize = 12;

/// `content` in a sideways scroll area with dots under it, as wide as the
/// content up to the room there is.
pub fn shelf<'a, Message: 'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let area = scrollable(content)
        .direction(scrollable::Direction::Horizontal(
            scrollable::Scrollbar::hidden(),
        ))
        .width(Length::Shrink);
    Element::new(Dots {
        content: area.into(),
    })
}

struct Dots<'a, Message> {
    content: Element<'a, Message>,
}

/// Where the shelf is scrolled, as its scroll area last reported.
#[derive(Default, Clone, Copy, PartialEq)]
struct State {
    offset: f32,
    content: f32,
    viewport: f32,
}

impl State {
    /// How full each dot is, 0 to 1. None when everything fits.
    fn fills(self) -> Vec<f32> {
        if self.viewport <= 0.0 || self.content <= self.viewport + 1.0 {
            return Vec::new();
        }
        let screens = ((self.content / self.viewport).ceil() as usize).clamp(2, MOST);
        let progress = (self.offset / (self.content - self.viewport)).clamp(0.0, 1.0);
        let at = progress * (screens - 1) as f32;
        (0..screens)
            .map(|dot| (at - dot as f32 + 1.0).clamp(0.0, 1.0))
            .collect()
    }
}

/// Reads the first scroll area's size and offset, without looking inside it.
struct Probe(Option<State>);

impl Operation for Probe {
    fn traverse(&mut self, _: &mut dyn FnMut(&mut dyn Operation)) {}

    fn scrollable(
        &mut self,
        _: Option<&Id>,
        bounds: Rectangle,
        content_bounds: Rectangle,
        translation: Vector,
        _: &mut dyn operation::Scrollable,
    ) {
        self.0.get_or_insert(State {
            offset: translation.x,
            content: content_bounds.width,
            viewport: bounds.width,
        });
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Dots<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let child = self.content.as_widget_mut().layout(
            &mut tree.children[0],
            renderer,
            &limits.shrink(Size::new(0.0, STRIP)),
        );
        let size = child.size();
        layout::Node::with_children(Size::new(size.width, size.height + STRIP), vec![child])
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
            child(layout),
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
        let area = child(layout);
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            area,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        let mut probe = Probe(None);
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], area, renderer, &mut probe);
        if let Some(now) = probe.0 {
            *tree.state.downcast_mut::<State>() = now;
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
            &tree.children[0],
            child(layout),
            cursor,
            viewport,
            renderer,
        )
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
        use iced::advanced::Renderer as _;
        let area = child(layout);
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            area,
            cursor,
            viewport,
        );
        let fills = tree.state.downcast_ref::<State>().fills();
        if fills.is_empty() {
            return;
        }
        let bounds = layout.bounds();
        let width = fills.len() as f32 * (DOT + GAP) - GAP;
        let x = bounds.center_x() - width / 2.0;
        let y = area.bounds().y + area.bounds().height + (STRIP - DOT) / 2.0;
        let quad = |x: f32| renderer::Quad {
            bounds: Rectangle::new([x, y].into(), Size::new(DOT, DOT)),
            border: Border::default().rounded(DOT / 2.0),
            ..renderer::Quad::default()
        };
        let empty = Color {
            a: 0.22,
            ..Color::WHITE
        };
        for (index, fill) in fills.into_iter().enumerate() {
            let x = x + index as f32 * (DOT + GAP);
            renderer.fill_quad(quad(x), empty);
            if fill > 0.0 {
                // The dot fills from its left edge.
                let part = Rectangle::new([x, y].into(), Size::new(DOT * fill, DOT));
                renderer.with_layer(part, |renderer| {
                    renderer.fill_quad(quad(x), theme::accent());
                });
            }
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            child(layout),
            renderer,
            viewport,
            translation,
        )
    }
}

fn child(layout: Layout<'_>) -> Layout<'_> {
    layout.children().next().expect("the scroll area")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dots_fill_as_the_shelf_scrolls() {
        let at = |offset| {
            State {
                offset,
                content: 3000.0,
                viewport: 1000.0,
            }
            .fills()
        };
        assert_eq!(at(0.0), vec![1.0, 0.0, 0.0]);
        assert_eq!(at(1000.0), vec![1.0, 1.0, 0.0]);
        assert_eq!(at(1500.0), vec![1.0, 1.0, 0.5]);
        assert_eq!(at(2000.0), vec![1.0, 1.0, 1.0]);
        // Everything fits: no dots.
        let fits = State {
            offset: 0.0,
            content: 800.0,
            viewport: 1000.0,
        };
        assert!(fits.fills().is_empty());
    }
}
