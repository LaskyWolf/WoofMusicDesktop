//! Port of SwiftyTube `YouTubeMusicLyricsTests.swift`, plus the client method.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use swiftytube::auth::auth_state::AuthState;
use swiftytube::core::swiftytube_config::SwiftyTubeConfig;
use swiftytube::networking::http_client::{HttpResponse, Session};
use swiftytube::networking::inner_tube_client::InnerTubeClient;
use swiftytube::networking::inner_tube_client_lyrics::YouTubeMusicLyricsParser;
use swiftytube::networking::inner_tube_decode::JsonDict;

fn dict(value: Value) -> JsonDict {
    value.as_object().unwrap().clone()
}

fn watch(tabs: &[(&str, bool)]) -> Value {
    let tabs: Vec<Value> = tabs
        .iter()
        .map(|(browse_id, unselectable)| {
            json!({ "tabRenderer": {
                "unselectable": unselectable,
                "endpoint": { "browseEndpoint": { "browseId": browse_id } },
            } })
        })
        .collect();
    json!({ "contents": { "tabs": tabs } })
}

fn plain_page() -> Value {
    json!({ "contents": { "sectionListRenderer": { "contents": [{ "musicDescriptionShelfRenderer": {
        "description": { "runs": [{ "text": "First line\nSecond line" }] },
        "footer": { "runs": [{ "text": "Source: Musixmatch" }] },
    } }] } } })
}

fn timed_page() -> Value {
    json!({ "contents": { "elementRenderer": { "model": { "timedLyricsModel": { "lyricsData": {
        "sourceMessage": "Source: LyricFind",
        "timedLyricsData": [
            { "lyricLine": "♪", "cueRange": { "startTimeMilliseconds": "0", "endTimeMilliseconds": "1500" } },
            { "lyricLine": "Hello", "cueRange": { "startTimeMilliseconds": "1500", "endTimeMilliseconds": 4000 } },
            { "lyricLine": "Lost" },
        ],
    } } } } } })
}

#[test]
fn the_lyrics_tabs_browse_id_unless_the_tab_is_unselectable() {
    let id =
        |tabs| YouTubeMusicLyricsParser::lyrics_browse_id(&dict(watch(tabs))).map(str::to_string);
    assert_eq!(
        id(&[("MPTRt_up", false), ("MPLYt_abc", false)]).as_deref(),
        Some("MPLYt_abc")
    );
    assert_eq!(id(&[("MPLYt_abc", true)]), None);
}

#[test]
fn plain_lyrics_keep_their_source() {
    let lyrics = YouTubeMusicLyricsParser::plain_lyrics(&dict(plain_page())).unwrap();
    assert_eq!(lyrics.text, "First line\nSecond line");
    assert_eq!(lyrics.source.as_deref(), Some("Source: Musixmatch"));
    assert!(!lyrics.is_synced());
}

#[test]
fn timed_lyrics_are_in_seconds_and_skip_lines_without_timing() {
    let lyrics = YouTubeMusicLyricsParser::app_lyrics(&dict(timed_page())).unwrap();
    assert_eq!(lyrics.text, "♪\nHello");
    let last = lyrics.lines.last().unwrap();
    assert_eq!((last.start, last.end), (1.5, 4.0));
    assert_eq!(lyrics.source.as_deref(), Some("Source: LyricFind"));
    assert!(YouTubeMusicLyricsParser::app_lyrics(&dict(json!({ "contents": {} }))).is_none());
}

#[test]
fn a_page_with_no_timing_gives_its_lines_as_plain_lyrics() {
    let page = json!({ "frameworkUpdates": { "timedLyricsModel": { "lyricsData": {
        "staticLayout": true,
        "timedLyricsData": [{ "lyricLine": "First line" }, { "lyricLine": "Second line" }],
    } } } });
    let lyrics = YouTubeMusicLyricsParser::app_lyrics(&dict(page)).unwrap();
    assert_eq!(lyrics.text, "First line\nSecond line");
    assert!(!lyrics.is_synced());
}

#[tokio::test]
async fn the_client_asks_the_ios_page_then_the_web_page() {
    let fetch = async |tab_off: bool, ios_page: Option<Value>| {
        let asked = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink = asked.clone();
        let session = Session::mock(move |request| {
            let body: Value =
                serde_json::from_slice(request.body().unwrap().as_bytes().unwrap()).unwrap();
            let client = body["context"]["client"]["clientName"].as_str().unwrap();
            let endpoint = request.url().path().rsplit('/').next().unwrap();
            sink.lock().unwrap().push(format!("{endpoint}:{client}"));
            let answer = match (endpoint, client) {
                ("next", _) => Some(watch(&[("MPLYt_abc", tab_off)])),
                (_, "IOS_MUSIC") => ios_page.clone(),
                _ => Some(plain_page()),
            };
            HttpResponse {
                status: if answer.is_some() { 200 } else { 400 },
                data: serde_json::to_vec(&answer).unwrap(),
                ..HttpResponse::default()
            }
        });
        let client =
            InnerTubeClient::with_session(SwiftyTubeConfig::music(), AuthState::guest(), session);
        let lyrics = client.youtube_music_lyrics("abcdefghijk").await.unwrap();
        let asked = asked.lock().unwrap().clone();
        (lyrics.map(|l| l.is_synced()), asked)
    };
    let all = ["next:WEB_REMIX", "browse:IOS_MUSIC", "browse:WEB_REMIX"];
    assert_eq!(
        fetch(false, Some(timed_page())).await,
        (Some(true), all[..2].iter().map(|s| s.to_string()).collect())
    );
    assert_eq!(
        fetch(false, None).await,
        (Some(false), all.map(str::to_string).to_vec())
    );
    assert_eq!(
        fetch(true, None).await,
        (None, vec!["next:WEB_REMIX".to_string()])
    );
}
