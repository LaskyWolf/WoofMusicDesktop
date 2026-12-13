//! Pins the output of parsers, sync mutations and the cipher engine on
//! inputs the other suites leave out.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use swiftytube::auth::auth_state::AuthState;
use swiftytube::cipher::cipher_js_engine::CipherJsEngine;
use swiftytube::cipher::function_name_extractor::FunctionNameExtractor;
use swiftytube::cipher::player_config_store::PlayerConfigStore;
use swiftytube::cipher::player_js_fetcher::PlayerJsFetcher;
use swiftytube::core::swiftytube_config::SwiftyTubeConfig;
use swiftytube::formatting::duration_format::DurationFormat;
use swiftytube::networking::http_client::{HttpResponse, Session};
use swiftytube::networking::inner_tube_client::InnerTubeClient;
use swiftytube::networking::inner_tube_decode::JsonDict;
use swiftytube::networking::inner_tube_error::InnerTubeError;
use swiftytube::sync::artist_credits::{ArtistCredit, ArtistCredits};
use swiftytube::sync::library_browse_parser::LibraryBrowseParser;
use swiftytube::sync::library_sync_models::{SyncAlbum, SyncError, SyncPodcast};
use swiftytube::sync::library_sync_store::LibrarySyncStore;
use swiftytube::sync::mutation_service::MutationService;
use swiftytube::sync::playlist_detail_service::PlaylistDetailService;

mod support;
use support::MemoryLibrarySyncStore;

fn dict(value: Value) -> JsonDict {
    match value {
        Value::Object(dict) => dict,
        other => panic!("not an object: {other}"),
    }
}

type Sent = Arc<Mutex<Vec<String>>>;

/// Client answering every POST with `reply`, or HTTP 400 while `fail` is set;
/// records each endpoint.
fn fake_client(reply: Value, fail: Arc<AtomicBool>) -> (Arc<InnerTubeClient>, Sent) {
    let sent: Sent = Arc::default();
    let recorder = sent.clone();
    let session = Session::mock(move |request| {
        let endpoint = request.url().path().trim_start_matches("/youtubei/v1/");
        recorder.lock().unwrap().push(endpoint.to_string());
        let (status, data) = if fail.load(Ordering::SeqCst) {
            (400, br#"{"error":{"code":400}}"#.to_vec())
        } else {
            (200, serde_json::to_vec(&reply).unwrap())
        };
        HttpResponse {
            status,
            data,
            ..HttpResponse::default()
        }
    });
    let client =
        InnerTubeClient::with_session(SwiftyTubeConfig::music(), AuthState::guest(), session);
    (Arc::new(client), sent)
}

fn endpoints(sent: &Sent) -> Vec<String> {
    sent.lock().unwrap().clone()
}

// MARK: - Durations

fn runs(text: &str) -> Value {
    json!({ "runs": [{ "text": text }] })
}

#[test]
fn renderer_duration_reads_each_source_in_order() {
    let duration = |value: Value| DurationFormat::parse_renderer_duration(&dict(value));
    let fixed = json!([{ "musicResponsiveListItemFixedColumnRenderer": { "text": runs("3:05") } }]);
    assert_eq!(
        duration(json!({ "fixedColumns": fixed, "lengthSeconds": "9" })),
        185
    );
    assert_eq!(
        duration(json!({ "lengthSeconds": "99", "lengthText": runs("1:00") })),
        99
    );
    assert_eq!(duration(json!({ "lengthSeconds": 42 })), 42);
    assert_eq!(
        duration(json!({ "lengthSeconds": "x", "lengthText": runs("1:00") })),
        60
    );
    let badges = json!([{ "musicInlineBadgeRenderer": { "text": runs("2:00") } }]);
    assert_eq!(duration(json!({ "badges": badges })), 120);
    let subtitle = json!({ "runs": [{ "text": "Song" }, { "text": " • " }, { "text": "3:00" }] });
    assert_eq!(duration(json!({ "subtitle": subtitle })), 180);
    let flex = json!([{}, { "musicResponsiveListItemColumnRenderer": { "text": runs("4:00") } }]);
    assert_eq!(duration(json!({ "flexColumns": flex })), 240);
    assert_eq!(duration(json!({ "flexColumns": [{}] })), 0);
}

// MARK: - Artist credits

fn credit_run(text: &str, browse_id: Option<&str>) -> Value {
    match browse_id {
        Some(id) => {
            json!({ "text": text, "navigationEndpoint": { "browseEndpoint": { "browseId": id } } })
        }
        None => json!({ "text": text }),
    }
}

#[test]
fn artist_credits_skip_junk_and_releases_and_merge_repeats() {
    let raw = [
        credit_run("Daft Punk", None),
        credit_run(" & ", None),
        credit_run("daft punk", Some("UC1")),
        credit_run("Discovery", Some("MPREb_x")),
        credit_run("1914", Some("UC2")),
        credit_run("2001", None),
        credit_run("Foo - Topic", None),
        json!({ "navigationEndpoint": {} }),
    ];
    let runs: Vec<JsonDict> = raw.into_iter().map(dict).collect();
    let refs: Vec<&JsonDict> = runs.iter().collect();
    let credit = |name: &str, id: Option<&str>| ArtistCredit {
        name: name.into(),
        browse_id: id.map(str::to_string),
    };
    assert_eq!(
        ArtistCredits::parse(&refs),
        [
            credit("Daft Punk", Some("UC1")),
            credit("1914", Some("UC2")),
            credit("Foo", None)
        ]
    );
}

// MARK: - Library albums

#[test]
fn shelf_album_reads_song_count_and_duration_from_its_subtitle() {
    let column = |texts: &[&str]| {
        let runs: Vec<Value> = texts.iter().map(|t| json!({ "text": t })).collect();
        json!({ "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": runs } } })
    };
    let item = dict(json!({ "musicResponsiveListItemRenderer": {
        "flexColumns": [column(&["Geogaddi"]), column(&[" • ", "Boards", " • ", "12 songs", " • ", "45:30"])],
        "navigationEndpoint": { "browseEndpoint": { "browseId": "MPREb_x" } },
    } }));
    let album = LibraryBrowseParser::parse_album(&item).unwrap();
    assert_eq!(album.artist.as_deref(), Some("Boards"));
    assert_eq!((album.song_count, album.duration), (12, 2730));
}

// MARK: - Playlist rows

/// A continuation page with one row and a trailing `T1` token.
fn looping_page() -> Value {
    json!({ "onResponseReceivedActions": [{ "appendContinuationItemsAction": { "continuationItems": [
        { "musicResponsiveListItemRenderer": { "videoId": "v1" } },
        { "continuationItemRenderer": { "continuationEndpoint": { "continuationCommand": { "token": "T1" } } } },
    ] } }] })
}

async fn playlist_rows(
    reply: Value,
    max_pages: usize,
    throw: bool,
) -> Result<(usize, usize), String> {
    let (client, sent) = fake_client(reply, Arc::default());
    PlaylistDetailService::new(&client)
        .fetch_playlist_rows("PLx", max_pages, throw)
        .await
        .map(|rows| (rows.rows.len(), endpoints(&sent).len()))
        .map_err(|error| format!("{error:?}"))
}

#[tokio::test]
async fn playlist_rows_stop_on_a_repeated_token_or_the_page_cap() {
    assert_eq!(playlist_rows(looping_page(), 100, false).await, Ok((2, 2)));
    assert_eq!(
        playlist_rows(looping_page(), 100, true).await,
        Err(r#"TruncatedResponse("fetchPlaylist PLx: repeated continuation token")"#.into())
    );
    assert_eq!(playlist_rows(looping_page(), 1, false).await, Ok((1, 1)));
    assert_eq!(
        playlist_rows(looping_page(), 1, true).await,
        Err(r#"TruncatedResponse("fetchPlaylist PLx: hit 1-page cap")"#.into())
    );
}

#[tokio::test]
async fn playlist_rows_without_a_shelf_fail() {
    let error = playlist_rows(json!({}), 100, false).await.unwrap_err();
    assert_eq!(
        error,
        r#"InvalidResponseContent("no playlist shelf in browse response (keys=)")"#
    );
    let prompt = json!({ "contents": {
        "messageRenderer": { "text": runs("Sign in") },
        "signInEndpoint": {},
    } });
    let error = playlist_rows(prompt, 100, false).await.unwrap_err();
    assert_eq!(error, "SessionExpired");
    let (client, _) = fake_client(json!({}), Arc::default());
    let result = PlaylistDetailService::new(&client)
        .fetch_playlist_rows("PLx", 100, false)
        .await;
    assert!(matches!(
        result,
        Err(InnerTubeError::InvalidResponseContent(_))
    ));
}

// MARK: - Mutations

fn mutations(
    fail: bool,
) -> (
    MutationService,
    Arc<MemoryLibrarySyncStore>,
    Sent,
    Arc<AtomicBool>,
) {
    let fail = Arc::new(AtomicBool::new(fail));
    let (client, sent) = fake_client(json!({}), fail.clone());
    let store: Arc<MemoryLibrarySyncStore> = Arc::default();
    (
        MutationService::new(client, store.clone()),
        store,
        sent,
        fail,
    )
}

fn stored_album() -> SyncAlbum {
    SyncAlbum {
        id: "MPREb_x".into(),
        title: "Old".into(),
        playlist_id: Some("OLAK_old".into()),
        thumbnail_url: Some("t0".into()),
        song_count: 5,
        duration: 100,
        bookmarked_at: None,
        is_uploaded: true,
    }
}

#[tokio::test]
async fn save_album_merges_over_the_stored_row_and_rates_its_playlist() {
    let (service, store, sent, _) = mutations(false);
    store.save_album(&stored_album()).unwrap();
    service
        .save_album("MPREb_x", "", Some("t1"), None, 0, 300)
        .await
        .unwrap();
    let saved = store.fetch_album("MPREb_x").unwrap().unwrap();
    assert!(saved.bookmarked_at.is_some());
    assert_eq!(
        SyncAlbum {
            bookmarked_at: None,
            ..saved
        },
        SyncAlbum {
            thumbnail_url: Some("t1".into()),
            duration: 300,
            ..stored_album()
        }
    );
    assert_eq!(endpoints(&sent), ["like/like"]);
}

#[tokio::test]
async fn save_album_without_a_playlist_stays_local() {
    let (service, store, sent, _) = mutations(false);
    service
        .save_album("MPREb_y", "New", None, None, 3, 0)
        .await
        .unwrap();
    let saved = store.fetch_album("MPREb_y").unwrap().unwrap();
    assert_eq!((saved.title.as_str(), saved.song_count), ("New", 3));
    assert_eq!(saved.playlist_id, None);
    assert_eq!(endpoints(&sent), ["browse"]);
}

#[tokio::test]
async fn save_album_rolls_back_when_youtube_refuses() {
    let (service, store, _, _) = mutations(true);
    store.save_album(&stored_album()).unwrap();
    assert!(
        service
            .save_album("MPREb_x", "New", None, None, 0, 0)
            .await
            .is_err()
    );
    assert_eq!(store.fetch_album("MPREb_x").unwrap(), Some(stored_album()));
    assert!(
        service
            .save_album("MPREb_z", "Z", None, Some("OLAK_z"), 0, 0)
            .await
            .is_err()
    );
    let restored = store.fetch_album("MPREb_z").unwrap().unwrap();
    assert_eq!(restored.bookmarked_at, None);
    assert_eq!(restored.playlist_id.as_deref(), Some("OLAK_z"));
}

fn stored_podcast() -> SyncPodcast {
    SyncPodcast {
        id: "MPSPPLx".into(),
        name: "Old".into(),
        thumbnail_url: Some("t0".into()),
        subscribed_at: None,
    }
}

#[tokio::test]
async fn subscribe_podcast_routes_by_feedback_token() {
    let (service, store, sent, _) = mutations(false);
    store.save_podcast(&stored_podcast()).unwrap();
    service
        .subscribe_podcast("MPSPPLx", "", Some("t1"), Some("UCc"), None)
        .await
        .unwrap();
    let saved = store.fetch_podcast("MPSPPLx").unwrap().unwrap();
    assert!(saved.subscribed_at.is_some());
    assert_eq!(
        (saved.name.as_str(), saved.thumbnail_url.as_deref()),
        ("Old", Some("t1"))
    );
    assert_eq!(endpoints(&sent), ["like/like"]);

    // An empty token counts as none.
    service
        .subscribe_podcast("MPSPLy", "New", None, None, Some(""))
        .await
        .unwrap();
    assert_eq!(store.fetch_podcast("MPSPLy").unwrap().unwrap().name, "New");
    assert_eq!(endpoints(&sent), ["like/like", "like/like"]);

    service
        .subscribe_podcast("MPSPLy", "New", None, None, Some("FT"))
        .await
        .unwrap();
    assert_eq!(endpoints(&sent).last().unwrap(), "feedback");
}

#[tokio::test]
async fn subscribe_podcast_without_a_playlist_fails_after_a_browse() {
    let (service, store, sent, _) = mutations(false);
    let result = service
        .subscribe_podcast("MPSP_n", "N", None, None, None)
        .await;
    assert!(matches!(
        result,
        Err(SyncError::PodcastPlaylistNotFound(id)) if id == "MPSP_n"
    ));
    assert_eq!(endpoints(&sent), ["browse"]);
    assert!(store.snapshot().podcasts.contains_key("MPSP_n"));
}

#[tokio::test]
async fn subscribe_podcast_rolls_back_when_youtube_refuses() {
    let (service, store, _, _) = mutations(true);
    store.save_podcast(&stored_podcast()).unwrap();
    let result = service
        .subscribe_podcast("MPSPPLx", "New", None, None, Some("FT"))
        .await;
    assert!(result.is_err());
    assert_eq!(
        store.fetch_podcast("MPSPPLx").unwrap(),
        Some(stored_podcast())
    );
    let result = service
        .subscribe_podcast("MPSPPLz", "Z", None, None, None)
        .await;
    assert!(result.is_err());
    assert_eq!(
        store
            .fetch_podcast("MPSPPLz")
            .unwrap()
            .unwrap()
            .subscribed_at,
        None
    );
}

// MARK: - Cipher

/// A player.js with no config-table entry: the sig function and the URL
/// class are found by the heuristic extractor. The padding keeps the outer
/// IIFE over the extractor's 3000-char scan limit, like the real file.
fn heuristic_player_js() -> String {
    let body = r#"
var Xy=function(a){a=a.split("");a.reverse();return a.join("")};
g.Kq=function(u,t){var q=u.split("?");this.base=q[0];this.keys=[];this.vals={};
 var parts=q[1]?q[1].split("&"):[];for(var i=0;i<parts.length;i++){var kv=parts[i].split("=");this.set(kv[0],kv[1])}};
g.Kq.prototype.set=function(k,v){if(!(k in this.vals))this.keys.push(k);this.vals[k]=v};
g.Kq.prototype.get=function(k){var v=this.vals[k];return k==="n"?v.split("").reverse().join("")+"Z":v};
g.Kq.prototype.toString=function(){var s=[];for(var i=0;i<this.keys.length;i++)s.push(this.keys[i]+"="+this.vals[this.keys[i]]);return this.base+"?"+s.join("&")};
function use(x){return (new g.Kq(x,!0)).get("n")}
var cfg={signatureTimestamp:20770};
"#;
    let pad = "x".repeat(3000);
    format!(
        "var _yt_player={{}};(function(g){{var window=this;var pad=\"{pad}\";\n{body}}})(_yt_player);"
    )
}

fn heuristic_session() -> Session {
    Session::mock(|request| {
        let path = request.url().path().to_string();
        let (status, data) = if path == "/iframe_api" {
            (
                200,
                br#"var u="https:\/\/www.youtube.com\/s\/player\/feed1234\/www-widgetapi.vflset";"#
                    .to_vec(),
            )
        } else if path.ends_with("/base.js") {
            (200, heuristic_player_js().into_bytes())
        } else {
            (404, Vec::new())
        };
        HttpResponse {
            status,
            data,
            ..HttpResponse::default()
        }
    })
}

#[tokio::test]
async fn cipher_engine_falls_back_to_heuristic_extraction() {
    let dir = std::env::temp_dir().join(format!("swiftytube-pins-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let session = heuristic_session();
    let table = r#"{"schemaVersion":1,"players":{}}"#;
    let store = Arc::new(PlayerConfigStore::new(
        Some(table.into()),
        session.clone(),
        Some(dir.clone()),
    ));
    let fetcher = Arc::new(PlayerJsFetcher::new(
        Some(dir.clone()),
        session,
        store.clone(),
    ));
    let engine = CipherJsEngine::new(
        fetcher,
        store.clone(),
        Arc::new(FunctionNameExtractor::new(store)),
    );
    engine.load().await.unwrap();
    let url = engine
        .resolve_cipher_url(
            "s=CBA&url=https%3A%2F%2Fr1.googlevideo.com%2Fvideoplayback%3Fn%3Dabc%26x%3D1",
        )
        .await;
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        url.map_err(|e| e.to_string()),
        Ok("https://r1.googlevideo.com/videoplayback?n=cbaZ&x=1&alr=yes&signature=ABC".to_string())
    );
}

#[test]
fn config_parse_skips_bad_n_class_sts_and_aliases() {
    let configs = PlayerConfigStore::parse(
        r#"{"schemaVersion":1,"players":{
 "aaaaaaaa":{"sig":"a(1,2,INPUT)","nClass":"1 bad","sts":1},
 "bbbbbbbb":{"sig":"a(1,2,INPUT)","nClass":"b","sts":0},
 "cccccccc":{"sig":"a(1,2,INPUT)","nClass":"b","sts":1,"aliases":["nothex!"]},
 "dddddddd":"not an object",
 "eeeeeeee":{"sig":"a(1,2,INPUT)","nClass":"b","sts":7,"aliases":[]}
}}"#,
    )
    .unwrap();
    assert_eq!(configs.keys().collect::<Vec<_>>(), ["eeeeeeee"]);
    assert_eq!(configs["eeeeeeee"].sts, Some(7));
    assert!(PlayerConfigStore::parse(r#"{"schemaVersion":2,"players":{}}"#).is_none());
    assert!(PlayerConfigStore::parse(r#"[]"#).is_none());
}
