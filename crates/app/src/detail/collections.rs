//! Pages and cards (Swift `PlaylistActionsMenu`, `CardContextMenu`, `BulkSongActions`,
//! `ArtworkMosaicView`, `PodcastDetailView`): the actions row of a detail page,
//! the right-click menu of album, playlist and artist cards, multi-select with
//! bulk actions, and the podcast page extras.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::design::focus::button;
use iced::font::Weight;
use iced::widget::{Row, Space, column, container, mouse_area, row, text};
use iced::{Alignment, Background, Border, Element, Length, Padding, Point, Task};
use swiftytube::sync::library_sync_models::SyncArtist;
use swiftytube::sync::library_sync_store::LibrarySyncStore;
use trop::downloads::download_covers::LocalSong;
use trop::library::playlist_song_edits::PlaylistSongEdits;
use trop::network::models::yt_item::{EpisodeItem, SongItem, YTItem};
use trop::player::episode_playback_store::{EpisodePlaybackStore, EpisodePosition};

use crate::PlaylistChoices;
use crate::playlist_edit::pill;
use crate::services::Services;
use crate::song_menu::icons;
use crate::{
    App, Detail, Load, Message, Route, Session, downloads, feeds, playlist_edit, song_menu, theme,
    ui,
};
use trop::library::sync_bridge::SyncBridge;

/// What a page action does with songs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Do {
    Play,
    Shuffle,
    PlayNext,
    Queue,
    Like,
    Unlike,
    AddToPlaylist,
    Download,
    RemoveDownloads,
    /// Playlists whose songs the user can change.
    Remove,
    /// History only.
    Delete,
}

#[derive(Clone, Debug)]
pub enum Msg {
    /// The page's songs, or only the picked ones.
    Run(Do, bool),
    /// Asks before this is done to the picked songs, or closes the question.
    Ask(Option<Do>),
    Share(String),
    Copy(String),
    /// Save the album or subscribe to the artist or podcast on show.
    ToggleSaved,
    Saved(String, bool, Result<(), String>),
    Select(bool),
    Pick(usize),
    PickAll,
    Describe,
    /// The menu of a lyric line, with its place, or of a comment; and its words.
    Line(Option<usize>, String),
    ShareLine(usize),
    Card(Box<YTItem>),
    /// Asks before the card's playlist or its downloads are removed.
    CardAsk(CardRemoval),
    CardRemove(CardRemoval),
    CardRun(Do),
    CardSongs(Do, Result<Arc<Detail>, String>),
    Open(Route),
    Playlists(PlaylistChoices),
    AddTo(String, String),
    /// Adds them to a new playlist.
    NewPlaylist,
    /// Opens a page's More menu where the mouse was pressed.
    More(PageMenu),
    /// A More menu row: closes the menu, then sends its message.
    Chose(Box<Message>),
    Close,
}

/// One row of a page's More menu.
#[derive(Clone, Debug)]
pub struct Entry {
    pub glyph: &'static [u8],
    pub label: String,
    pub message: Message,
    pub red: bool,
}

impl Entry {
    pub fn new(glyph: &'static [u8], label: impl Into<String>, message: Message) -> Self {
        let label = label.into();
        Self {
            glyph,
            label,
            message,
            red: false,
        }
    }

    pub fn red(glyph: &'static [u8], label: impl Into<String>, message: Message) -> Self {
        Self {
            red: true,
            ..Self::new(glyph, label, message)
        }
    }
}

/// A page's More menu: links, queue, edits, removals. Empty parts don't show.
pub type PageMenu = [Vec<Entry>; 4];

/// What a playlist's card can remove.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CardRemoval {
    Downloads,
    Playlist,
}

#[derive(Default)]
pub struct State {
    pub selecting: bool,
    /// The selection is in the history's panel rather than on the page.
    in_history: bool,
    /// Indices into the page's song list, or the history's.
    pub picked: HashSet<usize>,
    asking: Option<Do>,
    /// Saved or subscribed, by page key, over what the page loaded with.
    saved: HashMap<String, bool>,
    /// Pages whose save or subscribe request has not answered yet.
    saving: HashSet<String>,
    /// The podcast description is open in full.
    described: bool,
    overlay: Option<Overlay>,
}

struct Overlay {
    at: Point,
    kind: Kind,
}

enum Kind {
    Line(Option<usize>, String),
    Card {
        item: Box<YTItem>,
        /// A library playlist, and whether it's the account's own.
        owned: Option<bool>,
        asking: Option<CardRemoval>,
    },
    /// The songs to add, and the playlists to pick from.
    Playlists(Vec<SongItem>, Option<PlaylistChoices>),
    More(PageMenu),
}

impl State {
    /// A new page starts without a selection (the saved marks stay).
    pub fn reset(&mut self) {
        self.asking = None;
        self.selecting = false;
        self.picked.clear();
        self.described = false;
        self.overlay = None;
    }

    /// Starts a selection with this song.
    pub fn select(&mut self, index: usize) {
        self.selecting = true;
        self.in_history = false;
        self.picked = HashSet::from([index]);
    }

    /// Whether the page's own list is in select mode.
    pub fn on_page(&self) -> bool {
        self.selecting && !self.in_history
    }

    /// Whether the history is in select mode.
    pub fn in_history(&self) -> bool {
        self.selecting && self.in_history
    }

    /// The history's rows changed: the ones picked may be others now.
    pub fn drop_history_picks(&mut self) {
        if self.in_history {
            self.picked.clear();
        }
    }

    /// The same for the page's rows.
    pub fn drop_page_picks(&mut self) {
        if !self.in_history {
            self.picked.clear();
        }
    }

    fn toggle(&mut self, index: usize) {
        if !self.picked.remove(&index) {
            self.picked.insert(index);
        }
    }
}

/// What a page's view needs from the app.
#[derive(Clone, Copy)]
pub struct Ctx<'a> {
    pub state: &'a State,
    /// `Some` when the page can be saved or subscribed to, and whether it is.
    pub saved: Option<bool>,
    pub account: bool,
    pub likes: ui::Likes<'a>,
}

// ---------------------------------------------------------------- pure helpers

/// The songs in a random order (Swift `shuffled()`).
pub fn shuffled(songs: &[SongItem]) -> Vec<SongItem> {
    let mut songs = songs.to_vec();
    fastrand::shuffle(&mut songs);
    songs
}

/// The songs at `picked`, in page order.
pub fn picked_songs(songs: &[SongItem], picked: &HashSet<usize>) -> Vec<SongItem> {
    songs
        .iter()
        .enumerate()
        .filter(|(index, _)| picked.contains(index))
        .map(|(_, song)| song.clone())
        .collect()
}

/// Swift `EpisodeTag`: "N MIN LEFT" for an episode that is part way through.
pub fn minutes_left(seconds: f64) -> String {
    format!("{} MIN LEFT", ((seconds / 60.0).round() as i64).max(1))
}

/// ON AIR while it plays, PLAYED once finished, minutes left when started.
pub fn episode_tag(saved: Option<EpisodePosition>, on_air: bool) -> Option<String> {
    if on_air {
        return Some("ON AIR".to_owned());
    }
    let saved = saved?;
    if saved.is_finished() {
        Some("PLAYED".to_owned())
    } else {
        Some(minutes_left(saved.remaining()))
    }
}

/// The episode listened to last that is not finished (Swift `latestInProgress`).
pub fn latest_in_progress(
    episodes: &[EpisodeItem],
    store: &EpisodePlaybackStore,
) -> Option<(usize, EpisodePosition)> {
    episodes
        .iter()
        .enumerate()
        .filter_map(|(index, episode)| {
            let saved = store.position(&episode.video_id)?;
            saved.resume_at().map(|_| (index, saved))
        })
        .max_by(|a, b| a.1.updated_at.total_cmp(&b.1.updated_at))
}

/// The description cut to `limit` characters with an ellipsis, `None` when it fits.
pub fn collapsed(description: &str, limit: usize) -> Option<String> {
    (description.chars().count() > limit).then(|| {
        let cut: String = description.chars().take(limit).collect();
        format!("{}…", cut.trim_end())
    })
}

pub fn route_of(item: &YTItem) -> Option<Route> {
    match item {
        YTItem::Album(album) => Some(Route::Album(album.browse_id.clone())),
        YTItem::Artist(artist) => Some(Route::Artist(artist.browse_id.clone())),
        YTItem::Playlist(playlist) => Some(Route::Playlist(playlist.id.clone())),
        YTItem::Podcast(podcast) => Some(Route::Podcast(podcast.browse_id.clone())),
        _ => None,
    }
}

/// A link to the page that opens in YouTube Music.
pub fn share_url(route: &Route, playlist_id: Option<&str>) -> Option<String> {
    let base = "https://music.youtube.com";
    match route {
        Route::Album(id) => Some(match playlist_id.filter(|p| !p.is_empty()) {
            Some(list) => format!("{base}/playlist?list={list}"),
            None => format!("{base}/browse/{id}"),
        }),
        Route::Playlist(id) => Some(format!("{base}/playlist?list={id}")),
        Route::Artist(id) | Route::Podcast(id) => Some(format!("{base}/browse/{id}")),
        _ => None,
    }
}

fn songs_of(detail: &Detail) -> Vec<SongItem> {
    list_of(detail).map_or_else(Vec::new, |songs| songs.to_vec())
}

pub(crate) fn list_of(detail: &Detail) -> Option<&Arc<Vec<SongItem>>> {
    match detail {
        Detail::Album { songs, .. }
        | Detail::Artist { songs, .. }
        | Detail::Playlist { songs, .. }
        | Detail::Podcast { songs, .. }
        | Detail::Songs(songs) => Some(songs),
        Detail::Mood(_) => None,
    }
}

// ---------------------------------------------------------------- app side

/// The page being saved or subscribed to, copied out so the task owns it.
enum Target {
    Album {
        id: String,
        title: String,
        thumbnail: Option<String>,
        playlist_id: Option<String>,
        count: i64,
        duration: i64,
    },
    Artist {
        id: String,
        name: String,
        thumbnail: Option<String>,
    },
    Podcast {
        id: String,
        name: String,
        thumbnail: Option<String>,
    },
}

impl Target {
    /// The album, artist or podcast the page shows.
    fn of(detail: &Detail) -> Option<Self> {
        Some(match detail {
            Detail::Album { info, .. } => Self::Album {
                id: info.browse_id.clone(),
                title: info.title.clone(),
                thumbnail: info.thumbnail_url.clone(),
                playlist_id: info.playlist_id.clone(),
                count: info.song_count.max(info.songs.len() as i64),
                duration: info.duration,
            },
            Detail::Artist { info, .. } => Self::Artist {
                id: info.browse_id.clone(),
                name: info.name.clone(),
                thumbnail: info.thumbnail_url.clone(),
            },
            Detail::Podcast { info, .. } => Self::Podcast {
                id: info.browse_id.clone(),
                name: info.title.clone(),
                thumbnail: info.thumbnail_url.clone(),
            },
            _ => return None,
        })
    }

    /// Saves or subscribes (`on`), or undoes that, in the library.
    async fn apply(self, on: bool, services: Arc<Services>) -> Result<(), String> {
        let sync = &services.sync;
        let result = match self {
            Self::Album {
                id,
                title,
                thumbnail,
                playlist_id,
                count,
                duration,
            } if on => {
                sync.mutations
                    .save_album(
                        &id,
                        &title,
                        thumbnail.as_deref(),
                        playlist_id.as_deref(),
                        count,
                        duration,
                    )
                    .await
            }
            Self::Album {
                id, playlist_id, ..
            } => {
                sync.mutations
                    .unsave_album(&id, playlist_id.as_deref())
                    .await
            }
            Self::Artist {
                id,
                name,
                thumbnail,
            } => {
                if on {
                    store_artist(sync, &id, name, thumbnail);
                }
                if on {
                    sync.mutations.subscribe_artist(&id, &id).await
                } else {
                    sync.mutations.unsubscribe_artist(&id, &id).await
                }
            }
            Self::Podcast {
                id,
                name,
                thumbnail,
            } => {
                if on {
                    sync.mutations
                        .subscribe_podcast(&id, &name, thumbnail.as_deref(), None, None)
                        .await
                } else {
                    sync.mutations.unsubscribe_podcast(&id, None, None).await
                }
            }
        };
        result.map_err(|error| error.to_string())
    }
}

/// `subscribe_artist` only updates a stored artist: stores it first.
fn store_artist(sync: &SyncBridge, id: &str, name: String, thumbnail: Option<String>) {
    if !matches!(sync.store.fetch_artist(id), Ok(Some(_))) {
        let _ = sync.store.save_artist(&SyncArtist {
            id: id.to_owned(),
            name,
            thumbnail_url: thumbnail,
            bookmarked_at: None,
            is_podcast_channel: false,
            channel_id: Some(id.to_owned()),
        });
    }
}

impl App {
    pub(crate) fn update_collections(&mut self, message: Msg) -> Task<Message> {
        match message {
            message @ (Msg::Run(..)
            | Msg::Ask(..)
            | Msg::Share(..)
            | Msg::Copy(..)
            | Msg::ToggleSaved
            | Msg::Saved(..)
            | Msg::Select(..)) => self.update_collections_run(message),
            message @ (Msg::Pick(..)
            | Msg::PickAll
            | Msg::Describe
            | Msg::Line(..)
            | Msg::ShareLine(..)) => self.update_collections_pick(message),
            message @ (Msg::Card(..) | Msg::CardAsk(..) | Msg::CardRemove(..)) => {
                self.update_collections_card(message)
            }
            message @ (Msg::CardRun(..)
            | Msg::CardSongs(..)
            | Msg::Open(..)
            | Msg::Playlists(..)) => self.update_collections_card_run(message),
            message @ (Msg::AddTo(..) | Msg::NewPlaylist | Msg::More(..) | Msg::Chose(..)) => {
                self.update_collections_add_to(message)
            }
            message @ Msg::Close => self.update_collections_close(message),
        }
    }

    fn update_collections_run(&mut self, message: Msg) -> Task<Message> {
        match message {
            Msg::Run(what, picked) => {
                let all = self.page_songs();
                let songs = if picked {
                    picked_songs(&all, &self.collections.picked)
                } else {
                    all
                };
                let task = match (what, picked) {
                    (Do::Remove, _) => self.remove_picked(),
                    (Do::Delete, _) => self.delete_picked(),
                    _ => self.run_songs(what, songs),
                };
                self.collections.asking = None;
                if picked && what != Do::AddToPlaylist {
                    self.collections.selecting = false;
                    self.collections.picked.clear();
                }
                task
            }
            Msg::Ask(what) => {
                self.collections.asking = what;
                Task::none()
            }
            Msg::Share(url) => {
                self.collections.overlay = None;
                Task::batch([iced::clipboard::write(url), self.notify("Link copied")])
            }
            Msg::Copy(text) => {
                self.collections.overlay = None;
                Task::batch([iced::clipboard::write(text), self.notify("Copied")])
            }
            Msg::ToggleSaved => self.toggle_saved(&self.route().clone()),
            Msg::Saved(key, on, result) => {
                self.collections.saving.remove(&key);
                match result {
                    Ok(()) => Task::none(),
                    Err(error) => {
                        self.collections.saved.insert(key, !on);
                        self.notify(&error)
                    }
                }
            }
            Msg::Select(on) => {
                self.collections.selecting = on;
                self.collections.in_history = *self.route() == Route::History;
                self.collections.picked.clear();
                Task::none()
            }
            _ => unreachable!("`update_collections` sends only these here"),
        }
    }

    fn update_collections_pick(&mut self, message: Msg) -> Task<Message> {
        match message {
            Msg::Pick(index) => {
                self.collections.toggle(index);
                Task::none()
            }
            Msg::PickAll => {
                let all = self.page_songs().len();
                let picked = &mut self.collections.picked;
                if picked.len() == all {
                    picked.clear();
                } else {
                    *picked = (0..all).collect();
                }
                Task::none()
            }
            Msg::Describe => {
                self.collections.described = !self.collections.described;
                Task::none()
            }
            Msg::Line(index, words) => {
                self.collections.overlay = Some(Overlay {
                    at: self.right_click,
                    kind: Kind::Line(index, words),
                });
                Task::none()
            }
            Msg::ShareLine(index) => {
                self.collections.overlay = None;
                let share = crate::lyrics::Message::ShareCard(Some(index));
                Task::done(Message::Lyrics(share))
            }
            _ => unreachable!("`update_collections` sends only these here"),
        }
    }

    fn update_collections_card(&mut self, message: Msg) -> Task<Message> {
        match message {
            Msg::Card(item) => {
                let owned = match &self.library {
                    Some(Load::Loaded(library))
                        if matches!(self.session, Session::SignedIn(_))
                            && matches!(*item, YTItem::Playlist(_))
                            && library.playlists.iter().any(|(it, _)| it.id() == item.id()) =>
                    {
                        Some(library.own_playlists.contains(item.id()))
                    }
                    _ => None,
                };
                self.collections.overlay = Some(Overlay {
                    at: self.right_click,
                    kind: Kind::Card {
                        item,
                        owned,
                        asking: None,
                    },
                });
                Task::none()
            }
            Msg::CardAsk(what) => {
                if let Some(Overlay {
                    kind: Kind::Card { asking, .. },
                    ..
                }) = &mut self.collections.overlay
                {
                    *asking = Some(what);
                }
                Task::none()
            }
            Msg::CardRemove(what) => {
                let Some(Overlay {
                    kind: Kind::Card { item, owned, .. },
                    ..
                }) = self.collections.overlay.take()
                else {
                    return Task::none();
                };
                let id = item.id().to_owned();
                match (what, owned) {
                    (CardRemoval::Downloads, _) => {
                        self.update_download(downloads::downloads::Msg::RemovePlaylist(id))
                    }
                    (CardRemoval::Playlist, Some(owned)) => {
                        playlist_edit::remove(self.services.clone(), id, owned)
                    }
                    (CardRemoval::Playlist, None) => Task::none(),
                }
            }
            _ => unreachable!("`update_collections` sends only these here"),
        }
    }

    fn update_collections_card_run(&mut self, message: Msg) -> Task<Message> {
        match message {
            Msg::CardRun(what) => {
                let Some(Overlay {
                    kind: Kind::Card { item, .. },
                    ..
                }) = self.collections.overlay.take()
                else {
                    return Task::none();
                };
                let Some(route) = route_of(&item) else {
                    return Task::none();
                };
                self.run_page(what, route)
            }
            Msg::CardSongs(what, result) => match result {
                Ok(detail) => self.run_songs(what, songs_of(&detail)),
                Err(error) => self.notify(&error),
            },
            Msg::Open(route) => {
                self.collections.overlay = None;
                Task::done(Message::Navigate(route))
            }
            Msg::Playlists(list) => {
                if let Some(Overlay {
                    kind: Kind::Playlists(_, slot),
                    ..
                }) = &mut self.collections.overlay
                {
                    *slot = Some(list);
                }
                Task::none()
            }
            _ => unreachable!("`update_collections` sends only these here"),
        }
    }

    fn update_collections_add_to(&mut self, message: Msg) -> Task<Message> {
        match message {
            Msg::AddTo(playlist_id, name) => {
                let Some(Overlay {
                    kind: Kind::Playlists(songs, choices),
                    ..
                }) = self.collections.overlay.take()
                else {
                    return Task::none();
                };
                self.collections.selecting = false;
                self.collections.picked.clear();
                // One that has them all gives them up.
                let adds = choices.is_none_or(|it| !it.having.contains(&playlist_id));
                let id = playlist_id.clone();
                let songs = songs.into_iter().map(|song| song.video_id).collect();
                Task::perform(
                    (self.services.clone()).change_playlist(playlist_id, songs, adds),
                    move |result| Message::ChangedPlaylist(id.clone(), name.clone(), adds, result),
                )
            }
            Msg::NewPlaylist => {
                let Some(Overlay {
                    kind: Kind::Playlists(songs, _),
                    ..
                }) = self.collections.overlay.take()
                else {
                    return Task::none();
                };
                self.collections.selecting = false;
                self.collections.picked.clear();
                let songs = songs.into_iter().map(|song| song.video_id).collect();
                self.update_playlist_edit(playlist_edit::Msg::NewPlaylist(songs))
            }
            Msg::More(menu) => {
                self.collections.overlay = Some(Overlay {
                    at: self.press,
                    kind: Kind::More(menu),
                });
                Task::none()
            }
            Msg::Chose(message) => {
                self.collections.overlay = None;
                Task::done(*message)
            }
            _ => unreachable!("`update_collections` sends only these here"),
        }
    }

    fn update_collections_close(&mut self, message: Msg) -> Task<Message> {
        match message {
            Msg::Close => {
                self.collections.overlay = None;
                Task::none()
            }
            _ => unreachable!("`update_collections` sends only these here"),
        }
    }

    /// The row at `index` of `songs`, when they are the page's and can be selected.
    pub(crate) fn page_row(
        &self,
        songs: &Arc<Vec<SongItem>>,
        index: usize,
    ) -> Option<song_menu::PageRow> {
        let route = self.route();
        if !matches!(
            route,
            Route::Album(_)
                | Route::Playlist(_)
                | Route::LikedSongs
                | Route::TopSongs
                | Route::Uploads
        ) {
            return None;
        }
        let Some(Load::Loaded(detail)) = self.details.get(&route.key()?) else {
            return None;
        };
        if !list_of(detail).is_some_and(|list| Arc::ptr_eq(list, songs)) {
            return None;
        }
        let is_removable = match detail.as_ref() {
            Detail::Playlist { info, .. } => {
                if self.playlist_edit.editing(&info.playlist_id) {
                    return None;
                }
                let row = info.set_video_ids.get(index);
                (info.is_editable || info.is_collaborative) && row.is_some_and(Option::is_some)
            }
            _ => false,
        };
        Some(song_menu::PageRow {
            index,
            is_removable,
        })
    }

    /// The songs of the page on show, in the order its rows have.
    fn page_songs(&self) -> Vec<SongItem> {
        if self.collections.in_history() {
            return self
                .feeds
                .history
                .filtered(&self.feeds.query)
                .iter()
                .flat_map(|day| day.rows.iter().map(|row| row.song.clone()))
                .collect();
        }
        let key = self.route().key();
        match key.and_then(|key| self.details.get(&key)) {
            Some(Load::Loaded(detail)) => songs_of(detail),
            _ => Vec::new(),
        }
    }

    /// Does it with the songs of `route`'s page, which may have to load first.
    pub(crate) fn run_page(&mut self, what: Do, route: Route) -> Task<Message> {
        let cached = route.key().and_then(|key| self.details.get(&key));
        if let Some(Load::Loaded(detail)) = cached {
            let songs = songs_of(detail);
            return self.run_songs(what, songs);
        }
        Task::perform(self.services.clone().load_detail(route), move |result| {
            Message::Pages(Msg::CardSongs(what, result.map(Arc::new)))
        })
    }

    fn run_songs(&mut self, what: Do, songs: Vec<SongItem>) -> Task<Message> {
        if songs.is_empty() {
            return self.notify("There are no songs here yet.");
        }
        match what {
            Do::Play => self.play(Arc::new(songs), 0),
            Do::Shuffle => self.play_shuffled(&songs),
            Do::PlayNext => {
                for song in songs.into_iter().rev() {
                    self.player.queue.enqueue_next(song);
                }
                self.notify("Playing next")
            }
            Do::Queue => {
                self.player.queue.append(&songs);
                self.notify("Added to the queue")
            }
            Do::Like | Do::Unlike => {
                let liked = what == Do::Like;
                let changed = songs
                    .into_iter()
                    .filter(|song| self.liked.contains(&song.video_id) != liked)
                    .collect::<Vec<_>>();
                Task::batch(changed.into_iter().map(|song| self.like(song, liked)))
            }
            Do::Download => {
                self.update_download(downloads::downloads::Msg::StartAll(Arc::new(songs)))
            }
            Do::RemoveDownloads => {
                let saved = songs.into_iter().map(|song| song.video_id);
                let saved = saved
                    .filter(|id| downloads::downloads::is_saved(id))
                    .collect();
                self.update_download(downloads::downloads::Msg::RemoveSongs(saved))
            }
            Do::AddToPlaylist => {
                // The playlists are all on YouTube Music.
                let count = songs.len();
                let songs: Vec<_> = songs
                    .into_iter()
                    .filter(|song| !LocalSong::is_local(&song.video_id))
                    .collect();
                if songs.is_empty() {
                    return self.notify("Songs from your files can't join a playlist.");
                }
                let notice = if songs.len() < count {
                    self.notify("Songs from your files can't join. The others can.")
                } else {
                    Task::none()
                };
                let at = Point::new((self.window.width / 2.0 - 116.0).max(0.0), 96.0);
                let ids = songs.iter().map(|song| song.video_id.clone()).collect();
                self.collections.overlay = Some(Overlay {
                    at,
                    kind: Kind::Playlists(songs, None),
                });
                let playlists =
                    Task::perform(self.services.clone().playlist_choices(ids), |choices| {
                        Message::Pages(Msg::Playlists(choices))
                    });
                Task::batch([notice, playlists])
            }
            Do::Remove | Do::Delete => Task::none(),
        }
    }

    /// Removes the picked songs from the playlist on show.
    pub(crate) fn remove_picked(&mut self) -> Task<Message> {
        let Route::Playlist(id) = self.route().clone() else {
            return Task::none();
        };
        let Some(Load::Loaded(detail)) = self.details.get(&format!("playlist:{id}")) else {
            return Task::none();
        };
        let Detail::Playlist { info, songs } = detail.as_ref() else {
            return Task::none();
        };
        let mut picked: Vec<_> = self.collections.picked.iter().copied().collect();
        picked.sort_unstable();
        let items: Vec<(String, String)> = picked
            .into_iter()
            .filter_map(|index| {
                let set_id = info.set_video_ids.get(index)?.clone()?;
                Some((songs.get(index)?.video_id.clone(), set_id))
            })
            .collect();
        self.collections.selecting = false;
        self.collections.picked.clear();
        let services = self.services.clone();
        Task::perform(
            async move {
                for (song_id, set_id) in items {
                    if let Err(error) =
                        PlaylistSongEdits::remove(&services.sync, &song_id, &set_id, &id).await
                    {
                        return (id, Err(error.to_string()));
                    }
                }
                (id, Ok(()))
            },
            |(id, result)| Message::PlaylistEdit(playlist_edit::Msg::Done(id, result)),
        )
    }

    /// Deletes the picked plays from History.
    fn delete_picked(&mut self) -> Task<Message> {
        let ids: Vec<i64> = self
            .feeds
            .history
            .filtered(&self.feeds.query)
            .iter()
            .flat_map(|day| day.rows.iter())
            .enumerate()
            .filter(|(index, _)| self.collections.picked.contains(index))
            .filter_map(|(_, row)| row.event.as_ref()?.id)
            .collect();
        self.collections.selecting = false;
        self.collections.picked.clear();
        if ids.is_empty() {
            return Task::none();
        }
        Task::done(Message::Feeds(feeds::Msg::Delete(ids)))
    }

    /// Whether the album is saved; `None` for a guest.
    pub(crate) fn album_saved(&self, id: &str) -> Option<bool> {
        if !matches!(self.session, Session::SignedIn(_)) {
            return None;
        }
        let key = Route::Album(id.to_owned()).key()?;
        let changed = self.collections.saved.get(&key).copied();
        Some(changed.unwrap_or_else(|| {
            matches!(&self.library, Some(Load::Loaded(library))
                if library.albums.iter().any(|(item, _)| item.id() == id))
        }))
    }

    /// Whether the page on show is saved or subscribed to; `None` when it cannot be.
    pub(crate) fn saved(&self, route: &Route) -> Option<bool> {
        if !matches!(self.session, Session::SignedIn(_)) {
            return None;
        }
        let key = route.key()?;
        let Some(Load::Loaded(detail)) = self.details.get(&key) else {
            return None;
        };
        let library = |items: &dyn Fn(&crate::services::Library) -> &Vec<(YTItem, String)>,
                       id: &str| {
            matches!(&self.library, Some(Load::Loaded(library))
                if items(library).iter().any(|(item, _)| item.id() == id))
        };
        let initial = match detail.as_ref() {
            Detail::Album { info, .. } => return self.album_saved(&info.browse_id),
            Detail::Artist { info, .. } => {
                info.is_subscribed || library(&|l| &l.artists, &info.browse_id)
            }
            Detail::Podcast { info, .. } => {
                info.is_subscribed || library(&|l| &l.podcasts, &info.browse_id)
            }
            _ => return None,
        };
        Some(self.collections.saved.get(&key).copied().unwrap_or(initial))
    }

    /// Saves the route's album, or subscribes to its artist or podcast; or undoes that.
    pub(crate) fn toggle_saved(&mut self, route: &Route) -> Task<Message> {
        let (Some(key), Some(now)) = (route.key(), self.saved(route)) else {
            return Task::none();
        };
        let Some(Load::Loaded(detail)) = self.details.get(&key) else {
            return Task::none();
        };
        let Some(target) = Target::of(detail) else {
            return Task::none();
        };
        // One request per page at a time: two failed answers could not be undone in order.
        if !self.collections.saving.insert(key.clone()) {
            return Task::none();
        }
        let on = !now;
        self.collections.saved.insert(key.clone(), on);
        let services = self.services.clone();
        Task::perform(target.apply(on, services), move |result| {
            Message::Pages(Msg::Saved(key.clone(), on, result))
        })
    }
}

// ---------------------------------------------------------------- views

/// Swift's collection header buttons, left to right: More (⋯), Select,
/// Shuffle, and a bigger accent Play. Everything else lives in `menu`.
pub fn header_buttons<'a>(
    cx: Ctx<'a>,
    songs: &Arc<Vec<SongItem>>,
    menu: PageMenu,
    shuffle: bool,
    select: bool,
) -> Element<'a, Message> {
    let any = !songs.is_empty();
    let mut buttons = row![].spacing(10).align_y(Alignment::Center);
    if menu.iter().any(|part| !part.is_empty()) {
        buttons = buttons.push(round_button(
            icons::MORE,
            Some(Message::Pages(Msg::More(menu))),
            false,
        ));
    }
    if select && any {
        let on = cx.state.on_page();
        buttons = buttons.push(round_button(
            icons::CHECK_CIRCLE,
            Some(Message::Pages(Msg::Select(!on))),
            on,
        ));
    }
    if shuffle {
        let run = any.then_some(Message::Pages(Msg::Run(Do::Shuffle, false)));
        buttons = buttons.push(round_button(icons::SHUFFLE, run, false));
    }
    let play = any.then(|| Message::PlayQueue(songs.clone(), 0));
    buttons.push(play_button(play)).into()
}

/// A 44 px round glass button; `on` fills it with the text color.
pub fn round_button<'a>(
    glyph: &'static [u8],
    message: Option<Message>,
    on: bool,
) -> Element<'a, Message> {
    let ink = if on {
        theme::background()
    } else {
        theme::text()
    };
    let opacity = if message.is_some() { 1.0_f32 } else { 0.4 };
    let glyph = ui::icon(glyph, 20.0)
        .opacity(opacity)
        .style(move |_, _| iced::widget::svg::Style { color: Some(ink) });
    button(container(glyph).center(44))
        .padding(0)
        .on_press_maybe(message)
        .style(move |_, status| button::Style {
            background: Some(Background::Color(match (on, status) {
                (true, _) => theme::text(),
                (false, button::Status::Hovered) => theme::pressed(),
                _ => theme::hover(),
            })),
            border: Border::default().rounded(theme::PILL),
            ..button::Style::default()
        })
        .into()
}

/// The 56 px accent Play button.
fn play_button<'a>(message: Option<Message>) -> Element<'a, Message> {
    let glyph = ui::icon(crate::icons::PLAY, 24.0).style(|_, _| iced::widget::svg::Style {
        color: Some(theme::on_accent()),
    });
    button(container(glyph).center(56))
        .padding(0)
        .on_press_maybe(message)
        .style(|_, status| button::Style {
            background: Some(Background::Color(match status {
                button::Status::Hovered => theme::accent_hover(),
                button::Status::Disabled => theme::accent().scale_alpha(0.4),
                _ => theme::accent(),
            })),
            border: Border::default().rounded(theme::PILL),
            ..button::Style::default()
        })
        .into()
}

/// The More menu rows every collection shares: Save, Copy Link, Add to Queue,
/// and the download rows when the page has an `id` to download under.
pub fn page_menu(
    cx: Ctx<'_>,
    songs: &Arc<Vec<SongItem>>,
    link: Option<String>,
    labels: [(&'static str, &'static [u8]); 2],
    download: Option<&str>,
) -> PageMenu {
    let mut menu = PageMenu::default();
    if let Some(on) = cx.saved.filter(|_| !labels[0].0.is_empty()) {
        let (label, glyph) = labels[on as usize];
        menu[0].push(Entry::new(glyph, label, Message::Pages(Msg::ToggleSaved)));
    }
    if let Some(link) = link {
        menu[0].push(Entry::new(
            icons::LINK,
            "Copy Link",
            Message::Pages(Msg::Share(link)),
        ));
    }
    if !songs.is_empty() {
        let queue = Message::Pages(Msg::Run(Do::Queue, false));
        menu[1].push(Entry::new(icons::ADD_QUEUE, "Add to Queue", queue));
    }
    if let Some(id) = download {
        let (get, remove) = downloads::downloads::menu_entries(id, songs);
        menu[1].extend(get);
        menu[3].extend(remove);
    }
    menu
}

/// The page's action pills under the Play button.
pub fn actions<'a>(
    cx: Ctx<'a>,
    songs: &Arc<Vec<SongItem>>,
    link: Option<String>,
    labels: [(&'static str, &'static [u8]); 2],
    shuffle: bool,
    select: bool,
) -> Element<'a, Message> {
    let any = !songs.is_empty();
    let run = |what| any.then_some(Message::Pages(Msg::Run(what, false)));
    let mut pills = Row::new().spacing(8);
    if shuffle {
        pills = pills.push(pill(
            "Shuffle",
            Some(icons::SHUFFLE),
            run(Do::Shuffle),
            false,
        ));
    }
    pills = pills.push(pill(
        "Add to Queue",
        Some(icons::ADD_QUEUE),
        run(Do::Queue),
        false,
    ));
    if let Some(on) = cx.saved {
        let [off, on_] = labels;
        pills = pills.push(pill(
            if on { on_.0 } else { off.0 },
            Some(if on { on_.1 } else { off.1 }),
            Some(Message::Pages(Msg::ToggleSaved)),
            on,
        ));
    }
    if let Some(link) = link {
        pills = pills.push(pill(
            "Copy Link",
            Some(icons::LINK),
            Some(Message::Pages(Msg::Share(link))),
            false,
        ));
    }
    if select && any {
        pills = pills.push(pill(
            "Select",
            Some(icons::CHECK_CIRCLE),
            Some(Message::Pages(Msg::Select(!cx.state.on_page()))),
            cx.state.on_page(),
        ));
    }
    pills.wrap().vertical_spacing(8).into()
}

/// What a bulk bar can do beyond play, shuffle and queue.
#[derive(Clone, Copy, Default)]
pub struct Caps {
    pub remove: bool,
    pub delete: bool,
}

/// The bar above a list in select mode: count, select all, bulk actions.
pub fn bulk_bar<'a>(cx: Ctx<'a>, songs: &[SongItem], caps: Caps) -> Element<'a, Message> {
    let total = songs.len();
    let picked = cx.state.picked.len();
    let chosen: Vec<&SongItem> = (cx.state.picked.iter())
        .filter_map(|index| songs.get(*index))
        .collect();
    if let Some(what) = cx.state.asking {
        return ask_bar(what, picked, &chosen);
    }
    let pills = play_pills(picked, total);
    let mut pills = more_pills(pills, cx, picked, &chosen, caps);
    pills = pills.push(pill(
        "Done",
        None,
        Some(Message::Pages(Msg::Select(false))),
        false,
    ));
    column![
        text(format!("{picked} selected"))
            .size(14)
            .color(theme::secondary()),
        pills.wrap().vertical_spacing(8)
    ]
    .spacing(8)
    .into()
}

/// Runs `what` on the picked songs, when there are any.
fn bulk_run(picked: usize, what: Do) -> Option<Message> {
    (picked > 0).then_some(Message::Pages(Msg::Run(what, true)))
}

/// The bulk bar asks before it removes or deletes the picked songs.
fn ask_bar<'a>(what: Do, picked: usize, chosen: &[&SongItem]) -> Element<'a, Message> {
    let of = |count: usize| format!("{count} song{}", if count == 1 { "" } else { "s" });
    let (question, button) = match what {
        Do::Remove => (
            format!("Remove {} from this playlist?", of(picked)),
            "Remove",
        ),
        Do::Delete => (
            format!("Delete {} from your history?", of(picked)),
            "Delete",
        ),
        _ => {
            let saved = chosen
                .iter()
                .filter(|song| downloads::downloads::is_saved(&song.video_id));
            (
                format!("Remove the offline copies of {}?", of(saved.count())),
                "Remove",
            )
        }
    };
    column![
        text(question).size(14),
        iced::widget::row![
            playlist_edit::danger_button(button, Message::Pages(Msg::Run(what, true))),
            pill("Cancel", None, Some(Message::Pages(Msg::Ask(None))), false),
        ]
        .spacing(8),
    ]
    .spacing(8)
    .into()
}

/// Select All, and play, shuffle or queue the picked songs.
fn play_pills<'a>(picked: usize, total: usize) -> Row<'a, Message> {
    let run = |what| bulk_run(picked, what);
    let mut pills = Row::new().spacing(8);
    pills = pills
        .push(pill(
            if picked == total {
                "Deselect All"
            } else {
                "Select All"
            },
            None,
            Some(Message::Pages(Msg::PickAll)),
            false,
        ))
        .push(pill("Play", Some(crate::icons::PLAY), run(Do::Play), false))
        .push(pill(
            "Shuffle",
            Some(icons::SHUFFLE),
            run(Do::Shuffle),
            false,
        ))
        .push(pill(
            "Play Next",
            Some(icons::PLAY_NEXT),
            run(Do::PlayNext),
            false,
        ))
        .push(pill(
            "Add to Queue",
            Some(icons::ADD_QUEUE),
            run(Do::Queue),
            false,
        ));
    pills
}

/// Download, unless all the picked songs are saved; Remove Downloads if any is.
fn download_pills<'a>(
    mut pills: Row<'a, Message>,
    picked: usize,
    chosen: &[&SongItem],
) -> Row<'a, Message> {
    let run = |what| bulk_run(picked, what);
    let ask = |what| (picked > 0).then_some(Message::Pages(Msg::Ask(Some(what))));
    let is_saved = |song: &SongItem| downloads::downloads::is_saved(&song.video_id);
    if picked == 0 || !chosen.iter().copied().all(is_saved) {
        pills = pills.push(pill(
            "Download",
            Some(icons::DOWNLOAD),
            run(Do::Download),
            false,
        ));
    }
    if chosen.iter().copied().any(is_saved) {
        pills = pills.push(pill(
            "Remove Downloads",
            Some(icons::REMOVE),
            ask(Do::RemoveDownloads),
            false,
        ));
    }
    pills
}

/// Like, Add to Playlist, the download pills and the removals `caps` allows.
fn more_pills<'a>(
    mut pills: Row<'a, Message>,
    cx: Ctx<'a>,
    picked: usize,
    chosen: &[&SongItem],
    caps: Caps,
) -> Row<'a, Message> {
    let run = |what| bulk_run(picked, what);
    let ask = |what| (picked > 0).then_some(Message::Pages(Msg::Ask(Some(what))));
    if cx.account {
        let is_liked = |song: &SongItem| cx.likes.is_some_and(|it| it.contains(&song.video_id));
        let like = if picked > 0 && chosen.iter().copied().all(is_liked) {
            pill("Unlike", Some(icons::HEART_FILL), run(Do::Unlike), false)
        } else {
            pill("Like", Some(icons::HEART), run(Do::Like), false)
        };
        pills = pills.push(like).push(pill(
            "Add to Playlist",
            Some(icons::ADD_PLAYLIST),
            run(Do::AddToPlaylist),
            false,
        ));
    }
    pills = download_pills(pills, picked, chosen);
    if caps.remove {
        pills = pills.push(pill("Remove", Some(icons::REMOVE), ask(Do::Remove), false));
    }
    if caps.delete {
        pills = pills.push(pill("Delete", Some(icons::REMOVE), ask(Do::Delete), false));
    }
    pills
}

/// A song row in select mode: a tick circle, cover, title and artists. A click picks it.
pub fn pick_row<'a>(
    covers: &'a ui::Covers,
    song: &SongItem,
    index: usize,
    on: bool,
) -> Element<'a, Message> {
    let mark: Element<'a, Message> = if on {
        container(
            ui::icon(icons::CHECK, 14.0).style(|_, _| iced::widget::svg::Style {
                color: Some(theme::on_accent()),
            }),
        )
        .center(22)
        .style(|_| container::Style {
            background: Some(Background::Color(theme::accent())),
            border: Border::default().rounded(11),
            ..container::Style::default()
        })
        .into()
    } else {
        container(Space::new())
            .width(22)
            .height(22)
            .style(|_| container::Style {
                border: Border::default()
                    .rounded(11)
                    .width(2)
                    .color(theme::secondary()),
                ..container::Style::default()
            })
            .into()
    };
    let content = row![
        mark,
        ui::cover(covers, song.thumbnail_url.as_deref(), 40.0, 6.0),
        column![
            text(song.title.clone())
                .size(14)
                .font(theme::weight(Weight::Medium))
                .wrapping(text::Wrapping::None),
            text(ui::artists(&song.artists))
                .size(13)
                .color(theme::secondary())
                .wrapping(text::Wrapping::None),
        ]
        .spacing(2)
        .width(Length::Fill)
        .clip(true),
    ]
    .spacing(14)
    .align_y(Alignment::Center)
    .height(ui::TRACK_ROW);
    ui::clickable(
        container(content).padding([0, 8]),
        Some(Message::Pages(Msg::Pick(index))),
        0.0,
    )
}

/// All the songs as pick rows.
pub fn pick_rows<'a>(
    covers: &'a ui::Covers,
    songs: &[SongItem],
    state: &State,
) -> Element<'a, Message> {
    column(
        songs
            .iter()
            .enumerate()
            .map(|(index, song)| pick_row(covers, song, index, state.picked.contains(&index))),
    )
    .spacing(2)
    .into()
}

/// 2x2 song covers for a playlist that has none (Swift `ArtworkMosaicView`).
pub fn mosaic<'a>(covers: &'a ui::Covers, songs: &[SongItem], size: f32) -> Element<'a, Message> {
    const GAP: f32 = 3.0;
    let cell = (size - GAP) / 2.0;
    let cover = |index: usize| {
        ui::cover(
            covers,
            songs.get(index).and_then(|s| s.thumbnail_url.as_deref()),
            cell,
            6.0,
        )
    };
    container(
        column![
            row![cover(0), cover(1)].spacing(GAP),
            row![cover(2), cover(3)].spacing(GAP)
        ]
        .spacing(GAP),
    )
    .clip(true)
    .style(|_| container::Style {
        border: Border::default().rounded(16),
        ..container::Style::default()
    })
    .into()
}

/// Podcast description: 110 characters and "More", or all of it and "Less".
pub fn description<'a>(state: &State, about: &'a str) -> Element<'a, Message> {
    let short = collapsed(about, 110);
    let shown = match (&short, state.described) {
        (Some(short), false) => short.clone(),
        _ => about.to_owned(),
    };
    let mut body = column![text(shown).size(14).color(theme::secondary())].spacing(4);
    if short.is_some() {
        body = body.push(
            button(
                text(if state.described { "Less" } else { "More" })
                    .size(14)
                    .font(theme::weight(Weight::Medium)),
            )
            .padding(0)
            .on_press(Message::Pages(Msg::Describe))
            .style(|_, _| button::Style {
                text_color: theme::accent_text(),
                ..button::Style::default()
            }),
        );
    }
    container(body).max_width(720).into()
}

/// The episode status chip: ON AIR, PLAYED or minutes left.
pub fn tag<'a>(label: String) -> Element<'a, Message> {
    container(
        text(label)
            .size(11)
            .font(theme::weight(Weight::Bold))
            .color(theme::secondary()),
    )
    .padding([3, 8])
    .style(|_| container::Style {
        background: Some(Background::Color(theme::hover())),
        border: Border::default().rounded(8),
        ..container::Style::default()
    })
    .into()
}

/// The card and bulk-playlist overlay, when one is open.
pub fn overlay<'a>(state: &'a State, window: iced::Size) -> Option<Element<'a, Message>> {
    use song_menu::WIDTH;
    let overlay = state.overlay.as_ref()?;
    let sections = sections(&overlay.kind);
    let (panel, _, height) = song_menu::frame(None, sections, WIDTH, song_menu::GLASS, window);
    let x = overlay
        .at
        .x
        .min(window.width - WIDTH - theme::INSET)
        .max(theme::INSET);
    let y = if overlay.at.y + height > window.height - theme::INSET {
        (overlay.at.y - height).max(theme::INSET)
    } else {
        overlay.at.y
    };
    let backdrop = mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
        .on_press(Message::Pages(Msg::Close))
        .on_right_press(Message::Pages(Msg::Close));
    Some(
        iced::widget::stack![
            iced::widget::opaque(backdrop),
            container(panel).padding(Padding {
                top: y,
                left: x,
                ..Padding::ZERO
            }),
        ]
        .into(),
    )
}

/// The overlay's menu sections for what it shows.
fn sections(kind: &Kind) -> Vec<Vec<Element<'_, Message>>> {
    match kind {
        Kind::Line(index, words) => line_items(*index, words),
        Kind::Card {
            item: card,
            owned,
            asking: Some(what),
        } => card_ask_items(card, *owned, *what),
        Kind::Card {
            item: card, owned, ..
        } => card_items(card, *owned),
        Kind::Playlists(_, list) => playlist_items(list.as_ref()),
        Kind::More(menu) => more_items(menu),
    }
}

/// A lyric line or comment: Share Card, and Copy.
fn line_items<'a>(index: Option<usize>, words: &str) -> Vec<Vec<Element<'a, Message>>> {
    let share = index.map(|at| {
        song_menu::row_button(
            icons::QUOTE,
            "Share Card",
            Message::Pages(Msg::ShareLine(at)),
        )
    });
    let label = match index {
        Some(_) => "Copy Line",
        None => "Copy Comment",
    };
    let copy = song_menu::row_button(
        icons::COPY,
        label,
        Message::Pages(Msg::Copy(words.to_owned())),
    );
    vec![share.into_iter().chain([copy]).collect()]
}

/// A card's removal, asked again before it happens.
fn card_ask_items<'a>(
    card: &YTItem,
    owned: Option<bool>,
    what: CardRemoval,
) -> Vec<Vec<Element<'a, Message>>> {
    use song_menu::WIDTH;
    let (question, button) = match (what, owned) {
        (CardRemoval::Downloads, _) => ("Remove its offline copies?", "Remove Downloads"),
        (_, Some(true)) => ("Delete it? This can't be undone.", "Delete Playlist"),
        _ => ("Remove it from your library?", "Remove from Library"),
    };
    vec![vec![
        song_menu::note(ui::fit(card.title(), WIDTH - 64.0, 14.0)),
        song_menu::note(question),
        song_menu::red_button(icons::REMOVE, button, Message::Pages(Msg::CardRemove(what))),
        song_menu::row_button(icons::BACK, "Cancel", Message::Pages(Msg::Close)),
    ]]
}

/// A card's menu: open, play, queue, links and removals.
fn card_items<'a>(card: &YTItem, owned: Option<bool>) -> Vec<Vec<Element<'a, Message>>> {
    let run = |what| Message::Pages(Msg::CardRun(what));
    let (glyph, open) = match card {
        YTItem::Artist(_) => (icons::MIC, "Open Artist"),
        YTItem::Playlist(_) => (icons::PLAYLIST, "Open Playlist"),
        _ => (icons::ALBUM, "Open Album"),
    };
    let opens = route_of(card)
        .map(|route| song_menu::row_button(glyph, open, Message::Pages(Msg::Open(route))));
    let mut queues = vec![
        song_menu::row_button(icons::PLAY_NEXT, "Play Next", run(Do::PlayNext)),
        song_menu::row_button(icons::ADD_QUEUE, "Add to Queue", run(Do::Queue)),
    ];
    if !matches!(card, YTItem::Artist(_)) {
        queues.push(song_menu::row_button(
            icons::DOWNLOAD,
            "Download",
            run(Do::Download),
        ));
    }
    let links = card_links(card);
    let removals = card_removals(card, owned);
    vec![
        opens
            .into_iter()
            .chain([
                song_menu::row_button(crate::icons::PLAY, "Play", run(Do::Play)),
                song_menu::row_button(icons::SHUFFLE, "Shuffle", run(Do::Shuffle)),
            ])
            .collect(),
        queues,
        links,
        removals,
    ]
}

/// Go to each of an album's artists, and Copy Link.
fn card_links<'a>(card: &YTItem) -> Vec<Element<'a, Message>> {
    let mut links = Vec::new();
    if let YTItem::Album(album) = card {
        links.extend(album.artists.iter().filter_map(|artist| {
            let route = Route::Artist(artist.id.clone()?);
            let label = format!("Go to {}", artist.name);
            Some(song_menu::row_button(
                icons::MIC,
                &label,
                Message::Pages(Msg::Open(route)),
            ))
        }));
    }
    links.extend(card.web_url().map(|url| {
        song_menu::row_button(icons::SHARE, "Copy Link", Message::Pages(Msg::Share(url)))
    }));
    links
}

/// Remove Downloads, and Delete Playlist or Remove from Library.
fn card_removals<'a>(card: &YTItem, owned: Option<bool>) -> Vec<Element<'a, Message>> {
    let mut removals = Vec::new();
    let mut removal = |label, what| {
        let ask = Message::Pages(Msg::CardAsk(what));
        removals.push(song_menu::red_button(icons::REMOVE, label, ask));
    };
    if owned.is_some() && downloads::downloads::has_downloads(card.id()) {
        removal("Remove Downloads", CardRemoval::Downloads);
    }
    match owned {
        Some(true) => removal("Delete Playlist", CardRemoval::Playlist),
        Some(false) => removal("Remove from Library", CardRemoval::Playlist),
        None => {}
    }
    removals
}

/// New Playlist and the playlists to add the songs to.
fn playlist_items<'a>(choices: Option<&PlaylistChoices>) -> Vec<Vec<Element<'a, Message>>> {
    let mut items = vec![song_menu::row_button(
        icons::PLUS,
        "New Playlist…",
        Message::Pages(Msg::NewPlaylist),
    )];
    match choices {
        None => items.push(song_menu::note("Loading playlists…")),
        Some(choices) => items.extend(choices.playlists.iter().map(|(playlist, _)| {
            let add = Msg::AddTo(playlist.id.clone(), playlist.name.clone());
            // A tick for one that has them all: it gives them up.
            let icon = if choices.having.contains(&playlist.id) {
                icons::CHECK
            } else {
                icons::PLAYLIST
            };
            song_menu::row_button(icon, &playlist.name, Message::Pages(add))
        })),
    }
    vec![items]
}

/// A page's More menu.
fn more_items(menu: &PageMenu) -> Vec<Vec<Element<'_, Message>>> {
    menu.iter()
        .map(|part| {
            part.iter()
                .map(|entry| {
                    let chose = Message::Pages(Msg::Chose(Box::new(entry.message.clone())));
                    if entry.red {
                        song_menu::red_button(entry.glyph, &entry.label, chose)
                    } else {
                        song_menu::row_button(entry.glyph, &entry.label, chose)
                    }
                })
                .collect()
        })
        .collect()
}

/// A card opens its menu on right-click.
pub fn on_right_click<'a>(
    content: impl Into<Element<'a, Message>>,
    item: &YTItem,
) -> Element<'a, Message> {
    mouse_area(content)
        .on_right_press(Message::Pages(Msg::Card(Box::new(item.clone()))))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str) -> SongItem {
        SongItem {
            video_id: id.to_owned(),
            ..SongItem::default()
        }
    }

    fn ids(songs: &[SongItem]) -> Vec<&str> {
        songs.iter().map(|s| s.video_id.as_str()).collect()
    }

    #[test]
    fn shuffle_keeps_every_song() {
        let songs: Vec<_> = (0..20).map(|i| song(&i.to_string())).collect();
        let mut out = ids(&shuffled(&songs))
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        out.sort();
        let mut expected: Vec<_> = (0..20).map(|i| i.to_string()).collect();
        expected.sort();
        assert_eq!(out, expected);
    }

    #[test]
    fn picked_songs_keep_page_order() {
        let songs = [song("a"), song("b"), song("c")];
        let picked = HashSet::from([2, 0]);
        assert_eq!(ids(&picked_songs(&songs, &picked)), ["a", "c"]);
    }

    #[test]
    fn selection_toggles() {
        let mut state = State::default();
        state.toggle(1);
        state.toggle(1);
        state.toggle(2);
        assert_eq!(state.picked, HashSet::from([2]));
        state.selecting = true;
        state.reset();
        assert!(!state.selecting && state.picked.is_empty());
    }

    #[test]
    fn share_links() {
        assert_eq!(
            share_url(&Route::Album("MPRE1".into()), Some("OLAK5")).as_deref(),
            Some("https://music.youtube.com/playlist?list=OLAK5")
        );
        assert_eq!(
            share_url(&Route::Album("MPRE1".into()), None).as_deref(),
            Some("https://music.youtube.com/browse/MPRE1")
        );
        assert_eq!(
            share_url(&Route::Playlist("PL1".into()), None).as_deref(),
            Some("https://music.youtube.com/playlist?list=PL1")
        );
        assert_eq!(share_url(&Route::Home, None), None);
    }

    #[test]
    fn episode_tags() {
        let at = |position| EpisodePosition {
            position,
            duration: 3600.0,
            updated_at: 1.0,
        };
        assert_eq!(episode_tag(None, false), None);
        assert_eq!(episode_tag(None, true).as_deref(), Some("ON AIR"));
        assert_eq!(
            episode_tag(Some(at(3590.0)), false).as_deref(),
            Some("PLAYED")
        );
        assert_eq!(
            episode_tag(Some(at(1800.0)), false).as_deref(),
            Some("30 MIN LEFT")
        );
        assert_eq!(minutes_left(5.0), "1 MIN LEFT");
    }

    #[test]
    fn resume_picks_latest_unfinished() {
        let episode = |id: &str| EpisodeItem {
            video_id: id.to_owned(),
            ..EpisodeItem::default()
        };
        let episodes = [episode("a"), episode("b"), episode("c")];
        let mut store = EpisodePlaybackStore::default();
        store.save_position("a", 100.0, 3600.0, 10.0);
        store.save_position("b", 200.0, 3600.0, 20.0);
        // Finished: never offered.
        store.save_position("c", 3590.0, 3600.0, 30.0);
        let (index, _) = latest_in_progress(&episodes, &store).unwrap();
        assert_eq!(index, 1);
        assert!(latest_in_progress(&episodes[2..], &store).is_none());
    }

    #[test]
    fn long_descriptions_collapse() {
        assert_eq!(collapsed("short", 110), None);
        let long = "word ".repeat(40);
        let cut = collapsed(&long, 110).unwrap();
        assert!(cut.ends_with('…') && cut.chars().count() <= 111);
    }
}
