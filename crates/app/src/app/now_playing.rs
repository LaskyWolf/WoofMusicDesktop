//! `App::handle`: seeking, the queue, artwork and lyrics.

use crate::*;

impl App {
    pub(crate) fn handle_explore_path(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ExplorePath(family) => {
                self.explore_family = Some(family);
                self.update(Message::Tab(Route::Explore))
            }
            Message::ChangePicture => {
                // The app cannot change it through an API: Studio does, signed in the browser.
                match integrations::integrations::open_in_browser("https://studio.youtube.com/") {
                    Ok(()) => Task::none(),
                    Err(error) => self.notify(&format!("Couldn't open your browser: {error}")),
                }
            }
            Message::SkipFrame(now) => {
                self.skip.frame(now);
                Task::none()
            }
            Message::SetStreamVolume(volume) => {
                self.stream_volume = Some(volume);
                if let Some(player) = &self.services.player {
                    player.set_stream_volume(f64::from(volume));
                }
                Task::none()
            }
            Message::Seeking(position) => {
                self.player.seeking = Some(position);
                Task::none()
            }
            Message::Seek => {
                let finished = self.finish_transition();
                if let Some(position) = self.player.seeking.take() {
                    if let Some(player) = &self.services.player {
                        player.seek(position);
                    }
                    self.player.position = position;
                }
                finished
            }
            Message::Artwork(video_id, artwork) => {
                // A late answer for a skipped song would hide the current one's cover.
                if self
                    .player
                    .song()
                    .is_some_and(|song| song.video_id == video_id)
                {
                    self.colors.go(artwork.as_ref());
                    if let Some(artwork) = artwork {
                        self.artwork = Some((video_id, artwork));
                    }
                }
                Task::none()
            }
            _ => unreachable!("`handle` sends only these here"),
        }
    }

    pub(crate) fn handle_toggle_now_playing(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ToggleNowPlaying => {
                if self.now_playing {
                    self.close_now_playing()
                } else {
                    self.open_now_playing()
                }
            }
            Message::Comments(message) => {
                let task = self.comments.update(message, &self.services.comments);
                let alert = match self.comments.alert.take() {
                    Some(alert) => self.notify(&alert),
                    None => Task::none(),
                };
                let avatars = self.fetch_covers(self.comments.avatar_urls());
                Task::batch([task, alert, avatars])
            }
            Message::LyricsLoaded(video_id, result) => {
                if let Some((id, lyrics)) = &mut self.lyrics
                    && *id == video_id
                {
                    *lyrics = match result {
                        Ok(lines) => Load::Loaded(lines),
                        Err(error) => Load::Failed(error),
                    };
                }
                Task::none()
            }
            Message::RetryLyrics => self.fetch_lyrics(),
            Message::SeekTo(position) => {
                self.player.seeking = Some(position);
                self.update(Message::Seek)
            }
            Message::QueueScrolled(viewport) => {
                self.queue_list.update(viewport);
                Task::none()
            }
            Message::QueueDrag(index) => {
                self.queue_drag = Some(now_playing::QueueDrag {
                    from: index,
                    to: index,
                });
                Task::none()
            }
            Message::QueueDragMove(y) => {
                let len = self.player.queue.songs.len();
                let first = self.queue_first();
                if let Some(drag) = &mut self.queue_drag {
                    // ponytail: no auto-scroll at the panel's edges; scroll with the wheel while dragging.
                    drag.to = now_playing::QueueDrag::row_at(y, &self.queue_list, first, len);
                }
                Task::none()
            }
            _ => unreachable!("`handle` sends only these here"),
        }
    }

    pub(crate) fn handle_queue_drop(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::QueueDrop => {
                if let Some(drag) = self.queue_drag.take() {
                    self.player.queue.move_song(drag.from, drag.to);
                }
                Task::none()
            }
            _ => unreachable!("`handle` sends only these here"),
        }
    }
}
