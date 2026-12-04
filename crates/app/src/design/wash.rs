//! What's behind a page, as in WoofMusic's `BlurredArtworkBackdrop`: its
//! cover, blurred, across the top. It fades out further down and scrolls with
//! the page. The cover's colours also glow around its picture. The account's
//! pages only have the glow, around its photo. Pages without a picture keep
//! the plain backdrop. `fade` draws it.

use std::sync::Arc;
use std::time::Duration;

use iced::{Color, Point, Task};

use crate::glide::Glide;
use crate::{App, Detail, Load, Message, Route, services, title_bar, ui};

const FADE: Duration = Duration::from_millis(700);

/// The cover starts this far above the page's header and ends this far below
/// its top: Swift's `overflow` and `height`.
const ABOVE: f32 = 300.0;
const BELOW: f32 = 400.0;
pub const TOP: f32 = title_bar::HEIGHT - ABOVE;
pub const HEIGHT: f32 = ABOVE + BELOW;
/// Swift's `opacity`, and where its mask starts to fade.
const OPACITY: f32 = 0.7;
pub const SOLID: f32 = 0.55;

/// The glow's strength beside the picture.
pub const GLOW: f32 = 0.5;

/// A cover, blurred: so soft that a few pixels are enough.
#[derive(Debug)]
pub struct Picture {
    /// `SIDE` by `SIDE`, RGBA.
    pub pixels: Vec<u8>,
    /// The two colours that stand out.
    pub colors: [Color; 2],
}

impl Picture {
    pub const SIDE: u32 = 64;
    /// Swift blurs by 40 pt a cover that fills `HEIGHT`.
    pub const BLUR: f32 = 40.0 / HEIGHT * Self::SIDE as f32;

    /// The pixels for the theme: text stays readable on the brightest and the
    /// darkest covers. The header's text is right on it, unlike Swift's, which
    /// has a card.
    pub fn readable(&self, light: bool) -> Vec<u8> {
        let pixels = self.pixels.as_chunks::<4>().0.iter();
        pixels
            .flat_map(|&[r, g, b, _]| readable(Color::from_rgb8(r, g, b), light).into_rgba8())
            .collect()
    }
}

/// `color`, dark enough for the dark theme's text or light enough for the
/// light one's.
pub fn readable(color: Color, light: bool) -> Color {
    const MOST: f32 = 0.5;
    const LEAST: f32 = 0.55;
    let luma = 0.2126 * color.r + 0.7152 * color.g + 0.0722 * color.b;
    let each = |part: &dyn Fn(f32) -> f32| Color {
        r: part(color.r),
        g: part(color.g),
        b: part(color.b),
        a: color.a,
    };
    if light && luma < LEAST {
        let white = (LEAST - luma) / (1.0 - luma);
        each(&|part| part + (1.0 - part) * white)
    } else if !light && luma > MOST {
        each(&|part| part * MOST / luma)
    } else {
        color
    }
}

/// The picture the glow is around.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
    /// The one in the page's header.
    Header,
    /// The account's photo in the top bar.
    Badge,
}

/// `color` as the glow: as vivid on a dark cover as on a bright one. Greys
/// stay grey.
pub fn glow(color: Color, light: bool) -> Color {
    const BRIGHT: f32 = 0.55;
    const VIVID: f32 = 1.1;
    let most = color.r.max(color.g).max(color.b);
    let brighter = (BRIGHT / most.max(0.1)).max(1.0);
    let grey = (color.r + color.g + color.b) / 3.0;
    let part = |part: f32| ((grey + (part - grey) * VIVID) * brighter).clamp(0.0, 1.0);
    let color = Color::from_rgb(part(color.r), part(color.g), part(color.b));
    readable(color, light)
}

/// Where a picture is in the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub center: Point,
    /// Half its side.
    pub half: f32,
    /// How far past it the glow reaches.
    pub reach: f32,
}

/// One page's.
#[derive(Debug, Clone)]
pub struct Side {
    pub picture: Arc<Picture>,
    pub spot: Spot,
    /// How visible it is, 0 to 1.
    pub shown: f32,
    /// The blurred cover's.
    pub opacity: f32,
}

/// What one frame shows.
#[derive(Debug, Clone, Default)]
pub struct Look {
    /// The page's, and the one before while they change places, in no order.
    pub sides: [Option<Side>; 2],
    /// Where the cover's top is in the window.
    pub top: f32,
}

pub struct Wash {
    /// The picture it shows.
    cover: Option<String>,
    /// It's being blurred, or has been.
    asked: bool,
    sides: [Option<(Arc<Picture>, Face)>; 2],
    /// From the first side to the second.
    turn: Glide,
    shown: Glide,
}

impl Default for Wash {
    fn default() -> Self {
        Self {
            cover: None,
            asked: false,
            sides: [None, None],
            turn: Glide::at(0.0),
            shown: Glide::at(0.0),
        }
    }
}

impl Wash {
    pub fn moving(&self) -> bool {
        self.shown.moving() || self.turn.moving()
    }

    /// `url`'s picture is ready. It takes the side that's seen least.
    pub fn found(&mut self, url: &str, picture: Option<Arc<Picture>>, face: Face) {
        let Some(picture) = picture.filter(|_| self.cover.as_deref() == Some(url)) else {
            return;
        };
        let hidden = self.shown.value() <= 0.0;
        let next = usize::from(self.turn.value() < 0.5 && !hidden);
        self.sides[next] = Some((picture, face));
        if hidden {
            self.turn = Glide::at(0.0);
        } else {
            self.turn.go(next as f32, FADE);
        }
        self.shown.go(1.0, FADE);
    }

    fn sides(&self, spot: impl Fn(Face) -> Spot) -> [Option<Side>; 2] {
        let (shown, turn) = (self.shown.value(), self.turn.value());
        [(0, 1.0 - turn), (1, turn)].map(|(index, part)| {
            let (picture, face) = self.sides[index].as_ref()?;
            (shown * part > 0.0).then(|| Side {
                picture: picture.clone(),
                spot: spot(*face),
                shown: shown * part,
                opacity: match face {
                    Face::Header => OPACITY,
                    Face::Badge => 0.0,
                },
            })
        })
    }
}

impl App {
    /// The wash of the frame being built.
    pub(crate) fn wash_look(&self) -> Look {
        let offset = self.stack.last().map_or(0.0, |entry| entry.offset);
        let on_page = |x: f32, size: f32, reach: f32| Spot {
            center: Point::new(x, ui::CONTENT_PADDING.top + size / 2.0 - offset),
            half: size / 2.0,
            reach,
        };
        Look {
            sides: self.wash.sides(|face| match face {
                // Every header's is in the same place.
                Face::Header => on_page(
                    ui::CONTENT_PADDING.left + ui::HEADER_COVER / 2.0,
                    ui::HEADER_COVER,
                    240.0,
                ),
                Face::Badge => Spot {
                    center: self.badge_face(),
                    half: crate::shell::FACE / 2.0,
                    reach: 420.0,
                },
            }),
            top: TOP - offset,
        }
    }

    /// After every message: it follows the page.
    pub(crate) fn follow_wash(&mut self) -> Task<Message> {
        let cover = self.wash_cover().map(str::to_owned);
        let mut fetch = Task::none();
        if cover != self.wash.cover {
            self.wash.cover = cover;
            self.wash.asked = false;
            // Until it's blurred.
            self.wash.shown.go(0.0, FADE);
            fetch = self.fetch_covers(self.wash.cover.clone());
        }
        let wanted = self.wash.cover.as_ref().filter(|_| !self.wash.asked);
        let Some((url, handle)) = wanted.and_then(|url| Some((url, self.covers.get(url)?))) else {
            return fetch;
        };
        let (url, blurred) = (url.clone(), services::wash_picture(handle.clone()));
        self.wash.asked = true;
        Task::batch([
            fetch,
            Task::perform(blurred, move |picture| Message::Wash(url.clone(), picture)),
        ])
    }

    /// `url`'s picture is blurred.
    pub(crate) fn wash_found(&mut self, url: &str, picture: Option<Arc<Picture>>) {
        let face = match self.route() {
            Route::SettingsTab(_) | Route::Equalizer => Face::Badge,
            _ => Face::Header,
        };
        self.wash.found(url, picture, face);
    }

    fn wash_cover(&self) -> Option<&str> {
        match self.route() {
            // No page glows with the profile photo.
            Route::Profile | Route::SettingsTab(_) | Route::Equalizer => None,
            route => match self.details.get(&route.key()?)? {
                Load::Loaded(detail) => match detail.as_ref() {
                    Detail::Album { info, .. } => info.thumbnail_url.as_deref(),
                    Detail::Artist { info, .. } => info.thumbnail_url.as_deref(),
                    Detail::Podcast { info, .. } => info.thumbnail_url.as_deref(),
                    Detail::Playlist { info, songs } => (info.thumbnail_url.as_deref())
                        .or_else(|| songs.first()?.thumbnail_url.as_deref()),
                    Detail::Mood(_) | Detail::Songs(_) => None,
                },
                _ => None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture() -> Arc<Picture> {
        Arc::new(Picture {
            pixels: Vec::new(),
            colors: [Color::WHITE; 2],
        })
    }

    #[test]
    fn only_the_open_page_s_picture_is_shown() {
        let mut wash = Wash::default();
        let spot = |_| Spot {
            center: Point::ORIGIN,
            half: 1.0,
            reach: 1.0,
        };
        wash.cover = Some("new".into());
        wash.found("old", Some(picture()), Face::Header);
        assert!(wash.sides(spot).iter().all(Option::is_none));
        let new = picture();
        wash.found("new", Some(new.clone()), Face::Header);
        wash.shown = Glide::at(1.0);
        let [first, second] = wash.sides(spot);
        assert!(Arc::ptr_eq(&first.unwrap().picture, &new) && second.is_none());
        // The next page's takes the other side, then this one's.
        for side in [1, 0] {
            let next = picture();
            wash.found("new", Some(next.clone()), Face::Header);
            wash.turn = Glide::at(side as f32);
            let shown = wash.sides(spot);
            assert!(Arc::ptr_eq(&shown[side].as_ref().unwrap().picture, &next));
            assert!(shown[1 - side].is_none());
        }
    }

    #[test]
    fn text_is_readable_on_every_cover() {
        let shades = [0.0, 0.2, 0.5, 0.8, 1.0];
        for (r, g, b) in shades
            .iter()
            .flat_map(|r| shades.iter().map(move |g| (*r, *g)))
            .flat_map(|(r, g)| shades.iter().map(move |b| (r, g, *b)))
        {
            for (light, text, page) in [(false, 1.0, 0.04), (true, 0.0, 0.95)] {
                for color in [readable, glow].map(|f| f(Color::from_rgb(r, g, b), light)) {
                    let mix = |part: f32| part * OPACITY + page * (1.0 - OPACITY);
                    let behind = Color::from_rgb(mix(color.r), mix(color.g), mix(color.b));
                    let contrast = behind.relative_contrast(Color::from_rgb(text, text, text));
                    assert!(contrast >= 4.5, "{light} {color:?}: {contrast}");
                }
            }
        }
    }
}
