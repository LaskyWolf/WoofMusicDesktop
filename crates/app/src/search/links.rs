//! `App::handle`: search, links, covers and the connection.

use crate::*;

impl App {
    pub(crate) fn handle_search(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Search(msg) => self.search.update(msg, &self.services, &mut self.settings),
            Message::Retry => {
                match self.route().clone() {
                    Route::Home => self.home.feed = Load::Loading,
                    Route::Explore => self.explore = None,
                    route => {
                        if let Some(key) = route.key() {
                            self.details.remove(&key);
                        }
                    }
                }
                match self.route() {
                    Route::Home => load_home(&self.services),
                    _ => self.enter(),
                }
            }
            Message::Wash(url, picture) => {
                self.wash_found(&url, picture);
                Task::none()
            }
            Message::Cover(url, Some(handle)) => {
                self.loading_covers.remove(&url);
                self.missing_covers.remove(&url);
                self.covers.insert(url.clone(), handle);
                self.cover_loaded(url)
            }
            Message::Cover(url, None) => {
                self.loading_covers.remove(&url);
                if !self.covers.contains_key(&url) {
                    self.missing_covers.insert(url);
                }
                Task::none()
            }
            Message::ConnectionChanged => self.connection_changed(),
            Message::PlayQueue(songs, index) => {
                let play = self.play(songs, index);
                // Up Next now starts after the song picked.
                if self.view.whole_queue {
                    play
                } else {
                    Task::batch([play, scroll_queue_to(0)])
                }
            }
            Message::LinkOpenedOutside(links::Opened { link, token }) => {
                Task::batch([links::show(token), self.update(Message::OpenLink(link))])
            }
            _ => unreachable!("`handle` sends only these here"),
        }
    }

    pub(crate) fn handle_open_link(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::OpenLink(link)
                if let Some(text) = trop::utilities::music_link::MusicLink::search_text(&link) =>
            {
                self.update(Message::Search(search::Msg::Linked(text)))
            }
            Message::OpenLink(link) => {
                self.link_request += 1;
                let request = self.link_request;
                Task::batch([
                    self.notify("Opening link…"),
                    Task::perform(self.services.clone().open_link(link), move |result| {
                        Message::LinkOpened(request, result)
                    }),
                ])
            }
            Message::LinkOpened(request, _) if request != self.link_request => Task::none(),
            Message::LinkOpened(_, Ok(services::LinkTarget::Route(route))) => {
                self.update(Message::Navigate(route))
            }
            Message::LinkOpened(_, Ok(services::LinkTarget::Play(songs, index))) => {
                let play = self.play(songs, index);
                self.player.queue.is_radio = true;
                let more = self.extend_if_ending();
                Task::batch([play, more, self.open_now_playing()])
            }
            Message::LinkOpened(_, Err(problem)) => self.notify(&problem),
            _ => unreachable!("`handle` sends only these here"),
        }
    }
}
