// SwiftyTube/Music/Sync/MutationService.swift. Each mutation writes the store
// first, then calls YouTube Music, and rolls the store back if that fails.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use reqwest::Url;
use serde_json::Value;

use super::library_browse_parser::LibraryBrowseParser;
use super::library_sync_models::{
    SongMetadata, SyncAlbum, SyncError, SyncPlaylist, SyncPlaylistEntry, SyncPodcast, SyncSong,
};
use super::library_sync_store::LibrarySyncStore;
use super::youtube_music_watch_parser::YouTubeMusicWatchParser;
use crate::core::swiftytube_log::SwiftyTubeLog;
use crate::networking::inner_tube_client::{BrowseArgs, InnerTubeClient, PlayerArgs};
use crate::networking::inner_tube_decode::{InnerTubeDecode, JsonDict, as_string};
use crate::networking::inner_tube_error::InnerTubeError;
use crate::networking::playlist_edits::{OptimisticMutation, PlaylistEditAction};

#[derive(Default)]
struct OrphanRepairState {
    last_orphan_repair: Option<Instant>,
    unrecoverable_orphans: HashSet<String>,
}

pub struct MutationService {
    client: Arc<InnerTubeClient>,
    store: Arc<dyn LibrarySyncStore>,
    /// Swift actor state; locked only between `.await`s.
    orphans: Mutex<OrphanRepairState>,
    /// One lock per playlist being edited, by bare id.
    editing_playlists: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl MutationService {
    const ORPHAN_REPAIR_INTERVAL: Duration = Duration::from_secs(10 * 60);
    const ORPHAN_REPAIR_BATCH_SIZE: usize = 10;

    pub fn new(client: Arc<InnerTubeClient>, store: Arc<dyn LibrarySyncStore>) -> Self {
        Self {
            client,
            store,
            orphans: Mutex::default(),
            editing_playlists: Mutex::default(),
        }
    }

    fn orphans(&self) -> std::sync::MutexGuard<'_, OrphanRepairState> {
        self.orphans.lock().unwrap_or_else(|e| e.into_inner())
    }

    async fn enrich_empty_song(&self, song: SyncSong) -> SyncSong {
        if !song.title.is_empty() {
            return song;
        }
        match self.fetch_song_metadata(&song.id).await {
            Ok(Some(metadata)) => SyncSong::merging_metadata(&song, &metadata),
            _ => song,
        }
    }

    /// The stored song, or a skeleton filled from `player` metadata.
    async fn stored_or_enriched(
        &self,
        video_id: &str,
        liked: bool,
        add_token: &str,
    ) -> Result<SyncSong, SyncError> {
        Ok(match self.store.fetch_song(video_id)? {
            Some(existing) => existing,
            None => {
                self.enrich_empty_song(SyncSong::skeleton(video_id, liked, add_token))
                    .await
            }
        })
    }

    async fn fetch_song_metadata(
        &self,
        video_id: &str,
    ) -> Result<Option<SongMetadata>, InnerTubeError> {
        let json = self
            .client
            .player(PlayerArgs {
                video_id: video_id.to_string(),
                ..PlayerArgs::default()
            })
            .await?;
        let Some(info) = YouTubeMusicWatchParser::watch(&json) else {
            return Ok(None);
        };
        Ok(Some(SongMetadata {
            title: info.title,
            artist_name: info.artist_name,
            thumbnail_url: info.thumbnail_url,
            duration: info.duration_seconds,
            album_name: None,
        }))
    }

    /// Fills up to 10 songs the store references but has no row for, at most
    /// once every 10 minutes. Songs whose metadata comes back empty are not retried.
    pub async fn repair_orphan_songs(&self) {
        let unrecoverable = {
            let mut state = self.orphans();
            if let Some(last) = state.last_orphan_repair
                && last.elapsed() < Self::ORPHAN_REPAIR_INTERVAL
            {
                return;
            }
            state.last_orphan_repair = Some(Instant::now());
            state.unrecoverable_orphans.clone()
        };
        let Ok(ids) = self.store.fetch_orphan_song_ids() else {
            return;
        };
        let orphans: Vec<String> = ids
            .into_iter()
            .filter(|id| !unrecoverable.contains(id))
            .take(Self::ORPHAN_REPAIR_BATCH_SIZE)
            .collect();
        for id in orphans {
            match self.fetch_song_metadata(&id).await {
                Ok(Some(metadata)) if !metadata.title.is_empty() => {
                    let repaired =
                        SyncSong::merging_metadata(&SyncSong::skeleton(&id, false, ""), &metadata);
                    let _ = self.store.insert_song_ignoring_conflicts(&repaired);
                }
                Ok(_) => {
                    self.orphans().unrecoverable_orphans.insert(id);
                }
                Err(_) => {}
            }
        }
    }

    pub async fn like_song(&self, video_id: &str) -> Result<(), SyncError> {
        let original = self.stored_or_enriched(video_id, false, "").await?;
        let mut song = original.clone();
        song.liked = true;
        song.modify_date = SystemTime::now();
        // Liked Songs lists the newest like first, not the song first played last.
        if !original.liked {
            song.create_date = song.modify_date;
        }
        self.store.save_song(&song)?;
        OptimisticMutation::attempting_remote(
            async {
                self.client.like(video_id, None, None).await?;
                Ok(())
            },
            async {
                let _ = self.store.save_song(&original);
            },
        )
        .await
    }

    pub async fn unlike_song(&self, video_id: &str) -> Result<(), SyncError> {
        let original = self.stored_or_enriched(video_id, true, "").await?;
        let mut song = original.clone();
        song.liked = false;
        song.modify_date = SystemTime::now();
        self.store.save_song(&song)?;
        OptimisticMutation::attempting_remote(
            async {
                self.client.unlike(video_id, None, None).await?;
                Ok(())
            },
            async {
                let _ = self.store.save_song(&original);
            },
        )
        .await
    }

    pub async fn add_to_library(&self, video_id: &str, add_token: &str) -> Result<(), SyncError> {
        let original = self.stored_or_enriched(video_id, false, add_token).await?;
        let mut song = original.clone();
        song.in_library = song.in_library.or(Some(SystemTime::now()));
        song.modify_date = SystemTime::now();
        self.store.save_song(&song)?;
        if add_token.is_empty() {
            return Ok(());
        }
        OptimisticMutation::attempting_remote(
            async {
                self.client
                    .feedback(&[add_token.to_string()], None, None)
                    .await?;
                Ok(())
            },
            async {
                let _ = self.store.save_song(&original);
            },
        )
        .await
    }

    pub async fn remove_from_library(
        &self,
        video_id: &str,
        remove_token: &str,
    ) -> Result<(), SyncError> {
        let original = self.store.fetch_song(video_id)?;
        if let Some(mut existing) = original.clone() {
            existing.in_library = None;
            existing.modify_date = SystemTime::now();
            self.store.save_song(&existing)?;
        }
        if remove_token.is_empty() {
            return Ok(());
        }
        OptimisticMutation::attempting_remote(
            async {
                self.client
                    .feedback(&[remove_token.to_string()], None, None)
                    .await?;
                Ok(())
            },
            async {
                if let Some(original) = &original {
                    let _ = self.store.save_song(original);
                }
            },
        )
        .await
    }

    /// `edit_playlist`/`playlist/*` endpoints want the bare playlist id;
    /// callers may hold the `VL…` browse id.
    fn remote_playlist_id(playlist_id: &str) -> &str {
        LibraryBrowseParser::normalize_playlist_id(playlist_id)
    }

    // MARK: - Playlist edits

    /// Waits for earlier edits of the playlist, in the order they came, so a rollback only ever
    /// undoes its own entries. The edit ends when the guard drops.
    async fn begin_editing(&self, playlist_id: &str) -> tokio::sync::OwnedMutexGuard<()> {
        let turn = {
            let mut editing = self
                .editing_playlists
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            // Playlists nobody edits or waits for any more.
            editing.retain(|_, turn| Arc::strong_count(turn) > 1);
            editing
                .entry(Self::remote_playlist_id(playlist_id).to_string())
                .or_default()
                .clone()
        };
        turn.lock_owned().await
    }

    /// A playlist without a browse id (or unknown to the store) lives only on this device.
    /// A failed lookup must not pass for a local playlist and skip YouTube.
    fn is_local_playlist(&self, playlist_id: &str) -> Result<bool, SyncError> {
        let entity = self.store.fetch_playlist(playlist_id)?;
        Ok(entity.is_none_or(|p| p.browse_id.is_none()))
    }

    /// An edit answered with a status that isn't success was refused, even with HTTP 200
    fn require_success(reply: &JsonDict) -> Result<(), SyncError> {
        match as_string(reply.get("status")) {
            Some(status) if status != "STATUS_SUCCEEDED" => {
                SwiftyTubeLog::error(&format!("edit_playlist status={status}"));
                Err(SyncError::PlaylistEditRefused {
                    status: status.to_string(),
                })
            }
            _ => Ok(()),
        }
    }

    /// Sends `actions` for the playlist; fails when YouTube refuses them.
    async fn edit_remote_playlist(
        &self,
        playlist_id: &str,
        actions: &[PlaylistEditAction],
    ) -> Result<(), SyncError> {
        let actions = PlaylistEditAction::dictionaries(actions);
        let remote_id = Self::remote_playlist_id(playlist_id);
        let reply = self
            .client
            .edit_playlist(remote_id, actions, None, None)
            .await?;
        Self::require_success(&reply)
    }

    /// Swift default: `set_video_id: None`.
    pub async fn add_to_playlist(
        &self,
        playlist_id: &str,
        song_id: &str,
        set_video_id: Option<&str>,
    ) -> Result<(), SyncError> {
        let _turn = self.begin_editing(playlist_id).await;
        let is_local = self.is_local_playlist(playlist_id)?;
        // A song already in the playlist keeps its entry if YouTube refuses
        let inserted = self.store.insert_map_if_absent(&SyncPlaylistEntry {
            playlist_id: playlist_id.to_string(),
            song_id: song_id.to_string(),
            position: 0,
            set_video_id: set_video_id.map(str::to_string),
        })?;
        if is_local {
            return Ok(());
        }
        let actions = [PlaylistEditAction::AddVideo {
            video_id: song_id.to_string(),
            set_video_id: set_video_id.map(str::to_string),
        }];
        OptimisticMutation::attempting_remote(
            self.edit_remote_playlist(playlist_id, &actions),
            async {
                if inserted {
                    let _ = self.store.delete_map_entry(playlist_id, song_id);
                }
            },
        )
        .await
    }

    /// Adds every song of `source_playlist_id` to `playlist_id` in one edit; `song_ids` are its songs, stored locally first
    pub async fn add_playlist_to_playlist(
        &self,
        playlist_id: &str,
        source_playlist_id: &str,
        song_ids: &[String],
    ) -> Result<(), SyncError> {
        let _turn = self.begin_editing(playlist_id).await;
        let is_local = self.is_local_playlist(playlist_id)?;
        // Only entries this call adds are undone; songs already in the playlist keep theirs
        let mut added: Vec<&String> = Vec::new();
        let undo = |added: &[&String]| {
            for song_id in added {
                if let Err(error) = self.store.delete_map_entry(playlist_id, song_id) {
                    SwiftyTubeLog::error(&format!(
                        "Couldn't undo {song_id} in {playlist_id}: {error}"
                    ));
                }
            }
        };
        for song_id in song_ids {
            let inserted = self.store.insert_map_if_absent(&SyncPlaylistEntry {
                playlist_id: playlist_id.to_string(),
                song_id: song_id.clone(),
                position: 0,
                set_video_id: None,
            });
            match inserted {
                Ok(true) => added.push(song_id),
                Ok(false) => {}
                Err(error) => {
                    undo(&added);
                    return Err(error.into());
                }
            }
        }
        if is_local {
            return Ok(());
        }
        let actions = [PlaylistEditAction::AddPlaylist {
            playlist_id: source_playlist_id.to_string(),
        }];
        OptimisticMutation::attempting_remote(
            self.edit_remote_playlist(playlist_id, &actions),
            async { undo(&added) },
        )
        .await
    }

    pub async fn remove_from_playlist(
        &self,
        playlist_id: &str,
        song_id: &str,
        set_video_id: &str,
    ) -> Result<(), SyncError> {
        let _turn = self.begin_editing(playlist_id).await;
        if !self.is_local_playlist(playlist_id)? {
            let actions = PlaylistEditAction::dictionaries(&[PlaylistEditAction::RemoveVideo {
                set_video_id: set_video_id.to_string(),
            }]);
            self.client
                .edit_playlist(Self::remote_playlist_id(playlist_id), actions, None, None)
                .await?;
        }
        self.store.delete_map_entry(playlist_id, song_id)?;
        Ok(())
    }

    /// Swift default: `description: None`. Returns the new playlist id.
    pub async fn create_playlist(
        &self,
        title: &str,
        description: Option<&str>,
    ) -> Result<String, SyncError> {
        let json = self
            .client
            .create_playlist(title, description, None, None)
            .await?;
        let playlist_id = PlaylistEditAction::extract_playlist_id(&json)
            .ok_or(SyncError::PlaylistCreationFailed)?;
        self.store.insert_or_replace_playlist(&SyncPlaylist {
            id: playlist_id.clone(),
            browse_id: Some(format!("VL{playlist_id}")),
            name: title.to_string(),
            thumbnail_url: None,
            is_editable: true,
            bookmarked_at: Some(SystemTime::now()),
            remote_song_count: Some(0),
            is_auto_sync: false,
        })?;
        Ok(playlist_id)
    }

    pub async fn delete_playlist(&self, playlist_id: &str) -> Result<(), SyncError> {
        let _turn = self.begin_editing(playlist_id).await;
        if !self.is_local_playlist(playlist_id)? {
            self.client
                .delete_playlist(Self::remote_playlist_id(playlist_id), None, None)
                .await?;
        }
        self.store.delete_maps_for_playlist(playlist_id)?;
        self.store.delete_playlist(playlist_id)?;
        Ok(())
    }

    pub async fn rename_playlist(
        &self,
        playlist_id: &str,
        new_name: &str,
    ) -> Result<(), SyncError> {
        let Some(mut entity) = self.store.fetch_playlist(playlist_id).ok().flatten() else {
            return Err(SyncError::PlaylistNotFound);
        };
        if entity.browse_id.is_some() {
            let actions = PlaylistEditAction::dictionaries(&[PlaylistEditAction::RenamePlaylist {
                name: new_name.to_string(),
            }]);
            self.client
                .edit_playlist(Self::remote_playlist_id(playlist_id), actions, None, None)
                .await?;
        }
        entity.name = new_name.to_string();
        self.store.save_playlist(&entity)?;
        Ok(())
    }

    pub async fn subscribe_artist(
        &self,
        channel_id: &str,
        artist_id: &str,
    ) -> Result<(), SyncError> {
        let original = self.store.fetch_artist(artist_id)?;
        if let Some(mut existing) = original.clone() {
            existing.bookmarked_at = Some(SystemTime::now());
            existing.channel_id = Some(channel_id.to_string());
            self.store.save_artist(&existing)?;
        }
        OptimisticMutation::attempting_remote(
            async {
                self.client.subscribe(channel_id, None, None).await?;
                Ok(())
            },
            async {
                if let Some(original) = &original {
                    let _ = self.store.save_artist(original);
                }
            },
        )
        .await
    }

    pub async fn unsubscribe_artist(
        &self,
        channel_id: &str,
        artist_id: &str,
    ) -> Result<(), SyncError> {
        let original = self.store.fetch_artist(artist_id)?;
        if let Some(mut existing) = original.clone() {
            existing.bookmarked_at = None;
            self.store.save_artist(&existing)?;
        }
        OptimisticMutation::attempting_remote(
            async {
                self.client.unsubscribe(channel_id, None, None).await?;
                Ok(())
            },
            async {
                if let Some(original) = &original {
                    let _ = self.store.save_artist(original);
                }
            },
        )
        .await
    }

    // MARK: - Albums

    /// Bookmarks the album and rates its `OLAK…` playlist. Swift defaults:
    /// `thumbnail_url`/`playlist_id: None`, `song_count`/`duration: 0`.
    pub async fn save_album(
        &self,
        browse_id: &str,
        title: &str,
        thumbnail_url: Option<&str>,
        playlist_id: Option<&str>,
        song_count: i64,
        duration: i64,
    ) -> Result<(), SyncError> {
        let fetched_album = self.store.fetch_album(browse_id)?;
        let resolved_playlist_id = self
            .resolve_album_playlist_id(browse_id, playlist_id, fetched_album.as_ref())
            .await?;
        let entity = Self::bookmarked_album(
            fetched_album.clone(),
            SyncAlbum {
                id: browse_id.to_string(),
                title: title.to_string(),
                playlist_id: resolved_playlist_id.clone(),
                thumbnail_url: thumbnail_url.map(str::to_string),
                song_count,
                duration,
                bookmarked_at: Some(SystemTime::now()),
                is_uploaded: false,
            },
        );
        self.store.save_album(&entity)?;
        let Some(pid) = resolved_playlist_id else {
            SwiftyTubeLog::error(&format!(
                "saveAlbum: no playlistId for {browse_id}, local-only"
            ));
            return Ok(());
        };
        OptimisticMutation::attempting_remote(
            async {
                self.client.rate_playlist(&pid, "LIKE", None, None).await?;
                Ok(())
            },
            async { self.restore_album(browse_id, fetched_album.as_ref()) },
        )
        .await
    }

    /// The album's playlist id: the given one, else the stored row's, else
    /// the one on its browse page.
    async fn resolve_album_playlist_id(
        &self,
        browse_id: &str,
        playlist_id: Option<&str>,
        fetched_album: Option<&SyncAlbum>,
    ) -> Result<Option<String>, SyncError> {
        let known = playlist_id
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .or_else(|| {
                fetched_album
                    .and_then(|a| a.playlist_id.clone())
                    .filter(|p| !p.is_empty())
            });
        match known {
            Some(pid) => Ok(Some(pid)),
            None => self.album_playlist_id(browse_id).await,
        }
    }

    /// `fresh` merged over the stored row when there is one: bookmarked now,
    /// keeping stored values `fresh` leaves empty.
    fn bookmarked_album(stored: Option<SyncAlbum>, fresh: SyncAlbum) -> SyncAlbum {
        let Some(mut existing) = stored else {
            return fresh;
        };
        existing.bookmarked_at = fresh.bookmarked_at;
        if fresh.thumbnail_url.is_some() {
            existing.thumbnail_url = fresh.thumbnail_url;
        }
        if fresh.playlist_id.is_some() {
            existing.playlist_id = fresh.playlist_id;
        }
        if !fresh.title.is_empty() {
            existing.title = fresh.title;
        }
        if fresh.song_count > 0 {
            existing.song_count = fresh.song_count;
        }
        if fresh.duration > 0 {
            existing.duration = fresh.duration;
        }
        existing
    }

    /// Rollback of `save_album`: the original row, else the new row unbookmarked.
    fn restore_album(&self, browse_id: &str, original: Option<&SyncAlbum>) {
        if let Some(original) = original {
            let _ = self.store.save_album(original);
        } else if let Ok(Some(mut restored)) = self.store.fetch_album(browse_id) {
            restored.bookmarked_at = None;
            let _ = self.store.save_album(&restored);
        }
    }

    /// Swift default: `playlist_id: None`.
    pub async fn unsave_album(
        &self,
        browse_id: &str,
        playlist_id: Option<&str>,
    ) -> Result<(), SyncError> {
        let mut existing_playlist_id = playlist_id.filter(|p| !p.is_empty()).map(str::to_string);
        let original = self.store.fetch_album(browse_id)?;
        if let Some(mut existing) = original.clone() {
            existing.bookmarked_at = None;
            if existing_playlist_id.is_none() {
                existing_playlist_id = existing.playlist_id.clone().filter(|p| !p.is_empty());
            }
            self.store.save_album(&existing)?;
        }
        if existing_playlist_id.is_none() {
            existing_playlist_id = self.album_playlist_id(browse_id).await?;
        }
        let Some(pid) = existing_playlist_id else {
            SwiftyTubeLog::error(&format!(
                "unsaveAlbum: no playlistId for {browse_id}, local-only"
            ));
            return Ok(());
        };
        OptimisticMutation::attempting_remote(
            async {
                self.client
                    .rate_playlist(&pid, "INDIFFERENT", None, None)
                    .await?;
                Ok(())
            },
            async {
                if let Some(original) = &original {
                    let _ = self.store.save_album(original);
                }
            },
        )
        .await
    }

    // MARK: - Playlist resolution (albums / podcasts)

    /// First `likeEndpoint.target.playlistId` found anywhere in the JSON.
    /// Album detail pages target `OLAK…` playlists; podcast shows target the
    /// show's `PL…` playlist. Episodes use `videoId` targets, so they are
    /// skipped naturally.
    pub fn like_endpoint_playlist_id(json: &JsonDict) -> Option<String> {
        let mut stack: Vec<&Value> = json.values().collect();
        if let Some(pid) = InnerTubeDecode::string(&["likeEndpoint", "target", "playlistId"], json)
            && !pid.is_empty()
        {
            return Some(pid.to_string());
        }
        while let Some(node) = stack.pop() {
            match node {
                Value::Object(dict) => {
                    if let Some(pid) =
                        InnerTubeDecode::string(&["likeEndpoint", "target", "playlistId"], dict)
                        && !pid.is_empty()
                    {
                        return Some(pid.to_string());
                    }
                    stack.extend(dict.values());
                }
                Value::Array(list) => stack.extend(list),
                _ => {}
            }
        }
        None
    }

    /// The playlist id in the page's canonical/applink URLs (`?list=…`).
    pub fn canonical_playlist_id(json: &JsonDict) -> Option<String> {
        let renderer = InnerTubeDecode::dict(&["microformat", "microformatDataRenderer"], json)?;
        let base = Url::parse("https://music.youtube.com/").ok()?;
        [
            "urlCanonical",
            "urlApplinksWeb",
            "urlApplinksIos",
            "urlApplinksAndroid",
        ]
        .iter()
        .find_map(|key| {
            let url = base.join(as_string(renderer.get(*key))?).ok()?;
            url.query_pairs()
                .find(|(name, _)| name == "list")
                .map(|(_, value)| value.into_owned())
                .filter(|list| !list.is_empty())
        })
    }

    async fn album_playlist_id(&self, browse_id: &str) -> Result<Option<String>, SyncError> {
        let json = self.client.browse(BrowseArgs::id(browse_id)).await?;
        Ok(Self::album_playlist_id_in(&json))
    }

    /// The album's `OLAK…` playlist from its browse page: the first like
    /// endpoint's, else the canonical URL's.
    pub fn album_playlist_id_in(json: &JsonDict) -> Option<String> {
        if let Some(pid) = Self::like_endpoint_playlist_id(json)
            && pid.starts_with("OLAK")
        {
            return Some(pid);
        }
        Self::canonical_playlist_id(json).filter(|pid| pid.starts_with("OLAK"))
    }

    // MARK: - Podcasts

    /// Podcast subscribe = rating the show's backing playlist. The browse id
    /// embeds it (`MPSP` + `PL…`); `subscription/subscribe` rejects show ids
    /// with 400 INVALID_ARGUMENT.
    pub fn podcast_playlist_id_from_browse_id(browse_id: &str) -> Option<String> {
        let remainder = browse_id.strip_prefix("MPSP")?;
        if remainder.starts_with("PL") {
            return Some(remainder.to_string());
        }
        if remainder.starts_with('L') {
            return Some(format!("P{remainder}"));
        }
        None
    }

    /// Fallback for non-canonical browse ids: read the show's save-toggle
    /// `likeEndpoint` or canonical playlist URL from a browse response.
    pub fn podcast_playlist_id_in(json: &JsonDict) -> Option<String> {
        if let Some(pid) = Self::like_endpoint_playlist_id(json)
            && pid.starts_with("PL")
        {
            return Some(pid);
        }
        Self::canonical_playlist_id(json).filter(|pid| pid.starts_with("PL"))
    }

    async fn podcast_playlist_id(&self, browse_id: &str) -> Result<Option<String>, SyncError> {
        if let Some(direct) = Self::podcast_playlist_id_from_browse_id(browse_id) {
            return Ok(Some(direct));
        }
        let json = self.client.browse(BrowseArgs::id(browse_id)).await?;
        Ok(Self::podcast_playlist_id_in(&json))
    }

    /// With a feedback token the remote subscribe goes through `feedback`;
    /// without one it rates the show's `PL…` playlist. `channel_id` is unused:
    /// podcasts are library playlists, not channel subscriptions.
    /// Swift defaults: every optional is `None`.
    pub async fn subscribe_podcast(
        &self,
        browse_id: &str,
        name: &str,
        thumbnail_url: Option<&str>,
        _channel_id: Option<&str>,
        feedback_token: Option<&str>,
    ) -> Result<(), SyncError> {
        let original = self.store.fetch_podcast(browse_id)?;
        let podcast = Self::subscribed_podcast(
            original.clone(),
            SyncPodcast {
                id: browse_id.to_string(),
                name: name.to_string(),
                thumbnail_url: thumbnail_url.map(str::to_string),
                subscribed_at: Some(SystemTime::now()),
            },
        );
        self.store.save_podcast(&podcast)?;
        if let Some(token) = feedback_token.filter(|t| !t.is_empty()) {
            return OptimisticMutation::attempting_remote(
                async {
                    self.client
                        .feedback(&[token.to_string()], None, None)
                        .await?;
                    Ok(())
                },
                async { self.restore_podcast(browse_id, original.as_ref()) },
            )
            .await;
        }
        let Some(playlist_id) = self.podcast_playlist_id(browse_id).await? else {
            return Err(SyncError::PodcastPlaylistNotFound(browse_id.to_string()));
        };
        OptimisticMutation::attempting_remote(
            async {
                self.client
                    .rate_playlist(&playlist_id, "LIKE", None, None)
                    .await?;
                Ok(())
            },
            async { self.restore_podcast(browse_id, original.as_ref()) },
        )
        .await
    }

    /// `fresh` merged over the stored row when there is one: subscribed now,
    /// keeping the stored name and artwork `fresh` leaves empty.
    fn subscribed_podcast(stored: Option<SyncPodcast>, fresh: SyncPodcast) -> SyncPodcast {
        let Some(mut existing) = stored else {
            return fresh;
        };
        existing.subscribed_at = fresh.subscribed_at;
        if !fresh.name.is_empty() {
            existing.name = fresh.name;
        }
        if fresh.thumbnail_url.is_some() {
            existing.thumbnail_url = fresh.thumbnail_url;
        }
        existing
    }

    /// Rollback of `subscribe_podcast`: the original row, else the new row unsubscribed.
    fn restore_podcast(&self, browse_id: &str, original: Option<&SyncPodcast>) {
        if let Some(original) = original {
            let _ = self.store.save_podcast(original);
        } else if let Ok(Some(mut restored)) = self.store.fetch_podcast(browse_id) {
            restored.subscribed_at = None;
            let _ = self.store.save_podcast(&restored);
        }
    }

    /// Same routing as `subscribe_podcast`; rates the playlist `INDIFFERENT`.
    /// Swift defaults: `channel_id`/`feedback_token: None`.
    pub async fn unsubscribe_podcast(
        &self,
        browse_id: &str,
        _channel_id: Option<&str>,
        feedback_token: Option<&str>,
    ) -> Result<(), SyncError> {
        let original = self.store.fetch_podcast(browse_id)?;
        if let Some(mut existing) = original.clone() {
            existing.subscribed_at = None;
            self.store.save_podcast(&existing)?;
        }
        let restore = async {
            if let Some(original) = &original {
                let _ = self.store.save_podcast(original);
            }
        };
        if let Some(token) = feedback_token.filter(|t| !t.is_empty()) {
            return OptimisticMutation::attempting_remote(
                async {
                    self.client
                        .feedback(&[token.to_string()], None, None)
                        .await?;
                    Ok(())
                },
                restore,
            )
            .await;
        }
        let Some(playlist_id) = self.podcast_playlist_id(browse_id).await? else {
            return Err(SyncError::PodcastPlaylistNotFound(browse_id.to_string()));
        };
        OptimisticMutation::attempting_remote(
            async {
                self.client
                    .rate_playlist(&playlist_id, "INDIFFERENT", None, None)
                    .await?;
                Ok(())
            },
            restore,
        )
        .await
    }
}
