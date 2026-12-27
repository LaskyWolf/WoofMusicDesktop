//! Playlist editing: song edits, rename, reorder, removal, collaborators, cover reply.

use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

use serde_json::{Value, json};
use swiftytube::auth::auth_state::AuthState;
use swiftytube::core::swiftytube_config::SwiftyTubeConfig;
use swiftytube::networking::http_client::{HttpResponse, Session};
use swiftytube::networking::inner_tube_client::InnerTubeClient;
use swiftytube::sync::library_sync_models::{SyncPlaylist, SyncPlaylistEntry};
use swiftytube::sync::library_sync_store::LibrarySyncStore;
use trop::data::database_service::DatabaseService;
use trop::library::playlist_collaborators::PlaylistCollaborators;
use trop::library::playlist_cover_uploader::PlaylistCoverUploader;
use trop::library::playlist_removal::PlaylistRemoval;
use trop::library::playlist_song_edits::PlaylistSongEdits;
use trop::library::sync_bridge::SyncBridge;

type Sent = Arc<Mutex<Vec<(String, Value)>>>;

/// A signed-in bridge whose requests answer `status(endpoint)` with `{}`.
fn bridge(status: impl Fn(&str) -> u16 + Send + Sync + 'static) -> (SyncBridge, Sent) {
    bridge_answering(status, b"{}")
}

fn bridge_answering(
    status: impl Fn(&str) -> u16 + Send + Sync + 'static,
    data: &'static [u8],
) -> (SyncBridge, Sent) {
    bridge_sending(move |endpoint, _| (status(endpoint), data.to_vec()))
}

fn bridge_replying(
    reply: impl Fn(&str, &Value) -> Value + Send + Sync + 'static,
) -> (SyncBridge, Sent) {
    bridge_sending(move |endpoint, body| (200, reply(endpoint, body).to_string().into_bytes()))
}

fn bridge_sending(
    reply: impl Fn(&str, &Value) -> (u16, Vec<u8>) + Send + Sync + 'static,
) -> (SyncBridge, Sent) {
    let sent: Sent = Arc::default();
    let log = sent.clone();
    let session = Session::mock(move |request| {
        let endpoint = request
            .url()
            .path()
            .trim_start_matches("/youtubei/v1/")
            .to_owned();
        let body: Value =
            serde_json::from_slice(request.body().unwrap().as_bytes().unwrap()).unwrap();
        let (status, data) = reply(&endpoint, &body);
        log.lock().unwrap().push((endpoint, body));
        HttpResponse {
            status,
            data,
            ..HttpResponse::default()
        }
    });
    let auth = AuthState {
        sapisid: Some("sapisid".into()),
        cookies: [("SAPISID".to_owned(), "sapisid".to_owned())].into(),
        ..AuthState::default()
    };
    let client = InnerTubeClient::with_session(SwiftyTubeConfig::music(), auth, session);
    let defaults = std::env::temp_dir()
        .join(format!(
            "trop-playlist-edits-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ))
        .join("sync_defaults.json");
    let db = Arc::new(DatabaseService::open_in_memory());
    (SyncBridge::new(Arc::new(client), db, defaults), sent)
}

fn save(bridge: &SyncBridge, id: &str, browse_id: Option<&str>) {
    bridge
        .store
        .insert_or_replace_playlist(&SyncPlaylist {
            id: id.into(),
            browse_id: browse_id.map(str::to_owned),
            name: "Old".into(),
            thumbnail_url: None,
            is_editable: true,
            bookmarked_at: Some(UNIX_EPOCH),
            remote_song_count: None,
            is_auto_sync: false,
        })
        .unwrap();
}

fn rows(set_ids: &[&str]) -> Vec<(String, Option<String>)> {
    set_ids
        .iter()
        .map(|id| (format!("song-{id}"), Some((*id).to_owned())))
        .collect()
}

#[test]
fn bare_id_strips_the_browse_prefix() {
    assert_eq!(PlaylistSongEdits::bare_id("VLPLx"), "PLx");
    assert_eq!(PlaylistSongEdits::bare_id("PLx"), "PLx");
}

#[tokio::test]
async fn synced_edits_send_the_bare_id() {
    let (bridge, sent) = bridge(|_| 200);
    save(&bridge, "VLPLx", Some("VLPLx"));

    PlaylistSongEdits::add(&bridge, "song", "VLPLx", false)
        .await
        .unwrap();
    PlaylistSongEdits::rename(&bridge, "VLPLx", "New")
        .await
        .unwrap();
    PlaylistSongEdits::move_song(&bridge, "VLPLx", rows(&["a", "b"]), 1, 0, false)
        .await
        .unwrap();

    let sent = sent.lock().unwrap();
    let actions: Vec<_> = sent
        .iter()
        .map(|(endpoint, body)| {
            assert_eq!(endpoint, "browse/edit_playlist");
            assert_eq!(body["playlistId"], "PLx");
            body["actions"][0]["action"].as_str().unwrap().to_owned()
        })
        .collect();
    assert_eq!(
        actions,
        [
            "ACTION_ADD_VIDEO",
            "ACTION_SET_PLAYLIST_NAME",
            "ACTION_MOVE_VIDEO_BEFORE"
        ]
    );
    assert_eq!(
        bridge.store.fetch_playlist("VLPLx").unwrap().unwrap().name,
        "New"
    );
}

#[tokio::test]
async fn removal_falls_back_when_youtube_rejects_the_first_call() {
    let (bridge, sent) = bridge(|endpoint| {
        if endpoint == "playlist/delete" {
            403
        } else {
            200
        }
    });
    save(&bridge, "VLPLx", Some("VLPLx"));

    PlaylistRemoval::remove(&bridge, "VLPLx", true)
        .await
        .unwrap();

    let sent = sent.lock().unwrap();
    let endpoints: Vec<_> = sent.iter().map(|(endpoint, _)| endpoint.as_str()).collect();
    assert_eq!(endpoints, ["playlist/delete", "like/removelike"]);
    assert_eq!(sent[1].1["target"]["playlistId"], "PLx");
    assert!(bridge.store.fetch_playlist("VLPLx").unwrap().is_none());
}

#[tokio::test]
async fn removing_a_local_playlist_stays_offline() {
    let (bridge, sent) = bridge(|_| 500);
    save(&bridge, "local", None);

    PlaylistRemoval::remove(&bridge, "local", true)
        .await
        .unwrap();

    assert!(sent.lock().unwrap().is_empty());
    assert!(bridge.store.fetch_playlist("local").unwrap().is_none());
}

#[test]
fn collaborators_owner_first_with_channel() {
    let person = |name: &str, channel: &str| {
        json!({ "contentListItemViewModel": {
            "title": { "content": name },
            "avatar": { "avatarViewModel": { "image": { "sources": [{ "url": format!("https://a/{name}") }] } } },
            "rendererContext": { "commandContext": { "onTap": { "innertubeCommand": {
                "browseEndpoint": { "browseId": channel } } } } }
        } })
    };
    let json = json!({ "content": { "engagementPanelSectionListRenderer": { "content": {
        "playlistCollaborationViewModel": { "playlistCollaborators": [
            person("Ann", "UCann"), person("Bob", "FEnot-a-channel"), { "other": {} }
        ] } } } } });
    let people = PlaylistCollaborators::parse(json.as_object().unwrap());
    assert_eq!(people.len(), 2);
    assert!(people[0].is_owner && !people[1].is_owner);
    assert_eq!(people[0].channel_id.as_deref(), Some("UCann"));
    assert_eq!(people[1].channel_id, None);
    assert_eq!(people[1].avatar_url.as_deref(), Some("https://a/Bob"));
}

#[test]
fn cover_reply_carries_the_new_url() {
    let reply = json!({ "status": "STATUS_SUCCEEDED", "newHeader": {
        "musicEditablePlaylistDetailHeaderRenderer": { "header": { "musicResponsiveHeaderRenderer": {
            "thumbnail": { "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [
                { "url": "https://small" }, { "url": "https://large" }
            ] } } } } } } } });
    assert_eq!(
        PlaylistCoverUploader::new_cover_url(reply.as_object().unwrap()).as_deref(),
        Some("https://large")
    );
}

/// YouTube can refuse a move in an answer with status 200. Adding a song that
/// is already there is refused the same way, and is fine.
#[tokio::test]
async fn a_refused_move_fails_and_keeps_the_saved_order() {
    let (bridge, _) = bridge_answering(|_| 200, br#"{"status":"STATUS_FAILED"}"#);
    save(&bridge, "VLPLx", Some("VLPLx"));
    let order = || {
        bridge
            .store
            .liked_playlist_song_ids_ordered("VLPLx")
            .unwrap()
    };
    for (position, song_id) in ["song-a", "song-b"].iter().enumerate() {
        bridge
            .store
            .insert_map_ignoring_conflicts(&SyncPlaylistEntry {
                playlist_id: "VLPLx".into(),
                song_id: (*song_id).into(),
                position: position as i64,
                set_video_id: None,
            })
            .unwrap();
    }
    PlaylistSongEdits::move_song(&bridge, "VLPLx", rows(&["a", "b"]), 1, 0, false)
        .await
        .unwrap_err();
    assert_eq!(order(), ["song-a", "song-b"]);
    PlaylistSongEdits::add(&bridge, "song-a", "VLPLx", false)
        .await
        .unwrap();

    let order_saved = ["song-b".to_owned(), "song-a".to_owned()];
    bridge
        .store
        .save_playlist_order(&order_saved, "VLPLx")
        .unwrap();
    assert_eq!(order(), order_saved);
}

/// How many songs each edit adds, among what was sent.
fn edits(sent: &Sent) -> Vec<usize> {
    (sent.lock().unwrap().iter())
        .filter(|(endpoint, _)| endpoint == "browse/edit_playlist")
        .map(|(_, body)| body["actions"].as_array().unwrap().len())
        .collect()
}

#[tokio::test]
async fn many_songs_join_a_synced_playlist_in_few_edits() {
    let (bridge, sent) = bridge(|_| 200);
    save(&bridge, "VLPLx", Some("VLPLx"));
    bridge.store.append_to_playlist("first", "VLPLx").unwrap();
    let mut songs: Vec<String> = (0..60).map(|n| format!("song-{n}")).collect();
    songs.push("song-0".into());
    songs.push("local-file".into());

    let result = PlaylistSongEdits::add_all(&bridge, &songs, "VLPLx", false).await;

    assert!(result.is_err(), "a song from a file can't join");
    assert_eq!(edits(&sent), [50, 10], "the others do, each once");
    let saved = (bridge.store)
        .liked_playlist_song_ids_ordered("VLPLx")
        .unwrap();
    assert_eq!((saved.len(), saved[0].as_str()), (61, "first"));
    assert_eq!(saved[60], "song-59", "in their order, at the end");
}

#[tokio::test]
async fn a_song_added_to_a_playlist_never_opened_is_not_its_whole_list() {
    let (bridge, _) = bridge(|_| 200);
    save(&bridge, "VLPLx", Some("VLPLx"));
    PlaylistSongEdits::add(&bridge, "a", "VLPLx", false)
        .await
        .unwrap();
    let saved = bridge.store.liked_playlist_song_ids_ordered("VLPLx");
    assert!(saved.unwrap().is_empty());
}

#[test]
fn playlists_that_hold_every_song() {
    let (bridge, _) = bridge(|_| 200);
    for (song, playlist) in [("a", "one"), ("b", "one"), ("a", "two")] {
        bridge.store.append_to_playlist(song, playlist).unwrap();
    }
    let having = |ids: &[&str]| {
        let ids: Vec<String> = ids.iter().map(|id| (*id).into()).collect();
        let mut found: Vec<_> = bridge
            .store
            .playlists_containing(&ids)
            .unwrap()
            .into_iter()
            .collect();
        found.sort();
        found
    };
    assert_eq!(having(&["a"]), ["one", "two"]);
    assert_eq!(having(&["a", "b"]), ["one"]);
}

#[tokio::test]
async fn removing_a_cover_forgets_it_here_too() {
    let (bridge, sent) = bridge_answering(|_| 200, br#"{"status":"STATUS_SUCCEEDED"}"#);
    save(&bridge, "VLPLx", Some("VLPLx"));
    let mut playlist = bridge.store.fetch_playlist("VLPLx").unwrap().unwrap();
    playlist.thumbnail_url = Some("https://example.com/cover".into());
    bridge.store.save_playlist(&playlist).unwrap();

    PlaylistCoverUploader::remove_cover(&bridge, "VLPLx")
        .await
        .unwrap();

    let action = sent.lock().unwrap()[0].1["actions"][0]["action"].clone();
    assert_eq!(action, "ACTION_REMOVE_CUSTOM_THUMBNAIL");
    let saved = bridge.store.fetch_playlist("VLPLx").unwrap().unwrap();
    assert_eq!(saved.thumbnail_url, None);
}

/// A signed-in bridge over a playlist on YouTube that holds `rows` and shows
/// them in the order called `sort`. The row id of an added song is `row-` and its id.
fn bridge_over(sort: &'static str, rows: &'static [&'static str]) -> (SyncBridge, Sent) {
    use base64::prelude::{BASE64_URL_SAFE, Engine};
    let key = BASE64_URL_SAFE.encode(format!("\u{12}<key_VLPLx_{sort} "));
    let page = json!({ "contents": { "twoColumnBrowseResultsRenderer": { "secondaryContents": {
        "sectionListRenderer": { "contents": [{ "musicPlaylistShelfRenderer": {
            "header": { "musicSideAlignedItemRenderer": { "startItems": [{
                "sortFilterSubMenuRenderer": { "subMenuItems": [
                    { "selected": false },
                    { "selected": true, "navigationEndpoint": { "executeEntityCommand": {
                        "commandEntityKey": key.replace('=', "%3D") } } },
                ] } }] } },
            "contents": rows.iter().map(|id| json!({ "musicResponsiveListItemRenderer": {
                "playlistItemData": { "videoId": id, "playlistSetVideoId": format!("row-{id}") }
            } })).collect::<Vec<_>>(),
        } }] } } } } });
    bridge_replying(move |endpoint, body| {
        if endpoint == "browse" {
            return page.clone();
        }
        let added: Vec<Value> = (body["actions"].as_array().into_iter().flatten())
            .filter_map(|action| action["addedVideoId"].as_str())
            .map(|id| {
                json!({ "playlistEditVideoAddedResultData": {
                "videoId": id, "setVideoId": format!("row-{id}") } })
            })
            .collect();
        json!({ "status": "STATUS_SUCCEEDED", "playlistEditResults": added })
    })
}

/// YouTube's order after the edits that were sent, by row id.
fn online_order(sent: &Sent, rows: &[&str]) -> Vec<String> {
    let mut order: Vec<String> = rows.iter().map(|id| format!("row-{id}")).collect();
    for (_, body) in sent.lock().unwrap().iter() {
        for action in body["actions"].as_array().into_iter().flatten() {
            if let Some(id) = action["addedVideoId"].as_str() {
                order.push(format!("row-{id}"));
            } else {
                let moved = action["setVideoId"].as_str().unwrap();
                let below = action["movedSetVideoIdSuccessor"].as_str().unwrap();
                order.retain(|id| id != moved);
                let at = order.iter().position(|id| id == below).unwrap();
                order.insert(at, moved.to_owned());
            }
        }
    }
    order
}

#[tokio::test]
async fn added_songs_go_to_the_top_of_a_playlist_in_manual_order() {
    let songs: Vec<String> = (0..60).map(|n| format!("new-{n}")).collect();
    for count in [1, 60] {
        let (bridge, sent) = bridge_over("NO_SORT", &["a", "b"]);
        save(&bridge, "VLPLx", Some("VLPLx"));
        save(&bridge, "local", None);
        for playlist in ["VLPLx", "local"] {
            bridge.store.append_to_playlist("a", playlist).unwrap();
            bridge.store.append_to_playlist("b", playlist).unwrap();
            PlaylistSongEdits::add_all(&bridge, &songs[..count], playlist, true)
                .await
                .unwrap();
            let mut wanted = songs[..count].to_vec();
            wanted.extend(["a".to_owned(), "b".to_owned()]);
            let saved = bridge.store.liked_playlist_song_ids_ordered(playlist);
            assert_eq!(saved.unwrap(), wanted);
            let wanted: Vec<_> = wanted.iter().map(|id| format!("row-{id}")).collect();
            assert_eq!(online_order(&sent, &["a", "b"]), wanted);
        }
    }
}

#[tokio::test]
async fn added_songs_leave_a_sorted_playlist_sorted() {
    for (sort, on_top) in [("NEWEST_ADDED", true), ("NO_SORT", false)] {
        let (bridge, sent) = bridge_over(sort, &["a", "b"]);
        save(&bridge, "VLPLx", Some("VLPLx"));
        bridge.store.append_to_playlist("a", "VLPLx").unwrap();
        PlaylistSongEdits::add(&bridge, "new", "VLPLx", on_top)
            .await
            .unwrap();
        assert_eq!(
            online_order(&sent, &["a", "b"]),
            ["row-a", "row-b", "row-new"]
        );
        let saved = bridge.store.liked_playlist_song_ids_ordered("VLPLx");
        assert_eq!(saved.unwrap(), ["a", "new"]);
    }
}
