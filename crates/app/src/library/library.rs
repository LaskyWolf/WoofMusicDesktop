//! `App::handle`: the library, Home, Explore and detail pages.

use crate::*;

impl App {
    pub(crate) fn handle_account(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Account(result) => {
                if !matches!(self.session, Session::SignedIn(_)) {
                    return Task::none();
                }
                let photo = result
                    .as_ref()
                    .ok()
                    .and_then(|info| info.thumbnail_url.clone());
                let remember = match &result {
                    Ok(info) => Task::perform(
                        self.services.clone().remember_profile(info.clone()),
                        Message::ProfilesChanged,
                    ),
                    Err(_) => Task::none(),
                };
                self.session = Session::SignedIn(Some(result));
                Task::batch([self.fetch_covers(photo), remember])
            }
            Message::LibraryLoaded(result) => {
                let covers = match &result {
                    Ok(library) => self.fetch_covers(library.cover_urls()),
                    Err(_) => Task::none(),
                };
                self.library = Some(loaded(result));
                Task::batch([covers, self.place_shelves()])
            }
            Message::Synced => {
                self.syncing = false;
                // Liked Songs and My Top 100 read the database: open them fresh.
                let pages = [Route::LikedSongs, Route::TopSongs].map(|page| self.reload_page(page));
                Task::batch(pages.into_iter().chain([
                    // Only the data: Library lists it.
                    self.reload_library(),
                    self.load_likes(),
                    downloads::downloads::load(&self.services),
                ]))
            }
            Message::LibraryFilter(filter) => {
                self.library_filter = (self.library_filter != Some(filter)).then_some(filter);
                self.shelves.restart();
                Task::batch([scroll_page_to(0.0), self.place_shelves()])
            }
            Message::Library(msg) => self.update_library(msg),
            m @ Message::HomeLoaded(..) => self.handle_home_loaded(m),
            _ => unreachable!("`handle` sends only these here"),
        }
    }

    /// Home's feed arrived, or failed: stale answers are dropped.
    fn handle_home_loaded(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::HomeLoaded(load, _) if load != self.services.home_generation() => Task::none(),
            Message::HomeLoaded(_, Ok(feed)) => {
                // Dev aid: WOOF_PLAY=1 plays the first Home section with songs
                // (with WOOF_SEARCH, the first songs found instead).
                let autoplay = dev_autoplay(false).then(|| {
                    feed.sections
                        .iter()
                        .map(|section| ui::songs_of(section.items()))
                        .find(|songs| !songs.is_empty())
                });
                let covers = self.show_home(feed);
                match autoplay.flatten() {
                    Some(songs) => Task::batch([covers, self.play(songs, 0)]),
                    None => covers,
                }
            }
            Message::HomeLoaded(_, Err(error)) => {
                // A failed reload keeps the page on screen (the saved one at launch).
                if !matches!(self.home.feed, Load::Loaded(_)) {
                    self.home.feed = Load::Failed(error);
                }
                Task::none()
            }
            _ => unreachable!("`handle_account` sends only these here"),
        }
    }

    pub(crate) fn handle_home(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Home(msg) => self.update_home(msg),
            Message::Releases(msg) => self.update_releases(msg),
            Message::ExploreLoaded(Err(error)) if matches!(self.explore, Some(Load::Loaded(_))) => {
                self.notify(&error)
            }
            Message::ExploreLoaded(result) => {
                let result = result.map(|(sections, shelf)| {
                    self.releases.shelf = shelf;
                    sections
                });
                self.explore = Some(loaded(result));
                let Some(Load::Loaded(sections)) = &self.explore else {
                    return Task::none();
                };
                let mut covers = explore_covers(sections);
                let albums: Vec<_> = self
                    .new_releases()
                    .iter()
                    .flat_map(|section| ui::cover_urls(&section.items, usize::MAX, false))
                    .collect();
                covers.extend(albums.iter().cloned());
                // Dev aid: WOOF_RELEASE=1 plays the first new release.
                let first = self.new_releases().and_then(|shelf| shelf.items.first());
                let play = match first {
                    Some(first) if std::env::var("WOOF_RELEASE").is_ok() => {
                        let id = first.id().to_owned();
                        Task::done(Message::Releases(releases::Msg::Play(id)))
                    }
                    _ => Task::none(),
                };
                Task::batch([self.fetch_covers(covers), self.find_colors(albums), play])
            }
            // A refresh failed: the page stays.
            Message::DetailLoaded(session, ..) if session != self.sessions => Task::none(),
            Message::DetailLoaded(_, key, Err(error))
                if matches!(self.details.get(&key), Some(Load::Loaded(_))) =>
            {
                self.notify(&error)
            }
            Message::DetailLoaded(_, key, result) => {
                let (covers, album) = match &result {
                    Ok(detail) => (
                        self.fetch_covers(detail.cover_urls()),
                        Task::batch([self.album_seen(detail), self.podcast_seen(detail)]),
                    ),
                    Err(_) => (Task::none(), Task::none()),
                };
                // The songs picked may be in other places now.
                if self.route().key().as_ref() == Some(&key) {
                    self.collections.drop_page_picks();
                }
                self.details.insert(key, loaded(result));
                Task::batch([covers, album])
            }
            _ => unreachable!("`handle` sends only these here"),
        }
    }
}
