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
            | Action::RemoveDownload
            | Action::DeleteUpload) => self.menu_queue_action(song, a),
            a @ (Action::AddToPlaylist
            | Action::AddTo(..)
            | Action::NewPlaylist
            | Action::PlaylistName(_)
            | Action::CreatePlaylist) => self.menu_playlist_action(menu, song, a),
            a @ (Action::StartRadio
            | Action::RadioStyle(_)
            | Action::RadioLimit(_)
            | Action::RadioExplicit(_)
            | Action::RadioInfinite(_)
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
            a @ (Action::SleepMinutes(_)
            | Action::Sleep(_)
            | Action::SleepAtSongEnd
            | Action::SleepSession(_)) => self.menu_sleep_action(menu, a),
            a @ (Action::BlockSong(_) | Action::BlockArtist(..)) => self.menu_block_action(song, a),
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
            Action::DeleteUpload => {
                self.update_download(downloads::downloads::Msg::DeleteUpload(song.video_id))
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
                let choices = (self.services.clone()).playlist_choices(vec![song.video_id]);
                Task::perform(choices, Message::MenuPlaylists)
            }
            Action::AddTo(playlist_id, name) => {
                // It stays open, to add the song to others too.
                if !menu.changing.insert(playlist_id.clone()) {
                    self.menu = Some(menu);
                    return Task::none();
                }
                let adds = !menu.having.remove(&playlist_id);
                if adds {
                    menu.having.insert(playlist_id.clone());
                }
                self.menu = Some(menu);
                let change = self.services.clone().change_playlist(
                    playlist_id.clone(),
                    vec![song.video_id],
                    adds,
                );
                Task::perform(change, move |result| {
                    Message::ChangedPlaylist(playlist_id, name, adds, result)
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
                Message::ChangedPlaylist(String::new(), title.clone(), true, added)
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
                    song_menu::Page::Radio(
                        self.settings.prefs.radio_options(),
                        self.settings.prefs.infinite_radio,
                    ),
                    self.press,
                );
                self.menu = Some(menu);
                Task::none()
            }
            Action::RadioStyle(_) | Action::RadioLimit(_) | Action::RadioExplicit(_) => {
                if let song_menu::Page::Radio(options, _) = &mut menu.page {
                    set_radio_option(options, action);
                }
                self.menu = Some(menu);
                Task::none()
            }
            Action::RadioInfinite(on) => {
                if let song_menu::Page::Radio(_, infinite) = &mut menu.page {
                    *infinite = on;
                }
                self.menu = Some(menu);
                Task::none()
            }
            Action::RadioStart => {
                let song_menu::Page::Radio(options, infinite) = menu.page else {
                    return Task::none();
                };
                let mut prefs = self.settings.prefs.clone();
                prefs.save_radio_options(options);
                prefs.infinite_radio = infinite;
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
            start_time: None,
            video_id: Some(song.video_id.clone()),
        };
        // The cover first, so the card opens complete.
        match song.thumbnail_url.clone() {
            Some(url) => Task::perform(self.services.clone().artwork(url), move |art| {
                let mut content = content.clone();
                if let Some(art) = art {
                    content.cover = Some(art.image);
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
            Action::SleepSession(Some(minutes)) => {
                let minutes = minutes.clamp(1, sleep_timer::LONGEST);
                self.defaults.sleep_minutes = minutes;
                let request = self.player.request;
                Task::batch([
                    self.notify("Finding calm music…"),
                    self.save_defaults(),
                    Task::perform(self.services.clone().sleep_songs(), move |result| {
                        Message::SleepSongs(minutes, request, result)
                    }),
                ])
            }
            Action::SleepSession(None) => {
                self.sleep.cancel();
                self.player.queue.is_sleep = false;
                let finished = self.finish_transition();
                if let Some(player) = &self.services.player {
                    player.set_paused(true);
                }
                self.read_player();
                Task::batch([finished, self.notify("Sleep session ended")])
            }
            _ => unreachable!("`menu_action` sends only these here"),
        }
    }

    /// Plays a sleep session's songs until the timer fades them out.
    pub(crate) fn start_sleep(
        &mut self,
        minutes: u64,
        request: u64,
        result: Result<Vec<SongItem>, String>,
    ) -> Task<Message> {
        // Another song was picked meanwhile.
        if request != self.player.request {
            return Task::none();
        }
        let songs = result.unwrap_or_else(|error| {
            log::warn!("Sleep session: {error}");
            Vec::new()
        });
        if songs.is_empty() {
            return self.notify("No sleep music found. Check your connection and try again.");
        }
        self.player.queue.set(&songs, 0);
        self.player.queue.is_radio = true;
        self.player.queue.is_sleep = true;
        self.sleep.start(minutes, Instant::now());
        Task::batch([
            self.start(),
            self.notify(&format!("Sleep session: {minutes} min")),
        ])
    }

    /// Never Play This Song and Block Artist, or allowing them again. The
    /// song playing is skipped when it's the one blocked.
    fn menu_block_action(&mut self, song: SongItem, action: Action) -> Task<Message> {
        let (blocks, name) = match &action {
            Action::BlockSong(on) => (*on, song.title.clone()),
            Action::BlockArtist(artist, on) => (*on, artist.name.clone()),
            _ => unreachable!("`menu_action` sends only these here"),
        };
        let changed = self.change_blocked(|list| match action {
            Action::BlockSong(true) => list.block_song(&song),
            Action::BlockArtist(artist, true) => list.block_artist(artist),
            Action::BlockArtist(artist, false) => list.allow_artist(&artist),
            _ => list.allow_song(&song.video_id),
        });
        let is_playing = (self.player.song()).is_some_and(|it| it.video_id == song.video_id);
        let skipped = if blocks && is_playing && self.player.has_next() {
            self.next()
        } else {
            Task::none()
        };
        let notice = if blocks {
            format!("{name} won't play by itself. Allow it again in Settings › Content")
        } else {
            format!("{name} can play again")
        };
        Task::batch([changed, skipped, self.notify(&notice)])
    }

    /// Changes the block list, saves it and takes what it blocks out of Home.
    pub(crate) fn change_blocked(&mut self, change: impl FnOnce(&mut BlockList)) -> Task<Message> {
        let mut list = BlockList::shared().clone();
        change(&mut list);
        BlockList::set_shared(list.clone());
        let save = Task::future(settings::save_in_order(move || {
            if let Some(path) = BlockList::default_path()
                && let Err(error) = list.save(&path)
            {
                log::error!("The block list was not saved: {error}");
            }
        }))
        .discard();
        let load = self.services.home_generation();
        let home = Task::perform(self.services.clone().home_again(), move |feed| {
            Message::Home(home::Msg::Updated(load, feed))
        });
        Task::batch([save, home])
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
