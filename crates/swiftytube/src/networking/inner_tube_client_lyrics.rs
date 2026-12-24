use serde_json::Value;

use super::inner_tube_client::{BrowseArgs, InnerTubeClient, NextArgs};
use super::inner_tube_decode::{InnerTubeDecode, JsonDict, as_dict, as_dict_list, as_string};
use super::inner_tube_error::InnerTubeError;
use super::inner_tube_json::InnerTubeJSON;
use crate::core::youtube_client::YouTubeClient;

impl YouTubeClient {
    /// The YouTube Music iOS app; only its lyrics pages can carry timing
    pub const IOS_MUSIC: Self = Self {
        include_user_agent_in_context: true,
        os_name: Some("iPhone"),
        os_version: Some("18.1.0.22B83"),
        device_make: Some("Apple"),
        device_model: Some("iPhone16,2"),
        platform: Some("MOBILE"),
        ..Self::new(
            "IOS_MUSIC",
            "7.27.0",
            26,
            "com.google.ios.youtubemusic/7.27.0 (iPhone16,2; U; CPU iOS 18_1_0 like Mac OS X;)",
        )
    };
}

/// Swift `YouTubeMusicLyrics.Line`; times in seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct YouTubeMusicLyricsLine {
    pub text: String,
    pub start: f64,
    pub end: f64,
}

/// A song's lyrics from YouTube Music's Lyrics tab
#[derive(Clone, Debug, PartialEq)]
pub struct YouTubeMusicLyrics {
    pub text: String,
    /// Timed lines, empty when YouTube Music only has plain lyrics
    pub lines: Vec<YouTubeMusicLyricsLine>,
    /// Who supplied them, such as "Source: Musixmatch"
    pub source: Option<String>,
}

impl YouTubeMusicLyrics {
    pub fn is_synced(&self) -> bool {
        !self.lines.is_empty()
    }
}

impl InnerTubeClient {
    /// The song's lyrics, timed when YouTube Music has timing; None when the song has none
    pub async fn youtube_music_lyrics(
        &self,
        video_id: &str,
    ) -> Result<Option<YouTubeMusicLyrics>, InnerTubeError> {
        let watch = self
            .next(NextArgs {
                video_id: Some(video_id.to_string()),
                client: Some(YouTubeClient::WEB_REMIX),
                ..NextArgs::default()
            })
            .await?;
        let Some(browse_id) = YouTubeMusicLyricsParser::lyrics_browse_id(&watch) else {
            return Ok(None);
        };
        let page = |client| {
            self.browse(BrowseArgs {
                client: Some(client),
                ..BrowseArgs::id(browse_id)
            })
        };
        // The iOS page also has the lines when it has no timing; the web page is the fallback if it's refused
        if let Ok(page) = page(YouTubeClient::IOS_MUSIC).await
            && let Some(lyrics) = YouTubeMusicLyricsParser::app_lyrics(&page)
        {
            return Ok(Some(lyrics));
        }
        let page = page(YouTubeClient::WEB_REMIX).await?;
        Ok(YouTubeMusicLyricsParser::plain_lyrics(&page))
    }
}

/// Reads the Lyrics tab of a `/next` response and the lyrics pages it leads to
pub struct YouTubeMusicLyricsParser;

impl YouTubeMusicLyricsParser {
    /// The `MPLY…` browse id; songs without lyrics have the tab but marked unselectable
    pub fn lyrics_browse_id(next: &JsonDict) -> Option<&str> {
        objects("tabRenderer", next).into_iter().find_map(|tab| {
            if tab.get("unselectable") == Some(&Value::Bool(true)) {
                return None;
            }
            InnerTubeDecode::string(&["endpoint", "browseEndpoint", "browseId"], tab)
                .filter(|id| id.starts_with("MPLY"))
        })
    }

    /// Plain lyrics from the web page's description shelf
    pub fn plain_lyrics(page: &JsonDict) -> Option<YouTubeMusicLyrics> {
        let shelf = *objects("musicDescriptionShelfRenderer", page).first()?;
        let text = InnerTubeJSON::runs_text(as_dict(shelf.get("description")))
            .filter(|text| !text.is_empty())?;
        Some(YouTubeMusicLyrics {
            text,
            lines: Vec::new(),
            source: InnerTubeJSON::runs_text(as_dict(shelf.get("footer"))),
        })
    }

    /// Lyrics from the iOS app's `timedLyricsModel`: its timed lines, or plain text when no line has timing
    pub fn app_lyrics(page: &JsonDict) -> Option<YouTubeMusicLyrics> {
        let model = *objects("timedLyricsModel", page).first()?;
        let data = as_dict(model.get("lyricsData"))?;
        let entries = as_dict_list(data.get("timedLyricsData")).unwrap_or_default();
        let lines: Vec<YouTubeMusicLyricsLine> = entries
            .iter()
            .filter_map(|line| {
                let cue = as_dict(line.get("cueRange"))?;
                Some(YouTubeMusicLyricsLine {
                    text: as_string(line.get("lyricLine"))?.to_string(),
                    start: seconds(cue.get("startTimeMilliseconds"))?,
                    end: seconds(cue.get("endTimeMilliseconds"))?,
                })
            })
            .collect();
        // Guests get `staticLayout` pages: the same lines with no cues
        let texts: Vec<&str> = if lines.is_empty() {
            entries
                .iter()
                .filter_map(|line| as_string(line.get("lyricLine")))
                .collect()
        } else {
            lines.iter().map(|line| line.text.as_str()).collect()
        };
        let text = texts.join("\n");
        if lines.is_empty() && text.is_empty() {
            return None;
        }
        Some(YouTubeMusicLyrics {
            text,
            lines,
            source: as_string(data.get("sourceMessage")).map(str::to_string),
        })
    }
}

/// Milliseconds sent as a string or a number, in seconds
fn seconds(value: Option<&Value>) -> Option<f64> {
    let value = value?;
    let millis = value
        .as_str()
        .and_then(|s| s.parse().ok())
        .or_else(|| value.as_f64())?;
    Some(millis / 1000.0)
}

/// Every object stored under `key` anywhere in the tree
pub(crate) fn objects<'a>(key: &str, json: &'a JsonDict) -> Vec<&'a JsonDict> {
    let mut found: Vec<&JsonDict> = as_dict(json.get(key)).into_iter().collect();
    let mut stack: Vec<&Value> = json.values().collect();
    while let Some(next) = stack.pop() {
        match next {
            Value::Object(dict) => {
                found.extend(as_dict(dict.get(key)));
                stack.extend(dict.values());
            }
            Value::Array(list) => stack.extend(list),
            _ => {}
        }
    }
    found
}
