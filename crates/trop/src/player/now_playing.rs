//! The queue part of `Trop/Audio/NowPlaying.swift` and `PlaybackQueue.swift`:
//! the songs, the current one, Play Next, shuffle and repeat. Loading and
//! showing the song stays in the app.

use std::collections::HashSet;
use std::sync::Arc;

use crate::network::models::yt_item::SongItem;
use crate::settings::settings_store::{load_keeping_valid_keys, write_whole};

#[derive(Debug, Default, Clone)]
pub struct Queue {
    /// Behind an `Arc` so the queue panel can hold it without copying.
    pub songs: Arc<Vec<SongItem>>,
    pub index: usize,
    pub is_shuffle_on: bool,
    pub is_repeat_on: bool,
    /// The queue came from a radio, so Infinite Radio keeps it going.
    pub is_radio: bool,
    /// The queue is a sleep session's: its plays aren't counted. Not saved.
    pub is_sleep: bool,
    /// The last song added with Play Next that has not played yet.
    play_next_end: Option<usize>,
    /// The order before shuffle, so turning it off restores it.
    original: Option<Vec<SongItem>>,
}

/// How many songs a radio has left when Infinite Radio adds more.
pub const RADIO_TAIL: usize = 5;

impl Queue {
    /// A radio with at most `RADIO_TAIL` songs after the current one.
    pub fn is_radio_ending(&self) -> bool {
        self.is_radio && !self.songs.is_empty() && self.songs.len() <= self.index + 1 + RADIO_TAIL
    }

    /// The songs of a radio that can play and aren't in the queue yet, each once.
    pub fn new_songs(&self, radio: Vec<SongItem>) -> Vec<SongItem> {
        let mut seen: HashSet<String> = self.songs.iter().map(|s| s.video_id.clone()).collect();
        radio
            .into_iter()
            .filter(|song| song.is_available() && seen.insert(song.video_id.clone()))
            .collect()
    }

    pub fn song(&self) -> Option<&SongItem> {
        self.songs.get(self.index)
    }

    /// The first song after the current one that can play (Swift `playableIndex`).
    pub fn next_index(&self, can_play: impl Fn(&SongItem) -> bool) -> Option<usize> {
        (self.index + 1..self.songs.len()).find(|index| can_play(&self.songs[*index]))
    }

    /// The last song before the current one that can play.
    pub fn previous_index(&self, can_play: impl Fn(&SongItem) -> bool) -> Option<usize> {
        let before = &self.songs[..self.index.min(self.songs.len())];
        before.iter().rposition(can_play)
    }

    /// Swift `PlaybackQueue.play` + `setQueue`: the songs without the
    /// unavailable ones; the start stays on its song, or moves to the next
    /// available one. Turns shuffle off.
    pub fn set(&mut self, songs: &[SongItem], start: usize) {
        let available: Vec<SongItem> = songs.iter().filter(|s| s.is_available()).cloned().collect();
        let before = songs[..start.min(songs.len())]
            .iter()
            .filter(|s| s.is_available())
            .count();
        self.index = before.min(available.len().saturating_sub(1));
        self.songs = Arc::new(available);
        self.play_next_end = None;
        self.original = None;
        self.is_shuffle_on = false;
        self.is_radio = false;
        self.is_sleep = false;
    }

    /// Turns shuffle on for a queue that was set already shuffled. `list` is
    /// the order that comes back when shuffle goes off.
    pub fn set_unshuffled(&mut self, list: &[SongItem]) {
        self.original = Some(list.iter().filter(|s| s.is_available()).cloned().collect());
        self.is_shuffle_on = true;
    }

    /// Adds `song` after the current one and the songs already added with Play Next.
    pub fn enqueue_next(&mut self, song: SongItem) {
        if !song.is_available() {
            return;
        }
        let after = self.play_next_end.unwrap_or(self.index).max(self.index) + 1;
        let at = after.min(self.songs.len());
        Arc::make_mut(&mut self.songs).insert(at, song);
        self.play_next_end = Some(at);
    }

    /// Adds songs at the end, of the unshuffled order too, so turning
    /// shuffle off keeps them.
    pub fn append(&mut self, songs: &[SongItem]) {
        let songs: Vec<SongItem> = songs.iter().filter(|s| s.is_available()).cloned().collect();
        if let Some(original) = &mut self.original {
            original.extend(songs.iter().cloned());
        }
        Arc::make_mut(&mut self.songs).extend(songs);
    }

    fn pending_play_next(&self) -> Vec<SongItem> {
        match self.play_next_end {
            Some(end) if end > self.index && end < self.songs.len() => {
                self.songs[self.index + 1..=end].to_vec()
            }
            _ => Vec::new(),
        }
    }

    fn reinsert_play_next(&mut self, pending: Vec<SongItem>) {
        let at = (self.index + 1).min(self.songs.len());
        let count = pending.len();
        Arc::make_mut(&mut self.songs).splice(at..at, pending);
        self.play_next_end = (count > 0).then(|| self.index + count);
    }

    /// A radio replaces the queue but keeps the songs added with Play Next.
    pub fn replace_with_radio(&mut self, songs: &[SongItem], current: usize) {
        let pending = self.pending_play_next();
        self.set(songs, current);
        self.is_radio = true;
        self.reinsert_play_next(pending);
    }

    /// The user picked a queue entry. Jumping back, or past the Play Next
    /// songs, ends the Play Next block.
    pub fn move_to(&mut self, index: usize) {
        if index < self.index || index >= self.play_next_end.unwrap_or(index) {
            self.play_next_end = None;
        }
        self.index = index;
    }

    /// Puts another version of the current song in its place: its video, or a
    /// video's song.
    pub fn replace_current(&mut self, other: SongItem) {
        let Some(current) = Arc::make_mut(&mut self.songs).get_mut(self.index) else {
            return;
        };
        let old = std::mem::replace(current, other.clone());
        if let Some(original) = &mut self.original
            && let Some(song) = original.iter_mut().find(|s| s.video_id == old.video_id)
        {
            *song = other;
        }
    }

    /// Removes an upcoming or past song; the current one stays.
    pub fn remove(&mut self, index: usize) {
        if index >= self.songs.len() || index == self.index {
            return;
        }
        let removed = Arc::make_mut(&mut self.songs).remove(index);
        // Turning shuffle off must not bring the song back.
        if let Some(original) = &mut self.original
            && let Some(at) = original.iter().position(|s| s.video_id == removed.video_id)
        {
            original.remove(at);
        }
        if index < self.index {
            self.index -= 1;
        }
        if let Some(end) = self.play_next_end
            && index <= end
        {
            self.play_next_end = end.checked_sub(1).filter(|end| *end > self.index);
        }
    }

    /// Moves the song at `from` to `to` (both positions in the queue before the move).
    pub fn move_song(&mut self, from: usize, to: usize) {
        let len = self.songs.len();
        if from >= len || to >= len || from == to {
            return;
        }
        self.play_next_end = None;
        let songs = Arc::make_mut(&mut self.songs);
        let song = songs.remove(from);
        songs.insert(to, song);
        self.index = if from == self.index {
            to
        } else if from < self.index && to >= self.index {
            self.index - 1
        } else if from > self.index && to <= self.index {
            self.index + 1
        } else {
            self.index
        };
    }

    /// Shuffles the upcoming songs, keeping the current one; calling it again re-shuffles.
    pub fn shuffle(&mut self) {
        self.play_next_end = None;
        self.is_shuffle_on = true;
        if self.songs.len() < 2 {
            return;
        }
        if self.original.is_none() {
            self.original = Some(self.songs.to_vec());
        }
        let start = self.index + 1;
        let songs = Arc::make_mut(&mut self.songs);
        if start < songs.len() {
            fastrand::shuffle(&mut songs[start..]);
        }
    }

    /// Restores the order from before shuffle, still on the current song. One
    /// that order doesn't have, from Play Next, goes in where it is.
    pub fn unshuffle(&mut self) {
        let pending = self.pending_play_next();
        self.play_next_end = None;
        self.is_shuffle_on = false;
        let Some(mut original) = self.original.take() else {
            return;
        };
        let Some(current) = self.song().cloned() else {
            return;
        };
        let place = original
            .iter()
            .position(|song| song.video_id == current.video_id);
        self.index = place.unwrap_or_else(|| {
            let index = self.index.min(original.len());
            original.insert(index, current);
            index
        });
        self.songs = Arc::new(original);
        self.reinsert_play_next(pending);
    }

    /// True when `saved` holds this queue.
    pub fn is_saved_as(&self, saved: &SavedQueue) -> bool {
        *self.songs == saved.songs
            && self.index == saved.index
            && self.play_next_end == saved.play_next_end
            && self.is_shuffle_on == saved.is_shuffle_on
            && self.is_radio == saved.is_radio
    }

    pub fn saved(&self) -> SavedQueue {
        SavedQueue {
            songs: self.songs.to_vec(),
            index: self.index,
            play_next_end: self.play_next_end,
            is_shuffle_on: self.is_shuffle_on,
            is_radio: self.is_radio,
        }
    }

    /// Swift `restoreQueueIfNeeded`: the index clamped, Play Next kept only
    /// when it is still ahead. `None` for an empty queue. The order from
    /// before shuffle is not saved, so turning shuffle off keeps this order.
    pub fn restored(saved: &SavedQueue) -> Option<Self> {
        let last = saved.songs.len().checked_sub(1)?;
        let index = saved.index.min(last);
        Some(Self {
            songs: Arc::new(saved.songs.clone()),
            index,
            is_shuffle_on: saved.is_shuffle_on,
            is_radio: saved.is_radio,
            is_sleep: false,
            is_repeat_on: false,
            play_next_end: saved
                .play_next_end
                .filter(|end| *end > index && *end <= last),
            original: None,
        })
    }
}

/// Swift's `nowPlaying.queue`, `queueIndex`, `playNextEnd` and `shuffle`.
/// Repeat stays in `PlayerDefaults`, which the desktop app always keeps.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SavedQueue {
    pub songs: Vec<SongItem>,
    pub index: usize,
    pub play_next_end: Option<usize>,
    pub is_shuffle_on: bool,
    pub is_radio: bool,
}

impl SavedQueue {
    pub fn default_path() -> Option<std::path::PathBuf> {
        PlayerDefaults::default_path().map(|path| path.with_file_name("queue.json"))
    }

    /// A missing or unreadable file reads as an empty queue.
    pub fn load(path: &std::path::Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Writes the queue, or removes the file for an empty one (Swift
    /// `persistQueueState`).
    pub fn save(&self, path: &std::path::Path) -> std::io::Result<()> {
        if self.songs.is_empty() {
            return match std::fs::remove_file(path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            };
        }
        crate::settings::settings_store::write_whole(path, &serde_json::to_vec(self)?)
    }
}

/// What the player remembers between launches. Swift keeps repeat in
/// `UserDefaults` and uses the system volume; the desktop app keeps its own.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PlayerDefaults {
    #[serde(rename = "nowPlaying.repeat")]
    pub repeat: bool,
    /// The volume slider, 0...1.
    pub volume: f64,
    #[serde(rename = "settings.equalizerEnabled")]
    pub equalizer_enabled: bool,
    /// dB per band of `equalizer::FREQUENCIES`.
    #[serde(rename = "settings.equalizerGains")]
    pub equalizer_gains: Vec<f64>,
    /// A preset's id, or `equalizer::CUSTOM`.
    #[serde(rename = "settings.equalizerPresetID")]
    pub equalizer_preset: String,
    /// The speed last picked for each podcast, by its id.
    #[serde(rename = "playback.podcastSpeeds")]
    pub podcast_speeds: std::collections::HashMap<String, f64>,
    /// The length of the last sleep timer.
    #[serde(rename = "sleepTimerLastMinutes")]
    pub sleep_minutes: u64,
    /// Skip the talking and skits of music videos with SponsorBlock.
    #[serde(rename = "settings.skipNonMusic")]
    pub skip_non_music: bool,
    /// Desktop only: the board's tiles in order, each with its shape.
    /// `None` until it's edited.
    #[serde(rename = "desktop.board")]
    pub board: Option<Vec<(String, String)>>,
    /// Crate Dig's best score.
    #[serde(rename = "crateDig.best")]
    pub crate_dig_best: u32,
}

impl Default for PlayerDefaults {
    fn default() -> Self {
        Self {
            repeat: false,
            volume: 1.0,
            equalizer_enabled: false,
            equalizer_gains: vec![0.0; crate::player::equalizer::FREQUENCIES.len()],
            equalizer_preset: "flat".into(),
            podcast_speeds: Default::default(),
            sleep_minutes: 15,
            skip_non_music: true,
            board: None,
            crate_dig_best: 0,
        }
    }
}

impl PlayerDefaults {
    /// The gains mpv applies: `None` while the equalizer is off.
    pub fn equalizer(&self) -> Option<Vec<f64>> {
        self.equalizer_enabled.then(|| self.equalizer_gains.clone())
    }

    pub fn default_path() -> Option<std::path::PathBuf> {
        crate::player::crossfade::TransitionSettings::default_path()
            .map(|path| path.with_file_name("player_defaults.json"))
    }

    /// A missing or unreadable file reads as the defaults.
    pub fn load(path: &std::path::Path) -> Self {
        load_keeping_valid_keys(path)
    }

    pub fn save(&self, path: &std::path::Path) -> std::io::Result<()> {
        write_whole(path, &serde_json::to_vec(self)?)
    }
}
