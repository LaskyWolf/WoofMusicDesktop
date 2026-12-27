//! `App::handle`: a song that loads, play, pause, next and the full-screen cover.

use crate::*;

impl App {
    pub(crate) fn handle_resolved(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Resolved(request, result) => {
                if request != self.player.request {
                    return Task::none();
                }
                self.player.starting = false;
                let video_id = self.player.song().map(|song| song.video_id.clone());
                let mut failed = None;
                let player = self.services.player.clone();
                self.player.error = match (result, player) {
                    (Err(error), player) => {
                        // The previous song would go on playing under the new title.
                        if let Some(player) = player {
                            player.stop();
                        }
                        failed = Some(error.is_network)
                            .filter(|is_network| *is_network || self.player.skips_on_failure);
                        Some(error.message)
                    }
                    (Ok(_), None) => Some("The audio player (libmpv) did not start.".to_owned()),
                    (Ok((url, loudness)), Some(player)) => {
                        self.play_resolved(&player, &url, video_id.as_deref(), loudness)
                    }
                };
                self.read_player();
                if let Some(is_network) = failed {
                    return self.skip_failed(is_network);
                }
                let menu = dev_menu();
                Task::batch([self.dev_download(), menu])
            }
            _ => unreachable!("`handle` sends only these here"),
        }
    }

    /// Plays the song's stream at its speed, from where it should resume:
    /// the player's error, if any.
    fn play_resolved(
        &mut self,
        player: &Arc<trop::player::player_controller::PlayerController>,
        url: &str,
        video_id: Option<&str>,
        loudness: Option<f64>,
    ) -> Option<String> {
        self.set_next_speed();
        let mut resume_at = self.player.resume_at;
        // The same song's video or audio goes on from its place; a guest
        // follows the room.
        let fades = self.settings.prefs.fade_on_switch
            && !std::mem::take(&mut self.player.cuts)
            && !self.player.keeps_time
            && !self.together.is_guest();
        if std::mem::take(&mut self.player.keeps_time) {
            let length = self.player.song().map_or(0.0, |s| s.duration as f64);
            let time = player.active_deck().position().or(resume_at);
            resume_at = time.filter(|time| *time < length);
        }
        let error = player
            .play(url, video_id, resume_at, loudness, fades)
            .err()
            .map(|error| error.to_string());
        // A Listen Together guest waits for the room to say play.
        let holds = video_id.is_some_and(|id| self.together.holds(id));
        if std::mem::take(&mut self.player.starts_paused) || holds {
            player.set_paused(true);
        }
        error
    }

    /// The current song's speed and pitch, for when it loads.
    pub(crate) fn set_next_speed(&mut self) {
        if let Some(song) = self.player.queue.song()
            && let Some(player) = &self.services.player
        {
            let show = is_episode(song)
                .then(|| self.services.episode_shows().remove(&song.video_id))
                .flatten();
            let rate = self.speed.select(&song.video_id, show);
            player.set_next_speed(rate, self.speed.pitch_factor());
        }
    }

    pub(crate) fn handle_toggle_play(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::TogglePlay => {
                // A queue restored at launch has nothing loaded yet.
                if self.player.state == PlayState::Stopped
                    && self.player.song().is_some()
                    && !self.player.starting
                {
                    return self.start();
                }
                // A pause cuts a running crossfade short.
                let finished = self.finish_transition();
                if let Some(player) = &self.services.player {
                    player.toggle_play_pause();
                }
                self.player.starts_paused = false;
                self.read_player();
                finished
            }
            Message::Next => {
                self.skip.start(false);
                self.next()
            }
            // F or F11 opens it, with the video when one plays; a click, Escape
            // or the key again close it. It covers the whole screen while it's open.
            Message::FullscreenCover(open) => {
                // The cover zooms first, then `LooksFrame` makes the window
                // full screen; closing leaves full screen, then zooms back.
                let now = Instant::now();
                if open && !self.looks.cover_open() {
                    if self.player_covers() {
                        self.looks.open_cover(now);
                    }
                    return Task::none();
                }
                if self.looks.close_cover(now) {
                    return window::latest()
                        .and_then(|id| window::set_mode(id, window::Mode::Windowed));
                }
                Task::none()
            }
            Message::LooksFrame(now) => {
                glide::start_frame(now);
                self.touch.tick(now);
                self.looks.settle(now);
                let full = if self.looks.cover_landed(now) {
                    window::latest().and_then(|id| window::set_mode(id, window::Mode::Fullscreen))
                } else {
                    Task::none()
                };
                Task::batch([full, self.board_frame(now), self.library_frame()])
            }
            Message::ExploreFamily(family) => {
                self.explore_family = family;
                Task::none()
            }
            _ => unreachable!("`handle` sends only these here"),
        }
    }
}
