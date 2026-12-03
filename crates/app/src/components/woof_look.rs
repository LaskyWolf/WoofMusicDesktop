//! `Trop/Components/WoofLook.swift`: the Woof website's sticker look.

use iced::advanced::text::{Paragraph as _, Renderer as TextRenderer, Text};
use iced::alignment::Vertical;
use iced::widget::canvas::{self, Frame};
use iced::widget::{Svg, column, container, stack, svg, text};
use iced::{Alignment, Color, Element, Font, Length, Padding, Point, Radians, Rectangle, Size};

use crate::stickers::{self, Art};
use crate::{Message, pup, share_card, theme};

/// The sticker colours.
#[derive(Clone, Copy)]
pub struct Look {
    /// A page's ground, the text on it and its softer text.
    pub ground: Color,
    pub ink: Color,
    pub soft: Color,
    /// The main button and its text.
    pub main: Color,
    pub on_main: Color,
    pub field: Color,
    pub bad: Color,
}

pub const LIGHT: Look = Look {
    ground: hex(0x52d3a2),
    ink: hex(0x04261a),
    soft: hex(0x0b4130),
    main: hex(0x04261a),
    on_main: Color::WHITE,
    field: hex(0xfdfdfb),
    bad: hex(0x7a1020),
};
const DARK: Look = Look {
    ground: hex(0x0b3a2a),
    ink: hex(0xf3fff9),
    soft: hex(0xb9e3d1),
    main: hex(0xffe23a),
    on_main: hex(0x1a1b20),
    field: hex(0x14523d),
    bad: hex(0xffb3bd),
};
/// The text on a sticker.
const LABEL_INK: Color = hex(0x1a1b20);

pub fn look() -> Look {
    if theme::light() { LIGHT } else { DARK }
}

pub const fn hex(color: u32) -> Color {
    let [_, r, g, b] = color.to_be_bytes();
    Color::from_rgb8(r, g, b)
}

/// The colour `t` of the way from one to the other.
pub fn blend(from: Color, to: Color, t: f32) -> Color {
    let mix = |a: f32, b: f32| a + (b - a) * t;
    Color::from_rgb(mix(from.r, to.r), mix(from.g, to.g), mix(from.b, to.b))
}

/// How wide one line is in `font`.
pub fn width_of(line: &str, size: f32, font: Font) -> f32 {
    type Paragraph = <iced::Renderer as TextRenderer>::Paragraph;
    Paragraph::with_text(Text {
        content: line,
        bounds: Size::INFINITE,
        size: size.into(),
        line_height: text::LineHeight::Relative(1.0),
        font,
        align_x: text::Alignment::Default,
        align_y: Vertical::Top,
        shaping: text::Shaping::Advanced,
        wrapping: text::Wrapping::None,
    })
    .min_width()
}

/// SwiftUI's `minimumScaleFactor`: the size at which `line` in Bricolage fits `width`, down
/// to `least` of `size`. After that it's cut off.
pub fn fitting(line: &str, size: f32, width: f32, least: f32) -> (String, f32) {
    let size = size * (width / width_of(line, size, theme::BRICOLAGE).max(1.0)).clamp(least, 1.0);
    let mut shown = line.to_owned();
    let mut kept = line.to_owned();
    while width_of(&shown, size, theme::BRICOLAGE) > width + 0.5 && kept.pop().is_some() {
        shown = format!("{}…", kept.trim_end());
    }
    (shown, size)
}

/// `content` with nothing round it: its outer `room` doesn't take any space.
pub fn overhang<'a>(content: impl Into<Element<'a, Message>>, room: f32) -> Element<'a, Message> {
    container(content).padding(Padding::new(-room)).into()
}

/// Room round a turned label or picture for its corners and its shadow.
pub const ROOM: f32 = 16.0;

/// A word on a coloured sticker with a white edge, turned by `degrees` and
/// `scale` of its size. `width` is all the room it has.
pub fn sticker_label<'a>(
    line: &str,
    fill: Color,
    size: f32,
    degrees: f32,
    width: f32,
    scale: f32,
) -> Element<'a, Message> {
    const LEAST: f32 = 0.7;
    const LINE: f32 = 1.2;
    // What the two borders take on each side, in text sizes.
    const PADDING: f32 = 0.45;
    const EDGE: f32 = 0.2;
    let (line, size) = fitting(line, size, width / (1.0 + 0.3 / LEAST), LEAST);
    let inner = Size::new(
        width_of(&line, size, theme::BRICOLAGE) + size * PADDING * 2.0,
        size * (LINE + 0.2),
    );
    let edge = size * EDGE;
    let outer = Size::new(inner.width + edge * 2.0, inner.height + edge * 2.0);
    let full = Size::new(outer.width + ROOM * 2.0, outer.height + ROOM * 2.0);
    let middle = Point::new(full.width / 2.0, full.height / 2.0);

    let [r, g, b, _] = fill.into_rgba8();
    let fill = u32::from_be_bytes([0, r, g, b]);
    let mut back = String::new();
    let mut brush = stickers::Brush {
        out: &mut back,
        edge: None,
    };
    let place = format!(
        "transform=\"translate({} {}) rotate({degrees}) scale({scale})\"",
        middle.x, middle.y
    );
    brush.group(&place, |brush| {
        let bar = |size: Size, radius: f32| {
            [
                -size.width / 2.0,
                -size.height / 2.0,
                size.width,
                size.height,
                radius,
            ]
        };
        brush.bar(bar(outer, size * (PADDING + EDGE)), 0xffffff);
        brush.bar(bar(inner, size * PADDING), fill);
    });
    let back = svg(stickers::document(
        [0.0, 0.0, full.width, full.height],
        Some(1.0),
        &back,
    ))
    .width(full.width)
    .height(full.height);
    let word = share_card::paint(full.width, full.height, move |frame, _| {
        turned(frame, middle, degrees, scale, |frame| {
            frame.fill_text(canvas::Text {
                content: line.clone(),
                color: LABEL_INK,
                size: size.into(),
                line_height: text::LineHeight::Relative(LINE),
                font: theme::BRICOLAGE,
                align_x: text::Alignment::Center,
                align_y: Vertical::Center,
                shaping: text::Shaping::Advanced,
                ..canvas::Text::default()
            });
        });
    });
    overhang(stack![back, word], ROOM)
}

/// Draws around `middle`, which becomes (0, 0).
pub fn turned(
    frame: &mut Frame,
    middle: Point,
    degrees: f32,
    scale: f32,
    draw: impl FnOnce(&mut Frame),
) {
    frame.with_save(|frame| {
        frame.translate(middle - Point::ORIGIN);
        frame.rotate(Radians(degrees.to_radians()));
        // A frame can't draw at nothing.
        frame.scale(scale.max(0.01));
        draw(frame);
    });
}

/// What's beside the pup on an empty page.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Downloads,
    Search,
    Notifications,
    Library,
    Error,
}

/// An empty page: the pup with a sticker that goes with the page, a title, a
/// line, and what can be done about it.
pub fn empty<'a>(
    page: Page,
    title: impl text::IntoFragment<'a>,
    line: impl text::IntoFragment<'a>,
    action: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    const LINE_WIDTH: f32 = 420.0;
    column![
        pup_beside(page),
        text(title)
            .size(22)
            .font(theme::weight(iced::font::Weight::Bold)),
        container(
            text(line)
                .size(15)
                .color(theme::secondary())
                .align_x(Alignment::Center)
        )
        .max_width(LINE_WIDTH),
    ]
    .push(action)
    .spacing(12)
    .align_x(Alignment::Center)
    .into()
}

fn pup_beside<'a>(page: Page) -> Svg<'a> {
    const SIZE: Size = Size::new(230.0, 172.0);
    let mut out = String::new();
    let group = |out: &mut String, transform: &str, draw: &dyn Fn(&mut String)| {
        out.push_str(&format!("<g transform=\"{transform}\">"));
        draw(out);
        out.push_str("</g>");
    };
    let face = |out: &mut String, is_sad: bool, art: Art| {
        group(out, "translate(97 114) scale(2.63)", &|out| {
            stickers::cut_out(out, pup::EDGE, |brush| {
                pup::front_collar(brush);
                pup::front_face(brush, is_sad);
            });
        });
        let beside = "translate(172 114) rotate(9) scale(0.83) translate(-50 -50)";
        group(out, beside, &|out| stickers::draw(out, art));
    };
    match page {
        Page::Downloads => face(&mut out, false, stickers::DOWNLOAD),
        Page::Search => face(&mut out, false, stickers::SEARCH),
        Page::Error => face(&mut out, true, stickers::UNPLUGGED),
        Page::Library => group(&mut out, "translate(-2 -8) scale(1.86)", &|out| {
            stickers::cut_out(out, pup::EDGE, |brush| pup::asleep(brush, true));
        }),
        // The bell hangs from the collar, where the tag usually is.
        Page::Notifications => group(&mut out, "translate(-2 -8) scale(1.86)", &|out| {
            stickers::cut_out(out, pup::EDGE, |brush| pup::asleep(brush, false));
            group(out, "translate(75 62) scale(0.21)", &|out| {
                stickers::draw(out, stickers::BELL);
            });
        }),
    }
    svg(stickers::document(
        [0.0, 0.0, SIZE.width, SIZE.height],
        Some(1.0),
        &out,
    ))
    .width(SIZE.width)
    .height(SIZE.height)
}

/// What `standing_pup` covers: 54 by 84, with room for its shadow.
const PUP: Rectangle = Rectangle {
    x: -27.0,
    y: -42.0,
    width: 54.0,
    height: 84.0,
};
/// Its width over its height.
pub const PUP_ASPECT: f32 = PUP.width / PUP.height;

/// The whole pup from the front, `width` wide. Its shadow takes no space.
pub fn standing_pup<'a>(width: f32, opacity: f32) -> Element<'a, Message> {
    let unit = PUP.width / width;
    let mut out = String::new();
    stickers::cut_out(&mut out, pup::EDGE, |brush| {
        pup::front_body(brush);
        pup::front_face(brush, false);
    });
    let full = PUP.expand(ROOM * unit);
    let picture = stickers::document([full.x, full.y, full.width, full.height], Some(unit), &out);
    overhang(
        svg(picture)
            .width(full.width / unit)
            .height(full.height / unit)
            .opacity(opacity),
        ROOM,
    )
}

/// A picture cut out with a white edge, in a square of `side`. It's turned by
/// `degrees` and `scale` of its size. `icon` is what shows without a picture.
pub struct CutOut<'a> {
    pub picture: Option<&'a iced::widget::image::Handle>,
    pub icon: &'static [u8],
    pub side: f32,
    pub radius: f32,
    pub edge: f32,
    pub degrees: f32,
    pub scale: f32,
}

impl<'a> CutOut<'a> {
    pub fn view(self) -> Element<'a, Message> {
        let Self {
            side,
            radius,
            edge,
            degrees,
            scale,
            ..
        } = self;
        let full = side + ROOM * 2.0;
        let mut out = String::new();
        let mut brush = stickers::Brush {
            out: &mut out,
            edge: None,
        };
        let place = format!(
            "transform=\"translate({0} {0}) rotate({degrees}) scale({scale})\"",
            full / 2.0
        );
        let inside = side - edge * 2.0;
        brush.group(&place, |brush| {
            brush.bar([-side / 2.0, -side / 2.0, side, side, radius], 0xffffff);
            let [r, g, b, _] = theme::missing().into_rgba8();
            brush.bar(
                [-inside / 2.0, -inside / 2.0, inside, inside, radius - edge],
                u32::from_be_bytes([0, r, g, b]),
            );
        });
        let back = svg(stickers::document([0.0, 0.0, full, full], Some(1.0), &out))
            .width(full)
            .height(full);
        let turn = iced::Rotation::Floating(Radians(degrees.to_radians()));
        let shown = inside * scale;
        let front: Element<'a, Message> = match self.picture {
            Some(picture) => iced::widget::image(picture.clone())
                .width(shown)
                .height(shown)
                .content_fit(iced::ContentFit::Cover)
                .border_radius((radius - edge) * scale)
                .rotation(turn)
                .into(),
            None => crate::ui::icon(self.icon, shown * 0.3)
                .rotation(turn)
                .into(),
        };
        overhang(
            stack![back, container(front).center(Length::Fixed(full))],
            ROOM,
        )
    }
}

/// `content` moved down by `by` without moving what's round it.
pub fn lowered<'a>(content: impl Into<Element<'a, Message>>, by: f32) -> Element<'a, Message> {
    container(content)
        .padding(Padding {
            top: by,
            bottom: -by,
            ..Padding::ZERO
        })
        .into()
}
