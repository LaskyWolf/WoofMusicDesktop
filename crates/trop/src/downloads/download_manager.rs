//! Trop/Services/DownloadManager.swift: saves songs for offline play.
//!
//! Desktop differences: the stream is saved as it comes (`.m4a` for AAC,
//! `.webm` for Opus) over plain HTTP, without ffmpeg. mpv plays both, so
//! there is no transcode, no embedded cover and no AVFoundation check.

use std::collections::{HashMap, HashSet};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use futures_util::StreamExt;
use swiftytube::networking::http_client::Session;
use tokio::sync::Semaphore;

use super::download_covers::{self, DownloadCovers, LocalSong};
use super::song_files;
use crate::data::database_service::DatabaseService;
use crate::data::entities::downloaded_track_entity::DownloadedTrackEntity;
use crate::data::entities::song_entity::SongEntity;
use crate::network::models::yt_item::SongItem;

/// Real audio streams are well above this; error and HTML bodies are not.
const MINIMUM_AUDIO_BYTES: u64 = 8_192;
const MAX_CONCURRENT_DOWNLOADS: usize = 3;
/// Bytes per request; YouTube serves pieces this size at full speed.
const PIECE: u64 = 1024 * 1024;
/// Pieces of one song on their way at the same time.
const AT_ONCE: usize = 3;
const PIECE_ATTEMPTS: u64 = 3;
const PIECE_TIMEOUT: Duration = Duration::from_secs(30);

/// Swift `DownloadState` without `notStarted` (no entry) and `completed`
/// (the entry leaves; the song is in `tracks()`).
#[derive(Clone, Debug, PartialEq)]
pub enum DownloadState {
    /// 0...1.
    Downloading(f64),
    /// Why, in words for the user.
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActiveDownload {
    pub song: SongItem,
    pub state: DownloadState,
}

/// The stream `download` saves, from SwiftyTube's `PlaybackResult`.
#[derive(Clone, Debug, Default)]
pub struct Resolved {
    pub url: String,
    pub mime_type: String,
    /// Seconds.
    pub duration: Option<i64>,
}

pub struct DownloadManager {
    db: Arc<DatabaseService>,
    dir: PathBuf,
    pub covers: DownloadCovers,
    http: reqwest::Client,
    slots: Semaphore,
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    downloads: HashMap<String, ActiveDownload>,
    /// The current run of each download. `cancel` drops the entry, so a run
    /// whose token is gone or replaced stops at its next check.
    tokens: HashMap<String, u64>,
    next_token: u64,
    /// The songs of the current download run, finished ones included.
    batch: HashSet<String>,
    /// The songs of `batch` that were saved.
    batch_done: HashSet<String>,
}

impl Inner {
    /// A download started with nothing running begins a new run.
    fn join_batch<'a>(&mut self, ids: impl IntoIterator<Item = &'a String>) {
        let running = self
            .downloads
            .values()
            .any(|d| matches!(d.state, DownloadState::Downloading(_)));
        if !running {
            self.batch.clear();
            self.batch_done.clear();
        }
        self.batch.extend(ids.into_iter().cloned());
    }
}

/// Swift `DownloadManager.BatchProgress`: how a run of several songs is going.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BatchProgress {
    pub total: usize,
    pub completed: usize,
    pub failed: usize,
    /// 0...1, counting the progress of the songs still downloading.
    pub fraction: f64,
    /// Why the first failed song failed.
    pub failure_reason: Option<String>,
}

impl BatchProgress {
    pub fn is_done(&self) -> bool {
        self.completed + self.failed == self.total
    }
}

/// Below this a song's own row shows enough.
const MINIMUM_BATCH_SIZE: usize = 2;

/// Why a run stopped early.
enum Stop {
    Cancelled,
    Failed(String),
}

impl From<std::io::Error> for Stop {
    fn from(error: std::io::Error) -> Self {
        log::error!("Download file error: {error}");
        Stop::Failed("Could not save the file. Check the disk has space.".to_owned())
    }
}

impl From<reqwest::Error> for Stop {
    fn from(error: reqwest::Error) -> Self {
        log::error!("Download request failed: {error}");
        Stop::Failed(if error.is_connect() {
            "No internet connection.".to_owned()
        } else if error.is_timeout() {
            "The download timed out.".to_owned()
        } else {
            "Download failed. Try again.".to_owned()
        })
    }
}

impl DownloadManager {
    /// `dir` is the Downloads folder (`default_dir()` for the original profile).
    pub fn new(db: Arc<DatabaseService>, dir: PathBuf) -> Self {
        Self {
            db,
            covers: DownloadCovers::new(&dir),
            dir,
            http: Session::client(),
            slots: Semaphore::new(MAX_CONCURRENT_DOWNLOADS),
            inner: Mutex::default(),
        }
    }

    /// Swift `ProfileStorage.downloadsDirectory`: `Downloads` next to the database.
    pub fn default_dir() -> Option<PathBuf> {
        Some(DatabaseService::default_path()?.parent()?.join("Downloads"))
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // MARK: - Paths

    /// `Artist - Title [videoId].ext`, as Swift's `displayDestinationURL`.
    pub fn file_name(title: &str, artist: &str, video_id: &str, extension: &str) -> String {
        let raw = match (title.is_empty(), artist.is_empty()) {
            (true, _) => video_id.to_owned(),
            (false, true) => title.to_owned(),
            (false, false) => format!("{artist} - {title}"),
        };
        format!(
            "{} [{video_id}].{extension}",
            Self::sanitize_file_name(&raw)
        )
    }

    /// Strips characters illegal on filesystems, trims whitespace and dots
    /// and caps the length well under the 255-byte name limit.
    pub fn sanitize_file_name(name: &str) -> String {
        let mut stem: String = name
            .chars()
            .map(|c| {
                if "/:\\?%*|\"<>".contains(c) || c.is_control() {
                    '-'
                } else {
                    c
                }
            })
            .collect();
        stem = stem.trim().to_owned();
        while stem.len() > 150 {
            stem.pop();
        }
        let stem = stem.trim_matches(|c: char| c.is_whitespace() || c == '.');
        if stem.is_empty() {
            "Untitled".to_owned()
        } else {
            stem.to_owned()
        }
    }

    /// File extension for a stream's MIME type: `audio/mp4` is AAC, `audio/webm` Opus.
    pub fn extension(mime_type: &str) -> &'static str {
        if mime_type.contains("webm") {
            "webm"
        } else {
            "m4a"
        }
    }

    /// A stored `local_path`: a name in the Downloads folder, or an absolute
    /// path from an older build. Falls back to the same name in the folder.
    fn resolved_path(&self, stored: &str) -> Option<PathBuf> {
        let path = Path::new(stored);
        let path = if path.is_absolute() {
            path.to_owned()
        } else {
            self.dir.join(path)
        };
        if path.is_file() {
            return Some(path);
        }
        let by_name = self.dir.join(Path::new(stored).file_name()?);
        by_name.is_file().then_some(by_name)
    }

    /// The saved file of `video_id`, when it is on disk. Blocks on the database.
    pub fn local_path(&self, video_id: &str) -> Option<PathBuf> {
        let track = self
            .db
            .fetch_one::<DownloadedTrackEntity>(video_id)
            .ok()??;
        self.resolved_path(&track.local_path)
    }

    // MARK: - Queries

    /// Saved songs, newest first. Rows whose file is gone are dropped
    /// (Swift `reload`). Blocks on the database.
    // ponytail: files without a row are not adopted back (Swift's orphans);
    // add the folder scan if files get copied in by hand.
    pub fn tracks(&self) -> rusqlite::Result<Vec<DownloadedTrackEntity>> {
        let (kept, missing): (Vec<_>, Vec<_>) = self
            .db
            .fetch_all_sql::<DownloadedTrackEntity>(
                "SELECT * FROM downloaded_track ORDER BY downloaded_at DESC",
                [],
            )?
            .into_iter()
            .partition(|track| self.resolved_path(&track.local_path).is_some());
        for track in &missing {
            self.db.delete(track)?;
            self.covers.remove(&track.id);
        }
        self.covers.load(&kept);
        Ok(kept)
    }

    /// True while songs download or wait to.
    pub fn is_downloading(&self) -> bool {
        let running = |d: &ActiveDownload| matches!(d.state, DownloadState::Downloading(_));
        self.inner().downloads.values().any(running)
    }

    /// Downloads running, queued or failed, furthest along first.
    pub fn downloads(&self) -> Vec<ActiveDownload> {
        let mut downloads: Vec<_> = self.inner().downloads.values().cloned().collect();
        let progress = |d: &ActiveDownload| match d.state {
            DownloadState::Downloading(p) => p,
            DownloadState::Failed(_) => -1.0,
        };
        downloads.sort_by(|a, b| {
            progress(b)
                .total_cmp(&progress(a))
                .then_with(|| a.song.title.cmp(&b.song.title))
        });
        downloads
    }

    // MARK: - Batch

    /// Swift `download(songs:)`, first half: a whole page's songs count in the
    /// same run. The caller then starts `download` for each song.
    pub fn join_batch(&self, ids: &[String]) {
        self.inner().join_batch(ids);
    }

    /// `None` when no run of several songs is on, or its result was closed.
    pub fn batch_progress(&self) -> Option<BatchProgress> {
        let inner = self.inner();
        let mut batch = BatchProgress::default();
        let mut downloading = 0.0;
        for id in &inner.batch {
            match inner.downloads.get(id).map(|d| &d.state) {
                Some(DownloadState::Downloading(progress)) => {
                    batch.total += 1;
                    downloading += progress;
                }
                Some(DownloadState::Failed(reason)) => {
                    batch.total += 1;
                    batch.failed += 1;
                    batch.failure_reason.get_or_insert_with(|| reason.clone());
                }
                None if inner.batch_done.contains(id) => {
                    batch.total += 1;
                    batch.completed += 1;
                }
                None => {}
            }
        }
        if batch.total < MINIMUM_BATCH_SIZE {
            return None;
        }
        batch.fraction =
            ((batch.completed + batch.failed) as f64 + downloading) / batch.total as f64;
        Some(batch)
    }

    pub fn clear_finished_batch(&self) {
        let mut inner = self.inner();
        inner.batch.clear();
        inner.batch_done.clear();
    }

    // MARK: - Download

    /// Saves `song`. `resolve` gives the stream to save.
    /// `Ok(true)` once saved, `Ok(false)` when cancelled or already running.
    pub async fn download<F>(&self, song: SongItem, resolve: F) -> Result<bool, String>
    where
        F: Future<Output = Result<Resolved, String>>,
    {
        let video_id = song.video_id.clone();
        if LocalSong::is_local(&video_id) {
            return Ok(false);
        }
        let Some(token) = self.start_run(&song) else {
            return Ok(false);
        };
        // Queued downloads stay at 0 until a slot frees up.
        let result = match self.slots.acquire().await {
            Ok(_slot) => self.run(&song, token, resolve).await,
            Err(_) => Err(Stop::Cancelled),
        };
        self.finish_run(video_id, token, result)
    }

    /// Marks `song` as downloading and returns its run's token, or `None`
    /// when it is already downloading.
    fn start_run(&self, song: &SongItem) -> Option<u64> {
        let video_id = &song.video_id;
        let mut inner = self.inner();
        if let Some(ActiveDownload {
            state: DownloadState::Downloading(_),
            ..
        }) = inner.downloads.get(video_id)
        {
            return None;
        }
        if !inner.batch.contains(video_id) {
            inner.join_batch([video_id]);
        }
        inner.next_token += 1;
        let token = inner.next_token;
        inner.tokens.insert(video_id.clone(), token);
        inner.downloads.insert(
            video_id.clone(),
            ActiveDownload {
                song: song.clone(),
                state: DownloadState::Downloading(0.0),
            },
        );
        Some(token)
    }

    /// Records how run `token` of `video_id` ended.
    fn finish_run(
        &self,
        video_id: String,
        token: u64,
        result: Result<(), Stop>,
    ) -> Result<bool, String> {
        let mut inner = self.inner();
        // A newer run for this id owns the state.
        if inner.tokens.get(&video_id) != Some(&token) {
            return Ok(false);
        }
        match result {
            Ok(()) => {
                inner.tokens.remove(&video_id);
                inner.downloads.remove(&video_id);
                if inner.batch.contains(&video_id) {
                    inner.batch_done.insert(video_id);
                }
                Ok(true)
            }
            Err(Stop::Cancelled) => Ok(false),
            Err(Stop::Failed(reason)) => {
                inner.tokens.remove(&video_id);
                if let Some(download) = inner.downloads.get_mut(&video_id) {
                    download.state = DownloadState::Failed(reason.clone());
                }
                Err(reason)
            }
        }
    }

    async fn run<F>(&self, song: &SongItem, token: u64, resolve: F) -> Result<(), Stop>
    where
        F: Future<Output = Result<Resolved, String>>,
    {
        let video_id = &song.video_id;
        if !self.is_current(video_id, token) {
            return Err(Stop::Cancelled);
        }
        if self.local_path(video_id).is_some() {
            return Ok(());
        }
        self.set_progress(video_id, token, 0.05);
        let resolved = resolve.await.map_err(|error| {
            log::error!("Download resolve failed for {video_id}: {error}");
            Stop::Failed("This song has no stream to save. Try again later.".to_owned())
        })?;
        std::fs::create_dir_all(&self.dir)?;
        let artist = song
            .artists
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let name = Self::file_name(
            &song.title,
            &artist,
            video_id,
            Self::extension(&resolved.mime_type),
        );
        // One file per run: a cancelled run removes its own file, not a retry's.
        let part = self.dir.join(format!(".{video_id}.{token}.part"));
        let fetched = self.fetch(&resolved.url, &part, video_id, token).await;
        // Deleted while saving: stop before the file gets its name.
        let fetched = fetched.and_then(|()| {
            if self.is_current(video_id, token) {
                Ok(std::fs::rename(&part, self.dir.join(&name))?)
            } else {
                Err(Stop::Cancelled)
            }
        });
        if fetched.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        fetched?;
        let track = DownloadedTrackEntity {
            id: video_id.clone(),
            title: song.title.clone(),
            artist,
            // Home's song cards come without a length.
            duration: match song.duration {
                0 => resolved.duration.unwrap_or_default(),
                known => known,
            },
            thumbnail_url: song.thumbnail_url.clone(),
            local_path: name,
            downloaded_at: SystemTime::now(),
        };
        self.db.insert_or_replace(&track).map_err(|error| {
            log::error!("Failed to persist download {video_id}: {error}");
            Stop::Failed("Could not record the download.".to_owned())
        })?;
        Ok(())
    }

    /// Saves `url` to `part` in pieces of `PIECE` bytes, `AT_ONCE` at a time:
    /// YouTube slows a long request down to playback speed, not a short one.
    async fn fetch(&self, url: &str, part: &Path, video_id: &str, token: u64) -> Result<(), Stop> {
        let mut file = std::fs::File::create(part)?;
        let mut written = 0_u64;
        let mut first = self.request_range(url, 0, PIECE).send().await?;
        first = first.error_for_status()?;
        // A server without ranges answers 200 with the whole file.
        let ranged = first.status() == reqwest::StatusCode::PARTIAL_CONTENT;
        let total = if ranged {
            content_range_total(&first)
        } else {
            first.content_length()
        };
        while let Some(chunk) = first.chunk().await? {
            written += self.write_chunk(&mut file, &chunk, video_id, token)?;
            self.set_progress(video_id, token, progress(written, total));
        }
        if let Some(total) = total.filter(|total| ranged && *total > PIECE) {
            // The rest starts at `PIECE`: a short first piece would leave a gap.
            check_piece(written, PIECE)?;
            let starts = (PIECE..total).step_by(PIECE as usize);
            let mut pieces = futures_util::stream::iter(starts)
                .map(|start| self.piece(url, start, (start + PIECE).min(total)))
                .buffer_unordered(AT_ONCE);
            while let Some(piece) = pieces.next().await {
                let (start, bytes) = piece?;
                file.seek(SeekFrom::Start(start))?;
                written += self.write_chunk(&mut file, &bytes, video_id, token)?;
                self.set_progress(video_id, token, progress(written, Some(total)));
            }
        }
        file.flush()?;
        check_complete(video_id, written, total)
    }

    /// The bytes of `url` from `start` up to `end`, asked for up to three times.
    async fn piece(&self, url: &str, start: u64, end: u64) -> Result<(u64, Vec<u8>), Stop> {
        let mut attempt = 1;
        loop {
            match self.try_piece(url, start, end).await {
                Ok(bytes) => return Ok((start, bytes)),
                Err(stop) if attempt == PIECE_ATTEMPTS => return Err(stop),
                Err(_) => tokio::time::sleep(Duration::from_secs(attempt)).await,
            }
            attempt += 1;
        }
    }

    async fn try_piece(&self, url: &str, start: u64, end: u64) -> Result<Vec<u8>, Stop> {
        let request = self.request_range(url, start, end).timeout(PIECE_TIMEOUT);
        let response = request.send().await?.error_for_status()?;
        // 200 would be the whole file, not this piece.
        if response.status() != reqwest::StatusCode::PARTIAL_CONTENT {
            check_piece(0, end - start)?;
        }
        let bytes = response.bytes().await?;
        check_piece(bytes.len() as u64, end - start)?;
        Ok(bytes.to_vec())
    }

    /// Asks for the bytes of `url` from `start` up to `end`.
    fn request_range(&self, url: &str, start: u64, end: u64) -> reqwest::RequestBuilder {
        self.http
            .get(url)
            .header(reqwest::header::USER_AGENT, "Mozilla/5.0")
            .header(reqwest::header::RANGE, format!("bytes={start}-{}", end - 1))
    }

    /// Writes `chunk` unless the run was cancelled; returns its length.
    fn write_chunk(
        &self,
        file: &mut std::fs::File,
        chunk: &[u8],
        video_id: &str,
        token: u64,
    ) -> Result<u64, Stop> {
        if !self.is_current(video_id, token) {
            return Err(Stop::Cancelled);
        }
        file.write_all(chunk)?;
        Ok(chunk.len() as u64)
    }

    fn is_current(&self, video_id: &str, token: u64) -> bool {
        self.inner().tokens.get(video_id) == Some(&token)
    }

    fn set_progress(&self, video_id: &str, token: u64, fraction: f64) {
        let mut inner = self.inner();
        if inner.tokens.get(video_id) != Some(&token) {
            return;
        }
        if let Some(download) = inner.downloads.get_mut(video_id) {
            download.state = DownloadState::Downloading(fraction.clamp(0.0, 0.99));
        }
    }

    // MARK: - Cancel & delete

    /// Stops a running or queued download, or clears a failed one.
    pub fn cancel(&self, video_id: &str) {
        let mut inner = self.inner();
        inner.tokens.remove(video_id);
        inner.downloads.remove(video_id);
        inner.batch_done.remove(video_id);
    }

    /// Cancels `video_id` and removes its file and row. Blocks on the database.
    pub fn delete(&self, video_id: &str) -> rusqlite::Result<()> {
        self.cancel(video_id);
        if let Some(track) = self.db.fetch_one::<DownloadedTrackEntity>(video_id)? {
            if let Some(path) = self.resolved_path(&track.local_path) {
                let _ = std::fs::remove_file(path);
            }
            self.db.delete(&track)?;
        }
        self.covers.remove(video_id);
        if LocalSong::is_local(video_id) {
            self.forget_local_songs(video_id)?;
        }
        Ok(())
    }

    // MARK: - Songs from the user's files

    /// Copies an audio file into Downloads as a song of its own. The user's
    /// file stays where it is (Swift moves the copy iOS made). Blocks.
    pub fn add(&self, file: &Path) -> Result<(), AddError> {
        // Opening something else, like a pipe, could wait forever.
        if !file.is_file() {
            return Err(AddError::NotPlayable);
        }
        let details = song_files::details(file).ok_or(AddError::NotPlayable)?;
        let id = format!("{}{:032X}", LocalSong::PREFIX, fastrand::u128(..));
        let names = [details.artist.as_str(), details.title.as_str()];
        let names = names.into_iter().filter(|name| !name.is_empty());
        let stem = Self::sanitize_file_name(&names.collect::<Vec<_>>().join(" - "));
        let extension = file.extension().unwrap_or_default().to_string_lossy();
        let name = format!("{stem} [{id}].{}", extension.to_lowercase());

        std::fs::create_dir_all(&self.dir)?;
        let part = self.dir.join(format!(".{id}.part"));
        let destination = self.dir.join(&name);
        let added = || -> Result<(), AddError> {
            std::fs::copy(file, &part)?;
            std::fs::rename(&part, &destination)?;
            let picture = song_files::picture(&destination, &self.dir.join(format!(".{id}.cover")));
            let picture = picture.and_then(|png| image::load_from_memory(&png).ok());
            let has_cover = picture.is_some_and(|picture| {
                self.covers
                    .save(&id, &picture.into_rgba8())
                    .inspect_err(|error| log::error!("Could not save a file's cover: {error}"))
                    .is_ok()
            });
            // The id finds the saved cover (see `DownloadCovers`).
            let thumbnail_url = has_cover.then(|| id.clone());
            let now = SystemTime::now();
            // Saved first, so playlists, likes and history know its details.
            self.db.insert_or_replace(&SongEntity {
                id: id.clone(),
                title: details.title.clone(),
                artist_name: Some(details.artist.clone()).filter(|artist| !artist.is_empty()),
                album_name: details.album.clone(),
                duration: details.duration,
                thumbnail_url: thumbnail_url.clone(),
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
            })?;
            self.db.insert_or_replace(&DownloadedTrackEntity {
                id: id.clone(),
                title: details.title.clone(),
                artist: details.artist.clone(),
                duration: details.duration,
                thumbnail_url,
                local_path: name.clone(),
                downloaded_at: now,
            })?;
            Ok(())
        };
        added().inspect_err(|_| {
            let _ = std::fs::remove_file(&part);
            let _ = std::fs::remove_file(&destination);
            self.covers.remove(&id);
        })
    }

    /// A deleted song from the user's files can't be downloaded again, so
    /// playlists, likes and My Top 100 drop it. `ids` is a SQL LIKE pattern.
    fn forget_local_songs(&self, ids: &str) -> rusqlite::Result<()> {
        self.db.write(|conn| {
            conn.execute("DELETE FROM playlist_song_map WHERE song_id LIKE ?", [ids])?;
            conn.execute(
                "UPDATE song SET liked = 0, total_play_time = 0 WHERE id LIKE ?",
                [ids],
            )?;
            Ok(())
        })
    }

    /// Saves the covers that downloads don't have yet (Swift
    /// `DownloadCovers.load`).
    pub async fn fill_covers(&self) {
        let _one = self.covers.filling.lock().await;
        let Ok(tracks) = self.tracks() else {
            return;
        };
        for track in self.covers.missing(tracks) {
            let Some(picture) = download_covers::remote_image(&self.http, &track).await else {
                self.covers.not_found(&track.id);
                continue;
            };
            if let Err(error) = self.covers.save(&track.id, &picture) {
                log::error!("Could not save a cover: {error}");
                return;
            }
            // Deleted while its cover was loading.
            if self.local_path(&track.id).is_none() {
                self.covers.remove(&track.id);
            }
        }
        // The new covers are used from now on.
        let _ = self.tracks();
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AddError {
    #[error("mpv can't play this file")]
    NotPlayable,
    #[error(transparent)]
    File(#[from] std::io::Error),
    #[error(transparent)]
    Database(#[from] rusqlite::Error),
}

impl DownloadManager {
    /// Swift `deleteAll`: cancels every download and removes every saved file
    /// and row. Blocks on the database.
    pub fn delete_all(&self) -> rusqlite::Result<()> {
        {
            let mut inner = self.inner();
            inner.tokens.clear();
            inner.downloads.clear();
            inner.batch.clear();
            inner.batch_done.clear();
        }
        for track in self.db.fetch_all::<DownloadedTrackEntity>()? {
            if let Some(path) = self.resolved_path(&track.local_path) {
                let _ = std::fs::remove_file(path);
            }
            self.db.delete(&track)?;
        }
        self.covers.remove_all();
        self.forget_local_songs(&format!("{}%", LocalSong::PREFIX))
    }

    /// Swift `totalStorageBytes`: the size of the saved files. Blocks on the database.
    pub fn total_storage_bytes(&self) -> u64 {
        self.db
            .fetch_all::<DownloadedTrackEntity>()
            .unwrap_or_default()
            .iter()
            .filter_map(|track| self.resolved_path(&track.local_path))
            .filter_map(|path| std::fs::metadata(path).ok())
            .map(|meta| meta.len())
            .sum()
    }
}

/// The full size in a `Content-Range: bytes 0-99/1234` header.
/// A dropped connection can end the body early without an error.
fn check_piece(got: u64, expected: u64) -> Result<(), Stop> {
    if got == expected {
        return Ok(());
    }
    log::warn!("A download piece has {got} of {expected} bytes");
    Err(Stop::Failed(
        "The download stopped early. Try again.".to_owned(),
    ))
}

fn check_complete(video_id: &str, written: u64, total: Option<u64>) -> Result<(), Stop> {
    if total.is_some_and(|total| total != written) || written < MINIMUM_AUDIO_BYTES {
        log::error!("Download of {video_id} cut short: {written} of {total:?} bytes");
        return Err(Stop::Failed(
            "The download stopped early. Try again.".to_owned(),
        ));
    }
    Ok(())
}

fn content_range_total(response: &reqwest::Response) -> Option<u64> {
    let header = response.headers().get(reqwest::header::CONTENT_RANGE)?;
    header.to_str().ok()?.rsplit_once('/')?.1.parse().ok()
}

/// 0.05...0.98 by bytes when the size is known. Otherwise an asymptotic
/// curve (Swift's), so the bar still moves.
fn progress(written: u64, total: Option<u64>) -> f64 {
    match total {
        Some(total) if total > 0 => 0.05 + 0.93 * written as f64 / total as f64,
        _ => 0.05 + 0.80 * (1.0 - (-(written as f64) / 5_000_000.0).exp()),
    }
}
