//! Trop/Playback/PlaybackStateService.swift: counts how long each song plays.
//!
//! Every 5 s of listening is banked into the song's total play time (My Top
//! 100 sorts by it), so skipped songs still count. Past 30 s the play also
//! becomes a history event and a monthly play count. The event's time keeps
//! growing until the song stops.
//!
//! Swift is an actor with its own 5 s timer. Here the caller passes the time
//! in and saves what each call returns with [`save`], off the UI thread. The
//! caller also owns the play's `YouTubeHistoryReport`, started on a
//! `PlayRecord::Playback` and fed [`PlaybackStateService::elapsed`].

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use swiftytube::networking::artwork_urls::ArtworkURLs;

use crate::database::database_service::{ConflictResolution, DatabaseService};
use crate::database::entities::song_entity::SongEntity;
use crate::networking::models::yt_item::SongItem;
use crate::services::download_covers::LocalSong;

/// A play counts as listened, for history, from this long.
pub const HISTORY_THRESHOLD: Duration = Duration::from_secs(30);
/// Play time is banked in chunks of at least this many milliseconds.
const BANK_STEP_MS: i64 = 5_000;
/// The remainder banked at stop, down to this many milliseconds.
const MIN_REMAINDER_MS: i64 = 1_000;

/// The play's row in the history, once [`save`] has written it. Records are
/// saved off the UI thread, so the play's later ones find its row here.
pub type EventId = Arc<OnceLock<i64>>;

/// A write the caller saves with [`save`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayRecord {
    /// Adds to the song's total play time, and to its play once that is saved.
    PlayTime {
        video_id: String,
        event: EventId,
        ms: i64,
    },
    /// A listened play, with all its time so far: a history event and the
    /// month's play count.
    Playback {
        video_id: String,
        event: EventId,
        ms: i64,
    },
}

#[derive(Debug, Default)]
pub struct PlaybackStateService {
    current: Option<String>,
    /// Play time before the last resume; paused time never counts.
    played_before: Duration,
    /// When playback last resumed; `None` while paused or still loading.
    resumed_at: Option<Instant>,
    banked_ms: i64,
    recorded: bool,
    event: EventId,
}

impl PlaybackStateService {
    /// Play time of the current song; paused time never counts.
    pub fn elapsed(&self, now: Instant) -> Duration {
        self.played_before + self.resumed_at.map_or(Duration::ZERO, |at| now - at)
    }

    /// Starts paused; `set_playing(true)` begins counting once audio runs.
    pub fn start_tracking(&mut self, video_id: &str) {
        *self = Self {
            current: Some(video_id.to_owned()),
            ..Self::default()
        };
    }

    pub fn set_playing(&mut self, playing: bool, now: Instant) {
        if self.current.is_none() {
            return;
        }
        match (playing, self.resumed_at) {
            (true, None) => self.resumed_at = Some(now),
            (false, Some(at)) => {
                self.played_before += now - at;
                self.resumed_at = None;
            }
            _ => {}
        }
    }

    /// Swift `periodicCheck`: banks each full 5 s chunk and records history
    /// once past the threshold. Call it as often as wanted.
    pub fn tick(&mut self, now: Instant) -> Vec<PlayRecord> {
        let Some(video_id) = self.current.clone() else {
            return Vec::new();
        };
        let elapsed = self.elapsed(now);
        let elapsed_ms = elapsed.as_millis() as i64;
        let mut records = Vec::new();
        // The play is saved with all its time so far, and only later chunks are added to it.
        let counts_now = elapsed >= HISTORY_THRESHOLD && !self.recorded;
        let unbanked = elapsed_ms - self.banked_ms;
        if unbanked >= BANK_STEP_MS || (counts_now && unbanked > 0) {
            records.push(PlayRecord::PlayTime {
                video_id: video_id.clone(),
                event: self.event.clone(),
                ms: elapsed_ms - self.banked_ms,
            });
            self.banked_ms = elapsed_ms;
        }
        if counts_now {
            self.recorded = true;
            records.push(PlayRecord::Playback {
                video_id,
                event: self.event.clone(),
                ms: elapsed_ms,
            });
        }
        records
    }

    /// Banks the rest of the song (down to 1 s, so short plays count) and its
    /// history if it has not been recorded yet.
    pub fn stop_tracking(&mut self, now: Instant) -> Vec<PlayRecord> {
        let Some(video_id) = self.current.take() else {
            return Vec::new();
        };
        let elapsed = self.elapsed(now);
        let elapsed_ms = elapsed.as_millis() as i64;
        let mut records = Vec::new();
        if elapsed_ms - self.banked_ms >= MIN_REMAINDER_MS {
            records.push(PlayRecord::PlayTime {
                video_id: video_id.clone(),
                event: self.event.clone(),
                ms: elapsed_ms - self.banked_ms,
            });
        }
        if elapsed >= HISTORY_THRESHOLD && !self.recorded {
            records.push(PlayRecord::Playback {
                video_id,
                event: self.event.clone(),
                ms: elapsed_ms,
            });
        }
        *self = Self::default();
        records
    }
}

/// Writes `records`. `song` names the row when the song is not in the
/// database yet (Swift `ensureSongEntity` reads it from the queue).
pub fn save(
    db: &DatabaseService,
    song: Option<&SongItem>,
    records: &[PlayRecord],
) -> rusqlite::Result<()> {
    for record in records {
        let (PlayRecord::PlayTime { video_id, .. } | PlayRecord::Playback { video_id, .. }) =
            record;
        if video_id.is_empty() {
            continue;
        }
        let song = song.filter(|song| song.video_id == *video_id);
        ensure_song(db, video_id, song)?;
        match record {
            PlayRecord::PlayTime { event, ms, .. } => {
                db.add_play_time(video_id, event.get().copied(), *ms)?;
            }
            PlayRecord::Playback { event, ms, .. } => {
                if let Some(id) = db.add_event(video_id, *ms)? {
                    // Already set only when the same record is saved twice.
                    let _ = event.set(id);
                }
                let (year, month) = year_month(SystemTime::now());
                db.increment_play_count(video_id, year, month)?;
            }
        }
    }
    Ok(())
}

/// Inserts the song's row when missing, so banking never hits a missing row.
fn ensure_song(
    db: &DatabaseService,
    video_id: &str,
    song: Option<&SongItem>,
) -> rusqlite::Result<()> {
    let now = SystemTime::now();
    let entity = SongEntity {
        id: video_id.to_owned(),
        title: song.map_or_else(|| video_id.to_owned(), |song| song.title.clone()),
        artist_name: song.and_then(|song| song.artists.first().map(|artist| artist.name.clone())),
        album_name: song.and_then(|song| song.album.clone()),
        duration: song.map_or(0, |song| song.duration),
        thumbnail_url: song
            .and_then(|song| song.thumbnail_url.clone())
            .or_else(|| (!LocalSong::is_local(video_id)).then(|| ArtworkURLs::fallback(video_id))),
        liked: false,
        total_play_time: 0,
        in_library: None,
        library_add_token: String::new(),
        library_remove_token: String::new(),
        is_episode: false,
        is_uploaded: false,
        is_video: false,
        create_date: now,
        modify_date: now,
        is_unavailable: false,
    };
    db.insert_on_conflict(&entity, ConflictResolution::Ignore)
        .map(|_| ())
}

/// The year and month of `date` here.
pub(crate) fn year_month(date: SystemTime) -> (i64, i64) {
    let date = jiff::Timestamp::try_from(date)
        .unwrap_or_default()
        .to_zoned(jiff::tz::TimeZone::system());
    (date.year().into(), date.month().into())
}
