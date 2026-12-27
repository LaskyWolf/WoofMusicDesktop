//! `Trop/Services/ArtistKindService.swift`: what kind of act an artist is
//! ("Band", "Singer", "Rapper"…), and their genres. YouTube Music only says
//! "Artist", so both come from MusicBrainz. Each name is looked up once; hits and misses
//! are saved.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::data::database_service::DatabaseService;
use crate::settings::settings_store::write_whole;

const USER_AGENT: &str = "WoofMusic/1.3 ( https://github.com/LaskyWolf/WoofMusic )";
/// MusicBrainz allows 1 request per second; a small margin keeps under it.
const REQUEST_INTERVAL: Duration = Duration::from_millis(1100);
/// MusicBrainz answers 503 to roughly one request in six even at that pace.
const MAX_ATTEMPTS: usize = 3;
const MINIMUM_SCORE: i64 = 90;

const MAX_GENRES: usize = 5;
/// Keeps the file small; it is rewritten on every new key.
const MAX_SAVED: usize = 500;

/// What MusicBrainz says about an artist; empty when it doesn't know them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Act {
    kind: Option<String>,
    /// The most common first.
    genres: Vec<String>,
}

impl Act {
    fn into_genres(mut self) -> Vec<String> {
        self.genres.extend(self.kind);
        self.genres
    }
}

/// By lowercased name.
static CACHE: LazyLock<Mutex<HashMap<String, Act>>> =
    LazyLock::new(|| Mutex::new(file().map(|file| load(&file)).unwrap_or_default()));
static NEXT_REQUEST: LazyLock<Mutex<Option<Instant>>> = LazyLock::new(Mutex::default);

fn cache() -> MutexGuard<'static, HashMap<String, Act>> {
    CACHE.lock().unwrap_or_else(|e| e.into_inner())
}

fn file() -> Option<PathBuf> {
    Some(DatabaseService::default_path()?.with_file_name("artist_kinds.json"))
}

/// A missing or unreadable file reads as empty.
pub(super) fn load<T: DeserializeOwned>(file: &Path) -> HashMap<String, T> {
    let saved = std::fs::read(file).ok();
    saved
        .and_then(|saved| serde_json::from_slice(&saved).ok())
        .unwrap_or_default()
}

pub(super) fn save<T: Serialize>(saved: &HashMap<String, T>, file: &Path) {
    let written = serde_json::to_vec(saved)
        .map_err(std::io::Error::from)
        .and_then(|saved| write_whole(file, &saved));
    if let Err(error) = written {
        log::warn!("{} wasn't saved: {error}", file.display());
    }
}

pub(super) fn keep<T>(saved: &mut HashMap<String, T>, most: usize, key: String, value: T) {
    // ponytail: evicts any key, not the oldest; it is just looked up again.
    while saved.len() >= most
        && !saved.contains_key(&key)
        && let Some(other) = saved.keys().next().cloned()
    {
        saved.remove(&other);
    }
    saved.insert(key, value);
}

/// The artist's kind from the cache alone, so a row can show it at once.
pub fn cached_kind(name: &str) -> Option<String> {
    cache().get(&name.trim().to_lowercase())?.kind.clone()
}

/// The artist's kind, or `None` when MusicBrainz has no confident match.
pub async fn kind(http: &reqwest::Client, name: &str) -> Option<String> {
    act(http, name).await?.kind
}

/// The artist's genres, the most common first, then their kind: a "Rapper"
/// can have no genres. `None` when MusicBrainz didn't answer.
pub async fn genres(http: &reqwest::Client, name: &str) -> Option<Vec<String>> {
    act(http, name).await.map(Act::into_genres)
}

/// `genres`, when they were looked up before.
pub fn cached_genres(name: &str) -> Option<Vec<String>> {
    let act = cache().get(&name.trim().to_lowercase()).cloned();
    act.map(Act::into_genres)
}

async fn act(http: &reqwest::Client, name: &str) -> Option<Act> {
    let key = name.trim().to_lowercase();
    if key.is_empty() {
        return None;
    }
    for _ in 0..MAX_ATTEMPTS {
        if let Some(cached) = cache().get(&key) {
            return Some(cached.clone());
        }
        wait_for_turn().await;
        // Another caller may have looked the same name up while this one waited.
        if let Some(cached) = cache().get(&key) {
            return Some(cached.clone());
        }
        // Rate limited or offline: not cached, tried again.
        let Some(artists) = search(http, name).await else {
            continue;
        };
        let found = artists
            .iter()
            .find(|artist| {
                artist.score.unwrap_or(0) >= MINIMUM_SCORE && artist.name.to_lowercase() == key
            })
            .map(|artist| Act {
                kind: label(artist),
                genres: top_genres(artist),
            })
            .unwrap_or_default();
        let mut acts = cache();
        keep(&mut acts, MAX_SAVED, key, found.clone());
        if let Some(file) = file() {
            save(&acts, &file);
        }
        return Some(found);
    }
    None
}

/// Waits until a request may go out under the rate limit.
async fn wait_for_turn() {
    loop {
        let wait = {
            let mut next = NEXT_REQUEST.lock().unwrap_or_else(|e| e.into_inner());
            let now = Instant::now();
            match *next {
                Some(at) if at > now => at - now,
                _ => {
                    *next = Some(now + REQUEST_INTERVAL);
                    return;
                }
            }
        };
        tokio::time::sleep(wait).await;
    }
}

async fn search(http: &reqwest::Client, name: &str) -> Option<Vec<MbArtist>> {
    let escaped = name.replace('\\', "\\\\").replace('"', "\\\"");
    let url = reqwest::Url::parse_with_params(
        "https://musicbrainz.org/ws/2/artist/",
        [
            ("query", format!("artist:\"{escaped}\"")),
            ("fmt", "json".to_owned()),
            ("limit", "1".to_owned()),
        ],
    )
    .ok()?;
    let response = http
        .get(url)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/json")
        .send()
        .await
        .ok()?;
    if response.status() != reqwest::StatusCode::OK {
        return None;
    }
    parse(&response.bytes().await.ok()?)
}

fn parse(body: &[u8]) -> Option<Vec<MbArtist>> {
    serde_json::from_slice::<MbSearch>(body)
        .ok()
        .map(|found| found.artists)
}

fn top_genres(artist: &MbArtist) -> Vec<String> {
    let mut tags: Vec<&MbTag> = artist.tags.iter().collect();
    tags.sort_by_key(|tag| std::cmp::Reverse(tag.count.unwrap_or(0)));
    let names = tags.into_iter().take(MAX_GENRES);
    names.map(|tag| tag.name.clone()).collect()
}

fn label(artist: &MbArtist) -> Option<String> {
    let disambiguation = artist
        .disambiguation
        .clone()
        .unwrap_or_default()
        .to_lowercase();
    let tags = artist
        .tags
        .iter()
        .map(|tag| tag.name.as_str())
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let label = match artist.kind.as_deref()? {
        // The disambiguation ("Italian rapper", "Scottish DJ and producer")
        // is curated; tags are crowd-sourced, so they only break the tie.
        "Person" => role(&disambiguation)
            .or_else(|| role(&tags))
            .unwrap_or("Solo Artist"),
        "Group" => {
            let hints = format!("{disambiguation} {tags}");
            if ["group", "idol", "k-pop", "kpop"]
                .iter()
                .any(|hint| hints.contains(hint))
            {
                "Group"
            } else {
                "Band"
            }
        }
        "Orchestra" => "Orchestra",
        "Choir" => "Choir",
        "Character" => "Character",
        _ => return None,
    };
    Some(label.to_owned())
}

/// A solo artist's role from free text, or `None` when it names none.
fn role(text: &str) -> Option<&'static str> {
    let words: HashSet<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let dj = words.contains("dj");
    let producer = words.contains("producer");
    if dj {
        return Some(if producer { "DJ/Producer" } else { "DJ" });
    }
    if words.contains("rapper") || words.contains("rap") {
        return Some("Rapper");
    }
    if words.contains("singer") || words.contains("vocalist") {
        return Some("Singer");
    }
    if producer {
        return Some("Producer");
    }
    words.contains("composer").then_some("Composer")
}

#[derive(Deserialize)]
struct MbSearch {
    artists: Vec<MbArtist>,
}

#[derive(Deserialize)]
struct MbArtist {
    name: String,
    #[serde(rename = "type")]
    kind: Option<String>,
    score: Option<i64>,
    disambiguation: Option<String>,
    #[serde(default)]
    tags: Vec<MbTag>,
}

#[derive(Deserialize)]
struct MbTag {
    name: String,
    count: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(json: &str) -> Option<String> {
        label(&parse(json.as_bytes()).unwrap()[0])
    }

    #[test]
    fn a_person_is_named_by_the_disambiguation_then_the_tags() {
        let rapper = r#"{"artists":[{"name":"X","type":"Person","score":100,"disambiguation":"Italian rapper"}]}"#;
        assert_eq!(answer(rapper).as_deref(), Some("Rapper"));
        let dj = r#"{"artists":[{"name":"X","type":"Person","disambiguation":"Scottish DJ and producer"}]}"#;
        assert_eq!(answer(dj).as_deref(), Some("DJ/Producer"));
        let tagged = r#"{"artists":[{"name":"X","type":"Person","tags":[{"name":"singer"}]}]}"#;
        assert_eq!(answer(tagged).as_deref(), Some("Singer"));
        let bare = r#"{"artists":[{"name":"X","type":"Person"}]}"#;
        assert_eq!(answer(bare).as_deref(), Some("Solo Artist"));
    }

    #[test]
    fn the_most_common_genres_come_first() {
        let tags: Vec<String> = [("a", 1), ("b", 9), ("c", 1), ("d", 3), ("e", 2), ("f", 0)]
            .iter()
            .map(|(name, count)| format!(r#"{{"name":"{name}","count":{count}}}"#))
            .collect();
        let json = format!(
            r#"{{"artists":[{{"name":"X","tags":[{}]}}]}}"#,
            tags.join(",")
        );
        let artists = parse(json.as_bytes()).unwrap();
        assert_eq!(top_genres(&artists[0]), ["b", "d", "e", "a", "c"]);
    }

    #[test]
    fn what_was_found_is_there_after_a_restart() {
        let file = std::env::temp_dir().join(format!("artist_kinds_{}.json", std::process::id()));
        assert_eq!(load::<Act>(&file), HashMap::new());
        let mut acts = HashMap::new();
        for n in 0..MAX_SAVED + 5 {
            keep(&mut acts, MAX_SAVED, n.to_string(), Act::default());
        }
        let act = Act {
            kind: Some("Band".into()),
            genres: vec!["house".into()],
        };
        keep(&mut acts, MAX_SAVED, "daft punk".into(), act.clone());
        assert_eq!(acts.len(), MAX_SAVED);
        save(&acts, &file);
        let saved = load::<Act>(&file);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(saved.get("daft punk"), Some(&act));
        assert_eq!(saved, acts);
    }

    #[test]
    fn groups_are_bands_unless_they_say_group_or_idol() {
        let band = r#"{"artists":[{"name":"X","type":"Group"}]}"#;
        assert_eq!(answer(band).as_deref(), Some("Band"));
        let idols = r#"{"artists":[{"name":"X","type":"Group","tags":[{"name":"k-pop"}]}]}"#;
        assert_eq!(answer(idols).as_deref(), Some("Group"));
    }

    #[test]
    fn other_types_and_unknown_types() {
        let orchestra = r#"{"artists":[{"name":"X","type":"Orchestra"}]}"#;
        assert_eq!(answer(orchestra).as_deref(), Some("Orchestra"));
        let other = r#"{"artists":[{"name":"X","type":"Other"}]}"#;
        assert_eq!(answer(other), None);
        let none = r#"{"artists":[{"name":"X"}]}"#;
        assert_eq!(answer(none), None);
    }
}
