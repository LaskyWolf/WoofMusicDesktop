//! `App::menu_action`: what a song menu's rows do, one function per group.

use crate::*;
use song_menu::{Action, Menu};

impl App {
    pub(crate) fn menu_action(&mut self, action: Action) -> Task<Message> {
        let Some(menu) = self.menu.take() else {
            return Task::none();
        };
        let song = menu.song.clone();
        match action {
            a @ (Action::PlayNext
            | Action::AddToQueue
            | Action::Like(_)
            | Action::Pin(_)
            | Action::Download
            | Action::RemoveDownload) => self.menu_queue_action(song, a),
            a @ (Action::AddToPlaylist
            | Action::AddTo(..)
            | Action::NewPlaylist
            | Action::PlaylistName(_)
            | Action::CreatePlaylist) => self.menu_playlist_action(menu, song, a),
            a @ (Action::StartRadio
            | Action::RadioStyle(_)
            | Action::RadioLimit(_)
            | Action::RadioExplicit(_)
            | Action::RadioStart) => self.menu_radio_action(menu, song, a),
            a @ (Action::GoTo(_)
            | Action::ShareLyrics
            | Action::Suggest
            | Action::ShareCard
            | Action::OpenArtist(_)
            | Action::ShowArtists
            | Action::ShowDetails) => self.menu_share_action(menu, song, a),
            a @ (Action::Open(_)
            | Action::Select
            | Action::RemoveFromPlaylist
            | Action::RemoveFromQueue(_)
            | Action::StopAndClear
            | Action::Video) => self.menu_page_action(menu, a),
            a @ (Action::SleepMinutes(_) | Action::Sleep(_) | Action::SleepAtSongEnd) => {
                self.menu_sleep_action(menu, a)
            }
        }
    }

    /// Up next, the queue, likes, pins and downloads.
    fn menu_queue_action(&mut self, song: SongItem, action: Action) -> Task<Message> {
        match action {
            Action::PlayNext => {
                self.player.queue.enqueue_next(song);
                self.notify("Playing next")
            }
            Action::AddToQueue => {
                self.player.queue.append(std::slice::from_ref(&song));
                self.notify("Added to the queue")
            }
            Action::Like(liked) => self.like(song, liked),
            Action::Pin(pinned) => self.pin(song, pinned),
            Action::Download => {
                self.update_download(downloads::downloads::Msg::Start(Box::new(song)))
            }
            Action::RemoveDownload => {
                self.update_download(downloads::downloads::Msg::RemoveSongs(vec![song.video_id]))
            }
            _ => unreachable!("`menu_action` sends only these here"),
        }
    }

    /// Adding the song to a playlist, or to a new one.
    fn menu_playlist_action(
        &mut self,
        mut menu: Menu,
        song: SongItem,
        action: Action,
    ) -> Task<Message> {
        match action {
            Action::AddToPlaylist => {
                menu.open(song_menu::Page::Playlists(None), self.press);
                self.menu = Some(menu);
                Task::perform(self.services.clone().playlists(), Message::MenuPlaylists)
            }
            Action::AddTo(playlist_id, name) => {
                // It stays open, to add the song to others too.
                let is_new = menu.added.insert(playlist_id.clone());
                self.menu = Some(menu);
                if !is_new {
                    return Task::none();
                }
                let added = self
                    .services
                    .clone()
                    .add_to_playlist(playlist_id.clone(), song.video_id);
                Task::perform(added, move |result| {
                    Message::AddedToPlaylist(playlist_id, name, result)
                })
            }
            Action::NewPlaylist => {
                menu.page = song_menu::Page::NewPlaylist(String::new());
                self.menu = Some(menu);
                iced::widget::operation::focus(song_menu::NEW_PLAYLIST_INPUT)
            }
            Action::PlaylistName(name) => {
                menu.page = song_menu::Page::NewPlaylist(name);
                self.menu = Some(menu);
                Task::none()
            }
            Action::CreatePlaylist => self.create_menu_playlist(menu, song),
            _ => unreachable!("`menu_action` sends only these here"),
        }
    }

    /// The New Playlist page's Create: a playlist with the song in it.
    fn create_menu_playlist(&mut self, menu: Menu, song: SongItem) -> Task<Message> {
        let song_menu::Page::NewPlaylist(name) = &menu.page else {
            return Task::none();
        };
        let title = name.trim().to_owned();
        if title.is_empty() {
            self.menu = Some(menu);
            return Task::none();
        }
        Task::perform(
            self.services
                .clone()
                .create_playlist_with(title.clone(), vec![song.video_id]),
            move |result| {
                let added = result.and_then(|(_, added)| added);
                Message::AddedToPlaylist(String::new(), title.clone(), added)
            },
        )
    }

    /// The radio page: its options and its Start.
    fn menu_radio_action(
        &mut self,
        mut menu: Menu,
        song: SongItem,
        action: Action,
    ) -> Task<Message> {
        match action {
            Action::StartRadio => {
                menu.open(
                    song_menu::Page::Radio(self.settings.prefs.radio_options()),
                    self.press,
                );
                self.menu = Some(menu);
                Task::none()
            }
            Action::RadioStyle(_) | Action::RadioLimit(_) | Action::RadioExplicit(_) => {
                if let song_menu::Page::Radio(options) = &mut menu.page {
                    set_radio_option(options, action);
                }
                self.menu = Some(menu);
                Task::none()
            }
            Action::RadioStart => {
                let song_menu::Page::Radio(options) = menu.page else {
                    return Task::none();
                };
                let mut prefs = self.settings.prefs.clone();
                prefs.save_radio_options(options);
                Task::batch([
                    self.settings
                        .update(settings::Message::Change(prefs), &self.services),
                    self.start_radio(song, options),
                ])
            }
            _ => unreachable!("`menu_action` sends only these here"),
        }
    }

    /// Pages to go to, the song's artists and details, and sharing it.
    fn menu_share_action(
        &mut self,
        mut menu: Menu,
        song: SongItem,
        action: Action,
    ) -> Task<Message> {
        match action {
            Action::GoTo(route) => self.update(Message::Navigate(route)),
            Action::ShareLyrics => self.update(Message::Lyrics(lyrics::Message::ShareCard(None))),
            Action::Suggest => {
                self.menu = None;
                self.update(Message::Together(together::Msg::Suggest(Box::new(song))))
            }
            Action::ShareCard => self.menu_share_card(&song),
            Action::OpenArtist(artist) => self.update(Message::OpenArtist(artist)),
            Action::ShowArtists => {
                let kinds = song_menu::named_artists(&song)
                    .into_iter()
                    .map(|artist| {
                        Task::perform(
                            self.services.clone().artist_kind(artist.name.clone()),
                            |_| Message::Noop,
                        )
                    })
                    .collect::<Vec<_>>();
                menu.open(song_menu::Page::Artists, self.press);
                self.menu = Some(menu);
                Task::batch(kinds)
            }
            Action::ShowDetails => {
                menu.page = song_menu::Page::Details(None);
                self.menu = Some(menu);
                let id = song.video_id.clone();
                Task::perform(
                    self.services
                        .clone()
                        .song_details(id.clone(), song.duration),
                    move |details| Message::MenuDetails(id.clone(), Box::new(details)),
                )
            }
            _ => unreachable!("`menu_action` sends only these here"),
        }
    }

    /// Opens the share card studio on the song, with its cover once loaded.
    fn menu_share_card(&self, song: &SongItem) -> Task<Message> {
        let content = share_card::Content {
            lines: Vec::new(),
            title: song.title.clone(),
            artist: ui::artists(&song.artists),
            cover: None,
            colors: trop::utilities::ui_image_color_extraction::FALLBACK_COLORS,
            start_time: None,
            video_id: Some(song.video_id.clone()),
        };
        // The cover first, so the card opens complete.
        match song.thumbnail_url.clone() {
            Some(url) => Task::perform(self.services.clone().artwork(url), move |art| {
                let mut content = content.clone();
                if let Some(art) = art {
                    content.cover = Some(art.image);
                    content.colors = art.colors;
                }
                Message::OpenStudio(content, false)
            }),
            None => Task::done(Message::OpenStudio(content, false)),
        }
    }

    /// The menu's own pages, the page's selection, the queue and the video.
    fn menu_page_action(&mut self, mut menu: Menu, action: Action) -> Task<Message> {
        match action {
            Action::Open(page) => {
                menu.open(page, self.press);
                self.menu = Some(menu);
                Task::none()
            }
            Action::Select => {
                if let Some(row) = menu.row {
                    self.collections.select(row.index);
                }
                Task::none()
            }
            Action::RemoveFromPlaylist => {
                let Some(row) = menu.row else {
                    return Task::none();
                };
                self.collections.select(row.index);
                self.remove_picked()
            }
            Action::RemoveFromQueue(index) => {
                self.player.queue.remove(index);
                Task::none()
            }
            Action::StopAndClear => self.stop_and_clear(),
            Action::Video => self.update_videos(videos::Msg::Toggle),
            _ => unreachable!("`menu_action` sends only these here"),
        }
    }

    /// The sleep timer.
    fn menu_sleep_action(&mut self, mut menu: Menu, action: Action) -> Task<Message> {
        match action {
            Action::SleepMinutes(minutes) => {
                menu.page = song_menu::Page::Sleep(sleep_timer::digits(&minutes));
                self.menu = Some(menu);
                Task::none()
            }
            Action::Sleep(Some(minutes)) => {
                let minutes = minutes.clamp(1, sleep_timer::LONGEST);
                self.sleep.start(minutes, Instant::now());
                self.defaults.sleep_minutes = minutes;
                let summary = self.sleep.summary(Instant::now()).unwrap_or_default();
                Task::batch([
                    self.notify(&format!("Sleep timer: {summary}")),
                    self.save_defaults(),
                ])
            }
            Action::Sleep(None) => {
                self.sleep.cancel();
                self.notify("Sleep timer off")
            }
            Action::SleepAtSongEnd => {
                self.sleep.stop_at_song_end();
                self.notify("Pausing at the end of this song")
            }
            _ => unreachable!("`menu_action` sends only these here"),
        }
    }
}

/// One of the radio page's options, as the row set it.
fn set_radio_option(options: &mut RadioOptions, action: Action) {
    match action {
        Action::RadioStyle(style) => options.style = style,
        Action::RadioLimit(limit) => options.limit = limit,
        Action::RadioExplicit(on) => options.allow_explicit = on,
        _ => {}
    }
}
