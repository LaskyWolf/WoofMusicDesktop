//! `Trop/Core/Covers/AnimatedCoverMatch.swift`: finds an album's animated
//! cover in Apple Music's public search results, album pages and video
//! playlists.

use std::sync::LazyLock;

use regex::Regex;
use reqwest::Url;
use serde::Deserialize;

use crate::network::models::yt_item::SongItem;
use crate::search::search_view_model::fold;

/// The most a version can need, in bits per second: about 8 MB a cover.
const MAX_RATE: u64 = 3_000_000;
/// How far after the shape's name its addresses are, in characters.
const SHAPE_LENGTH: usize = 3000;

/// The album or song whose animated cover is wanted.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimatedCoverQuery {
    pub artist: String,
    pub album: Option<String>,
    pub title: Option<String>,
}

impl AnimatedCoverQuery {
    /// `None` for a song from the user's files and for a video without an
    /// album, which have no official cover.
    pub fn of(song: &SongItem) -> Option<Self> {
        if crate::downloads::download_covers::LocalSong::is_local(&song.video_id)
            || (song.album.is_none() && song.is_video == Some(true))
        {
            return None;
        }
        Some(Self {
            artist: song.artists.first()?.name.clone(),
            album: song.album.clone(),
            title: Some(song.title.clone()),
        })
    }
}

/// Square for a cover in a card or on a page, 3:4 for the Immersive player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimatedCoverShape {
    Square,
    Tall,
}

impl AnimatedCoverShape {
    /// Its name in an album page's data.
    pub fn name(self) -> &'static str {
        match self {
            Self::Square => "motionDetailSquare",
            Self::Tall => "motionDetailTall",
        }
    }

    /// The size it's drawn at, in pixels.
    pub fn size(self) -> (u32, u32) {
        match self {
            Self::Square => (960, 960),
            Self::Tall => (828, 1104),
        }
    }
}

#[derive(Deserialize)]
struct Results {
    results: Vec<Item>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Item {
    artist_name: Option<String>,
    track_name: Option<String>,
    collection_name: Option<String>,
    collection_view_url: Option<String>,
}

/// The pages of the albums that really match, the same edition first. A
/// search also returns tributes and karaoke.
pub fn album_pages(data: &[u8], query: &AnimatedCoverQuery) -> Vec<Url> {
    let Ok(Results { results }) = serde_json::from_slice(data) else {
        return Vec::new();
    };
    let is_match = |item: &&Item| {
        let (wanted, found) = match &query.album {
            Some(album) => (Some(album), &item.collection_name),
            None => (query.title.as_ref(), &item.track_name),
        };
        let name = |name: Option<&String>| plain(name.map_or("", String::as_str));
        is_same_artist(&query.artist, item.artist_name.as_deref().unwrap_or(""))
            && name(wanted) == name(found.as_ref())
    };
    let mut matches: Vec<&Item> = results.iter().filter(is_match).collect();
    let edition = query.album.as_deref().unwrap_or("").to_lowercase();
    matches.sort_by_key(|item| {
        let name = item
            .collection_name
            .as_ref()
            .map(|name| name.to_lowercase());
        name.as_ref() != Some(&edition)
    });
    let mut pages = Vec::new();
    for item in matches {
        let page = item.collection_view_url.as_deref().and_then(|address| {
            let mut page = trusted(Url::parse(address).ok()?)?;
            page.set_query(None);
            Some(page)
        });
        pages.extend(page.filter(|page| !pages.contains(page)));
    }
    pages
}

/// The address of the shape's video playlist in an album's page.
pub fn video(page: &str, shape: AnimatedCoverShape) -> Option<Url> {
    let (_, data) = page.split_once(&format!("\"{}\":{{", shape.name()))?;
    let end = data.char_indices().nth(SHAPE_LENGTH);
    let data = &data[..end.map_or(data.len(), |(index, _)| index)];
    let (_, address) = data.split_once("\"video\":\"")?;
    let (address, _) = address.split_once('"')?;
    trusted(Url::parse(&address.replace("\\u002F", "/")).ok()?)
}

/// The sharpest version of at most `MAX_RATE`.
pub fn version(playlist: &str, address: &Url) -> Option<Url> {
    static RATE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[:,]BANDWIDTH=(\d+)").expect("a valid pattern"));
    static WIDTH: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"RESOLUTION=(\d+)x").expect("a valid pattern"));
    let number = |pattern: &Regex, info: &str| pattern.captures(info)?[1].parse::<u64>().ok();
    let lines: Vec<&str> = playlist.lines().collect();
    let versions = lines.windows(2).filter_map(|pair| {
        let (info, name) = (pair[0], pair[1]);
        let rate = number(&RATE, info).filter(|rate| *rate <= MAX_RATE)?;
        let rank = (number(&WIDTH, info)?, info.contains("hvc1"), rate);
        info.starts_with("#EXT-X-STREAM-INF")
            .then_some((rank, name))
    });
    let (_, name) = versions.max_by_key(|(rank, _)| *rank)?;
    trusted(address.join(name).ok()?)
}

/// The one unprotected MP4 file the playlist's parts are cut from.
pub fn file(playlist: &str, address: &Url) -> Option<Url> {
    if playlist.contains("#EXT-X-KEY") {
        return None;
    }
    let (_, name) = playlist.split_once("#EXT-X-MAP:URI=\"")?;
    let (name, _) = name.split_once('"')?;
    let mut parts = playlist
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .peekable();
    parts.peek()?;
    if !parts.all(|part| part == name) {
        return None;
    }
    trusted(address.join(name).ok()?)
}

/// Without capitals, accents, punctuation, and notes such as "(Deluxe
/// Edition)", "(feat. X)" or "- Single". "(Taylor's Version)" and "(Live)"
/// stay: those have other covers.
pub fn plain(name: &str) -> String {
    static NOTES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"\s*[(\[][^)\]]*\b(deluxe|edition|expanded|remaster|remastered|bonus|explicit",
            r"|feat|ft|featuring)\b[^)\]]*[)\]]|\s+-\s+(single|ep)$"
        ))
        .expect("a valid pattern")
    });
    let name = name.to_lowercase();
    fold(&NOTES.replace_all(&name, ""))
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_same_artist(wanted: &str, found: &str) -> bool {
    static BETWEEN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\s*(,|&|\bfeat\.|\bx\b)\s*").expect("a valid pattern"));
    let wanted = plain(wanted);
    !wanted.is_empty()
        && (plain(found) == wanted || BETWEEN.split(found).any(|name| plain(name) == wanted))
}

/// Only Apple's own servers, over HTTPS.
fn trusted(url: Url) -> Option<Url> {
    let host = url.host_str()?;
    let is_apple = [".apple.com", ".mzstatic.com"]
        .iter()
        .any(|domain| host.ends_with(domain));
    (url.scheme() == "https" && is_apple).then_some(url)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn base() -> Url {
        Url::parse("https://mvod.itunes.apple.com/a/b_default.m3u8").unwrap()
    }

    fn query(artist: &str, album: Option<&str>, title: Option<&str>) -> AnimatedCoverQuery {
        AnimatedCoverQuery {
            artist: artist.into(),
            album: album.map(Into::into),
            title: title.map(Into::into),
        }
    }

    fn album(artist: &str, name: &str, id: u32, track: &str) -> Value {
        json!({
            "artistName": artist, "collectionName": name, "trackName": track,
            "collectionViewUrl": format!("https://music.apple.com/it/album/x/{id}?uo=4"),
        })
    }

    fn pages(query: &AnimatedCoverQuery, items: &[Value]) -> Vec<String> {
        let data = json!({ "results": items }).to_string();
        album_pages(data.as_bytes(), query)
            .iter()
            .map(|page| page.as_str().rsplit('/').next().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn tributes_and_other_recordings_do_not_match() {
        let found = pages(
            &query("Metallica", Some("Master of Puppets"), None),
            &[
                album("The Scorched Earth Orchestra", "Master of Puppets", 1, ""),
                album("Metallica", "Ride the Lightning", 2, ""),
                album("Metallica", "Master of Puppets (Live)", 3, ""),
                album("Metallica", "Master of Puppets (Remastered)", 4, ""),
            ],
        );
        assert_eq!(found, ["4"]);
    }

    #[test]
    fn the_same_edition_comes_first() {
        let found = pages(
            &query("The Weeknd", Some("After Hours"), None),
            &[
                album("The Weeknd", "After Hours (Deluxe)", 1, ""),
                album("The Weeknd", "After Hours", 2, ""),
            ],
        );
        assert_eq!(found, ["2", "1"]);
    }

    #[test]
    fn a_song_is_found_by_its_title_and_one_of_its_artists() {
        let both = "Lady Gaga & Bruno Mars";
        let found = pages(
            &query("Bruno Mars", None, Some("Die With A Smile")),
            &[
                album(both, "MAYHEM", 1, "Die With A Smile"),
                album(both, "Single", 2, "Die With A Smile (Acoustic)"),
            ],
        );
        assert_eq!(found, ["1"]);
    }

    #[test]
    fn names_keep_what_changes_the_cover() {
        assert_eq!(plain("Die With A Smile - Single"), "die with a smile");
        assert_ne!(plain("1989 (Taylor's Version)"), plain("1989"));
        assert_eq!(
            plain("1989 (Taylor's Version) [Deluxe]"),
            plain("1989 (Taylor's Version)")
        );
    }

    #[test]
    fn a_page_s_video_must_be_on_apple_s_servers() {
        let page = concat!(
            r#""videoArtwork":{"dictionary":{"motionDetailSquare":{"previewFrame":{"url":"#,
            r#""https://is1-ssl.mzstatic.com/s.png/{w}x{h}bb.{f}"},"#,
            r#""video":"https:\u002F\u002Fmvod.itunes.apple.com/s.m3u8"}}},"#,
            r#""tallVideoArtwork":{"dictionary":{"motionDetailTall":{"#,
            r#""video":"https://example.com/t.m3u8"}}}"#,
        );
        let square = video(page, AnimatedCoverShape::Square);
        assert_eq!(square.unwrap().path(), "/s.m3u8");
        assert_eq!(video(page, AnimatedCoverShape::Tall), None);
        assert_eq!(
            video("\"videoArtwork\":null", AnimatedCoverShape::Square),
            None
        );
    }

    #[test]
    fn picks_the_sharpest_version_that_is_not_too_big() {
        let playlist = "#EXTM3U\n\
            #EXT-X-STREAM-INF:AVERAGE-BANDWIDTH=9,BANDWIDTH=2251133,CODECS=\"avc1.64001f\",RESOLUTION=768x768\n\
            a.m3u8\n\
            #EXT-X-STREAM-INF:BANDWIDTH=2692908,CODECS=\"hvc1.2\",RESOLUTION=960x960\n\
            b.m3u8\n\
            #EXT-X-STREAM-INF:BANDWIDTH=9471160,CODECS=\"hvc1.2\",RESOLUTION=2160x2160\n\
            c.m3u8\n";
        assert_eq!(
            version(playlist, &base()).unwrap().as_str(),
            "https://mvod.itunes.apple.com/a/b.m3u8"
        );
    }

    #[test]
    fn only_takes_one_unprotected_file() {
        let playlist =
            "#EXTM3U\n#EXT-X-MAP:URI=\"v.mp4\",BYTERANGE=\"896@0\"\n#EXTINF:2.8,\nv.mp4\n";
        assert_eq!(file(playlist, &base()).unwrap().path(), "/a/v.mp4");
        assert_eq!(file(&format!("{playlist}w.mp4\n"), &base()), None);
        let locked = format!("{playlist}#EXT-X-KEY:METHOD=SAMPLE-AES\n");
        assert_eq!(file(&locked, &base()), None);
    }
}
