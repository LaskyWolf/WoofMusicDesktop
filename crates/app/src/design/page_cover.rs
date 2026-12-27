//! The big cover at the top of an album or artist page
//! (`PageCover` in WoofMusic), and the official animated covers there and in
//! the player. The phone's cover goes from edge to edge. A window is much
//! wider than a cover is high, so here the whole cover is in the middle and
//! melts into the page on three sides.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::advanced::image::Handle;
use iced::{Element, Size, Task, task};
use trop::covers::animated_cover_match::{AnimatedCoverQuery, AnimatedCoverShape};
use trop::covers::animated_covers;
use trop::player::music_video_picture::MusicVideoPicture;
use trop::settings::settings_store::PlayerStyle;

use crate::services::Services;
use crate::{App, Detail, Message, Route, bleed, title_bar, wash};

/// The part of the window's height it takes, within these limits.
const PART: f32 = 0.55;
const LEAST: f32 = 280.0;
const MOST: f32 = 520.0;
/// How far down it the page's title starts, where little of it is left.
pub const TEXT_TOP: f32 = 0.86;

/// How long an animated cover goes on while no frame of it is drawn: the
/// window is minimized, or behind others.
const AWAY: Duration = Duration::from_secs(3);
/// The longest a video can take to show its first frame.
const START: Duration = Duration::from_secs(5);

/// The open page's cover, large.
#[derive(Default)]
pub struct PageCover {
    url: Option<String>,
    image: Option<Handle>,
    since: Option<Instant>,
}

/// Where an animated cover is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Page,
    Player,
}

#[derive(Default)]
pub struct AnimatedCovers {
    page: Moving,
    player: Moving,
}

#[derive(Default)]
struct Moving {
    /// `animated_covers::key` of the one wanted.
    key: Option<String>,
    /// Stops the download when another is wanted.
    load: Option<task::Handle>,
    picture: Option<(MusicVideoPicture, Instant)>,
    /// When its first frame was there.
    since: Option<Instant>,
    is_playing: bool,
}

impl Moving {
    /// Loads the cover `wanted`, or drops the one it has.
    fn want(
        &mut self,
        wanted: Option<(AnimatedCoverQuery, AnimatedCoverShape)>,
        place: Place,
        services: &Arc<Services>,
    ) -> Task<Message> {
        let key = wanted
            .as_ref()
            .map(|(query, shape)| animated_covers::key(query, *shape));
        if key == self.key {
            return Task::none();
        }
        *self = Self {
            key: key.clone(),
            ..Self::default()
        };
        let (Some((query, shape)), Some(key)) = (wanted, key) else {
            return Task::none();
        };
        let load = services.clone().animated_cover(query, shape);
        let (load, handle) = Task::perform(load, move |file| {
            Message::AnimatedCover(place, key.clone(), shape, file)
        })
        .abortable();
        self.load = Some(handle.abort_on_drop());
        load
    }

    /// Plays while it's `seen`.
    fn follow(&mut self, seen: bool) {
        let Some((picture, _)) = &mut self.picture else {
            return;
        };
        let is_drawn = (picture.frames.last_shown()).is_none_or(|at| at.elapsed() < AWAY);
        self.is_playing = seen && is_drawn;
        picture.set_playing(self.is_playing);
        if self.since.is_none() && picture.is_ready() {
            self.since = Some(Instant::now());
        }
        if picture.has_failed() {
            self.picture = None;
        }
    }

    fn is_starting(&self) -> bool {
        self.since.is_none()
            && (self.picture.as_ref()).is_some_and(|(_, loaded)| loaded.elapsed() < START)
    }

    fn video(&self) -> Option<bleed::Video> {
        Some(bleed::Video {
            frames: self.picture.as_ref()?.0.frames.clone(),
            since: self.since?,
            is_playing: self.is_playing,
            is_whole: false,
            is_calm: true,
            opacity: 1.0,
        })
    }
}

impl AnimatedCovers {
    /// Waiting for a first frame.
    pub fn starting(&self) -> bool {
        self.page.is_starting() || self.player.is_starting()
    }

    /// Whether any is loaded, to check now and then that it's still seen.
    pub fn any(&self) -> bool {
        self.page.picture.is_some() || self.player.picture.is_some()
    }

    pub fn loaded(
        &mut self,
        place: Place,
        key: &str,
        shape: AnimatedCoverShape,
        file: Option<PathBuf>,
    ) {
        let moving = match place {
            Place::Page => &mut self.page,
            Place::Player => &mut self.player,
        };
        let Some(file) = file.filter(|_| moving.key.as_deref() == Some(key)) else {
            return;
        };
        moving.picture = MusicVideoPicture::looping(&file, shape.size())
            .inspect_err(|error| log::warn!("An animated cover didn't start: {error}"))
            .ok()
            .map(|picture| (picture, Instant::now()));
    }

    pub fn player_video(&self) -> Option<bleed::Video> {
        self.player.video()
    }
}

/// How high the cover is in a window of this size.
fn height(window: Size) -> f32 {
    (window.height * PART).clamp(LEAST, MOST).min(window.width)
}

/// How much of the cover is left at this offset. It's gone before the page's
/// text reaches the top bar, whose fade would cut it.
fn left(offset: f32, height: f32) -> f32 {
    let gone = height * TEXT_TOP - title_bar::HEIGHT * 2.0;
    (1.0 - offset / gone).clamp(0.0, 1.0)
}

impl App {
    /// The open page, once loaded, if it has a big cover.
    fn covered_page(&self) -> Option<(&Route, &Detail)> {
        let route = self.route();
        let detail: &Detail = self.details.get(&route.key()?)?.loaded()?;
        self.big_cover(route, detail).map(|_| (route, detail))
    }

    /// The height of the page's big cover; `None` on a page without one.
    /// Only albums and artists have one; the others keep the small cover
    /// beside the title.
    pub(crate) fn big_cover(&self, route: &Route, detail: &Detail) -> Option<f32> {
        if !self.settings.prefs.cover_pages
            || !matches!(detail, Detail::Album { .. } | Detail::Artist { .. })
        {
            return None;
        }
        wash::cover_of(route, detail)?;
        Some(height(self.window))
    }

    fn page_offset(&self) -> f32 {
        self.stack.last().map_or(0.0, |entry| entry.offset)
    }

    /// After every message: loads the open page's cover and the animated
    /// ones, and plays those that are seen.
    pub(crate) fn follow_covers(&mut self) -> Task<Message> {
        let page = self.covered_page();
        let url = page.and_then(|(route, detail)| wash::cover_of(route, detail).map(str::to_owned));
        let animates = self.settings.prefs.animated_covers;
        // Apple has them for albums only.
        let of_page = page.filter(|_| animates).and_then(|(_, detail)| {
            let Detail::Album { info, .. } = detail else {
                return None;
            };
            let query = AnimatedCoverQuery {
                artist: info.artists.first()?.name.clone(),
                album: Some(info.title.clone()),
                title: info.songs.first().map(|song| song.title.clone()),
            };
            Some((query, AnimatedCoverShape::Square))
        });
        let shape = match self.settings.prefs.player_style {
            PlayerStyle::Immersive => AnimatedCoverShape::Tall,
            _ => AnimatedCoverShape::Square,
        };
        let of_song = (self.player.song())
            .filter(|_| animates && self.player_seen() && !self.plays_video())
            .and_then(AnimatedCoverQuery::of)
            .map(|query| (query, shape));

        let mut tasks = vec![
            (self.animated.page).want(of_page, Place::Page, &self.services),
            (self.animated.player).want(of_song, Place::Player, &self.services),
        ];
        if url != self.page_cover.url {
            self.page_cover = PageCover {
                url: url.clone(),
                ..PageCover::default()
            };
            tasks.extend(url.map(|url| {
                Task::perform(
                    self.services.clone().page_artwork(url.clone()),
                    move |image| Message::PageCover(url.clone(), image),
                )
            }));
        }
        let page_seen =
            !self.player_covers() && left(self.page_offset(), height(self.window)) > 0.0;
        self.animated.page.follow(page_seen);
        // The full-screen cover is over it.
        self.animated.player.follow(self.looks.cover.is_none());
        Task::batch(tasks)
    }

    pub(crate) fn page_cover_loaded(&mut self, url: &str, image: Option<Handle>) {
        if self.page_cover.url.as_deref() == Some(url) {
            self.page_cover.since = image.is_some().then(Instant::now);
            self.page_cover.image = image;
        }
    }

    /// The big cover, behind the page.
    pub(crate) fn page_cover_layer(&self) -> Option<Element<'_, Message>> {
        self.covered_page()?;
        let (offset, height) = (self.page_offset(), height(self.window));
        let left = left(offset, height);
        if left <= 0.0 {
            return None;
        }
        let image = self.page_cover.image.as_ref()?;
        Some(bleed::page_cover(
            image,
            self.animated.page.video(),
            height,
            offset,
            left,
            self.page_cover.since?,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cover_fits_the_window_and_is_gone_before_its_text() {
        assert_eq!(height(Size::new(1400.0, 800.0)), 440.0);
        assert_eq!(height(Size::new(2500.0, 1400.0)), MOST);
        assert_eq!(height(Size::new(1000.0, 400.0)), LEAST);
        for height in [LEAST, MOST] {
            assert_eq!(left(0.0, height), 1.0);
            assert_eq!(left(height * TEXT_TOP - title_bar::HEIGHT, height), 0.0);
        }
    }
}
