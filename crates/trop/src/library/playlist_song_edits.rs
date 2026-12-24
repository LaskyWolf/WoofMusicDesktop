//! Trop/Services/PlaylistSongEdits.swift, plus the desktop's rename and
//! reorder (Rust-only, marked below).
//!
//! `browse/edit_playlist` wants the bare playlist id, but library rows store
//! the browse id (VL…), and `MutationService` forwards that id unchanged.
//! Synced playlists therefore go straight to `edit_playlist` with the prefix
//! stripped; local playlists keep using `MutationService`. Callers reload the
//! playlist afterwards.

use std::collections::{HashMap, HashSet};

use swiftytube::networking::inner_tube_decode::JsonDict;
use swiftytube::networking::playlist_edits::PlaylistEditAction;
use swiftytube::sync::library_sync_models::SyncError;
use swiftytube::sync::library_sync_store::LibrarySyncStore;

use super::playlist_reorder::PlaylistReorder;
use super::sync_bridge::SyncBridge;
use crate::detail::playlist_detail_parser::PlaylistDetailParser;
use crate::downloads::download_covers::LocalSong;

pub struct PlaylistSongEdits;

impl PlaylistSongEdits {
    pub async fn add(
        bridge: &SyncBridge,
        song_id: &str,
        playlist_id: &str,
    ) -> Result<(), SyncError> {
        if !Self::is_synced(bridge, playlist_id)? {
            return Ok(bridge.store.append_to_playlist(song_id, playlist_id)?);
        }
        if LocalSong::is_local(song_id) {
            return Err(SyncError::Store(LocalSong::NOT_ON_YOUTUBE.into()));
        }
        // Not `edit`: YouTube also refuses a song that's already there, and
        // then there's nothing to do.
        Self::send(bridge, playlist_id, vec![Self::adding(song_id)]).await?;
        // Saved now, so the song counts as added before the playlist is opened
        // again. A playlist that was never opened has no saved songs: one
        // alone would pass for the whole list.
        if Self::has_saved_songs(bridge, playlist_id)? {
            bridge.store.append_to_playlist(song_id, playlist_id)?;
        }
        Ok(())
    }

    /// Adds the songs that aren't in the playlist yet. A synced playlist gets
    /// them in a few edits, not one per song. Fails when some can't be added;
    /// the others are.
    pub async fn add_all(
        bridge: &SyncBridge,
        song_ids: &[String],
        playlist_id: &str,
    ) -> Result<(), SyncError> {
        if song_ids.len() < 2 || !Self::is_synced(bridge, playlist_id)? {
            for id in song_ids {
                Self::add(bridge, id, playlist_id).await?;
            }
            return Ok(());
        }
        // YouTube refuses the whole edit when one song is already there, or in
        // it twice. A playlist made just now may not open yet.
        let present = Self::online_row_ids(bridge, playlist_id).await.ok();
        let is_new = present.as_ref().is_some_and(HashMap::is_empty);
        let mut seen: HashSet<String> = present.unwrap_or_default().into_keys().collect();
        let missing: Vec<&String> = (song_ids.iter())
            .filter(|id| !LocalSong::is_local(id) && seen.insert((*id).clone()))
            .collect();
        let saves = is_new || Self::has_saved_songs(bridge, playlist_id)?;
        for batch in missing.chunks(Self::SONGS_PER_EDIT) {
            let actions = batch.iter().map(|id| Self::adding(id)).collect();
            Self::edit(bridge, playlist_id, actions).await?;
            for id in batch.iter().filter(|_| saves) {
                bridge.store.append_to_playlist(id, playlist_id)?;
            }
        }
        if song_ids.iter().any(|id| LocalSong::is_local(id)) {
            return Err(SyncError::Store(LocalSong::NOT_ON_YOUTUBE.into()));
        }
        Ok(())
    }

    const SONGS_PER_EDIT: usize = 50;

    fn adding(song_id: &str) -> JsonDict {
        let action = PlaylistEditAction::AddVideo {
            video_id: song_id.to_owned(),
            set_video_id: None,
        };
        action.dictionary()
    }

    fn has_saved_songs(bridge: &SyncBridge, playlist_id: &str) -> Result<bool, SyncError> {
        let saved = bridge.store.liked_playlist_song_ids_ordered(playlist_id)?;
        Ok(!saved.is_empty())
    }

    /// The row id of each song of a playlist on YouTube Music.
    pub async fn online_row_ids(
        bridge: &SyncBridge,
        playlist_id: &str,
    ) -> Result<HashMap<String, String>, SyncError> {
        let service = bridge.playlist_detail();
        let rows = (service.fetch_playlist_rows(playlist_id, 100, false).await?).rows;
        let rows: Vec<&JsonDict> = rows.iter().collect();
        Ok(PlaylistDetailParser::set_video_ids(&rows))
    }

    /// Removes a song without knowing its row id: a synced playlist's is
    /// looked up on YouTube when it isn't saved.
    pub async fn remove_song(
        bridge: &SyncBridge,
        song_id: &str,
        playlist_id: &str,
    ) -> Result<(), SyncError> {
        let saved = bridge.store.fetch_map_entry(playlist_id, song_id)?;
        let mut row_id = saved.and_then(|entry| entry.set_video_id);
        if row_id.is_none() && Self::is_synced(bridge, playlist_id)? {
            row_id = (Self::online_row_ids(bridge, playlist_id).await?).remove(song_id);
            if row_id.is_none() {
                // It's already gone from YouTube Music.
                return Ok(bridge.store.delete_map_entry(playlist_id, song_id)?);
            }
        }
        Self::remove(bridge, song_id, &row_id.unwrap_or_default(), playlist_id).await
    }

    pub async fn remove(
        bridge: &SyncBridge,
        song_id: &str,
        set_video_id: &str,
        playlist_id: &str,
    ) -> Result<(), SyncError> {
        if !Self::is_synced(bridge, playlist_id)? {
            return bridge
                .mutations
                .remove_from_playlist(playlist_id, song_id, set_video_id)
                .await;
        }
        let action = PlaylistEditAction::RemoveVideo {
            set_video_id: set_video_id.to_owned(),
        };
        Self::edit(bridge, playlist_id, vec![action.dictionary()]).await?;
        bridge.store.delete_map_entry(playlist_id, song_id)?;
        Ok(())
    }

    /// Rust-only: Swift calls `MutationService.renamePlaylist`, which sends the
    /// stored id as is; this sends the bare id like the song edits do.
    pub async fn rename(
        bridge: &SyncBridge,
        playlist_id: &str,
        name: &str,
    ) -> Result<(), SyncError> {
        let saved = bridge.store.fetch_playlist(playlist_id)?;
        if saved.as_ref().is_none_or(|p| p.browse_id.is_some()) {
            let action = PlaylistEditAction::RenamePlaylist {
                name: name.to_owned(),
            };
            Self::edit(bridge, playlist_id, vec![action.dictionary()]).await?;
        }
        if let Some(mut saved) = saved {
            saved.name = name.to_owned();
            bridge.store.save_playlist(&saved)?;
        }
        Ok(())
    }

    /// Moves the row at `from` to `to`, then saves the new order here too.
    /// `rows` are the playlist's songs with their `playlistSetVideoId`.
    /// Synced playlists only: the desktop app makes no local ones.
    /// With `keep_order`, YouTube's order is then made the page's: see `keep_order`.
    pub async fn move_song(
        bridge: &SyncBridge,
        playlist_id: &str,
        mut rows: Vec<(String, Option<String>)>,
        from: usize,
        to: usize,
        keep_order: bool,
    ) -> Result<(), SyncError> {
        if from == to || from.max(to) >= rows.len() {
            return Ok(());
        }
        let moved = rows.remove(from);
        rows.insert(to, moved);
        let (song_ids, set_video_ids): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
        let Some(action) = PlaylistReorder::action(to, &set_video_ids) else {
            return Ok(());
        };
        Self::edit(bridge, playlist_id, vec![action]).await?;
        if keep_order {
            Self::keep_order(bridge, playlist_id, &set_video_ids).await?;
        }
        bridge.store.save_playlist_order(&song_ids, playlist_id)?;
        Ok(())
    }

    /// YouTube can show a playlist sorted, such as newest first, and keep
    /// another order for moves. A move can bring that one back, so after the
    /// first move this puts the page's order on YouTube, in one request so an
    /// interruption can't leave it half done.
    async fn keep_order(
        bridge: &SyncBridge,
        playlist_id: &str,
        page: &[Option<String>],
    ) -> Result<(), SyncError> {
        let rows = bridge
            .playlist_detail()
            .fetch_playlist_rows(playlist_id, 100, false)
            .await?;
        let saved: Vec<Option<String>> = rows
            .rows
            .iter()
            .map(|row| {
                let data = row
                    .get("musicResponsiveListItemRenderer")?
                    .get("playlistItemData")?;
                Some(data.get("playlistSetVideoId")?.as_str()?.to_owned())
            })
            .collect();
        let repairs = PlaylistReorder::repairs(&saved, page);
        if !repairs.is_empty() {
            Self::edit(bridge, playlist_id, repairs).await?;
        }
        Ok(())
    }

    pub fn bare_id(playlist_id: &str) -> &str {
        playlist_id.strip_prefix("VL").unwrap_or(playlist_id)
    }

    /// Same rule as the detail page: only a saved row without a browse id is local.
    pub fn is_synced(bridge: &SyncBridge, playlist_id: &str) -> Result<bool, SyncError> {
        let saved = bridge.store.fetch_playlist(playlist_id)?;
        Ok(saved.is_none_or(|p| p.browse_id.is_some()))
    }

    /// Sends changes to a synced playlist. YouTube can refuse one in an answer
    /// that looks fine except for its status.
    async fn edit(
        bridge: &SyncBridge,
        playlist_id: &str,
        actions: Vec<JsonDict>,
    ) -> Result<(), SyncError> {
        let answer = Self::send(bridge, playlist_id, actions).await?;
        if answer.get("status").and_then(|status| status.as_str()) == Some("STATUS_FAILED") {
            return Err(SyncError::Store(
                "YouTube Music didn't accept the change. Try again.".into(),
            ));
        }
        Ok(())
    }

    async fn send(
        bridge: &SyncBridge,
        playlist_id: &str,
        actions: Vec<JsonDict>,
    ) -> Result<JsonDict, SyncError> {
        let id = Self::bare_id(playlist_id);
        Ok(bridge.client.edit_playlist(id, actions, None, None).await?)
    }
}
