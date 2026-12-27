//! Search (Swift `SearchView`, `SearchResultsView` and `SearchViewModel`), in
//! a panel over the dock, which holds its field: recent searches, suggestions
//! and artists that follow what's typed, filter chips, sorting, the artist hero, Library matches and
//! the incognito switch.
//! Recent searches, the sort and incognito are settings, saved through
//! `settings::Message::Change`.

mod links;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crate::design::focus::button;
use iced::font::Weight;
use iced::widget::{Space, column, container, pick_list, row, stack, text};
use iced::{Alignment, Background, Border, Element, Length, Padding, Point, Rectangle, Size, Task};
use trop::detail::detail_models::ArtistDetailInfo;
use trop::network::models::yt_item::{ArtistItem, SongItem, YTItem};
use trop::search::search_parser::SearchSection;
use trop::search::search_service::Suggestions;
use trop::search::search_view_model::{self as model, Hero, SearchSort};
use trop::settings::settings_store::SettingsStore;

use crate::frame::at;
use crate::services::Services;
use crate::tiles::{self, GAP};
use crate::ui::{self, Covers};
use crate::{App, Detail, Load, Message, Route, settings, theme, woof_look};

pub const INPUT: &str = "search";

/// What a search found.
#[derive(Debug, Clone)]
pub struct Results {
    pub sections: Vec<SearchSection>,
    pub hero: Option<Hero>,
    /// The library's matches, for the Library chip.
    pub library: Vec<SearchSection>,
}

impl Results {
    fn cover_urls(&self) -> Vec<String> {
        let hero = self
            .hero
            .iter()
            .filter_map(|h| h.artist.thumbnail_url.clone());
        let items = self.sections.iter().chain(&self.library).flat_map(|s| {
            let are_videos = YTItem::are_all_videos(&s.items);
            ui::cover_urls(&s.items, usize::MAX, are_videos)
        });
        hero.chain(items).collect()
    }
}

/// The chip that is on.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Filter {
    #[default]
    All,
    Library,
    Section(String),
}

#[derive(Default)]
pub struct State {
    /// The field's text.
    pub query: String,
    /// The query the results belong to.
    submitted: String,
    /// `None`: recent searches or suggestions.
    results: Option<Load<Results>>,
    /// More videos are on their way. With nothing else found, it still loads.
    awaits_videos: bool,
    filter: Filter,
    /// Completions for the text being typed. The last ones stay until the
    /// next arrive, so the list doesn't flash at each letter.
    suggestions: Vec<String>,
    /// The artists that match it, the best first.
    artists: Vec<ArtistItem>,
    /// The artist on show, last, over those it was opened from. The first one
    /// is in `artists`, or one of the user's.
    trail: Vec<Shown>,
    /// Counts keystrokes: a `Suggest` with an older count was typed over.
    typed: u64,
    /// Latest play per song, for Recently Played.
    recency: HashMap<String, SystemTime>,
    /// The results in display order, sorted.
    shown: Vec<SearchSection>,
    /// What the typed text finds, before Enter: the panel's Preview.
    preview: Option<(String, Results)>,
    /// The search came from a link: its results open on Albums.
    albums_first: bool,
}

struct Shown {
    artist: ArtistItem,
    page: Load<Arc<Detail>>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Input(String),
    Submit,
    /// A recent search or a suggestion was clicked.
    Pick(String),
    /// A `woofmusic://search` link: searches and shows its albums.
    Linked(String),
    /// Typing paused after keystroke `n`.
    Suggest(u64),
    Suggestions(String, Suggestions),
    /// An artist was clicked: shows them in the panel.
    Show(ArtistItem),
    /// An artist's page, or why it didn't load.
    Artist(String, Result<Arc<Detail>, String>),
    /// Back to the artist before.
    Back,
    Loaded(String, Result<Results, String>),
    /// What the typed text finds, for the Preview.
    Preview(String, Result<Results, String>),
    /// Searches again for the results that failed.
    Retry,
    /// More videos for the query.
    Videos(String, Vec<SearchSection>),
    Filter(Filter),
    /// A section title: drills into that section, or back out.
    Section(String),
    Sort(SearchSort),
    Recency(HashMap<String, SystemTime>),
    Delete(String),
    Clear,
    Incognito,
}

fn wrap(msg: Msg) -> Message {
    Message::Search(msg)
}

/// Saves the settings with one change, at once: a change sent as a message
/// could be overwritten by another sent from the same old settings.
fn change(
    settings: &mut settings::State,
    services: &Arc<Services>,
    edit: impl FnOnce(&mut SettingsStore),
) -> Task<Message> {
    let mut prefs = settings.prefs.clone();
    edit(&mut prefs);
    settings.change(prefs, services)
}

impl State {
    pub fn update(
        &mut self,
        msg: Msg,
        services: &Arc<Services>,
        settings: &mut settings::State,
    ) -> Task<Message> {
        match msg {
            msg @ (Msg::Input(..) | Msg::Suggest(..) | Msg::Preview(..) | Msg::Suggestions(..)) => {
                self.update_input(msg, services, settings)
            }
            msg @ (Msg::Show(..)
            | Msg::Artist(..)
            | Msg::Back
            | Msg::Pick(..)
            | Msg::Linked(..)
            | Msg::Retry
            | Msg::Submit) => self.update_show(msg, services, settings),
            msg @ (Msg::Loaded(..) | Msg::Videos(..)) => {
                self.update_loaded(msg, services, settings)
            }
            msg @ (Msg::Filter(..)
            | Msg::Section(..)
            | Msg::Sort(..)
            | Msg::Recency(..)
            | Msg::Delete(..)
            | Msg::Clear
            | Msg::Incognito) => self.update_filter(msg, services, settings),
        }
    }

    fn update_input(
        &mut self,
        msg: Msg,
        services: &Arc<Services>,
        settings: &mut settings::State,
    ) -> Task<Message> {
        let prefs = &settings.prefs;
        match msg {
            Msg::Input(query) => {
                self.query = query;
                self.typed += 1;
                // New words show their Preview, over the artist on show.
                self.trail.clear();
                // Each suggestion request would send YouTube the words as they are typed.
                if self.query.trim().is_empty() || prefs.is_incognito {
                    self.clear_suggestions();
                    return Task::none();
                }
                let typed = self.typed;
                Task::perform(tokio::time::sleep(Duration::from_millis(250)), move |_| {
                    wrap(Msg::Suggest(typed))
                })
            }
            Msg::Suggest(typed) => {
                // Incognito may have been switched on while the pause ran.
                if typed != self.typed || prefs.is_incognito {
                    return Task::none();
                }
                let query = self.query.trim().to_owned();
                let previewed = query.clone();
                Task::batch([
                    Task::perform(services.clone().suggestions(query.clone()), move |found| {
                        wrap(Msg::Suggestions(query.clone(), found))
                    }),
                    Task::perform(services.clone().search(previewed.clone()), move |found| {
                        wrap(Msg::Preview(previewed.clone(), found))
                    }),
                ])
            }
            Msg::Preview(query, found) => {
                let Ok(found) = found else {
                    return Task::none();
                };
                if query != self.query.trim() || prefs.is_incognito {
                    return Task::none();
                }
                let covers = found.cover_urls();
                self.preview = Some((query, found));
                Task::done(Message::FetchCovers(covers))
            }
            Msg::Suggestions(query, found) => {
                if query != self.query.trim() || prefs.is_incognito {
                    return Task::none();
                }
                self.suggestions = found.queries;
                self.artists = found.artists;
                Task::none()
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }

    fn update_show(
        &mut self,
        msg: Msg,
        services: &Arc<Services>,
        settings: &mut settings::State,
    ) -> Task<Message> {
        match msg {
            Msg::Show(artist) => {
                // Another match takes the place of the one on show.
                if (self.artists.iter()).any(|it| it.browse_id == artist.browse_id) {
                    self.trail.clear();
                }
                self.show(artist, services)
            }
            Msg::Artist(id, result) => {
                let mut covers = Vec::new();
                for shown in &mut self.trail {
                    if shown.artist.browse_id == id && matches!(shown.page, Load::Loading) {
                        shown.page = crate::loaded(result.clone());
                        if let Load::Loaded(page) = &shown.page {
                            covers = page.cover_urls();
                        }
                    }
                }
                Task::done(Message::FetchCovers(covers))
            }
            Msg::Back => {
                self.trail.pop();
                Task::none()
            }
            Msg::Pick(query) => {
                self.query = query;
                self.submit(services, settings)
            }
            Msg::Linked(query) => {
                self.query = query;
                let task = self.submit(services, settings);
                self.albums_first = true;
                task
            }
            Msg::Retry => {
                self.query = self.submitted.clone();
                self.submit(services, settings)
            }
            Msg::Submit => {
                // Enter again, with its results on screen: the best one.
                if self.query.trim() == self.submitted
                    && let Some(top) = self.top().and_then(|top| top.message())
                {
                    return Task::done(top);
                }
                self.submit(services, settings)
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }

    fn update_loaded(
        &mut self,
        msg: Msg,
        services: &Arc<Services>,
        settings: &mut settings::State,
    ) -> Task<Message> {
        let prefs = &settings.prefs;
        match msg {
            Msg::Loaded(query, result) => {
                if query != self.submitted {
                    return Task::none();
                }
                let mut tasks = Vec::new();
                self.awaits_videos = result.is_ok();
                if let Ok(results) = &result {
                    let find = services.clone().search_videos(query.clone());
                    let videos = query.clone();
                    tasks.push(Task::perform(find, move |found| {
                        wrap(Msg::Videos(videos.clone(), found))
                    }));
                    tasks.push(Task::done(Message::FetchCovers(results.cover_urls())));
                    // Dev aid: WOOF_PLAY=1 with WOOF_SEARCH plays the first songs found.
                    if crate::dev_autoplay(true)
                        && std::env::var("WOOF_SEARCH").is_ok_and(|q| q == query)
                        && let Some(songs) = results
                            .sections
                            .iter()
                            .map(|s| ui::songs_of(&s.items))
                            .find(|songs| !songs.is_empty())
                    {
                        let play = Task::done(Message::PlayQueue(songs, 0));
                        tasks.push(match std::env::var("WOOF_NOW_PLAYING") {
                            Ok(_) => play.chain(Task::done(Message::ToggleNowPlaying)),
                            Err(_) => play,
                        });
                    }
                }
                self.results = Some(crate::loaded(result));
                self.sort(prefs.search_sort);
                // A soundtrack is an album: a linked search opens on them.
                if std::mem::take(&mut self.albums_first)
                    && let Some(Load::Loaded(results)) = &self.results
                    && results.sections.iter().any(|s| s.title == "Albums")
                {
                    self.filter = Filter::Section("Albums".to_owned());
                }
                Task::batch(tasks)
            }
            Msg::Videos(query, found) => {
                let Some(Load::Loaded(results)) = &mut self.results else {
                    return Task::none();
                };
                if query != self.submitted {
                    return Task::none();
                }
                self.awaits_videos = false;
                model::add_videos(&mut results.sections, found);
                let covers = results.cover_urls();
                self.sort(prefs.search_sort);
                Task::done(Message::FetchCovers(covers))
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }

    fn update_filter(
        &mut self,
        msg: Msg,
        services: &Arc<Services>,
        settings: &mut settings::State,
    ) -> Task<Message> {
        let prefs = &settings.prefs;
        match msg {
            Msg::Filter(filter) => {
                // The Library chip turns off again on a second click.
                self.filter = if filter == Filter::Library && self.filter == filter {
                    Filter::All
                } else {
                    filter
                };
                Task::none()
            }
            Msg::Section(title) => {
                let filter = Filter::Section(title);
                self.filter = if self.filter == filter {
                    Filter::All
                } else {
                    filter
                };
                Task::none()
            }
            Msg::Sort(sort) => {
                self.sort(sort);
                Task::batch([
                    change(settings, services, |p| p.search_sort = sort),
                    self.load_recency(services, sort),
                ])
            }
            Msg::Recency(map) => {
                self.recency = map;
                self.sort(prefs.search_sort);
                Task::none()
            }
            Msg::Delete(query) => change(settings, services, |p| {
                p.search_history.retain(|q| *q != query)
            }),
            Msg::Clear => change(settings, services, |p| p.search_history.clear()),
            Msg::Incognito => {
                self.clear_suggestions();
                change(settings, services, |p| p.is_incognito = !p.is_incognito)
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }

    fn clear_suggestions(&mut self) {
        self.suggestions.clear();
        self.artists.clear();
        self.trail.clear();
        self.preview = None;
    }

    /// Shows `artist` and loads their page.
    fn show(&mut self, artist: ArtistItem, services: &Arc<Services>) -> Task<Message> {
        let id = artist.browse_id.clone();
        let photo = artist.thumbnail_url.clone();
        self.trail.push(Shown {
            artist,
            page: Load::Loading,
        });
        let load = services.clone().load_detail(Route::Artist(id.clone()));
        Task::batch([
            Task::done(Message::FetchCovers(photo.into_iter().collect())),
            Task::perform(load, move |result| {
                wrap(Msg::Artist(id.clone(), result.map(Arc::new)))
            }),
        ])
    }

    /// Back leads from the artist on show to the one before, or to the
    /// Preview or the user's artists.
    fn can_go_back(&self) -> bool {
        !self.trail.is_empty()
    }

    /// Orders and sorts the results for display.
    fn sort(&mut self, sort: SearchSort) {
        self.shown = match &self.results {
            Some(Load::Loaded(results)) => {
                model::display_sections(&results.sections, sort, &self.recency)
            }
            _ => Vec::new(),
        };
    }

    fn submit(
        &mut self,
        services: &Arc<Services>,
        settings: &mut settings::State,
    ) -> Task<Message> {
        let sort = settings.prefs.search_sort;
        let query = self.query.trim().to_owned();
        if query.is_empty() {
            return Task::none();
        }
        // A pasted YouTube, YouTube Music, Shazam, Spotify or Apple Music link opens instead.
        if crate::is_music_link(&query) {
            return Task::done(Message::OpenLink(query));
        }
        self.submitted = query.clone();
        self.results = Some(Load::Loading);
        self.filter = Filter::default();
        self.albums_first = false;
        let history = if settings.prefs.track_search_history && !settings.prefs.is_incognito {
            change(settings, services, |p| {
                model::remember(&mut p.search_history, &query)
            })
        } else {
            Task::none()
        };
        let search = Task::perform(services.clone().search(query.clone()), move |result| {
            wrap(Msg::Loaded(query.clone(), result))
        });
        // The results get a page of their own; the panel closes.
        let page = Task::done(Message::Navigate(Route::Search));
        Task::batch([search, history, self.load_recency(services, sort), page])
    }

    /// Refetches play recency for Recently Played; the last map stays in use meanwhile.
    fn load_recency(&self, services: &Arc<Services>, sort: SearchSort) -> Task<Message> {
        if sort != SearchSort::Recent {
            return Task::none();
        }
        Task::perform(services.clone().recency(), |map| wrap(Msg::Recency(map)))
    }

    /// The artist the search is about, or the first thing found.
    fn top(&self) -> Option<Top<'_>> {
        let Some(Load::Loaded(results)) = &self.results else {
            return None;
        };
        top_of(results, &self.shown)
    }

    /// The query the results page shows.
    pub fn submitted(&self) -> &str {
        &self.submitted
    }

    /// Recent searches, or while typing the matching ones and YouTube's
    /// suggestions, in rows `width` wide.
    fn idle<'a>(&'a self, prefs: &'a SettingsStore, width: f32) -> Element<'a, Message> {
        let width = width - tiles::SCROLLBAR;
        let mut lines = Vec::new();
        if prefs.is_incognito {
            lines.push(
                text("Incognito is on. Searches and plays aren't saved on this computer, and songs stay out of your YouTube Music history. YouTube still receives your searches.")
                    .size(13)
                    .color(theme::secondary())
                    .into(),
            );
            lines.push(Space::new().height(10).into());
        }
        let history = &prefs.search_history;
        let typed = self.query.trim();
        if !typed.is_empty() {
            let matching = model::matching_history(history, typed);
            let suggestions = model::new_suggestions(&self.suggestions, &matching);
            lines.extend(
                matching
                    .into_iter()
                    .map(|query| query_row(query, icons::HISTORY, true, width)),
            );
            lines.extend(
                suggestions
                    .into_iter()
                    .map(|query| query_row(query, icons::SEARCH, false, width)),
            );
        } else if history.is_empty() && !prefs.is_incognito {
            return container(woof_look::empty(
                woof_look::Page::Search,
                "No Recent Searches",
                "Your recent searches will appear here.",
                None,
            ))
            .center(Length::Fill)
            .into();
        } else {
            lines.extend(
                history
                    .iter()
                    .map(|query| query_row(query, icons::HISTORY, true, width)),
            );
        }
        tiles::list(lines)
    }

    /// Back, and the other artists that match, when there are any.
    fn other_artists<'a>(&'a self, artist: &ArtistItem) -> Option<iced::widget::Row<'a, Message>> {
        if !self.can_go_back() && self.artists.len() < 2 {
            return None;
        }
        let mut others = iced::widget::Row::new().spacing(8);
        if self.can_go_back() {
            others = others.push(crate::playlist_edit::pill(
                "Back",
                Some(crate::icons::BACK),
                Some(wrap(Msg::Back)),
                false,
            ));
        }
        if self.artists.len() > 1 {
            others = others.extend(self.artists.iter().map(|other| {
                let selected = other.browse_id == artist.browse_id;
                let show = wrap(Msg::Show(other.clone()));
                ui::chip(other.name.as_str(), selected, show)
            }));
        }
        Some(others)
    }

    /// An artist: who else matches, who they are, their top songs and
    /// similar artists, which open here too.
    fn artist<'a>(
        &'a self,
        covers: &'a Covers,
        shown: &'a Shown,
        playing: Option<&'a str>,
        area: Size,
        small: bool,
    ) -> Element<'a, Message> {
        let artist = &shown.artist;
        let page = artist_page(shown);
        let others = self.other_artists(artist);
        let above = if others.is_some() { BAR } else { 0.0 };
        let face = if small { 88.0 } else { 112.0 };
        let songs = page
            .map(|(_, songs, _)| songs)
            .filter(|songs| !songs.is_empty());
        let hero = artist_hero(covers, shown, page, songs, area.width, small, face);

        let height = (area.height - above - face - GAP).max(0.0);
        let body = Size::new(area.width, (height - HEADING).max(0.0));
        let below = artist_below(covers, page, songs, playing, body);
        let mut whole = column![];
        if let Some(others) = others {
            whole = whole.push(container(ui::sideways(others)).height(BAR).clip(true));
        }
        whole
            .push(hero)
            .push(Space::new().height(GAP))
            .push(container(below).height(height))
            .into()
    }

    /// The chips and the sort list.
    fn bar<'a>(&'a self, results: &'a Results, prefs: &'a SettingsStore) -> Element<'a, Message> {
        let chip = |label: &'a str, filter: Filter| {
            settings::chip(label, self.filter == filter, wrap(Msg::Filter(filter)))
        };
        let chips = std::iter::once(chip("All Results", Filter::All)).chain(
            model::available_filters(&results.sections)
                .into_iter()
                .map(|title| match title {
                    "Library" => chip(title, Filter::Library),
                    title => chip(title, Filter::Section(title.to_owned())),
                }),
        );
        let sort = pick_list(SearchSort::ALL, Some(prefs.search_sort), |sort| {
            wrap(Msg::Sort(sort))
        })
        .text_size(14)
        .padding([7, 14])
        .style(settings::pick_style)
        .menu_style(settings::menu_style);
        row![
            container(ui::sideways(
                iced::widget::Row::with_children(chips).spacing(8)
            ))
            .width(Length::Fill)
            .clip(true),
            crate::design::focus::picks(sort, 10.0),
        ]
        .spacing(16)
        .align_y(Alignment::Center)
        .into()
    }

    /// What a chip other than All Results, or a section's title, shows:
    /// everything in it, in one tile.
    fn only<'a>(
        &'a self,
        covers: &'a Covers,
        results: &'a Results,
        playing: Option<&'a str>,
        size: Size,
        small: bool,
    ) -> Element<'a, Message> {
        let (title, sections): (&str, Vec<&SearchSection>) = match &self.filter {
            Filter::Section(title) => (
                title,
                self.shown.iter().filter(|s| s.title == *title).collect(),
            ),
            _ => ("Library", results.library.iter().collect()),
        };
        tiles::tile(title, size, small, None, |_| {
            if sections.is_empty() {
                return tiles::note("Nothing in your library matches this search.");
            }
            let titled = sections.len() > 1 || self.filter == Filter::Library;
            tiles::list(sections.into_iter().map(|section| {
                let items = ui::found_items(covers, &section.items, playing);
                let mut group = column![].spacing(10).padding(Padding::ZERO.bottom(20));
                if titled {
                    group = group.push(ui::section_title(&section.title));
                }
                group.push(items).into()
            }))
        })
    }

    /// Where the first section of only songs is.
    fn songs_index(&self) -> usize {
        self.shown
            .iter()
            .position(|s| !s.items.is_empty() && ui::songs_of(&s.items).len() == s.items.len())
            .unwrap_or(0)
    }
}

/// Height of the results page's top hit and songs.
const PAGE_TILES: f32 = 420.0;
/// How many songs the Preview shows.
const PREVIEW_SONGS: usize = 4;

/// The artist the results are about, or the first thing in `sections`.
fn top_of<'a>(results: &'a Results, sections: &'a [SearchSection]) -> Option<Top<'a>> {
    if let Some(hero) = &results.hero {
        return Some(Top::Artist(hero));
    }
    let section = sections.iter().find(|s| !s.items.is_empty())?;
    Some(Top::Item(&section.items[0]))
}

/// A small heading in the Preview.
fn preview_label<'a>(label: &'a str) -> Element<'a, Message> {
    container(text(label).size(13).color(theme::secondary()))
        .padding(Padding::ZERO.top(8).bottom(6).left(6))
        .into()
}

/// The Preview's best match: its cover, name, and a button that plays it
/// or opens it. An artist opens in the tile.
fn preview_top<'a>(
    covers: &'a Covers,
    top: Top<'a>,
    width: f32,
    small: bool,
) -> Element<'a, Message> {
    let (artist, url, title, detail) = match &top {
        Top::Artist(hero) => (
            Some(hero.artist.clone()),
            hero.artist.thumbnail_url.as_deref(),
            hero.artist.name.as_str(),
            hero.detail.clone().map_or_else(
                || "Artist".to_owned(),
                |detail| format!("Artist · {detail}"),
            ),
        ),
        Top::Item(item) => (
            match item {
                YTItem::Artist(artist) => Some(artist.clone()),
                _ => None,
            },
            item.thumbnail_url(),
            item.title(),
            ui::subtitle(item),
        ),
    };
    let open = match artist.clone() {
        Some(artist) => Some(wrap(Msg::Show(artist))),
        None => top.message(),
    };
    let plays = matches!(open, Some(Message::PlayWithRadio(_)));
    let side = if small { 72.0 } else { 96.0 };
    let radius = if artist.is_some() { side / 2.0 } else { 12.0 };
    let room = (width - side - 18.0).max(0.0);
    let (title_size, detail_size) = if small { (18.0, 13.0) } else { (22.0, 14.0) };
    let words = column![
        text(ui::fit(title, room, title_size))
            .size(title_size)
            .font(theme::weight(Weight::Bold))
            .wrapping(text::Wrapping::None),
        text(ui::fit(&detail, room, detail_size))
            .size(detail_size)
            .color(theme::secondary())
            .wrapping(text::Wrapping::None),
        Space::new().height(8),
        ui::accent_button(
            if plays { "Play" } else { "Open" },
            plays.then_some(crate::icons::PLAY),
            open
        ),
    ]
    .spacing(2);
    row![ui::cover(covers, url, side, radius), words]
        .spacing(18)
        .align_y(Alignment::Center)
        .padding(Padding::ZERO.left(6).bottom(4))
        .into()
}

/// Height of a heading in the artist tile.
const HEADING: f32 = 32.0;
/// The least room a row of albums needs under the songs.
const ALBUMS: f32 = 160.0;
/// Height of the chips over the results, with the space under them.
const BAR: f32 = 48.0;

/// What the second Enter opens.
enum Top<'a> {
    Artist(&'a Hero),
    Item(&'a YTItem),
}

impl Top<'_> {
    fn message(&self) -> Option<Message> {
        match self {
            Self::Artist(hero) => Some(Message::Navigate(Route::Artist(
                hero.artist.browse_id.clone(),
            ))),
            Self::Item(item) => ui::open(item, &Arc::default()),
        }
    }
}

impl App {
    /// The Search panel's contents: recent searches or suggestions, beside
    /// the artists or, while typing, the Preview.
    pub(crate) fn search_view(&self, place: Rectangle) -> Element<'_, Message> {
        self.search_start(place.size(), self.dock().small)
    }

    /// The results page that Enter opens: the chips, the top hit beside the
    /// songs, then every other section as a shelf.
    pub(crate) fn search_page(&self) -> Element<'_, Message> {
        let search = &self.search;
        let results = match &search.results {
            Some(Load::Loaded(results)) => results,
            other => return search_waiting(other.as_ref()),
        };
        let Some(top) = search.top() else {
            if search.awaits_videos {
                return tiles::note("Loading…");
            }
            return message(
                "No Results",
                format!("No results found for \"{}\"", search.submitted),
                None,
            );
        };
        let small = self.dock().small;
        let width = self.page_width();
        let playing = self.player.song().map(|song| song.video_id.as_str());
        let mut sections = vec![search.bar(results, &self.settings.prefs)];
        if search.filter != Filter::All {
            let size = Size::new(width, PAGE_TILES * 1.6);
            sections.push(search.only(&self.covers, results, playing, size, small));
            return ui::scroll_page(sections);
        }
        let songs = search.songs_index();
        let top_width = (width - GAP) * 4.0 / 11.0;
        let mut first = row![top_tile(
            &self.covers,
            top,
            Size::new(top_width, PAGE_TILES),
            small
        )]
        .spacing(GAP);
        if let Some(section) = search.shown.get(songs) {
            let size = Size::new(width - top_width - GAP, PAGE_TILES);
            first = first.push(section_tile(&self.covers, section, playing, size, small));
        }
        sections.push(first.into());
        for (index, section) in search.shown.iter().enumerate() {
            if index != songs && !section.items.is_empty() {
                sections.push(self.result_shelf(section, playing));
            }
        }
        ui::scroll_page(sections)
    }

    /// One results section as a shelf: rows for songs, video cards or plain cards.
    fn result_shelf<'a>(
        &'a self,
        section: &'a SearchSection,
        playing: Option<&'a str>,
    ) -> Element<'a, Message> {
        let items = &section.items;
        let shape = if ui::songs_of(items).len() == items.len() {
            ui::Shelf::Rows
        } else if !self.settings.prefs.hide_videos && YTItem::are_all_videos(items) {
            ui::Shelf::Videos
        } else {
            ui::Shelf::Cards
        };
        ui::shelf(
            &self.covers,
            &section.title,
            items,
            shape,
            &ui::songs_of(items),
            playing,
            self.likes(),
        )
    }

    /// While typing: the best match for the words and its first songs, and
    /// the way to every result.
    fn search_preview(&self, area: Size, small: bool) -> Element<'_, Message> {
        let search = &self.search;
        if let Some(shown) = search.trail.last() {
            let playing = self.player.song().map(|song| song.video_id.as_str());
            return search.artist(&self.covers, shown, playing, area, small);
        }
        if self.settings.prefs.is_incognito {
            return tiles::note("Press Enter to search. Incognito shows no preview.");
        }
        let typed = search.query.trim();
        let Some((_, found)) = search.preview.as_ref().filter(|(query, _)| query == typed) else {
            return tiles::note("Loading…");
        };
        let Some(top) = top_of(found, &found.sections) else {
            return tiles::note("Nothing found yet. Press Enter to search everywhere.");
        };
        let width = area.width - tiles::SCROLLBAR;
        let mut lines: Vec<Element<'_, Message>> = vec![
            preview_label("Top result"),
            preview_top(&self.covers, top, width, small),
        ];
        let songs = found
            .sections
            .iter()
            .find(|s| !s.items.is_empty() && ui::songs_of(&s.items).len() == s.items.len());
        if let Some(section) = songs {
            lines.push(preview_label("Songs"));
            lines.extend(
                (section.items.iter().take(PREVIEW_SONGS))
                    .map(|item| tiles::item(&self.covers, item, width)),
            );
        }
        lines.push(show_all(typed, width));
        tiles::list(lines)
    }

    /// Recent searches or suggestions, beside the artists.
    fn search_start(&self, size: Size, small: bool) -> Element<'_, Message> {
        let [recent, artists] = start_spots(size);
        let prefs = &self.settings.prefs;
        let typed = !self.search.query.trim().is_empty();
        let title = if typed {
            "Suggestions"
        } else {
            "Recent searches"
        };
        let mut layers = stack![
            Space::new().width(size.width).height(size.height),
            tile_at(small, recent, title, |area| self
                .search
                .idle(prefs, area.width)),
            if typed {
                tile_at(small, artists, "Preview", |area| {
                    self.search_preview(area, small)
                })
            } else {
                tile_at(small, artists, "Artists", |area| {
                    self.search_artists(area, small)
                })
            },
        ];
        if !typed && !prefs.search_history.is_empty() {
            let clear = button(text("Clear").size(14).color(theme::accent_text()))
                .padding([4, 10])
                .on_press(wrap(Msg::Clear))
                .style(|_, status| button::Style {
                    background: (status == button::Status::Hovered)
                        .then_some(Background::Color(theme::hover())),
                    border: Border::default().rounded(theme::PILL),
                    ..button::Style::default()
                });
            layers = layers.push(at(
                Rectangle {
                    height: tiles::heading(small),
                    ..recent
                },
                container(clear)
                    .padding(Padding::ZERO.right(10.0))
                    .align_right(Length::Fill)
                    .center_y(Length::Fill),
            ));
        }
        layers.into()
    }

    /// The artist on show, or the user's own that match what's typed.
    fn search_artists(&self, area: Size, small: bool) -> Element<'_, Message> {
        let search = &self.search;
        if let Some(shown) = search.trail.last() {
            let playing = self.player.song().map(|song| song.video_id.as_str());
            return search.artist(&self.covers, shown, playing, area, small);
        }
        let typed = search.query.trim().to_lowercase();
        let own = self.own_artists();
        let nobody = own.is_empty();
        let mut matching: Vec<_> = (own.into_iter())
            .filter(|item| item.title().to_lowercase().contains(&typed))
            .map(|item| (item, "Artist".to_owned()))
            .collect();
        if !matching.is_empty() {
            matching.truncate(MOST_ARTISTS);
            return tiles::covers(&self.covers, matching, area, show);
        }
        if nobody && typed.is_empty() {
            return container(woof_look::empty(
                woof_look::Page::Search,
                "Find an Artist",
                "Type a name, and their top songs and similar artists show up here.",
                None,
            ))
            .center(Length::Fill)
            .into();
        }
        tiles::note("Press Enter to search.")
    }

    /// The artists in the library, then those Home shows.
    fn own_artists(&self) -> Vec<&YTItem> {
        let library = match &self.library {
            Some(Load::Loaded(library)) => &library.artists[..],
            _ => &[],
        };
        let home = match &self.home.feed {
            Load::Loaded(feed) => &feed.sections[..],
            _ => &[],
        };
        let mut seen = HashSet::new();
        (library.iter().map(|(item, _)| item))
            .chain(home.iter().flat_map(|section| section.items()))
            .filter(|item| match item {
                YTItem::Artist(artist) => seen.insert(artist.browse_id.as_str()),
                _ => false,
            })
            .collect()
    }
}

/// The artists a tile shows at most.
const MOST_ARTISTS: usize = 40;

/// A click on an artist in Search: shows them there.
fn show(item: &YTItem, _: &Arc<Vec<SongItem>>) -> Option<Message> {
    match item {
        YTItem::Artist(artist) => Some(wrap(Msg::Show(artist.clone()))),
        _ => None,
    }
}

fn tile_at<'a>(
    small: bool,
    rect: Rectangle,
    title: &'a str,
    body: impl FnOnce(Size) -> Element<'a, Message>,
) -> Element<'a, Message> {
    at(rect, tiles::tile(title, rect.size(), small, None, body))
}

/// Where recent searches and the artists go.
fn start_spots(size: Size) -> [Rectangle; 2] {
    let recent = (size.width - GAP) / 3.0;
    [
        Rectangle::with_size(Size::new(recent, size.height)),
        Rectangle::new(
            Point::new(recent + GAP, 0.0),
            Size::new(size.width - recent - GAP, size.height),
        ),
    ]
}

/// The best match: its cover, and a button that plays or opens it.
fn top_tile<'a>(covers: &'a Covers, top: Top<'a>, size: Size, small: bool) -> Element<'a, Message> {
    let pad = if small { 14.0 } else { 20.0 };
    let width = size.width - 2.0 * pad;
    let open = top.message();
    // ponytail: Swift asks MusicBrainz for the kind ("Band", "Singer");
    // not ported, so every hero says "Artist".
    let (url, title, detail, round) = match &top {
        Top::Artist(hero) => (
            hero.artist.thumbnail_url.as_deref(),
            hero.artist.name.as_str(),
            hero.detail.clone().map_or_else(
                || "Artist".to_owned(),
                |detail| format!("Artist · {detail}"),
            ),
            true,
        ),
        Top::Item(item) => (
            item.thumbnail_url(),
            item.title(),
            ui::subtitle(item),
            matches!(item, YTItem::Artist(_)),
        ),
    };
    let plays = matches!(open, Some(Message::PlayWithRadio(_)));
    let (title_size, detail_size) = if small { (19.0, 13.0) } else { (26.0, 15.0) };
    // Under the cover: the words and the button.
    let words = title_size * 1.3 + detail_size * 1.3 + 4.0 + 16.0 + 40.0 + 16.0;
    let side = width.min(size.height - 2.0 * pad - words).max(48.0);
    let radius = if round { side / 2.0 } else { 16.0 };
    let face = column![
        ui::cover(covers, url, side, radius),
        Space::new().height(16),
        text(ui::fit(title, width, title_size))
            .size(title_size)
            .font(theme::weight(Weight::Bold))
            .wrapping(text::Wrapping::None),
        Space::new().height(4),
        text(ui::fit(&detail, width, detail_size))
            .size(detail_size)
            .color(theme::secondary())
            .wrapping(text::Wrapping::None),
        Space::new().height(16),
        ui::accent_button(
            if plays { "Play" } else { "Open" },
            plays.then_some(crate::icons::PLAY),
            open
        ),
    ];
    let face = container(face).padding(pad).center_y(size.height);
    let face = match &top {
        Top::Item(item) => ui::item_menu(item, face.into()),
        Top::Artist(hero) => ui::item_menu(&YTItem::Artist(hero.artist.clone()), face.into()),
    };
    stack![tiles::back(), face]
        .width(size.width)
        .height(size.height)
        .into()
}

/// A section in a tile of its own. Its title shows all of it.
fn section_tile<'a>(
    covers: &'a Covers,
    section: &'a SearchSection,
    playing: Option<&'a str>,
    size: Size,
    small: bool,
) -> Element<'a, Message> {
    let open = wrap(Msg::Section(section.title.clone()));
    tiles::tile(section.title.as_str(), size, small, Some(open), |area| {
        let songs = ui::songs_of(&section.items);
        if songs.len() == section.items.len() {
            return tiles::songs(covers, &songs, playing, area.width, true);
        }
        let width = area.width - tiles::SCROLLBAR;
        tiles::list(
            section
                .items
                .iter()
                .take(tiles::LINES)
                .map(|item| tiles::item(covers, item, width)),
        )
    })
}

/// Swift `ContentUnavailableView`: a title, a line and maybe a button.
fn message<'a>(
    title: &'a str,
    line: String,
    button: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let content = column![
        text(title).size(18).font(theme::weight(Weight::Bold)),
        text(line).size(14).color(theme::secondary()),
    ]
    .push(button)
    .spacing(10)
    .align_x(Alignment::Center);
    container(content).center(Length::Fill).into()
}

/// Swift `TabHeaderView`'s glasses, `side` px across: teal while incognito is on.
pub fn incognito_button<'a>(on: bool, side: f32) -> Element<'a, Message> {
    let glyph = ui::icon(icons::GLASSES, 22.0).style(move |_, _| iced::widget::svg::Style {
        color: Some(if on {
            theme::accent_text()
        } else {
            theme::secondary()
        }),
    });
    crate::downloads::downloads::hint(
        button(container(glyph).center(side))
            .padding(0)
            .on_press(wrap(Msg::Incognito))
            .style(|_, status| button::Style {
                background: (status == button::Status::Hovered)
                    .then_some(Background::Color(theme::hover())),
                border: Border::default().rounded(theme::PILL),
                ..button::Style::default()
            }),
        if on {
            "Turn Off Incognito"
        } else {
            "Turn On Incognito"
        }
        .to_owned(),
    )
}

/// A recent search (with its delete button) or a suggestion, in a row `width`
/// wide: a click searches it.
fn query_row<'a>(
    query: &'a str,
    glyph: &'static [u8],
    earlier: bool,
    width: f32,
) -> Element<'a, Message> {
    // The glyph, the gaps and padding, and the delete button.
    let room = (width - 18.0 - 12.0 - 12.0 - 40.0).max(0.0);
    let color = if earlier {
        theme::accent_text()
    } else {
        theme::secondary()
    };
    let content = row![
        ui::icon(glyph, 18.0).style(move |_, _| iced::widget::svg::Style { color: Some(color) }),
        text(ui::fit(query, room, 15.0))
            .size(15)
            .wrapping(text::Wrapping::None),
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .width(Length::Fill);
    let mut line = row![ui::clickable(
        container(content).padding([4, 6]),
        Some(wrap(Msg::Pick(query.to_owned()))),
        6.0
    )]
    .align_y(Alignment::Center);
    if earlier {
        line = line.push(crate::downloads::downloads::hint(
            crate::transport_button(
                crate::title_bar::icons::CLOSE,
                14.0,
                Some(wrap(Msg::Delete(query.to_owned()))),
            ),
            "Delete".to_owned(),
        ));
    }
    line.into()
}

/// Glyphs, white; `ui::icon` tints them.
pub mod icons {
    /// `magnifyingglass`.
    pub const SEARCH: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2.2" stroke-linecap="round"><circle cx="10.5" cy="10.5" r="6"/><path d="M15 15l5 5"/></g></svg>"##;
    /// A clock with an arrow running back round it: an earlier search.
    pub const HISTORY: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4.6 13a7.5 7.5 0 1 0 1.9-6.3L4 9.2"/><path d="M4 4.5v4.7h4.7"/><path d="M12 8v4.3l3 1.8"/></g></svg>"##;
    /// `eyeglasses`: incognito.
    pub const GLASSES: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="6.5" cy="14.5" r="3.5"/><circle cx="17.5" cy="14.5" r="3.5"/><path d="M10 14.2c1.3-.9 2.7-.9 4 0M3 14l1.6-6.2A1.8 1.8 0 0 1 6.4 6.5H7M21 14l-1.6-6.2a1.8 1.8 0 0 0-1.8-1.3H17"/></g></svg>"##;
    pub const CHEVRON_RIGHT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M9.5 6l6 6-6 6" fill="none" stroke="#fff" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;
}

/// The artist's page, once it has loaded.
fn artist_page(shown: &Shown) -> Option<ArtistPage<'_>> {
    match &shown.page {
        Load::Loaded(page) => match &**page {
            Detail::Artist {
                info,
                songs,
                shelves,
            } => Some((info, songs, shelves)),
            _ => None,
        },
        _ => None,
    }
}

/// The page while results load or after they failed.
fn search_waiting<'a>(results: Option<&Load<Results>>) -> Element<'a, Message> {
    match results {
        Some(Load::Failed(error)) => container(woof_look::empty(
            woof_look::Page::Error,
            "Search failed",
            error.clone(),
            Some(ui::pill_button("Try again", wrap(Msg::Retry))),
        ))
        .center(Length::Fill)
        .into(),
        _ => tiles::note("Loading…"),
    }
}

/// The button that runs the search for everything typed.
fn show_all<'a>(typed: &str, width: f32) -> Element<'a, Message> {
    let all = row![
        text(ui::fit(
            &format!("Show all results for \"{typed}\""),
            width - 90.0,
            15.0
        ))
        .size(15)
        .wrapping(text::Wrapping::None)
        .width(Length::Fill),
        text("Enter").size(12).color(theme::secondary()),
    ]
    .align_y(Alignment::Center);
    let all = button(all)
        .padding([10, 12])
        .width(Length::Fill)
        .on_press(wrap(Msg::Submit))
        .style(|_, status| button::Style {
            background: Some(Background::Color(match status {
                button::Status::Hovered => theme::placeholder(),
                _ => theme::hover(),
            })),
            border: Border::default().rounded(12),
            text_color: theme::text(),
            ..button::Style::default()
        });
    container(all).padding(Padding::ZERO.top(12)).into()
}

/// Below an artist's hero: the top songs, with the albums where they fit,
/// beside similar artists.
fn artist_below<'a>(
    covers: &'a Covers,
    page: Option<ArtistPage<'a>>,
    songs: Option<&'a Arc<Vec<SongItem>>>,
    playing: Option<&'a str>,
    body: Size,
) -> Element<'a, Message> {
    let similar: Vec<_> = page
        .into_iter()
        .flat_map(|(.., shelves)| shelves)
        .filter(|item| matches!(item, YTItem::Artist(_)))
        .map(|item| (item, "Artist".to_owned()))
        .collect();
    let half = Size::new((body.width - 2.0 * GAP) / 2.0, body.height);
    let music = |songs, width| artist_music(covers, page, songs, playing, width, body.height);
    match (songs, similar.is_empty()) {
        (Some(songs), false) => row![
            music(songs, half.width),
            column![
                heading("Similar artists"),
                tiles::covers(covers, similar, half, show)
            ]
            .width(half.width),
        ]
        .spacing(2.0 * GAP)
        .into(),
        (Some(songs), true) => music(songs, body.width).into(),
        (None, false) => column![
            heading("Similar artists"),
            tiles::covers(covers, similar, body, show)
        ]
        .into(),
        (None, true) => Space::new().into(),
    }
}

/// An artist's top songs, then the albums in the room the songs leave.
fn artist_music<'a>(
    covers: &'a Covers,
    page: Option<ArtistPage<'a>>,
    songs: &'a Arc<Vec<SongItem>>,
    playing: Option<&'a str>,
    width: f32,
    room: f32,
) -> iced::widget::Column<'a, Message> {
    let listed = songs.len() as f32 * ui::TRACK_ROW;
    let left = room - listed - HEADING - GAP;
    let albums: Vec<_> = page
        .into_iter()
        .flat_map(|(.., shelves)| shelves)
        .filter(|item| matches!(item, YTItem::Album(_)))
        .map(|item| (item, ui::subtitle(item)))
        .collect();
    let fits = left >= ALBUMS && !albums.is_empty();
    let height = if fits { listed } else { room };
    let songs = tiles::songs(covers, songs, playing, width, false);
    let mut music = column![heading("Top songs"), container(songs).height(height)];
    if fits {
        let covers = tiles::covers(covers, albums, Size::new(width, left), ui::open);
        music = music
            .push(Space::new().height(GAP))
            .push(heading("Albums"))
            .push(covers);
    }
    music.width(width)
}

type ArtistPage<'a> = (
    &'a ArtistDetailInfo,
    &'a Arc<Vec<SongItem>>,
    &'a Vec<YTItem>,
);

/// The artist's photo, name and audience, with Play and Artist page.
fn artist_hero<'a>(
    covers: &'a Covers,
    shown: &'a Shown,
    page: Option<ArtistPage<'a>>,
    songs: Option<&'a Arc<Vec<SongItem>>>,
    width: f32,
    small: bool,
    face: f32,
) -> Element<'a, Message> {
    let artist = &shown.artist;
    let (name_size, detail_size) = if small { (19.0, 13.0) } else { (26.0, 14.0) };
    let room = width - face - 16.0;
    let photo = (page.and_then(|(info, ..)| info.thumbnail_url.as_deref()))
        .or(artist.thumbnail_url.as_deref());
    let audience = match &shown.page {
        Load::Loading => "Loading…".to_owned(),
        Load::Failed(_) => "Their songs didn't load.".to_owned(),
        Load::Loaded(_) => page
            .and_then(|(info, ..)| info.subscriber_count_text.as_deref())
            .map_or_else(|| "Artist".to_owned(), crate::pages::subscriber_label),
    };
    let play = songs.map(|songs| Message::PlayQueue(songs.clone(), 0));
    let open = Message::Navigate(Route::Artist(artist.browse_id.clone()));
    let words = column![
        text(ui::fit(&artist.name, room, name_size))
            .size(name_size)
            .font(theme::weight(Weight::Bold))
            .wrapping(text::Wrapping::None),
        text(ui::fit(&audience, room, detail_size))
            .size(detail_size)
            .color(theme::secondary())
            .wrapping(text::Wrapping::None),
        Space::new().height(if small { 4 } else { 10 }),
        row![
            ui::accent_button("Play", Some(crate::icons::PLAY), play),
            ui::pill_button("Artist page", open),
        ]
        .spacing(8),
    ]
    .spacing(2);
    let hero = row![ui::cover(covers, photo, face, face / 2.0), words]
        .spacing(16)
        .height(face)
        .align_y(Alignment::Center);
    ui::item_menu(&YTItem::Artist(artist.clone()), hero.into())
}

/// A small grey heading over a list.
fn heading<'a>(line: &'a str) -> iced::widget::Container<'a, Message> {
    container(
        text(line)
            .size(14)
            .font(theme::weight(Weight::Semibold))
            .color(theme::secondary()),
    )
    .height(HEADING)
    .align_y(Alignment::Center)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (State, Arc<Services>, settings::State) {
        // Tasks are built, not run, but need a runtime to be built; this test thread keeps it.
        let runtime = Box::leak(Box::new(tokio::runtime::Runtime::new().unwrap()));
        std::mem::forget(runtime.enter());
        let services = Services::for_test();
        let mut settings = settings::State::new(&services);
        settings.prefs = SettingsStore::default();
        (State::default(), services, settings)
    }

    fn type_and_submit(
        search: &mut State,
        text: &str,
        services: &Arc<Services>,
        settings: &mut settings::State,
    ) {
        let _ = search.update(Msg::Input(text.to_owned()), services, settings);
        let _ = search.update(Msg::Submit, services, settings);
        // Let the "search" finish so the next Input is accepted.
        let _ = search.update(
            Msg::Loaded(text.trim().to_owned(), Err("offline".into())),
            services,
            settings,
        );
    }

    #[test]
    fn a_suggestion_reply_for_older_text_is_dropped() {
        let (mut search, services, mut settings) = setup();
        let _ = search.update(Msg::Input("dap".into()), &services, &mut settings);
        let _ = search.update(Msg::Input("daft".into()), &services, &mut settings);
        let _ = search.update(
            Msg::Suggestions(
                "dap".into(),
                Suggestions {
                    queries: vec!["dap kings".into()],
                    ..Suggestions::default()
                },
            ),
            &services,
            &mut settings,
        );
        assert!(search.suggestions.is_empty());
        let _ = search.update(
            Msg::Suggestions(
                "daft".into(),
                Suggestions {
                    queries: vec!["daft punk".into()],
                    ..Suggestions::default()
                },
            ),
            &services,
            &mut settings,
        );
        assert_eq!(search.suggestions, ["daft punk"]);
    }

    #[test]
    fn a_result_reply_for_an_older_search_is_dropped() {
        let (mut search, services, mut settings) = setup();
        let _ = search.update(Msg::Input("one".into()), &services, &mut settings);
        let _ = search.update(Msg::Submit, &services, &mut settings);
        let _ = search.update(Msg::Pick("two".into()), &services, &mut settings);
        let empty = Results {
            sections: Vec::new(),
            hero: None,
            library: Vec::new(),
        };
        let _ = search.update(
            Msg::Loaded("one".into(), Ok(empty)),
            &services,
            &mut settings,
        );
        assert!(matches!(search.results, Some(Load::Loading)));
    }

    #[test]
    fn incognito_searches_leave_no_history_and_no_suggestions() {
        let (mut search, services, mut settings) = setup();
        let _ = search.update(Msg::Incognito, &services, &mut settings);
        assert!(settings.prefs.is_incognito);
        type_and_submit(&mut search, "secret", &services, &mut settings);
        assert!(settings.prefs.search_history.is_empty());
        let _ = search.update(Msg::Input("sec".into()), &services, &mut settings);
        let _ = search.update(
            Msg::Suggestions(
                "sec".into(),
                Suggestions {
                    queries: vec!["secret".into()],
                    ..Suggestions::default()
                },
            ),
            &services,
            &mut settings,
        );
        assert!(search.suggestions.is_empty());
    }

    #[test]
    fn turning_incognito_on_drops_a_suggestion_request_still_waiting() {
        let (mut search, services, mut settings) = setup();
        let _ = search.update(Msg::Input("sec".into()), &services, &mut settings);
        let waiting = search.typed;
        let _ = search.update(Msg::Incognito, &services, &mut settings);
        // `Suggest` would send "sec" to YouTube: it must not run.
        let task = search.update(Msg::Suggest(waiting), &services, &mut settings);
        assert_eq!(task.units(), 0, "incognito must not ask for suggestions");
    }

    #[test]
    fn recent_searches_move_to_the_front_without_repeats_and_keep_twenty() {
        let (mut search, services, mut settings) = setup();
        for n in 0..25 {
            type_and_submit(&mut search, &format!("q{n}"), &services, &mut settings);
        }
        type_and_submit(&mut search, "  q10  ", &services, &mut settings);
        let history = &settings.prefs.search_history;
        assert_eq!(history.len(), 20);
        assert_eq!(history[0], "q10");
        assert_eq!(history.iter().filter(|q| *q == "q10").count(), 1);
    }

    #[test]
    fn empty_and_blank_searches_are_not_remembered() {
        let (mut search, services, mut settings) = setup();
        for text in ["", "   ", "\n\t"] {
            let _ = search.update(Msg::Input(text.to_owned()), &services, &mut settings);
            let _ = search.update(Msg::Submit, &services, &mut settings);
        }
        assert!(settings.prefs.search_history.is_empty());
        assert!(search.results.is_none());
    }

    #[test]
    fn unicode_queries_are_kept_as_typed() {
        let (mut search, services, mut settings) = setup();
        for text in ["بيروت", "米津玄師", "Björk 🎵", "e\u{301}"] {
            type_and_submit(&mut search, text, &services, &mut settings);
        }
        assert_eq!(settings.prefs.search_history[0], "e\u{301}");
        assert_eq!(settings.prefs.search_history[3], "بيروت");
    }

    #[test]
    fn search_history_off_remembers_nothing() {
        let (mut search, services, mut settings) = setup();
        settings.prefs.track_search_history = false;
        type_and_submit(&mut search, "abba", &services, &mut settings);
        assert!(settings.prefs.search_history.is_empty());
    }

    #[test]
    fn sort_delete_and_clear_each_keep_the_earlier_changes() {
        let (mut search, services, mut settings) = setup();
        type_and_submit(&mut search, "a", &services, &mut settings);
        type_and_submit(&mut search, "b", &services, &mut settings);
        let _ = search.update(Msg::Sort(SearchSort::Rating), &services, &mut settings);
        let _ = search.update(Msg::Delete("a".into()), &services, &mut settings);
        assert_eq!(settings.prefs.search_sort, SearchSort::Rating);
        assert_eq!(settings.prefs.search_history, ["b"]);
        let _ = search.update(Msg::Clear, &services, &mut settings);
        assert_eq!(settings.prefs.search_sort, SearchSort::Rating);
        assert!(settings.prefs.search_history.is_empty());
    }

    /// Enter searches; again on its results, it opens the best one. Another
    /// search first means searching again.
    #[test]
    fn a_second_enter_opens_the_top_hit() {
        let (mut search, services, mut settings) = setup();
        let song = YTItem::Song(SongItem {
            video_id: "a".into(),
            ..SongItem::default()
        });
        let _ = search.update(Msg::Input("abba".into()), &services, &mut settings);
        let _ = search.update(Msg::Submit, &services, &mut settings);
        assert!(search.top().is_none(), "still searching");
        search.results = Some(Load::Loaded(Results {
            sections: Vec::new(),
            hero: None,
            library: Vec::new(),
        }));
        search.shown = vec![SearchSection {
            title: "Songs".into(),
            items: vec![song],
            subtitle: None,
        }];
        let top = search.top().and_then(|top| top.message());
        assert!(matches!(top, Some(Message::PlayWithRadio(song)) if song.video_id == "a"));
        let _ = search.update(Msg::Submit, &services, &mut settings);
        assert!(
            matches!(search.results, Some(Load::Loaded(_))),
            "it doesn't search again"
        );
        let _ = search.update(Msg::Pick("abba".into()), &services, &mut settings);
        assert!(matches!(search.results, Some(Load::Loading)));
    }

    fn artist(id: &str) -> ArtistItem {
        ArtistItem {
            browse_id: id.into(),
            name: id.into(),
            thumbnail_url: None,
            is_subscribed: false,
        }
    }

    fn found(artists: &[&str]) -> Suggestions {
        Suggestions {
            queries: Vec::new(),
            artists: artists.iter().map(|id| artist(id)).collect(),
        }
    }

    /// The best match shows while typing. Similar artists open over it, and
    /// stay while it's still the best match.
    #[test]
    fn the_preview_shows_until_an_artist_is_opened() {
        let (mut search, services, mut settings) = setup();
        let trail = |search: &State| -> Vec<String> {
            let ids = search.trail.iter().map(|shown| shown.artist.name.clone());
            ids.collect()
        };
        let mut say = |search: &mut State, msg| {
            let _ = search.update(msg, &services, &mut settings);
        };
        say(&mut search, Msg::Input("que".into()));
        say(
            &mut search,
            Msg::Suggestions("que".into(), found(&["queen", "queens"])),
        );
        assert!(trail(&search).is_empty(), "the Preview shows first");

        say(&mut search, Msg::Show(artist("queen")));
        say(&mut search, Msg::Show(artist("bowie")));
        assert_eq!(trail(&search), ["queen", "bowie"]);
        // Another match takes the place of those on show.
        say(&mut search, Msg::Show(artist("queens")));
        assert_eq!(trail(&search), ["queens"]);
        assert!(search.can_go_back());
        say(&mut search, Msg::Back);
        assert!(trail(&search).is_empty());

        // Typing again returns to the Preview.
        say(&mut search, Msg::Show(artist("queen")));
        say(&mut search, Msg::Input("quee".into()));
        assert!(trail(&search).is_empty());
    }

    #[test]
    fn a_preview_for_older_text_is_dropped() {
        let (mut search, services, mut settings) = setup();
        let _ = search.update(Msg::Input("one".into()), &services, &mut settings);
        let empty = || Results {
            sections: Vec::new(),
            hero: None,
            library: Vec::new(),
        };
        let _ = search.update(
            Msg::Preview("on".into(), Ok(empty())),
            &services,
            &mut settings,
        );
        assert!(search.preview.is_none());
        let _ = search.update(
            Msg::Preview("one".into(), Ok(empty())),
            &services,
            &mut settings,
        );
        assert!(search.preview.is_some());
    }

    #[test]
    fn the_start_tiles_fill_the_panel_without_overlapping() {
        for size in [Size::new(1232.0, 650.0), Size::new(844.0, 396.0)] {
            let [recent, artists] = start_spots(size);
            assert!(recent.intersection(&artists).is_none());
            assert_eq!(recent.x + recent.width + GAP, artists.x);
            assert!((artists.x + artists.width - size.width).abs() < 0.5);
            assert_eq!((recent.height, artists.height), (size.height, size.height));
        }
    }

    #[test]
    fn filters_toggle_and_reset_on_a_new_search() {
        let (mut search, services, mut settings) = setup();
        let _ = search.update(Msg::Filter(Filter::Library), &services, &mut settings);
        let _ = search.update(Msg::Filter(Filter::Library), &services, &mut settings);
        assert_eq!(search.filter, Filter::All);
        let _ = search.update(Msg::Section("Songs".into()), &services, &mut settings);
        assert_eq!(search.filter, Filter::Section("Songs".into()));
        type_and_submit(&mut search, "x", &services, &mut settings);
        assert_eq!(search.filter, Filter::All);
    }
}
