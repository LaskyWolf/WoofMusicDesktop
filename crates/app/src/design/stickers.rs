//! `Shared/Stickers.swift`: cut-out drawings with a white edge, built as SVGs.

use std::fmt::Write;

use iced::widget::{Svg, svg};
use image::RgbaImage;

use crate::theme;

/// Room round the drawing for its white edge and its shadow.
const MARGIN: f32 = 16.0;
/// The room mobile leaves, so sizes here mean the same as they do there.
const MOBILE_MARGIN: f32 = 10.0;
/// What a sticker takes for each pixel of its size.
pub const ROOM: f32 = (100.0 + MARGIN * 2.0) / (100.0 + MOBILE_MARGIN * 2.0);
const EDGE: f32 = 16.0;
const WHITE: u32 = 0xffffff;

/// A drawing in a box of 100 by 100, painted from its first part to its last.
pub type Art = &'static [Part];

#[derive(Clone, Copy)]
pub struct Part {
    shape: Shape,
    color: u32,
    /// `None` fills the shape. Otherwise it's a line this thick.
    width: Option<f32>,
    /// Degrees to the right around the middle of the box.
    turn: f32,
}

#[derive(Clone, Copy)]
enum Shape {
    Path(&'static str),
    Oval([f32; 4]),
    /// x, y, width, height and corner radius.
    Bar([f32; 5]),
}

pub const fn fill(path: &'static str, color: u32) -> Part {
    part(Shape::Path(path), color)
}

pub const fn line(path: &'static str, color: u32, width: f32) -> Part {
    Part {
        width: Some(width),
        ..fill(path, color)
    }
}

pub const fn dot(x: f32, y: f32, radius: f32, color: u32) -> Part {
    part(Shape::Oval([x, y, radius, radius]), color)
}

pub const fn bar(x: f32, y: f32, width: f32, height: f32, radius: f32, color: u32) -> Part {
    part(Shape::Bar([x, y, width, height, radius]), color)
}

/// Turns a part to the right around the middle of the box.
pub const fn turned(part: Part, turn: f32) -> Part {
    Part { turn, ..part }
}

const fn part(shape: Shape, color: u32) -> Part {
    Part {
        shape,
        color,
        width: None,
        turn: 0.0,
    }
}

/// Swift `PupBrush`: writes SVG shapes in their own colours, or in white and
/// `edge` / 2 bigger all round for the sticker's edge.
pub struct Brush<'a> {
    pub out: &'a mut String,
    pub edge: Option<f32>,
}

impl Brush<'_> {
    pub fn fill(&mut self, path: &str, color: u32) {
        self.shape(&format!("<path d=\"{path}\""), color, None);
    }

    pub fn line(&mut self, path: &str, color: u32, width: f32) {
        self.shape(&format!("<path d=\"{path}\""), color, Some(width));
    }

    pub fn oval(&mut self, x: f32, y: f32, radius_x: f32, radius_y: f32, color: u32) {
        let oval = format!("<ellipse cx=\"{x}\" cy=\"{y}\" rx=\"{radius_x}\" ry=\"{radius_y}\"");
        self.shape(&oval, color, None);
    }

    pub fn bar(&mut self, [x, y, width, height, radius]: [f32; 5], color: u32) {
        let bar = format!(
            "<rect x=\"{x}\" y=\"{y}\" width=\"{width}\" height=\"{height}\" rx=\"{radius}\""
        );
        self.shape(&bar, color, None);
    }

    /// Draws with an SVG `transform` or `opacity`.
    pub fn group(&mut self, attributes: &str, draw: impl FnOnce(&mut Brush)) {
        let _ = write!(self.out, "<g {attributes}>");
        draw(self);
        self.out.push_str("</g>");
    }

    /// `element` is a shape's tag without its end.
    fn shape(&mut self, element: &str, color: u32, width: Option<f32>) {
        let color = if self.edge.is_some() { WHITE } else { color };
        let fill = match width {
            Some(_) => "none".to_owned(),
            None => format!("#{color:06x}"),
        };
        let stroke = width.unwrap_or(0.0) + self.edge.unwrap_or(0.0);
        let _ = write!(
            self.out,
            "{element} fill=\"{fill}\" stroke=\"#{color:06x}\" stroke-width=\"{stroke}\"/>"
        );
    }

    /// In its own colours, or all in `color`.
    pub fn draw(&mut self, art: Art, color: Option<u32>) {
        for part in art {
            let turn = format!("transform=\"rotate({} 50 50)\"", part.turn);
            self.group(&turn, |brush| {
                let color = color.unwrap_or(part.color);
                match (part.shape, part.width) {
                    (Shape::Path(path), Some(width)) => brush.line(path, color, width),
                    (Shape::Path(path), None) => brush.fill(path, color),
                    (Shape::Oval([x, y, rx, ry]), _) => brush.oval(x, y, rx, ry, color),
                    (Shape::Bar(bar), _) => brush.bar(bar, color),
                }
            });
        }
    }
}

/// Draws everything twice: first the white edge, then the colours.
pub fn cut_out(out: &mut String, edge: f32, draw: impl Fn(&mut Brush)) {
    for edge in [Some(edge), None] {
        draw(&mut Brush { out, edge });
    }
}

/// An SVG of `[x, y, width, height]`. `unit` is how many of its units one
/// pixel is, for a sticker's shadow; `None` leaves the shadow out.
pub fn document(area: [f32; 4], unit: Option<f32>, content: &str) -> svg::Handle {
    svg::Handle::from_memory(markup(area, unit, content).into_bytes())
}

/// `document` without a shadow as a picture `pixels` wide, for what's drawn
/// squashed or at a new size on every frame.
pub fn pixels(area: [f32; 4], content: &str, pixels: u32) -> Option<RgbaImage> {
    let drawing = resvg::usvg::Tree::from_str(&markup(area, None, content), &Default::default())
        .inspect_err(|error| log::error!("Could not draw a picture: {error}"))
        .ok()?;
    let scale = pixels as f32 / area[2];
    let height = (area[3] * scale).round() as u32;
    let mut canvas = resvg::tiny_skia::Pixmap::new(pixels, height)?;
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&drawing, transform, &mut canvas.as_mut());
    let colors = canvas.pixels().iter().flat_map(|pixel| {
        let pixel = pixel.demultiply();
        [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()]
    });
    RgbaImage::from_raw(pixels, height, colors.collect())
}

fn markup([x, y, width, height]: [f32; 4], unit: Option<f32>, content: &str) -> String {
    // The thin shadow keeps the white edge visible on a white page. The soft
    // one lifts the sticker off it. Both are in pixels, whatever the size.
    let (defs, filter) = match unit {
        Some(unit) => {
            let shadow = |y: f32, blur: f32, opacity: f32| {
                format!(
                    "<feDropShadow dx=\"0\" dy=\"{}\" stdDeviation=\"{}\" flood-opacity=\"{opacity}\"/>",
                    y * unit,
                    blur / 2.0 * unit
                )
            };
            let defs = format!(
                "<defs><filter id=\"shadow\" filterUnits=\"userSpaceOnUse\" \
                 x=\"{x}\" y=\"{y}\" width=\"{width}\" height=\"{height}\">{}{}</filter></defs>",
                shadow(1.0, 1.0, 0.27),
                shadow(3.0, 4.0, 0.2)
            );
            (defs, " filter=\"url(#shadow)\"")
        }
        None => (String::new(), ""),
    };
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{x} {y} {width} {height}\">{defs}\
         <g stroke-linecap=\"round\" stroke-linejoin=\"round\"{filter}>{content}</g></svg>"
    )
}

/// The whole sticker in its 100 by 100 box, for a bigger drawing.
pub fn draw(out: &mut String, art: Art) {
    cut_out(out, EDGE, |brush| brush.draw(art, None));
}

/// A sticker that takes a little more than `size`, for its shadow. It's turned
/// by `degrees` in the SVG: iced turns the finished picture, with rough edges.
pub fn sticker<'a>(art: Art, size: f32, degrees: f32) -> Svg<'a> {
    sized(handle(art, size, degrees), size)
}

/// `sticker`'s picture, for widgets that draw it themselves.
pub fn handle(art: Art, size: f32, degrees: f32) -> svg::Handle {
    picture(art, None, size, degrees)
}

/// `handle` with every part in `color`, still with its white edge and shadow.
pub fn tinted(art: Art, color: iced::Color, size: f32, degrees: f32) -> svg::Handle {
    let [r, g, b, _] = color.into_rgba8();
    picture(art, Some(u32::from_be_bytes([0, r, g, b])), size, degrees)
}

fn picture(art: Art, color: Option<u32>, size: f32, degrees: f32) -> svg::Handle {
    let mut content = format!("<g transform=\"rotate({degrees} 50 50)\">");
    cut_out(&mut content, EDGE, |brush| brush.draw(art, color));
    content.push_str("</g>");
    document(
        BOX_AREA,
        Some((100.0 + MOBILE_MARGIN * 2.0) / size),
        &content,
    )
}

/// Only its shape in grey, like an empty place in a sticker album.
pub fn missing<'a>(art: Art, size: f32) -> Svg<'a> {
    sized(silhouette(art, theme::missing()), size)
}

/// Only the shape of `art`, all in `color`, in the same box as `handle`.
pub fn silhouette(art: Art, color: iced::Color) -> svg::Handle {
    let mut content = String::new();
    let mut brush = Brush {
        out: &mut content,
        edge: None,
    };
    let [r, g, b, _] = color.into_rgba8();
    brush.draw(art, Some(u32::from_be_bytes([0, r, g, b])));
    document(BOX_AREA, None, &content)
}

/// The box a sticker's picture covers: the drawing and room for its edge and shadow.
const BOX_AREA: [f32; 4] = [-MARGIN, -MARGIN, 100.0 + MARGIN * 2.0, 100.0 + MARGIN * 2.0];

fn sized<'a>(handle: svg::Handle, size: f32) -> Svg<'a> {
    let side = size * ROOM;
    svg(handle).width(side).height(side)
}

pub const HEART: Art = &[
    fill(
        "M50 90C50 90 8 64 8 36C8 20 19 11 31 11C40 11 47 16 50 24C53 16 60 11 69 11C81 11 92 20 92 36C92 64 50 90 50 90Z",
        0xff4f79,
    ),
    line("M84 40Q80 58 60 74", 0xd9264f, 6.0),
    line("M21 38Q20 26 32 23", 0xffc2d1, 7.0),
];

pub const CLOCK: Art = &[
    line("M27 81L20 90M73 81L80 90", 0xd18b00, 15.0),
    dot(50.0, 48.0, 44.0, 0xffbe0b),
    dot(50.0, 48.0, 29.0, 0xfffaf0),
    dot(50.0, 26.0, 2.75, 0xe0a100),
    dot(50.0, 70.0, 2.75, 0xe0a100),
    dot(28.0, 48.0, 2.75, 0xe0a100),
    dot(72.0, 48.0, 2.75, 0xe0a100),
    line("M50 34L50 48L61 55", 0x33260a, 8.5),
    line("M14 40Q19 22 36 15", 0xffe98f, 6.0),
];

pub const TROPHY: Art = &[
    line(
        "M26 24L12 24Q11 46 30 49M74 24L88 24Q89 46 70 49",
        0xe08a00,
        9.0,
    ),
    bar(43.0, 56.0, 14.0, 22.0, 3.0, 0xe08a00),
    bar(29.0, 76.0, 42.0, 15.0, 6.0, 0x7a4b1d),
    fill("M24 9L76 9L76 36Q76 64 50 64Q24 64 24 36Z", 0xffb61c),
    fill(
        "M50.00 20.00L53.70 28.90L63.31 29.67L55.99 35.95L58.23 45.33L50.00 40.30L41.77 45.33L44.01 35.95L36.69 29.67L46.30 28.90Z",
        0xfff3cf,
    ),
    line("M33 18L33 36", 0xffe08a, 6.0),
];

pub const DOWNLOAD: Art = &[
    line(
        "M15 66L15 74Q15 85 26 85L74 85Q85 85 85 74L85 66",
        0x5b34c9,
        20.0,
    ),
    line("M27 86L73 86", 0x8f6cf0, 5.0),
    bar(35.0, 8.0, 30.0, 40.0, 9.0, 0xa884ff),
    fill("M24 39L76 39L50 62Z", 0xa884ff),
    line("M24 39L76 39L50 62Z", 0xa884ff, 14.0),
    line("M43 18L43 34", 0xdfd1ff, 6.5),
];

/// A ribbon bookmark: saved to the library.
/// Four toes and a pad: the share card's Paws look and its footer.
pub const PAW: Art = &[
    dot(22.0, 41.0, 11.0, 0x45bfb3),
    dot(39.0, 22.0, 12.0, 0x45bfb3),
    dot(61.0, 22.0, 12.0, 0x45bfb3),
    dot(78.0, 41.0, 11.0, 0x45bfb3),
    fill(
        "M50 50C66 50 80 66 80 78C80 90 70 94 62 92C56 91 54 88 50 88C46 88 44 91 38 92C30 94 20 90 20 78C20 66 34 50 50 50Z",
        0x45bfb3,
    ),
];

pub const BOOKMARK: Art = &[
    fill(
        "M29 9L71 9Q80 9 80 18L80 89Q80 93 76 91L50 72L24 91Q20 93 20 89L20 18Q20 9 29 9Z",
        0xffb020,
    ),
    line("M73 22L73 79", 0xe08600, 6.0),
    line("M30 20L30 46", 0xffe7a3, 7.0),
];
pub const PIN: Art = &[
    line("M50 58L50 90", 0x8a93a5, 6.0),
    fill(
        "M33 12L67 12Q71 12 70 16L66 24L66 42Q79 48 78 60L22 60Q21 48 34 42L34 24L30 16Q29 12 33 12Z",
        0xe0453a,
    ),
    line("M43 22L43 43", 0xff958b, 5.0),
];

pub const BELL: Art = &[
    dot(50.0, 85.0, 13.0, 0xb9570a),
    line("M50 13L50 17", 0xffb02e, 14.0),
    fill(
        "M50 14C28 14 22 30 22 45C22 58 17 62 13 68L87 68C83 62 78 58 78 45C78 30 72 14 50 14Z",
        0xffb02e,
    ),
    line("M15 73L85 73", 0xe8841a, 16.0),
    line("M36 31Q32 38 32 48", 0xffe2a8, 7.0),
];

pub const SEARCH: Art = &[
    line("M63 63L84 84", 0xe0453a, 15.0),
    dot(42.0, 42.0, 32.0, 0x2f7bff),
    dot(42.0, 42.0, 22.0, 0xd7ecff),
    line("M30 40Q31 30 40 28", 0xffffff, 5.0),
];

pub const UNPLUGGED: Art = &[
    line("M6 86Q10 68 24 64M94 14Q88 30 76 36", 0x5a6272, 7.0),
    turned(bar(8.0, 34.0, 27.0, 32.0, 8.0, 0xe0453a), -38.0),
    turned(bar(34.0, 40.0, 13.0, 6.0, 2.0, 0x8a93a5), -38.0),
    turned(bar(34.0, 54.0, 13.0, 6.0, 2.0, 0x8a93a5), -38.0),
    turned(bar(65.0, 34.0, 27.0, 32.0, 8.0, 0xff7a6e), -38.0),
    turned(bar(62.0, 40.0, 8.0, 6.0, 2.0, 0x5d120d), -38.0),
    turned(bar(62.0, 54.0, 8.0, 6.0, 2.0, 0x5d120d), -38.0),
];
