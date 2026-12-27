//! `Trop/Core/Covers/AnimatedCovers.swift`: finds and keeps the official
//! animated covers of albums that have one. The iPhone also saves a video's
//! first frame, for the Lock Screen.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::Url;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::animated_cover_match::{self as matching, AnimatedCoverQuery, AnimatedCoverShape};

/// All the saved videos together.
const MAX_BYTES: u64 = 300_000_000;
/// A video is about 8 MB, a page less than 2.
const MAX_DOWNLOAD: usize = 40_000_000;
/// An album without an animated cover can get one later.
const MISS_LIFETIME: Duration = Duration::from_secs(14 * 24 * 3600);
const MAX_PAGES: usize = 3;
/// The file with every album looked up.
const LIST: &str = "found.json";
const TIMEOUT: Duration = Duration::from_secs(20);

/// Where an album's covers are. Both `None` when it has none.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Found {
    square: Option<String>,
    tall: Option<String>,
    /// Seconds since 1970.
    date: u64,
}

impl Found {
    fn holds(&self, now: u64) -> bool {
        self.square.is_some()
            || self.tall.is_some()
            || now.saturating_sub(self.date) < MISS_LIFETIME.as_secs()
    }
}

/// What one cover is saved as.
pub fn key(query: &AnimatedCoverQuery, shape: AnimatedCoverShape) -> String {
    format!("{}{}", album_key(query), shape.name())
}

fn album_key(query: &AnimatedCoverQuery) -> String {
    let title = match &query.album {
        Some(_) => "",
        None => query.title.as_deref().unwrap_or(""),
    };
    let names = [&query.artist, query.album.as_deref().unwrap_or(""), title];
    let hash = Sha256::digest(names.map(matching::plain).join("|"));
    hash[..12]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub struct AnimatedCovers {
    folder: PathBuf,
    http: reqwest::Client,
    /// By `album_key`. `None` until it's read.
    // ponytail: one download at a time, so a page and the player share the
    // same one. Give each album its own lock if they wait for each other.
    found: tokio::sync::Mutex<Option<HashMap<String, Found>>>,
}

type Failure = Box<dyn std::error::Error + Send + Sync>;

impl AnimatedCovers {
    pub fn new(folder: PathBuf, http: reqwest::Client) -> Self {
        Self {
            folder,
            http,
            found: Default::default(),
        }
    }

    /// The saved video, downloaded first if needed. `None` when there is none.
    pub async fn video(
        &self,
        query: &AnimatedCoverQuery,
        shape: AnimatedCoverShape,
        country: &str,
    ) -> Option<PathBuf> {
        let file = self.folder.join(key(query, shape) + ".mp4");
        if is_saved(&file) {
            return Some(file);
        }
        let mut known = self.found.lock().await;
        if is_saved(&file) {
            return Some(file);
        }
        let known = known.get_or_insert_with(|| {
            let list = fs::read(self.folder.join(LIST)).ok();
            list.and_then(|json| serde_json::from_slice(&json).ok())
                .unwrap_or_default()
        });
        match self.download(query, shape, country, known, &file).await {
            Ok(is_there) => is_there.then_some(file),
            Err(error) => {
                log::info!("An animated cover didn't load: {error}");
                None
            }
        }
    }

    async fn download(
        &self,
        query: &AnimatedCoverQuery,
        shape: AnimatedCoverShape,
        country: &str,
        known: &mut HashMap<String, Found>,
        file: &Path,
    ) -> Result<bool, Failure> {
        let found = self.look_up(query, country, known).await?;
        let playlist = match shape {
            AnimatedCoverShape::Square => found.square,
            AnimatedCoverShape::Tall => found.tall,
        };
        let Some(playlist) = playlist.and_then(|url| Url::parse(&url).ok()) else {
            return Ok(false);
        };
        let Some(version) = matching::version(&self.text(&playlist).await?, &playlist) else {
            return Ok(false);
        };
        let Some(video) = matching::file(&self.text(&version).await?, &version) else {
            return Ok(false);
        };
        write(file, &self.data(&video).await?)?;
        delete_oldest(&self.folder, MAX_BYTES);
        Ok(true)
    }

    async fn look_up(
        &self,
        query: &AnimatedCoverQuery,
        country: &str,
        known: &mut HashMap<String, Found>,
    ) -> Result<Found, Failure> {
        let album = album_key(query);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |time| time.as_secs());
        if let Some(found) = known.get(&album).filter(|found| found.holds(now)) {
            return Ok(found.clone());
        }
        let mut found = Found {
            date: now,
            ..Found::default()
        };
        // The album search misses some albums that the search for one of
        // their songs finds.
        'search: for (name, kind) in [(&query.album, "album"), (&query.title, "song")] {
            let Some(name) = name else { continue };
            let term = format!("{} {name}", query.artist);
            let search = Url::parse_with_params(
                "https://itunes.apple.com/search",
                [
                    ("term", term.as_str()),
                    ("entity", kind),
                    ("limit", "10"),
                    ("country", country),
                ],
            )?;
            let pages = matching::album_pages(&self.data(&search).await?, query);
            for page in pages.iter().take(MAX_PAGES) {
                let page = self.text(page).await?;
                let video = |shape| matching::video(&page, shape).map(String::from);
                found.square = video(AnimatedCoverShape::Square);
                found.tall = video(AnimatedCoverShape::Tall);
                if found.square.is_some() || found.tall.is_some() {
                    break 'search;
                }
            }
        }
        known.insert(album, found.clone());
        write(&self.folder.join(LIST), &serde_json::to_vec(known)?)?;
        Ok(found)
    }

    async fn text(&self, url: &Url) -> Result<String, Failure> {
        Ok(String::from_utf8_lossy(&self.data(url).await?).into_owned())
    }

    async fn data(&self, url: &Url) -> Result<Vec<u8>, Failure> {
        let request = self.http.get(url.clone()).timeout(TIMEOUT);
        let mut answer = request.send().await?.error_for_status()?;
        let mut data = Vec::new();
        while let Some(chunk) = answer.chunk().await? {
            data.extend_from_slice(&chunk);
            if data.len() > MAX_DOWNLOAD {
                return Err("it's too large".into());
            }
        }
        Ok(data)
    }
}

/// Whether it's there. Counts as using it: the least recently used covers are
/// deleted first.
fn is_saved(file: &Path) -> bool {
    let file = fs::File::options().append(true).open(file);
    file.is_ok_and(|file| file.set_modified(SystemTime::now()).is_ok())
}

/// In one step, so a half-written file is never read.
fn write(file: &Path, data: &[u8]) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let part = file.with_extension("part");
    fs::write(&part, data)?;
    fs::rename(part, file)
}

/// Keeps the most recently used videos that fit in `limit` bytes.
fn delete_oldest(folder: &Path, limit: u64) {
    let Ok(files) = fs::read_dir(folder) else {
        return;
    };
    let mut videos: Vec<_> = files
        .flatten()
        .map(|file| file.path())
        .filter(|path| path.extension().is_some_and(|kind| kind == "mp4"))
        .filter_map(|path| {
            let about = path.metadata().ok()?;
            Some((about.modified().ok()?, about.len(), path))
        })
        .collect();
    videos.sort_by_key(|(used, ..)| std::cmp::Reverse(*used));
    let mut total = 0;
    for (_, size, path) in videos {
        total += size;
        if total > limit {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(album: Option<&str>, title: &str) -> AnimatedCoverQuery {
        AnimatedCoverQuery {
            artist: "A".into(),
            album: album.map(Into::into),
            title: Some(title.into()),
        }
    }

    #[test]
    fn an_album_s_songs_share_a_cover() {
        let square = |album, title| key(&query(album, title), AnimatedCoverShape::Square);
        assert_eq!(square(Some("X"), "1"), square(Some("X (Deluxe)"), "2"));
        assert_ne!(square(None, "1"), square(None, "2"));
    }

    #[test]
    fn only_a_miss_is_looked_up_again() {
        let later = MISS_LIFETIME.as_secs() + 1;
        assert!(Found::default().holds(later - 2) && !Found::default().holds(later));
        let found = Found {
            tall: Some(String::new()),
            ..Found::default()
        };
        assert!(found.holds(later));
    }

    #[test]
    fn the_least_recently_used_covers_go_first() {
        let folder = std::env::temp_dir().join(format!("woof-covers-{}", std::process::id()));
        for (name, age) in [("old", 30), ("new", 10), ("middle", 20)] {
            let path = folder.join(format!("{name}.mp4"));
            write(&path, &[0; 10]).unwrap();
            let used = SystemTime::now() - Duration::from_secs(age);
            let file = fs::File::options().append(true).open(&path).unwrap();
            file.set_modified(used).unwrap();
        }
        delete_oldest(&folder, 20);
        let is_kept = |name: &str| folder.join(name).exists();
        let kept = ["new.mp4", "middle.mp4", "old.mp4"].map(is_kept);
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(kept, [true, true, false]);
    }
}
