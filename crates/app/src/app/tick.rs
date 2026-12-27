//! `App::handle`: the clock tick, going back and the settings.

use crate::*;

impl App {
    pub(crate) fn handle_dismiss(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Dismiss => self.dismiss(),
            Message::Previous => {
                self.skip.start(true);
                let previous = self.player.previous_index();
                match previous.filter(|_| self.player.position <= RESTART_AFTER) {
                    Some(index) => {
                        self.player.queue.move_to(index);
                        self.start()
                    }
                    None => {
                        // A seek ends a running mix first, like `Message::Seek`.
                        let finished = self.finish_transition();
                        if let Some(player) = &self.services.player {
                            player.seek(0.0);
                        }
                        self.player.position = 0.0;
                        finished
                    }
                }
            }
            _ => unreachable!("`handle` sends only these here"),
        }
    }

    /// Escape closes the topmost thing open, or goes back a page.
    fn dismiss(&mut self) -> Task<Message> {
        self.dismiss_overlay()
            .or_else(|| self.dismiss_sheet())
            .or_else(|| self.dismiss_page())
            .unwrap_or_else(Task::none)
    }

    /// Closes the welcome, full-screen cover, speed dial, share studio or profile.
    fn dismiss_overlay(&mut self) -> Option<Task<Message>> {
        let message = if self.welcome.as_ref().is_some_and(welcome::Welcome::is_open) {
            Message::Welcome(welcome::Msg::Back)
        } else if self.looks.cover_open() {
            Message::FullscreenCover(false)
        } else if self.speed_dial.is_some_and(|dial| dial.open) {
            Message::SpeedDial(false)
        } else if self.studio.is_some() {
            Message::Studio(share_card::Msg::Back)
        } else if self.profile.is_open() {
            Message::Profile(recap::Msg::Close)
        } else {
            return None;
        };
        Some(self.update(message))
    }

    /// Closes the crop, a popover, the lyrics sheet or a menu.
    fn dismiss_sheet(&mut self) -> Option<Task<Message>> {
        if self.playlist_edit.crop.take().is_some() {
            Some(Task::none())
        } else if self.popovers.open.is_some() {
            Some(self.show_popover(None))
        } else if self.lyrics_extras.close_sheet() {
            Some(Task::none())
        } else if self.menu.is_some() {
            self.menu = None;
            Some(Task::none())
        } else {
            None
        }
    }

    /// Closes Now Playing, board editing or a panel, or goes back a page.
    fn dismiss_page(&mut self) -> Option<Task<Message>> {
        if self.now_playing {
            Some(self.close_now_playing())
        } else if self.board.editing() {
            self.board.stop_editing();
            Some(Task::none())
        } else if self.panels.open.is_some() {
            Some(self.show_panel(None))
        } else if self.stack.len() > 1 {
            // Back to the page this one opened over.
            Some(self.update(Message::Back))
        } else {
            None
        }
    }

    pub(crate) fn handle_tick(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Tick => {
                let was = self.player.state;
                let position = self.player.position;
                self.read_player();
                // Follows the mixer when KDE or another app changes it.
                self.stream_volume = (self.services.player.as_ref())
                    .and_then(|player| player.stream_volume())
                    .map(|it| it as f32);
                integrations::integrations::tick(&self.player, !self.counts_plays());
                let now = Instant::now();
                self.song_end = predicted_end(
                    self.song_end,
                    now,
                    self.player.state == PlayState::Playing,
                    self.player.duration - self.player.position,
                );
                self.plays
                    .set_playing(self.player.state == PlayState::Playing, now);
                let banked = self.plays.tick(now);
                let reported = self.report_plays(&banked, self.plays.elapsed(now), false);
                let saved = Task::batch([self.save_plays(banked), reported]);
                dev_seek_end(&self.services, &self.player);
                self.skip_non_music();
                let episode = self.save_episode();
                let slept = if self.sleep.due(now) {
                    self.fall_asleep()
                } else {
                    Task::none()
                };
                if let Some(share) = self.sleep.volume(now)
                    && let Some(player) = &self.services.player
                {
                    player.set_volume(self.defaults.volume * share);
                }
                let transition = self.tick_transitions();
                // A song that played to its end: on to the next one. A song
                // whose stream failed: retry it (Swift `recoverFromPlaybackFailure`).
                if was == PlayState::Playing
                    && self.player.state == PlayState::Stopped
                    && !self.player.starting
                {
                    let failed = (self.services.player.as_ref()).is_some_and(|p| p.take_failed());
                    let after = if failed {
                        self.recover(position)
                    } else if self.devices.is_arriving() {
                        self.stop_move()
                    } else {
                        let played = self.mark_played();
                        Task::batch([played, self.song_ended()])
                    };
                    Task::batch([saved, transition, episode, after, slept])
                } else {
                    Task::batch([saved, transition, episode, slept])
                }
            }
            Message::Settings(message) => self.settings.update(message, &self.services),
            Message::CrateDig(msg) => self.update_crate_dig(msg),
            Message::Video(msg) => self.update_videos(msg),
            Message::Welcome(msg) => self.update_welcome(msg),
            Message::Sync(message) => self.update_sync(message),
            _ => unreachable!("`handle` sends only these here"),
        }
    }
}
