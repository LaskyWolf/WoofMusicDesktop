//! Downloads for offline play: the Downloads page and its messages.
//! `trop::downloads::download_manager` does the saving.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, RwLock};
use std::time::Instant;

use crate::design::focus::button;
use iced::font::Weight;
use iced::widget::{Row, Space, column, container, progress_bar, row, stack, svg, text, tooltip};
use iced::{Alignment, Background, Border, Color, Element, Length, Task};
use swiftytube::networking::inner_tube_client_uploads::MusicUploads;
use trop::data::entities::downloaded_track_entity::DownloadedTrackEntity;
use trop::downloads::download_covers::LocalSong;
use trop::downloads::download_manager::{ActiveDownload, BatchProgress, DownloadState};
use trop::downloads::downloaded_collections::DownloadedCollections;
use trop::downloads::song_files;
use trop::library::upload_library::Sent;
use trop::network::connectivity::Connectivity;
use trop::network::models::yt_item::{SongItem, YTArtist};

use crate::services::{Saved, Services};
use crate::ui::{self, Covers};
use crate::{App, Message, Route, Session, collections, theme, woof_look};

/// What the app knows about downloads between two reads of the manager.
#[derive(Clone, Default)]
pub struct Downloads {
    /// Running, queued and failed downloads, read again on every `Tick`.
    pub active: Vec<ActiveDownload>,
    /// Ids of the saved songs.
    pub saved: HashSet<String>,
    /// The saved songs and playlists as offline Home lists them.
    pub listed: Saved,
    /// `saved` is known.
    pub is_loaded: bool,
    /// Files are being copied into Downloads.
    pub is_adding: bool,
    /// Names of the files that couldn't be added, until they're closed.
    failed_files: Vec<String>,
    /// Files on their way to YouTube Music.
    pub uploading: usize,
    /// Runs of files that went up and aren't listed yet.
    processing: usize,
    /// Why uploads or their deletion failed, until they're closed.
    upload_problems: Vec<String>,
    /// The account can upload music.
    pub can_upload: bool,
    /// The run of several songs the Library card follows.
    pub batch: Option<BatchProgress>,
    /// Which albums and playlists have their songs saved.
    pub collections: DownloadedCollections,
    /// What a pending "Remove downloads?" is for: a page's id, or `ALL`.
    pub confirm: Option<String>,
    /// When each song saved in this run finished, for its sticker's drop.
    landed: HashMap<String, Instant>,
}

/// How long a new sticker takes to drop in.
const DROP_SECONDS: f32 = 0.45;

/// `Downloads::confirm` of the Downloads page's Remove All Downloads.
const ALL: &str = "all";

/// What the page widgets read. The pages draw from `&self` fields they are
/// passed, but the download buttons and badges appear on many pages (album,
/// playlist, cards, Library), so `update_download` copies the state here and
/// they call `collection_actions`, `library_card` and `is_complete` without a
/// parameter on each page.
// ponytail: a global instead of a parameter per page; thread it through if a
// second window ever needs its own downloads.
static VIEW: LazyLock<RwLock<Downloads>> = LazyLock::new(RwLock::default);

fn view<T>(read: impl FnOnce(&Downloads) -> T) -> T {
    read(
        &VIEW
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    )
}

/// A fully saved album or playlist: its card shows the badge.
pub fn is_complete(id: &str) -> bool {
    view(|d| d.collections.is_complete(id))
}

/// A playlist with at least one saved song.
pub fn has_downloads(id: &str) -> bool {
    view(|d| d.collections.has_downloads(id))
}

/// How far a song's download is, 0...1, while it runs.
pub fn progress(video_id: &str) -> Option<f32> {
    view(|d| match d.state(video_id) {
        Some(DownloadState::Downloading(done)) => Some(done.clamp(0.0, 1.0) as f32),
        _ => None,
    })
}

/// 0...1 through the saved sticker's drop, 1 once it has landed.
pub fn landing(video_id: &str) -> f32 {
    view(|d| d.landed.get(video_id).copied()).map_or(1.0, |at| {
        (at.elapsed().as_secs_f32() / DROP_SECONDS).min(1.0)
    })
}

/// A saved song or episode.
pub fn is_saved(video_id: &str) -> bool {
    view(|d| d.saved.contains(video_id))
}

/// Swift `isPlayable`: offline, only saved songs play.
pub fn is_playable(song: &SongItem) -> bool {
    song.is_available() && is_reachable(&song.video_id)
}

/// A song from the user's files plays only while it's in Downloads, online too.
pub fn is_reachable(video_id: &str) -> bool {
    if !Connectivity::is_offline() && !LocalSong::is_local(video_id) {
        return true;
    }
    // Until the downloads are known, any song could be one of them.
    view(|d| !d.is_loaded || d.saved.contains(video_id))
}

pub fn is_adding() -> bool {
    view(|d| d.is_adding)
}

impl Downloads {
    /// A download is moving: the page and the player need `Tick`s.
    pub fn running(&self) -> bool {
        self.active
            .iter()
            .any(|download| matches!(download.state, DownloadState::Downloading(_)))
    }

    /// A new sticker is still dropping in.
    pub fn dropping(&self) -> bool {
        (self.landed.values()).any(|at| at.elapsed().as_secs_f32() < DROP_SECONDS)
    }

    /// The song is downloading now.
    pub(crate) fn downloading(&self, video_id: &str) -> bool {
        matches!(self.state(video_id), Some(DownloadState::Downloading(_)))
    }

    fn state(&self, video_id: &str) -> Option<&DownloadState> {
        self.active
            .iter()
            .find(|download| download.song.video_id == video_id)
            .map(|download| &download.state)
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    Start(Box<SongItem>),
    Finished(String, Result<bool, String>),
    /// Stops a download, or clears a failed one.
    Cancel(String),
    Delete(String),
    Deleted(String, Result<(), String>),
    /// What's saved; `None` when it couldn't be read.
    Saved(Option<Saved>),
    /// The missing covers were looked for.
    CoversFilled,
    /// Opens the file picker for the user's own music.
    PickFiles,
    Picked(Vec<PathBuf>),
    /// The names of the files that couldn't be added.
    Added(Vec<String>),
    CloseFailedFiles,
    OpenUploads,
    /// Opens the file picker for music to send to YouTube Music.
    PickUploads,
    Upload(Vec<PathBuf>),
    /// How many files these were, and what became of them.
    Uploaded(usize, Sent),
    /// YouTube Music had time to list a run of new uploads.
    UploadsListed,
    DeleteUpload(String),
    UploadDeleted(Result<(), String>),
    CloseUploadProblems,
    Tick,
    /// A page's songs as one run (Swift `download(songs:)`).
    StartAll(Arc<Vec<SongItem>>),
    /// Closes the Library card of a finished run.
    CloseBatch,
    /// The Library card: Downloads opens, and a finished run's card closes.
    OpenDownloads,
    Collections(DownloadedCollections),
    /// Opens or closes a "Remove downloads?" question: a page's id, or `ALL`.
    Ask(Option<String>),
    /// Removes these saved songs: an album's or playlist's.
    RemoveSongs(Vec<String>),
    /// Removes the saved songs of the playlist with this id (a card menu knows only the id).
    RemovePlaylist(String),
    RemoveAll,
    Removed(Result<(), String>),
    /// Plays the saved songs in a random order.
    Shuffle,
    /// The Downloads page's Add to Queue.
    QueueAll(Arc<Vec<SongItem>>),
}

/// Reads what's saved, for the player, the menus and offline Home.
pub fn load(services: &Arc<Services>) -> Task<Message> {
    Task::perform(services.clone().saved(), |saved| {
        Message::Download(Msg::Saved(saved))
    })
}

/// Looks for the covers that downloads don't have yet.
pub fn fill_covers(services: &Arc<Services>) -> Task<Message> {
    Task::perform(services.clone().fill_covers(), |()| {
        Message::Download(Msg::CoversFilled)
    })
}

/// The system file picker, for music.
async fn pick_files(title: &str, extensions: &[&str]) -> Vec<PathBuf> {
    // Some pickers tell MP3 from mp3.
    let extensions: Vec<String> = extensions
        .iter()
        .flat_map(|extension| [(*extension).to_owned(), extension.to_uppercase()])
        .collect();
    let files = rfd::AsyncFileDialog::new()
        .set_title(title)
        .add_filter("Music", &extensions)
        .pick_files()
        .await;
    files
        .unwrap_or_default()
        .iter()
        .map(|file| file.path().to_owned())
        .collect()
}

/// A saved song as a queue entry. The row keeps the artists as one name.
pub fn song(track: &DownloadedTrackEntity) -> SongItem {
    SongItem {
        video_id: track.id.clone(),
        title: track.title.clone(),
        artists: (!track.artist.is_empty())
            .then(|| YTArtist {
                name: track.artist.clone(),
                id: None,
            })
            .into_iter()
            .collect(),
        duration: track.duration,
        thumbnail_url: track.thumbnail_url.clone(),
        ..SongItem::default()
    }
}

impl App {
    pub(crate) fn update_download(&mut self, message: Msg) -> Task<Message> {
        // The Downloads tab of Settings shows the storage: read it again when it changes.
        let storage_changed = matches!(
            message,
            Msg::Finished(..) | Msg::Deleted(..) | Msg::Removed(_)
        ) && *self.route()
            == Route::SettingsTab(crate::settings::Tab::Downloads);
        let mut task = self.step_download(message);
        if storage_changed {
            task = Task::batch([task, self.settings.stats(&self.services)]);
        }
        self.downloads.can_upload = matches!(self.session, Session::SignedIn(_));
        self.downloads.batch = self.services.downloads.batch_progress();
        *VIEW
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = self.downloads.clone();
        task
    }

    /// Which albums and playlists have their songs saved, read again.
    pub(crate) fn refresh_collections(&self) -> Task<Message> {
        Task::perform(self.services.clone().downloaded_collections(), |c| {
            Message::Download(Msg::Collections(c))
        })
    }

    /// A podcast page loaded: its episodes are remembered, and the new ones
    /// download when Auto-Download New Episodes is on (Swift `PodcastDetailView.load`).
    pub(crate) fn podcast_seen(&self, detail: &crate::Detail) -> Task<Message> {
        let crate::Detail::Podcast { info, .. } = detail else {
            return Task::none();
        };
        let auto = self.settings.prefs.auto_download_new_episodes;
        Task::perform(
            self.services
                .clone()
                .new_episodes(info.clone(), info.browse_id.clone()),
            move |songs| {
                if auto && !songs.is_empty() {
                    Message::Download(Msg::StartAll(Arc::new(songs)))
                } else {
                    Message::Noop
                }
            },
        )
    }

    /// Swift `AlbumDetailView`: remembers the album's songs, so its card can
    /// tell when all of them are saved.
    pub(crate) fn album_seen(&self, detail: &crate::Detail) -> Task<Message> {
        let crate::Detail::Album { info, songs } = detail else {
            return Task::none();
        };
        let ids: Vec<String> = songs
            .iter()
            .filter(|song| song.is_available())
            .map(|song| song.video_id.clone())
            .collect();
        if ids.is_empty() {
            return Task::none();
        }
        let browse_id = info.browse_id.clone();
        let services = self.services.clone();
        Task::perform(
            async move {
                services.clone().save_album_songs(browse_id, ids).await;
                services.downloaded_collections().await
            },
            |c| Message::Download(Msg::Collections(c)),
        )
    }

    fn step_download(&mut self, message: Msg) -> Task<Message> {
        let downloads = &self.services.downloads;
        match message {
            // Songs from the user's files are saved already.
            Msg::Start(song) if LocalSong::is_local(&song.video_id) => Task::none(),
            Msg::Start(song) => {
                let song = *song;
                let id = song.video_id.clone();
                // Shown at once; `Tick` reads the real state from here on.
                self.downloads.active.retain(|d| d.song.video_id != id);
                self.downloads.active.push(ActiveDownload {
                    song: song.clone(),
                    state: DownloadState::Downloading(0.0),
                });
                Task::batch([
                    self.fetch_covers(song.thumbnail_url.clone()),
                    Task::perform(self.services.clone().download(song), move |result| {
                        Message::Download(Msg::Finished(id.clone(), result))
                    }),
                ])
            }
            Msg::Shuffle => {
                let songs = self.downloads.listed.songs.clone();
                self.play_shuffled(&songs)
            }
            Msg::Finished(id, result) => {
                self.downloads.active = downloads.downloads();
                if result == Ok(true) {
                    self.downloads.landed.insert(id.clone(), Instant::now());
                    self.downloads.saved.insert(id);
                    return Task::batch([load(&self.services), self.reload_downloads()]);
                }
                Task::none()
            }
            Msg::Cancel(id) => {
                downloads.cancel(&id);
                self.downloads.active = downloads.downloads();
                Task::none()
            }
            Msg::Delete(id) => Task::perform(
                self.services.clone().delete_download(id.clone()),
                move |r| Message::Download(Msg::Deleted(id.clone(), r)),
            ),
            Msg::Deleted(id, result) => {
                if let Err(error) = result {
                    eprintln!("Could not delete the download {id}: {error}");
                }
                self.downloads.saved.remove(&id);
                self.saved_songs_changed()
            }
            Msg::Saved(None) => Task::none(),
            Msg::Saved(Some(saved)) => {
                let ids = saved.songs.iter().map(|song| song.video_id.clone());
                self.downloads.saved = ids.collect();
                self.downloads.listed = saved;
                self.downloads.is_loaded = true;
                Task::batch([
                    self.refresh_collections(),
                    self.fetch_saved_covers(),
                    fill_covers(&self.services),
                ])
            }
            Msg::CoversFilled => self.retry_covers(),
            Msg::PickFiles => {
                let files = pick_files("Add music to Downloads", song_files::EXTENSIONS);
                Task::perform(files, |files| Message::Download(Msg::Picked(files)))
            }
            Msg::Picked(files) if files.is_empty() || self.changing_account() => Task::none(),
            Msg::Picked(files) => {
                self.downloads.is_adding = true;
                self.downloads.failed_files.clear();
                Task::perform(self.services.clone().add_files(files), |failed| {
                    Message::Download(Msg::Added(failed))
                })
            }
            Msg::Added(failed) => {
                self.downloads.is_adding = false;
                self.downloads.failed_files = failed;
                self.saved_songs_changed()
            }
            Msg::CloseFailedFiles => {
                self.downloads.failed_files.clear();
                Task::none()
            }
            Msg::OpenUploads => {
                // Files sent from another device show up too.
                self.details.remove("uploaded");
                Task::done(Message::Navigate(Route::Uploads))
            }
            Msg::PickUploads => {
                let files = pick_files("Upload to YouTube Music", &MusicUploads::EXTENSIONS);
                Task::perform(files, |files| Message::Download(Msg::Upload(files)))
            }
            Msg::Upload(files) if files.is_empty() || self.switching => Task::none(),
            Msg::Upload(files) => {
                let count = files.len();
                self.downloads.uploading += count;
                self.downloads.upload_problems.clear();
                Task::perform(self.services.clone().upload(files), move |sent| {
                    Message::Download(Msg::Uploaded(count, sent))
                })
            }
            Msg::Uploaded(count, sent) => {
                self.downloads.uploading -= count;
                (self.downloads.upload_problems).extend(sent.problems.iter().cloned());
                if sent.count == 0 {
                    return Task::none();
                }
                self.downloads.processing += 1;
                Task::perform(self.services.clone().uploads_listed(sent), |()| {
                    Message::Download(Msg::UploadsListed)
                })
            }
            Msg::UploadsListed => {
                self.downloads.processing -= 1;
                self.reload_page(Route::Uploads)
            }
            Msg::DeleteUpload(id) => {
                self.downloads.upload_problems.clear();
                Task::perform(self.services.clone().delete_upload(id), |result| {
                    Message::Download(Msg::UploadDeleted(result))
                })
            }
            Msg::UploadDeleted(Ok(())) => {
                let page = self.reload_page(Route::Uploads);
                Task::batch([page, self.notify("Upload deleted")])
            }
            Msg::UploadDeleted(Err(error)) => {
                let notice = self.notify(&error);
                self.downloads.upload_problems = vec![error];
                notice
            }
            Msg::CloseUploadProblems => {
                self.downloads.upload_problems.clear();
                Task::none()
            }
            Msg::StartAll(songs) => {
                let songs: Vec<_> = songs
                    .iter()
                    .filter(|song| song.is_available() && !LocalSong::is_local(&song.video_id))
                    .collect();
                let ids: Vec<String> = songs.iter().map(|song| song.video_id.clone()).collect();
                downloads.join_batch(&ids);
                let starts: Vec<_> = songs
                    .into_iter()
                    .map(|song| self.step_download(Msg::Start(Box::new(song.clone()))))
                    .collect();
                Task::batch(starts)
            }
            Msg::CloseBatch => {
                downloads.clear_finished_batch();
                Task::none()
            }
            Msg::OpenDownloads => {
                if self
                    .downloads
                    .batch
                    .as_ref()
                    .is_some_and(BatchProgress::is_done)
                {
                    downloads.clear_finished_batch();
                }
                Task::done(Message::Navigate(Route::Downloads))
            }
            Msg::Collections(collections) => {
                self.downloads.collections = collections;
                Task::none()
            }
            Msg::Ask(key) => {
                self.downloads.confirm = key;
                Task::none()
            }
            Msg::RemoveSongs(ids) => {
                self.downloads.confirm = None;
                Task::perform(self.services.clone().delete_downloads(Some(ids)), |r| {
                    Message::Download(Msg::Removed(r))
                })
            }
            Msg::RemovePlaylist(id) => {
                self.downloads.confirm = None;
                Task::perform(self.services.clone().playlist_song_ids(id), |ids| {
                    Message::Download(Msg::RemoveSongs(ids))
                })
            }
            Msg::RemoveAll => {
                self.downloads.confirm = None;
                Task::perform(self.services.clone().delete_downloads(None), |r| {
                    Message::Download(Msg::Removed(r))
                })
            }
            Msg::Removed(result) => {
                if let Err(error) = result {
                    eprintln!("Could not remove the downloads: {error}");
                }
                self.downloads.active = downloads.downloads();
                self.saved_songs_changed()
            }
            Msg::QueueAll(songs) => {
                self.player.queue.append(&songs);
                self.notify("Added to the queue")
            }
            Msg::Tick => {
                self.downloads.active = downloads.downloads();
                Task::none()
            }
        }
    }

    /// Songs left or joined Downloads. A deleted one from the user's files
    /// also left the likes, My Top 100 and the library.
    fn saved_songs_changed(&mut self) -> Task<Message> {
        Task::batch([
            load(&self.services),
            self.reload_downloads(),
            self.reload_page(Route::LikedSongs),
            self.reload_page(Route::TopSongs),
            self.load_likes(),
            self.reload_library(),
        ])
    }

    fn reload_downloads(&mut self) -> Task<Message> {
        self.reload_page(Route::Downloads)
    }

    /// What a page shows has changed. It's loaded again in place when it's on
    /// screen, so it keeps its rows until the new ones arrive, and otherwise
    /// when it opens.
    pub(crate) fn reload_page(&mut self, route: Route) -> Task<Message> {
        let Some(key) = route.key() else {
            return Task::none();
        };
        if *self.route() != route {
            self.details.remove(&key);
            return Task::none();
        }
        self.load_detail(key, route)
    }

    /// Loads the page with this key for the current account.
    pub(crate) fn load_detail(&self, key: String, route: Route) -> Task<Message> {
        let session = self.sessions;
        Task::perform(self.services.clone().load_detail(route), move |result| {
            Message::DetailLoaded(session, key.clone(), result.map(Arc::new))
        })
    }

    /// The covers offline Home shows, while it does.
    pub(crate) fn fetch_saved_covers(&mut self) -> Task<Message> {
        if !Connectivity::is_offline() {
            return Task::none();
        }
        let Saved { songs, playlists } = self.downloads.listed.clone();
        let songs = songs.iter().take(crate::MAX_ROW_COVERS);
        let covers = songs.filter_map(|song| song.thumbnail_url.clone()).chain(
            playlists
                .iter()
                .filter_map(|(item, _)| item.thumbnail_url().map(str::to_owned)),
        );
        self.fetch_covers(covers.collect::<Vec<_>>())
    }

    /// Dev aid: WOOF_DOWNLOAD=1 downloads each song that starts playing.
    pub(crate) fn dev_download(&self) -> Task<Message> {
        match self.player.song() {
            Some(song)
                if std::env::var("WOOF_DOWNLOAD").is_ok()
                    && !self.downloads.saved.contains(&song.video_id)
                    && self.downloads.state(&song.video_id).is_none() =>
            {
                Task::done(Message::Download(Msg::Start(Box::new(song.clone()))))
            }
            _ => Task::none(),
        }
    }
}

/// The Downloads page: saved songs, with downloads in progress above them.
pub fn page<'a>(
    covers: &'a Covers,
    songs: &Arc<Vec<SongItem>>,
    downloads: &'a Downloads,
    playing: Option<&str>,
) -> Element<'a, Message> {
    if songs.is_empty() && downloads.active.is_empty() {
        let empty = container(nothing_yet()).center_x(Length::Fill).into();
        return ui::scroll_page(failed_files().into_iter().chain([empty]).collect());
    }
    let line = count_line(songs);
    let mut page = vec![ui::header(
        covers,
        songs.first().and_then(|song| song.thumbnail_url.as_deref()),
        false,
        "Downloads",
        vec![line],
        (!songs.is_empty()).then(|| Message::PlayQueue(songs.clone(), 0)),
    )];
    // Swift `DownloadsMoreSheet`: Add to Queue and Remove All Downloads.
    if !songs.is_empty() {
        page.push(more_actions(
            songs,
            downloads.confirm.as_deref() == Some(ALL),
        ));
    }
    page.extend(failed_files());
    if !downloads.active.is_empty() {
        let rows = downloads
            .active
            .iter()
            .map(|download| active_row(covers, download));
        page.push(
            column![ui::section_title("Downloading"), column(rows).spacing(2)]
                .spacing(14)
                .into(),
        );
    }
    if songs.is_empty() {
        return ui::scroll_page(page);
    }
    let rows = (0..songs.len()).map(|index| saved_row(covers, songs, index, playing));
    let list = column(rows).spacing(2);
    page.push(if downloads.active.is_empty() {
        list.into()
    } else {
        column![ui::section_title("Songs"), list].spacing(14).into()
    });
    ui::scroll_page(page)
}

/// "12 songs • 45 min", the line under the Downloads title.
fn count_line(songs: &[SongItem]) -> String {
    let length: i64 = songs.iter().map(|song| song.duration).sum();
    [
        crate::pages::count(songs.len() as i64, "song"),
        ui::total_length(length),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" • ")
}

/// A saved song with its Remove download button.
fn saved_row<'a>(
    covers: &'a Covers,
    songs: &Arc<Vec<SongItem>>,
    index: usize,
    playing: Option<&str>,
) -> Element<'a, Message> {
    let song = &songs[index];
    let is_playing = playing == Some(song.video_id.as_str());
    let track = ui::saved_row(covers, songs, index, is_playing);
    let delete = icon_button(
        icons::TRASH,
        Message::Download(Msg::Delete(song.video_id.clone())),
    );
    row![
        container(track).width(Length::Fill),
        hint(delete, "Remove download".to_owned())
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .into()
}

fn nothing_yet<'a>() -> Element<'a, Message> {
    let settings = Message::Navigate(Route::SettingsTab(crate::settings::Tab::Downloads));
    let buttons = row![add_files_button()]
        .push(uploads_button())
        .push(ui::pill_button("Download Settings", settings));
    woof_look::empty(
        woof_look::Page::Downloads,
        "No Downloads Yet",
        "Right-click a song and choose Download, or turn on auto-download for the songs you \
         like. You can also add music files from this computer.",
        Some(buttons.spacing(8).wrap().into()),
    )
}

/// The songs of a page that can be downloaded, and which of them are saved.
fn split<'a>(d: &Downloads, songs: &'a [SongItem]) -> (Vec<&'a SongItem>, Vec<String>) {
    let available: Vec<&SongItem> = songs.iter().filter(|song| song.is_available()).collect();
    let saved = available
        .iter()
        .filter(|song| d.saved.contains(&song.video_id))
        .map(|song| song.video_id.clone())
        .collect();
    (available, saved)
}

/// The More menu's Download row (until all are saved) and Remove Downloads
/// row (once any is) for the songs of the page `id`.
pub fn menu_entries(
    id: &str,
    songs: &Arc<Vec<SongItem>>,
) -> (Option<collections::Entry>, Option<collections::Entry>) {
    view(|d| {
        let (available, saved) = split(d, songs);
        let get = (saved.len() < available.len()).then(|| {
            let start = Message::Download(Msg::StartAll(songs.clone()));
            collections::Entry::new(icons::DOWNLOAD, "Download", start)
        });
        let remove = (!saved.is_empty()).then(|| {
            let ask = Message::Download(Msg::Ask(Some(id.to_owned())));
            collections::Entry::red(icons::TRASH, "Remove Downloads", ask)
        });
        (get, remove)
    })
}

/// The header line under the title: "Downloaded", "3 of 12 downloaded" or
/// "Downloading 3 of 12"; empty while none is saved or downloading.
pub fn summary(songs: &[SongItem]) -> String {
    view(|d| {
        let (available, saved) = split(d, songs);
        let downloading = available
            .iter()
            .any(|song| matches!(d.state(&song.video_id), Some(DownloadState::Downloading(_))));
        summary_line(saved.len(), available.len(), downloading)
    })
}

fn summary_line(saved: usize, available: usize, downloading: bool) -> String {
    match (saved, downloading) {
        _ if available == 0 => String::new(),
        (_, true) => format!("Downloading {saved} of {available}"),
        (0, false) => String::new(),
        _ if saved == available => "Downloaded".into(),
        _ => format!("{saved} of {available} downloaded"),
    }
}

/// The question Remove Downloads asks under the header of the page `id`.
pub fn confirm(id: &str, songs: &[SongItem]) -> Option<Element<'static, Message>> {
    view(|d| {
        if d.confirm.as_deref() != Some(id) {
            return None;
        }
        let (_, saved) = split(d, songs);
        Some(
            column![
                text("Remove the offline copies of these songs? The page stays in your library.")
                    .size(14),
                row![
                    crate::playlist_edit::danger_button(
                        "Remove downloads",
                        Message::Download(Msg::RemoveSongs(saved)),
                    ),
                    ui::pill_button("Cancel", Message::Download(Msg::Ask(None))),
                ]
                .spacing(8),
            ]
            .spacing(10)
            .into(),
        )
    })
}

/// Swift `LibraryDownloadCard`: follows a download of several songs. It stays
/// after the last song until it is clicked or closed, so the result isn't
/// missed. Clicking opens Downloads.
pub fn library_card() -> Option<Element<'static, Message>> {
    let batch = view(|d| d.batch.clone())?;
    let done = batch.is_done();
    let failed_done = done && batch.failed > 0;
    let tint = if failed_done {
        theme::readable(theme::WARNING)
    } else {
        theme::accent_text()
    };
    let content = batch_content(&batch, done, failed_done, tint);
    let growth = (batch.fraction * 1000.0) as u16;
    let fill: Element<'static, Message> = if done {
        Space::new().into()
    } else {
        batch_fill(growth, tint)
    };
    let card = container(stack![
        fill,
        container(content).padding([12, 14]).width(Length::Fill)
    ])
    .clip(true)
    .style(|_| container::Style {
        background: Some(Background::Color(theme::hover())),
        border: Border::default().rounded(14),
        ..container::Style::default()
    });
    let open = button(card)
        .padding(0)
        .width(Length::Fill)
        .on_press(Message::Download(Msg::OpenDownloads))
        .style(|_, _| button::Style::default());
    let mut line = row![open].align_y(Alignment::Center);
    if done {
        line = line.push(hint(
            icon_button(icons::CLOSE, Message::Download(Msg::CloseBatch)),
            "Close".to_owned(),
        ));
    }
    Some(container(line).max_width(744).into())
}

/// The library card's icon, title and line, and the percent while it downloads.
fn batch_content(
    batch: &BatchProgress,
    done: bool,
    failed_done: bool,
    tint: Color,
) -> Row<'static, Message> {
    let (title, detail) = batch_words(batch, done, failed_done);
    let mut content = row![
        tinted(
            if failed_done {
                icons::WARNING
            } else if done {
                icons::SAVED
            } else {
                icons::DOWNLOAD
            },
            22.0,
            tint
        ),
        column![
            text(title).size(14).font(theme::weight(Weight::Bold)),
            text(detail).size(12).color(theme::secondary()),
        ]
        .spacing(1)
        .width(Length::Fill),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    if !done {
        content = content.push(
            text(percent(batch.fraction))
                .size(14)
                .font(theme::weight(Weight::Bold))
                .color(tint),
        );
    }
    content
}

/// The library card's title and the line under it.
fn batch_words(batch: &BatchProgress, done: bool, failed_done: bool) -> (String, String) {
    if !done {
        (
            format!("Downloading {} songs", batch.total),
            format!("{} of {} done", batch.completed + batch.failed, batch.total),
        )
    } else if failed_done {
        (
            format!("{} of {} songs downloaded", batch.completed, batch.total),
            match &batch.failure_reason {
                Some(reason) => format!("{} failed. {reason}", batch.failed),
                None => format!("{} failed.", batch.failed),
            },
        )
    } else {
        (
            format!("{} songs downloaded", batch.total),
            "Ready to play offline".to_owned(),
        )
    }
}

/// The song rows' download look: a tinted fill growing with a solid bar under it.
fn batch_fill(growth: u16, tint: Color) -> Element<'static, Message> {
    row![
        column![
            container(Space::new())
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(Color { a: 0.18, ..tint })),
                    ..container::Style::default()
                }),
            container(Space::new())
                .width(Length::Fill)
                .height(3)
                .style(move |_| container::Style {
                    background: Some(Background::Color(tint)),
                    ..container::Style::default()
                }),
        ]
        .width(Length::FillPortion(growth.max(1))),
        Space::new().width(Length::FillPortion(1000 - growth.min(999))),
    ]
    .into()
}

fn more_actions(songs: &Arc<Vec<SongItem>>, confirming: bool) -> Element<'static, Message> {
    if confirming {
        return column![
            text("Remove All Downloads? This permanently deletes all offline tracks from your device.")
                .size(14),
            row![
                crate::playlist_edit::danger_button("Remove All", Message::Download(Msg::RemoveAll)),
                ui::pill_button("Cancel", Message::Download(Msg::Ask(None))),
            ]
            .spacing(8),
        ]
        .spacing(10)
        .into();
    }
    row![
        add_files_button(),
        ui::pill_button("Shuffle", Message::Download(Msg::Shuffle)),
        ui::pill_button(
            "Add to Queue",
            Message::Download(Msg::QueueAll(songs.clone()))
        ),
    ]
    .push(uploads_button())
    .push(ui::pill_button(
        "Remove All Downloads",
        Message::Download(Msg::Ask(Some(ALL.to_owned()))),
    ))
    .spacing(8)
    .wrap()
    .into()
}

/// Opens the account's own files on YouTube Music, for a signed-in account.
fn uploads_button() -> Option<Element<'static, Message>> {
    let open = Message::Download(Msg::OpenUploads);
    view(|d| d.can_upload).then(|| ui::pill_button("Uploaded Songs", open))
}

/// Above the uploaded songs: Upload Files, what's going up and what failed.
pub fn upload_controls() -> Vec<Element<'static, Message>> {
    let (uploading, processing) = view(|d| (d.uploading, d.processing > 0));
    let status = match uploading {
        0 if processing => Some(
            "YouTube Music is processing your files. They show up here when they're ready."
                .to_owned(),
        ),
        0 => None,
        1 => Some("Uploading 1 file…".to_owned()),
        count => Some(format!("Uploading {count} files…")),
    };
    let can_upload = view(|d| d.can_upload) && !Connectivity::is_offline();
    let pick = can_upload.then_some(Message::Download(Msg::PickUploads));
    let mut controls: Vec<Element<'static, Message>> = vec![
        row![ui::pill_button("Upload Files…", pick)]
            .push(status.map(|status| text(status).size(14).color(theme::secondary())))
            .spacing(12)
            .align_y(Alignment::Center)
            .into(),
    ];
    let problems = view(|d| d.upload_problems.clone());
    if !problems.is_empty() {
        let title = "Something went wrong with your uploads".to_owned();
        controls.push(problem_card(
            title,
            problems,
            None,
            Msg::CloseUploadProblems,
        ));
    }
    controls
}

/// Swift `AddSongFilesButton`. While files are being added it says so.
pub fn add_files_button() -> Element<'static, Message> {
    if is_adding() {
        ui::accent_button("Adding songs…", None, None)
    } else {
        ui::pill_button("Add Files…", Message::Download(Msg::PickFiles))
    }
}

/// The files that couldn't be added, until it's closed.
pub fn failed_files() -> Option<Element<'static, Message>> {
    let failed = view(|d| d.failed_files.clone());
    if failed.is_empty() {
        return None;
    }
    let title = match failed.len() {
        1 => "Couldn't add this file".to_owned(),
        count => format!("Couldn't add {count} files"),
    };
    let hint = "Use audio files without copy protection, and check this computer's free space.";
    Some(problem_card(
        title,
        failed,
        Some(hint),
        Msg::CloseFailedFiles,
    ))
}

/// What went wrong with these files, until it's closed.
fn problem_card(
    title: String,
    failed: Vec<String>,
    advice: Option<&'static str>,
    close: Msg,
) -> Element<'static, Message> {
    /// More names than this would fill the page.
    const MAX_NAMES: usize = 5;
    let mut names = failed.iter().take(MAX_NAMES).cloned().collect::<Vec<_>>();
    if failed.len() > MAX_NAMES {
        names.push(format!("and {} more", failed.len() - MAX_NAMES));
    }
    let content = row![
        tinted(icons::WARNING, 22.0, theme::WARNING),
        column![
            text(title).size(14).font(theme::weight(Weight::Bold)),
            text(names.join("\n")).size(13),
        ]
        .push(advice.map(|advice| text(advice).size(13).color(theme::secondary())))
        .spacing(4)
        .width(Length::Fill),
        hint(
            icon_button(icons::CLOSE, Message::Download(close)),
            "Close".to_owned(),
        ),
    ]
    .spacing(12);
    container(content)
        .padding([12, 14])
        .max_width(744)
        .style(|_| container::Style {
            background: Some(Background::Color(theme::hover())),
            border: Border::default().rounded(14),
            ..container::Style::default()
        })
        .into()
}

/// A running or failed download: cover, title, progress or why it failed, actions.
fn active_row<'a>(covers: &'a Covers, download: &'a ActiveDownload) -> Element<'a, Message> {
    let song = &download.song;
    let id = song.video_id.clone();
    let (status, actions): (Element<'a, Message>, Element<'a, Message>) = match &download.state {
        DownloadState::Downloading(progress) => (
            progress_bar(0.0..=1.0, *progress as f32)
                .girth(4)
                .style(|_| progress_bar::Style {
                    background: Background::Color(theme::pressed()),
                    bar: Background::Color(theme::accent()),
                    border: Border::default().rounded(2),
                })
                .into(),
            row![
                text(percent(*progress))
                    .size(13)
                    .color(theme::secondary())
                    .width(40)
                    .align_x(Alignment::End),
                ui::pill_button("Cancel", Message::Download(Msg::Cancel(id))),
            ]
            .spacing(12)
            .align_y(Alignment::Center)
            .into(),
        ),
        DownloadState::Failed(reason) => (
            text(reason.as_str())
                .size(13)
                .color(theme::readable(theme::CLOSE))
                .into(),
            row![
                ui::pill_button(
                    "Try again",
                    Message::Download(Msg::Start(Box::new(song.clone())))
                ),
                ui::pill_button("Dismiss", Message::Download(Msg::Cancel(id))),
            ]
            .spacing(8)
            .into(),
        ),
    };
    let content = row![
        ui::cover(covers, song.thumbnail_url.as_deref(), 40.0, 6.0),
        column![
            text(song.title.as_str())
                .size(14)
                .font(theme::weight(Weight::Medium))
                .wrapping(text::Wrapping::None),
            text(ui::artists(&song.artists))
                .size(13)
                .color(theme::secondary())
                .wrapping(text::Wrapping::None),
            status,
        ]
        .spacing(4)
        .width(Length::Fill)
        .clip(true),
        actions,
    ]
    .spacing(14)
    .align_y(Alignment::Center);
    container(content).padding([8, 8]).into()
}

fn percent(progress: f64) -> String {
    format!("{}%", (progress * 100.0) as u32)
}

fn tinted<'a>(glyph: &'static [u8], size: f32, color: Color) -> Element<'a, Message> {
    ui::icon(glyph, size)
        .style(move |_, _| svg::Style { color: Some(color) })
        .into()
}

/// A small round icon button with the hover wash.
pub(crate) fn icon_button<'a>(glyph: &'static [u8], message: Message) -> Element<'a, Message> {
    button(ui::icon(glyph, 18.0))
        .padding(8)
        .on_press(message)
        .style(|_, status| button::Style {
            background: match status {
                button::Status::Hovered => Some(Background::Color(theme::hover())),
                button::Status::Pressed => Some(Background::Color(theme::pressed())),
                _ => None,
            },
            border: Border::default().rounded(crate::theme::PILL),
            ..button::Style::default()
        })
        .into()
}

/// A label shown above `control` on hover: the icon buttons have no text.
pub(crate) fn hint<'a>(
    control: impl Into<Element<'a, Message>>,
    label: String,
) -> Element<'a, Message> {
    tooltip(
        control,
        container(text(label).size(12))
            .padding([6, 10])
            .style(|_| container::Style {
                background: Some(Background::Color(theme::menu())),
                border: Border::default().rounded(8),
                text_color: Some(theme::text()),
                ..container::Style::default()
            }),
        tooltip::Position::Top,
    )
    .gap(6)
    .into()
}

/// Glyphs, white; `ui::icon` tints them.
pub mod icons {
    /// An arrow down onto a line.
    pub const DOWNLOAD: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 4v11M7 10.5l5 5 5-5M5 20h14"/></g></svg>"##;
    /// A filled circle with a check cut out.
    pub const SAVED: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill-rule="evenodd" d="M12 2.5a9.5 9.5 0 1 1 0 19 9.5 9.5 0 0 1 0-19zm4.2 6.3a1 1 0 0 0-1.4.1l-4 4.6-1.6-1.6a1 1 0 1 0-1.4 1.4l2.4 2.4a1 1 0 0 0 1.5-.1l4.6-5.4a1 1 0 0 0-.1-1.4z" fill="#fff"/></svg>"##;
    pub const CLOSE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M6 6l12 12M18 6L6 18" fill="none" stroke="#fff" stroke-width="2.2" stroke-linecap="round"/></svg>"##;
    /// A circle with an exclamation mark.
    pub const WARNING: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill-rule="evenodd" d="M12 2.5a9.5 9.5 0 1 1 0 19 9.5 9.5 0 0 1 0-19zm0 4.7a1 1 0 0 0-1 1v5a1 1 0 1 0 2 0v-5a1 1 0 0 0-1-1zm0 9.1a1.2 1.2 0 1 0 0 2.4 1.2 1.2 0 0 0 0-2.4z" fill="#fff"/></svg>"##;
    pub use crate::playlist_edit::icons::TRASH;
}

#[cfg(test)]
mod tests {
    use super::summary_line;

    #[test]
    fn the_header_says_how_much_is_downloaded() {
        assert_eq!(summary_line(0, 12, false), "");
        assert_eq!(summary_line(3, 12, false), "3 of 12 downloaded");
        assert_eq!(summary_line(12, 12, false), "Downloaded");
        assert_eq!(summary_line(3, 12, true), "Downloading 3 of 12");
        assert_eq!(summary_line(0, 0, true), "");
    }
}
