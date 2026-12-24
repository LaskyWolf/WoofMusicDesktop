//! `TVSignInStreamTests`: the TV app's stream against the fallback chain's.

use std::sync::{Arc, Mutex};

use swiftytube::auth::auth_state::AuthState;
use swiftytube::core::swiftytube_config::SwiftyTubeConfig;
use swiftytube::core::youtube_client::YouTubeClient;
use swiftytube::networking::http_client::{HttpResponse, Session};
use swiftytube::networking::inner_tube_client::InnerTubeClient;
use swiftytube::streaming::client_fallback_chain::FallbackClient;
use swiftytube::streaming::stream_cache::StreamCache;
use swiftytube::streaming::stream_fallback::{
    FallbackPolicy, StreamFallback, StreamResolveRequest,
};
use swiftytube::streaming::stream_resolver::{StreamResolveOptions, StreamResolveProviders};

/// The itag that plays. A signed-in TV request is answered with `tv_bitrate`,
/// everything else with 136 kbps Opus, or nothing when `chain_fails`.
async fn itag(tv_bitrate: i64, chain_fails: bool, signed_in: bool, cache: &StreamCache) -> i64 {
    let cookies_sent = Arc::new(Mutex::new(false));
    let log = cookies_sent.clone();
    let session = Session::mock(move |request| {
        let headers = request.headers();
        let is_tv = headers
            .get("Authorization")
            .is_some_and(|it| it == "Bearer tv-token");
        if is_tv && (headers.contains_key("Cookie") || headers.contains_key("X-Goog-AuthUser")) {
            *log.lock().unwrap() = true;
        }
        let format = if is_tv {
            format!(
                r#"{{"itag":141,"url":"https://stub.test/141","mimeType":"audio/mp4; codecs=\"mp4a.40.2\"","bitrate":{tv_bitrate}}}"#
            )
        } else if chain_fails {
            return HttpResponse {
                status: 200,
                data: b"not json".to_vec(),
                ..HttpResponse::default()
            };
        } else {
            r#"{"itag":251,"url":"https://stub.test/251","mimeType":"audio/webm; codecs=\"opus\"","bitrate":136544}"#.to_owned()
        };
        let body = format!(
            r#"{{"playabilityStatus":{{"status":"OK"}},"streamingData":{{"expiresInSeconds":"21540","adaptiveFormats":[{format}]}},"videoDetails":{{"videoId":"abcdefghijk","title":"t","author":"a","lengthSeconds":"200"}}}}"#
        );
        HttpResponse {
            status: 200,
            data: body.into_bytes(),
            ..HttpResponse::default()
        }
    });
    let auth = AuthState {
        visitor_data: Some("Cgt2aXNpdG9y".into()),
        sapisid: Some("stub".into()),
        cookies: [("SAPISID".to_owned(), "stub".to_owned())].into(),
        ..AuthState::default()
    };
    let inner_tube = InnerTubeClient::with_session(SwiftyTubeConfig::music(), auth, session);
    let request = StreamResolveRequest {
        chain: vec![
            FallbackClient::new(YouTubeClient::VISION_OS, true),
            FallbackClient::new(YouTubeClient::TV_HTML5, true),
        ],
        policy: FallbackPolicy {
            validate_streams: false,
            ..FallbackPolicy::PLAYBACK
        },
        ..StreamResolveRequest::playback("abcdefghijk", StreamResolveOptions::default())
    };
    let mut providers = StreamResolveProviders::none();
    if signed_in {
        providers.tv_access_token = Some(Arc::new(|| Box::pin(async { Some("tv-token".into()) })));
    }
    let result = StreamFallback::resolve_first_valid(&request, &inner_tube, cache, &providers);
    let itag = result.await.unwrap().itag;
    assert!(
        !*cookies_sent.lock().unwrap(),
        "the TV request carries no cookies"
    );
    itag
}

#[tokio::test]
async fn the_better_stream_plays() {
    assert_eq!(
        itag(256_000, false, true, &StreamCache::default()).await,
        141
    );
    assert_eq!(
        itag(136_544, false, true, &StreamCache::default()).await,
        251
    );
    assert_eq!(
        itag(1, true, true, &StreamCache::default()).await,
        141,
        "the only one left"
    );
    assert_eq!(
        itag(256_000, false, false, &StreamCache::default()).await,
        251
    );
}

#[tokio::test]
async fn a_cached_tv_stream_needs_the_sign_in() {
    let cache = StreamCache::default();
    assert_eq!(itag(256_000, false, true, &cache).await, 141);
    assert_eq!(itag(1, false, true, &cache).await, 141, "from the cache");
    assert_eq!(itag(256_000, false, false, &cache).await, 251);

    itag(256_000, false, true, &StreamCache::default()).await;
    let cache = StreamCache::default();
    itag(256_000, false, true, &cache).await;
    cache.remove_signed_in_streams();
    assert!(cache.get("abcdefghijk").is_none());
}
