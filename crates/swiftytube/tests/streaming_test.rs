//! Port of the Dart `test/swiftytube/streaming_test.dart`, plus `fetch_duration`.

use swiftytube::auth::auth_state::AuthState;
use swiftytube::core::swiftytube_config::SwiftyTubeConfig;
use swiftytube::core::youtube_client::YouTubeClient;
use swiftytube::networking::http_client::{HttpResponse, Session};
use swiftytube::networking::inner_tube_client::InnerTubeClient;
use swiftytube::streaming::client_fallback_chain::ClientFallbackChain;
use swiftytube::streaming::duration_cache::DurationCache;
use swiftytube::streaming::format_selector::FormatSelector;
use swiftytube::streaming::playback_quality::{AudioQuality, DownloadQuality, VideoQuality};
use swiftytube::streaming::playback_result::PlaybackResult;
use swiftytube::streaming::player_response::{Format, PlayerResponse};
use swiftytube::streaming::stream_cache::StreamCache;
use swiftytube::streaming::stream_fallback::StreamFallback;
use swiftytube::streaming::stream_resolver::{
    StreamCheck, StreamResolveOptions, StreamResolveProviders, StreamResolver,
};

/// Anonymized VISIONOS /player response ("Beat It", art track): URLs replaced, no visitorData.
fn fixture_text() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../fixtures/player_visionos.json"
    ))
    .unwrap()
}

fn fixture() -> PlayerResponse {
    serde_json::from_slice(&fixture_text()).unwrap()
}

fn mocked_inner_tube() -> InnerTubeClient {
    let body = fixture_text();
    let session = Session::mock(move |_| HttpResponse {
        status: 200,
        data: body.clone(),
        ..HttpResponse::default()
    });
    InnerTubeClient::with_session(SwiftyTubeConfig::music(), AuthState::guest(), session)
}

fn muxed(itag: i64, width: i64, height: i64, mime_type: &str) -> Format {
    Format {
        itag: Some(itag),
        width: Some(width),
        height: Some(height),
        audio_channels: Some(2),
        mime_type: Some(mime_type.into()),
        url: Some("u".into()),
        ..Format::default()
    }
}

#[test]
fn parses_a_real_visionos_response() {
    let response = fixture();
    assert!(response.is_playable());
    let details = response.video_details.as_ref().unwrap();
    assert_eq!(details.video_id.as_deref(), Some("WlTlUseVt7E"));
    assert_eq!(details.length_seconds.as_deref(), Some("258"));
    let streaming = response.streaming_data.as_ref().unwrap();
    assert_eq!(streaming.expires_in_seconds_value(), Some(21540));
    let audio = streaming
        .adaptive_formats
        .as_ref()
        .unwrap()
        .iter()
        .find(|f| f.itag == Some(251))
        .unwrap();
    assert!(audio.is_audio_only());
    assert_eq!(audio.codec(), "opus");
    assert_eq!(audio.audio_quality.as_deref(), Some("AUDIO_QUALITY_MEDIUM"));
    assert!((audio.loudness_db.unwrap() - 4.44).abs() < 0.01);
    assert!(audio.url.as_deref().unwrap().starts_with("https://"));
    let tracking = response.playback_tracking.as_ref().unwrap();
    assert!(
        tracking
            .videostats_playback_url
            .as_ref()
            .unwrap()
            .base_url
            .is_some()
    );
}

#[test]
fn codec_falls_back_to_the_mime_type_without_codecs() {
    let format = Format {
        mime_type: Some("audio/mp4".into()),
        ..Format::default()
    };
    assert_eq!(format.codec(), "audio/mp4");
    assert_eq!(Format::default().codec(), "");
}

#[test]
fn a_field_with_the_wrong_json_type_fails_like_a_swift_decode() {
    let result =
        serde_json::from_str::<PlayerResponse>(r#"{"videoDetails":{"lengthSeconds":258}}"#);
    assert!(result.is_err());
}

#[test]
fn best_audio_prefers_quality_tier_then_opus_over_aac() {
    let formats = fixture().streaming_data.unwrap().adaptive_formats.unwrap();
    let itag = |q| FormatSelector::best_audio_format(&formats, q).and_then(|f| f.itag);
    assert_eq!(itag(AudioQuality::Auto), Some(251));
    assert_eq!(itag(AudioQuality::Low), Some(250));
    // No HIGH tier in this response: falls back to the best available.
    assert_eq!(itag(AudioQuality::High), Some(251));
}

#[test]
fn download_prefers_aac_standard_caps_bitrate_and_picks_the_smallest() {
    let formats = fixture().streaming_data.unwrap().adaptive_formats.unwrap();
    let itag = |q| FormatSelector::best_download_format(&formats, q, 96000).and_then(|f| f.itag);
    assert_eq!(itag(DownloadQuality::High), Some(140));
    assert_eq!(itag(DownloadQuality::Standard), Some(139));
}

#[test]
fn falls_back_to_muxed_formats_when_no_audio_only_exists() {
    let formats = [
        muxed(18, 640, 360, "video/mp4; codecs=\"avc1, mp4a\""),
        muxed(22, 1280, 720, "video/mp4; codecs=\"avc1, mp4a\""),
    ];
    let best = FormatSelector::best_audio_format(&formats, AudioQuality::Auto);
    assert_eq!(best.and_then(|f| f.itag), Some(18));
    let video_only = [Format {
        itag: Some(1),
        width: Some(1),
        ..Format::default()
    }];
    assert!(FormatSelector::best_audio_format(&video_only, AudioQuality::Auto).is_none());
}

#[test]
fn video_picks_highest_muxed_capped_by_preference() {
    let formats = [
        muxed(18, 640, 360, "video/mp4"),
        muxed(22, 1280, 720, "video/mp4"),
    ];
    let itag = |q| FormatSelector::best_video_format(&formats, q).and_then(|f| f.itag);
    assert_eq!(itag(VideoQuality::Auto), Some(22));
    assert_eq!(itag(VideoQuality::P480), Some(18));
    // Nothing at or below 240: smallest above it.
    assert_eq!(itag(VideoQuality::P240), Some(18));
}

#[test]
fn video_only_prefers_h264() {
    let formats = fixture().streaming_data.unwrap().adaptive_formats.unwrap();
    let video_only = FormatSelector::best_video_only_format(&formats).unwrap();
    assert!(video_only.codec().starts_with("avc"));
    assert!(video_only.audio_channels.is_none());
}

#[test]
fn appending_po_token_escapes_everything_but_alphanumerics() {
    assert_eq!(
        StreamResolver::appending_po_token("https://x/v?a=1", "a+b/c="),
        "https://x/v?a=1&pot=a%2Bb%2Fc%3D"
    );
    assert_eq!(
        StreamResolver::appending_po_token("https://x/v", "ab"),
        "https://x/v?pot=ab"
    );
}

#[tokio::test]
async fn resolve_picks_the_best_audio_from_a_mocked_player() {
    let inner_tube = mocked_inner_tube();
    let result = StreamResolver::resolve(
        "WlTlUseVt7E",
        YouTubeClient::VISION_OS,
        &inner_tube,
        &StreamResolveOptions::default(),
        &StreamResolveProviders::none(),
    )
    .await
    .unwrap();
    assert_eq!(result.itag, 251);
    assert_eq!(result.client_name, "VISIONOS");
    assert_eq!(result.duration, Some(258));
    assert!(result.has_video_content);
    assert!((result.loudness_db.unwrap() - 4.44).abs() < 0.01);
    assert_eq!(DurationCache::get("WlTlUseVt7E"), Some(258));
}

#[tokio::test]
async fn resolve_for_download_appends_the_po_token_and_reports_the_format() {
    use std::sync::{Arc, Mutex};
    let inner_tube = mocked_inner_tube();
    let reported = Arc::new(Mutex::new(None));
    let sink = reported.clone();
    let providers = StreamResolveProviders {
        signature_timestamp: Some(Arc::new(|| Box::pin(async { Some(20000) }))),
        resolved_format_handler: Some(Arc::new(move |info| {
            *sink.lock().unwrap() = Some(info);
            Box::pin(async {})
        })),
        ..StreamResolveProviders::none()
    };
    let options = StreamResolveOptions {
        for_download: true,
        download_quality: DownloadQuality::High,
        streaming_data_po_token: Some("p+t".into()),
        ..StreamResolveOptions::default()
    };
    let result = StreamResolver::resolve(
        "WlTlUseVt7E",
        YouTubeClient::WEB_REMIX,
        &inner_tube,
        &options,
        &providers,
    )
    .await
    .unwrap();
    assert_eq!(result.itag, 140);
    assert!(
        result.stream_url.ends_with("pot=p%2Bt"),
        "{}",
        result.stream_url
    );
    assert_eq!(result.client_name, "WEB_REMIX");
    let info = reported.lock().unwrap().clone().unwrap();
    assert_eq!(info.itag, 140);
    assert_eq!(info.video_id, "WlTlUseVt7E");
    assert!(info.content_length > 0);
    assert!(info.codecs.starts_with("mp4a"), "{}", info.codecs);
    assert!(info.playback_url.is_some());

    // A preferred format still in the response wins over the download pick.
    let preferred = StreamResolveOptions {
        preferred_format: Some(Format {
            itag: Some(251),
            ..Format::default()
        }),
        ..options
    };
    let result = StreamResolver::resolve(
        "WlTlUseVt7E",
        YouTubeClient::VISION_OS,
        &inner_tube,
        &preferred,
        &StreamResolveProviders::none(),
    )
    .await
    .unwrap();
    assert_eq!(result.itag, 251);
    // VISIONOS takes no web PoToken.
    assert!(!result.stream_url.contains("pot="));
}

#[tokio::test]
async fn resolve_duration_reads_length_seconds_and_caches_it() {
    let inner_tube = mocked_inner_tube();
    assert_eq!(inner_tube.fetch_duration("WlTlUseVt7E").await.unwrap(), 258);
    assert_eq!(inner_tube.resolve_duration("WlTlUseVt7E").await, Some(258));
}

#[test]
fn preferred_chain_mirrors_swift_order() {
    let names: Vec<&str> = ClientFallbackChain::preferred()
        .iter()
        .map(|e| e.client.client_name)
        .collect();
    assert_eq!(
        names,
        [
            "VISIONOS",
            "ANDROID_VR",
            "ANDROID_VR",
            "ANDROID_VR",
            "TVHTML5_SIMPLY_EMBEDDED_PLAYER",
            "IOS",
            "TVHTML5",
            "ANDROID",
            "WEB_REMIX",
        ]
    );
}

#[test]
fn edl_combines_tracks_with_byte_lengths() {
    assert_eq!(
        StreamFallback::combine_video_and_audio("v", "aa", Some(3)),
        "edl://!new_stream;!no_clip;!no_chapters;%1%v,length=3;!new_stream;!no_clip;!no_chapters;%2%aa,length=3"
    );
}

#[test]
fn stream_cache_tolerates_an_absurd_expiry() {
    let result = PlaybackResult {
        stream_url: "https://x".into(),
        itag: 140,
        mime_type: "audio/mp4".into(),
        bitrate: 0,
        audio_quality: String::new(),
        video_id: "abcdefghijk".into(),
        title: None,
        author: None,
        duration: None,
        expires_in_seconds: i64::MAX,
        client_name: "IOS".into(),
        music_video_type: None,
        has_video_content: false,
        muxed_stream_url: None,
        muxed_width: None,
        muxed_height: None,
        loudness_db: None,
        is_live: false,
    };
    let cache = StreamCache::default();
    cache.set("abcdefghijk", result.clone());
    assert_eq!(cache.get("abcdefghijk"), Some(result));
}

#[tokio::test]
async fn resolve_first_valid_keeps_non_aac_aside_and_mints_one_po_token() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use swiftytube::po_token::po_token_result::PoTokenResult;
    use swiftytube::streaming::client_fallback_chain::FallbackClient;
    use swiftytube::streaming::stream_fallback::{FallbackPolicy, StreamResolveRequest};

    let inner_tube = mocked_inner_tube();
    let cache = StreamCache::default();
    let mints = Arc::new(AtomicUsize::new(0));
    let counter = mints.clone();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let sink = asked.clone();
    let providers = StreamResolveProviders {
        po_token_provider: Some(Arc::new(move |video_id| {
            counter.fetch_add(1, Ordering::SeqCst);
            sink.lock().unwrap().push(video_id);
            Box::pin(async {
                Some(PoTokenResult {
                    player_request_po_token: "pr".into(),
                    streaming_data_po_token: "sd".into(),
                })
            })
        })),
        ..StreamResolveProviders::none()
    };
    let no_validation = FallbackPolicy {
        validate_streams: false,
        ..FallbackPolicy::DOWNLOAD
    };
    let web = FallbackClient::new(YouTubeClient::WEB_REMIX, false);
    let request = StreamResolveRequest {
        video_id: "WlTlUseVt7E".into(),
        chain: vec![web, web],
        options: StreamResolveOptions::default(),
        policy: no_validation,
    };
    // Both clients return opus: the first one comes back as the fallback.
    let result = StreamFallback::resolve_first_valid(&request, &inner_tube, &cache, &providers)
        .await
        .unwrap();
    assert_eq!(result.itag, 251);
    assert!(
        result.stream_url.ends_with("pot=sd"),
        "{}",
        result.stream_url
    );
    assert_eq!(mints.load(Ordering::SeqCst), 1);
    assert_eq!(*asked.lock().unwrap(), ["WlTlUseVt7E"]);

    // Download options pick AAC, returned at once and never cached.
    let download = StreamResolveRequest {
        options: StreamResolveOptions {
            for_download: true,
            ..StreamResolveOptions::default()
        },
        ..request
    };
    let result = StreamFallback::resolve_first_valid(&download, &inner_tube, &cache, &providers)
        .await
        .unwrap();
    assert_eq!(result.itag, 140);
    assert!(cache.get("WlTlUseVt7E").is_none());
}

#[tokio::test]
async fn resolve_first_valid_caches_playback_and_reports_total_failure() {
    use swiftytube::streaming::client_fallback_chain::FallbackClient;
    use swiftytube::streaming::stream_error::StreamError;
    use swiftytube::streaming::stream_fallback::{FallbackPolicy, StreamResolveRequest};

    let inner_tube = mocked_inner_tube();
    let cache = StreamCache::default();
    let providers = StreamResolveProviders::none();
    let playback = StreamResolveRequest {
        video_id: "WlTlUseVt7E".into(),
        chain: vec![FallbackClient::new(YouTubeClient::VISION_OS, false)],
        options: StreamResolveOptions::default(),
        policy: FallbackPolicy {
            validate_streams: false,
            ..FallbackPolicy::PLAYBACK
        },
    };
    let result = StreamFallback::resolve_first_valid(&playback, &inner_tube, &cache, &providers)
        .await
        .unwrap();
    assert_eq!(result.itag, 251);
    assert!(!result.stream_url.contains("pot="));
    assert_eq!(cache.get("WlTlUseVt7E"), Some(result.clone()));

    // A cache hit needs no client at all.
    let cached = StreamResolveRequest {
        chain: Vec::new(),
        ..playback.clone()
    };
    let hit = StreamFallback::resolve_first_valid(&cached, &inner_tube, &cache, &providers)
        .await
        .unwrap();
    assert_eq!(hit, result);

    let empty = StreamResolveRequest {
        video_id: "nothingHere".into(),
        ..cached
    };
    let error = StreamFallback::resolve_first_valid(&empty, &inner_tube, &cache, &providers)
        .await
        .unwrap_err();
    assert!(matches!(error, StreamError::AllClientsFailed), "{error:?}");
}

#[tokio::test]
async fn resolve_video_splits_video_and_audio_without_muxed_formats() {
    use swiftytube::streaming::client_fallback_chain::FallbackClient;
    use swiftytube::streaming::stream_error::StreamError;
    use swiftytube::streaming::stream_fallback::{
        FallbackPolicy, StreamResolveRequest, VideoStream,
    };

    let inner_tube = mocked_inner_tube();
    let request = StreamResolveRequest {
        video_id: "WlTlUseVt7E".into(),
        chain: vec![FallbackClient::new(YouTubeClient::VISION_OS, false)],
        options: StreamResolveOptions::default(),
        policy: FallbackPolicy::PLAYBACK,
    };
    let providers = StreamResolveProviders::none();
    let stream = StreamFallback::resolve_video(&request, &inner_tube, &providers)
        .await
        .unwrap();
    let VideoStream::Split {
        video,
        audio,
        duration,
    } = stream
    else {
        panic!("expected a split stream, got {stream:?}");
    };
    assert!(video.starts_with("https://"));
    assert!(audio.starts_with("https://"));
    assert_ne!(video, audio);
    assert_eq!(duration, Some(258));

    let none = StreamResolveRequest {
        chain: Vec::new(),
        ..request
    };
    let error = StreamFallback::resolve_video(&none, &inner_tube, &providers)
        .await
        .unwrap_err();
    assert!(matches!(error, StreamError::NoSuitableFormat), "{error:?}");
}

#[test]
fn audio_selection_skips_stable_volume_copies() {
    let audio = |itag: i64, bitrate: i64, is_drc: Option<bool>| Format {
        itag: Some(itag),
        bitrate: Some(bitrate),
        mime_type: Some("audio/mp4; codecs=\"mp4a.40.2\"".into()),
        audio_quality: Some("AUDIO_QUALITY_MEDIUM".into()),
        url: Some("u".into()),
        is_drc,
        ..Format::default()
    };
    let formats = [audio(140, 128_000, None), audio(1140, 160_000, Some(true))];
    let best = FormatSelector::best_audio_format(&formats, AudioQuality::Auto).unwrap();
    assert_eq!(best.itag, Some(140));
    let download = FormatSelector::best_download_format(&formats, DownloadQuality::High, 96_000);
    assert_eq!(download.unwrap().itag, Some(140));
    // Only Stable volume copies: they are still played.
    let only_drc = [audio(1140, 160_000, Some(true))];
    let best = FormatSelector::best_audio_format(&only_drc, AudioQuality::Auto).unwrap();
    assert_eq!(best.itag, Some(1140));
}

#[test]
fn loudness_falls_back_to_the_videos_audio_config() {
    let response: PlayerResponse = serde_json::from_str(
        r#"{"playerConfig":{"audioConfig":{"loudnessDb":3.5}},
            "streamingData":{"adaptiveFormats":[{"itag":140},{"itag":251,"loudnessDb":-2.0}]}}"#,
    )
    .unwrap();
    let formats = response
        .streaming_data
        .as_ref()
        .unwrap()
        .adaptive_formats
        .as_ref()
        .unwrap();
    assert_eq!(response.loudness_db(Some(&formats[0])), Some(3.5));
    assert_eq!(response.loudness_db(Some(&formats[1])), Some(-2.0));
    assert_eq!(response.loudness_db(None), Some(3.5));

    // A changed shape drops the extra instead of failing the decode.
    let odd: PlayerResponse =
        serde_json::from_str(r#"{"playerConfig":{"audioConfig":"loud"}}"#).unwrap();
    assert_eq!(odd.loudness_db(None), None);
}

#[test]
fn volume_normalization_only_turns_louder_streams_down() {
    use swiftytube::streaming::volume_normalization::VolumeNormalization;
    assert_eq!(VolumeNormalization::gain_db(Some(6.0)), -6.0);
    assert_eq!(VolumeNormalization::gain_db(Some(-4.0)), 0.0);
    assert_eq!(VolumeNormalization::gain_db(Some(f64::INFINITY)), 0.0);
    assert_eq!(VolumeNormalization::gain_db(None), 0.0);
    assert!((VolumeNormalization::volume(Some(20.0)) - 0.1).abs() < 1e-12);
    assert_eq!(VolumeNormalization::volume(None), 1.0);
}

#[test]
fn tail_range_covers_the_last_kib_of_long_streams() {
    assert_eq!(
        StreamResolver::tail_range("https://x/videoplayback?itag=251&clen=3000000", 1_100_000),
        Some("bytes=2998976-2999999".into())
    );
    assert_eq!(
        StreamResolver::tail_range("https://x/videoplayback?clen=1000", 1_100_000),
        None
    );
    assert_eq!(
        StreamResolver::tail_range("https://x/videoplayback", 1_100_000),
        None
    );
}

#[test]
fn chain_progress_skips_direct_clients_after_a_rate_limit_and_retired_ones() {
    use swiftytube::streaming::client_health::{ChainProgress, RetiredClients, UnplayableKind};
    use swiftytube::streaming::stream_error::StreamError;

    assert_eq!(
        UnplayableKind::from_reason("This content isn\u{2019}t available, try again later."),
        UnplayableKind::RateLimited
    );
    assert_eq!(
        UnplayableKind::from_reason(
            "YouTube is no longer supported in this application or device."
        ),
        UnplayableKind::ClientRetired
    );
    assert_eq!(
        UnplayableKind::from_reason("Video unavailable"),
        UnplayableKind::Other
    );
    assert_eq!(
        UnplayableKind::from_error(&StreamError::NoStreams),
        UnplayableKind::Other
    );

    let retired = RetiredClients::default();
    let mut progress = ChainProgress::new(&retired);
    let unplayable = |reason: &str| StreamError::Unplayable {
        reason: reason.into(),
    };
    progress.note(
        &unplayable("YouTube is no longer supported in this application or device."),
        &YouTubeClient::TV_HTML5,
        None,
    );
    assert!(progress.should_skip(&YouTubeClient::TV_HTML5));
    assert!(!progress.should_skip(&YouTubeClient::IOS));
    // Retired for every later resolve too.
    assert!(ChainProgress::new(&retired).should_skip(&YouTubeClient::TV_HTML5));

    progress.note(
        &unplayable("This content isn't available, try again later."),
        &YouTubeClient::VISION_OS,
        None,
    );
    assert!(progress.should_skip(&YouTubeClient::IOS));
    assert!(!progress.should_skip(&YouTubeClient::WEB_REMIX));
    // A bot check is kept as the reason when no later client can play.
    progress.note(
        &unplayable("Sign in to confirm you\u{2019}re not a bot"),
        &YouTubeClient::VISION_OS,
        None,
    );
    progress.note(&StreamError::NoStreams, &YouTubeClient::WEB_REMIX, None);
    assert!(
        progress
            .bot_check
            .as_deref()
            .unwrap()
            .ends_with("not a bot")
    );
    // The rate limit lasts one resolve.
    assert!(!ChainProgress::new(&retired).should_skip(&YouTubeClient::IOS));
}

#[tokio::test]
async fn resolve_first_valid_primes_visitor_data_and_stops_direct_clients_when_rate_limited() {
    use std::sync::{Arc, Mutex};
    use swiftytube::streaming::client_fallback_chain::FallbackClient;
    use swiftytube::streaming::stream_error::StreamError;
    use swiftytube::streaming::stream_fallback::{FallbackPolicy, StreamResolveRequest};

    let asked = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = asked.clone();
    let session = Session::mock(move |request| {
        let endpoint = request.url().path().rsplit('/').next().unwrap().to_string();
        let body: serde_json::Value = request
            .body()
            .and_then(|b| b.as_bytes())
            .map(|b| serde_json::from_slice(b).unwrap())
            .unwrap_or_default();
        let client = body["context"]["client"]["clientName"]
            .as_str()
            .unwrap_or("?")
            .to_string();
        sink.lock().unwrap().push(format!("{endpoint}:{client}"));
        let data = if endpoint == "player" {
            r#"{"playabilityStatus":{"status":"UNPLAYABLE","reason":"This content isn’t available, try again later."}}"#
        } else {
            r#"{"responseContext":{"visitorData":"visitor"}}"#
        };
        HttpResponse {
            status: 200,
            data: data.as_bytes().to_vec(),
            ..HttpResponse::default()
        }
    });
    let inner_tube =
        InnerTubeClient::with_session(SwiftyTubeConfig::music(), AuthState::guest(), session);
    let request = StreamResolveRequest {
        video_id: "rateLimited".into(),
        chain: vec![
            FallbackClient::new(YouTubeClient::VISION_OS, false),
            FallbackClient::new(YouTubeClient::ANDROID_VR_1_65_10, false),
            FallbackClient::new(YouTubeClient::WEB_REMIX, true),
        ],
        options: StreamResolveOptions::default(),
        policy: FallbackPolicy {
            validate_streams: false,
            expired_cache_fallback: false,
            ..FallbackPolicy::PLAYBACK
        },
    };
    let error = StreamFallback::resolve_first_valid(
        &request,
        &inner_tube,
        &StreamCache::default(),
        &StreamResolveProviders::none(),
    )
    .await
    .unwrap_err();

    // One guide call brings visitor data before the first direct client.
    // VISIONOS tolerates the non-OK status but has no formats, so it reports
    // the rate limit, and ANDROID_VR is never asked.
    let asked = asked.lock().unwrap().clone();
    assert_eq!(
        asked,
        ["guide:WEB_REMIX", "player:VISIONOS", "player:WEB_REMIX"]
    );
    assert_eq!(
        inner_tube.current_auth().visitor_data.as_deref(),
        Some("visitor")
    );
    assert!(
        matches!(&error, StreamError::Unplayable { reason } if reason.contains("try again later")),
        "{error:?}"
    );
}

#[test]
fn hostile_video_sizes_do_not_crash_the_video_choice() {
    let huge = muxed(22, i64::MAX, i64::MAX, "video/mp4; codecs=\"avc1.64001F\"");
    let normal = muxed(18, 640, 360, "video/mp4; codecs=\"avc1.42001E\"");
    assert!(FormatSelector::best_video_format(&[huge, normal], VideoQuality::Auto).is_some());
    let audio = |itag, channels| Format {
        itag: Some(itag),
        audio_channels: Some(channels),
        ..Format::default()
    };
    // An unreal channel count scores like stereo.
    let formats = [audio(1, i64::MAX), audio(2, 6)];
    let best = FormatSelector::best_audio_format(&formats, AudioQuality::Auto).unwrap();
    assert_eq!(best.itag, Some(2));
}

// MARK: - StreamCheckTests.swift

#[tokio::test]
async fn stream_check_tells_a_refusal_from_no_answer_and_reads_the_streams_end() {
    // Serves only the start of the stream, like a cut-short ANDROID_VR URL.
    let session = Session::mock(|request| {
        let is_start = request.headers()["Range"] == "bytes=0-1023";
        HttpResponse {
            status: if is_start { 206 } else { 403 },
            ..HttpResponse::default()
        }
    });
    let check = async |url| StreamResolver::check_stream(url, &session, None, None).await;
    assert_eq!(check("https://stub.test/ok").await, StreamCheck::Opens);
    assert_eq!(
        check("https://stub.test/cut?clen=3000000").await,
        StreamCheck::Refused { status: 403 }
    );
    assert_eq!(check("not a url").await, StreamCheck::Refused { status: 0 });
    assert!(StreamResolver::validate_stream("https://stub.test/ok", &session, None, None).await);
    assert!(
        !StreamResolver::validate_stream("https://stub.test/x?clen=2000", &session, None, None)
            .await
    );
    // Nothing listens on a port that was just released.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let url = format!("http://127.0.0.1:{port}/");
    assert_eq!(
        StreamResolver::check_stream(&url, &Session::shared(), None, None).await,
        StreamCheck::Unreachable
    );
}

// MARK: - FailingClientsTests.swift

mod failing_clients {
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use swiftytube::core::youtube_client::YouTubeClient;
    use swiftytube::streaming::client_fallback_chain::FallbackClient;
    use swiftytube::streaming::client_health::{ChainProgress, FailingClients, RetiredClients};
    use swiftytube::streaming::stream_error::StreamError;
    use swiftytube::streaming::stream_resolver::StreamCheck;

    const VISION: YouTubeClient = YouTubeClient::VISION_OS;
    const ANDROID: YouTubeClient = YouTubeClient::ANDROID_VR_1_65_10;
    const WEB: YouTubeClient = YouTubeClient::WEB_REMIX;

    fn chain(clients: [YouTubeClient; 3]) -> Vec<FallbackClient> {
        clients.map(|c| FallbackClient::new(c, false)).to_vec()
    }

    /// Clients on a clock the test moves by hand
    fn on_test_clock() -> (FailingClients, impl Fn(Duration)) {
        let clock = Arc::new(Mutex::new(Instant::now()));
        let read = clock.clone();
        let failing = FailingClients::new(move || *read.lock().unwrap());
        (failing, move |by| *clock.lock().unwrap() += by)
    }

    #[test]
    fn two_failures_in_a_row_send_a_client_last_until_it_succeeds() {
        let failing = FailingClients::default();
        let normal = chain([VISION, ANDROID, WEB]);
        failing.failed(&VISION, false);
        assert_eq!(failing.ordered(&normal), normal);
        failing.failed(&VISION, false);
        assert_eq!(failing.ordered(&normal), chain([ANDROID, WEB, VISION]));
        failing.succeeded(&VISION);
        assert_eq!(failing.ordered(&normal), normal);
    }

    #[test]
    fn cooldowns_end_and_old_failures_are_forgotten() {
        let (failing, advance) = on_test_clock();
        failing.failed(&VISION, true);
        assert!(failing.is_cooling_down(&VISION));
        advance(FailingClients::REJECTED_URL_COOLDOWN);
        assert!(!failing.is_cooling_down(&VISION));

        failing.failed(&WEB, false);
        advance(FailingClients::MEMORY);
        failing.failed(&WEB, false);
        assert!(!failing.is_cooling_down(&WEB));
    }

    #[test]
    fn the_order_stays_when_every_client_is_failing() {
        let failing = FailingClients::default();
        let normal = chain([VISION, ANDROID, WEB]);
        for entry in &normal {
            failing.failed(&entry.client, true);
        }
        assert_eq!(failing.ordered(&normal), normal);
    }

    #[test]
    fn youtubes_answers_about_a_video_do_not_count_against_the_client() {
        let failing = FailingClients::default();
        let retired = RetiredClients::default();
        let mut progress = ChainProgress::new(&retired);
        let unavailable = StreamError::Unplayable {
            reason: "Video unavailable".into(),
        };
        for _ in 0..3 {
            progress.note(&unavailable, &VISION, Some(&failing));
        }
        assert!(!failing.is_cooling_down(&VISION));
        for _ in 0..2 {
            progress.note(&StreamError::NoStreams, &VISION, Some(&failing));
        }
        assert!(failing.is_cooling_down(&VISION));
    }

    #[test]
    fn only_a_refused_url_starts_the_long_cooldown() {
        let failing = FailingClients::default();
        failing.failed_after(&VISION, StreamCheck::Opens);
        failing.failed_after(&VISION, StreamCheck::Unreachable);
        assert!(!failing.is_cooling_down(&VISION));
        failing.failed_after(&VISION, StreamCheck::Unreachable);
        assert!(failing.is_cooling_down(&VISION));

        failing.failed_after(&WEB, StreamCheck::Refused { status: 403 });
        assert!(failing.is_cooling_down(&WEB));

        // A busy googlevideo is one ordinary failure, not a rejected URL
        failing.failed_after(&ANDROID, StreamCheck::Refused { status: 503 });
        assert!(!failing.is_cooling_down(&ANDROID));
        failing.failed_after(&ANDROID, StreamCheck::Refused { status: 429 });
        assert!(failing.is_cooling_down(&ANDROID));
    }
}

#[tokio::test]
async fn a_client_that_keeps_failing_is_asked_last_and_never_replaced_by_a_new_guest() {
    use std::sync::{Arc, Mutex};
    use swiftytube::streaming::client_fallback_chain::FallbackClient;
    use swiftytube::streaming::stream_fallback::{FallbackPolicy, StreamResolveRequest};

    // What VISIONOS answers; every other client plays.
    let vision = Arc::new(Mutex::new((200, "not json")));
    let asked = Arc::new(Mutex::new(Vec::<String>::new()));
    let (answer, sink) = (vision.clone(), asked.clone());
    let playable = fixture_text();
    let session = Session::mock(move |request| {
        let body: serde_json::Value =
            serde_json::from_slice(request.body().unwrap().as_bytes().unwrap()).unwrap();
        let client = body["context"]["client"]["clientName"].as_str().unwrap();
        let endpoint = request.url().path().rsplit('/').next().unwrap();
        sink.lock().unwrap().push(format!("{endpoint}:{client}"));
        let (status, data) = match client {
            "VISIONOS" => {
                let (status, text) = *answer.lock().unwrap();
                (status, text.as_bytes().to_vec())
            }
            _ => (200, playable.clone()),
        };
        HttpResponse {
            status,
            data,
            ..HttpResponse::default()
        }
    });
    let auth = AuthState {
        visitor_data: Some("visitor".into()),
        ..AuthState::guest()
    };
    let inner_tube = InnerTubeClient::with_session(SwiftyTubeConfig::music(), auth, session);
    let request = StreamResolveRequest {
        video_id: "WlTlUseVt7E".into(),
        chain: vec![
            FallbackClient::new(YouTubeClient::VISION_OS, true),
            FallbackClient::new(YouTubeClient::WEB_REMIX, true),
        ],
        options: StreamResolveOptions::default(),
        policy: FallbackPolicy {
            use_cache: false,
            validate_streams: false,
            ..FallbackPolicy::PLAYBACK
        },
    };
    let resolve = async || {
        asked.lock().unwrap().clear();
        let (cache, providers) = (StreamCache::default(), StreamResolveProviders::none());
        let result =
            StreamFallback::resolve_first_valid(&request, &inner_tube, &cache, &providers).await;
        assert_eq!(result.unwrap().client_name, "WEB_REMIX");
        asked.lock().unwrap().clone()
    };

    // A bot check or a refused guest goes on to the next client: no new guest is made.
    let both = ["player:VISIONOS", "player:WEB_REMIX"];
    *vision.lock().unwrap() = (
        200,
        r#"{"playabilityStatus":{"status":"LOGIN_REQUIRED","reason":"Sign in to confirm you’re not a bot"}}"#,
    );
    for _ in 0..3 {
        assert_eq!(resolve().await, both);
    }
    *vision.lock().unwrap() = (400, r#"{"error":{"status":"FAILED_PRECONDITION"}}"#);
    assert_eq!(resolve().await, both);

    // An HLS answer counts as working, so the failures either side aren't in a row.
    *vision.lock().unwrap() = (
        200,
        r#"{"playabilityStatus":{"status":"OK"},"streamingData":{"hlsManifestUrl":"https://stub.test/m.m3u8"}}"#,
    );
    let video =
        StreamFallback::resolve_video(&request, &inner_tube, &StreamResolveProviders::none())
            .await
            .unwrap();
    assert_eq!(
        video,
        swiftytube::streaming::stream_fallback::VideoStream::Hls("https://stub.test/m.m3u8".into())
    );
    *vision.lock().unwrap() = (200, "not json");
    assert_eq!(resolve().await, both);
    assert_eq!(resolve().await, both);
    // Twice in a row now: asked last, so not at all while WEB_REMIX plays.
    assert_eq!(resolve().await, ["player:WEB_REMIX"]);
}

// MARK: - HLSMultivariantPlaylistTests.swift and LiveStreamResolveTests.swift

const LIVE_PLAYLIST: &str = r#"#EXTM3U
#EXT-X-MEDIA:URI="https://m.test/audio233.m3u8",TYPE=AUDIO,GROUP-ID="233",NAME="Default",DEFAULT=YES
#EXT-X-MEDIA:URI="audio234.m3u8",TYPE=AUDIO,GROUP-ID="234",NAME="Default",DEFAULT=YES
#EXT-X-STREAM-INF:BANDWIDTH=507418,CODECS="avc1.4D4015,mp4a.40.5",RESOLUTION=426x240,AUDIO="233"
https://m.test/240.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=4561186,CODECS="avc1.640028,mp4a.40.2",RESOLUTION=1920x1080,AUDIO="234"
https://m.test/1080.m3u8
"#;

#[test]
fn hls_playlist_gives_variants_and_the_best_variants_audio() {
    use swiftytube::streaming::hls_multivariant_playlist::{
        HLSAudioRendition, HLSMultivariantPlaylist, HLSVariant,
    };

    let variants = HLSMultivariantPlaylist::variants(LIVE_PLAYLIST);
    assert_eq!(variants.len(), 2);
    assert_eq!(
        variants[0],
        HLSVariant {
            bandwidth: 507_418,
            width: Some(426),
            height: Some(240),
            uri: "https://m.test/240.m3u8".into(),
        }
    );
    let base = reqwest::Url::parse("https://m.test/api/master.m3u8").unwrap();
    assert_eq!(
        HLSMultivariantPlaylist::best_audio_rendition(LIVE_PLAYLIST, &base),
        Some(HLSAudioRendition {
            uri: "https://m.test/api/audio234.m3u8".into(),
            codec: Some("mp4a.40.2".into()),
        })
    );
    // Muxed variants without audio renditions leave nothing to pick
    let muxed =
        "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1,CODECS=\"avc1,mp4a.40.2\"\nhttps://m/a.m3u8\n";
    assert_eq!(
        HLSMultivariantPlaylist::best_audio_rendition(muxed, &base),
        None
    );
    let attributes = HLSMultivariantPlaylist::attributes(r#"BANDWIDTH=1,CODECS="a,b",AUDIO="x""#);
    assert_eq!(attributes.len(), 3);
    assert_eq!(attributes["CODECS"], "a,b");
    assert_eq!(attributes["AUDIO"], "x");
}

#[tokio::test]
async fn a_live_stream_plays_its_hls_audio_and_cannot_be_downloaded() {
    use swiftytube::streaming::stream_error::StreamError;

    const MANIFEST: &str = "https://manifest.test/hls/index.m3u8";
    let resolve = async |manifest: Option<&str>, playlist: &'static str, for_download| {
        // A live answer: adaptive URLs with no length, and no duration
        let player = serde_json::to_vec(&serde_json::json!({
            "playabilityStatus": { "status": "OK" },
            "streamingData": { "expiresInSeconds": "21540", "hlsManifestUrl": manifest, "adaptiveFormats": [
                { "itag": 140, "url": "https://stub.test/140", "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "bitrate": 144000 },
            ] },
            "videoDetails": { "videoId": "liveStation", "title": "24/7 Station", "lengthSeconds": "0", "isLive": true },
        }))
        .unwrap();
        let session = Session::mock(move |request| HttpResponse {
            status: 200,
            data: if request.url().host_str() == Some("manifest.test") {
                playlist.as_bytes().to_vec()
            } else {
                player.clone()
            },
            ..HttpResponse::default()
        });
        StreamResolver::resolve(
            "liveStation",
            YouTubeClient::VISION_OS,
            &InnerTubeClient::with_session(SwiftyTubeConfig::music(), AuthState::guest(), session),
            &StreamResolveOptions {
                for_download,
                ..StreamResolveOptions::default()
            },
            &StreamResolveProviders::none(),
        )
        .await
    };

    let live = resolve(Some(MANIFEST), LIVE_PLAYLIST, false).await.unwrap();
    assert_eq!(live.stream_url, "https://manifest.test/hls/audio234.m3u8");
    assert!(live.mime_type.contains("mp4a.40.2"));
    assert_eq!(live.duration, None);
    assert!(live.is_live);
    assert_eq!(live.title.as_deref(), Some("24/7 Station"));
    assert_eq!(live.muxed_stream_url.as_deref(), Some(MANIFEST));

    // No separate audio: the whole manifest.
    let whole = resolve(Some(MANIFEST), "#EXTM3U\n", false).await.unwrap();
    assert_eq!(whole.stream_url, MANIFEST);

    let no_manifest = resolve(None, LIVE_PLAYLIST, false).await;
    assert!(matches!(no_manifest, Err(StreamError::NoSuitableFormat)));
    let download = resolve(Some(MANIFEST), LIVE_PLAYLIST, true).await;
    assert!(matches!(download, Err(StreamError::Unplayable { .. })));
}
