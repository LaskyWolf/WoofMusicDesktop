//! `App::handle`: likes, radio and adding to playlists.

use crate::*;

impl App {
    pub(crate) fn handle_liked(&mut self, message: Message) -> Task<Message> {
        match message {
            m @ Message::Liked(..) => self.handle_like_result(m),
            Message::Radio(video_id, result) => self.radio_loaded(video_id, result),
            m @ Message::PlayWithRadio(_) => self.handle_play_with_radio(m),
            Message::RadioAdded(id, Ok((songs, _))) if songs.len() > 1 => {
                self.follow_with_radio(&id, songs);
                self.extend_if_ending()
            }
            Message::RadioAdded(_, result) => {
                if let Err(error) = result {
                    log::warn!("Radio failed: {error}");
                }
                Task::none()
            }
            _ => unreachable!("`handle` sends only these here"),
        }
    }

    /// YouTube took a like, or turned it down: the heart goes back.
    fn handle_like_result(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Liked(song, liked, Ok(())) => self.like_taken(song, liked),
            Message::Liked(song, liked, Err(error)) => {
                log::warn!("Like failed: {error}");
                if liked {
                    self.liked.remove(&song.video_id);
                } else {
                    self.liked.insert(song.video_id.clone());
                }
                self.notify(if liked {
                    "Could not like the song."
                } else {
                    "Could not remove the like."
                })
            }
            _ => unreachable!("`handle_liked` sends only these here"),
        }
    }

    /// Opens Liked Songs fresh, and downloads a newly liked song when set to.
    fn like_taken(&mut self, song: Box<SongItem>, liked: bool) -> Task<Message> {
        // Liked Songs reads the database: open it fresh.
        // The Library's card shows their count.
        let page = Task::batch([self.reload_page(Route::LikedSongs), self.reload_library()]);
        if liked
            && !LocalSong::is_local(&song.video_id)
            && self.liked.contains(&song.video_id)
            && self.settings.prefs.auto_download_on_like
        {
            // Swift `LikeStore`: only once YouTube has taken the like.
            Task::batch([
                page,
                Task::done(Message::Download(downloads::downloads::Msg::Start(song))),
            ])
        } else {
            page
        }
    }

    /// Plays a song, then follows it with its radio.
    fn handle_play_with_radio(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::PlayWithRadio(song) => {
                if !downloads::downloads::is_playable(&song) {
                    return self.play(Arc::new(vec![*song]), 0);
                }
                let id = song.video_id.clone();
                let play = self.update(Message::PlayQueue(Arc::new(vec![*song]), 0));
                let radio = Task::perform(
                    self.services
                        .clone()
                        .radio(id.clone(), RadioOptions::default()),
                    move |result| Message::RadioAdded(id.clone(), result),
                );
                Task::batch([play, radio])
            }
            _ => unreachable!("`handle_liked` sends only these here"),
        }
    }

    pub(crate) fn handle_autoplay_radio(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::AutoplayRadio(video_id, result) => {
                let still_here = self
                    .player
                    .song()
                    .is_some_and(|song| song.video_id == video_id)
                    && self.player.state == PlayState::Stopped;
                let Ok((songs, _)) = result else {
                    return Task::none();
                };
                // A radio starts with the song it is built from, which just ended.
                let songs: Vec<SongItem> = songs
                    .into_iter()
                    .filter(|song| song.video_id != video_id)
                    .collect();
                if !still_here || songs.is_empty() {
                    return Task::none();
                }
                self.player.queue.set(&songs, 0);
                self.player.queue.is_radio = true;
                self.start()
            }
            Message::AddedToPlaylist(id, name, result) => match result {
                Ok(()) => {
                    // Read again when they open. The one on screen keeps its rows meanwhile.
                    let route = self.route().clone();
                    let open = route.key();
                    self.details.retain(|key, _| Some(key) == open.as_ref());
                    let page = if matches!(route, Route::Playlist(_)) {
                        self.reload_page(route)
                    } else {
                        Task::none()
                    };
                    // The Library lists a new playlist and the new song count.
                    Task::batch([
                        page,
                        self.notify(&format!("Added to {name}")),
                        self.reload_library(),
                    ])
                }
                Err(error) => {
                    log::warn!("Add to playlist failed: {error}");
                    if let Some(menu) = &mut self.menu {
                        menu.added.remove(&id);
                    }
                    self.notify(&format!("Could not add to {name}."))
                }
            },
            Message::ClearNotice(id) => {
                if self.notice.as_ref().is_some_and(|(shown, _)| *shown == id) {
                    self.notice = None;
                }
                Task::none()
            }
            _ => unreachable!("`handle` sends only these here"),
        }
    }
}
