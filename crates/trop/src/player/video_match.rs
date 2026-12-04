//! Trop/Utilities/VideoMatch.swift: tells whether a music video is the video of
//! a song. When in doubt they stay apart: with two different recordings joined,
//! Show Video would play the wrong one.

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;

use crate::search::search_view_model::fold;
use crate::utilities::song_title::SongTitle;

/// Seconds a video can cut from its song, or add as an intro and credits.
const MAX_CUT: i64 = 30;
const MAX_ADDED: i64 = 120;

/// Words that name a different recording, or a video that isn't the song itself.
static VERSION_WORDS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"\b(live|remix(ed)?|mix|acoustic|unplugged|cover|karaoke|instrumental|demo|slowed|reverb|sped|nightcore|",
        r"extended|version|session|edit|performance|rehearsal|dance|choreography|8d|orchestral|piano|reprise|teaser|trailer|reaction|making)\b"
    ))
    .expect("the pattern is constant")
});

#[derive(Clone, Debug)]
pub struct Track {
    pub title: String,
    pub artists: Vec<String>,
    /// Seconds, or 0 when unknown.
    pub duration: i64,
}

impl Track {
    /// The title without credits and upload tags. Videos often start with the
    /// artist: "Artist - Song".
    fn key(&self) -> String {
        let after_artist = self
            .artists
            .iter()
            .filter(|name| !name.is_empty())
            .find_map(|name| {
                let rest = after_name(&self.title, name)?.trim_start();
                rest.strip_prefix(['-', '–', '—', ':'])
            });
        let title = after_artist.map_or(self.title.as_str(), str::trim);
        SongTitle::key(&SongTitle::display(title))
    }

    /// Read from the full title: `SongTitle::display` also drops tags such as
    /// "(Live Video)".
    fn versions(&self) -> HashSet<String> {
        let title = self.title.to_lowercase();
        VERSION_WORDS
            .find_iter(&title)
            .map(|word| word.as_str().to_owned())
            .collect()
    }

    fn artist_keys(&self) -> HashSet<String> {
        self.artists
            .iter()
            .map(|name| SongTitle::key(&fold(name)))
            .filter(|key| !key.is_empty())
            .collect()
    }
}

/// What follows `name` at the start of `title`, whatever their case.
fn after_name<'a>(title: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = title.chars();
    name.chars()
        .all(|c| {
            rest.next()
                .is_some_and(|t| t.to_lowercase().eq(c.to_lowercase()))
        })
        .then_some(rest.as_str())
}

pub struct VideoMatch;

impl VideoMatch {
    pub fn is_same_song(song: &Track, video: &Track) -> bool {
        let title = song.key();
        if title.is_empty() || title != video.key() || song.versions() != video.versions() {
            return false;
        }
        if song.artist_keys().is_disjoint(&video.artist_keys()) {
            return false;
        }
        song.duration <= 0
            || video.duration <= 0
            || (song.duration - MAX_CUT..=song.duration + MAX_ADDED).contains(&video.duration)
    }
}

/// The checks of `scripts/check_rules.py`.
#[cfg(test)]
mod tests {
    use super::*;

    fn track(title: &str, artists: &[&str], duration: i64) -> Track {
        Track {
            title: title.to_owned(),
            artists: artists.iter().map(|&name| name.to_owned()).collect(),
            duration,
        }
    }

    fn matches(video: Track, song: &str, length: i64) -> bool {
        VideoMatch::is_same_song(&track(song, &["Mira Vale", "Oto"], length), &video)
    }

    fn mira(title: &str, seconds: i64) -> Track {
        track(title, &["Mira Valé"], seconds)
    }

    #[test]
    fn tags_an_artist_prefix_accents_other_alphabets_and_intros_still_match() {
        for (video, song, length) in [
            (mira("Night Drive", 0), "Night Drive", 200),
            (
                mira("Night Drive (Official Video)", 261),
                "Night Drive",
                200,
            ),
            (
                mira("Mira Valé - Night Drive [Official Music Video]", 190),
                "Night Drive",
                200,
            ),
            (
                track("night drive (Lyric Video)", &["OTO"], 200),
                "Night Drive",
                200,
            ),
            (mira("Night Drive", 200), "Night Drive (feat. Oto)", 200),
            (mira("Night Drive (Live)", 0), "Night Drive - Live", 200),
            (mira("Night Drive (Live)", 200), "Night Drive (Live)", 205),
            (
                mira("Live and Learn (Official Video)", 0),
                "Live and Learn",
                200,
            ),
            (
                mira("夜のドライブ (Official Video)", 0),
                "夜のドライブ",
                200,
            ),
        ] {
            assert!(matches(video.clone(), song, length), "{video:?} of {song}");
        }
    }

    #[test]
    fn other_versions_artists_titles_and_lengths_stay_apart() {
        for (video, song) in [
            (mira("Night Drive (Live Video)", 0), "Night Drive"),
            (mira("Night Drive (Official Remix Video)", 0), "Night Drive"),
            (
                mira("Night Drive (Official Acoustic Video)", 0),
                "Night Drive",
            ),
            (
                mira("Night Drive (Dance Performance Video)", 0),
                "Night Drive",
            ),
            (mira("Night Drive", 0), "Night Drive (Slowed)"),
            (
                track("Night Drive (Official Video)", &["Someone"], 0),
                "Night Drive",
            ),
            (track("Night Drive (Official Video)", &[], 0), "Night Drive"),
            (mira("Night Driver", 0), "Night Drive"),
            (mira("Night Drive", 321), "Night Drive"),
            (mira("Night Drive", 169), "Night Drive"),
            (mira("!!!", 0), "???"),
        ] {
            assert!(!matches(video.clone(), song, 200), "{video:?} of {song}");
        }
    }
}
