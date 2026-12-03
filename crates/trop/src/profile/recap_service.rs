//! `Trop/Profile/RecapService.swift`: listening stats for one period and the
//! badges, read from the local `event` history plus YouTube Music's history.
//! Days and hours come from the local time zone, like Swift's `Calendar.current`.

use std::collections::{HashMap, HashSet};
use std::time::SystemTime;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use rusqlite::{Connection, OptionalExtension};

use super::badge_tally::{self, RecapBadge, RecapPlay};
use crate::database::DbDate;
use crate::database::database_service::DatabaseService;
use crate::history::history_view_model::{RemoteSection, day_for_title, shelf_date};
use crate::networking::models::yt_item::SongItem;
use crate::services::download_covers::LocalSong;

/// No single play lasts longer than a day.
const MAX_PLAY_MS: i64 = 24 * 3_600_000;

/// Length counted for a YouTube history song that came without one.
pub const UNKNOWN_SONG_SECONDS: i64 = 180;

#[derive(Clone, Debug, PartialEq)]
pub struct RecapSong {
    pub id: String,
    pub title: String,
    pub artist: Option<String>,
    pub thumbnail_url: Option<String>,
    pub plays: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecapArtist {
    pub name: String,
    pub minutes: i64,
    pub plays: i64,
    /// The artist's picture when the artist table has it, else the cover of their most played song.
    pub thumbnail_url: Option<String>,
}

/// One period: `start` inclusive, `end` exclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interval {
    pub start: Timestamp,
    pub end: Timestamp,
}

impl Interval {
    fn contains(&self, time: Timestamp) -> bool {
        self.start <= time && time < self.end
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecapStats {
    pub interval: Interval,
    pub total_minutes: i64,
    pub plays: i64,
    /// Minutes per 7-day slice of the period, from its first day.
    pub weekly_minutes: Vec<i64>,
    pub top_song: Option<RecapSong>,
    /// Up to five, most listened first. Empty when no song has an artist name.
    pub top_artists: Vec<RecapArtist>,
    /// Every badge, as of the end of the period.
    pub badges: Vec<RecapBadge>,
    /// Badges earned in the period.
    pub new_badges: Vec<RecapBadge>,
}

impl RecapStats {
    pub fn is_empty(&self) -> bool {
        self.plays == 0
    }

    pub fn unlocked_count(&self) -> usize {
        self.badges.iter().filter(|b| b.is_unlocked).count()
    }
}

// MARK: - Periods

pub fn month_containing(time: Timestamp, tz: &TimeZone) -> Interval {
    let date = time.to_zoned(tz.clone()).date().first_of_month();
    let start = date.to_zoned(tz.clone()).map(|z| z.timestamp());
    let end = date
        .checked_add(1.month())
        .and_then(|next| next.to_zoned(tz.clone()))
        .map(|z| z.timestamp());
    match (start, end) {
        (Ok(start), Ok(end)) => Interval { start, end },
        _ => Interval {
            start: time,
            end: time,
        },
    }
}

pub fn last_month(now: Timestamp, tz: &TimeZone) -> Interval {
    let start = month_containing(now, tz).start;
    month_containing(start - 1.nanosecond(), tz)
}

pub fn month_to_date(now: Timestamp, tz: &TimeZone) -> Interval {
    Interval {
        start: month_containing(now, tz).start,
        end: now,
    }
}

/// "October".
pub fn month_name(interval: Interval, tz: &TimeZone) -> String {
    interval
        .start
        .to_zoned(tz.clone())
        .strftime("%B")
        .to_string()
}

// MARK: - Reading

/// A song from the account's YouTube Music history, dated by its shelf.
#[derive(Clone, Debug)]
pub struct RemotePlay {
    pub song: SongItem,
    pub time: Timestamp,
}

/// The YouTube Music history shelves inside `interval`.
pub fn remote_plays(
    sections: &[RemoteSection],
    interval: Interval,
    now: Timestamp,
    tz: &TimeZone,
) -> Vec<RemotePlay> {
    let today = now.to_zoned(tz.clone()).date();
    sections
        .iter()
        .filter_map(|(title, songs)| {
            let time = day_for_title(title, today)
                .or_else(|| shelf_date(title, today))?
                .to_zoned(tz.clone())
                .ok()?
                .timestamp();
            interval.contains(time).then(|| {
                songs.iter().map(move |song| RemotePlay {
                    song: song.clone(),
                    time,
                })
            })
        })
        .flatten()
        .collect()
}

// ponytail: loads every event up to `end` to compute lifetime badges;
// move the badge counts into SQL if histories reach hundreds of thousands of rows.
/// Every play before `end` (all of them for `None`), oldest first.
pub fn fetch_plays(db: &Connection, end: Option<Timestamp>) -> rusqlite::Result<Vec<RecapPlay>> {
    let end = DbDate(end.map_or_else(
        || SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1 << 40),
        SystemTime::from,
    ));
    let mut statement = db.prepare(
        "SELECT event.song_id, event.timestamp, event.play_time, song.artist_name, song.duration,
                COALESCE(episode.podcast_id, episode.podcast_name, song.artist_name) AS show,
                (COALESCE(song.is_episode, 0) = 1 OR episode.id IS NOT NULL) AS is_ep
         FROM event
         LEFT JOIN song ON song.id = event.song_id
         LEFT JOIN episode ON episode.id = event.song_id
         WHERE event.timestamp < ?
         ORDER BY event.timestamp",
    )?;
    let rows = statement.query_map([end], |row| {
        let time: DbDate = row.get("timestamp")?;
        let Ok(time) = Timestamp::try_from(time.0) else {
            return Ok(None);
        };
        let text = |name| -> rusqlite::Result<Option<String>> {
            Ok(row
                .get::<_, Option<String>>(name)?
                .filter(|text| !text.is_empty()))
        };
        let song_id: String = row.get("song_id")?;
        Ok(Some(RecapPlay {
            time,
            ms: play_ms(row.get("play_time")?),
            artist: text("artist_name")?,
            is_episode: row.get("is_ep")?,
            show: text("show")?,
            // Null when the song isn't saved any more.
            length: row.get::<_, Option<i64>>("duration")?.unwrap_or(0),
            is_own_file: LocalSong::is_local(&song_id),
            song_id,
        }))
    })?;
    rows.filter_map(Result::transpose).collect()
}

/// A corrupt row must not make a negative total or overflow the sums.
fn play_ms(ms: i64) -> i64 {
    ms.clamp(0, MAX_PLAY_MS)
}

/// Whether this app played anything in `interval`.
pub fn has_local_history(db: &DatabaseService, interval: Interval) -> bool {
    db.read(|db| {
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM event WHERE timestamp >= ? AND timestamp < ?)",
            [DbDate(interval.start.into()), DbDate(interval.end.into())],
            |row| row.get(0),
        )
    })
    .unwrap_or(false)
}

/// Stats for `interval`. `time_bent` is whether a podcast speed other than 1× was picked.
pub fn compute(
    db: &DatabaseService,
    remote: &[RemotePlay],
    interval: Interval,
    time_bent: bool,
    tz: &TimeZone,
) -> rusqlite::Result<RecapStats> {
    db.read(|db| {
        let plays = fetch_plays(db, Some(interval.end))?;
        stats(db, &plays, remote, interval, time_bent, tz)
    })
}

/// Every badge as of now, for the profile: the newest earned first.
pub fn lifetime_badges(db: &DatabaseService, time_bent: bool, tz: &TimeZone) -> Vec<RecapBadge> {
    let plays = db
        .read(|db| fetch_plays(db, None))
        .inspect_err(|error| log::error!("Badges failed: {error}"))
        .unwrap_or_default();
    let mut badges = badge_tally::badges(&plays, time_bent, tz);
    badge_tally::newest_first(&mut badges);
    badges
}

// MARK: - Aggregation

fn stats(
    db: &Connection,
    plays: &[RecapPlay],
    remote: &[RemotePlay],
    interval: Interval,
    time_bent: bool,
    tz: &TimeZone,
) -> rusqlite::Result<RecapStats> {
    let local: Vec<&RecapPlay> = plays.iter().filter(|p| p.time >= interval.start).collect();
    // A song this app played in the period is already counted: YouTube
    // history lists the app's own plays too.
    let local_ids: HashSet<&str> = local.iter().map(|p| p.song_id.as_str()).collect();
    let mut remote_songs: HashMap<&str, &SongItem> = HashMap::new();
    for entry in remote {
        remote_songs
            .entry(&entry.song.video_id)
            .or_insert(&entry.song);
    }
    // Badges read local plays only: a history song's hour is unknown.
    let remote_plays: Vec<RecapPlay> = remote
        .iter()
        .filter(|entry| !local_ids.contains(entry.song.video_id.as_str()))
        .map(|entry| {
            let seconds = if entry.song.duration > 0 {
                entry.song.duration
            } else {
                UNKNOWN_SONG_SECONDS
            };
            let song = &entry.song;
            RecapPlay {
                song_id: song.video_id.clone(),
                time: entry.time,
                ms: play_ms(seconds.saturating_mul(1000)),
                artist: song.artists.first().map(|a| a.name.clone()),
                is_episode: song.music_video_type.as_deref()
                    == Some("MUSIC_VIDEO_TYPE_PODCAST_EPISODE"),
                ..RecapPlay::default()
            }
        })
        .collect();
    let in_period: Vec<&RecapPlay> = local.into_iter().chain(remote_plays.iter()).collect();
    let total_ms: i64 = in_period.iter().map(|p| p.ms).sum();

    let start_day = interval.start.to_zoned(tz.clone()).date();
    let end_day = interval.end.to_zoned(tz.clone()).date();
    let days_between = |a: Date, b: Date| a.until(b).map_or(0, |span| span.get_days() as i64);
    let day_count = days_between(start_day, end_day).max(1);
    // Whole weeks; the last one takes the month's leftover days.
    let mut weekly = vec![0i64; (day_count / 7).max(1) as usize];
    for p in &in_period {
        let index = (days_between(start_day, p.time.to_zoned(tz.clone()).date()) / 7)
            .clamp(0, weekly.len() as i64 - 1);
        weekly[index as usize] += p.ms;
    }

    let music: Vec<&&RecapPlay> = in_period.iter().filter(|p| !p.is_episode).collect();
    let mut song_plays: HashMap<&str, i64> = HashMap::new();
    for p in &music {
        *song_plays.entry(&p.song_id).or_default() += 1;
    }
    // Most plays; ties go to the smaller id, like Swift's comparator.
    let top_song_id = song_plays
        .iter()
        .max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)))
        .map(|(id, _)| id.to_string());

    let mut artist_ms: HashMap<&str, i64> = HashMap::new();
    let mut artist_plays: HashMap<&str, i64> = HashMap::new();
    let mut artist_song_plays: HashMap<&str, HashMap<&str, i64>> = HashMap::new();
    for p in &music {
        let Some(artist) = p.artist.as_deref() else {
            continue;
        };
        *artist_ms.entry(artist).or_default() += p.ms;
        *artist_plays.entry(artist).or_default() += 1;
        *artist_song_plays
            .entry(artist)
            .or_default()
            .entry(&p.song_id)
            .or_default() += 1;
    }
    let mut ranked: Vec<(&str, i64)> = artist_ms.iter().map(|(k, v)| (*k, *v)).collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let top_artist_names: Vec<&str> = ranked.into_iter().take(5).map(|(name, _)| name).collect();
    let artist_top_song: HashMap<&str, String> = top_artist_names
        .iter()
        .filter_map(|name| {
            let songs = artist_song_plays.get(name)?;
            let (id, _) = songs
                .iter()
                .max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)))?;
            Some((*name, id.to_string()))
        })
        .collect();

    let mut ids: Vec<String> = artist_top_song.values().cloned().collect();
    ids.extend(top_song_id.clone());
    ids.sort();
    ids.dedup();
    let songs = DatabaseService::fetch_song_map_by_ids(&ids, db)?;
    let top_song = top_song_id.and_then(|id| {
        let plays = song_plays.get(id.as_str()).copied().unwrap_or(0);
        if let Some(song) = songs.get(&id) {
            return Some(RecapSong {
                title: song.title.clone(),
                artist: song.artist_name.clone(),
                thumbnail_url: song.thumbnail_url.clone(),
                plays,
                id,
            });
        }
        remote_songs.get(id.as_str()).map(|song| RecapSong {
            title: song.title.clone(),
            artist: song.artists.first().map(|a| a.name.clone()),
            thumbnail_url: song.thumbnail_url.clone(),
            plays,
            id,
        })
    });
    let mut top_artists = Vec::new();
    for name in top_artist_names {
        let picture: Option<String> = db
            .query_row(
                "SELECT thumbnail_url FROM artist WHERE name = ? AND thumbnail_url IS NOT NULL LIMIT 1",
                [name],
                |row| row.get(0),
            )
            .optional()?;
        let song_cover = artist_top_song.get(name).and_then(|id| {
            songs
                .get(id)
                .and_then(|s| s.thumbnail_url.clone())
                .or_else(|| {
                    remote_songs
                        .get(id.as_str())
                        .and_then(|s| s.thumbnail_url.clone())
                })
        });
        top_artists.push(RecapArtist {
            name: name.to_owned(),
            minutes: artist_ms.get(name).copied().unwrap_or(0) / 60_000,
            plays: artist_plays.get(name).copied().unwrap_or(0),
            thumbnail_url: picture.or(song_cover),
        });
    }

    let badges = badge_tally::badges(plays, time_bent, tz);
    // Time Bender has no date, so it never counts as new.
    let new_badges = badges
        .iter()
        .filter(|badge| badge.earned_on.is_some_and(|on| on >= interval.start))
        .cloned()
        .collect();

    Ok(RecapStats {
        interval,
        total_minutes: total_ms / 60_000,
        plays: in_period.len() as i64,
        weekly_minutes: weekly.into_iter().map(|ms| ms / 60_000).collect(),
        top_song,
        top_artists,
        badges,
        new_badges,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn song_play(id: &str, time: &str, minutes: i64, artist: &str) -> RecapPlay {
        RecapPlay {
            song_id: id.into(),
            time: at(time),
            ms: play_ms(minutes * 60_000),
            artist: Some(artist.into()),
            ..RecapPlay::default()
        }
    }

    /// YouTube's titles can be days as well as periods. Each one counts.
    #[test]
    fn plays_count_under_every_kind_of_title() {
        let now = at("2026-11-19T12:00:00Z");
        let titles = [
            "Today",
            "Monday",
            "November 12",
            "Last week",
            "October",
            "?",
        ];
        let song = SongItem::default();
        let sections = titles.map(|title| (title.to_owned(), vec![song.clone()]));
        let month = month_to_date(now, &TimeZone::UTC);
        let days: Vec<i8> = remote_plays(&sections, month, now, &TimeZone::UTC)
            .iter()
            .map(|play| play.time.to_zoned(TimeZone::UTC).day())
            .collect();
        assert_eq!(days, [19, 16, 12, 12]);
    }

    #[test]
    fn a_month_runs_from_its_first_midnight() {
        let tz = TimeZone::UTC;
        let month = last_month(at("2026-11-19T10:00:00Z"), &tz);
        assert_eq!(month.start, at("2026-10-01T00:00:00Z"));
        assert_eq!(month.end, at("2026-11-01T00:00:00Z"));
        assert_eq!(month_name(month, &tz), "October");
    }

    #[test]
    fn stats_rank_songs_and_artists_in_the_period() {
        let db = DatabaseService::open_in_memory();
        let plays = vec![
            song_play("old", "2026-09-30T12:00:00Z", 100, "Before"),
            song_play("a", "2026-10-02T12:00:00Z", 4, "Pup"),
            song_play("a", "2026-10-09T12:00:00Z", 4, "Pup"),
            song_play("b", "2026-10-20T12:00:00Z", 30, "Wolf"),
        ];
        let tz = TimeZone::UTC;
        let interval = month_containing(at("2026-10-15T00:00:00Z"), &tz);
        let stats = db
            .read(|db| stats(db, &plays, &[], interval, false, &tz))
            .unwrap();
        assert_eq!(stats.total_minutes, 38);
        assert_eq!(stats.plays, 3);
        assert_eq!(stats.weekly_minutes, vec![4, 4, 30, 0]);
        assert_eq!(stats.top_song.as_ref().map(|s| s.plays), None); // songs not in the db
        assert_eq!(stats.top_artists[0].name, "Wolf");
        assert_eq!(stats.top_artists[1].plays, 2);
        // 138 minutes, all at noon: Lunch Break unlocks once October passes 120.
        let new: Vec<_> = stats.new_badges.iter().map(|b| b.kind).collect();
        assert!(new.contains(&badge_tally::BadgeKind::LunchBreak));
        assert!(!new.contains(&badge_tally::BadgeKind::FirstSteps));
    }

    #[test]
    fn corrupt_play_times_cannot_make_negative_or_overflowing_totals() {
        let db = DatabaseService::open_in_memory();
        let plays = vec![
            song_play("a", "2026-10-02T12:00:00Z", -500, "Pup"),
            song_play("b", "2026-10-03T12:00:00Z", 5, "Wolf"),
        ];
        let huge = |id: &str| RecapPlay {
            ms: play_ms(i64::MAX),
            ..song_play(id, "2026-10-04T12:00:00Z", 0, "Pup")
        };
        let plays: Vec<RecapPlay> = plays.into_iter().chain([huge("c"), huge("d")]).collect();
        let tz = TimeZone::UTC;
        let interval = month_containing(at("2026-10-15T00:00:00Z"), &tz);
        let stats = db
            .read(|db| stats(db, &plays, &[], interval, false, &tz))
            .unwrap();
        assert!(stats.total_minutes >= 5, "{}", stats.total_minutes);
        assert!(stats.weekly_minutes.iter().all(|m| *m >= 0));
        assert!(stats.top_artists.iter().all(|a| a.minutes >= 0));
    }
}
