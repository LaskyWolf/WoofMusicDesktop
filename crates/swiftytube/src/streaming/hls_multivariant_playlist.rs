// `variant(for:in:)` and `singleVariant` are not ported (video-site features).

use std::collections::HashMap;
use std::time::Duration;

use super::stream_error::StreamError;
use crate::networking::http_client::{HttpClient, Session};
use crate::networking::inner_tube_error::InnerTubeError;

/// One `#EXT-X-STREAM-INF` entry.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct HLSVariant {
    pub bandwidth: i64,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub uri: String,
}

/// One `#EXT-X-MEDIA` audio rendition: a media playlist of audio-only segments
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct HLSAudioRendition {
    pub uri: String,
    /// The audio codec the variants using it list, such as `mp4a.40.2`
    pub codec: Option<String>,
}

const STREAM_TAG: &str = "#EXT-X-STREAM-INF:";
const MEDIA_TAG: &str = "#EXT-X-MEDIA:";

/// Reads YouTube's live HLS multivariant playlists.
pub struct HLSMultivariantPlaylist;

impl HLSMultivariantPlaylist {
    /// Variants in playlist order.
    pub fn variants(playlist: &str) -> Vec<HLSVariant> {
        let mut variants = Vec::new();
        let mut pending: Option<HashMap<String, String>> = None;
        for line in playlist.lines().map(str::trim) {
            if let Some(list) = line.strip_prefix(STREAM_TAG) {
                pending = Some(Self::attributes(list));
            } else if !line.is_empty()
                && !line.starts_with('#')
                && let Some(attrs) = pending.take()
            {
                let Some(bandwidth) = attrs.get("BANDWIDTH").and_then(|b| b.parse().ok()) else {
                    continue;
                };
                let size = attrs
                    .get("RESOLUTION")
                    .and_then(|r| r.split_once('x'))
                    .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
                variants.push(HLSVariant {
                    bandwidth,
                    width: size.map(|s| s.0),
                    height: size.map(|s| s.1),
                    uri: line.to_string(),
                });
            }
        }
        variants
    }

    /// The audio rendition the highest-bandwidth variant uses, with an absolute URI, for audio-only playback
    pub fn best_audio_rendition(
        playlist: &str,
        base_url: &reqwest::Url,
    ) -> Option<HLSAudioRendition> {
        let mut media = Vec::new();
        let mut best: Option<(i64, HashMap<String, String>)> = None;
        for line in playlist.lines().map(str::trim) {
            if let Some(list) = line.strip_prefix(MEDIA_TAG) {
                media.push(Self::attributes(list));
            } else if let Some(list) = line.strip_prefix(STREAM_TAG) {
                let attrs = Self::attributes(list);
                let rate = attrs
                    .get("BANDWIDTH")
                    .and_then(|b| b.parse().ok())
                    .unwrap_or(-1);
                if attrs.contains_key("AUDIO") && rate > best.as_ref().map_or(-1, |b| b.0) {
                    best = Some((rate, attrs));
                }
            }
        }
        let (_, best) = best?;
        let group = best.get("AUDIO")?;
        let is = |attrs: &HashMap<String, String>, key: &str, value: &str| {
            attrs.get(key).is_some_and(|v| v == value)
        };
        let renditions: Vec<_> = media
            .iter()
            .filter(|m| is(m, "TYPE", "AUDIO") && is(m, "GROUP-ID", group) && m.contains_key("URI"))
            .collect();
        let chosen = renditions
            .iter()
            .find(|m| is(m, "DEFAULT", "YES"))
            .or(renditions.first())?;
        let uri = base_url.join(chosen.get("URI")?).ok()?.to_string();
        let codec = best.get("CODECS").and_then(|codecs| {
            codecs
                .split(',')
                .map(str::trim)
                .find(|codec| {
                    ["mp4a", "opus", "ac-3", "ec-3"]
                        .iter()
                        .any(|audio| codec.starts_with(audio))
                })
                .map(str::to_string)
        });
        Some(HLSAudioRendition { uri, codec })
    }

    /// Downloads a playlist. Fails on non-2xx, so a fetch doubles as a
    /// check that the manifest URL is usable.
    pub async fn fetch(url: &str, session: &Session) -> Result<String, StreamError> {
        let url = reqwest::Url::parse(url).map_err(|_| StreamError::NoStreamUrl)?;
        let mut request = reqwest::Request::new(reqwest::Method::GET, url);
        *request.timeout_mut() = Some(Duration::from_secs(8));
        let response = HttpClient::data(request, session)
            .await
            .map_err(InnerTubeError::from)?;
        if !(200..=299).contains(&response.status) {
            return Err(StreamError::ValidationFailed(format!(
                "HLS manifest HTTP {}",
                response.status
            )));
        }
        String::from_utf8(response.data)
            .map_err(|_| StreamError::ValidationFailed("HLS manifest isn't UTF-8".into()))
    }

    /// `KEY=value,KEY="quoted,value"` attribute lists.
    pub fn attributes(list: &str) -> HashMap<String, String> {
        let mut result = HashMap::new();
        let mut in_quotes = false;
        let pairs = list.split(|c| {
            in_quotes ^= c == '"';
            c == ',' && !in_quotes
        });
        for pair in pairs {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            if !key.is_empty() {
                result.insert(key.to_string(), value.replace('"', ""));
            }
        }
        result
    }
}
