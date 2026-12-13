//! Lets a mouse drag a sideways row. A press that moves further than `SLOP`
//! becomes a drag: the row follows the pointer and the tile under the press
//! isn't opened. The wheel is left alone, so it keeps scrolling the page.

use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::{Element, Event, Length, Point, Rectangle, Size, Theme, Vector};

/// How far the pointer moves, in pixels, before a press becomes a drag.
const SLOP: f32 = 6.0;

/// `content` (a sideways `scrollable`) that follows a left-button drag.
pub fn drag<'a, Message: 'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    Element::new(Drag {
        content: content.into(),
    })
}

struct Drag<'a, Message> {
    content: Element<'a, Message>,
}

#[derive(Default)]
enum Grab {
    #[default]
    Idle,
    /// Pressed here; not moved far enough to drag yet.
    Pending(Point),
    /// Dragging; the pointer was last here.
    Dragging(Point),
}

impl<Message> Drag<'_, Message> {
    #[allow(clippy::too_many_arguments)]
    fn pass(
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
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Drag<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Grab>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Grab::Idle)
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

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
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
        let grab = std::mem::take(tree.state.downcast_mut::<Grab>());
        let left = mouse::Button::Left;
        // A drag starting now: the tile under the press must let go.
        let mut starting = false;
        let (next, by) = match (grab, event) {
            (Grab::Idle, Event::Mouse(mouse::Event::ButtonPressed(button))) if *button == left => {
                let at = cursor.position_over(layout.bounds());
                (at.map_or(Grab::Idle, Grab::Pending), None)
            }
            (Grab::Pending(from), Event::Mouse(mouse::Event::CursorMoved { position }))
                if from.distance(*position) > SLOP =>
            {
                starting = true;
                (Grab::Dragging(*position), Some(*position - from))
            }
            (Grab::Pending(_), Event::Mouse(mouse::Event::ButtonReleased(button)))
                if *button == left =>
            {
                (Grab::Idle, None)
            }
            (Grab::Dragging(last), Event::Mouse(mouse::Event::CursorMoved { position })) => {
                (Grab::Dragging(*position), Some(*position - last))
            }
            (Grab::Dragging(_), Event::Mouse(mouse::Event::ButtonReleased(button)))
                if *button == left =>
            {
                (Grab::Idle, Some(Vector::ZERO))
            }
            (grab, _) => (grab, None),
        };
        *tree.state.downcast_mut::<Grab>() = next;
        let Some(by) = by else {
            return self.pass(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        };
        // The row scrolls by what the pointer moved, as a trackpad would move
        // it; buttons ignore wheels, so none takes it on the way.
        let wheel = Event::Mouse(mouse::Event::WheelScrolled {
            delta: mouse::ScrollDelta::Pixels { x: by.x, y: 0.0 },
        });
        let inside = mouse::Cursor::Available(layout.bounds().center());
        self.pass(
            tree, &wheel, layout, inside, renderer, clipboard, shell, viewport,
        );
        if starting {
            // The tile under the press lets go without opening. Last: a tile
            // takes the release, and the row skips what's already taken.
            let release = Event::Mouse(mouse::Event::ButtonReleased(left));
            let gone = mouse::Cursor::Unavailable;
            self.pass(
                tree, &release, layout, gone, renderer, clipboard, shell, viewport,
            );
        }
        shell.capture_event();
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if matches!(tree.state.downcast_ref::<Grab>(), Grab::Dragging(_)) {
            return mouse::Interaction::Grabbing;
        }
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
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
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::drag;
    use iced::widget::{Row, button, scrollable};
    use iced::{Element, Event, Length, Point, Size, mouse};
    use iced_test::simulator::Simulator;

    #[derive(Debug, Clone, PartialEq)]
    enum Msg {
        Clicked,
        Scrolled(f32),
    }

    /// Presses at `from`, moves to `to`, lets go: the messages sent.
    fn gesture(from: Point, to: Point) -> Vec<Msg> {
        // SAFETY: tests set it alike; only the test renderer reads it.
        unsafe { std::env::set_var("ICED_TEST_BACKEND", "tiny-skia") };
        let tiles =
            (0..10).map(|_| Element::from(button("tile").width(100).on_press(Msg::Clicked)));
        let row = scrollable(Row::with_children(tiles))
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::hidden(),
            ))
            .on_scroll(|view| Msg::Scrolled(view.absolute_offset().x))
            .width(Length::Fixed(300.0));
        let mut ui = Simulator::with_size(
            iced::Settings::default(),
            Size::new(300.0, 100.0),
            drag(row),
        );
        ui.point_at(from);
        ui.simulate([Event::Mouse(mouse::Event::CursorMoved { position: from })]);
        ui.simulate([Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Left,
        ))]);
        ui.point_at(to);
        ui.simulate([Event::Mouse(mouse::Event::CursorMoved { position: to })]);
        ui.simulate([Event::Mouse(mouse::Event::ButtonReleased(
            mouse::Button::Left,
        ))]);
        ui.into_messages().collect()
    }

    #[test]
    fn a_drag_scrolls_the_row_without_opening_the_tile() {
        let sent = gesture(Point::new(250.0, 10.0), Point::new(130.0, 10.0));
        assert!(!sent.contains(&Msg::Clicked), "{sent:?}");
        assert_eq!(sent.last(), Some(&Msg::Scrolled(120.0)), "{sent:?}");
    }

    #[test]
    fn a_click_that_barely_moves_still_opens_the_tile() {
        let sent = gesture(Point::new(250.0, 10.0), Point::new(253.0, 10.0));
        assert_eq!(sent, vec![Msg::Clicked]);
    }
}
