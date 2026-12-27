//! `App::handle`: the window, the title bar and the song menus.

use crate::*;

impl App {
    pub(crate) fn handle_popover(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Popover(popover) => self.show_popover(popover),
            Message::TitleBar(title_bar::Message::Close) => {
                window::latest().and_then(|id| Task::done(Message::CloseWindow(id)))
            }
            Message::TitleBar(message) => title_bar::update(message),
            Message::CloseWindow(id) => self.close_window(id),
            Message::Devices(message) => self.update_devices(message),
            Message::SystemTheme(mode) => {
                theme::set_system(mode);
                Task::none()
            }
            Message::Resized(size) => {
                self.looks.window_resized(Instant::now(), self.window);
                self.window = size;
                self.measure()
            }
            Message::RightClickAt(at) => {
                self.right_click = at;
                Task::none()
            }
            Message::PressAt(at) => {
                self.press = at;
                self.press_board(at)
            }
            Message::SongMenu(song, row) => {
                let mut menu = song_menu::Menu::new(*song, self.right_click);
                if let Some((songs, index)) = row {
                    if Arc::ptr_eq(&songs, &self.player.queue.songs) {
                        menu.queue_index = Some(index);
                    } else {
                        menu.row = self.page_row(&songs, index);
                    }
                }
                self.menu = Some(menu);
                Task::none()
            }
            Message::SpeedDial(open) => {
                self.speed_dial = Some(speed_dial::Dial::new(open));
                Task::none()
            }
            Message::SetSpeed(rate) => {
                // A mix sets the speed itself: end it first, like a seek (Swift `setSpeed`).
                let finished = self.finish_transition();
                if let Some(rate) = self.speed.set(rate)
                    && let Some(player) = &self.services.player
                {
                    player.set_speed(rate);
                }
                Task::batch([finished, self.note_time_bent(), self.save_defaults()])
            }
            Message::SetPitch(semitones) => {
                let finished = self.finish_transition();
                if self.speed.set_pitch(semitones)
                    && let Some(player) = &self.services.player
                {
                    player.set_pitch(self.speed.pitch_factor());
                }
                finished
            }
            _ => unreachable!("`handle` sends only these here"),
        }
    }

    pub(crate) fn handle_more_menu(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::MoreMenu => {
                if let Some(song) = self.player.song() {
                    self.menu = Some(song_menu::Menu::new(song.clone(), self.more_at()));
                }
                Task::none()
            }
            Message::CloseMenu => {
                self.menu = None;
                Task::none()
            }
            Message::MenuAction(action) => self.menu_action(action),
            Message::Noop => Task::none(),
            Message::MenuDetails(id, details) => {
                if let Some(menu) = &mut self.menu
                    && menu.song.video_id == id
                    && matches!(menu.page, song_menu::Page::Details(None))
                {
                    menu.page = song_menu::Page::Details(Some(details));
                }
                Task::none()
            }
            Message::MenuPlaylists(choices) => {
                let covers: Vec<_> = (choices.playlists)
                    .iter()
                    .filter_map(|(playlist, _)| playlist.thumbnail_url.clone())
                    .collect();
                if let Some(menu) = &mut self.menu
                    && matches!(menu.page, song_menu::Page::Playlists(None))
                {
                    menu.page = song_menu::Page::Playlists(Some(choices.playlists));
                    menu.having.extend(choices.having);
                    let song = menu.song.video_id.clone();
                    let check = self.check_playlists(song, choices.unknown);
                    return Task::batch([check, self.fetch_covers(covers)]);
                }
                Task::none()
            }
            Message::MenuPlaylistChecked(song, mut playlists, has) => {
                let playlist = playlists.remove(0);
                // The user didn't add or remove it meanwhile.
                if let Some(menu) = &mut self.menu
                    && has
                    && menu.song.video_id == song
                    && !menu.changing.contains(&playlist)
                {
                    menu.having.insert(playlist);
                }
                self.check_playlists(song, playlists)
            }
            Message::Likes(liked) => {
                self.liked = liked;
                Task::none()
            }
            Message::Like(song, liked) => self.like(*song, liked),
            Message::SleepSongs(minutes, request, result) => {
                self.start_sleep(minutes, request, result)
            }
            Message::Allow(blocked) => self.change_blocked(|list| match blocked {
                Blocked::Song(id) => list.allow_song(&id),
                Blocked::Artist(artist) => list.allow_artist(&artist),
            }),
            _ => unreachable!("`handle` sends only these here"),
        }
    }

    /// Looks the song up in playlists never opened here, one at a time, while
    /// the menu shows them.
    fn check_playlists(&self, song: String, playlists: Vec<String>) -> Task<Message> {
        let is_shown = self.menu.as_ref().is_some_and(|menu| {
            menu.song.video_id == song && matches!(menu.page, song_menu::Page::Playlists(_))
        });
        let Some(next) = playlists.first().filter(|_| is_shown) else {
            return Task::none();
        };
        let has = (self.services.clone()).is_in_playlist(next.clone(), song.clone());
        Task::perform(has, move |has| {
            Message::MenuPlaylistChecked(song, playlists, has)
        })
    }
}
