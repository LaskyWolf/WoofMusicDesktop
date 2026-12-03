//! The rules of Trop/Audio/MusicVideos.swift: which songs are music videos, and
//! the other version of the song in the player: a song's video, or the song a
//! video belongs to. `MusicVideoPicture` is in `music_video_picture`.
//!
//! Unlike Swift, hiding a video keeps its sound: only the picture goes away.

use std::collections::{HashMap, HashSet};

use swiftytube::core::youtube_client::YouTubeClient;
use swiftytube::networking::inner_tube_client::{InnerTubeClient, PlayerArgs, SearchArgs};
use swiftytube::networking::inner_tube_error::InnerTubeError;
use swiftytube::streaming::player_response::PlayerResponse;

use crate::networking::models::yt_item::{SongItem, YTItem};
use crate::search::search_parser::SearchParser;
use crate::services::download_covers::LocalSong;
use crate::utilities::song_title::SongTitle;
use crate::utilities::video_match::VideoMatch;

const SONG_TYPE: &str = "MUSIC_VIDEO_TYPE_ATV";
/// YouTube Music's search filters.
const SONG_FILTER: &str = "EgWKAQIIAWoMEA4QChADEAQQCRAF";
pub const VIDEO_FILTER: &str = "EgWKAQIQAWoMEA4QChADEAQQCRAF";

/// What `MusicVideos::find` learned about a song.
#[derive(Clone, Debug)]
pub struct Found {
    /// The song with its type.
    song: SongItem,
    other: Option<SongItem>,
}

/// The app asks these only while videos are allowed (Swift `isAllowed`): Never
/// Show Videos is off, and there is a connection.
#[derive(Debug, Default)]
pub struct MusicVideos {
    counterparts: HashMap<String, SongItem>,
    /// The types of songs whose row didn't have one, such as saved songs.
    types: HashMap<String, String>,
    searched: HashSet<String>,
    /// On while the cover of a video without a song is preferred.
    hides_picture: bool,
}

impl MusicVideos {
    fn typed(&self, song: &SongItem) -> SongItem {
        let mut song = song.clone();
        if song.music_video_type.is_none() {
            song.music_video_type = self.types.get(&song.video_id).cloned();
        }
        song
    }

    /// Whether the song is a video, or has one.
    pub fn has_video(&self, song: &SongItem) -> bool {
        self.typed(song).is_music_video() || self.counterparts.contains_key(&song.video_id)
    }

    /// Whether the player shows this song's video instead of its cover.
    pub fn shows_video(&self, song: &SongItem) -> bool {
        !self.hides_picture && self.typed(song).is_music_video()
    }

    /// Shows or hides the current song's video. What it returns takes the
    /// current song's place:
    /// - Its video, whose sound plays too: the two can be timed differently.
    /// - The same video with the song's cover and names, once it's hidden.
    ///   Its sound goes on.
    pub fn toggle(&mut self, song: &SongItem) -> Option<SongItem> {
        let other = self.counterparts.get(&song.video_id);
        if !self.typed(song).is_music_video() {
            let video = dressed(other?, song);
            self.hides_picture = false;
            return Some(video);
        }
        self.hides_picture = !self.hides_picture;
        other
            .filter(|other| self.hides_picture && other.thumbnail_url != song.thumbnail_url)
            .map(|other| dressed(song, other))
    }

    /// The song to look up with `find`, unless its answer is already known.
    pub fn to_find(&self, song: &SongItem) -> Option<SongItem> {
        (!LocalSong::is_local(&song.video_id) && !self.searched.contains(&song.video_id))
            .then(|| self.typed(song))
    }

    /// Looks up the song's type when its row didn't have one, then its other
    /// version. After an error it's worth asking again.
    pub async fn find(
        client: &InnerTubeClient,
        mut song: SongItem,
    ) -> Result<Found, InnerTubeError> {
        if song.music_video_type.is_none() {
            let response = client
                .player_response::<PlayerResponse>(PlayerArgs {
                    video_id: song.video_id.clone(),
                    client: Some(YouTubeClient::WEB_REMIX),
                    ..PlayerArgs::default()
                })
                .await?;
            song.music_video_type = response.video_details.and_then(|d| d.music_video_type);
        }
        let is_video = song.is_music_video();
        // Podcasts and uploads have no other version.
        if !is_video && song.music_video_type.as_deref() != Some(SONG_TYPE) {
            return Ok(Found { song, other: None });
        }
        let title = SongTitle::display(&song.title);
        let filter = if is_video { SONG_FILTER } else { VIDEO_FILTER };
        let answer = client
            .search(SearchArgs {
                query: format!("{title} {}", song.artist_names_display()),
                params: Some(filter.to_owned()),
                client: Some(YouTubeClient::WEB_REMIX),
                ..SearchArgs::default()
            })
            .await?;
        let results = SearchParser::parse_search_results(&answer);
        let items = results.into_iter().flat_map(|section| section.items);
        let other = other_version(&song, items);
        Ok(Found { song, other })
    }

    /// Unpairs `video_id` and its counterpart, which stay searched.
    pub fn forget(&mut self, video_id: &str) {
        if let Some(other) = self.counterparts.remove(video_id) {
            self.counterparts.remove(&other.video_id);
        }
    }

    pub fn add(&mut self, found: Found) {
        let Found { song, other } = found;
        let id = song.video_id.clone();
        if let Some(kind) = &song.music_video_type {
            self.types.insert(id.clone(), kind.clone());
        }
        self.searched.insert(id.clone());
        if let Some(other) = other {
            self.searched.insert(other.video_id.clone());
            self.counterparts.insert(other.video_id.clone(), song);
            self.counterparts.insert(id, other);
        }
    }
}

/// The first of `items` that is the song's video, or the song of the video `song`.
fn other_version(song: &SongItem, items: impl Iterator<Item = YTItem>) -> Option<SongItem> {
    let is_video = song.is_music_video();
    let track = song.match_track();
    items
        .filter_map(|item| match item {
            YTItem::Song(other) => Some(other),
            _ => None,
        })
        .filter(|other| other.is_available() && other.is_music_video() != is_video)
        .find(|other| {
            let other = other.match_track();
            if is_video {
                VideoMatch::is_same_song(&other, &track)
            } else {
                VideoMatch::is_same_song(&track, &other)
            }
        })
}

/// The video with the song's cover and names. It stands in for the song in this
/// queue, so it keeps its place there.
fn dressed(video: &SongItem, song: &SongItem) -> SongItem {
    SongItem {
        title: song.title.clone(),
        artists: song.artists.clone(),
        album: song.album.clone(),
        album_id: song.album_id.clone(),
        thumbnail_url: song.thumbnail_url.clone(),
        playlist_id: song.playlist_id.clone().or(video.playlist_id.clone()),
        ..video.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::networking::models::yt_item::YTArtist;

    fn song(id: &str, title: &str, kind: Option<&str>) -> SongItem {
        SongItem {
            video_id: id.to_owned(),
            title: title.to_owned(),
            artists: vec![YTArtist {
                name: "Mira & Oto".to_owned(),
                id: None,
            }],
            duration: 200,
            music_video_type: kind.map(str::to_owned),
            ..SongItem::default()
        }
    }

    #[test]
    fn a_song_and_its_video_stand_in_for_each_other() {
        // A saved song: its type comes from the search.
        let mut track = song("song", "Night Drive", None);
        track.playlist_id = Some("list".to_owned());
        let mut typed = track.clone();
        typed.music_video_type = Some(SONG_TYPE.to_owned());
        typed.thumbnail_url = Some("cover".to_owned());
        let omv = Some(SongItem::VIDEO_TYPES[0]);
        let mut video = song("video", "Oto - Night Drive (Official Video)", omv);
        video.artists[0].name = "Oto".to_owned();
        let results = [
            song("live", "Night Drive (Live)", omv),
            typed.clone(),
            video,
        ];
        let other = other_version(&typed, results.map(YTItem::Song).into_iter()).unwrap();
        assert_eq!(other.video_id, "video");
        let mut videos = MusicVideos::default();
        assert!(videos.to_find(&track).is_some() && !videos.has_video(&track));
        videos.add(Found {
            song: typed.clone(),
            other: Some(other.clone()),
        });
        assert!(videos.to_find(&track).is_none() && videos.to_find(&other).is_none());
        assert!(videos.has_video(&track) && !videos.shows_video(&track));
        let shown = videos.toggle(&typed).unwrap();
        assert_eq!(shown.video_id, "video");
        assert_eq!(shown.title, "Night Drive");
        assert_eq!(shown.playlist_id.as_deref(), Some("list"));
        assert!(videos.shows_video(&shown));
        // Only the picture goes away, and comes back.
        assert!(videos.toggle(&shown).is_none() && !videos.shows_video(&shown));
        assert!(videos.toggle(&shown).is_none() && videos.shows_video(&shown));
        // Played as a video: hidden, it gets the song's cover, not its sound.
        let hidden = videos.toggle(&other).unwrap();
        assert_eq!(hidden.video_id, "video");
        assert_eq!(hidden.thumbnail_url.as_deref(), Some("cover"));
        assert!(!videos.shows_video(&hidden));
        // Another recording after all: unpaired, and not searched again.
        videos.forget("video");
        assert!(!videos.has_video(&track) && videos.to_find(&track).is_none());
    }

    #[test]
    fn a_video_without_a_song_switches_to_its_cover() {
        let mut videos = MusicVideos::default();
        let video = song("video", "Night Drive", Some(SongItem::VIDEO_TYPES[1]));
        assert!(videos.shows_video(&video));
        assert!(videos.toggle(&video).is_none());
        assert!(videos.has_video(&video) && !videos.shows_video(&video));
        assert!(videos.toggle(&video).is_none());
        assert!(videos.shows_video(&video));
    }
}
