//! Trop/Core/Player/Lyrics/Providers/YouTubeMusicLyricsProvider.swift.

use std::sync::Arc;

use swiftytube::networking::http_client::{HttpError, Session};
use swiftytube::networking::inner_tube_client::InnerTubeClient;
use swiftytube::networking::inner_tube_client_lyrics::YouTubeMusicLyrics;
use swiftytube::networking::inner_tube_error::InnerTubeError;

use super::lrclib_provider::LyricsError;
use super::lyrics_http::LyricsText;
use super::lyrics_provider::{LyricsFuture, LyricsProvider, LyricsQuery};
use crate::downloads::download_covers::LocalSong;
use crate::player::lyrics::lyrics_service::LyricLine;

/// YouTube Music's own lyrics, found by the song's id, so they can't be
/// another song's.
pub struct YouTubeMusicLyricsProvider {
    /// `None` where only the provider's name is needed.
    pub client: Option<Arc<InnerTubeClient>>,
}

impl YouTubeMusicLyricsProvider {
    pub const ID: &str = "youtubemusic";

    async fn fetch_lines(&self, query: &LyricsQuery) -> Result<Vec<LyricLine>, LyricsError> {
        let id = query.video_id.as_deref();
        let (Some(client), Some(id)) = (&self.client, id.filter(|id| !LocalSong::is_local(id)))
        else {
            return Err(LyricsError::NotFound);
        };
        let lyrics = client.youtube_music_lyrics(id).await.map_err(|error| {
            log::warn!("YouTube Music lyrics: {error}");
            match error {
                InnerTubeError::Transport(error) => {
                    LyricsError::Transport(HttpError::Transport(error))
                }
                InnerTubeError::HttpError { status_code, data } => {
                    LyricsError::Transport(HttpError::Status(status_code, data))
                }
                _ => LyricsError::DecodingFailed,
            }
        })?;
        let lines = lyrics.map(lines_of).unwrap_or_default();
        if lines.is_empty() {
            return Err(LyricsError::NotFound);
        }
        Ok(lines)
    }
}

/// The timed lines, or the plain ones when there is no timing.
fn lines_of(lyrics: YouTubeMusicLyrics) -> Vec<LyricLine> {
    if !lyrics.is_synced() {
        return LyricsText::plain_lines(&lyrics.text);
    }
    let lines = lyrics.lines.into_iter();
    lines
        .map(|line| LyricLine::new(line.text, Some(line.start)))
        .collect()
}

impl LyricsProvider for YouTubeMusicLyricsProvider {
    fn id(&self) -> &'static str {
        Self::ID
    }

    fn name(&self) -> &'static str {
        "YouTube Music"
    }

    fn fetch<'a>(&'a self, query: &'a LyricsQuery, _: &'a Session) -> LyricsFuture<'a> {
        Box::pin(self.fetch_lines(query))
    }
}

#[cfg(test)]
mod tests {
    use swiftytube::networking::inner_tube_client_lyrics::YouTubeMusicLyricsLine;

    use super::*;

    #[test]
    fn timed_lines_win_over_the_plain_text() {
        let line = YouTubeMusicLyricsLine {
            text: "One".into(),
            start: 1.5,
            end: 3.0,
        };
        let mut lyrics = YouTubeMusicLyrics {
            text: "One\nTwo".into(),
            lines: vec![line],
            source: None,
        };
        let times = |lyrics: &YouTubeMusicLyrics| -> Vec<Option<f64>> {
            let lines = lines_of(lyrics.clone());
            lines.iter().map(|line| line.start_time).collect()
        };
        assert_eq!(times(&lyrics), [Some(1.5)]);
        lyrics.lines.clear();
        assert_eq!(times(&lyrics), [None, None]);
    }

    #[tokio::test]
    async fn a_song_without_an_id_has_no_lyrics_here() {
        let query = LyricsQuery {
            video_id: None,
            title: "Song".into(),
            artist: "Artist".into(),
            album: None,
            duration: 0.0,
        };
        let provider = YouTubeMusicLyricsProvider { client: None };
        let answer = provider.fetch_lines(&query).await;
        assert!(matches!(answer, Err(LyricsError::NotFound)));
    }
}
