//! Playlist editing (Swift `PlaylistActionsMenu`, `PlaylistEditSheet`,
//! `AddSongToPlaylistView`, `PlaylistPeopleChip`, `NewPlaylistSheet`): the
//! actions under the playlist header, the song rows' edit controls and the
//! New Playlist form (its card is in `popover`). `trop::library::playlist_*`
//! does the work.
//!
//! Desktop differences: actions are pills instead of a "⋯" menu, rename and
//! delete confirm inline instead of in sheets and alerts, and every playlist
//! is synced (no local playlists, so no sync switch). Remove Cover
//! shows on every owned playlist: YouTube Music doesn't say which have one.

use std::sync::{Arc, LazyLock};

use crate::design::focus::button;
use iced::font::Weight;
use iced::widget::image::Handle;
use iced::widget::{Row, Space, column, container, mouse_area, row, text, text_input};
use iced::{Alignment, Background, Border, Color, Element, Length, Task};
use trop::data::entities::song_entity::SongEntity;
use trop::detail::detail_models::PlaylistDetailInfo;
use trop::library::playlist_collaborators::{PlaylistCollaborator, PlaylistCollaborators};
use trop::library::playlist_cover_uploader::PlaylistCoverUploader;
use trop::library::playlist_removal::PlaylistRemoval;
use trop::library::playlist_song_edits::PlaylistSongEdits;
use trop::network::connectivity::Connectivity;
use trop::network::models::yt_item::SongItem;

use crate::cover_crop::{self, Crop};
use crate::now_playing::{self, QueueDrag};
use crate::popover::Popover;
use crate::services::Services;
use crate::ui::{self, Covers};
use crate::{App, Detail, Message, Route, theme};

pub const NEW_PLAYLIST_INPUT: &str = "new-playlist";
const RENAME_INPUT: &str = "rename-playlist";
const FILTER_INPUT: &str = "add-songs-filter";
/// Songs the Add songs panel lists at once.
const ADD_LIMIT: usize = 30;
/// Between two rows while they can be moved.
const ROW_GAP: f32 = 2.0;

#[derive(Default)]
pub struct State {
    new: New,
    /// The photo being cropped for a cover.
    pub(crate) crop: Option<Crop>,
    page: Page,
}

/// The New Playlist form.
#[derive(Default)]
struct New {
    name: String,
    /// What joins it once it's made.
    songs: Vec<String>,
    /// The cover to upload, and as shown.
    cover: Option<(Vec<u8>, Handle)>,
    creating: bool,
    error: Option<String>,
    /// Its id once it exists: after a failed upload only the cover is sent again.
    made: Option<String>,
}

/// A playlist just made, whether its songs joined and whether its cover did.
#[derive(Debug, Clone)]
pub struct Made {
    id: String,
    songs: Result<(), String>,
    cover: Result<(), String>,
}

/// What the playlist page `id` has open. Opening another playlist starts fresh.
#[derive(Default)]
pub struct Page {
    id: String,
    rename: Option<String>,
    confirm_delete: bool,
    /// The rows show move and remove buttons.
    editing: bool,
    /// The Add songs panel's filter; `None` while closed.
    adding: Option<String>,
    /// Library songs for the Add songs panel, newest first.
    library_songs: Vec<SongItem>,
    /// `Some` while the people list is open; empty until it loads.
    people: Option<Vec<PlaylistCollaborator>>,
    people_loaded: bool,
    /// A row dragged by its grip. It stays where it was dropped until the
    /// playlist has loaded again.
    drag: Option<QueueDrag>,
    /// A request is running; edits wait so the row ids stay current.
    busy: bool,
    /// YouTube's order was made the page's after a move: see
    /// `PlaylistSongEdits::keep_order`. Once per open page.
    order_kept: bool,
    error: Option<String>,
}

static CLOSED: LazyLock<Page> = LazyLock::new(Page::default);

impl State {
    /// The rows of playlist `id` show their edit buttons.
    pub fn editing(&self, id: &str) -> bool {
        self.page(id).editing || dev_editable()
    }

    /// A row is held, not yet dropped.
    pub fn dragging(&self) -> bool {
        self.page.drag.is_some() && !self.page.busy
    }

    fn page(&self, id: &str) -> &Page {
        if self.page.id == id {
            &self.page
        } else {
            &CLOSED
        }
    }

    #[cfg(test)]
    pub fn open_rename(&mut self, id: &str) {
        self.page_mut(id).rename = Some(String::new());
    }

    #[cfg(test)]
    pub fn rename_open(&self, id: &str) -> bool {
        self.page(id).rename.is_some()
    }

    #[cfg(test)]
    pub fn busy(&self, id: &str) -> bool {
        self.page(id).busy
    }

    /// The open page of playlist `id`, for an answer that arrives later: `None`
    /// when another playlist is open now, so the answer does not reset it.
    fn reply_page(&mut self, id: &str) -> Option<&mut Page> {
        (self.page.id == id).then_some(&mut self.page)
    }

    fn page_mut(&mut self, id: &str) -> &mut Page {
        if self.page.id != id {
            self.page = Page {
                id: id.to_owned(),
                ..Page::default()
            };
        }
        &mut self.page
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// Opens the form for a playlist with these songs.
    NewPlaylist(Vec<String>),
    NewName(String),
    Create,
    Created(Result<Made, String>),
    PickNewCover,
    RemoveNewCover,
    Rename,
    Name(String),
    SaveName,
    Delete,
    ConfirmDelete,
    Deleted(String, Result<(), String>),
    EditSongs,
    /// Moves the row at the first place to the second.
    Move(usize, usize),
    /// The grip of this row was pressed.
    Grab(usize),
    /// The pointer moved to this height in the rows during a drag.
    Drag(f32),
    Drop,
    Remove(usize),
    AddSongs,
    Filter(String),
    LibrarySongs(Vec<SongItem>),
    Add(String),
    PickCover,
    RemoveCover,
    /// The file dialog closed: the playlist it was opened for, `None` for the
    /// new one, and the photo.
    CoverPicked(Option<String>, Picked),
    Crop(cover_crop::Msg),
    /// The crop, as a JPEG.
    Cropped(Option<String>, Option<Vec<u8>>),
    People,
    PeopleLoaded(String, Vec<PlaylistCollaborator>),
    /// A change reached YouTube Music, or failed: the page reloads.
    Done(String, Result<(), String>),
    Reloaded(String, Result<Arc<Detail>, String>),
    /// Closes the open field or confirmation.
    Cancel,
}

/// What came out of the file dialog.
#[derive(Debug, Clone)]
pub enum Picked {
    Nothing,
    Unreadable,
    Photo(Arc<::image::DynamicImage>),
}

/// What's said about a photo that can't be used.
const UNREADABLE: &str = "This image can't be used. Try a different one.";

fn msg(message: Msg) -> Message {
    Message::PlaylistEdit(message)
}

impl App {
    /// Whether the playlist is the account's own.
    pub(crate) fn owns(&self, info: &PlaylistDetailInfo) -> bool {
        let account = match &self.session {
            crate::Session::SignedIn(Some(Ok(account))) => Some(account.name.as_str()),
            _ => None,
        };
        is_owner(info, account)
    }

    /// The playlist on screen, with its id.
    fn shown_playlist(&self) -> Option<(String, &PlaylistDetailInfo)> {
        let Route::Playlist(id) = self.route() else {
            return None;
        };
        match self.details.get(&self.route().key()?) {
            Some(crate::Load::Loaded(detail)) => match detail.as_ref() {
                Detail::Playlist { info, .. } => Some((id.clone(), info)),
                _ => None,
            },
            _ => None,
        }
    }

    pub(crate) fn update_playlist_edit(&mut self, message: Msg) -> Task<Message> {
        match message {
            message @ (Msg::NewPlaylist(..)
            | Msg::NewName(..)
            | Msg::PickNewCover
            | Msg::RemoveNewCover) => self.update_new_playlist(message),
            Msg::Create => self.create_playlist(),
            Msg::Created(result) => self.created_playlist(result),
            message @ (Msg::CoverPicked(_, Picked::Unreadable) | Msg::Cropped(..)) => {
                self.update_cropped(message)
            }
            message @ (Msg::CoverPicked(..) | Msg::Crop(..)) => self.update_crop(message),
            message @ (Msg::Cancel | Msg::Deleted(..)) => self.update_deleted(message),
            message @ (Msg::PeopleLoaded(..)
            | Msg::Done(..)
            | Msg::Reloaded(..)
            | Msg::LibrarySongs(..)) => self.update_loaded(message),
            message => self.update_shown_playlist(message),
        }
    }

    /// The New Playlist dialog opens, or its name or cover changes.
    fn update_new_playlist(&mut self, message: Msg) -> Task<Message> {
        let edit = &mut self.playlist_edit;
        match message {
            Msg::NewPlaylist(songs) => {
                if !edit.new.creating {
                    edit.new = New {
                        songs,
                        ..New::default()
                    };
                }
                return self.show_popover(Some(Popover::NewPlaylist));
            }
            Msg::NewName(name) => edit.new.name = name,
            Msg::PickNewCover => return pick_cover(None),
            Msg::RemoveNewCover => edit.new.cover = None,
            _ => unreachable!("`update_playlist_edit` sends only these here"),
        }
        Task::none()
    }

    /// Create: makes the playlist, adds its songs, then sets its cover.
    fn create_playlist(&mut self) -> Task<Message> {
        let services = self.services.clone();
        let edit = &mut self.playlist_edit;
        let new = &mut edit.new;
        let name = new.name.trim().to_owned();
        if name.is_empty() || new.creating {
            return Task::none();
        }
        new.creating = true;
        new.error = None;
        let (songs, made) = (new.songs.clone(), new.made.clone());
        let cover = new.cover.as_ref().map(|(jpeg, _)| jpeg.clone());
        let create = async move {
            let (id, songs) = match made {
                Some(id) => (id, Ok(())),
                None => services.clone().create_playlist_with(name, songs).await?,
            };
            let cover = match cover {
                Some(jpeg) => set_cover(&services, jpeg, &id).await,
                None => Ok(()),
            };
            Ok(Made { id, songs, cover })
        };
        Task::perform(create, |result| msg(Msg::Created(result)))
    }

    /// The new playlist is made, or failed.
    fn created_playlist(&mut self, result: Result<Made, String>) -> Task<Message> {
        let edit = &mut self.playlist_edit;
        edit.new.creating = false;
        let made = match result {
            Ok(made) => made,
            Err(error) if self.popovers.open == Some(Popover::NewPlaylist) => {
                edit.new.error = Some(error);
                return Task::none();
            }
            Err(error) => return self.notify(&error),
        };
        let done = match &made.cover {
            Ok(()) => self.show_popover(None),
            Err(error) => {
                edit.new.error = Some(error.clone());
                edit.new.made = Some(made.id);
                Task::none()
            }
        };
        let notice = match (made.songs, made.cover) {
            (Err(error), _) => {
                log::warn!("Could not fill the new playlist: {error}");
                self.notify("Playlist created, but some songs weren't added.")
            }
            (_, Err(error)) => {
                log::warn!("Could not set the new playlist's cover: {error}");
                self.notify("Playlist created, but its cover wasn't added.")
            }
            _ => self.notify("Playlist created"),
        };
        Task::batch([self.reload_library(), notice, done])
    }

    /// A cover was picked, and the crop dialog fits it.
    fn update_crop(&mut self, message: Msg) -> Task<Message> {
        let edit = &mut self.playlist_edit;
        match message {
            Msg::CoverPicked(_, Picked::Nothing) => {}
            Msg::CoverPicked(playlist, Picked::Photo(photo)) => {
                edit.crop = Some(Crop::new(playlist, Arc::unwrap_or_clone(photo)));
            }
            Msg::Crop(cover_crop::Msg::Cancel) => edit.crop = None,
            Msg::Crop(cover_crop::Msg::Done) => {
                let Some(mut crop) = edit.crop.take() else {
                    return Task::none();
                };
                let playlist = crop.playlist.take();
                return Task::perform(
                    tokio::task::spawn_blocking(move || crop.jpeg()),
                    move |jpeg| msg(Msg::Cropped(playlist.clone(), jpeg.ok().flatten())),
                );
            }
            Msg::Crop(message) => {
                if let Some(crop) = &mut edit.crop {
                    crop.update(message);
                }
            }
            _ => unreachable!("`update_playlist_edit` sends only these here"),
        }
        Task::none()
    }

    /// The cropped cover goes to the new playlist, or to the playlist it was picked for.
    fn update_cropped(&mut self, message: Msg) -> Task<Message> {
        let services = self.services.clone();
        let edit = &mut self.playlist_edit;
        match message {
            Msg::CoverPicked(_, Picked::Unreadable) | Msg::Cropped(_, None) => {
                return self.notify(UNREADABLE);
            }
            Msg::Cropped(None, Some(jpeg)) => {
                edit.new.cover = Some((jpeg.clone(), Handle::from_bytes(jpeg)));
            }
            // For the playlist the dialog was opened on, not the one on screen now.
            Msg::Cropped(Some(id), Some(jpeg)) => {
                let page = edit.page_mut(&id);
                if page.busy {
                    return Task::none();
                }
                page.busy = true;
                page.error = None;
                return Task::perform(
                    async move {
                        let result = set_cover(&services, jpeg, &id).await;
                        (id, result)
                    },
                    |(id, result)| msg(Msg::Done(id, result)),
                );
            }
            _ => unreachable!("`update_playlist_edit` sends only these here"),
        }
        Task::none()
    }

    /// Cancel closes the page's questions; a deleted playlist leaves the page.
    fn update_deleted(&mut self, message: Msg) -> Task<Message> {
        let edit = &mut self.playlist_edit;
        match message {
            Msg::Cancel => {
                let page = &mut edit.page;
                page.rename = None;
                page.confirm_delete = false;
                page.error = None;
            }
            Msg::Deleted(id, result) => {
                // A reply for a playlist that is no longer open leaves the open one alone.
                let page = edit.reply_page(&id);
                if let Some(page) = page {
                    page.busy = false;
                }
                match result {
                    Ok(()) => {
                        self.details.remove(&format!("playlist:{id}"));
                        let back = if *self.route() == Route::Playlist(id) {
                            Task::done(Message::Back)
                        } else {
                            Task::none()
                        };
                        return Task::batch([self.reload_library(), back]);
                    }
                    Err(error) => match edit.reply_page(&id) {
                        Some(page) => page.error = Some(error),
                        None => return self.notify(&error),
                    },
                }
            }
            _ => unreachable!("`update_playlist_edit` sends only these here"),
        }
        Task::none()
    }

    /// Answers for the page: collaborators, an edit done, the reloaded playlist, library songs.
    fn update_loaded(&mut self, message: Msg) -> Task<Message> {
        let services = self.services.clone();
        let edit = &mut self.playlist_edit;
        match message {
            Msg::PeopleLoaded(id, people) => {
                let urls: Vec<_> = people.iter().filter_map(|p| p.avatar_url.clone()).collect();
                if let Some(page) = edit.reply_page(&id) {
                    page.people_loaded = true;
                    if page.people.is_some() {
                        page.people = Some(people);
                    }
                }
                self.fetch_covers(urls)
            }
            Msg::Done(id, result) => {
                if let (Err(error), Some(page)) = (result, edit.reply_page(&id)) {
                    page.error = Some(error);
                    // The order may not have been checked: the next move does it.
                    page.order_kept = false;
                }
                // Reloaded even after a failure: part of a change may have landed.
                let route = Route::Playlist(id.clone());
                Task::perform(services.load_detail(route), move |result| {
                    msg(Msg::Reloaded(id.clone(), result.map(Arc::new)))
                })
            }
            Msg::Reloaded(id, result) => {
                if let Some(page) = edit.reply_page(&id) {
                    page.busy = false;
                    page.drag = None;
                }
                let key = format!("playlist:{id}");
                self.update(Message::DetailLoaded(self.sessions, key, result))
            }
            Msg::LibrarySongs(songs) => {
                let urls: Vec<_> = songs
                    .iter()
                    .take(ADD_LIMIT)
                    .filter_map(|s| s.thumbnail_url.clone())
                    .collect();
                edit.page.library_songs = songs;
                self.fetch_covers(urls)
            }
            _ => unreachable!("`update_playlist_edit` sends only these here"),
        }
    }

    /// Messages from the playlist page on screen.
    fn update_shown_playlist(&mut self, message: Msg) -> Task<Message> {
        match message {
            message @ (Msg::Rename
            | Msg::Name(..)
            | Msg::SaveName
            | Msg::Delete
            | Msg::ConfirmDelete) => self.update_playlist_name(message),
            message @ (Msg::EditSongs | Msg::Grab(..) | Msg::Drag(..)) => {
                self.update_playlist_drag(message)
            }
            message @ (Msg::Drop | Msg::Move(..)) => self.update_playlist_move(message),
            message @ Msg::Remove(..) => self.update_playlist_remove(message),
            message => self.update_playlist_adding(message),
        }
    }

    /// Rename and Delete, and their answers.
    fn update_playlist_name(&mut self, message: Msg) -> Task<Message> {
        let Some((id, info)) = self.shown_playlist() else {
            return Task::none();
        };
        let title = info.title.clone();
        let owned = self.owns(info);
        let services = self.services.clone();
        let page = self.playlist_edit.page_mut(&id);
        let done = {
            let id = id.clone();
            move |result| msg(Msg::Done(id.clone(), result))
        };
        match message {
            Msg::Rename => {
                page.rename = Some(title);
                page.confirm_delete = false;
                return iced::widget::operation::focus(RENAME_INPUT);
            }
            Msg::Name(name) => page.rename = Some(name),
            Msg::SaveName => {
                let name = page.rename.as_deref().unwrap_or_default().trim().to_owned();
                if name.is_empty() || page.busy {
                    return Task::none();
                }
                page.rename = None;
                if name == title {
                    return Task::none();
                }
                page.busy = true;
                return Task::perform(
                    async move {
                        PlaylistSongEdits::rename(&services.sync, &id, &name)
                            .await
                            .map_err(|error| error.to_string())
                    },
                    done,
                );
            }
            Msg::Delete => {
                page.confirm_delete = true;
                page.rename = None;
            }
            Msg::ConfirmDelete => {
                page.confirm_delete = false;
                page.busy = true;
                page.error = None;
                return remove(services, id, owned);
            }
            _ => unreachable!("`update_shown_playlist` sends only these here"),
        }
        Task::none()
    }

    /// Edit Songs, and a row dragged to a new place.
    fn update_playlist_drag(&mut self, message: Msg) -> Task<Message> {
        let Some((id, info)) = self.shown_playlist() else {
            return Task::none();
        };
        let len = info.songs.len();
        let page = self.playlist_edit.page_mut(&id);
        match message {
            Msg::EditSongs => {
                page.editing = !page.editing;
                page.drag = page.drag.filter(|_| page.busy);
            }
            Msg::Grab(index) => {
                if !page.busy {
                    page.drag = Some(QueueDrag {
                        from: index,
                        to: index,
                    });
                }
            }
            Msg::Drag(y) => {
                if let Some(drag) = page.drag.as_mut().filter(|_| !page.busy) {
                    let row = (y / (ui::TRACK_ROW + ROW_GAP)).max(0.0) as usize;
                    drag.to = row.min(len.saturating_sub(1));
                }
            }
            _ => unreachable!("`update_shown_playlist` sends only these here"),
        }
        Task::none()
    }

    /// A dragged row is dropped, or a row moves: the playlist saves its new order.
    fn update_playlist_move(&mut self, message: Msg) -> Task<Message> {
        let Some((id, info)) = self.shown_playlist() else {
            return Task::none();
        };
        let rows = Some(playlist_rows(info));
        let services = self.services.clone();
        let page = self.playlist_edit.page_mut(&id);
        let done = {
            let id = id.clone();
            move |result| msg(Msg::Done(id.clone(), result))
        };
        match message {
            Msg::Drop | Msg::Move(..) => {
                if page.busy {
                    return Task::none();
                }
                if let Msg::Move(from, to) = message {
                    page.drag = Some(QueueDrag { from, to });
                }
                let Some((QueueDrag { from, to }, rows)) = page.drag.zip(rows) else {
                    return Task::none();
                };
                if from == to {
                    page.drag = None;
                    return Task::none();
                }
                page.busy = true;
                page.error = None;
                let keep_order = !std::mem::replace(&mut page.order_kept, true);
                Task::perform(
                    async move {
                        PlaylistSongEdits::move_song(
                            &services.sync,
                            &id,
                            rows,
                            from,
                            to,
                            keep_order,
                        )
                        .await
                        .map_err(|error| error.to_string())
                    },
                    done,
                )
            }
            _ => unreachable!("`update_shown_playlist` sends only these here"),
        }
    }

    /// A row is removed from the playlist.
    fn update_playlist_remove(&mut self, message: Msg) -> Task<Message> {
        let Some((id, info)) = self.shown_playlist() else {
            return Task::none();
        };
        let row = match message {
            Msg::Remove(index) => playlist_row(info, index),
            _ => None,
        };
        let services = self.services.clone();
        let page = self.playlist_edit.page_mut(&id);
        let done = {
            let id = id.clone();
            move |result| msg(Msg::Done(id.clone(), result))
        };
        match message {
            Msg::Remove(_) => {
                let Some((song, set_id)) = row.filter(|_| !page.busy) else {
                    return Task::none();
                };
                let Some(set_id) = set_id else {
                    page.error = Some(
                        "YouTube Music sent no id for this row, so it can't be removed.".into(),
                    );
                    return Task::none();
                };
                page.busy = true;
                page.error = None;
                Task::perform(
                    async move {
                        PlaylistSongEdits::remove(&services.sync, &song, &set_id, &id)
                            .await
                            .map_err(|error| error.to_string())
                    },
                    done,
                )
            }
            _ => unreachable!("`update_shown_playlist` sends only these here"),
        }
    }

    /// Add Songs, a picked cover and the collaborators.
    fn update_playlist_adding(&mut self, message: Msg) -> Task<Message> {
        let Some((id, info)) = self.shown_playlist() else {
            return Task::none();
        };
        let panel = info.collaborators_panel_params.clone();
        let services = self.services.clone();
        let on_top = self.settings.prefs.add_songs_to_top;
        let page = self.playlist_edit.page_mut(&id);
        let done = {
            let id = id.clone();
            move |result| msg(Msg::Done(id.clone(), result))
        };
        match message {
            Msg::AddSongs => {
                if page.adding.take().is_some() {
                    return Task::none();
                }
                page.adding = Some(String::new());
                return Task::batch([
                    Task::perform(library_songs(services), |songs| {
                        msg(Msg::LibrarySongs(songs))
                    }),
                    iced::widget::operation::focus(FILTER_INPUT),
                ]);
            }
            Msg::Filter(filter) => page.adding = Some(filter),
            Msg::Add(song) => {
                if page.busy {
                    return Task::none();
                }
                page.busy = true;
                page.error = None;
                return Task::perform(
                    async move {
                        PlaylistSongEdits::add(&services.sync, &song, &id, on_top)
                            .await
                            .map_err(|error| error.to_string())
                    },
                    done,
                );
            }
            Msg::PickCover => {
                if page.busy {
                    return Task::none();
                }
                return pick_cover(Some(id));
            }
            Msg::RemoveCover => {
                if page.busy {
                    return Task::none();
                }
                page.busy = true;
                page.error = None;
                return Task::perform(
                    async move {
                        PlaylistCoverUploader::remove_cover(&services.sync, &id)
                            .await
                            .map_err(|error| error.to_string())
                    },
                    done,
                );
            }
            Msg::People => {
                if page.people.take().is_some() {
                    return Task::none();
                }
                page.people = Some(Vec::new());
                let Some(params) = panel.filter(|_| !page.people_loaded) else {
                    return Task::none();
                };
                return Task::perform(
                    async move {
                        (
                            id,
                            PlaylistCollaborators::fetch(&services.client, &params).await,
                        )
                    },
                    |(id, people)| msg(Msg::PeopleLoaded(id, people)),
                );
            }
            _ => {}
        }
        Task::none()
    }
}

/// The song at `index`, and its set id if YouTube Music sent one.
fn playlist_row(info: &PlaylistDetailInfo, index: usize) -> Option<(String, Option<String>)> {
    let song = info.songs.get(index)?.video_id.clone();
    Some((song, info.set_video_ids.get(index).cloned().flatten()))
}

/// Each song with its set id, if YouTube Music sent one.
fn playlist_rows(info: &PlaylistDetailInfo) -> Vec<(String, Option<String>)> {
    let set_ids = info
        .set_video_ids
        .iter()
        .cloned()
        .chain(std::iter::repeat(None));
    let ids = info.songs.iter().map(|song| song.video_id.clone());
    ids.zip(set_ids).collect()
}

/// Deletes the playlist if it's yours, or takes it out of the library.
pub fn remove(services: Arc<Services>, id: String, owned: bool) -> Task<Message> {
    Task::perform(
        async move {
            let result = PlaylistRemoval::remove(&services.sync, &id, owned)
                .await
                .map_err(|error| error.to_string());
            (id, result)
        },
        |(id, result)| msg(Msg::Deleted(id, result)),
    )
}

/// Swift `ownsPlaylist`: collaborators can change a shared playlist's songs.
/// The rest is its author's.
fn is_owner(info: &PlaylistDetailInfo, account: Option<&str>) -> bool {
    info.is_editable
        && (!info.is_collaborative || account.is_some() && info.author_name.as_deref() == account)
}

/// Dev aid: WOOF_EDITABLE=1 shows every playlist as yours with its rows in
/// edit mode, for snapshots without an account. Edits still need one.
fn dev_editable() -> bool {
    std::env::var("WOOF_EDITABLE").is_ok()
}

/// Swift `AddSongToPlaylistView.loadSongs`: the newest library songs with a title.
async fn library_songs(services: Arc<Services>) -> Vec<SongItem> {
    tokio::task::spawn_blocking(move || {
        services
            .db
            .fetch_all_sql::<SongEntity>(
                "SELECT * FROM song WHERE title != '' ORDER BY create_date DESC LIMIT 200",
                [],
            )
            .unwrap_or_default()
            .iter()
            .map(crate::services::song_item)
            .collect()
    })
    .await
    .unwrap_or_default()
}

/// The system file picker, for the cover of `playlist` or of the new one.
fn pick_cover(playlist: Option<String>) -> Task<Message> {
    let pick = async {
        let file = rfd::AsyncFileDialog::new()
            .set_title("Choose a playlist cover")
            .add_filter("Images", &["jpg", "jpeg", "png", "webp"])
            .pick_file()
            .await;
        let Some(file) = file else {
            return Picked::Nothing;
        };
        let bytes = file.read().await;
        let photo = tokio::task::spawn_blocking(move || cover_crop::decode(&bytes)).await;
        match photo.ok().flatten() {
            Some(photo) => Picked::Photo(Arc::new(photo)),
            None => Picked::Unreadable,
        }
    };
    Task::perform(pick, move |picked| {
        msg(Msg::CoverPicked(playlist.clone(), picked))
    })
}

async fn set_cover(services: &Services, jpeg: Vec<u8>, id: &str) -> Result<(), String> {
    PlaylistCoverUploader::set_cover(&services.sync, jpeg, id)
        .await
        .map(drop)
        .map_err(|error| error.to_string())
}

// MARK: - Views

/// The New Playlist form: its cover, its name and what can be done.
pub fn new_playlist(state: &State) -> Element<'_, Message> {
    let new = &state.new;
    let ready = !new.name.trim().is_empty() && !new.creating;
    let idle = |message| (!new.creating).then(|| msg(message));
    let art = new_cover(new, idle(Msg::PickNewCover));
    let label = if new.cover.is_some() {
        "Change Cover"
    } else {
        "Add Cover"
    };
    let name = text_input("Playlist name", &new.name)
        .id(NEW_PLAYLIST_INPUT)
        .on_input(|name| msg(Msg::NewName(name)))
        .on_submit(msg(Msg::Create))
        .size(15)
        .padding([10, 14])
        .style(ui::field_style);
    let cover_buttons = row![pill(label, None, idle(Msg::PickNewCover), false)]
        .push((new.cover.is_some()).then(|| pill("Remove", None, idle(Msg::RemoveNewCover), false)))
        .spacing(8);
    let mut body = column![
        text("New Playlist")
            .size(18)
            .font(theme::weight(Weight::Bold)),
        row![
            art,
            column![name, cover_buttons].spacing(12).width(Length::Fill),
        ]
        .spacing(16)
        .align_y(Alignment::Center),
    ]
    .spacing(16)
    .padding(20);
    if !new.songs.is_empty() {
        let count = crate::services::songs_label(new.songs.len() as i64);
        body = body.push(
            text(format!("Adds {count} once created."))
                .size(13)
                .color(theme::secondary()),
        );
    }
    if let Some(error) = &new.error {
        body = body.push(error_text(error));
    }
    body.push(new_buttons(new, ready)).into()
}

/// The new playlist's cover, or a picture icon; a click picks one.
fn new_cover(new: &New, pick: Option<Message>) -> Element<'_, Message> {
    /// The cover's side.
    const COVER: f32 = 112.0;
    let art: Element<'_, Message> = match &new.cover {
        Some((_, shown)) => iced::widget::image(shown.clone())
            .width(COVER)
            .height(COVER)
            .border_radius(14)
            .into(),
        None => container(
            ui::icon(icons::IMAGE, 32.0).style(|_, _| iced::widget::svg::Style {
                color: Some(theme::secondary()),
            }),
        )
        .center(COVER)
        .into(),
    };
    button(art)
        .padding(0)
        .on_press_maybe(pick)
        .style(|_, status| button::Style {
            background: Some(Background::Color(if status == button::Status::Hovered {
                theme::pressed()
            } else {
                theme::hover()
            })),
            border: Border::default().rounded(14),
            ..button::Style::default()
        })
        .into()
}

/// Cancel and Create (Creating…, or Retry once the playlist is made).
fn new_buttons(new: &New, ready: bool) -> Row<'_, Message> {
    let create = match (new.creating, &new.made) {
        (true, _) => "Creating…",
        (false, Some(_)) => "Retry",
        _ => "Create",
    };
    row![
        Space::new().width(Length::Fill),
        pill(
            "Cancel",
            None,
            (!new.creating).then_some(Message::Popover(None)),
            false
        ),
        ui::accent_button(create, None, ready.then(|| msg(Msg::Create))),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
}

/// The pills under the playlist header and whatever they opened. `removal` is
/// whether it can be deleted (`true`) or only taken out of the library.
/// Adds the playlist's rows to its More menu: Sync on top, then Add Songs,
/// Edit Songs, Rename, Change Cover and People, then Delete or Remove.
pub fn menu_entries(
    menu: &mut crate::collections::PageMenu,
    state: &State,
    info: &PlaylistDetailInfo,
    removal: Option<bool>,
) {
    use crate::collections::Entry;
    let page = state.page(&info.playlist_id);
    let owned = removal == Some(true) || dev_editable();
    if page.busy {
        return;
    }
    if removal.is_some() {
        menu[0].insert(
            0,
            Entry::new(crate::settings::icons::SYNC, "Sync", Message::Refresh),
        );
    }
    edit_entries(&mut menu[2], page, info, owned);
    if owned || removal.is_some() {
        let label = if owned {
            "Delete Playlist"
        } else {
            "Remove from Library"
        };
        menu[3].push(Entry::red(icons::TRASH, label, msg(Msg::Delete)));
    }
}

/// Add Songs, Edit Songs, Rename, Change Cover and People, as each applies.
fn edit_entries(
    edits: &mut Vec<crate::collections::Entry>,
    page: &Page,
    info: &PlaylistDetailInfo,
    owned: bool,
) {
    use crate::collections::Entry;
    let can_edit_songs = owned || info.is_editable || info.is_collaborative;
    if can_edit_songs {
        edits.push(Entry::new(icons::PLUS, "Add Songs", msg(Msg::AddSongs)));
        if !info.songs.is_empty() {
            let label = if page.editing {
                "Done Editing"
            } else {
                "Edit Songs"
            };
            edits.push(Entry::new(icons::EDIT, label, msg(Msg::EditSongs)));
        }
    }
    if owned {
        edits.push(Entry::new(icons::EDIT, "Rename", msg(Msg::Rename)));
        edits.push(Entry::new(
            icons::IMAGE,
            "Change Cover",
            msg(Msg::PickCover),
        ));
        edits.push(Entry::new(
            icons::IMAGE,
            "Remove Cover",
            msg(Msg::RemoveCover),
        ));
    }
    if info.collaborators_panel_params.is_some() {
        let count = info.collaborator_avatar_urls.len();
        edits.push(Entry::new(
            icons::PEOPLE,
            format!("People · {count}"),
            msg(Msg::People),
        ));
    }
}

/// What the More menu opened under the header: the rename field, the delete
/// question, an error, the people and the add-songs panel; "Saving…" while busy.
pub fn actions<'a>(
    covers: &'a Covers,
    state: &'a State,
    info: &'a PlaylistDetailInfo,
    removal: Option<bool>,
) -> Option<Element<'a, Message>> {
    let page = state.page(&info.playlist_id);
    let owned = removal == Some(true) || dev_editable();
    let mut parts: Vec<Element<'a, Message>> = Vec::new();
    if page.busy {
        parts.push(Element::from(
            text("Saving…").size(13).color(theme::secondary()),
        ));
    }
    if let Some(name) = &page.rename {
        parts.push(rename_row(name));
    }
    if page.confirm_delete {
        parts.push(delete_row(info, owned));
    }
    if let Some(error) = &page.error {
        parts.push(Element::from(
            row![
                error_text(error),
                pill("Dismiss", None, Some(msg(Msg::Cancel)), false)
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        ));
    }
    if let Some(people) = &page.people {
        parts.push(Element::from(people_list(
            covers,
            people,
            page.people_loaded,
        )));
    }
    if let Some(filter) = &page.adding {
        parts.push(Element::from(add_panel(covers, page, info, filter)));
    }
    (!parts.is_empty()).then(|| column(parts).spacing(14).into())
}

/// The rename field with Save and Cancel.
fn rename_row(name: &str) -> Element<'_, Message> {
    row![
        text_input("Playlist name", name)
            .id(RENAME_INPUT)
            .on_input(|name| msg(Msg::Name(name)))
            .on_submit(msg(Msg::SaveName))
            .size(14)
            .padding([9, 14])
            .width(320)
            .style(ui::field_style),
        ui::accent_button(
            "Save",
            None,
            (!name.trim().is_empty()).then(|| msg(Msg::SaveName))
        ),
        pill("Cancel", None, Some(msg(Msg::Cancel)), false),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

/// Asks before the playlist is deleted, or taken out of the library.
fn delete_row(info: &PlaylistDetailInfo, owned: bool) -> Element<'_, Message> {
    let question = if owned {
        format!(
            "Delete \u{201C}{}\u{201D}? This can't be undone.",
            info.title
        )
    } else {
        format!(
            "Remove \u{201C}{}\u{201D} from your library? The playlist itself stays on YouTube Music.",
            info.title
        )
    };
    row![
        text(question).size(14),
        danger_button(
            if owned { "Delete" } else { "Remove" },
            msg(Msg::ConfirmDelete)
        ),
        pill("Cancel", None, Some(msg(Msg::Cancel)), false),
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .into()
}

fn people_list<'a>(
    covers: &'a Covers,
    people: &'a [PlaylistCollaborator],
    loaded: bool,
) -> Element<'a, Message> {
    if people.is_empty() {
        let note = if loaded {
            "Couldn't load the people on this playlist."
        } else {
            "Loading people…"
        };
        return text(note).size(13).color(theme::secondary()).into();
    }
    let rows = people.iter().map(|person| {
        let mut line = row![
            ui::cover(covers, person.avatar_url.as_deref(), 32.0, 16.0),
            text(&person.name)
                .size(14)
                .font(theme::weight(Weight::Medium)),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        if person.is_owner {
            line = line.push(text("Owner").size(12).color(theme::accent_text()));
        }
        let open = person
            .channel_id
            .clone()
            .map(|id| Message::Navigate(Route::Artist(id)));
        ui::clickable(container(line).padding([4, 8]), open, 0.0)
    });
    container(column(rows).spacing(2)).max_width(420).into()
}

/// Swift `AddSongToPlaylistView`: library songs not yet on the playlist,
/// filtered by title or artist.
fn add_panel<'a>(
    covers: &'a Covers,
    page: &'a Page,
    info: &'a PlaylistDetailInfo,
    filter: &'a str,
) -> Element<'a, Message> {
    let query = filter.to_lowercase();
    let matches = page
        .library_songs
        .iter()
        .filter(|song| !info.songs.iter().any(|s| s.video_id == song.video_id))
        .filter(|song| {
            query.is_empty()
                || song.title.to_lowercase().contains(&query)
                || ui::artists(&song.artists).to_lowercase().contains(&query)
        })
        .take(ADD_LIMIT);
    let rows: Vec<Element<'a, Message>> = matches
        .map(|song| add_row(covers, song, page.busy))
        .collect();
    let list: Element<'a, Message> = if rows.is_empty() {
        text(if page.library_songs.is_empty() {
            "Songs you like will appear here."
        } else {
            "No library songs match."
        })
        .size(13)
        .color(theme::secondary())
        .into()
    } else {
        column(rows).spacing(2).into()
    };
    container(
        column![
            text_input("Search your library songs", filter)
                .id(FILTER_INPUT)
                .on_input(|filter| msg(Msg::Filter(filter)))
                .size(14)
                .padding([9, 14])
                .style(ui::field_style),
            list,
        ]
        .spacing(10),
    )
    .padding(14)
    .max_width(640)
    .style(|_| container::Style {
        background: Some(Background::Color(theme::placeholder())),
        border: Border::default().rounded(16),
        ..container::Style::default()
    })
    .into()
}

/// A library song with Add, in the add-songs panel.
fn add_row<'a>(covers: &'a Covers, song: &SongItem, busy: bool) -> Element<'a, Message> {
    row![
        ui::cover(covers, song.thumbnail_url.as_deref(), 40.0, 6.0),
        column![
            text(ui::fit(&song.title, 360.0, 14.0))
                .size(14)
                .font(theme::weight(Weight::Medium))
                .wrapping(text::Wrapping::None),
            text(ui::fit(&ui::artists(&song.artists), 360.0, 13.0))
                .size(13)
                .color(theme::secondary())
                .wrapping(text::Wrapping::None),
        ]
        .spacing(2)
        .width(Length::Fill),
        pill(
            "Add",
            Some(icons::PLUS),
            (!busy).then(|| msg(Msg::Add(song.video_id.clone()))),
            false
        ),
    ]
    .spacing(14)
    .align_y(Alignment::Center)
    .height(ui::TRACK_ROW)
    .padding([0, 8])
    .into()
}

/// The playlist's rows with a grip to drag them by, and move up, move down and
/// remove buttons.
pub fn edit_tracks<'a>(
    covers: &'a Covers,
    state: &'a State,
    info: &'a PlaylistDetailInfo,
    songs: &Arc<Vec<SongItem>>,
    playing: Option<&str>,
) -> Element<'a, Message> {
    let page = state.page(&info.playlist_id);
    let last = songs.len().saturating_sub(1);
    // Changes are saved on YouTube.
    let can_save = !page.busy && !Connectivity::is_offline();
    let idle = |message: Msg, allowed: bool| (allowed && can_save).then(|| msg(message));
    let rows = column((0..songs.len()).map(|row| {
        let index = page.drag.map_or(row, |drag| drag.song_at(row));
        let song = &songs[index];
        let is_playing = playing == Some(song.video_id.as_str());
        let lifted = page.drag.is_some_and(|drag| drag.from == index);
        let content = row![
            ui::track_row(
                covers,
                songs,
                index,
                true,
                is_playing,
                ui::artists(&song.artists),
                None
            ),
            round_button(
                icons::UP,
                "Move up",
                idle(Msg::Move(index, index.saturating_sub(1)), index > 0)
            ),
            round_button(
                icons::DOWN,
                "Move down",
                idle(Msg::Move(index, index + 1), index < last)
            ),
            round_button(icons::REMOVE, "Remove", idle(Msg::Remove(index), true)),
            now_playing::grip(idle(Msg::Grab(index), true)),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        now_playing::lift(content.into(), lifted)
    }))
    .spacing(ROW_GAP);
    // Always a mouse area, so the rows stay the same widgets when a drag starts.
    let mut area = mouse_area(rows);
    if state.dragging() {
        area = area
            .on_move(|point| msg(Msg::Drag(point.y)))
            .interaction(iced::mouse::Interaction::Grabbing);
    }
    area.into()
}

/// A pill like `ui::pill_button`, with an optional icon, a selected look and
/// a dimmed look while it does nothing.
pub(crate) fn pill<'a>(
    label: &str,
    glyph: Option<&'static [u8]>,
    message: Option<Message>,
    selected: bool,
) -> Element<'a, Message> {
    let enabled = message.is_some();
    let ink = if selected {
        theme::background()
    } else {
        theme::text()
    };
    let mut content = row![].spacing(6).align_y(Alignment::Center);
    if let Some(glyph) = glyph {
        content = content.push(
            ui::icon(glyph, 15.0)
                .opacity(if enabled { 1.0_f32 } else { 0.4 })
                .style(move |_, _| iced::widget::svg::Style { color: Some(ink) }),
        );
    }
    let label = text(label.to_owned())
        .size(14)
        .font(theme::weight(Weight::Medium));
    button(content.push(label))
        .padding([8, 16])
        .on_press_maybe(message)
        .style(move |_, status| button::Style {
            background: Some(Background::Color(match (selected, status) {
                (true, _) => theme::text(),
                (false, button::Status::Hovered) => theme::pressed(),
                _ => theme::hover(),
            })),
            border: Border::default().rounded(crate::theme::PILL),
            text_color: match (selected, enabled) {
                (true, _) => theme::background(),
                (false, true) => theme::text(),
                (false, false) => theme::secondary(),
            },
            ..button::Style::default()
        })
        .into()
}

pub(crate) fn danger_button<'a>(label: &'a str, message: Message) -> Element<'a, Message> {
    button(text(label).size(14).font(theme::weight(Weight::Bold)))
        .padding([8, 18])
        .on_press(message)
        .style(|_, status| button::Style {
            background: Some(Background::Color(if status == button::Status::Hovered {
                theme::CLOSE_PRESSED
            } else {
                theme::CLOSE
            })),
            border: Border::default().rounded(crate::theme::PILL),
            text_color: theme::text(),
            ..button::Style::default()
        })
        .into()
}

fn round_button<'a>(
    glyph: &'static [u8],
    label: &'a str,
    message: Option<Message>,
) -> Element<'a, Message> {
    let opacity = if message.is_some() { 1.0_f32 } else { 0.25 };
    iced::widget::tooltip(
        button(ui::icon(glyph, 16.0).opacity(opacity))
            .padding(8)
            .on_press_maybe(message)
            .style(|_, status| button::Style {
                background: (status == button::Status::Hovered)
                    .then_some(Background::Color(theme::hover())),
                border: Border::default().rounded(crate::theme::PILL),
                ..button::Style::default()
            }),
        container(text(label).size(12))
            .padding([4, 8])
            .style(|_| container::Style {
                background: Some(Background::Color(Color::from_rgb(0.16, 0.16, 0.17))),
                border: Border::default().rounded(8),
                ..container::Style::default()
            }),
        iced::widget::tooltip::Position::Top,
    )
    .into()
}

fn error_text(error: &str) -> Element<'_, Message> {
    text(error)
        .size(13)
        .color(theme::readable(theme::CLOSE))
        .into()
}

/// Glyphs, filled or stroked white; `ui::icon` tints them.
pub mod icons {
    pub const PLUS: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 5v14M5 12h14" fill="none" stroke="#fff" stroke-width="2.2" stroke-linecap="round"/></svg>"##;
    /// `pencil`.
    pub const EDIT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15.5 4.5l4 4L8.5 19.5l-5 1 1-5z"/><path d="M13 7l4 4"/></g></svg>"##;
    pub const IMAGE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linejoin="round"><rect x="3.5" y="4.5" width="17" height="15" rx="2.5"/><path d="M4 17l5-5 4 4 2.5-2.5L20 18"/></g><circle cx="15.5" cy="9" r="1.6" fill="#fff"/></svg>"##;
    pub const PEOPLE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"><circle cx="9" cy="8" r="3.2"/><path d="M3.5 19c.6-3.2 2.8-5 5.5-5s4.9 1.8 5.5 5"/><path d="M15.5 5.2a3 3 0 0 1 0 5.6M17.5 14.3c1.6.6 2.7 2.2 3 4.7"/></g></svg>"##;
    pub const TRASH: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 7h16M9.5 7V4.8h5V7M6.5 7l1 12.2a1 1 0 0 0 1 .8h7a1 1 0 0 0 1-.8l1-12.2M10 11v5M14 11v5"/></g></svg>"##;
    pub const UP: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M6 14.5l6-6 6 6" fill="none" stroke="#fff" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;
    pub const DOWN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M6 9.5l6 6 6-6" fill="none" stroke="#fff" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;
    pub const REMOVE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5" fill="none" stroke="#fff" stroke-width="2"/><path d="M8 12h8" stroke="#fff" stroke-width="2.2" stroke-linecap="round"/></svg>"##;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shared_playlist_is_its_authors() {
        let mut info = PlaylistDetailInfo {
            is_editable: true,
            author_name: Some("Ann".into()),
            ..PlaylistDetailInfo::default()
        };
        assert!(is_owner(&info, Some("Bob")), "not shared, so it's Bob's");
        info.is_collaborative = true;
        assert!(is_owner(&info, Some("Ann")) && !is_owner(&info, Some("Bob")));
        info.author_name = None;
        assert!(!is_owner(&info, None));
    }
}
