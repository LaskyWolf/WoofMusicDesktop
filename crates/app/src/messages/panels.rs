//! `App::handle`: playback options and the panels.

use crate::*;

impl App {
    pub(crate) fn handle_shuffle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Shuffle => {
                if self.player.queue.is_shuffle_on {
                    self.player.queue.unshuffle();
                } else {
                    self.player.queue.shuffle();
                }
                Task::none()
            }
            Message::Refresh => self.refresh(),
            // Swift `TropApp`, when it's opened again: new releases, at most hourly.
            Message::Focused => {
                let checked = self.check_connection();
                if matches!(self.session, Session::SignedIn(_)) {
                    Task::batch([checked, self.feeds.enter_activity(&self.services)])
                } else {
                    checked
                }
            }
            Message::SongOrder(order) => {
                self.services.set_song_order(order);
                let route = self.route().clone();
                self.reload_page(route)
            }
            m @ (Message::Volume(_)
            | Message::Repeat
            | Message::Equalizer(_)
            | Message::SkipNonMusic(_)) => self.handle_player_defaults(m),
            Message::Segments(video_id, segments) => {
                self.sponsor.found(&video_id, segments);
                Task::none()
            }
            // Measured just before the last change.
            Message::Measured { zoom, .. } if zoom != self.zoom => self.measure(),
            Message::Measured {
                size,
                maximized,
                zoom,
            } => {
                let full = size * zoom;
                self.maximized = maximized;
                self.zoom = zoom_for(full, maximized);
                self.window = full / self.zoom;
                backdrop::shape(full, maximized);
                Task::none()
            }
            _ => unreachable!("`handle` sends only these here"),
        }
    }

    /// Volume, repeat, the equalizer and skipping non-music: saved defaults.
    fn handle_player_defaults(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Volume(volume) => {
                if let Some(player) = &self.services.player {
                    player.set_volume(volume);
                }
                self.save_defaults()
            }
            Message::Repeat => {
                self.player.queue.is_repeat_on = !self.player.queue.is_repeat_on;
                self.save_defaults()
            }
            Message::Equalizer(msg) => {
                if !equalizer::update(&mut self.defaults, msg) {
                    return Task::none();
                }
                if let Some(player) = &self.services.player {
                    player.set_equalizer(self.defaults.equalizer());
                }
                self.save_defaults()
            }
            Message::SkipNonMusic(on) => {
                self.defaults.skip_non_music = on;
                self.save_defaults()
            }
            _ => unreachable!("`handle_shuffle` sends only these here"),
        }
    }

    pub(crate) fn handle_open_mood(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::OpenMood(mood) => {
                if matches!(self.route(), Route::Mood(_)) && self.stack.len() > 1 {
                    self.stack.pop();
                }
                self.update(Message::Navigate(Route::Mood(mood)))
            }
            Message::ShowPanel(panel) => self.show_panel(panel),
            Message::GlassPress(at) => {
                self.dock_press(at);
                Task::none()
            }
            Message::ShowCard(card) => {
                // The open one folds away again; the full player shows both cards.
                let open = self.now_playing || self.view.card != card || !self.view.top_open();
                self.view.card = card;
                if !self.now_playing {
                    self.view.open_top(open);
                }
                Task::none()
            }
            Message::ShowQueue => {
                self.view.open_top(false);
                Task::none()
            }
            Message::WholeQueue => {
                self.view.whole_queue = !self.view.whole_queue;
                // The whole queue opens on the playing song, a few rows down.
                let above = if self.view.whole_queue {
                    self.player.queue.index.saturating_sub(2)
                } else {
                    0
                };
                scroll_queue_to(above)
            }
            Message::Board(msg) => self.update_board(msg),
            Message::SearchFor(query) => Task::batch([
                self.show_panel(Some(Panel::Search)),
                self.update(Message::Search(search::Msg::Input(query))),
            ]),
            Message::FocusSearch => {
                let closed = self.close_now_playing();
                let open = self.show_panel(Some(Panel::Search));
                Task::batch([closed, open, focus(search::INPUT)])
            }
            _ => unreachable!("`handle` sends only these here"),
        }
    }
}
