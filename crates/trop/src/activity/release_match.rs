//! Trop/Activity/ReleaseMatch.swift: links a played song to the release it belongs to.

use crate::utilities::song_title::SongTitle;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReleaseMatch {
    pub artist: String,
    pub title: String,
    pub album_id: String,
}

impl ReleaseMatch {
    /// A single's song has the release's title. An album's song names the album.
    pub fn includes(
        &self,
        artists: &str,
        song_title: &str,
        album: Option<&str>,
        song_album_id: Option<&str>,
    ) -> bool {
        if song_album_id == Some(self.album_id.as_str()) {
            return true;
        }
        let artist = SongTitle::key(&self.artist);
        if artist.is_empty() || !SongTitle::key(artists).contains(&artist) {
            return false;
        }
        let key = |title: &str| SongTitle::key(&SongTitle::display(title));
        let release = key(&self.title);
        !release.is_empty()
            && [song_title, album.unwrap_or_default()]
                .iter()
                .any(|title| key(title) == release)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(artist: &str, title: &str) -> ReleaseMatch {
        ReleaseMatch {
            artist: artist.into(),
            title: title.into(),
            album_id: "MPREb_1".into(),
        }
    }

    /// The cases of the mobile app's scripts/check_rules.py.
    #[test]
    fn a_song_matches_its_release_only() {
        let single = release("Mira Vale", "Night Drive (feat. Oto)");
        assert!(single.includes("Someone", "Other", None, Some("MPREb_1")));
        assert!(single.includes("Mira Vale, Oto", "Night Drive", None, None));
        assert!(single.includes("mira vale", "Night Drive [Official Video]", None, None));
        assert!(single.includes("Mira Vale", "Opening", Some("Night Drive"), Some("MPREb_2")));
        assert!(!single.includes("Mira Vale", "Night Drive (Remix)", None, None));
        assert!(!single.includes("Someone", "Night Drive", None, None));
        assert!(!single.includes("", "", None, None));
        assert!(!release("", "Night Drive").includes("Mira Vale", "Night Drive", None, None));
        assert!(!release("Mira Vale", "???").includes("Mira Vale", "!!!", None, None));
    }
}
