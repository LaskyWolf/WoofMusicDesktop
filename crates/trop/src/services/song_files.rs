//! Trop/Services/SongFiles.swift: reads audio files the user adds to Downloads.
//!
//! Desktop difference: mpv reads them instead of FFprobe and FFmpeg. It's what
//! plays them, so a file it can't play (copy protection included) is refused.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use libmpv2::Mpv;
use libmpv2::events::Event;

#[derive(Clone, Debug, PartialEq)]
pub struct Details {
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    /// Seconds.
    pub duration: i64,
}

/// What the file picker offers.
pub const EXTENSIONS: &[&str] = &[
    "mp3", "m4a", "aac", "flac", "wav", "aif", "aiff", "caf", "opus", "ogg", "oga", "mka", "weba",
    "webm",
];

/// A file on a slow disk gets this long to open.
const TIMEOUT: Duration = Duration::from_secs(10);
/// Swift's limit on a file's length.
const MAX_SECONDS: f64 = 1_000_000.0;

/// `None` when mpv can't play the file. Blocks until mpv has opened it.
pub fn details(file: &Path) -> Option<Details> {
    let mpv = open(file, &[("vid", "no"), ("ao", "null"), ("pause", "yes")])?;
    // Starts only once the sound can be decoded.
    if !wait(&mpv, |event| matches!(event, Event::PlaybackRestart)) {
        return None;
    }
    // mpv's names don't care about capitals, and include the tags on the audio.
    let tag = |name: &str| {
        let text = mpv
            .get_property::<String>(&format!("metadata/by-key/{name}"))
            .ok()?;
        Some(text.trim().to_owned()).filter(|text| !text.is_empty())
    };
    let seconds = mpv.get_property::<f64>("duration").unwrap_or(0.0);
    Some(Details {
        title: match tag("title") {
            Some(title) => title,
            None => file.file_stem()?.to_string_lossy().into_owned(),
        },
        artist: tag("artist")
            .or_else(|| tag("album_artist"))
            .unwrap_or_default(),
        album: tag("album"),
        duration: if seconds.is_finite() {
            seconds.clamp(0.0, MAX_SECONDS) as i64
        } else {
            0
        },
    })
}

/// The picture inside a file. mpv writes it into `folder`, which must be new
/// and is removed again. Blocks until mpv is done.
pub fn picture(file: &Path, folder: &Path) -> Option<Vec<u8>> {
    std::fs::create_dir_all(folder).ok()?;
    let read = || {
        let out = folder.to_str()?;
        let options = [
            ("vo", "image"),
            ("vo-image-format", "png"),
            ("vo-image-outdir", out),
            ("aid", "no"),
            ("frames", "1"),
            // mpv would show a still picture for 5 seconds first.
            ("image-display-duration", "0"),
        ];
        let mpv = open(file, &options)?;
        wait(&mpv, |event| matches!(event, Event::EndFile(_)));
        drop(mpv);
        let made = std::fs::read_dir(folder).ok()?.flatten().next()?;
        std::fs::read(made.path()).ok()
    };
    let picture = read();
    let _ = std::fs::remove_dir_all(folder);
    picture
}

/// mpv with `file` loading. It reads nothing but that file: no scripts, no
/// settings and no files next to it.
fn open(file: &Path, options: &[(&str, &str)]) -> Option<Mpv> {
    let file: PathBuf = std::path::absolute(file).ok()?;
    let path = file.to_str()?;
    let alone = [
        ("config", "no"),
        ("load-scripts", "no"),
        ("ytdl", "no"),
        ("autoload-files", "no"),
        ("access-references", "no"),
        ("load-unsafe-playlists", "no"),
        ("force-window", "no"),
        ("msg-level", "all=error"),
    ];
    let mpv = Mpv::with_initializer(|init| {
        for (name, value) in alone.iter().chain(options) {
            init.set_option(name, *value)?;
        }
        Ok(())
    })
    .inspect_err(|error| log::error!("Could not open mpv for a file: {error}"))
    .ok()?;
    mpv.command("loadfile", &[path]).ok()?;
    Some(mpv)
}

/// Waits for an event; false when the file ends, fails or takes too long first.
fn wait(mpv: &Mpv, is_done: impl Fn(&Event) -> bool) -> bool {
    let end = Instant::now() + TIMEOUT;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return false;
        }
        match mpv.wait_event(left.as_secs_f64()) {
            Some(Ok(event)) if is_done(&event) => return true,
            Some(Ok(Event::EndFile(_) | Event::Shutdown) | Err(_)) => return false,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::database::database_service::DatabaseService;
    use crate::database::entities::song_entity::SongEntity;
    use crate::services::download_covers::LocalSong;
    use crate::services::download_manager::DownloadManager;

    /// A WAV file with `seconds` of silence.
    fn silence(seconds: u32) -> Vec<u8> {
        const RATE: u32 = 8_000;
        let size = RATE * seconds;
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + size).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16_u32.to_le_bytes());
        // PCM, one channel, 8 bits.
        for value in [1_u16, 1] {
            wav.extend(value.to_le_bytes());
        }
        wav.extend(RATE.to_le_bytes());
        wav.extend(RATE.to_le_bytes());
        for value in [1_u16, 8] {
            wav.extend(value.to_le_bytes());
        }
        wav.extend(b"data");
        wav.extend(size.to_le_bytes());
        wav.resize(wav.len() + size as usize, 128);
        wav
    }

    #[test]
    fn a_file_without_tags_is_named_after_itself_and_a_text_is_refused() {
        let dir = std::env::temp_dir().join(format!("woof-files-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let song = dir.join("My Song.wav");
        std::fs::write(&song, silence(2)).unwrap();
        let expected = Details {
            title: "My Song".into(),
            artist: String::new(),
            album: None,
            duration: 2,
        };
        assert_eq!(details(&song), Some(expected));
        assert_eq!(picture(&song, &dir.join("picture")), None);
        assert!(!dir.join("picture").exists());

        let text = dir.join("notes.mp3");
        std::fs::write(&text, "Not a song at all.").unwrap();
        assert_eq!(details(&text), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_is_copied_in_and_forgotten_once_deleted() {
        let dir = std::env::temp_dir().join(format!("woof-add-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Mine.WAV");
        std::fs::write(&file, silence(1)).unwrap();
        let db = Arc::new(DatabaseService::open_in_memory());
        let downloads = DownloadManager::new(db.clone(), dir.join("Downloads"));
        downloads.add(&file).unwrap();
        assert!(file.exists(), "the user's file stays");

        let tracks = downloads.tracks().unwrap();
        let track = &tracks[0];
        assert!(LocalSong::is_local(&track.id));
        assert_eq!((tracks.len(), track.title.as_str()), (1, "Mine"));
        assert_eq!(track.local_path, format!("Mine [{}].wav", track.id));
        assert!(downloads.local_path(&track.id).is_some());

        let played = |db: &DatabaseService| {
            let song = db.fetch_one::<SongEntity>(track.id.as_str());
            let song = song.unwrap().unwrap();
            (song.liked, song.total_play_time)
        };
        db.write(|conn| conn.execute("UPDATE song SET liked = 1, total_play_time = 9", []))
            .unwrap();
        assert_eq!(played(&db), (true, 9));
        downloads.delete(&track.id).unwrap();
        assert_eq!(played(&db), (false, 0));
        assert!(downloads.tracks().unwrap().is_empty());

        let text = dir.join("notes.mp3");
        std::fs::write(&text, "Not a song at all.").unwrap();
        assert!(downloads.add(&text).is_err());
        let left = std::fs::read_dir(dir.join("Downloads")).unwrap().count();
        assert_eq!(left, 0, "nothing is left behind");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
