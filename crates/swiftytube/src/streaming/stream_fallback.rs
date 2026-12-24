use std::pin::pin;
use std::time::Duration;

use super::client_fallback_chain::{ClientFallbackChain, FallbackClient, needs_visitor_data};
use super::client_health::ChainProgress;
use super::format_selector::FormatSelector;
use super::playback_quality::{AudioQuality, VideoQuality};
use super::playback_result::PlaybackResult;
use super::player_request_options::PlayerRequestOptions;
use super::player_response::{Format, PlayerResponse};
use super::stream_cache::StreamCache;
use super::stream_error::StreamError;
use super::stream_resolver::{
    StreamCheck, StreamResolveOptions, StreamResolveProviders, StreamResolver,
};
use crate::core::swiftytube_log::SwiftyTubeLog;
use crate::core::youtube_client::YouTubeClient;
use crate::networking::http_client::Session;
use crate::networking::inner_tube_client::{InnerTubeClient, PlayerArgs};
use crate::po_token::po_token_result::PoTokenResult;

/// How long the TV app may take after the chain already has a stream.
const TV_UPGRADE_GRACE: Duration = Duration::from_secs(2);
/// How long it may take when it's the only stream left.
const TV_ONLY_LIMIT: Duration = Duration::from_secs(20);

/// Loop behavior for `StreamFallback::resolve_first_valid`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FallbackPolicy {
    /// Return a fresh cache entry, no network.
    pub use_cache: bool,
    /// Store hits in the cache.
    pub store_in_cache: bool,
    /// Validate URLs (honor `skip_validation`).
    pub validate_streams: bool,
    /// Expired-cache fallback on total failure.
    pub expired_cache_fallback: bool,
    /// Prefer AAC, keep first non-AAC aside.
    pub prefer_aac: bool,
}

impl FallbackPolicy {
    /// Playback: cache, validate, expired-cache fallback.
    pub const PLAYBACK: Self = Self {
        use_cache: true,
        store_in_cache: true,
        validate_streams: true,
        expired_cache_fallback: true,
        prefer_aac: false,
    };

    /// Download: no cache, validate, AAC preferred with non-AAC fallback.
    pub const DOWNLOAD: Self = Self {
        use_cache: false,
        store_in_cache: false,
        validate_streams: true,
        expired_cache_fallback: false,
        prefer_aac: true,
    };

    /// Whether a hit goes into the cache (never with the AAC preference).
    fn caches_hits(self) -> bool {
        !self.prefer_aac && self.store_in_cache
    }
}

/// What to resolve, in what order, how to behave.
#[derive(Clone, Debug)]
pub struct StreamResolveRequest {
    pub video_id: String,
    pub chain: Vec<FallbackClient>,
    pub options: StreamResolveOptions,
    pub policy: FallbackPolicy,
}

impl StreamResolveRequest {
    /// Playback request for a video.
    pub fn playback(video_id: impl Into<String>, options: StreamResolveOptions) -> Self {
        Self {
            video_id: video_id.into(),
            chain: ClientFallbackChain::preferred(),
            options,
            policy: FallbackPolicy::PLAYBACK,
        }
    }

    /// Download request for a video.
    pub fn download(video_id: impl Into<String>, options: StreamResolveOptions) -> Self {
        Self {
            video_id: video_id.into(),
            chain: ClientFallbackChain::for_download(),
            options: StreamResolveOptions {
                for_download: true,
                ..options
            },
            policy: FallbackPolicy::DOWNLOAD,
        }
    }
}

/// Muxed URL or video+audio pair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VideoStream {
    Muxed(String),
    Split {
        video: String,
        audio: String,
        duration: Option<i64>,
    },
    Hls(String),
}

/// Shared fallback loops (player wiring stays in apps).
pub struct StreamFallback;

impl StreamFallback {
    /// First valid stream across the chain. PoTokens minted lazily.
    /// `cache`: Swift default `.shared`.
    pub async fn resolve_first_valid(
        request: &StreamResolveRequest,
        inner_tube: &InnerTubeClient,
        cache: &StreamCache,
        providers: &StreamResolveProviders,
    ) -> Result<PlaybackResult, StreamError> {
        let fresh = request
            .policy
            .use_cache
            .then(|| cache.get(&request.video_id));
        if let Some(cached) = fresh.flatten() {
            // A TV sign-in's stream plays only while that sign-in lasts.
            if !cache.is_signed_in_tv(&request.video_id)
                || Self::tv_token(request, providers).await.is_some()
            {
                return Ok(cached);
            }
            cache.remove(&request.video_id);
        }

        // With a TV sign-in the TV app is asked alongside the chain: a Premium
        // account can get better audio there.
        let generation = cache.signed_in_generation();
        let mut chain = pin!(Self::resolve_chain(request, inner_tube, cache, providers));
        let mut tv = pin!(Self::tv_stream(request, inner_tube, providers));
        let mut tv_answer = None;
        let chain = loop {
            tokio::select! {
                result = &mut chain => break result,
                answer = &mut tv, if tv_answer.is_none() => tv_answer = Some(answer),
            }
        };
        let limit = match chain {
            Ok(_) => TV_UPGRADE_GRACE,
            Err(_) => TV_ONLY_LIMIT,
        };
        let upgrade = match tv_answer {
            Some(answer) => answer,
            None => (tokio::time::timeout(limit, tv).await).unwrap_or_default(),
        };
        match (upgrade, chain) {
            (Some(tv), chain) if chain.as_ref().map_or(true, |it| tv.bitrate > it.bitrate) => {
                SwiftyTubeLog::notice(&format!(
                    "TV sign-in stream chosen: itag {} at {} kbps",
                    tv.itag,
                    tv.bitrate / 1000
                ));
                if request.policy.store_in_cache {
                    cache.set_signed_in(&request.video_id, tv.clone(), generation);
                }
                Ok(tv)
            }
            (_, chain) => chain,
        }
    }

    /// The token, for songs the TV app can play at the quality asked for.
    async fn tv_token(
        request: &StreamResolveRequest,
        providers: &StreamResolveProviders,
    ) -> Option<String> {
        let source = providers.tv_access_token.as_ref()?;
        let can_play = !request.options.for_download
            && matches!(
                request.options.audio_quality,
                AudioQuality::Auto | AudioQuality::High
            )
            && (request.chain.iter()).any(|entry| entry.client == YouTubeClient::TV_HTML5);
        if can_play { source().await } else { None }
    }

    /// The TV app's stream for the signed-in account, or None when signed out
    /// or it has none that opens.
    async fn tv_stream(
        request: &StreamResolveRequest,
        inner_tube: &InnerTubeClient,
        providers: &StreamResolveProviders,
    ) -> Option<PlaybackResult> {
        let options = StreamResolveOptions {
            tv_access_token: Some(Self::tv_token(request, providers).await?),
            ..request.options.clone()
        };
        let client = YouTubeClient::TV_HTML5;
        let resolved =
            StreamResolver::resolve(&request.video_id, client, inner_tube, &options, providers);
        let result = (resolved.await)
            .inspect_err(|error| {
                SwiftyTubeLog::debug(&format!("TV sign-in stream unavailable: {error}"));
            })
            .ok()?;
        let session = Session::shared();
        let opens = !request.policy.validate_streams
            || StreamResolver::validate_stream(&result.stream_url, &session, None, None).await;
        opens.then_some(result)
    }

    /// The fallback chain itself, first valid URL wins.
    async fn resolve_chain(
        request: &StreamResolveRequest,
        inner_tube: &InnerTubeClient,
        cache: &StreamCache,
        providers: &StreamResolveProviders,
    ) -> Result<PlaybackResult, StreamError> {
        // ponytail: Swift starts minting in a Task before the loop; here the
        // token is minted when the first token client is reached, then reused.
        // Spawn it ahead when a real PoToken generator exists.
        let mut minted: Option<Option<PoTokenResult>> = None;

        // Direct clients need visitor data: VISIONOS returns no streams
        // without it and its replies never carry one, so an unprimed guest
        // would fall through to WEB_REMIX on every song.
        if needs_visitor_data(&request.chain) {
            inner_tube.prime_visitor_data().await;
        }

        let mut last_error = None;
        let mut non_aac_fallback: Option<PlaybackResult> = None;
        let mut progress = ChainProgress::new(&inner_tube.retired_clients);
        let failing = &inner_tube.failing_clients;

        for entry in &failing.ordered(&request.chain) {
            if progress.should_skip(&entry.client) {
                continue;
            }
            let tried = Self::try_client(
                request,
                entry,
                inner_tube,
                providers,
                &mut minted,
                &mut progress,
            )
            .await;
            let result = match tried {
                Ok(result) => result,
                Err(error) => {
                    last_error = Some(error);
                    continue;
                }
            };
            let Some(result) =
                Self::aac_or_set_aside(request.policy, result, &mut non_aac_fallback)
            else {
                continue;
            };
            if request.policy.caches_hits() {
                cache.set(&request.video_id, result.clone());
            }
            return Ok(result);
        }

        // The bot check is the reason, not what the last client said.
        let bot_check = progress
            .bot_check
            .map(|reason| StreamError::Unplayable { reason });
        Self::after_chain_failed(request, cache, non_aac_fallback, bot_check.or(last_error))
    }

    /// One client's stream, once it passes validation. A failed request is
    /// noted in `progress`, which may retire the client.
    async fn try_client(
        request: &StreamResolveRequest,
        entry: &FallbackClient,
        inner_tube: &InnerTubeClient,
        providers: &StreamResolveProviders,
        minted: &mut Option<Option<PoTokenResult>>,
        progress: &mut ChainProgress<'_>,
    ) -> Result<PlaybackResult, StreamError> {
        let failing = &inner_tube.failing_clients;
        let options = Self::entry_options(request, entry, providers, minted).await;
        let resolved = StreamResolver::resolve(
            &request.video_id,
            entry.client,
            inner_tube,
            &options,
            providers,
        )
        .await;
        let result = resolved.inspect_err(|error| {
            SwiftyTubeLog::error(&format!("{} failed: {error}", entry.client.client_name));
            progress.note(error, &entry.client, Some(failing));
        })?;
        if !Self::passes_validation(request, entry, &result, inner_tube, providers).await {
            return Err(StreamError::ValidationFailed(result.client_name));
        }
        failing.succeeded(&entry.client);
        Ok(result)
    }

    /// The request's options for one client, with the web PoToken when the
    /// client takes one; the token is minted on first use, then reused.
    async fn entry_options(
        request: &StreamResolveRequest,
        entry: &FallbackClient,
        providers: &StreamResolveProviders,
        minted: &mut Option<Option<PoTokenResult>>,
    ) -> StreamResolveOptions {
        let mut options = request.options.clone();
        let provider = providers.po_token_provider.as_ref();
        let Some(provider) = provider.filter(|_| entry.client.use_web_po_tokens) else {
            return options;
        };
        if minted.is_none() {
            *minted = Some(provider(request.video_id.clone()).await);
        }
        if let Some(Some(token)) = minted {
            options.po_token = Some(token.player_request_po_token.clone());
            options.streaming_data_po_token = Some(token.streaming_data_po_token.clone());
        }
        options
    }

    /// Whether the stream URL answers a range request, when the policy and
    /// the client ask for validation. A web client that skips validation still
    /// gets its last KiB checked (`tail_range`).
    async fn passes_validation(
        request: &StreamResolveRequest,
        entry: &FallbackClient,
        result: &PlaybackResult,
        inner_tube: &InnerTubeClient,
        providers: &StreamResolveProviders,
    ) -> bool {
        if !request.policy.validate_streams {
            return true;
        }
        if entry.skip_validation {
            let tail = StreamResolver::tail_range(&result.stream_url, 1_100_000);
            let Some(tail) = tail.filter(|_| entry.client.use_web_po_tokens) else {
                return true;
            };
            // Not a cipher failure, so no on_stream_rejection.
            let valid = StreamResolver::validate_stream(
                &result.stream_url,
                &Session::shared(),
                Some(&tail),
                None,
            )
            .await;
            if !valid {
                SwiftyTubeLog::notice(&format!(
                    "{} stream stops after the first MB (PoToken not accepted)",
                    result.client_name
                ));
            }
            return valid;
        }
        let check = StreamResolver::check_stream(
            &result.stream_url,
            &Session::shared(),
            None,
            providers.on_stream_rejection.as_ref(),
        )
        .await;
        let valid = check == StreamCheck::Opens;
        if !valid {
            inner_tube
                .failing_clients
                .failed_after(&entry.client, check);
            SwiftyTubeLog::debug(&format!(
                "{} Range validation failed, trying next",
                result.client_name
            ));
        }
        valid
    }

    /// The result, unless the policy wants AAC and it is not: then it is kept
    /// aside as the fallback (the first one only) and None is returned.
    fn aac_or_set_aside(
        policy: FallbackPolicy,
        result: PlaybackResult,
        non_aac_fallback: &mut Option<PlaybackResult>,
    ) -> Option<PlaybackResult> {
        let mime = result.mime_type.to_lowercase();
        if !policy.prefer_aac || mime.contains("mp4a") || mime.contains("aac") {
            return Some(result);
        }
        SwiftyTubeLog::debug(&format!(
            "{} returned non-AAC ({})",
            result.client_name, result.mime_type
        ));
        non_aac_fallback.get_or_insert(result);
        None
    }

    /// What is left once every client failed: the non-AAC fallback, then an
    /// expired cache entry, then the last error.
    fn after_chain_failed(
        request: &StreamResolveRequest,
        cache: &StreamCache,
        non_aac_fallback: Option<PlaybackResult>,
        last_error: Option<StreamError>,
    ) -> Result<PlaybackResult, StreamError> {
        if request.policy.prefer_aac
            && let Some(fallback) = non_aac_fallback
        {
            SwiftyTubeLog::debug(&format!(
                "No AAC stream found - falling back to {}",
                fallback.mime_type
            ));
            return Ok(fallback);
        }

        if request.policy.expired_cache_fallback
            && let Some(expired) = cache.get_expired(&request.video_id)
        {
            SwiftyTubeLog::notice(&format!(
                "All clients failed for {}, falling back to expired cache",
                request.video_id
            ));
            return Ok(expired);
        }
        Err(last_error.unwrap_or(StreamError::AllClientsFailed))
    }

    /// Muxed URL or split pair. Fails with `NoSuitableFormat`.
    pub async fn resolve_video(
        request: &StreamResolveRequest,
        inner_tube: &InnerTubeClient,
        providers: &StreamResolveProviders,
    ) -> Result<VideoStream, StreamError> {
        let mut last_error = None;
        let mut progress = ChainProgress::new(&inner_tube.retired_clients);
        let failing = &inner_tube.failing_clients;
        if needs_visitor_data(&request.chain) {
            inner_tube.prime_visitor_data().await;
        }

        for entry in &failing.ordered(&request.chain) {
            if progress.should_skip(&entry.client) {
                continue;
            }
            match Self::resolve_video_with(request, entry, inner_tube, providers).await {
                Ok(Some(stream)) => {
                    failing.succeeded(&entry.client);
                    return Ok(stream);
                }
                Ok(None) => {}
                Err(error) => {
                    SwiftyTubeLog::error(&format!(
                        "Video resolution failed for {}: {error}",
                        entry.client.client_name
                    ));
                    progress.note(&error, &entry.client, Some(failing));
                    last_error = Some(error);
                }
            }
        }

        Err(last_error.unwrap_or(StreamError::NoSuitableFormat))
    }

    /// One client of `resolve_video` (Swift's loop body). Ok(None): try the next client.
    async fn resolve_video_with(
        request: &StreamResolveRequest,
        entry: &FallbackClient,
        inner_tube: &InnerTubeClient,
        providers: &StreamResolveProviders,
    ) -> Result<Option<VideoStream>, StreamError> {
        let signature_timestamp = match &providers.signature_timestamp {
            Some(provider) if entry.client.use_signature_timestamp => provider().await,
            _ => None,
        };

        let response: PlayerResponse = inner_tube
            .player_response(PlayerArgs {
                video_id: request.video_id.clone(),
                client: Some(entry.client),
                options: PlayerRequestOptions {
                    signature_timestamp,
                    po_token: request.options.po_token.clone(),
                    tv_access_token: None,
                },
                ..PlayerArgs::default()
            })
            .await?;

        check_video_playability(&response)?;
        let Some(streaming_data) = &response.streaming_data else {
            return Err(StreamError::NoStreams);
        };

        // Keep HLS as a fallback. VOD responses can expose both an
        // HLS manifest and direct formats; direct URLs start much
        // faster in embedded players. Live responses often expose
        // only HLS, so it remains available below.
        let hls_url = streaming_data.hls_manifest_url.clone();

        let all_formats: Vec<Format> = streaming_data
            .formats
            .iter()
            .chain(&streaming_data.adaptive_formats)
            .flatten()
            .cloned()
            .collect();

        if let Some(muxed_url) = FormatSelector::best_video_format(&all_formats, VideoQuality::Auto)
            .and_then(|f| f.url.clone())
        {
            return Ok(Some(VideoStream::Muxed(muxed_url)));
        }

        let split = Self::split_stream(request, &response, &all_formats, providers).await;
        if let Ok(Some(stream)) = split {
            return Ok(Some(stream));
        }
        if let Some(hls_url) = hls_url.filter(|u| !u.is_empty()) {
            return Ok(Some(VideoStream::Hls(hls_url)));
        }
        // Swift keeps the split error as `lastError` and moves on.
        split
    }

    /// The best video-only and audio pair. Ok(None) when either is missing;
    /// Err when the audio URL cannot be resolved.
    async fn split_stream(
        request: &StreamResolveRequest,
        response: &PlayerResponse,
        all_formats: &[Format],
        providers: &StreamResolveProviders,
    ) -> Result<Option<VideoStream>, StreamError> {
        let video_url =
            FormatSelector::best_video_only_format(all_formats).and_then(|f| f.url.clone());
        let audio = FormatSelector::best_audio_format(all_formats, request.options.audio_quality);
        let (Some(video), Some(audio)) = (video_url, audio) else {
            return Ok(None);
        };
        let audio = Self::resolve_format_url(audio, providers).await?;
        let duration = response
            .video_details
            .as_ref()
            .and_then(|d| d.length_seconds.as_deref())
            .and_then(|s| s.parse().ok());
        Ok(Some(VideoStream::Split {
            video,
            audio,
            duration,
        }))
    }

    /// Resolves a single format's stream URL, going through the cipher if needed.
    pub async fn resolve_format_url(
        format: &Format,
        providers: &StreamResolveProviders,
    ) -> Result<String, StreamError> {
        if let Some(url) = format.url.as_deref().filter(|u| !u.is_empty()) {
            return Ok(url.to_string());
        }
        let cipher_text = format.signature_cipher.as_ref().or(format.cipher.as_ref());
        if let (Some(cipher_text), Some(cipher_url), Some(player_js)) =
            (cipher_text, &providers.cipher_url, &providers.player_js)
        {
            let player_js = player_js().await?;
            return Ok(cipher_url(cipher_text.clone(), player_js).await?);
        }
        Err(StreamError::NoStreamUrl)
    }

    /// mpv EDL for separate DASH tracks.
    pub fn combine_video_and_audio(
        video_url: &str,
        audio_url: &str,
        duration: Option<i64>,
    ) -> String {
        let length_param = duration.map_or(String::new(), |d| format!(",length={d}"));
        let video = format!("%{}%{video_url}{length_param}", video_url.len());
        let audio = format!("%{}%{audio_url}{length_param}", audio_url.len());
        format!(
            "edl://!new_stream;!no_clip;!no_chapters;{video};!new_stream;!no_clip;!no_chapters;{audio}"
        )
    }
}

/// Fails with the response's reason when its status is set and not OK.
fn check_video_playability(response: &PlayerResponse) -> Result<(), StreamError> {
    let status = response.playability_status.as_ref();
    let Some(status_text) = status
        .and_then(|s| s.status.as_deref())
        .filter(|s| *s != "OK")
    else {
        return Ok(());
    };
    let reason = status
        .and_then(|s| s.reason.clone())
        .unwrap_or_else(|| status_text.to_string());
    Err(StreamError::Unplayable { reason })
}
