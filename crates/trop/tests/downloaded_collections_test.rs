use std::time::SystemTime;

use trop::database::database_service::DatabaseService;
use trop::database::entities::downloaded_track_entity::DownloadedTrackEntity;
use trop::database::entities::song_entity::SongEntity;
use trop::services::downloaded_collections::{DownloadedCollections, SavedPlaylist};

fn song(id: &str) -> SongEntity {
    SongEntity {
        id: id.into(),
        title: id.into(),
        artist_name: None,
        album_name: None,
        duration: 1,
        thumbnail_url: None,
        liked: false,
        total_play_time: 0,
        in_library: None,
        library_add_token: String::new(),
        library_remove_token: String::new(),
        is_episode: false,
        is_uploaded: false,
        is_video: false,
        create_date: SystemTime::now(),
        modify_date: SystemTime::now(),
        is_unavailable: false,
    }
}

fn saved(id: &str) -> DownloadedTrackEntity {
    DownloadedTrackEntity {
        id: id.into(),
        title: id.into(),
        artist: String::new(),
        duration: 1,
        thumbnail_url: None,
        local_path: format!("{id}.m4a"),
        downloaded_at: SystemTime::now(),
    }
}

#[test]
fn collections_with_every_song_saved_are_complete() {
    let db = DatabaseService::open_in_memory();
    for id in ["a", "b", "c"] {
        db.insert(&song(id)).unwrap();
    }
    // A playlist under its VL id, and an album saved by `save_album_songs`.
    for song_id in ["a", "b"] {
        db.write(|tx| {
            tx.execute(
                "INSERT INTO playlist_song_map (playlist_id, song_id, position) VALUES ('VLPLx', ?, 0)",
                [song_id],
            )
        })
        .unwrap();
    }
    DownloadedCollections::save_album_songs(&db, "MPREb_1", &["b".into(), "c".into()]).unwrap();

    assert_eq!(
        DownloadedCollections::read(&db).unwrap(),
        DownloadedCollections::default()
    );

    db.insert(&saved("a")).unwrap();
    db.insert(&saved("b")).unwrap();
    let collections = DownloadedCollections::read(&db).unwrap();
    // The playlist answers to its bare id and its VL id.
    assert!(collections.is_complete("PLx") && collections.is_complete("VLPLx"));
    assert!(collections.has_downloads("PLx"));
    // The album has "b" saved but not "c".
    assert!(!collections.is_complete("MPREb_1"));
    assert!(collections.has_downloads("MPREb_1"));

    db.insert(&saved("c")).unwrap();
    assert!(
        DownloadedCollections::read(&db)
            .unwrap()
            .is_complete("MPREb_1")
    );

    // Saving again replaces the album's songs.
    DownloadedCollections::save_album_songs(&db, "MPREb_1", &["c".into()]).unwrap();
    let count: i64 = db
        .read(|c| c.query_row("SELECT COUNT(*) FROM album_song", [], |r| r.get(0)))
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn saved_playlists_count_their_saved_songs_and_show_the_first_ones_cover() {
    let db = DatabaseService::open_in_memory();
    let cover = |id: &str| Some(format!("https://example.com/{id}"));
    for id in ["a", "b", "c"] {
        db.insert(&song(id)).unwrap();
        let track = DownloadedTrackEntity {
            thumbnail_url: cover(id),
            ..saved(id)
        };
        if id != "a" {
            db.insert(&track).unwrap();
        }
    }
    db.write(|tx| {
        tx.execute_batch(
            "INSERT INTO playlist (id, name, bookmarked_at) VALUES
                ('old', 'Old', '2026-01-01'), ('new', 'New', '2026-02-01'),
                ('gone', 'Not in the library', NULL), ('LM', 'Liked Music', '2026-03-01'),
                ('empty', 'Nothing saved', '2026-04-01');
             INSERT INTO playlist_song_map (playlist_id, song_id, position) VALUES
                ('old', 'a', 0), ('old', 'c', 2), ('old', 'b', 1), ('new', 'c', 0),
                ('gone', 'b', 0), ('LM', 'b', 0), ('empty', 'a', 0);",
        )
    })
    .unwrap();
    let found: Vec<_> = SavedPlaylist::read(&db)
        .unwrap()
        .into_iter()
        .map(|p| (p.id, p.song_count, p.cover_url))
        .collect();
    assert_eq!(
        found,
        [("new".into(), 1, cover("c")), ("old".into(), 2, cover("b"))]
    );
}
