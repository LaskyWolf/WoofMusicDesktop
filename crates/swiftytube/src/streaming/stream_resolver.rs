use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use super::duration_cache::DurationCache;
use super::format_selector::FormatSelector;
use super::hls_multivariant_playlist::HLSMultivariantPlaylist;
use super::playback_quality::{AudioQuality, DownloadQuality, VideoQuality};
use super::playback_result::PlaybackResult;
use super::player_request_options::PlayerRequestOptions;
use super::player_response::{Format, PlayerResponse};
use super::stream_error::StreamError;
use crate::cipher::cipher_error::CipherError;
use crate::core::swiftytube_log::SwiftyTubeLog;
use crate::core::youtube_client::YouTubeClient;
use crate::networking::http_client::{HttpClient, Session};
use crate::networking::inner_tube_client::{InnerTubeClient, PlayerArgs};
use crate::po_token::po_token_result::PoTokenResult;

/// Per-call knobs for `StreamResolver::resolve`.
#[derive(Clone, Debug, Default)]
pub struct StreamResolveOptions {
    /// PoToken for web clients (playerRequestPoToken).
    pub po_token: Option<String>,
    /// Set for the TV sign-in's stream only; the player request then uses the
    /// TV account.
    pub tv_access_token: Option<String>,
    /// PoToken appended to stream URLs (`&pot=`).
    pub streaming_data_po_token: Option<String>,
    /// Caller-preferred format (used when still present in the response).
    pub preferred_format: Option<Format>,
    pub for_download: bool,
    pub audio_quality: AudioQuality,
    pub download_quality: DownloadQuality,
    /// Resolution cap for the returned muxed stream.
    pub video_quality: VideoQuality,
}

/// Swift `async` closure: a boxed, sendable future.
pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// Optional cipher/PoToken hooks; None steps are skipped.
#[derive(Clone, Default)]
#[allow(clippy::type_complexity)]
pub struct StreamResolveProviders {
    /// Player.js signature timestamp for clients with `useSignatureTimestamp`.
    pub signature_timestamp: Option<Arc<dyn Fn() -> BoxFuture<Option<i64>> + Send + Sync>>,
    /// (cipherText, playerJs) → URL.
    pub cipher_url:
        Option<Arc<dyn Fn(String, String) -> BoxFuture<Result<String, CipherError>> + Send + Sync>>,
    /// Fetches player.js content for cipher resolution.
    pub player_js: Option<Arc<dyn Fn() -> BoxFuture<Result<String, CipherError>> + Send + Sync>>,
    /// Called when a stream URL gets HTTP 403 during validation.
    pub on_stream_rejection: Option<Arc<dyn Fn() -> BoxFuture<()> + Send + Sync>>,
    /// Tokens per videoId; None proceeds tokenless.
    pub po_token_provider:
        Option<Arc<dyn Fn(String) -> BoxFuture<Option<PoTokenResult>> + Send + Sync>>,
    /// Persist hook per resolve. Never fails.
    pub resolved_format_handler:
        Option<Arc<dyn Fn(ResolvedFormatInfo) -> BoxFuture<()> + Send + Sync>>,
    /// A current TV sign-in access token, or None when signed out; see
    /// `StreamFallback::resolve_first_valid`.
    pub tv_access_token: Option<Arc<dyn Fn() -> BoxFuture<Option<String>> + Send + Sync>>,
}

impl StreamResolveProviders {
    /// Swift `StreamResolveProviders.none`.
    pub fn none() -> Self {
        Self::default()
    }
}

/// Format facts for app persistence.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedFormatInfo {
    pub video_id: String,
    pub itag: i64,
    pub mime_type: String,
    pub codecs: String,
    pub bitrate: i64,
    pub content_length: i64,
    pub loudness_db: Option<f64>,
    pub playback_url: Option<String>,
}

// One client, one /player call.
pub struct StreamResolver;

impl StreamResolver {
    /// Resolves the best stream URL for a video with a specific client.
    pub async fn resolve(
        video_id: &str,
        client: YouTubeClient,
        inner_tube: &InnerTubeClient,
        options: &StreamResolveOptions,
        providers: &StreamResolveProviders,
    ) -> Result<PlaybackResult, StreamError> {
        SwiftyTubeLog::debug(&format!(
            "Resolving videoId={video_id} client={} v{}",
            client.client_name, client.client_version
        ));

        let signature_timestamp = Self::signature_timestamp(&client, providers).await;
        let response: PlayerResponse = inner_tube
            .player_response(PlayerArgs {
                video_id: video_id.to_string(),
                client: Some(client),
                options: PlayerRequestOptions {
                    signature_timestamp,
                    po_token: options.po_token.clone(),
                    tv_access_token: options.tv_access_token.clone(),
                },
                ..PlayerArgs::default()
            })
            .await?;

        let tolerated_reason = Self::check_playability(&response, &client)?;
        let Some(streaming_data) = &response.streaming_data else {
            // Nothing to try after all: report YouTube's reason so the
            // fallback loop can tell a rate limit from a missing format.
            return Err(tolerated_reason.map_or(StreamError::NoStreams, |reason| {
                StreamError::Unplayable { reason }
            }));
        };

        let adaptive_formats = streaming_data
            .adaptive_formats
            .as_deref()
            .unwrap_or_default();
        SwiftyTubeLog::debug(&format!(
            "Got {} adaptive formats, expiresIn={}s",
            adaptive_formats.len(),
            streaming_data.expires_in_seconds.as_deref().unwrap_or("?")
        ));

        let all_formats: Vec<Format> = streaming_data
            .formats
            .iter()
            .flatten()
            .chain(adaptive_formats)
            .cloned()
            .collect();
        let has_video_content = has_video_content(&all_formats);

        let is_live = response.video_details.as_ref().and_then(|d| d.is_live);
        if is_live == Some(true) {
            return Self::live_result(&response, video_id, &client, inner_tube, options).await;
        }

        let selected_format = Self::select_format(adaptive_formats, &all_formats, options)?;

        let stream_url = Self::stream_url(selected_format, providers).await?;
        let picked = Picked {
            format: selected_format,
            stream_url,
            has_video_content,
        };
        let result =
            Self::playback_result(video_id, &client, &response, picked, &all_formats, options);

        if let (Some(duration), Some(resolved_video_id)) = (
            result.duration,
            response
                .video_details
                .as_ref()
                .and_then(|d| d.video_id.as_deref()),
        ) {
            DurationCache::set(resolved_video_id, duration);
        }
        Self::report_format(providers, &result, selected_format, &response).await;

        SwiftyTubeLog::debug(&format!(
            "Result: title=\"{}\" author=\"{}\" itag={} quality={} bitrate={}",
            result.title.as_deref().unwrap_or("?"),
            result.author.as_deref().unwrap_or("?"),
            result.itag,
            result.audio_quality,
            result.bitrate
        ));

        Ok(result)
    }

    /// The result for the picked format: its stream URL with the web PoToken
    /// when the client takes one, the video's details and the best muxed stream.
    fn playback_result(
        video_id: &str,
        client: &YouTubeClient,
        response: &PlayerResponse,
        picked: Picked,
        all_formats: &[Format],
        options: &StreamResolveOptions,
    ) -> PlaybackResult {
        let pot = options
            .streaming_data_po_token
            .as_deref()
            .filter(|_| client.use_web_po_tokens);
        let mut final_stream_url = picked.stream_url;
        if let Some(pot) = pot {
            final_stream_url = Self::appending_po_token(&final_stream_url, pot);
            SwiftyTubeLog::debug("Appended &pot= to stream URL");
        }

        let video_details = response.video_details.as_ref();
        let muxed_format = FormatSelector::best_video_format(all_formats, options.video_quality);
        let muxed_stream_url = muxed_format
            .and_then(|f| f.url.as_deref())
            .filter(|u| !u.is_empty())
            .map(|url| match pot {
                Some(pot) => Self::appending_po_token(url, pot),
                None => url.to_string(),
            });

        let format = picked.format;
        let result = PlaybackResult {
            stream_url: final_stream_url,
            itag: format.itag.unwrap_or(0),
            mime_type: format.mime_type.clone().unwrap_or_default(),
            bitrate: format.bitrate.unwrap_or(0),
            audio_quality: format.audio_quality.clone().unwrap_or_default(),
            video_id: video_details
                .and_then(|d| d.video_id.clone())
                .unwrap_or_else(|| video_id.to_string()),
            title: video_details.and_then(|d| d.title.clone()),
            author: video_details.and_then(|d| d.author.clone()),
            duration: video_details
                .and_then(|d| d.length_seconds.as_deref())
                .and_then(|s| s.parse::<i64>().ok()),
            expires_in_seconds: response
                .streaming_data
                .as_ref()
                .and_then(|data| data.expires_in_seconds_value())
                .unwrap_or(0),
            client_name: client.client_name.to_string(),
            music_video_type: video_details.and_then(|d| d.music_video_type.clone()),
            has_video_content: picked.has_video_content,
            muxed_stream_url,
            muxed_width: muxed_format.and_then(|f| f.width),
            muxed_height: muxed_format.and_then(|f| f.height),
            loudness_db: response.loudness_db(Some(format)),
            is_live: false,
        };
        SwiftyTubeLog::debug(&format!(
            "musicVideoType={}",
            result.music_video_type.as_deref().unwrap_or("nil")
        ));
        result
    }

    /// A live stream's adaptive URLs serve one 5-second segment, so it plays from its HLS manifest:
    /// the audio rendition, or the whole manifest when it has none.
    async fn live_result(
        response: &PlayerResponse,
        video_id: &str,
        client: &YouTubeClient,
        inner_tube: &InnerTubeClient,
        options: &StreamResolveOptions,
    ) -> Result<PlaybackResult, StreamError> {
        if options.for_download {
            return Err(StreamError::Unplayable {
                reason: "Live streams can't be downloaded".into(),
            });
        }
        let streaming_data = response.streaming_data.as_ref();
        let manifest = streaming_data.and_then(|d| d.hls_manifest_url.as_deref());
        let Some((manifest, base_url)) =
            manifest.and_then(|m| Some((m, reqwest::Url::parse(m).ok()?)))
        else {
            SwiftyTubeLog::debug(&format!(
                "{} returned no HLS manifest for a live stream",
                client.client_name
            ));
            return Err(StreamError::NoSuitableFormat);
        };
        // Fetching the manifest also checks this client's URL works
        let playlist = HLSMultivariantPlaylist::fetch(manifest, inner_tube.session()).await?;
        let audio = HLSMultivariantPlaylist::best_audio_rendition(&playlist, &base_url);
        let has_video_content = HLSMultivariantPlaylist::variants(&playlist)
            .iter()
            .any(|v| v.height.unwrap_or(0) >= 480);
        let codec = audio.as_ref().and_then(|a| a.codec.as_deref());
        let mime_type = codec.map_or("application/x-mpegURL".to_string(), |codec| {
            format!("application/x-mpegURL; codecs=\"{codec}\"")
        });
        let details = response.video_details.as_ref();
        let result = PlaybackResult {
            stream_url: audio
                .as_ref()
                .map_or_else(|| manifest.to_string(), |a| a.uri.clone()),
            itag: 0,
            mime_type,
            bitrate: 0,
            audio_quality: String::new(),
            video_id: details
                .and_then(|d| d.video_id.clone())
                .unwrap_or_else(|| video_id.to_string()),
            title: details.and_then(|d| d.title.clone()),
            author: details.and_then(|d| d.author.clone()),
            duration: None,
            expires_in_seconds: streaming_data
                .and_then(|d| d.expires_in_seconds_value())
                .unwrap_or(0),
            client_name: client.client_name.to_string(),
            music_video_type: details.and_then(|d| d.music_video_type.clone()),
            has_video_content,
            muxed_stream_url: has_video_content.then(|| manifest.to_string()),
            muxed_width: None,
            muxed_height: None,
            loudness_db: None,
            is_live: true,
        };
        SwiftyTubeLog::debug(&format!(
            "Live stream: playing HLS {} title=\"{}\" author=\"{}\"",
            if audio.is_some() {
                "audio rendition"
            } else {
                "manifest"
            },
            result.title.as_deref().unwrap_or("?"),
            result.author.as_deref().unwrap_or("?")
        ));
        Ok(result)
    }

    /// The player.js signature timestamp, for clients that send one.
    async fn signature_timestamp(
        client: &YouTubeClient,
        providers: &StreamResolveProviders,
    ) -> Option<i64> {
        if !client.use_signature_timestamp {
            return None;
        }
        let provider = providers.signature_timestamp.as_ref()?;
        let signature_timestamp = provider().await;
        if let Some(sts) = signature_timestamp {
            SwiftyTubeLog::debug(&format!("Using signatureTimestamp={sts}"));
        }
        signature_timestamp
    }

    /// Fails unless the video is playable; clients that skip validation try
    /// the formats of a non-OK response anyway, and get its reason back.
    fn check_playability(
        response: &PlayerResponse,
        client: &YouTubeClient,
    ) -> Result<Option<String>, StreamError> {
        let Some(playability_status) = &response.playability_status else {
            return Err(StreamError::Unplayable {
                reason: "No playability status in response".into(),
            });
        };
        let status = playability_status.status.as_deref();
        if status == Some("OK") {
            SwiftyTubeLog::debug("Playable: status=OK");
            return Ok(None);
        }
        let reason = playability_status.reason.as_deref().unwrap_or("Unknown");
        // Tolerate non-OK clients that still return formats.
        if !client.skip_player_response_validation {
            SwiftyTubeLog::error(&format!(
                "Not playable: status={} reason={reason}",
                status.unwrap_or("?")
            ));
            return Err(StreamError::Unplayable {
                reason: reason.to_string(),
            });
        }
        SwiftyTubeLog::notice(&format!(
            "Status={} ({reason}) - attempting formats anyway",
            status.unwrap_or("?")
        ));
        Ok(Some(reason.to_string()))
    }

    /// The format to play: the caller's preferred one when still offered,
    /// else the download pick, else the best audio.
    fn select_format<'a>(
        adaptive_formats: &'a [Format],
        all_formats: &'a [Format],
        options: &StreamResolveOptions,
    ) -> Result<&'a Format, StreamError> {
        let fresh = options
            .preferred_format
            .as_ref()
            .and_then(|preferred| adaptive_formats.iter().find(|f| f.itag == preferred.itag));
        if let Some(fresh) = fresh {
            SwiftyTubeLog::debug(&format!(
                "Using preferred format itag={}",
                fresh.itag.unwrap_or(0)
            ));
            return Ok(fresh);
        }
        let download_format = options
            .for_download
            .then(|| {
                FormatSelector::best_download_format(all_formats, options.download_quality, 96000)
            })
            .flatten();
        if let Some(format) = download_format
            .or_else(|| FormatSelector::best_audio_format(all_formats, options.audio_quality))
        {
            return Ok(format);
        }
        let format_infos: Vec<String> = all_formats.iter().map(format_info).collect();
        SwiftyTubeLog::error(&format!(
            "No suitable format. Formats: {}",
            format_infos.join(", ")
        ));
        Err(StreamError::NoSuitableFormat)
    }

    /// The format's URL, deciphered through the providers when it has none.
    async fn stream_url(
        format: &Format,
        providers: &StreamResolveProviders,
    ) -> Result<String, StreamError> {
        if let Some(direct_url) = format.url.as_deref().filter(|u| !u.is_empty()) {
            SwiftyTubeLog::debug(&format!("Direct URL: {}...", prefix(direct_url, 120)));
            return Ok(direct_url.to_string());
        }
        let Some(cipher_text) = format.signature_cipher.as_ref().or(format.cipher.as_ref()) else {
            return Err(StreamError::NoStreamUrl);
        };
        SwiftyTubeLog::debug("Format requires cipher deobfuscation");
        let (Some(cipher_url), Some(player_js)) = (&providers.cipher_url, &providers.player_js)
        else {
            return Err(StreamError::NoStreamUrl);
        };
        let player_js_content = player_js().await?;
        let url = cipher_url(cipher_text.clone(), player_js_content).await?;
        SwiftyTubeLog::debug(&format!("Resolved cipher URL: {}...", prefix(&url, 120)));
        Ok(url)
    }

    /// Hands the resolved format to the app's persist hook, when there is one.
    async fn report_format(
        providers: &StreamResolveProviders,
        result: &PlaybackResult,
        format: &Format,
        response: &PlayerResponse,
    ) {
        let Some(handler) = &providers.resolved_format_handler else {
            return;
        };
        handler(ResolvedFormatInfo {
            video_id: result.video_id.clone(),
            itag: result.itag,
            mime_type: result.mime_type.clone(),
            codecs: format.codec(),
            bitrate: result.bitrate,
            content_length: format
                .content_length
                .as_deref()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
            loudness_db: result.loudness_db,
            playback_url: response
                .playback_tracking
                .as_ref()
                .and_then(|t| t.videostats_playback_url.as_ref())
                .and_then(|u| u.base_url.clone()),
        })
        .await;
    }

    /// Query-escape incl. +, =, &, /. Swift keeps only `.alphanumerics` unescaped.
    pub fn encode_query_value(value: &str) -> String {
        value
            .bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() {
                    (b as char).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect()
    }

    /// Appends the po_token with the right separator (cipher-resolved URLs
    /// don't always carry a query string).
    pub fn appending_po_token(url: &str, pot: &str) -> String {
        let separator = if url.contains('?') { '&' } else { '?' };
        format!("{url}{separator}pot={}", Self::encode_query_value(pot))
    }

    /// 1 KiB Range GET check, at the stream's end: ANDROID_VR URLs can serve only the first minute,
    /// which no player can open. Swift default: `range: None`.
    pub async fn validate_stream(
        url: &str,
        session: &Session,
        range: Option<&str>,
        on_stream_rejection: Option<&Arc<dyn Fn() -> BoxFuture<()> + Send + Sync>>,
    ) -> bool {
        Self::check_stream(url, session, range, on_stream_rejection).await == StreamCheck::Opens
    }

    /// The same check, telling a URL googlevideo refused from one it never answered for
    pub async fn check_stream(
        url: &str,
        session: &Session,
        range: Option<&str>,
        on_stream_rejection: Option<&Arc<dyn Fn() -> BoxFuture<()> + Send + Sync>>,
    ) -> StreamCheck {
        let checked = range
            .map(str::to_string)
            .or_else(|| Self::tail_range(url, 1024))
            .unwrap_or_else(|| "bytes=0-1023".to_string());
        let Ok(url) = reqwest::Url::parse(url) else {
            SwiftyTubeLog::error("Invalid URL for validation");
            return StreamCheck::Refused { status: 0 };
        };

        let mut request = reqwest::Request::new(reqwest::Method::GET, url);
        request
            .headers_mut()
            .insert("Range", checked.parse().expect("valid header"));

        let response =
            match tokio::time::timeout(Duration::from_secs(5), HttpClient::data(request, session))
                .await
            {
                Ok(Ok(response)) => response,
                Ok(Err(error)) => {
                    SwiftyTubeLog::error(&format!("Range validation failed: {error}"));
                    return StreamCheck::Unreachable;
                }
                Err(_) => {
                    SwiftyTubeLog::error("Range validation failed: timed out");
                    return StreamCheck::Unreachable;
                }
            };
        let valid = (200..=299).contains(&response.status);
        if !valid {
            SwiftyTubeLog::debug(&format!(
                "Range validation: status={} valid=false",
                response.status
            ));
        }
        if response.status == 403
            && let Some(on_stream_rejection) = on_stream_rejection
        {
            on_stream_rejection().await;
        }
        if valid {
            StreamCheck::Opens
        } else {
            StreamCheck::Refused {
                status: response.status,
            }
        }
    }

    /// Range covering the last KiB of a stream longer than about 1 MB, or
    /// None for shorter streams. Signed out, googlevideo serves a web-client
    /// URL past roughly the first MB only when it accepts the GVS PoToken,
    /// and mpv's open-ended first request (`bytes=0-`) gets 403 otherwise,
    /// so a `bytes=0-1023` check alone passes URLs that will not play.
    /// `minimum_length`: Swift default 1_100_000.
    pub fn tail_range(url: &str, minimum_length: i64) -> Option<String> {
        let url = reqwest::Url::parse(url).ok()?;
        let clen: i64 = url
            .query_pairs()
            .find(|(name, _)| name == "clen")?
            .1
            .parse()
            .ok()?;
        (clen > minimum_length).then(|| format!("bytes={}-{}", clen - 1024, clen - 1))
    }
}

/// What a stream URL's Range check found
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamCheck {
    Opens,
    /// googlevideo answered and refused it (status 0: not a valid URL)
    Refused {
        status: u16,
    },
    /// No answer: offline or timed out
    Unreachable,
}

fn prefix(s: &str, n: usize) -> &str {
    s.char_indices().nth(n).map_or(s, |(i, _)| &s[..i])
}

/// Whether the response carries real video (480p or more); logs what it saw.
fn has_video_content(formats: &[Format]) -> bool {
    let max_video_height = formats.iter().filter_map(|f| f.height).max().unwrap_or(0);
    let has_video_content = max_video_height >= 480;
    SwiftyTubeLog::debug(&format!(
        "hasVideoContent={has_video_content} (maxVideoHeight={max_video_height}, video formats: {})",
        formats.iter().filter(|f| f.width.is_some()).count()
    ));
    has_video_content
}

/// One format as the "no suitable format" log lists it.
fn format_info(f: &Format) -> String {
    format!(
        "itag={} mime={} audio={} url={} cipher={}",
        f.itag.unwrap_or(0),
        f.mime_type.as_deref().unwrap_or("?"),
        f.audio_channels.is_some(),
        f.url.is_some(),
        f.signature_cipher.is_some() || f.cipher.is_some()
    )
}

/// The format `resolve` picked, with its playable URL.
struct Picked<'a> {
    format: &'a Format,
    stream_url: String,
    has_video_content: bool,
}
