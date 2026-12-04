//! `TropApp.swift`'s image cache: pictures from the web stay on disk, so they
//! don't download again at every start and show offline.

use std::path::PathBuf;
use std::time::SystemTime;

use sha2::{Digest, Sha256};

use crate::settings::settings_store::write_whole;

/// What `trim` leaves on disk. A cover is about 50 KB.
const LIMIT: u64 = 512 * 1024 * 1024;

/// Without a folder nothing is kept.
#[derive(Clone)]
pub struct CoverCache(pub Option<PathBuf>);

impl CoverCache {
    fn file(&self, url: &str) -> Option<PathBuf> {
        let hash = Sha256::digest(url.as_bytes());
        let name: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
        Some(self.0.as_ref()?.join(name))
    }

    /// The picture saved for `url`, which now counts as just used.
    pub fn get(&self, url: &str) -> Option<Vec<u8>> {
        let file = self.file(url)?;
        let picture = std::fs::read(&file).ok()?;
        if let Ok(file) = std::fs::File::options().write(true).open(file) {
            let _ = file.set_modified(SystemTime::now());
        }
        Some(picture)
    }

    /// Saves a picture. Anything else, such as an error page, isn't kept.
    pub fn put(&self, url: &str, picture: &[u8]) {
        if image::guess_format(picture).is_ok()
            && let Some(file) = self.file(url)
            && let Err(error) = write_whole(&file, picture)
        {
            log::warn!("A cover wasn't saved: {error}");
        }
    }

    /// Deletes the pictures not used for the longest until the rest fit.
    pub fn trim(&self) {
        self.trim_to(LIMIT);
    }

    fn trim_to(&self, limit: u64) {
        let entries = self.0.as_ref().and_then(|dir| std::fs::read_dir(dir).ok());
        let mut files: Vec<_> = entries
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let entry = entry.ok()?;
                let data = entry.metadata().ok().filter(|data| data.is_file())?;
                Some((data.modified().ok()?, data.len(), entry.path()))
            })
            .collect();
        files.sort();
        let mut size: u64 = files.iter().map(|(_, length, _)| length).sum();
        for (_, length, path) in files {
            if size <= limit {
                break;
            }
            if std::fs::remove_file(path).is_ok() {
                size -= length;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_pictures_and_trims_the_ones_not_used() {
        let dir = std::env::temp_dir().join(format!("woofmusic-covers-{}", fastrand::u64(..)));
        let cache = CoverCache(Some(dir.clone()));
        let png = b"\x89PNG\r\n\x1a\nthe rest";
        cache.put("a", png);
        cache.put("b", png);
        cache.put("page", b"<html>Not found</html>");
        assert_eq!(cache.get("a").as_deref(), Some(png.as_slice()));
        assert_eq!(cache.get("page"), None);

        // "a" was read last, so "b" goes.
        let old = std::fs::File::options()
            .write(true)
            .open(cache.file("b").unwrap())
            .unwrap();
        old.set_modified(SystemTime::UNIX_EPOCH).unwrap();
        cache.trim_to(png.len() as u64);
        assert!(cache.get("a").is_some());
        assert_eq!(cache.get("b"), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
