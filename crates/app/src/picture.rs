//! Pictures and videos of views, drawn without a window: as sharp as Swift's
//! whatever the window's size, and saved or copied.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use ::image::codecs::jpeg::JpegEncoder;
use ::image::{DynamicImage, RgbaImage};
use iced::advanced::image::{Allocation, Handle, Renderer as _};
use iced::advanced::layout::{Layout, Limits};
use iced::advanced::renderer::{Headless, Renderer as _, Style};
use iced::advanced::widget::Tree;
use iced::{Color, Element, Pixels, Rectangle, Size, mouse};
use trop::services::video_file;

use crate::{Message, theme};

/// A 360×640 card becomes 1080×1920, as Swift shares it.
const SCALE: f32 = 3.0;
/// Swift `ShareCardVideo.framesPerSecond`.
const FPS: u32 = 24;
const JPEG_QUALITY: u8 = 95;

/// Blocks while it starts and draws.
pub struct Painter {
    renderer: iced::Renderer,
    /// iced forgets an image nothing holds.
    _images: Vec<Allocation>,
}

impl Painter {
    /// `images` are the ones its views show: iced loads any other only after
    /// it has drawn the view without it.
    pub fn new<'a>(images: impl IntoIterator<Item = &'a Handle>) -> Result<Self, String> {
        let text_size = Pixels(16.0);
        let renderer = <iced::Renderer as Headless>::new(theme::FONT, text_size, None);
        let renderer =
            iced::futures::executor::block_on(renderer).ok_or("this computer can't draw it")?;
        let images = images
            .into_iter()
            .map(|image| renderer.load_image(image))
            .collect::<Result<_, _>>()
            .map_err(|error| error.to_string())?;
        Ok(Self {
            renderer,
            _images: images,
        })
    }

    pub fn draw(&mut self, mut view: Element<'_, Message>, size: Size) -> RgbaImage {
        let bounds = Rectangle::with_size(size);
        let mut tree = Tree::new(&view);
        let limits = Limits::new(Size::ZERO, size);
        let node = view
            .as_widget_mut()
            .layout(&mut tree, &self.renderer, &limits);
        self.renderer.reset(bounds);
        view.as_widget().draw(
            &tree,
            &mut self.renderer,
            &iced::Theme::Dark,
            &Style {
                text_color: Color::WHITE,
            },
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &bounds,
        );
        let pixels = Size::new(
            (size.width * SCALE).round() as u32,
            (size.height * SCALE).round() as u32,
        );
        let rgba = self.renderer.screenshot(pixels, SCALE, Color::BLACK);
        RgbaImage::from_raw(pixels.width, pixels.height, rgba).expect("a pixel has four bytes")
    }
}

/// Saves a PNG in the Pictures folder.
pub fn save(picture: &RgbaImage, name: &str) -> Result<PathBuf, String> {
    let path = free_path(dirs::picture_dir(), name, "png")?;
    picture.save(&path).map_err(|error| error.to_string())?;
    Ok(path)
}

pub fn copy(picture: RgbaImage) -> Result<(), String> {
    // On Linux the clipboard has the picture only while this is there.
    static CLIPBOARD: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);
    let (width, height) = picture.dimensions();
    let mut clipboard = CLIPBOARD.lock().unwrap_or_else(PoisonError::into_inner);
    if clipboard.is_none() {
        *clipboard = Some(arboard::Clipboard::new().map_err(|error| error.to_string())?);
    }
    clipboard
        .as_mut()
        .expect("it was just opened")
        .set_image(arboard::ImageData {
            width: width as usize,
            height: height as usize,
            bytes: picture.into_raw().into(),
        })
        .map_err(|error| error.to_string())
}

/// Saves a looping MP4 of `seconds` in the Videos folder; `draw` gets how far
/// into the loop each picture is, 0..1. `drawn` counts the pictures, of
/// `frames(seconds)`. `None` when nothing else has `drawn` any more.
pub fn save_video(
    seconds: u32,
    name: &str,
    drawn: &Arc<AtomicU32>,
    mut draw: impl FnMut(f32) -> RgbaImage,
) -> Result<Option<PathBuf>, String> {
    let text = |error: std::io::Error| error.to_string();
    let folder = Scratch::new().map_err(text)?;
    let cancelled = || Arc::strong_count(drawn) == 1;
    let count = frames(seconds);
    let mut pictures = Vec::new();
    for frame in 0..count {
        if cancelled() {
            return Ok(None);
        }
        let picture = DynamicImage::from(draw(frame as f32 / count as f32)).into_rgb8();
        let path = folder.0.join(format!("{frame}.jpg"));
        let file = fs::File::create(&path).map_err(text)?;
        picture
            .write_with_encoder(JpegEncoder::new_with_quality(
                std::io::BufWriter::new(file),
                JPEG_QUALITY,
            ))
            .map_err(|error| error.to_string())?;
        pictures.push(path);
        drawn.store(frame + 1, Ordering::Relaxed);
    }
    let video = folder.0.join("video.mp4");
    video_file::encode(&pictures, FPS, &folder.0.join("list.txt"), &video)?;
    if cancelled() {
        return Ok(None);
    }
    let path = free_path(dirs::video_dir(), name, "mp4")?;
    // The temporary folder can be on another disk, so it can't be moved.
    fs::copy(&video, &path).map_err(text)?;
    Ok(Some(path))
}

pub fn frames(seconds: u32) -> u32 {
    seconds * FPS
}

/// A temporary folder, deleted when this is dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> std::io::Result<Self> {
        let name = format!("woofmusic-{:016x}", fastrand::u64(..));
        let path = std::env::temp_dir().join(name);
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            log::warn!("Temporary video files not deleted: {error}");
        }
    }
}

/// A new file's path in WoofMusic's part of `folder`, or of the home folder;
/// a taken name gets " 2", " 3"…
fn free_path(folder: Option<PathBuf>, name: &str, extension: &str) -> Result<PathBuf, String> {
    let folder = folder
        .or_else(dirs::home_dir)
        .ok_or("there is no folder for it")?
        .join("WoofMusic");
    fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    Ok(free_name(&folder, &clean_file_name(name), extension))
}

fn free_name(folder: &Path, name: &str, extension: &str) -> PathBuf {
    (1..)
        .map(|n| match n {
            1 => folder.join(format!("{name}.{extension}")),
            n => folder.join(format!("{name} {n}.{extension}")),
        })
        .find(|path| !path.exists())
        .expect("some name is free")
}

/// A name every file system takes: no separators or control characters, at
/// most 60 characters (a name over 255 bytes cannot be created), never empty.
fn clean_file_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                '-'
            } else {
                c
            }
        })
        .take(60)
        .collect();
    match clean.trim().trim_matches('.') {
        "" => "Woof card".into(),
        name => name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_name_is_a_valid_short_file_name_nothing_has() {
        assert_eq!(
            clean_file_name("AC/DC – Back: In Black"),
            "AC-DC – Back- In Black"
        );
        assert_eq!(clean_file_name("a\nb\0c"), "a-b-c");
        assert_eq!(clean_file_name(".."), "Woof card");
        assert_eq!(clean_file_name("  "), "Woof card");
        // Room is left for " 12.png" under the 255-byte limit.
        assert!(clean_file_name(&"😀".repeat(500)).len() + 8 <= 255);

        let folder = Scratch::new().unwrap();
        let name = || free_name(&folder.0, "Song", "png");
        assert_eq!(name(), folder.0.join("Song.png"));
        fs::write(name(), "").unwrap();
        fs::write(name(), "").unwrap();
        assert_eq!(name(), folder.0.join("Song 3.png"));
        let path = folder.0.clone();
        drop(folder);
        assert!(!path.exists());
    }

    #[test]
    fn a_video_stops_once_nothing_waits_for_it() {
        let drawn = Arc::new(AtomicU32::new(0));
        let mut waits = Some(drawn.clone());
        let made = save_video(1, "Song", &drawn, |phase| {
            if phase >= 0.5 {
                waits = None;
            }
            RgbaImage::new(2, 2)
        });
        assert_eq!(made, Ok(None));
        assert_eq!(drawn.load(Ordering::Relaxed), frames(1) / 2 + 1);
    }
}
