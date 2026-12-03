//! `App::handle`: pages, going back and signing in or out.

use crate::*;

impl App {
    pub(crate) fn handle_navigate(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Navigate(route) => {
                // A link in the player or a panel opens over the page below.
                let closed = Task::batch([
                    self.close_now_playing(),
                    self.show_panel(None),
                    self.show_popover(None),
                ]);
                if *self.route() == route {
                    return closed;
                }
                self.stack.push(Entry { route, offset: 0.0 });
                Task::batch([self.enter(), scroll_page_to(0.0)])
            }
            // A slow lookup doesn't pull the user off a page they opened meanwhile.
            Message::ArtistFound(from, id) if *self.route() == from => {
                self.update(Message::Navigate(Route::Artist(id)))
            }
            Message::ArtistFound(..) => Task::none(),
            Message::OpenArtist(artist) => match artist.id {
                Some(id) => self.update(Message::Navigate(Route::Artist(id))),
                None => {
                    let from = self.route().clone();
                    Task::perform(
                        self.services.clone().artist_id_by_name(artist.name),
                        move |id| id.map_or(Message::Noop, |id| Message::ArtistFound(from, id)),
                    )
                }
            },
            Message::Tab(route) => {
                // The platter sets off from wherever it is, mid-slide too.
                // Its pages go with it, unless another page covers the old one.
                let from = dock::tab_index(&self.stack[0].route);
                if let Some(to) = dock::tab_index(&route) {
                    self.tab_pop = Some((to, Instant::now()));
                    if from.is_some() {
                        self.tabs.go(to as f32, dock::TAB_TIME);
                    } else {
                        self.tabs = Glide::at(to as f32);
                    }
                }
                self.pages_slide = self.stack.len() == 1;
                self.shelves.restart();
                let _ = self.close_now_playing();
                let _ = self.show_panel(None);
                let _ = self.show_popover(None);
                self.stack = vec![Entry { route, offset: 0.0 }];
                Task::batch([self.enter(), scroll_page_to(0.0)])
            }
            _ => unreachable!("`handle` sends only these here"),
        }
    }

    pub(crate) fn handle_back(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Back => {
                if self.now_playing {
                    return self.close_now_playing();
                }
                let closed = Task::batch([self.show_panel(None), self.show_popover(None)]);
                if self.stack.len() < 2 {
                    return closed;
                }
                self.stack.pop();
                let offset = self.stack.last().map_or(0.0, |entry| entry.offset);
                Task::batch([self.enter(), scroll_page_to(offset)])
            }
            Message::PageScrolled(offset) => {
                self.page_moved(offset);
                Task::none()
            }
            // scroll_to moves the page without its on_scroll: report it too.
            Message::ScrollPage(offset) => Task::batch([
                scroll_page_to(offset),
                Task::done(Message::PageScrolled(offset)),
            ]),
            m @ (Message::SignIn
            | Message::CookieInput(_)
            | Message::ImportCookies
            | Message::SignOut
            | Message::SignedOut(_)) => self.handle_sign_in(m),
            _ => unreachable!("`handle` sends only these here"),
        }
    }

    /// Signing in with Google or pasted cookies, and signing out.
    fn handle_sign_in(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::SignIn => {
                self.session = Session::SigningIn;
                self.sign_in_error = None;
                Task::perform(self.services.clone().sign_in(), Message::SignInDone)
            }
            Message::CookieInput(header) => {
                self.cookie_header = header;
                Task::none()
            }
            Message::ImportCookies => {
                if self.cookie_header.trim().is_empty()
                    || matches!(self.session, Session::SigningIn)
                {
                    return Task::none();
                }
                self.session = Session::SigningIn;
                self.sign_in_error = None;
                Task::perform(
                    self.services
                        .clone()
                        .import_cookies(self.cookie_header.clone()),
                    Message::SignInDone,
                )
            }
            Message::SignOut => {
                self.profile.asks_sign_out = false;
                if self.profiles.profiles.len() > 1 && self.changing_account() {
                    return self.notify("Accounts can't change while songs are downloading.");
                }
                self.session = Session::Guest;
                Task::perform(self.services.clone().sign_out_profile(), Message::SignedOut)
            }
            Message::SignedOut(true) => restart(),
            Message::SignedOut(false) => {
                self.profiles = Registry::load();
                self.update(Message::SessionReady(false))
            }
            _ => unreachable!("`handle_back` sends only these here"),
        }
    }

    pub(crate) fn handle_notify(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Notify(text) => self.notify(&text),
            Message::ProfilesChanged(true) => restart(),
            Message::ProfilesChanged(false) => {
                self.profiles = Registry::load();
                let covers = self.fetch_covers(
                    self.profiles
                        .profiles
                        .iter()
                        .filter_map(|p| p.thumbnail_url.clone())
                        .collect::<Vec<_>>(),
                );
                // The account is known now.
                Task::batch([covers, self.sync_plays()])
            }
            _ => unreachable!("`handle` sends only these here"),
        }
    }
}
