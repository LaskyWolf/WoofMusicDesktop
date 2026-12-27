//! What's behind a page, as in WoofMusic's `BlurredArtworkBackdrop`: its
//! cover, blurred, across the top. It fades out further down and scrolls with
//! the page. The cover's colours also glow around its picture. The account's
//! pages only have the glow, around its photo. Pages without a picture keep
//! the plain backdrop. `fade` draws it.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use iced::{Color, Point, Task};
use trop::detail::page_fonts;
use trop::detail::page_look::{CoverTones, PageLook};
use trop::detail::title_font::{PageFacts, TitleStyle};
use trop::network::models::yt_item::SongItem;

use crate::glide::Glide;
use crate::{App, Detail, Message, Route, pages, services, theme, title_bar, title_font, ui};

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
    /// What its page is painted from.
    pub tones: Option<CoverTones>,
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
    /// The one in the header of a page painted in the cover's colours.
    Page,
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
    /// The page's colours: they fill the window, and there's no glow.
    pub look: Option<PageLook>,
}

impl Side {
    /// The blurred cover for the theme, toned down as far as its text needs.
    pub fn pixels(&self, light: bool) -> Vec<u8> {
        let Some(look) = self.look else {
            return self.picture.readable(light);
        };
        let toned = |part: u8| (f64::from(part) * look.backdrop_brightness).round() as u8;
        let pixels = self.picture.pixels.as_chunks::<4>().0.iter();
        pixels
            .flat_map(|&[r, g, b, a]| [toned(r), toned(g), toned(b), a])
            .collect()
    }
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
    /// The colours of the covers seen since the app opened, by address.
    tones: HashMap<String, CoverTones>,
    /// The title's font of each page opened, by the page's key.
    fonts: HashMap<String, TitleStyle>,
}

impl Default for Wash {
    fn default() -> Self {
        Self {
            cover: None,
            asked: false,
            sides: [None, None],
            turn: Glide::at(0.0),
            shown: Glide::at(0.0),
            tones: HashMap::new(),
            fonts: HashMap::new(),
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
            (shown * part > 0.0).then(|| {
                let tones = picture.tones.filter(|_| *face == Face::Page);
                let look = tones.map(|tones| PageLook::new(&tones, !theme::light()));
                Side {
                    picture: picture.clone(),
                    spot: spot(*face),
                    shown: shown * part,
                    opacity: match (face, look) {
                        (Face::Badge, _) => 0.0,
                        (_, Some(look)) => look.backdrop_opacity as f32,
                        (_, None) => OPACITY,
                    },
                    look,
                }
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
                Face::Header | Face::Page => on_page(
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
        Task::batch([self.follow_cover(), self.follow_font()])
    }

    /// Gives the open page's title its font, once the page is there.
    fn follow_font(&mut self) -> Task<Message> {
        let route = self.route();
        let page = route.key().filter(|key| !self.wash.fonts.contains_key(key));
        let found = page.and_then(|key| {
            let facts = self.page_facts(route, self.details.get(&key)?.loaded()?)?;
            Some((key, facts))
        });
        let Some((key, facts)) = found else {
            return Task::none();
        };
        let (style, is_new) = page_fonts::font(&key, &facts);
        self.wash.fonts.insert(key, style);
        if !is_new {
            return Task::none();
        }
        Task::future(self.services.clone().settle_title_font(facts)).discard()
    }

    fn follow_cover(&mut self) -> Task<Message> {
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
            Route::Album(_)
            | Route::Podcast(_)
            | Route::Playlist(_)
            | Route::Artist(_)
            | Route::LikedSongs
            | Route::TopSongs
            | Route::Uploads
            | Route::Downloads
                if self.settings.prefs.cover_pages =>
            {
                Face::Page
            }
            _ => Face::Header,
        };
        if let Some(tones) = picture.as_ref().and_then(|picture| picture.tones) {
            self.wash.tones.insert(url.to_owned(), tones);
        }
        self.wash.found(url, picture, face);
    }

    /// What the page says about its music, for its title's font. `None` for a
    /// page that keeps the app's own font.
    fn page_facts(&self, route: &Route, detail: &Detail) -> Option<PageFacts> {
        if !self.settings.prefs.title_fonts {
            return None;
        }
        let tones = cover_of(route, detail).and_then(|url| self.wash.tones.get(url));
        let title = title_of(route, detail)?;
        let titles = |songs: &[SongItem]| -> Vec<String> {
            songs.iter().map(|song| song.title.clone()).collect()
        };
        let singers = |songs: &[SongItem]| -> Vec<String> {
            let first = songs.iter().filter_map(|song| song.artists.first());
            first.map(|artist| artist.name.clone()).collect()
        };
        let (id, artists, songs) = match detail {
            Detail::Album { info, songs } => {
                let own = info.artists.iter().map(|artist| artist.name.clone());
                (info.browse_id.as_str(), own.collect(), titles(songs))
            }
            Detail::Playlist { info, songs } => {
                (info.playlist_id.as_str(), singers(songs), titles(songs))
            }
            // A listener's name could match an unrelated MusicBrainz artist.
            Detail::Artist { info, .. } => {
                let own = info.has_music().then(|| info.name.clone());
                let songs = info.songs.iter().map(|song| song.title.clone());
                (
                    info.browse_id.as_str(),
                    own.into_iter().collect(),
                    songs.collect(),
                )
            }
            // So could a show's.
            Detail::Podcast { info, .. } => (info.browse_id.as_str(), Vec::new(), Vec::new()),
            // Without an id, as on iOS, so both apps pick the same font.
            Detail::Songs(songs) => ("", singers(songs), titles(songs)),
            Detail::Mood(_) => return None,
        };
        Some(PageFacts::new(
            id,
            title,
            artists.iter().map(String::as_str),
            songs.iter().map(String::as_str),
            tones,
        ))
    }

    /// The colours and title font of a page.
    pub(crate) fn page_style(&self, route: &Route, detail: &Detail) -> theme::PageStyle {
        let Some(title) = title_of(route, detail) else {
            return theme::PageStyle::default();
        };
        let prefs = &self.settings.prefs;
        let tones = cover_of(route, detail).and_then(|url| self.wash.tones.get(url));
        let font = (route.key()).and_then(|key| self.wash.fonts.get(&key).copied());
        theme::PageStyle {
            cover: self.big_cover(route, detail),
            colors: (tones.filter(|_| prefs.cover_pages))
                .map(|tones| PageLook::new(tones, !theme::light()).into()),
            title: (font.filter(|_| prefs.title_fonts))
                .and_then(|font| title_font::styled(font, title, ui::HEADER_TITLE)),
        }
    }

    fn wash_cover(&self) -> Option<&str> {
        match self.route() {
            // No page glows with the profile photo.
            Route::Profile | Route::SettingsTab(_) | Route::Equalizer => None,
            route => cover_of(route, self.details.get(&route.key()?)?.loaded()?),
        }
    }
}

pub(crate) fn cover_of<'a>(route: &Route, detail: &'a Detail) -> Option<&'a str> {
    match detail {
        Detail::Playlist { info, .. } if ui::is_liked(&info.playlist_id) => {
            Some(services::LIKED_COVER)
        }
        Detail::Songs(_) if *route == Route::LikedSongs => Some(services::LIKED_COVER),
        Detail::Songs(songs) if pages::own_list_title(route).is_some() => {
            songs.first()?.thumbnail_url.as_deref()
        }
        Detail::Album { info, .. } => info.thumbnail_url.as_deref(),
        Detail::Artist { info, .. } => info.thumbnail_url.as_deref(),
        Detail::Podcast { info, .. } => info.thumbnail_url.as_deref(),
        Detail::Playlist { info, songs } => {
            (info.thumbnail_url.as_deref()).or_else(|| songs.first()?.thumbnail_url.as_deref())
        }
        Detail::Mood(_) | Detail::Songs(_) => None,
    }
}

/// The title of a page that takes its style from its cover and its music;
/// `None` for the others.
fn title_of<'a>(route: &Route, detail: &'a Detail) -> Option<&'a str> {
    match detail {
        Detail::Album { info, .. } => Some(&info.title),
        Detail::Playlist { info, .. } => Some(&info.title),
        Detail::Artist { info, .. } => Some(&info.name),
        Detail::Podcast { info, .. } => Some(&info.title),
        Detail::Songs(_) => pages::own_list_title(route),
        Detail::Mood(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture() -> Arc<Picture> {
        Arc::new(Picture {
            pixels: Vec::new(),
            colors: [Color::WHITE; 2],
            tones: None,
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
