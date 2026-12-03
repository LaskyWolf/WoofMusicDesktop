//! Trop/Services/DownloadCovers.swift: the covers of downloaded songs, saved
//! beside them so they show offline.
//!
//! Desktop difference: the app finds a cover by its address, so `file_for`
//! turns an address into the saved file. A song from the user's files has no
//! address; its id stands in for one.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError, RwLock};

use image::RgbaImage;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use swiftytube::networking::artwork_urls::ArtworkURLs;

use crate::database::entities::downloaded_track_entity::DownloadedTrackEntity;
use crate::utilities::connectivity::Connectivity;
use crate::utilities::ui_image_color_extraction::center_cropped_square;

/// Sharp enough for a card.
const MAX_SIDE: u32 = 720;
/// Swift's 0.85.
const JPEG_QUALITY: u8 = 85;

pub struct DownloadCovers {
    folder: PathBuf,
    /// The saved covers, by `key` of their songs' addresses.
    files: RwLock<HashMap<String, PathBuf>>,
    /// Songs with no cover anywhere. They're tried again at the next launch.
    without_cover: Mutex<HashSet<String>>,
    /// One search for missing covers at a time.
    pub(super) filling: tokio::sync::Mutex<()>,
}

impl DownloadCovers {
    pub fn new(downloads: &Path) -> Self {
        Self {
            folder: downloads.join(".covers"),
            files: RwLock::default(),
            without_cover: Mutex::default(),
            filling: tokio::sync::Mutex::default(),
        }
    }

    /// The saved cover of the song a cover's address belongs to.
    pub fn file_for(&self, url: &str) -> Option<PathBuf> {
        let files = self.files.read().unwrap_or_else(PoisonError::into_inner);
        files.get(&key(url)).cloned()
    }

    /// Uses the covers saved for `songs`; `missing` tells the rest.
    pub(super) fn load(&self, songs: &[DownloadedTrackEntity]) {
        let mut files = HashMap::new();
        for song in songs {
            let file = self.file(&song.id);
            if !file.is_file() {
                continue;
            }
            if !LocalSong::is_local(&song.id) {
                files.insert(key(&ArtworkURLs::fallback(&song.id)), file.clone());
            }
            if let Some(url) = &song.thumbnail_url {
                files.insert(key(url), file);
            }
        }
        *self.files.write().unwrap_or_else(PoisonError::into_inner) = files;
    }

    pub(super) fn missing(&self, songs: Vec<DownloadedTrackEntity>) -> Vec<DownloadedTrackEntity> {
        let without = self.without_cover();
        songs
            .into_iter()
            .filter(|song| !without.contains(&song.id) && !self.file(&song.id).is_file())
            .collect()
    }

    /// No cover was found. Offline that says nothing.
    pub(super) fn not_found(&self, id: &str) {
        if !Connectivity::is_offline() {
            self.without_cover().insert(id.to_owned());
        }
    }

    /// Saves a song's cover: a square of at most `MAX_SIDE`.
    pub(super) fn save(&self, id: &str, picture: &RgbaImage) -> image::ImageResult<()> {
        // A video's picture is wide, and can have black bars.
        let (x, y, side, _) = center_cropped_square(picture.width(), picture.height(), picture);
        let mut square = image::imageops::crop_imm(picture, x, y, side, side).to_image();
        if side > MAX_SIDE {
            square = image::imageops::resize(&square, MAX_SIDE, MAX_SIDE, FilterType::Triangle);
        }
        // JPEG has no see-through parts.
        let square = image::DynamicImage::from(square).into_rgb8();
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, JPEG_QUALITY).encode_image(&square)?;
        std::fs::create_dir_all(&self.folder)?;
        // Renamed once whole, so a half-written file never shows.
        let part = self.folder.join(format!("{id}.part"));
        std::fs::write(&part, jpeg)?;
        Ok(std::fs::rename(part, self.file(id))?)
    }

    pub(super) fn remove(&self, id: &str) {
        self.without_cover().remove(id);
        let _ = std::fs::remove_file(self.file(id));
    }

    pub(super) fn remove_all(&self) {
        self.without_cover().clear();
        let mut files = self.files.write().unwrap_or_else(PoisonError::into_inner);
        files.clear();
        let _ = std::fs::remove_dir_all(&self.folder);
    }

    fn without_cover(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.without_cover
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn file(&self, id: &str) -> PathBuf {
        self.folder.join(format!("{id}.jpg"))
    }
}

/// The same for every size of a picture.
fn key(url: &str) -> String {
    ArtworkURLs::sd_variant(Some(url))
        .or_else(|| ArtworkURLs::artwork(Some(url), ArtworkURLs::HEADER_PX))
        .unwrap_or_default()
}

/// The best cover that loads. A song's own address can be dead, and YouTube
/// doesn't make every size for every video.
pub(super) async fn remote_image(
    http: &reqwest::Client,
    song: &DownloadedTrackEntity,
) -> Option<RgbaImage> {
    for url in remote_urls(&song.id, song.thumbnail_url.as_deref()) {
        if Connectivity::is_offline() {
            return None;
        }
        let get = async {
            http.get(url)
                .send()
                .await?
                .error_for_status()?
                .bytes()
                .await
        };
        if let Ok(bytes) = get.await
            && let Some(image) = decode(bytes.to_vec()).await
        {
            return Some(image);
        }
    }
    None
}

pub(super) async fn decode(bytes: Vec<u8>) -> Option<RgbaImage> {
    tokio::task::spawn_blocking(move || image::load_from_memory(&bytes).ok())
        .await
        .ok()?
        .map(image::DynamicImage::into_rgba8)
}

/// Where a cover can come from, best first.
fn remote_urls(video_id: &str, thumbnail_url: Option<&str>) -> Vec<String> {
    if LocalSong::is_local(video_id) {
        return Vec::new();
    }
    let upgraded = ArtworkURLs::high_res(thumbnail_url);
    let mut seen = HashSet::new();
    [
        ArtworkURLs::max_res_variant(upgraded.as_deref()),
        ArtworkURLs::sd_variant(upgraded.as_deref()),
        upgraded,
        thumbnail_url.map(str::to_owned),
        Some(ArtworkURLs::fallback(video_id)),
    ]
    .into_iter()
    .flatten()
    .filter(|url| !url.is_empty() && seen.insert(url.clone()))
    .collect()
}

/// Songs added from this computer's files. YouTube doesn't know them, so their
/// id must never be sent to it.
pub struct LocalSong;

impl LocalSong {
    pub const PREFIX: &'static str = "local-";
    pub const NOT_ON_YOUTUBE: &'static str =
        "This song was added from your files, so it isn't on YouTube Music.";

    pub fn is_local(video_id: &str) -> bool {
        video_id.starts_with(Self::PREFIX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_size_of_a_cover_finds_its_saved_file() {
        let small = "https://lh3.googleusercontent.com/abc=w60-h60-l90-rj";
        let large = "https://lh3.googleusercontent.com/abc=w544-h544-l90-rj";
        assert_eq!(key(small), key(large));
        let video = "https://i.ytimg.com/vi/xyz/hqdefault.jpg?sqp=1";
        assert_eq!(key(video), key(&ArtworkURLs::fallback("xyz")));
        assert_ne!(key("local-1"), key("local-2"));
    }

    #[test]
    fn a_cover_is_square_and_gone_with_its_song() {
        let dir = std::env::temp_dir().join(format!("woof-covers-{}", std::process::id()));
        let covers = DownloadCovers::new(&dir);
        let wide = RgbaImage::from_pixel(1600, 900, image::Rgba([200, 80, 40, 255]));
        covers.save("song", &wide).unwrap();
        let track = DownloadedTrackEntity {
            id: "song".into(),
            title: "Song".into(),
            artist: String::new(),
            duration: 1,
            thumbnail_url: Some("https://lh3.googleusercontent.com/abc=w60-h60".into()),
            local_path: "song.m4a".into(),
            downloaded_at: std::time::SystemTime::now(),
        };
        covers.load(std::slice::from_ref(&track));
        let file = covers
            .file_for("https://lh3.googleusercontent.com/abc=w360-h360")
            .unwrap();
        assert_eq!(image::image_dimensions(file).unwrap(), (720, 720));
        assert!(covers.missing(vec![track.clone()]).is_empty());

        covers.remove("song");
        covers.load(std::slice::from_ref(&track));
        assert_eq!(covers.file_for("https://i.ytimg.com/vi/song/0.jpg"), None);
        assert_eq!(covers.missing(vec![track]).len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
