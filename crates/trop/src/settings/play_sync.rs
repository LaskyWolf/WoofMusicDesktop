//! Play sync with WoofMusic on iPhone, as its `docs/play-sync.md` says: each
//! Google account's plays are in one Woof Cloud blob per week, so History,
//! Recap and the badges are the same on every device with the same code.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use swiftytube::auth::auth_state::AuthState;

use super::settings_store::{SettingsStore, write_whole};
use super::woof_cloud::{FORMAT, SyncCode, SyncError, WoofCloud, read_document};
use crate::database::database_service::{ConflictResolution, DatabaseService};
use crate::database::entities::song_entity::SongEntity;
use crate::database::{DbDate, Record, from_millis, to_millis};
use crate::playback::playback_state_service::year_month;

const WEEK: i64 = 7 * 24 * 60 * 60 * 1000;
/// The database's dates have four-digit years, so weeks end before 10000.
const LAST_WEEK: i64 = 253_402_300_800_000 / WEEK - 1;
/// The play time of a deleted play.
const DELETED: i64 = -1;

/// What names the Google account: its `DATASYNC_ID`, or its email.
pub fn account_id(auth: &AuthState, email: Option<&str>) -> Option<String> {
    auth.account_id()
        .or(email.map(str::trim))
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
}

/// What a blob holds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Week {
    /// "milliseconds song" to how long it played.
    plays: BTreeMap<String, i64>,
    songs: BTreeMap<String, Map<String, Value>>,
    /// The format, and what a newer app added.
    #[serde(flatten)]
    rest: Map<String, Value>,
}

impl Week {
    /// This device's content, short, to see later whether it changed.
    fn hash(&self) -> String {
        let text = serde_json::to_vec(self).expect("its keys are text");
        Sha256::digest(text)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

fn merge(local: &Week, remote: &Week) -> Week {
    let mut merged = remote.clone();
    for (key, &here) in &local.plays {
        let there = merged.plays.entry(key.clone()).or_insert(here);
        *there = match here == DELETED || *there == DELETED {
            true => DELETED,
            false => here.max(*there),
        };
    }
    for (id, song) in &local.songs {
        merged
            .songs
            .entry(id.clone())
            .or_insert_with(|| song.clone());
    }
    let played: HashSet<&str> = merged
        .plays
        .iter()
        .filter(|(_, ms)| **ms > DELETED)
        .filter_map(|(key, _)| Some(key.split_once(' ')?.1))
        .collect();
    merged.songs.retain(|id, _| played.contains(id.as_str()));
    merged
}

/// The time and song of one of `week`'s plays.
fn parse(key: &str, week: i64) -> Option<(i64, &str)> {
    let (ms, song) = key.split_once(' ')?;
    let ms: i64 = ms.parse().ok()?;
    (!song.is_empty() && ms.div_euclid(WEEK) == week).then_some((ms, song))
}

fn describe(song: &SongEntity) -> Map<String, Value> {
    let song = json!({
        "title": song.title,
        "artist": song.artist_name,
        "album": song.album_name,
        "duration": song.duration,
        "thumbnail": song.thumbnail_url,
        "episode": song.is_episode,
        "video": song.is_video,
        "uploaded": song.is_uploaded,
    });
    match song {
        Value::Object(song) => song,
        _ => unreachable!("json! made an object"),
    }
}

/// This device's plays, of `only` that week or of all of them.
fn read_weeks(db: &Connection, only: Option<i64>) -> rusqlite::Result<BTreeMap<i64, Week>> {
    let (first, last) = only.map_or((0, LAST_WEEK), |week| (week, week));
    let start = DbDate(from_millis(first * WEEK));
    let end = DbDate(from_millis((last + 1) * WEEK - 1));
    let songs: HashMap<String, SongEntity> = db
        .prepare(
            "SELECT * FROM song WHERE id IN
             (SELECT song_id FROM event WHERE timestamp BETWEEN ? AND ?)",
        )?
        .query_map(params![start, end], |row| {
            SongEntity::from_row(row).map(|song| (song.id.clone(), song))
        })?
        .collect::<rusqlite::Result<_>>()?;

    let mut weeks = BTreeMap::<i64, Week>::new();
    let mut plays = db.prepare(
        "SELECT song_id, timestamp, play_time FROM event WHERE timestamp BETWEEN ?1 AND ?2
         UNION ALL
         SELECT song_id, timestamp, ?3 FROM deleted_play WHERE timestamp BETWEEN ?1 AND ?2",
    )?;
    let mut rows = plays.query(params![start, end, DELETED])?;
    while let Some(row) = rows.next()? {
        let (song, date, played): (String, DbDate, i64) = (row.get(0)?, row.get(1)?, row.get(2)?);
        let ms = to_millis(date.0);
        let week = weeks.entry(ms.div_euclid(WEEK)).or_default();
        if played > DELETED
            && let Some(entity) = songs.get(&song)
        {
            week.songs.insert(song.clone(), describe(entity));
        }
        week.plays.insert(format!("{ms} {song}"), played);
    }
    Ok(weeks)
}

/// Changes this device to match `merged`, which `before` was merged into.
/// Returns whether it changed anything, and the content to remember: none
/// when it's no longer `before`, so the week syncs next time too.
fn apply(
    db: &Transaction,
    week: i64,
    merged: &Week,
    before: &Week,
) -> rusqlite::Result<(bool, Option<String>)> {
    let read = || -> rusqlite::Result<Week> {
        Ok(read_weeks(db, Some(week))?
            .remove(&week)
            .unwrap_or_default())
    };
    // Read again: the song may still be playing.
    let now = read()?;
    let mut changed = false;
    for (key, &played) in &merged.plays {
        let Some((ms, song)) = parse(key, week) else {
            continue;
        };
        let date = DbDate(from_millis(ms));
        match now.plays.get(key) {
            Some(&DELETED) => {}
            _ if played == DELETED => {
                let deleted = db.execute(
                    "DELETE FROM event WHERE song_id = ? AND timestamp = ?",
                    params![song, date],
                )?;
                db.execute(
                    "INSERT OR IGNORE INTO deleted_play (song_id, timestamp) VALUES (?, ?)",
                    params![song, date],
                )?;
                changed |= deleted > 0;
            }
            None if played > DELETED => {
                changed |= add(db, song, ms, played, merged.songs.get(song))?;
            }
            Some(&here) if played > here => {
                db.execute(
                    "UPDATE event SET play_time = ? WHERE song_id = ? AND timestamp = ?",
                    params![played, song, date],
                )?;
                add_time(db, song, played - here)?;
                changed = true;
            }
            _ => {}
        }
    }
    let after = read()?;
    Ok((changed, (now == *before).then(|| after.hash())))
}

/// Adds a play from another device. `false` when nothing says what its song is.
fn add(
    db: &Transaction,
    id: &str,
    ms: i64,
    played: i64,
    song: Option<&Map<String, Value>>,
) -> rusqlite::Result<bool> {
    let date = from_millis(ms);
    if DatabaseService::fetch_one_in::<SongEntity>(db, id)?.is_none() {
        let text = |key| Some(song?.get(key)?.as_str()?.to_owned());
        let is = |key| song.and_then(|song| song.get(key)) == Some(&Value::Bool(true));
        let Some(title) = text("title") else {
            return Ok(false);
        };
        let now = SystemTime::now();
        let entity = SongEntity {
            id: id.to_owned(),
            title,
            artist_name: text("artist"),
            album_name: text("album"),
            duration: song
                .and_then(|song| song.get("duration")?.as_f64())
                .map_or(0, |seconds| seconds as i64),
            thumbnail_url: text("thumbnail"),
            liked: false,
            total_play_time: 0,
            in_library: None,
            library_add_token: String::new(),
            library_remove_token: String::new(),
            is_episode: is("episode"),
            is_uploaded: is("uploaded"),
            is_video: is("video"),
            create_date: now,
            modify_date: now,
            is_unavailable: false,
        };
        DatabaseService::insert_in(db, &entity, ConflictResolution::Ignore)?;
    }
    let added = db.execute(
        "INSERT OR IGNORE INTO event (song_id, timestamp, play_time) VALUES (?, ?, ?)",
        params![id, DbDate(date), played],
    )? > 0;
    if added {
        add_time(db, id, played)?;
        let (year, month) = year_month(date);
        DatabaseService::increment_play_count_in(db, id, year, month)?;
    }
    Ok(added)
}

fn add_time(db: &Transaction, song: &str, ms: i64) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE song SET total_play_time = total_play_time + ? WHERE id = ?",
        params![ms, song],
    )?;
    Ok(())
}

/// Each week's blob version and this device's content after its last sync.
#[derive(Default, Serialize, Deserialize)]
struct Remembered {
    /// The account's name, which is also made from the sync code.
    account: String,
    weeks: BTreeMap<i64, (u64, String)>,
}

impl Remembered {
    /// Without what was saved for this account, every week is merged again,
    /// which changes nothing.
    fn load(path: &Path, account: &str) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
            .filter(|saved: &Self| saved.account == account)
            .unwrap_or_else(|| Self {
                account: account.to_owned(),
                weeks: BTreeMap::new(),
            })
    }

    fn save(&self, path: &Path) -> std::io::Result<()> {
        write_whole(path, &serde_json::to_vec(self)?)
    }
}

/// `play_sync.json` next to the settings.
pub fn default_path() -> Option<PathBuf> {
    SettingsStore::default_path().map(|path| path.with_file_name("play_sync.json"))
}

/// Syncs the plays in `db`, which are those of the Google account `id`, and
/// remembers what it did in `saved`. Returns whether it changed `db`, which it
/// may have done before it failed.
pub async fn sync(
    cloud: &WoofCloud,
    code: &SyncCode,
    id: &str,
    db: Arc<DatabaseService>,
    saved: &Path,
) -> (bool, Result<(), SyncError>) {
    let mut changed = false;
    let mut remembered = Remembered::load(saved, &code.account_name(id));
    let result = sync_weeks(cloud, code, db, &mut remembered, &mut changed).await;
    if let Err(error) = remembered.save(saved) {
        log::warn!("Could not save the play sync's state: {error}");
    }
    (changed, result)
}

async fn sync_weeks(
    cloud: &WoofCloud,
    code: &SyncCode,
    db: Arc<DatabaseService>,
    remembered: &mut Remembered,
    changed: &mut bool,
) -> Result<(), SyncError> {
    let prefix = format!("woofmusic.plays.{}.", remembered.account);
    let remote: BTreeMap<i64, u64> = cloud
        .list(code)
        .await?
        .iter()
        .filter_map(|blob| {
            let week: i64 = blob.key.strip_prefix(&prefix)?.parse().ok()?;
            (0..=LAST_WEEK)
                .contains(&week)
                .then_some((week, blob.version))
        })
        .collect();
    let mut local = with_db(&db, |db| db.read(|db| read_weeks(db, None))).await?;
    let weeks: BTreeSet<i64> = remote.keys().chain(local.keys()).copied().collect();

    let mut result = Ok(());
    for week in weeks.into_iter().rev() {
        let before = local.remove(&week).unwrap_or_default();
        let version = remote.get(&week).copied();
        let current = (version.unwrap_or(0), before.hash());
        if remembered.weeks.get(&week) == Some(&current) {
            continue;
        }
        let key = format!("{prefix}{week}");
        let merged = cloud.update(code, &key, version.is_some(), |text| {
            let remote: Week = read_document(text)?;
            let mut merged = merge(&before, &remote);
            merged.rest.entry("format").or_insert_with(|| FORMAT.into());
            let text = || serde_json::to_string(&merged).expect("its keys are text");
            let save = (merged != remote).then(text);
            Ok((merged, save))
        });
        let (merged, version) = match merged.await {
            Ok(merged) => merged,
            // It stays as it is, and the other weeks still sync.
            Err(error @ SyncError::Unreadable) => {
                result = Err(error);
                continue;
            }
            Err(error) => return Err(error),
        };
        let (applied, content) = with_db(&db, move |db| {
            db.write(|db| apply(db, week, &merged, &before))
        })
        .await?;
        *changed |= applied;
        match content {
            Some(content) => remembered.weeks.insert(week, (version, content)),
            None => remembered.weeks.remove(&week),
        };
    }
    result
}

async fn with_db<T: Send + 'static>(
    db: &Arc<DatabaseService>,
    work: impl FnOnce(&DatabaseService) -> rusqlite::Result<T> + Send + 'static,
) -> Result<T, SyncError> {
    let db = db.clone();
    match tokio::task::spawn_blocking(move || work(&db)).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => {
            log::warn!("Play sync couldn't use the database: {error}");
            Err(SyncError::DataFolder)
        }
        Err(_) => Err(SyncError::DataFolder),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::history_view_model::HistoryViewModel;

    #[test]
    fn plays_merge_as_on_the_iphone() {
        #[derive(Deserialize)]
        struct Case {
            name: String,
            local: Week,
            remote: Week,
            result: Week,
        }
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../fixtures/trop/play_sync_cases.json"
        );
        let cases: HashMap<String, Vec<Case>> =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert!(!cases["merge"].is_empty());
        for case in &cases["merge"] {
            let merged = merge(&case.local, &case.remote);
            assert_eq!(merged, case.result, "{}", case.name);
            assert_eq!(merge(&case.local, &merged), merged, "{}", case.name);
        }
    }

    /// The Recap of `recap_cases.json`, the same numbers the iPhone shows
    /// for the same blobs.
    #[test]
    fn synced_plays_give_the_recap_of_the_shared_case() {
        use crate::profile::recap_service::{compute, month_containing};
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Case {
            time_zone: String,
            month: String,
            weeks: Vec<Blob>,
            expected: Expected,
        }
        #[derive(Deserialize)]
        struct Blob {
            week: i64,
            #[serde(flatten)]
            content: Week,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Expected {
            total_minutes: i64,
            plays: i64,
            weekly_minutes: Vec<i64>,
            top_artists: Vec<Artist>,
        }
        #[derive(Deserialize)]
        struct Artist {
            name: String,
            minutes: i64,
        }
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../fixtures/trop/recap_cases.json"
        );
        let case: Case = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let db = DatabaseService::open_in_memory();
        for blob in &case.weeks {
            let empty = Week::default();
            assert!(
                db.write(|db| apply(db, blob.week, &blob.content, &empty))
                    .unwrap()
                    .0
            );
        }
        let tz = jiff::tz::TimeZone::get(&case.time_zone).unwrap();
        let day: jiff::civil::Date = format!("{}-15", case.month).parse().unwrap();
        let interval = month_containing(day.to_zoned(tz.clone()).unwrap().timestamp(), &tz);
        let stats = compute(&db, &[], interval, false, &tz).unwrap();
        let want = &case.expected;
        assert_eq!(stats.total_minutes, want.total_minutes);
        assert_eq!(stats.plays, want.plays);
        assert_eq!(stats.weekly_minutes, want.weekly_minutes);
        let artists: Vec<_> = stats
            .top_artists
            .iter()
            .map(|a| (a.name.as_str(), a.minutes))
            .collect();
        let wanted: Vec<_> = want
            .top_artists
            .iter()
            .map(|a| (a.name.as_str(), a.minutes))
            .collect();
        assert_eq!(artists, wanted);
    }

    #[test]
    fn an_account_has_one_id_however_it_was_saved() {
        let id = |sync: Option<&str>, email| {
            let auth = AuthState {
                data_sync_id: sync.map(str::to_owned),
                ..AuthState::guest()
            };
            account_id(&auth, email)
        };
        for same in ["123", "123||", "||123", "999||123", "999||123||"] {
            assert_eq!(id(Some(same), Some("a@b.c")).as_deref(), Some("123"));
        }
        for none in [None, Some(""), Some("||")] {
            assert_eq!(id(none, Some(" a@b.c\n")).as_deref(), Some("a@b.c"));
            assert_eq!(id(none, Some(" ")), None);
            assert_eq!(id(none, None), None);
        }
    }

    fn week(text: Value) -> Week {
        serde_json::from_value(text).unwrap()
    }

    fn all(db: &DatabaseService) -> Week {
        let weeks = db.read(|db| read_weeks(db, None)).unwrap();
        assert!(weeks.keys().all(|week| *week == 0));
        weeks.into_values().next().unwrap_or_default()
    }

    /// The song's play time, and how many plays its months count.
    fn counts(db: &DatabaseService) -> (i64, i64) {
        let sql = "SELECT total_play_time, (SELECT SUM(count) FROM play_count) FROM song";
        db.read(|db| db.query_row(sql, [], |row| Ok((row.get(0)?, row.get(1)?))))
            .unwrap()
    }

    #[test]
    fn plays_are_added_grown_and_deleted_once() {
        let db = DatabaseService::open_in_memory();
        let apply = |merged: &Week, before: &Week| {
            db.write(|db| super::apply(db, 0, merged, before)).unwrap()
        };
        let mut remote = week(json!({
            "plays": {"1000 a b": 30000, "2000 unknown": 5, "604800000 a b": 5, "nonsense": 5},
            "songs": {"a b": {"title": "A", "artist": "Pup", "duration": 200, "episode": true}},
        }));
        let empty = Week::default();
        let (changed, content) = apply(&remote, &empty);
        assert!(changed);
        let added = all(&db);
        assert_eq!(content, Some(added.hash()));
        assert_eq!(added.plays, BTreeMap::from([("1000 a b".into(), 30000)]));
        let song = &added.songs["a b"];
        assert_eq!(
            (&song["title"], &song["artist"]),
            (&json!("A"), &json!("Pup"))
        );
        assert_eq!(
            (&song["duration"], &song["episode"]),
            (&json!(200), &json!(true))
        );
        assert_eq!(counts(&db), (30000, 1));
        assert!(!apply(&remote, &added).0, "a second time changes nothing");
        assert_eq!(counts(&db), (30000, 1));

        // It plays on here while the sync runs: not remembered as synced.
        db.write(|db| db.execute("UPDATE event SET play_time = 40000", []))
            .unwrap();
        assert_eq!(apply(&remote, &added), (false, None));
        *remote.plays.get_mut("1000 a b").unwrap() = 90000;
        assert!(apply(&remote, &all(&db)).0);
        assert_eq!(all(&db).plays["1000 a b"], 90000);
        assert_eq!(counts(&db), (80000, 1), "only the difference");

        // Deleted here: it doesn't come back, and the other devices delete it.
        let id = db
            .read(|db| db.query_row("SELECT id FROM event", [], |row| row.get(0)))
            .unwrap();
        HistoryViewModel::delete_events(&db, &[id]).unwrap();
        let deleted = all(&db);
        assert_eq!(
            deleted.plays,
            BTreeMap::from([("1000 a b".into(), DELETED)])
        );
        assert!(deleted.songs.is_empty());
        assert!(!apply(&remote, &deleted).0);
        assert_eq!(all(&db), deleted);

        // Deleted on another device.
        let other = DatabaseService::open_in_memory();
        let apply = |merged: &Week| {
            other
                .write(|db| super::apply(db, 0, merged, &all_in(db)))
                .unwrap()
        };
        assert!(apply(&remote).0);
        assert!(apply(&merge(&deleted, &remote)).0);
        assert_eq!(all(&other), deleted);
    }

    fn all_in(db: &Connection) -> Week {
        read_weeks(db, Some(0))
            .unwrap()
            .remove(&0)
            .unwrap_or_default()
    }
}
