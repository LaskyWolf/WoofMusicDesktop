//! `Trop/Core/Library/UploadLibrary.swift`: the account's own files on YouTube
//! Music, saved as library songs for the Uploaded Songs page.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use swiftytube::networking::inner_tube_client::InnerTubeClient;
use swiftytube::networking::inner_tube_client_uploads::{MusicUploadError, UploadedSong};

use crate::data::database_service::DatabaseService;
use crate::data::entities::song_entity::SongEntity;

/// YouTube Music lists a file only after processing it.
const PROCESSING_CHECKS: usize = 12;
const PROCESSING_INTERVAL: Duration = Duration::from_secs(10);
/// A page opened again this soon shows the saved uploads.
const FRESH: Duration = Duration::from_secs(30);

pub struct UploadLibrary {
    client: Arc<InnerTubeClient>,
    db: Arc<DatabaseService>,
    /// Deleted here, but perhaps still listed until YouTube Music catches up.
    deleted: Mutex<HashSet<String>>,
    refreshed: Mutex<Option<Instant>>,
    /// Files go up one after the other.
    sending: tokio::sync::Mutex<()>,
}

/// What became of the files given to `upload`.
#[derive(Clone, Debug, Default)]
pub struct Sent {
    pub count: usize,
    /// "<file>: <reason>" for each one that failed.
    pub problems: Vec<String>,
    /// The uploads listed before these.
    before: HashSet<String>,
}

impl UploadLibrary {
    pub fn new(client: Arc<InnerTubeClient>, db: Arc<DatabaseService>) -> Self {
        Self {
            client,
            db,
            deleted: Mutex::default(),
            refreshed: Mutex::default(),
            sending: tokio::sync::Mutex::default(),
        }
    }

    /// Loads the account's uploads and saves them, unless that was just done.
    /// Songs gone from the account leave the page.
    pub async fn refresh(&self) -> Result<(), String> {
        let last = *lock(&self.refreshed);
        if last.is_some_and(|at| at.elapsed() < FRESH) {
            return Ok(());
        }
        let mut listed = self.list().await?;
        listed.retain(|upload| !lock(&self.deleted).contains(&upload.video_id));
        Self::save(&self.db, &listed).map_err(|error| error.to_string())?;
        *lock(&self.refreshed) = Some(Instant::now());
        Ok(())
    }

    async fn list(&self) -> Result<Vec<UploadedSong>, String> {
        (self.client.uploaded_songs().await).map_err(|error| error.to_string())
    }

    pub fn save(db: &DatabaseService, uploads: &[UploadedSong]) -> rusqlite::Result<()> {
        db.write(|tx| {
            for upload in uploads {
                let existing: Option<SongEntity> =
                    DatabaseService::fetch_one_in(tx, &upload.video_id)?;
                let song = SongEntity {
                    is_uploaded: true,
                    in_library: (existing.as_ref().and_then(|song| song.in_library))
                        .or(Some(SystemTime::now())),
                    ..SongEntity::merging(
                        existing.as_ref(),
                        &upload.video_id,
                        &upload.title,
                        (!upload.artists.is_empty()).then(|| upload.artists.join(", ")),
                        upload.album.clone(),
                        upload.duration,
                        upload.thumbnail_url.clone(),
                    )
                };
                DatabaseService::save_in(tx, &song)?;
            }
            let kept: HashSet<&str> = uploads.iter().map(|it| it.video_id.as_str()).collect();
            let saved: Vec<String> = tx
                .prepare("SELECT id FROM song WHERE is_uploaded = 1 AND in_library IS NOT NULL")?
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for id in saved.iter().filter(|id| !kept.contains(id.as_str())) {
                tx.execute("UPDATE song SET in_library = NULL WHERE id = ?", [id])?;
            }
            Ok(())
        })
    }

    /// Sends the files one after the other.
    pub async fn upload(&self, files: Vec<PathBuf>) -> Sent {
        let _turn = self.sending.lock().await;
        let listed = self.list().await.unwrap_or_default();
        let mut sent = Sent {
            before: listed.into_iter().map(|upload| upload.video_id).collect(),
            ..Sent::default()
        };
        for file in files {
            match self.client.upload_song(&file).await {
                Ok(()) => sent.count += 1,
                Err(error) => {
                    let name = file.file_name().unwrap_or_default().to_string_lossy();
                    log::error!("Upload failed: {error}");
                    sent.problems.push(format!("{name}: {error}"));
                }
            }
        }
        sent
    }

    /// Returns once YouTube Music lists the new files, or after two minutes.
    pub async fn wait_until_listed(&self, sent: &Sent) {
        for _ in 0..PROCESSING_CHECKS {
            tokio::time::sleep(PROCESSING_INTERVAL).await;
            let Ok(listed) = self.list().await else {
                continue;
            };
            let new = listed
                .iter()
                .filter(|it| !sent.before.contains(&it.video_id));
            if new.count() >= sent.count {
                break;
            }
        }
        *lock(&self.refreshed) = None;
    }

    /// Deletes the file from the account for good.
    pub async fn delete(&self, video_id: &str) -> Result<(), String> {
        let deleted = async {
            let listed = self.client.uploaded_songs().await?;
            // One that isn't listed is already gone.
            if let Some(upload) = listed.iter().find(|it| it.video_id == video_id) {
                let entity_id = upload.entity_id.as_deref();
                let entity_id = entity_id.ok_or(MusicUploadError::NoUploadUrl)?;
                self.client.delete_upload(entity_id).await?;
            }
            Ok::<_, MusicUploadError>(())
        };
        deleted.await.map_err(|error| {
            log::error!("Deleting an upload failed: {error}");
            "Couldn't delete the upload. Try again.".to_owned()
        })?;
        lock(&self.deleted).insert(video_id.to_owned());
        let removed = self
            .db
            .write(|tx| tx.execute("UPDATE song SET in_library = NULL WHERE id = ?", [video_id]));
        removed.map(drop).map_err(|error| error.to_string())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::database_service::LibrarySongSort;

    #[test]
    fn uploads_gone_from_the_account_leave_the_library() {
        let db = DatabaseService::open_in_memory();
        let upload = |id: &str| UploadedSong {
            video_id: id.into(),
            title: id.into(),
            artists: vec!["Rex".into()],
            duration: 10,
            ..UploadedSong::default()
        };
        UploadLibrary::save(&db, &[upload("a"), upload("b")]).unwrap();
        UploadLibrary::save(&db, &[upload("b")]).unwrap();
        let songs = db.fetch_uploaded_songs(LibrarySongSort::Title).unwrap();
        assert_eq!(songs.len(), 1);
        assert_eq!((&*songs[0].id, songs[0].is_uploaded), ("b", true));
    }
}
