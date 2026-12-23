//! The square crop for a playlist's cover (Swift `CoverCropSheet`): drag the
//! photo under a square window, zoom it, flip it and turn it.

use ::image::{DynamicImage, ImageDecoder, imageops};
use iced::widget::{column, container, image, mouse_area, opaque, row, slider, text};
use iced::{Alignment, Color, ContentFit, Element, Length, Point, Rectangle, Size, Vector, mouse};
use trop::library::playlist_cover_uploader::PlaylistCoverUploader;

use crate::downloads::downloads::{hint, icon_button};
use crate::frame::frame;
use crate::playlist_edit::{self, pill};
use crate::{Message, theme, ui};

/// The window's side.
const SIDE: f32 = 340.0;
const MAX_ZOOM: f32 = 5.0;
/// How much one notch of the wheel zooms.
const NOTCH: f32 = 0.1;
/// A touchpad's px that count as one notch.
const NOTCH_PX: f32 = 40.0;
/// Long side of the photo kept: the crop's short side stays above the
/// uploader's for common photo shapes.
const DECODED: u32 = 2048;
const GLASS: u64 = 23;

/// The photo, and what was done to it.
pub struct Crop {
    /// The playlist it's for; `None` for the new one.
    pub playlist: Option<String>,
    source: DynamicImage,
    turns: u8,
    mirrored: bool,
    shown: DynamicImage,
    handle: image::Handle,
    zoom: f32,
    /// How far the photo's middle is from the window's.
    offset: Vector,
    /// Where the photo was grabbed, and its offset then.
    grabbed: Option<(Point, Vector)>,
    pointer: Point,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Flip,
    Turn,
    Zoom(f32),
    Wheel(mouse::ScrollDelta),
    Grab,
    Move(Point),
    Drop,
    Cancel,
    Done,
}

/// The photo in `bytes`, the right way up and shrunk. Blocking.
pub fn decode(bytes: &[u8]) -> Option<DynamicImage> {
    let reader = ::image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut decoder = reader.into_decoder().ok()?;
    let turned = decoder.orientation().ok()?;
    let mut photo = DynamicImage::from_decoder(decoder).ok()?;
    photo.apply_orientation(turned);
    if photo.width() == 0 || photo.height() == 0 {
        return None;
    }
    if photo.width().max(photo.height()) > DECODED {
        photo = photo.resize(DECODED, DECODED, imageops::FilterType::Triangle);
    }
    Some(photo)
}

impl Crop {
    pub fn new(playlist: Option<String>, source: DynamicImage) -> Self {
        Self {
            playlist,
            shown: source.clone(),
            handle: handle(&source),
            source,
            turns: 0,
            mirrored: false,
            zoom: 1.0,
            offset: Vector::ZERO,
            grabbed: None,
            pointer: Point::ORIGIN,
        }
    }

    /// The photo's size when it just fills the window, times the zoom.
    fn size(&self) -> Size {
        let (width, height) = (self.shown.width() as f32, self.shown.height() as f32);
        let fill = SIDE / width.min(height) * self.zoom;
        Size::new(width * fill, height * fill)
    }

    /// Moves the photo, keeping the window full.
    fn put(&mut self, offset: Vector) {
        let size = self.size();
        let (x, y) = ((size.width - SIDE) / 2.0, (size.height - SIDE) / 2.0);
        self.offset = Vector::new(offset.x.clamp(-x, x), offset.y.clamp(-y, y));
    }

    fn set_zoom(&mut self, zoom: f32) {
        let zoom = zoom.clamp(1.0, MAX_ZOOM);
        // What's in the middle stays there.
        let by = zoom / self.zoom;
        self.zoom = zoom;
        self.put(self.offset * by);
    }

    /// Turns the photo, then flips it, and puts the window back in its middle.
    fn redraw(&mut self) {
        let turned = match self.turns {
            1 => self.source.rotate90(),
            2 => self.source.rotate180(),
            3 => self.source.rotate270(),
            _ => self.source.clone(),
        };
        self.shown = if self.mirrored {
            turned.fliph()
        } else {
            turned
        };
        self.handle = handle(&self.shown);
        self.zoom = 1.0;
        self.offset = Vector::ZERO;
        self.grabbed = None;
    }

    /// Everything but `Cancel` and `Done`.
    pub fn update(&mut self, message: Msg) {
        match message {
            Msg::Flip => {
                self.mirrored = !self.mirrored;
                self.redraw();
            }
            Msg::Turn => {
                self.turns = (self.turns + 1) % 4;
                self.redraw();
            }
            Msg::Zoom(zoom) => self.set_zoom(zoom),
            Msg::Wheel(delta) => {
                let notches = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => y,
                    mouse::ScrollDelta::Pixels { y, .. } => y / NOTCH_PX,
                };
                self.set_zoom(self.zoom * (1.0 + notches * NOTCH));
            }
            Msg::Grab => self.grabbed = Some((self.pointer, self.offset)),
            Msg::Move(at) => {
                self.pointer = at;
                if let Some((from, offset)) = self.grabbed {
                    self.put(offset + (at - from));
                }
            }
            Msg::Drop => self.grabbed = None,
            Msg::Cancel | Msg::Done => {}
        }
    }

    /// What's inside the window, as a JPEG at most the uploader's side. Slow.
    pub fn jpeg(self) -> Option<Vec<u8>> {
        let size = self.size();
        let factor = self.shown.width() as f32 / size.width;
        let side = ((SIDE * factor).round() as u32)
            .min(self.shown.width())
            .min(self.shown.height())
            .max(1);
        let from = |whole: f32, offset: f32, pixels: u32| {
            let at = (((whole - SIDE) / 2.0 - offset) * factor).round().max(0.0);
            (at as u32).min(pixels - side)
        };
        let x = from(size.width, self.offset.x, self.shown.width());
        let y = from(size.height, self.offset.y, self.shown.height());
        let out = side.min(PlaylistCoverUploader::COVER_SIDE);
        let square = self
            .shown
            .crop_imm(x, y, side, side)
            .resize_exact(out, out, imageops::FilterType::Lanczos3)
            .to_rgb8();
        let mut jpeg = Vec::new();
        ::image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 85)
            .encode_image(&square)
            .ok()?;
        Some(jpeg)
    }

    pub fn view(&self) -> Element<'_, Message> {
        let msg = |message| Message::PlaylistEdit(playlist_edit::Msg::Crop(message));
        let size = self.size();
        let window = Rectangle::with_size(Size::new(SIDE, SIDE));
        let place = Rectangle::new(
            Point::new(
                (SIDE - size.width) / 2.0 + self.offset.x,
                (SIDE - size.height) / 2.0 + self.offset.y,
            ),
            size,
        );
        let photo = image(self.handle.clone())
            .content_fit(ContentFit::Fill)
            .width(Length::Fill)
            .height(Length::Fill);
        let photo = mouse_area(
            container(frame(window, place, photo))
                .width(SIDE)
                .height(SIDE),
        )
        .on_press(msg(Msg::Grab))
        .on_release(msg(Msg::Drop))
        .on_exit(msg(Msg::Drop))
        .on_move(move |at| msg(Msg::Move(at)))
        .on_scroll(move |delta| msg(Msg::Wheel(delta)))
        .interaction(if self.grabbed.is_some() {
            mouse::Interaction::Grabbing
        } else {
            mouse::Interaction::Grab
        });
        let tool =
            |label: &str, glyph, message| hint(icon_button(glyph, msg(message)), label.to_owned());
        let card = column![
            text("Crop Cover")
                .size(18)
                .font(theme::weight(iced::font::Weight::Bold)),
            photo,
            row![
                text("Zoom").size(13).color(theme::secondary()),
                crate::design::focus::slides(
                    10,
                    None,
                    slider(1.0..=MAX_ZOOM, self.zoom, move |zoom| msg(Msg::Zoom(zoom)))
                        .step(0.01_f32)
                        .style(crate::seek_style)
                ),
                tool("Flip", icons::FLIP, Msg::Flip),
                tool("Rotate", icons::TURN, Msg::Turn),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
            row![
                iced::widget::Space::new().width(Length::Fill),
                pill("Cancel", None, Some(msg(Msg::Cancel)), false),
                ui::accent_button("Done", None, Some(msg(Msg::Done))),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(16)
        .width(SIDE);
        let card = ui::glass_hug(GLASS, 28.0, container(card).padding(22));
        opaque(
            container(opaque(card))
                .center(Length::Fill)
                .style(|_| container::background(Color::BLACK.scale_alpha(0.6))),
        )
    }
}

fn handle(photo: &DynamicImage) -> image::Handle {
    image::Handle::from_rgba(photo.width(), photo.height(), photo.to_rgba8().into_raw())
}

/// Glyphs, 24×24, white; `ui::icon` tints them.
mod icons {
    /// Two triangles on either side of a line.
    pub const FLIP: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 4v16M9 7v10H3.5z"/><path fill="#fff" d="M15 7v10h5.5z"/></g></svg>"##;
    /// An arrow going round clockwise.
    pub const TURN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" d="M19 12.5a7 7 0 1 1-2.3-5.2L19 9.5M19 4.5v5h-5"/></svg>"##;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Red on the left, blue on the right.
    fn photo() -> DynamicImage {
        DynamicImage::ImageRgb8(::image::RgbImage::from_fn(200, 100, |x, _| {
            ::image::Rgb(if x < 100 { [255, 0, 0] } else { [0, 0, 255] })
        }))
    }

    /// The crop's side, and whether its middle is red.
    fn made(crop: Crop) -> (u32, bool) {
        let out = ::image::load_from_memory(&crop.jpeg().unwrap())
            .unwrap()
            .to_rgb8();
        assert_eq!(out.width(), out.height());
        let middle = out.get_pixel(out.width() / 2, out.height() / 2);
        (out.width(), middle[0] > middle[2])
    }

    #[test]
    fn the_crop_is_what_the_window_shows() {
        let moved = |x: f32| {
            let mut crop = Crop::new(None, photo());
            crop.update(Msg::Grab);
            crop.update(Msg::Move(Point::new(x, 50.0)));
            crop.update(Msg::Drop);
            crop
        };
        // As far as it goes either way, never past the photo's edge.
        assert_eq!(made(moved(9000.0)), (100, true));
        assert_eq!(made(moved(-9000.0)), (100, false));
        let mut flipped = moved(0.0);
        flipped.update(Msg::Flip);
        flipped.update(Msg::Grab);
        flipped.update(Msg::Move(Point::new(9000.0, 0.0)));
        assert_eq!(made(flipped), (100, false));
        let mut zoomed = moved(0.0);
        zoomed.update(Msg::Zoom(2.0));
        zoomed.update(Msg::Grab);
        zoomed.update(Msg::Move(Point::new(9000.0, 0.0)));
        assert_eq!(made(zoomed), (50, true));
        assert!(decode(b"not an image").is_none());
    }
}
