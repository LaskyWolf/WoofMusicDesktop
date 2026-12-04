//! Swift `ZoomPressStyle`: what's pressed shrinks a little on a spring,
//! stays so for a moment after it's let go, then springs back.

use std::time::{Duration, Instant};

use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{
    Clipboard, Layout, Renderer as _, Shell, Widget, layout, mouse, overlay, renderer,
};
use iced::{Element, Event, Length, Rectangle, Size, Theme, Transformation, Vector, window};

use crate::liquid::Bounce;

/// How small it gets, pressed (Swift `ZoomPressStyle.scale`).
const SCALE: f32 = 0.94;
/// How long it stays small once let go (Swift `pressLinger`).
const LINGER: Duration = Duration::from_millis(200);

/// `content`, shrinking while pressed.
pub fn zoom<'a, Message: 'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    Element::new(Zoom {
        content: content.into(),
    })
}

struct Zoom<'a, Message> {
    content: Element<'a, Message>,
}

struct State {
    down: bool,
    /// When it springs back, once let go.
    back_at: Option<Instant>,
    bounce: Bounce,
}

impl State {
    fn scale(&self, now: Instant) -> f32 {
        1.0 - (1.0 - SCALE) * self.bounce.value_at(now)
    }
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Zoom<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            down: false,
            back_at: None,
            bounce: Bounce::ZOOM,
        })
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
        let state = tree.state.downcast_mut::<State>();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if cursor.is_over(layout.bounds()) =>
            {
                state.down = true;
                state.back_at = None;
                state.bounce.go(1.0);
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.down => {
                state.down = false;
                state.back_at = Some(Instant::now() + LINGER);
                shell.request_redraw();
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                if state.back_at.is_some_and(|at| at <= *now) {
                    state.back_at = None;
                    state.bounce.go(0.0);
                }
                if state.back_at.is_some() || state.bounce.moving() {
                    shell.request_redraw();
                }
            }
            _ => {}
        }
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
        let scale = tree.state.downcast_ref::<State>().scale(Instant::now());
        let draw = |renderer: &mut iced::Renderer| {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout,
                cursor,
                viewport,
            );
        };
        if scale == 1.0 {
            draw(renderer);
            return;
        }
        // About its middle.
        let middle = Vector::new(layout.bounds().center_x(), layout.bounds().center_y());
        let around = Transformation::translate(middle.x, middle.y)
            * Transformation::scale(scale)
            * Transformation::translate(-middle.x, -middle.y);
        renderer.with_transformation(around, draw);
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
    use super::*;

    /// Pressed, it shrinks to about 0.94, past it a little on the spring;
    /// sent back, it's whole again once the spring settles.
    #[test]
    fn a_press_shrinks_it_and_it_springs_back() {
        let mut state = State {
            down: false,
            back_at: None,
            bounce: Bounce::ZOOM,
        };
        let start = Instant::now();
        assert_eq!(state.scale(start), 1.0);
        state.bounce.go(1.0);
        let pressed = state.scale(start + Duration::from_millis(150));
        assert!((0.93..0.955).contains(&pressed), "{pressed}");
        state.bounce.go(0.0);
        let back = state.scale(Instant::now() + Duration::from_secs(1));
        assert_eq!(back, 1.0);
    }
}
