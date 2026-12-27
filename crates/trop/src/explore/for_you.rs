//! `Trop/Core/Explore/ForYou.swift`: Explore's For You page, songs picked
//! from what was played and liked here.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use swiftytube::networking::inner_tube_client::InnerTubeClient;

use crate::data::database_service::DatabaseService;
use crate::downloads::download_covers::LocalSong;
use crate::home::personalization_service::{RadioOptions, fetch_radio_only, song_item};
use crate::network::models::home_page::{ExploreSection, ExploreSectionKind, MoodItem};
use crate::network::models::yt_item::{SongItem, YTItem};

const PARAMS: &str = "woof.forYou";
const RECENT: Duration = Duration::from_secs(30 * 86_400);
const SHELF_SIZE: usize = 20;
const SEEDS: usize = 3;
/// Songs played more than nearly all others, left out of the suggestions.
const KNOWN_SONGS: i64 = 500;

pub struct ForYou;

/// What the library has for the page.
#[derive(Default)]
struct Shelves {
    recent: Vec<SongItem>,
    liked: Vec<SongItem>,
    forgotten: Vec<SongItem>,
    /// Ids of the liked and the most played songs.
    known: HashSet<String>,
}

impl ForYou {
    /// Stands among Explore's genres, first in the row.
    pub fn mood() -> MoodItem {
        MoodItem::new("For You", Some(PARAMS.into()), None)
    }

    pub fn is(mood: &MoodItem) -> bool {
        mood.params.as_deref() == Some(PARAMS)
    }

    /// Adds For You to the genres, when Explore has some.
    pub fn lead(sections: &mut [ExploreSection]) {
        let moods = (sections.iter_mut())
            .find(|section| section.kind == ExploreSectionKind::Moods && !section.moods.is_empty());
        if let Some(section) = moods {
            section.moods.insert(0, Self::mood());
        }
    }

    pub async fn sections(
        client: &InnerTubeClient,
        db: Arc<DatabaseService>,
    ) -> Vec<ExploreSection> {
        let read = tokio::task::spawn_blocking(move || Self::read(&db)).await;
        let shelves = match read {
            Ok(Ok(shelves)) => shelves,
            Ok(Err(error)) => {
                log::error!("For You: reading the library failed: {error}");
                Shelves::default()
            }
            Err(_) => Shelves::default(),
        };
        let mut liked = shelves.liked;
        fastrand::shuffle(&mut liked);
        let seeds = Self::seeds(shelves.recent.iter().chain(&liked));

        let mut sections = vec![shelf("On Repeat".into(), shelves.recent.clone())];
        let mut seen = shelves.known;
        for seed in seeds {
            let options = RadioOptions {
                limit: 50,
                ..RadioOptions::default()
            };
            let Ok((radio, _)) = fetch_radio_only(client, &seed.video_id, options).await else {
                continue;
            };
            // Each song shows once.
            let new: Vec<SongItem> = (radio.into_iter())
                .filter(|song| song.is_available() && !seen.contains(&song.video_id))
                .take(SHELF_SIZE)
                .collect();
            seen.extend(new.iter().map(|song| song.video_id.clone()));
            sections.push(shelf(format!("Because you played {}", seed.title), new));
        }
        sections.push(shelf("Forgotten Favorites".into(), shelves.forgotten));
        sections.retain(|section| !section.items.is_empty());
        sections
    }

    fn read(db: &DatabaseService) -> rusqlite::Result<Shelves> {
        let now = SystemTime::now();
        let size = SHELF_SIZE as i64;
        let songs = |rows: Vec<_>| rows.iter().map(song_item).collect::<Vec<SongItem>>();
        let mut known: HashSet<String> = db.fetch_liked_song_ids()?.into_iter().collect();
        known.extend(db.fetch_top_songs(KNOWN_SONGS)?.into_iter().map(|it| it.id));
        Ok(Shelves {
            recent: songs(db.fetch_top_songs_between(size, now - RECENT, now)?),
            liked: songs(db.fetch_liked_songs()?),
            forgotten: songs(db.fetch_forgotten_favorites(Some(60), Some(size))?),
            known,
        })
    }

    /// The first songs by different artists, so one artist doesn't fill the page.
    fn seeds<'a>(songs: impl Iterator<Item = &'a SongItem>) -> Vec<SongItem> {
        let mut artists = HashSet::new();
        songs
            .filter(|song| !LocalSong::is_local(&song.video_id))
            .filter(|song| {
                let artist = song
                    .artists
                    .first()
                    .map(|artist| artist.name.to_lowercase());
                artists.insert(artist.unwrap_or_else(|| song.video_id.clone()))
            })
            .take(SEEDS)
            .cloned()
            .collect()
    }
}

fn shelf(title: String, songs: Vec<SongItem>) -> ExploreSection {
    let items = songs.into_iter().map(YTItem::Song).collect();
    ExploreSection::new(title, ExploreSectionKind::Rows, items, Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::models::yt_item::YTArtist;

    fn seeds(songs: &[(&str, &str)]) -> Vec<String> {
        let songs: Vec<SongItem> = (songs.iter())
            .map(|(id, artist)| SongItem {
                video_id: (*id).into(),
                artists: vec![YTArtist::named(*artist)],
                ..SongItem::default()
            })
            .collect();
        let seeds = ForYou::seeds(songs.iter());
        seeds.into_iter().map(|song| song.video_id).collect()
    }

    #[test]
    fn seeds_are_by_different_artists() {
        let songs = [
            ("a", "Rex"),
            ("b", "rex"),
            ("c", "Pup"),
            ("d", "Fido"),
            ("e", "Bo"),
        ];
        assert_eq!(seeds(&songs), ["a", "c", "d"]);
    }

    #[test]
    fn songs_from_files_have_no_radio() {
        let local = format!("{}x", LocalSong::PREFIX);
        assert!(LocalSong::is_local(&local));
        assert!(seeds(&[(&local, "Rex")]).is_empty());
    }

    #[test]
    fn for_you_leads_the_genres() {
        let moods = |list| ExploreSection::new("Moods", ExploreSectionKind::Moods, vec![], list);
        let mut sections = [moods(vec![MoodItem::new("Rock", None, None)])];
        ForYou::lead(&mut sections);
        assert!(ForYou::is(&sections[0].moods[0]));
        let mut empty = [moods(vec![])];
        ForYou::lead(&mut empty);
        assert!(empty[0].moods.is_empty(), "no genres, no row");
    }
}
