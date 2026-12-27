//! The title font of each page and song, saved as soon as it's picked, so it's
//! the same on every visit.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, MutexGuard};

use crate::data::database_service::DatabaseService;
use crate::detail::artist_kind_service::{self, keep, load, save};
use crate::detail::title_font::{PageFacts, TitleStyle, is_known};

/// The most artists looked up for one page: MusicBrainz takes a request a second.
const MOST_LOOKUPS: usize = 3;
/// Past this, a font is forgotten for each new one.
const MOST_SAVED: usize = 5000;

/// By page.
static SAVED: LazyLock<Mutex<HashMap<String, TitleStyle>>> = LazyLock::new(|| {
    let mut saved = file().map(|file| load(&file)).unwrap_or_default();
    // Saved before titles stopped getting these.
    saved.retain(|_, style: &mut TitleStyle| !style.font.is_plain());
    Mutex::new(
        saved
            .into_iter()
            .map(|(page, it)| (name(&page), it))
            .collect(),
    )
});

fn saved() -> MutexGuard<'static, HashMap<String, TitleStyle>> {
    SAVED.lock().unwrap_or_else(|e| e.into_inner())
}

fn file() -> Option<PathBuf> {
    Some(DatabaseService::default_path()?.with_file_name("page_fonts.json"))
}

/// The font of a page or a song, and whether it's new. It's picked once, from
/// what is known then, and never changes: a new one needs `settle`.
pub fn font(page: &str, facts: &PageFacts) -> (TitleStyle, bool) {
    let page = name(page);
    let mut saved = saved();
    if let Some(style) = saved.get(&page) {
        return (*style, false);
    }
    let style = TitleStyle::pick(&with_known_genres(facts.clone()));
    keep(&mut saved, MOST_SAVED, page, style);
    (style, true)
}

/// YouTube has two ids for a playlist, one with "VL" before the other.
fn name(page: &str) -> String {
    page.replacen("playlist:VL", "playlist:", 1)
}

fn with_known_genres(mut facts: PageFacts) -> PageFacts {
    for artist in &mut facts.artists {
        artist.genres = artist_kind_service::cached_genres(&artist.name);
    }
    facts
}

/// Saves the fonts picked, then looks up the genres its artists lack, for the
/// other pages they are on.
pub async fn settle(http: &reqwest::Client, facts: PageFacts) {
    if let Some(file) = file() {
        save(&saved(), &file);
    }
    let facts = with_known_genres(facts);
    let missing = facts.artists.iter().filter(|it| it.genres.is_none());
    for artist in missing.filter(|it| !is_known(&it.name)).take(MOST_LOOKUPS) {
        if (artist_kind_service::genres(http, &artist.name).await).is_none() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_keeps_its_first_font() {
        let facts = |title: &str| PageFacts {
            title: title.into(),
            ..PageFacts::default()
        };
        let (first, is_new) = font("playlist:VLtest-keeps", &facts("Techno Bunker"));
        assert!(is_new);
        // Everything known about it is different now, and so is its id.
        let later = facts("Country Roads");
        assert_ne!(TitleStyle::pick(&later), first);
        assert_eq!(font("playlist:test-keeps", &later), (first, false));
    }
}
