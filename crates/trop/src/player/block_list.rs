//! `Trop/Core/Player/BlockList.swift`: songs and artists never to play. They
//! are left out of radios, suggestions and Home, and passed over when the
//! queue moves on. Picking a blocked song still plays it. Each profile has
//! its own list.

use std::path::{Path, PathBuf};
use std::sync::{RwLock, RwLockReadGuard};

use crate::network::models::yt_item::{SongItem, YTArtist, YTItem};
use crate::player::now_playing::PlayerDefaults;
use crate::settings::settings_store::{load_keeping_valid_keys, write_whole};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BlockedSong {
    pub id: String,
    pub title: String,
    pub artist: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct BlockList {
    /// Newest first, as the artists.
    pub songs: Vec<BlockedSong>,
    pub artists: Vec<YTArtist>,
}

static SHARED: RwLock<BlockList> = RwLock::new(BlockList {
    songs: Vec::new(),
    artists: Vec::new(),
});

impl BlockList {
    pub fn default_path() -> Option<PathBuf> {
        PlayerDefaults::default_path().map(|path| path.with_file_name("block_list.json"))
    }

    /// The list in use.
    pub fn shared() -> RwLockReadGuard<'static, Self> {
        SHARED.read().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_shared(list: Self) {
        *SHARED.write().unwrap_or_else(|e| e.into_inner()) = list;
    }

    /// A missing or unreadable file reads as an empty list.
    pub fn load(path: &Path) -> Self {
        load_keeping_valid_keys(path)
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        write_whole(path, &serde_json::to_vec(self)?)
    }

    pub fn is_empty(&self) -> bool {
        self.songs.is_empty() && self.artists.is_empty()
    }

    pub fn has_song(&self, video_id: &str) -> bool {
        self.songs.iter().any(|song| song.id == video_id)
    }

    /// The song itself is blocked, or one of its artists.
    pub fn blocks(&self, song: &SongItem) -> bool {
        self.has_song(&song.video_id) || song.artists.iter().any(|it| self.blocks_artist(it))
    }

    pub fn blocks_item(&self, item: &YTItem) -> bool {
        match item {
            YTItem::Song(song) => self.blocks(song),
            YTItem::Artist(artist) => self.blocks_artist(&YTArtist {
                name: artist.name.clone(),
                id: Some(artist.browse_id.clone()),
            }),
            _ => false,
        }
    }

    pub fn blocks_artist(&self, artist: &YTArtist) -> bool {
        if self.artists.is_empty() {
            return false;
        }
        if artist.id.is_some() && self.artists.iter().any(|it| it.id == artist.id) {
            return true;
        }
        // Some rows carry every artist in one name: "A, B". Not split on
        // "&": "Simon & Garfunkel" is one artist.
        let whole = key(&artist.name);
        let parts: Vec<String> = artist.name.split(',').map(key).collect();
        self.artists.iter().any(|it| {
            let blocked = key(&it.name);
            !blocked.is_empty() && (blocked == whole || parts.contains(&blocked))
        })
    }

    pub fn block_song(&mut self, song: &SongItem) {
        self.allow_song(&song.video_id);
        self.songs.insert(
            0,
            BlockedSong {
                id: song.video_id.clone(),
                title: song.title.clone(),
                artist: song.artist_names_display(),
            },
        );
    }

    pub fn allow_song(&mut self, video_id: &str) {
        self.songs.retain(|song| song.id != video_id);
    }

    pub fn block_artist(&mut self, artist: YTArtist) {
        self.allow_artist(&artist);
        self.artists.insert(0, artist);
    }

    /// Removes every entry that blocks `artist`.
    pub fn allow_artist(&mut self, artist: &YTArtist) {
        self.artists.retain(|entry| {
            let one = Self {
                artists: vec![entry.clone()],
                songs: Vec::new(),
            };
            !one.blocks_artist(artist)
        });
    }
}

/// How two spellings of an artist's name compare.
fn key(name: &str) -> String {
    let name = name.trim().to_lowercase();
    name.strip_suffix(" - topic").unwrap_or(&name).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str, artist: &str, artist_id: Option<&str>) -> SongItem {
        SongItem {
            video_id: id.into(),
            artists: vec![YTArtist {
                name: artist.into(),
                id: artist_id.map(str::to_owned),
            }],
            ..SongItem::default()
        }
    }

    #[test]
    fn a_blocked_song() {
        let mut list = BlockList::default();
        list.block_song(&song("a", "Rex", None));
        assert!(list.blocks(&song("a", "Rex", None)));
        assert!(!list.blocks(&song("b", "Rex", None)));
        list.allow_song("a");
        assert!(list.is_empty());
    }

    #[test]
    fn a_blocked_artist_by_name_or_id() {
        let rex = YTArtist {
            name: "Rex".into(),
            id: Some("UC1".into()),
        };
        let mut list = BlockList::default();
        list.block_artist(rex);
        assert!(list.blocks(&song("a", "rex - Topic", None)));
        assert!(list.blocks(&song("a", "Pup, Rex", None)));
        assert!(list.blocks(&song("a", "Rex Official", Some("UC1"))));
        assert!(!list.blocks(&song("a", "Rexy", None)));
        list.allow_artist(&YTArtist::named("Pup, Rex"));
        assert!(list.is_empty(), "allowing removes what blocks it");
    }
}
