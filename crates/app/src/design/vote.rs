//! WoofPlay `VoteSticker`: a sticker you press to turn on, like Like and Save.
//! Off, it's the sticker's grey shape. Turned on, the sticker springs in from
//! small and tilted; turned off, it fades back to the shape.

use std::f32::consts::PI;
use std::time::{Duration, Instant};

use iced::advanced::svg::{self as advanced_svg, Renderer as _};
use iced::advanced::widget::{Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, renderer};
use iced::{Color, Element, Event, Length, Radians, Rectangle, Size, Theme, window};

use crate::stickers::{self, Art, ROOM};

/// Swift `.spring(duration: 0.45, bounce: 0.55)`.
const SPRING_IN: Duration = Duration::from_millis(450);
/// Swift `.easeOut(duration: 0.2)`.
const FADE_OUT: Duration = Duration::from_millis(200);
/// Swift `ZoomPressStyle`.
const PRESSED_SCALE: f32 = 0.92;
/// Where the sticker starts as it springs in.
const START_SCALE: f32 = 0.3;
const START_TURN: f32 = -20.0;

/// `art`, `size` points wide inside a square `hit` wide, sending `on_press`
/// when clicked. `empty` colours the shape while it's off; its alpha is kept.
pub fn vote<'a, Message: Clone + 'a>(
    art: Art,
    on: bool,
    size: f32,
    hit: f32,
    empty: Color,
    on_press: Message,
) -> Element<'a, Message> {
    let vote = Element::new(Vote {
        art,
        on,
        size,
        hit,
        empty,
        on_press,
    });
    super::focus::stop(vote, hit / 2.0)
}

struct Vote<Message> {
    art: Art,
    on: bool,
    size: f32,
    hit: f32,
    empty: Color,
    on_press: Message,
}

struct State {
    on: bool,
    /// When `on` last changed; `None` until it does, so a page opens still.
    since: Option<Instant>,
    pressed: bool,
}

impl State {
    fn moving(&self, now: Instant) -> bool {
        let length = if self.on { SPRING_IN } else { FADE_OUT };
        self.since.is_some_and(|since| now - since < length)
    }
}

/// How far the sticker is in, from 0 to 1, overshooting like a bouncy spring.
fn spring(t: f32) -> f32 {
    if t >= 1.0 {
        return 1.0;
    }
    1.0 - (-6.0 * t).exp() * (2.4 * PI * t).cos()
}

impl<Message: Clone> Widget<Message, Theme, iced::Renderer> for Vote<Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            on: self.on,
            since: None,
            pressed: false,
        })
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if state.on != self.on {
            state.on = self.on;
            state.since = Some(Instant::now());
        }
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.hit), Length::Fixed(self.hit))
    }

    fn layout(&mut self, _: &mut Tree, _: &iced::Renderer, _: &layout::Limits) -> layout::Node {
        layout::Node::new(Size::new(self.hit, self.hit))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &iced::Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let over = cursor.is_over(layout.bounds());
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if over => {
                state.pressed = true;
                shell.capture_event();
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.pressed => {
                state.pressed = false;
                if over {
                    shell.publish(self.on_press.clone());
                    shell.capture_event();
                }
                shell.request_redraw();
            }
            Event::Window(window::Event::RedrawRequested(now)) if state.moving(*now) => {
                shell.request_redraw();
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        _: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &iced::Renderer,
    ) -> mouse::Interaction {
        if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let now = Instant::now();
        let elapsed = |length: Duration| {
            state.since.map_or(1.0, |since| {
                ((now - since).as_secs_f32() / length.as_secs_f32()).min(1.0)
            })
        };
        // How much the sticker shows (0 is only the shape), its size and its turn.
        let (shown, scale, turn) = if state.on {
            let t = elapsed(SPRING_IN);
            let s = spring(t);
            let scale = START_SCALE + (1.0 - START_SCALE) * s;
            (t.min(1.0), scale, START_TURN * (1.0 - s))
        } else {
            let t = elapsed(FADE_OUT);
            let fade = 1.0 - (1.0 - t).powi(2);
            (1.0 - fade, 1.0, 0.0)
        };
        let press = if state.pressed { PRESSED_SCALE } else { 1.0 };
        let bounds = layout.bounds();
        let side = self.size * ROOM;
        let place = |scale: f32| {
            let side = side * scale * press;
            Rectangle {
                x: bounds.center_x() - side / 2.0,
                y: bounds.center_y() - side / 2.0,
                width: side,
                height: side,
            }
        };
        if shown < 1.0 {
            let shape = stickers::silhouette(self.art, self.empty);
            let mut empty = advanced_svg::Svg::new(shape);
            empty.opacity = self.empty.a * (1.0 - shown);
            renderer.draw_svg(empty, place(1.0), *viewport);
        }
        if shown > 0.0 {
            let mut full = advanced_svg::Svg::new(stickers::handle(self.art, self.size, 0.0));
            full.opacity = shown;
            full.rotation = Radians(turn.to_radians());
            renderer.draw_svg(full, place(scale.max(0.0)), *viewport);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{spring, vote};
    use iced::{Color, Event, Point, Size, mouse};
    use iced_test::simulator::Simulator;

    /// Presses at `from` and lets go at `to`: the messages sent.
    fn click(from: Point, to: Point) -> Vec<bool> {
        // SAFETY: tests set it alike; only the test renderer reads it.
        unsafe { std::env::set_var("ICED_TEST_BACKEND", "tiny-skia") };
        let heart = vote(
            crate::stickers::HEART,
            false,
            26.0,
            40.0,
            Color::WHITE,
            true,
        );
        let mut ui = Simulator::with_size(iced::Settings::default(), Size::new(40.0, 40.0), heart);
        for (point, event) in [
            (from, mouse::Event::ButtonPressed(mouse::Button::Left)),
            (to, mouse::Event::ButtonReleased(mouse::Button::Left)),
        ] {
            ui.point_at(point);
            ui.simulate([Event::Mouse(mouse::Event::CursorMoved { position: point })]);
            ui.simulate([Event::Mouse(event)]);
        }
        ui.into_messages().collect()
    }

    #[test]
    fn a_click_on_the_sticker_presses_it_and_letting_go_outside_does_not() {
        assert_eq!(
            click(Point::new(20.0, 20.0), Point::new(21.0, 20.0)),
            vec![true]
        );
        assert!(click(Point::new(20.0, 20.0), Point::new(60.0, 20.0)).is_empty());
    }

    #[test]
    fn the_spring_overshoots_then_settles_on_one() {
        assert_eq!(spring(0.0), 0.0);
        let peak = (1..100)
            .map(|i| spring(i as f32 / 100.0))
            .fold(0.0, f32::max);
        assert!(peak > 1.05, "a bouncy spring goes past its end: {peak}");
        assert_eq!(spring(1.0), 1.0);
        assert!(
            (spring(0.99) - 1.0).abs() < 0.05,
            "it ends close to where it lands"
        );
    }
}
