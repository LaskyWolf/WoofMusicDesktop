//! The copy of a playlist's page kept in the database: `persist` and
//! `localInfo` of `Trop/Detail/PlaylistDetailView.swift`.

use crate::database::database_service::{ConflictResolution, DatabaseService};
use crate::database::entities::playlist_entity::PlaylistEntity;
use crate::database::entities::playlist_song_map::PlaylistSongMap;
use crate::database::entities::song_entity::SongEntity;
use crate::detail::detail_models::PlaylistDetailInfo;
use crate::networking::models::yt_item::SongItem;
use crate::services::personalization_service::song_item;

/// Saves the songs, so they can be searched for and the playlist opens offline.
pub fn save(db: &DatabaseService, info: &PlaylistDetailInfo) -> rusqlite::Result<()> {
    let id = &info.playlist_id;
    let browse_id = if id.starts_with("VL") {
        id.clone()
    } else {
        format!("VL{id}")
    };
    db.write(|tx| {
        let existing = DatabaseService::fetch_one_in::<PlaylistEntity>(tx, id)?;
        let mut playlist = PlaylistEntity::merging(
            existing.as_ref(),
            id,
            Some(browse_id),
            &info.title,
            info.songs.len() as i64,
            info.thumbnail_url.clone(),
        );
        // Library sync can't tell owned playlists apart; the page's header can.
        playlist.is_editable |= info.is_editable;
        DatabaseService::save_in(tx, &playlist)?;

        tx.execute("DELETE FROM playlist_song_map WHERE playlist_id = ?", [id])?;
        for (index, song) in info.songs.iter().enumerate() {
            let existing = DatabaseService::fetch_one_in::<SongEntity>(tx, &song.video_id)?;
            let mut entity = SongEntity::merging(
                existing.as_ref(),
                &song.video_id,
                &song.title,
                song.artists.first().map(|artist| artist.name.clone()),
                song.album.clone(),
                song.duration,
                song.thumbnail_url.clone(),
            );
            entity.is_unavailable = !song.is_available();
            DatabaseService::save_in(tx, &entity)?;
            let map = PlaylistSongMap {
                id: None,
                playlist_id: id.clone(),
                song_id: song.video_id.clone(),
                position: index as i64,
                set_video_id: info.set_video_ids.get(index).cloned().flatten(),
            };
            DatabaseService::insert_in(tx, &map, ConflictResolution::Ignore)?;
        }
        Ok(())
    })
}

/// The saved copy; `None` without one, or without songs.
pub fn load(db: &DatabaseService, id: &str) -> rusqlite::Result<Option<PlaylistDetailInfo>> {
    let Some(playlist) = db.fetch_one::<PlaylistEntity>(id)? else {
        return Ok(None);
    };
    let songs: Vec<SongEntity> = db.fetch_all_sql(
        "SELECT s.* FROM song s
         INNER JOIN playlist_song_map m ON m.song_id = s.id
         WHERE m.playlist_id = ?
         ORDER BY m.position, m.id",
        [id],
    )?;
    if songs.is_empty() {
        return Ok(None);
    }
    let songs: Vec<SongItem> = songs.iter().map(song_item).collect();
    Ok(Some(PlaylistDetailInfo {
        title: playlist.name,
        song_count: songs.len() as i64,
        duration: songs.iter().map(|song| song.duration).sum(),
        thumbnail_url: playlist.thumbnail_url,
        playlist_id: id.to_owned(),
        is_editable: playlist.is_editable,
        set_video_ids: vec![None; songs.len()],
        songs,
        ..PlaylistDetailInfo::default()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_playlist_opens_in_its_order_and_keeps_its_place_in_the_library() {
        let db = DatabaseService::open_in_memory();
        assert_eq!(load(&db, "PL1").unwrap(), None);
        let song = |id: &str| SongItem {
            video_id: id.to_owned(),
            title: id.to_uppercase(),
            duration: 60,
            ..SongItem::default()
        };
        let mut info = PlaylistDetailInfo {
            title: "Walks".to_owned(),
            playlist_id: "PL1".to_owned(),
            songs: vec![song("b"), song("a")],
            set_video_ids: vec![Some("set".to_owned()), None],
            ..PlaylistDetailInfo::default()
        };
        save(&db, &info).unwrap();
        let mut playlist = db.fetch_one::<PlaylistEntity>("PL1").unwrap().unwrap();
        playlist.bookmarked_at = Some(std::time::SystemTime::UNIX_EPOCH);
        db.save(&playlist).unwrap();

        info.songs = vec![song("c"), song("b")];
        save(&db, &info).unwrap();
        let saved = load(&db, "PL1").unwrap().unwrap();
        let ids: Vec<_> = saved.songs.iter().map(|s| s.video_id.as_str()).collect();
        assert_eq!(ids, ["c", "b"]);
        assert_eq!((saved.title.as_str(), saved.duration), ("Walks", 120));
        let playlist = db.fetch_one::<PlaylistEntity>("PL1").unwrap().unwrap();
        assert!(playlist.bookmarked_at.is_some());
    }
}
