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
            Message::MenuPlaylists(list) => {
                let covers: Vec<_> = list
                    .iter()
                    .filter_map(|(playlist, _)| playlist.thumbnail_url.clone())
                    .collect();
                if let Some(menu) = &mut self.menu
                    && matches!(menu.page, song_menu::Page::Playlists(None))
                {
                    menu.page = song_menu::Page::Playlists(Some(list));
                }
                self.fetch_covers(covers)
            }
            Message::Likes(liked) => {
                self.liked = liked;
                Task::none()
            }
            Message::Like(song, liked) => self.like(*song, liked),
            _ => unreachable!("`handle` sends only these here"),
        }
    }
}
