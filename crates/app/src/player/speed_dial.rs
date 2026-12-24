//! Swift `PlaybackSpeedDial`: the player's speed chip opens a glass card
//! under the timeline. On it the speed and the time left, a knob, a tuning
//! scale dragged sideways under a fixed needle, the presets, and the pitch.

use std::time::{Duration, Instant};

use crate::design::focus::button;
use iced::alignment::Vertical;
use iced::font::Weight;
use iced::widget::canvas::{self, Canvas, Frame, Path};
use iced::widget::{Space, canvas::Stroke, column, container, row, slider, svg, text};
use iced::{
    Alignment, Background, Border, Color, Element, Event, Length, Pixels, Point, Rectangle, Size,
    mouse,
};
use trop::player::playback_speed::{self, PlaybackSpeed};

use crate::{Message, theme, ui};

/// The glass shader's id for the card.
const GLASS: u64 = 16;
/// The card's height in Swift points: header, scale, presets, pitch and padding.
pub const HEIGHT: f32 = 137.0 + PITCH + 6.0;
const PITCH: f32 = 26.0;
/// Room it takes from the cover: its height and the gap under it.
pub const ROOM: f32 = HEIGHT + 12.0;
/// Swift's `spring(duration: 0.42, bounce: 0.22)`, settled after this.
const SETTLE: Duration = Duration::from_millis(900);
/// Swift's fold: `easeIn(duration: 0.18)`.
const FOLD: Duration = Duration::from_millis(180);
/// `TuningScale.tickSpacing`: one tick per speed step.
const TICK: f32 = 7.0;
/// `TuningScale.needleColor`.
const NEEDLE: Color = Color::from_rgb(1.0, 0.81, 0.29);
/// Speeds where the scale has an accent dot.
const NOTCHES: [f64; 4] = [1.0, 1.25, 1.5, 2.0];

/// The dial opening or closing.
#[derive(Clone, Copy, Debug)]
pub struct Dial {
    pub open: bool,
    pub since: Instant,
}

impl Dial {
    pub fn new(open: bool) -> Self {
        Self {
            open,
            since: Instant::now(),
        }
    }

    /// 0 closed, 1 open: springs open (past 1 a little), folds eased in.
    pub fn amount(&self) -> f32 {
        let t = self.since.elapsed().as_secs_f32();
        if self.open {
            if t >= SETTLE.as_secs_f32() {
                1.0
            } else {
                ui::spring(t, 0.42, 0.22)
            }
        } else {
            let t = (t / FOLD.as_secs_f32()).min(1.0);
            1.0 - t * t
        }
    }

    pub fn moving(&self) -> bool {
        self.since.elapsed() < if self.open { SETTLE } else { FOLD }
    }
}

/// The card at `u` pixels per Swift point. `left`: the song's seconds left
/// at 1×, when it has a length. `pitch`: semitones, `None` when libmpv can't
/// change it.
pub fn view<'a>(rate: f64, pitch: Option<i32>, left: Option<f64>, u: f32) -> Element<'a, Message> {
    let header = header(rate, left, u);
    let presets = presets(rate, u);
    let card = column![
        container(header).padding([0.0, 14.0 * u]),
        Canvas::new(Scale { rate, u })
            .width(Length::Fill)
            .height(46.0 * u),
        container(presets).center_x(Length::Fill),
        pitch_row(pitch, u),
    ]
    .spacing(6.0 * u)
    .padding([10.0 * u, 0.0]);
    ui::glass_hug(
        GLASS,
        20.0 * u,
        container(card).width(Length::Fill).height(HEIGHT * u),
    )
}

/// The speed, closing the card, the time left at this speed, and the knob.
fn header<'a>(rate: f64, left: Option<f64>, u: f32) -> Element<'a, Message> {
    row![
        button(
            row![
                text(PlaybackSpeed::label(rate))
                    .size(20.0 * u)
                    .font(theme::weight(Weight::Bold)),
                ui::icon(CHEVRON_UP, 12.0 * u).style(|_, _| svg::Style {
                    color: Some(Color::from_rgba(1.0, 1.0, 1.0, 0.7)),
                }),
            ]
            .spacing(4.0 * u)
            .align_y(Alignment::Center),
        )
        .padding(0)
        .on_press(Message::SpeedDial(false))
        .style(|_, _| button::Style {
            text_color: theme::text(),
            ..button::Style::default()
        }),
        text(left.map_or(String::new(), |left| time_left(left / rate)))
            .size(12.0 * u)
            .color(Color::from_rgba(1.0, 1.0, 1.0, 0.7)),
        Space::new().width(Length::Fill),
        Canvas::new(Knob { rate }).width(34.0 * u).height(34.0 * u),
    ]
    .spacing(8.0 * u)
    .align_y(Alignment::Center)
    .into()
}

/// A button for each preset speed, the current one lit.
fn presets<'a>(rate: f64, u: f32) -> Element<'a, Message> {
    row(playback_speed::PRESETS.iter().map(|&preset| {
        let selected = (rate - preset).abs() < 0.001;
        let mut label = PlaybackSpeed::label(preset);
        label.pop();
        button(
            text(label)
                .size(12.0 * u)
                .font(theme::weight(Weight::Semibold))
                .width(Length::Fill)
                .align_x(Alignment::Center),
        )
        // Swift's `minWidth: 36` and 6 pt either side.
        .width(48.0 * u)
        .padding([5.0 * u, 6.0 * u])
        .on_press(Message::SetSpeed(preset))
        .style(move |_, status| button::Style {
            background: Some(Background::Color(if selected {
                Color {
                    a: 0.55,
                    ..theme::accent()
                }
            } else if status == button::Status::Hovered {
                Color::from_rgba(1.0, 1.0, 1.0, 0.18)
            } else {
                Color::from_rgba(1.0, 1.0, 1.0, 0.1)
            })),
            border: Border::default().rounded(crate::theme::PILL),
            text_color: theme::text(),
            ..button::Style::default()
        })
        .into()
    }))
    .spacing(6.0 * u)
    .into()
}

/// The pitch's slider, and its number, which puts it back to 0.
fn pitch_row<'a>(pitch: Option<i32>, u: f32) -> Element<'a, Message> {
    let label = |words: &'static str| {
        text(words)
            .size(12.0 * u)
            .font(theme::weight(Weight::Semibold))
            .color(Color::from_rgba(1.0, 1.0, 1.0, 0.7))
    };
    let content = match pitch {
        Some(pitch) => row![
            label("Pitch"),
            crate::design::focus::slides(
                1,
                None,
                slider(
                    -playback_speed::PITCH_RANGE..=playback_speed::PITCH_RANGE,
                    pitch,
                    Message::SetPitch,
                )
                .style(|theme, status| {
                    let mut style = crate::player::thick_seek(theme, status);
                    style.rail.backgrounds.0 = Background::Color(theme::accent());
                    style.handle.shape = slider::HandleShape::Circle { radius: 7.0 };
                    style
                }),
            ),
            button(
                text(PlaybackSpeed::pitch_label(pitch))
                    .size(14.0 * u)
                    .font(theme::weight(Weight::Semibold))
                    .width(40.0 * u)
                    .align_x(Alignment::End),
            )
            .padding(0)
            .on_press(Message::SetPitch(0))
            .style(|_, _| button::Style {
                text_color: theme::text(),
                ..button::Style::default()
            }),
        ],
        None => row![label("Pitch needs a newer libmpv")],
    };
    container(content.spacing(10.0 * u).align_y(Alignment::Center))
        .center_y(PITCH * u)
        .padding([0.0, 14.0 * u])
        .into()
}

/// "32 min left", "1 hr, 5 min left" (Swift's abbreviated hours and minutes).
fn time_left(seconds: f64) -> String {
    let minutes = (seconds.max(0.0) / 60.0).round() as u64;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min left"),
        (h, 0) => format!("{h} hr left"),
        (h, m) => format!("{h} hr, {m} min left"),
    }
}

/// Swift `SpeedScale`: ticks per step under a fixed needle, numbers every
/// 0.5×, accent dots at the notches, faded at both ends. Dragging left
/// brings higher speeds under the needle; the wheel steps it.
struct Scale {
    rate: f64,
    u: f32,
}

#[derive(Default)]
struct Drag {
    /// Where the drag began and the speed then.
    start: Option<(f32, f64)>,
}

impl Scale {
    /// Pixels per 1×: 140 points.
    fn per_unit(&self) -> f32 {
        TICK * self.u / playback_speed::STEP as f32
    }
}

impl canvas::Program<Message> for Scale {
    type State = Drag;

    fn update(
        &self,
        state: &mut Drag,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let set = |rate: f64| Some(canvas::Action::publish(Message::SetSpeed(rate)).and_capture());
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let at = cursor.position_over(bounds)?;
                state.start = Some((at.x, self.rate));
                Some(canvas::Action::capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                let (x, rate) = state.start?;
                set(rate - f64::from((position.x - x) / self.per_unit()))
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                state.start.take().map(|_| canvas::Action::capture())
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) if cursor.is_over(bounds) => {
                // Up or right is faster.
                let change = match *delta {
                    mouse::ScrollDelta::Lines { x, y } => {
                        f64::from(if x != 0.0 { -x } else { y }.signum()) * playback_speed::STEP
                    }
                    mouse::ScrollDelta::Pixels { x, y } => {
                        f64::from(if x.abs() > y.abs() { -x } else { y } / self.per_unit())
                    }
                };
                set(self.rate + change)
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        _: &Drag,
        renderer: &iced::Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let (w, h, u) = (bounds.width, bounds.height, self.u);
        let per_unit = self.per_unit();
        let x_of = |value: f64| w / 2.0 + (value - self.rate) as f32 * per_unit;
        // Swift's mask: clear at the ends, full from 12 % in.
        let fade = |x: f32| (x / w).min(1.0 - x / w).clamp(0.0, 0.12) / 0.12;
        let white = |a: f32| Color::from_rgba(1.0, 1.0, 1.0, a);
        let steps = ((playback_speed::HIGHEST - playback_speed::LOWEST) / playback_speed::STEP)
            .round() as usize;
        for i in 0..=steps {
            let x = x_of(playback_speed::LOWEST + i as f64 * playback_speed::STEP);
            if !(0.0..=w).contains(&x) {
                continue;
            }
            // Every fifth tick (0.25×) is full height.
            let tall = if i % 5 == 0 { 20.0 } else { 10.0 } * u;
            frame.fill_rectangle(
                Point::new(x, h - tall),
                Size::new(1.0, tall),
                white(0.4 * fade(x)),
            );
        }
        for notch in NOTCHES {
            let x = x_of(notch);
            frame.fill(
                &Path::circle(Point::new(x, 17.5 * u), 2.5 * u),
                Color {
                    a: fade(x),
                    ..theme::accent()
                },
            );
        }
        for half in 1..=6 {
            let value = f64::from(half) * 0.5;
            let x = x_of(value);
            frame.fill_text(canvas::Text {
                content: format!("{value}"),
                position: Point::new(x, 6.0 * u),
                color: white(0.7 * fade(x)),
                size: Pixels(10.0 * u),
                font: theme::weight(Weight::Semibold),
                align_x: iced::advanced::text::Alignment::Center,
                align_y: Vertical::Center,
                ..canvas::Text::default()
            });
        }
        // The needle, with its glow.
        let needle = |width: f32| {
            Path::rounded_rectangle(
                Point::new(w / 2.0 - width / 2.0, 0.0),
                Size::new(width, h),
                (width / 2.0).into(),
            )
        };
        frame.fill(&needle(8.0), Color { a: 0.25, ..NEEDLE });
        frame.fill(&needle(2.0), NEEDLE);
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        state: &Drag,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if state.start.is_some() {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(bounds) {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::default()
        }
    }
}

/// Swift `SpeedKnob`: a dark knob whose yellow mark turns with the speed,
/// 270° from the slowest to the fastest. Decoration only.
struct Knob {
    rate: f64,
}

impl canvas::Program<Message> for Knob {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &iced::Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let r = bounds.width.min(bounds.height) / 2.0;
        let center = Point::new(bounds.width / 2.0, bounds.height / 2.0);
        let disc = Path::circle(center, r - 0.5);
        // Lit from the top left, as Swift's radial gradient.
        frame.fill(
            &disc,
            canvas::Gradient::Linear(
                canvas::gradient::Linear::new(
                    Point::ORIGIN,
                    Point::new(bounds.width, bounds.height),
                )
                .add_stop(0.0, Color::from_rgb(0.36, 0.36, 0.36))
                .add_stop(1.0, Color::from_rgb(0.11, 0.11, 0.11)),
            ),
        );
        frame.stroke(
            &disc,
            Stroke::default()
                .with_width(1.0)
                .with_color(Color::from_rgba(1.0, 1.0, 1.0, 0.2)),
        );
        let turn = ((self.rate - playback_speed::LOWEST)
            / (playback_speed::HIGHEST - playback_speed::LOWEST)) as f32;
        frame.translate(iced::Vector::new(center.x, center.y));
        frame.rotate((turn * 270.0 - 135.0).to_radians());
        // A 2 × 9 capsule 3 from the top, on a 34 knob.
        let s = r / 17.0;
        frame.fill(
            &Path::rounded_rectangle(
                Point::new(-s, -r + 3.0 * s),
                Size::new(2.0 * s, 9.0 * s),
                s.into(),
            ),
            NEEDLE,
        );
        vec![frame.into_geometry()]
    }
}

/// `chevron.up`.
const CHEVRON_UP: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M5.5 15L12 8.5l6.5 6.5" fill="none" stroke="#fff" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;

#[cfg(test)]
mod tests {
    use super::time_left;

    #[test]
    fn time_left_reads_like_swift() {
        assert_eq!(time_left(32.0 * 60.0), "32 min left");
        assert_eq!(time_left(65.0 * 60.0), "1 hr, 5 min left");
        assert_eq!(time_left(120.0 * 60.0), "2 hr left");
        assert_eq!(time_left(-3.0), "0 min left");
    }
}
