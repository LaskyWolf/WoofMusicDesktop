// SwiftyTube/Music/Parsers/YouTubeMusicWatchParser.swift.

use crate::networking::inner_tube_decode::{InnerTubeDecode, JsonDict, as_dict, as_string};
use crate::networking::inner_tube_json::InnerTubeJSON;

/// Metadata of the song a `/player` response describes: `videoDetails` plus
/// the `playerMicroformatRenderer` counts/thumbnail.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct YouTubeMusicWatchInfo {
    pub title: String,
    pub artist_name: Option<String>,
    pub artist_browse_id: Option<String>,
    pub thumbnail_url: Option<String>,
    pub duration_seconds: i64,
}

/// Parses song metadata out of a `/player` response (`videoDetails` +
/// `microformat`). The music `/next` response no longer ships the watch
/// header, so `/player` is the reliable source.
pub struct YouTubeMusicWatchParser;

impl YouTubeMusicWatchParser {
    /// Song info from a player response, or `None` when `videoDetails` is absent.
    pub fn watch(json: &JsonDict) -> Option<YouTubeMusicWatchInfo> {
        let details = as_dict(json.get("videoDetails"))?;
        let title = as_string(details.get("title")).filter(|t| !t.is_empty())?;
        let micro = InnerTubeDecode::dict(&["microformat", "playerMicroformatRenderer"], json);
        let thumbnails =
            InnerTubeDecode::array(&["thumbnail", "thumbnails"], details).or_else(|| {
                micro.and_then(|m| InnerTubeDecode::array(&["thumbnail", "thumbnails"], m))
            });
        Some(YouTubeMusicWatchInfo {
            title: title.to_string(),
            artist_name: as_string(details.get("author"))
                .or_else(|| micro.and_then(|m| as_string(m.get("ownerChannelName"))))
                .map(str::to_string),
            artist_browse_id: as_string(details.get("channelId")).map(str::to_string),
            thumbnail_url: InnerTubeJSON::last_thumbnail_url(thumbnails.as_deref()),
            duration_seconds: as_string(details.get("lengthSeconds"))
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
        })
    }
}
