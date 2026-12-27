//! The playing song's fonts: its title's, picked like a page's, and one like
//! it for the lyrics.

use std::sync::Arc;

use iced::{Font, Task};
use trop::detail::page_fonts;
use trop::detail::title_font::{PageFacts, TitleStyle};

use crate::services::Lyrics;
use crate::{App, Load, Message, title_font};

/// The size `SongFonts::lyrics` is measured at.
const MEASURED: f32 = 20.0;

type Sized = (Font, f32);

#[derive(Default)]
pub struct SongFonts {
    /// The song's id and its title's font.
    title: Option<(String, TitleStyle)>,
    /// The font of these lyrics, and its size for Inter's 1. `None` when it
    /// lacks one of their letters, so that no line differs from the others.
    lyrics: Option<(Arc<Lyrics>, Option<Sized>)>,
}

impl App {
    /// After every message: gives a new song its fonts, the same each time it
    /// plays.
    pub(crate) fn follow_song_fonts(&mut self) -> Task<Message> {
        let is_on = self.settings.prefs.title_fonts;
        let Some(song) = self.player.song().filter(|_| is_on) else {
            self.song_fonts = SongFonts::default();
            return Task::none();
        };
        let mut settle = Task::none();
        let picked = self.song_fonts.title.as_ref();
        let style = match picked.filter(|(id, _)| *id == song.video_id) {
            Some((_, style)) => *style,
            None => {
                let artists = song.artists.iter().map(|artist| artist.name.as_str());
                let songs = std::iter::empty();
                let facts = PageFacts::new(&song.video_id, &song.title, artists, songs, None);
                let page = format!("song:{}", song.video_id);
                let (style, is_new) = page_fonts::font(&page, &facts);
                if is_new {
                    settle = Task::future(self.services.clone().settle_title_font(facts)).discard();
                }
                self.song_fonts = SongFonts {
                    title: Some((song.video_id.clone(), style)),
                    lyrics: None,
                };
                style
            }
        };
        if let Some((id, Load::Loaded(lyrics))) = &self.lyrics
            && self.song_fonts.title.as_ref().is_some_and(|it| it.0 == *id)
            && (self.song_fonts.lyrics.as_ref()).is_none_or(|(of, _)| !Arc::ptr_eq(of, lyrics))
        {
            let text: String = lyrics.lines.iter().map(|line| line.text.as_str()).collect();
            let font = title_font::styled(style.lyrics(), &text, MEASURED);
            let font = font.map(|(font, size)| (font, size / MEASURED));
            self.song_fonts.lyrics = Some((lyrics.clone(), font));
        }
        settle
    }

    /// The font of the playing song's title, at the size that looks like `size`.
    pub(crate) fn song_title_font(&self, size: f32) -> Option<Sized> {
        let song = self.player.song()?;
        let (_, style) = (self.song_fonts.title.as_ref()).filter(|it| it.0 == song.video_id)?;
        title_font::styled(*style, &song.title, size)
    }

    /// The same for its lyrics.
    pub(crate) fn lyrics_font(&self, size: f32) -> Option<Sized> {
        let (_, font) = self.song_fonts.lyrics.as_ref()?;
        font.map(|(font, ratio)| (font, size * ratio))
    }
}
