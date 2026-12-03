//! Kinetic scrolling for touchpads. Wayland sends a touchpad's scroll as pixel
//! deltas and a zero delta when the fingers lift; iced scrolls the pixels and
//! stops dead. This wrapper keeps a flick gliding: after the lift it replays
//! shrinking scroll events, so whatever scroll area is under the pointer moves.

use std::cell::Cell;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::{Element, Event, Length, Rectangle, Size, Vector, window};

/// Moves within this long before the lift set the glide's speed.
const WINDOW: Duration = Duration::from_millis(100);
/// Speed kept per millisecond (UIKit's normal deceleration is 0.998).
const DECAY: f32 = 0.997;
/// Slower than this, in px per second, the glide ends.
const MIN_SPEED: f32 = 40.0;
const MAX_SPEED: f32 = 8000.0;

pub fn kinetic<'a, Message: 'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    Element::new(Kinetic {
        content: content.into(),
    })
}

thread_local! {
    static GLIDING: Cell<bool> = const { Cell::new(false) };
}

/// Whether the scroll being handled comes from a glide, not from fingers.
pub fn gliding() -> bool {
    GLIDING.get()
}

struct Kinetic<'a, Message> {
    content: Element<'a, Message>,
}

#[derive(Default)]
struct State {
    samples: VecDeque<(Instant, Vector)>,
    /// The glide's speed in px per second, while gliding.
    velocity: Option<Vector>,
    last_frame: Option<Instant>,
}

impl State {
    /// A touchpad scroll: a move, or the lift when the delta is zero.
    fn wheel(&mut self, now: Instant, delta: Vector) {
        if delta != Vector::ZERO {
            self.velocity = None;
            self.samples.push_back((now, delta));
            while self
                .samples
                .front()
                .is_some_and(|(at, _)| now.duration_since(*at) > WINDOW)
            {
                self.samples.pop_front();
            }
            return;
        }
        let samples = std::mem::take(&mut self.samples);
        let (Some((first, _)), Some((last, _))) = (samples.front(), samples.back()) else {
            return;
        };
        let span = last.duration_since(*first).as_secs_f32();
        // A pause before the lift means the fingers stopped: no glide.
        if samples.len() < 2 || span <= 0.0 || now.duration_since(*last) > WINDOW / 2 {
            return;
        }
        // The first move happened before the span started.
        let moved = samples
            .iter()
            .skip(1)
            .fold(Vector::ZERO, |sum, (_, delta)| sum + *delta);
        let speed = moved * (1.0 / span);
        let length = speed.x.hypot(speed.y);
        if length < MIN_SPEED {
            return;
        }
        self.velocity = Some(speed * (length.min(MAX_SPEED) / length));
        self.last_frame = Some(now);
    }

    /// This frame's share of the glide. iced handles a frame again when it
    /// sent a message; the glide already moved then.
    fn step(&mut self, now: Instant) -> Option<Vector> {
        let velocity = self.velocity?;
        let last = self.last_frame.replace(now)?;
        if now <= last {
            return None;
        }
        let seconds = now.saturating_duration_since(last).as_secs_f32();
        let slowed = velocity * DECAY.powf(seconds * 1000.0);
        self.velocity = (slowed.x.hypot(slowed.y) >= MIN_SPEED).then_some(slowed);
        Some(velocity * seconds)
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Kinetic<'_, Message> {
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
        // The glide goes through a shell of its own: a scrollable marks its
        // scroll as handled, and on the redraw's shell that would stop every
        // button from reading its status (iced then draws it as disabled).
        let mut glided = Vec::new();
        let mut glide_shell = Shell::new(&mut glided);
        let state = tree.state.downcast_mut::<State>();
        match event {
            Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Pixels { x, y },
            }) => state.wheel(Instant::now(), Vector::new(*x, *y)),
            // A mouse wheel or a click stops the glide.
            Event::Mouse(mouse::Event::WheelScrolled { .. } | mouse::Event::ButtonPressed(_)) => {
                state.velocity = None;
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                if let Some(delta) = state.step(*now) {
                    let glide = Event::Mouse(mouse::Event::WheelScrolled {
                        delta: mouse::ScrollDelta::Pixels {
                            x: delta.x,
                            y: delta.y,
                        },
                    });
                    GLIDING.set(true);
                    self.content.as_widget_mut().update(
                        &mut tree.children[0],
                        &glide,
                        layout,
                        cursor,
                        renderer,
                        clipboard,
                        &mut glide_shell,
                        viewport,
                    );
                    GLIDING.set(false);
                }
            }
            _ => {}
        }
        if tree.state.downcast_ref::<State>().velocity.is_some() {
            shell.request_redraw();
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
        shell.merge(glide_shell, |message| message);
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
        theme: &iced::Theme,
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
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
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

    #[test]
    fn a_flick_glides_then_stops_and_a_pause_does_not() {
        let start = Instant::now();
        let ms = |n| start + Duration::from_millis(n);
        let mut state = State::default();
        for n in 0..5 {
            state.wheel(ms(n * 10), Vector::new(0.0, -20.0));
        }
        state.wheel(ms(45), Vector::ZERO);
        // 20 px every 10 ms: 2000 px/s.
        assert!((state.velocity.unwrap().y + 2000.0).abs() < 1.0);
        let first = state.step(ms(61)).unwrap();
        assert!(first.y < 0.0);
        assert_eq!(state.step(ms(61)), None, "a frame moves it once");
        let mut frame = 61;
        while state.velocity.is_some() {
            frame += 16;
            state.step(ms(frame));
        }
        assert!(frame < 3000, "the glide ends");

        // Fingers that rest before lifting don't fling.
        state.wheel(ms(5000), Vector::new(0.0, -20.0));
        state.wheel(ms(5010), Vector::new(0.0, -20.0));
        state.wheel(ms(5200), Vector::ZERO);
        assert!(state.velocity.is_none());
    }
}
