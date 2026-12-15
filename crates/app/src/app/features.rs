//! `App::handle`: profiles, Listen Together, feeds, lyrics and transitions.

use crate::*;

impl App {
    pub(crate) fn handle_profile(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Profile(message) => {
                let cx = self.profile_cx();
                let synced = match message {
                    recap::Msg::Open(_) => self.sync_plays(),
                    _ => Task::none(),
                };
                // The Recap's music plays instead of the song; Close resumes it.
                let music = match message {
                    recap::Msg::Open(_) if self.player.state == PlayState::Playing => {
                        self.profile.paused_music = true;
                        self.update(Message::TogglePlay)
                    }
                    recap::Msg::Close if std::mem::take(&mut self.profile.paused_music) => {
                        self.update(Message::TogglePlay)
                    }
                    _ => Task::none(),
                };
                Task::batch([music, self.profile.update(message, &cx), synced])
            }
            Message::OpenStudio(content, from_lyrics) => {
                self.studio = Some(share_card::Studio::new(content, from_lyrics));
                // Only the badges the account has earned give their stickers.
                let db = self.services.db.clone();
                let time_bent = self.settings.prefs.time_bender;
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            trop::recap::recap_service::lifetime_badges(
                                &db,
                                time_bent,
                                &jiff::tz::TimeZone::system(),
                            )
                        })
                        .await
                        .unwrap_or_default()
                    },
                    |badges| {
                        let earned = badges.iter().filter(|b| b.is_unlocked).map(|b| b.kind);
                        Message::Studio(share_card::Msg::Earned(earned.collect()))
                    },
                )
            }
            Message::Studio(message) => match (message, &mut self.studio) {
                // Back shows the lyric picker again; Done closes it too.
                (share_card::Msg::Back, _) => {
                    self.studio = None;
                    Task::none()
                }
                (share_card::Msg::Done, studio) => {
                    let close = studio.take().is_some_and(|s| s.from_lyrics);
                    if close {
                        self.update(Message::Lyrics(lyrics::Message::CloseComposer))
                    } else {
                        Task::none()
                    }
                }
                (message, Some(studio)) => studio.update(message),
                (_, None) => Task::none(),
            },
            Message::Together(message) => self.update_together(message),
            Message::FetchCovers(urls) => self.fetch_covers(urls),
            _ => unreachable!("`handle` sends only these here"),
        }
    }

    pub(crate) fn handle_feeds(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Feeds(message) => {
                // The selection counts rows of the filtered list, so a changed list drops it.
                if matches!(
                    message,
                    feeds::Msg::Query(_)
                        | feeds::Msg::LocalLoaded(Ok(_))
                        | feeds::Msg::RemoteLoaded(_, Ok(_))
                ) {
                    self.collections.drop_history_picks();
                }
                let task = self.feeds.update(message, &self.services);
                self.watch_heard();
                let covers = self.fetch_covers(self.feeds.cover_urls());
                Task::batch([task, covers])
            }
            Message::Lyrics(message) => {
                let lyrics = match &self.lyrics {
                    Some((id, Load::Loaded(lyrics)))
                        if self.player.song().is_some_and(|song| song.video_id == *id) =>
                    {
                        Some(&**lyrics)
                    }
                    _ => None,
                };
                let song = self
                    .player
                    .song()
                    .cloned()
                    .map(|song| self.lyrics_song(song));
                let lag = self.lyrics_lag();
                let cx = lyrics::Context {
                    services: &self.services,
                    song: song.as_ref(),
                    lyrics,
                    artwork: self
                        .artwork
                        .as_ref()
                        .filter(|(id, _)| self.player.song().is_some_and(|s| s.video_id == *id))
                        .map(|(_, artwork)| artwork),
                    time: self.player.position - lag,
                    prefs: &self.settings.prefs,
                };
                self.lyrics_extras.update(message, cx)
            }
            _ => unreachable!("`handle` sends only these here"),
        }
    }

    pub(crate) fn handle_transitions(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Transitions(settings) => {
                self.sync.transitions = settings.clone();
                if let Some(transitions) = &mut self.transitions {
                    transitions.settings = settings.clone();
                }
                let Some(path) = TransitionSettings::default_path() else {
                    return Task::none();
                };
                Task::future(settings::save_in_order(move || {
                    if let Err(error) = settings.save(&path) {
                        eprintln!("Playback settings were not saved: {error}");
                    }
                }))
                .discard()
            }
            Message::Snapshot(shot) => {
                let path = std::env::var("WOOF_SNAPSHOT").expect("set when the snapshot runs");
                if let Err(error) = save_png(&path, &shot) {
                    eprintln!("WOOF snapshot failed: {error}");
                }
                window::latest().and_then(window::close)
            }
            _ => unreachable!("`handle` sends only these here"),
        }
    }
}
