//! `App::handle`: accounts, profiles and the start of a session.

use crate::*;

impl App {
    pub(crate) fn handle_add_account(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::AddAccount => {
                if self.changing_account() {
                    return Task::none();
                }
                self.switching = true;
                Task::perform(self.services.clone().add_account(), Message::AccountAdded)
            }
            Message::AccountAdded(result) => {
                self.switching = false;
                match result {
                    Ok(true) => restart(),
                    Ok(false) => Task::batch([
                        self.update(Message::SessionReady(true)),
                        self.update(Message::ProfilesChanged(false)),
                    ]),
                    Err(problem) => self.notify(&problem),
                }
            }
            Message::SwitchProfile(id) => {
                if self.changing_account() {
                    return self.notify("Accounts can't change while songs are downloading.");
                }
                self.switching = true;
                Task::perform(
                    self.services.clone().switch_profile(id),
                    Message::ProfileSwitched,
                )
            }
            Message::ProfileSwitched(result) => {
                self.switching = false;
                match result {
                    Ok(()) => restart(),
                    Err(problem) => self.notify(&problem),
                }
            }
            Message::SignInDone(Ok(true)) => restart(),
            Message::SignInDone(Ok(false)) => Task::batch([
                self.update(Message::SessionReady(true)),
                self.update(Message::ProfilesChanged(false)),
            ]),
            Message::SignInDone(Err(problem)) => {
                if matches!(self.session, Session::SigningIn) {
                    self.session = Session::Guest;
                    self.sign_in_error = Some(problem);
                }
                Task::none()
            }
            _ => unreachable!("`handle` sends only these here"),
        }
    }

    pub(crate) fn handle_session_ready(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::SessionReady(signed_in) => {
                let account = if signed_in {
                    self.session = Session::SignedIn(None);
                    self.cookie_header.clear();
                    Task::perform(self.services.clone().account(), Message::Account)
                } else {
                    Task::none()
                };
                // Home and private playlists differ per account: load them again.
                self.home.feed = Load::Loading;
                self.sessions += 1;
                self.details.clear();
                self.library = None;
                self.feeds.reset();
                let heard = self.feeds.read_local(&self.services);
                let sync = if signed_in {
                    Task::batch([
                        self.sync(false),
                        Task::perform(self.services.clone().load_library(), Message::LibraryLoaded),
                    ])
                } else {
                    // A guest has liked songs, plays and downloads too.
                    Task::perform(self.services.clone().load_library(), Message::LibraryLoaded)
                };
                // Loaded at start, so the bell can show new releases (Swift `ActivityNotifier`).
                // Dev aid: WOOF_SIGNED_IN loads those of the saved artists.
                let activity = if signed_in || std::env::var("WOOF_SIGNED_IN").is_ok() {
                    self.feeds.refresh_activity(&self.services)
                } else {
                    Task::none()
                };
                Task::batch([
                    load_home(&self.services),
                    // The Downloads page offers uploads to an account.
                    self.update_download(downloads::downloads::Msg::Tick),
                    // Ready before its tab opens.
                    self.load_explore(),
                    self.enter(),
                    account,
                    sync,
                    self.load_likes(),
                    activity,
                    heard,
                ])
            }
            Message::Download(message) => self.update_download(message),
            Message::PlaylistEdit(message) => self.update_playlist_edit(message),
            Message::Pages(message) => self.update_collections(message),
            _ => unreachable!("`handle` sends only these here"),
        }
    }
}
