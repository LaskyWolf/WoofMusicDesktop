//! Home (Swift `HomeScreenView`, `KeepListeningStrip`, `RadioDialTile`,
//! `ChipsRowView` and `ShimmerLoadingView`): mood chips, then Keep Listening
//! and Quick Picks, with the pinned songs first, in a left column (Swift
//! `sideColumn`). YouTube's shelves and the account's own sections are beside
//! it.

pub(crate) mod board;
pub(crate) mod crate_covers;
pub(crate) mod crate_dig;
pub(crate) mod feeds;
pub(crate) mod offline;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, OnceLock};
use std::time::{Duration, Instant};

use crate::design::focus::button;
use iced::font::Weight;
use iced::gradient::Linear;
use iced::mouse;
use iced::widget::image::FilterMethod;
use iced::widget::{
    Row, Space, column, container, image, mouse_area, pin, row, scrollable, stack, text,
};
use iced::{
    Alignment, Background, Border, Color, ContentFit, Element, Gradient, Length, Padding, Point,
    Radians, Rectangle, Rotation, Size, Subscription, Task, Vector,
};
use trop::detail::detail_models::PodcastDetailInfo;
use trop::home::mixes::Mix;
use trop::home::personalization_service::RadioOptions;
use trop::network::connectivity::Connectivity;
use trop::network::models::home_page::{HomePageChip, HomeSection};
use trop::network::models::yt_item::{EpisodeItem, PodcastItem, SongItem, YTItem};
use trop::player::player_controller::State as PlayState;
use trop::settings::settings_store::QuickPicksSize;

use crate::frame::{at, between, frame};
use crate::glide::Glide;
use crate::services::{HomeFeed, QUICK_PICKS_COUNT, Services};
use crate::ui::{self, Covers};
use crate::woof_look::blend;
use crate::{App, Detail, Load, Message, Route, collections, releases, theme, tiles};

/// Home's state in the app.
pub struct Home {
    pub feed: Load<HomeFeed>,
    /// Songs pinned to Quick Picks, newest pin first.
    pub pins: Vec<SongItem>,
    /// Keep Listening is spread out.
    pub spread: bool,
    /// When Keep Listening last spread or stacked, for its spring.
    pub spread_at: Option<Instant>,
    /// Quick Picks' page.
    pub picks_page: Glide,
    swipe: Swipe,
    /// Episode video id → its show's browse id, for the podcast tiles.
    pub episode_shows: HashMap<String, String>,
}

impl Home {
    /// How spread Keep Listening is: 0 stacked, 1 spread, a little past
    /// either while the spring overshoots.
    fn spread_amount(&self) -> f32 {
        let moved = self
            .spread_at
            .map_or(1.0, |at| spring(at.elapsed().as_secs_f32()));
        if self.spread { moved } else { 1.0 - moved }
    }

    /// Keep Listening's spring or Quick Picks' pages are still moving.
    pub fn moving(&self) -> bool {
        self.picks_page.moving() || self.spread_at.is_some_and(|at| at.elapsed() < SPREAD_TIME)
    }
}

impl Default for Home {
    fn default() -> Self {
        // Dev aid: WOOF_SPREAD=1 spreads Keep Listening, and WOOF_PICKS=0.5
        // holds Quick Picks that many pages along.
        let picks_page = std::env::var("WOOF_PICKS").ok();
        let picks_page = picks_page.and_then(|page| page.parse().ok());
        Self {
            feed: Load::Loading,
            pins: Vec::new(),
            spread: std::env::var("WOOF_SPREAD").is_ok(),
            spread_at: None,
            picks_page: Glide::at(picks_page.unwrap_or(0.0)),
            swipe: Swipe::default(),
            episode_shows: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// The library's sections and saved page, the account's sections, a
    /// chip's feed or the next page.
    /// Numbered by the load that asked; an answer from an older load is dropped.
    Updated(u64, HomeFeed),
    Chip(HomePageChip),
    /// The wheel turned over the chips.
    ChipsWheel(mouse::ScrollDelta),
    Scrolled(scrollable::Viewport),
    ToggleKeepListening,
    /// Turns to this page of Quick Picks.
    PicksPage(usize),
    /// Scrolled over Quick Picks, which end at this page: by fingers or a
    /// wheel, or by the glide after a flick.
    PicksScroll(mouse::ScrollDelta, usize, Glided),
    /// A mix: its songs, then a radio of the first one.
    PlayMix(Arc<Vec<SongItem>>),
    MixRadio(String, Result<Vec<SongItem>, String>),
    /// A podcast tile's play button: the show's episodes.
    PlayShow(String),
    ShowLoaded(Result<Arc<Vec<SongItem>>, String>),
    /// Redraws the placeholders' pulse.
    Pulse,
}

/// Swift `HomeViewModel.load`: the library's sections and the saved page
/// first, then YouTube's page; the account's sections alongside.
pub fn load(services: &Arc<Services>) -> Task<Message> {
    let load = services.start_home_load();
    let updated = move |feed| Message::Home(Msg::Updated(load, feed));
    Task::batch([
        Task::perform(services.clone().home_start(), updated).chain(Task::perform(
            services.clone().home_fetch(),
            move |result| Message::HomeLoaded(load, result),
        )),
        Task::perform(services.clone().home_phase2(load), updated),
    ])
}

impl App {
    pub(crate) fn update_home(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            msg @ (Msg::Updated(..) | Msg::ChipsWheel(..) | Msg::Chip(..) | Msg::Scrolled(..)) => {
                self.update_home_updated(msg)
            }
            msg @ (Msg::ToggleKeepListening | Msg::PicksPage(..) | Msg::PicksScroll(..)) => {
                self.update_home_toggle_keep_listening(msg)
            }
            msg @ (Msg::PlayMix(..)
            | Msg::MixRadio(..)
            | Msg::PlayShow(..)
            | Msg::ShowLoaded(..)
            | Msg::Pulse) => self.update_home_play_mix(msg),
        }
    }

    fn update_home_updated(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            Msg::Updated(load, _) if load != self.services.home_generation() => Task::none(),
            Msg::Updated(_, feed) => {
                // Until YouTube's page or the saved one is in, the placeholders stay.
                if !feed.has_page && !matches!(self.home.feed, Load::Loaded(_)) {
                    return Task::none();
                }
                self.show_home(feed)
            }
            Msg::ChipsWheel(delta) => iced::widget::operation::scroll_by(
                crate::shell::CHIPS_SCROLL,
                scrollable::AbsoluteOffset {
                    x: -pixels(delta).y,
                    y: 0.0,
                },
            ),
            Msg::Chip(chip) => {
                if let Load::Loaded(feed) = &mut self.home.feed {
                    let closing = feed.chip.as_deref() == Some(chip.title.as_str());
                    feed.chip = (!closing).then(|| chip.title.clone());
                    feed.chip_loading = !closing;
                }
                let load = self.services.home_generation();
                Task::perform(self.services.clone().home_chip(Some(chip)), move |feed| {
                    Message::Home(Msg::Updated(load, feed))
                })
            }
            Msg::Scrolled(viewport) => {
                self.page_moved(viewport.absolute_offset().y);
                let Load::Loaded(feed) = &mut self.home.feed else {
                    return Task::none();
                };
                // Swift starts the next page when one of the last sections shows.
                if !feed.has_more
                    || feed.loading_more
                    || feed.chip_loading
                    || viewport.relative_offset().y < 0.8
                {
                    return Task::none();
                }
                feed.loading_more = true;
                let load = self.services.home_generation();
                Task::perform(self.services.clone().home_more(), move |feed| {
                    Message::Home(Msg::Updated(load, feed))
                })
            }
            _ => unreachable!("`update_home` sends only these here"),
        }
    }

    fn update_home_toggle_keep_listening(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            Msg::ToggleKeepListening => {
                self.home.spread = !self.home.spread;
                // ponytail: a toggle mid-spring restarts it from the other end; carry the spring's position if that jump shows.
                self.home.spread_at = Some(Instant::now());
                Task::none()
            }
            Msg::PicksPage(page) => {
                self.home.picks_page.go(page as f32, crate::dock::TAB_TIME);
                Task::none()
            }
            Msg::PicksScroll(delta, last, Glided(glided)) => {
                let delta = pixels(delta);
                if delta.x.abs() <= delta.y.abs() && delta != Vector::ZERO {
                    return iced::widget::operation::scroll_by(
                        ASIDE_SCROLL,
                        scrollable::AbsoluteOffset {
                            x: 0.0,
                            y: -delta.y,
                        },
                    );
                }
                if glided {
                    return Task::none();
                }
                let page = (self.home.picks_page.target() as usize).min(last);
                let to = match self.home.swipe.moved(delta.x, Instant::now()) {
                    Some(Turn::Back) => page.saturating_sub(1),
                    Some(Turn::On) => (page + 1).min(last),
                    None => page,
                };
                if to == page {
                    return Task::none();
                }
                self.update_home(Msg::PicksPage(to))
            }
            _ => unreachable!("`update_home` sends only these here"),
        }
    }

    fn update_home_play_mix(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            Msg::PlayMix(songs) => {
                let seed = songs.iter().find(|song| song.is_available());
                let radio = seed.map_or_else(Task::none, |song| {
                    let id = song.video_id.clone();
                    Task::perform(
                        self.services
                            .clone()
                            .radio(id.clone(), RadioOptions::default()),
                        move |result| {
                            let songs = result.map(|(songs, _)| songs);
                            Message::Home(Msg::MixRadio(id.clone(), songs))
                        },
                    )
                });
                Task::batch([self.update(Message::PlayQueue(songs, 0)), radio])
            }
            Msg::MixRadio(seed, Ok(mut songs)) => {
                let queue = &mut self.player.queue;
                let queued = queue.songs.clone();
                let known: HashSet<&str> =
                    queued.iter().map(|song| song.video_id.as_str()).collect();
                // Another queue can have replaced the mix meanwhile.
                if known.contains(seed.as_str()) {
                    songs.retain(|song| !known.contains(song.video_id.as_str()));
                    queue.append(&songs);
                }
                Task::none()
            }
            Msg::MixRadio(_, Err(error)) => {
                log::warn!("A mix's radio failed: {error}");
                Task::none()
            }
            Msg::PlayShow(browse_id) => Task::perform(
                self.services.clone().load_detail(Route::Podcast(browse_id)),
                |result| {
                    Message::Home(Msg::ShowLoaded(result.map(|detail| match detail {
                        Detail::Podcast { songs, .. } => songs,
                        _ => Arc::default(),
                    })))
                },
            ),
            Msg::ShowLoaded(Ok(songs)) if !songs.is_empty() => {
                // Loading the show stored its episodes: the tile can light up.
                self.home.episode_shows = self.services.episode_shows();
                self.play(songs, 0)
            }
            Msg::ShowLoaded(_) => self.notify("The show's episodes did not load."),
            Msg::Pulse => Task::none(),
            _ => unreachable!("`update_home` sends only these here"),
        }
    }

    /// Shows `feed` and loads its covers and the pinned songs'.
    pub(crate) fn show_home(&mut self, feed: HomeFeed) -> Task<Message> {
        self.home.pins = self.services.pins();
        self.home.episode_shows = self.services.episode_shows();
        let urls: Vec<String> = feed
            .sections
            .iter()
            .flat_map(|section| {
                let items = section.items();
                ui::cover_urls(items, usize::MAX, YTItem::are_all_videos(items))
            })
            .chain(
                self.home
                    .pins
                    .iter()
                    .filter_map(|song| song.thumbnail_url.clone()),
            )
            .chain(
                feed.mixes
                    .iter()
                    .filter_map(|mix| mix.songs.first()?.thumbnail_url.clone()),
            )
            .collect();
        let shows: Vec<String> = feed
            .sections
            .iter()
            .flat_map(|section| section.items())
            .filter_map(|item| match item {
                YTItem::Podcast(podcast) => podcast.thumbnail_url.clone(),
                _ => None,
            })
            .collect();
        self.home.feed = Load::Loaded(feed);
        Task::batch([self.fetch_covers(urls), self.find_colors(shows)])
    }

    /// Swift `PinState.toggle`: pins or unpins the song in Quick Picks.
    pub(crate) fn pin(&mut self, song: SongItem, pinned: bool) -> Task<Message> {
        if let Err(error) = self.services.set_pinned(&song, pinned) {
            log::warn!("Pinning failed: {error}");
            return self.notify("The pin did not change.");
        }
        self.home.pins = self.services.pins();
        let covers = self.fetch_covers(song.thumbnail_url);
        let notice = self.notify(if pinned {
            "Pinned to Quick Picks"
        } else {
            "Unpinned from Quick Picks"
        });
        Task::batch([covers, notice])
    }

    /// The placeholders pulse while something on Home loads.
    pub(crate) fn home_subscription(&self) -> Subscription<Message> {
        let busy = match &self.home.feed {
            Load::Loading => true,
            Load::Loaded(feed) => feed.chip_loading || feed.loading_more,
            Load::Failed(_) => false,
        };
        if busy && matches!(self.route(), Route::Home) && !Connectivity::is_offline() {
            iced::time::every(Duration::from_millis(50)).map(|_| Message::Home(Msg::Pulse))
        } else {
            Subscription::none()
        }
    }
}

/// How far a scroll moves, in pixels: iced's scroll areas move 60 per wheel
/// line.
fn pixels(delta: mouse::ScrollDelta) -> Vector {
    match delta {
        mouse::ScrollDelta::Lines { x, y } => Vector::new(x, y) * 60.0,
        mouse::ScrollDelta::Pixels { x, y } => Vector::new(x, y),
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Glided(bool);

/// A sideways scroll, which turns one page however far it goes. It ends when
/// the fingers lift or rest.
#[derive(Default)]
struct Swipe {
    last: Option<Instant>,
    travelled: f32,
    has_turned: bool,
}

#[derive(Debug, PartialEq)]
enum Turn {
    Back,
    On,
}

impl Swipe {
    const DISTANCE: f32 = 40.0;
    const REST: Duration = Duration::from_millis(150);

    fn moved(&mut self, x: f32, now: Instant) -> Option<Turn> {
        // A touchpad's lift is a scroll by nothing.
        if x == 0.0 || self.last.is_none_or(|last| now - last > Self::REST) {
            *self = Self::default();
        }
        self.last = Some(now);
        self.travelled += x;
        if self.has_turned || self.travelled.abs() < Self::DISTANCE {
            return None;
        }
        self.has_turned = true;
        Some(if self.travelled > 0.0 {
            Turn::Back
        } else {
            Turn::On
        })
    }
}

// MARK: - Page

pub(crate) fn view(app: &App) -> Element<'_, Message> {
    if Connectivity::is_offline() {
        return crate::offline::view(app);
    }
    let side = if app.dock().small {
        &SMALL_ASIDE
    } else {
        &ASIDE
    };
    let feed = match &app.home.feed {
        Load::Loaded(feed) => feed,
        Load::Loading => {
            let prefs = &app.settings.prefs;
            let picks = prefs.show_quick_picks.then_some(prefs.quick_picks_size);
            return beside(side_placeholders(side, picks), side, placeholders());
        }
        Load::Failed(error) => return ui::status(Some(error), Message::Retry),
    };
    if feed.chip_loading {
        // YouTube localises chip titles; "Podcast" matches English and Italian.
        let podcasts = feed
            .chip
            .as_deref()
            .is_some_and(|chip| chip.to_lowercase().contains("podcast"));
        return beside(Vec::new(), side, chip_placeholders(podcasts));
    }
    let (aside, sections) = feed_parts(app, feed, side);
    beside(aside, side, sections)
}

/// The loaded feed as the side column (Quick Picks, Keep Listening) and
/// the sections beside it.
fn feed_parts<'a>(
    app: &'a App,
    feed: &'a HomeFeed,
    side: &Aside,
) -> (Vec<Element<'a, Message>>, Vec<Element<'a, Message>>) {
    let covers = &app.covers;
    let playing = app.player.song().map(|song| song.video_id.as_str());
    let mut sections: Vec<Element<'_, Message>> = Vec::new();
    let mut aside = Vec::new();
    // Swift shows the Recap card in Keep Listening's place. It's too wide
    // for the column, so here it leads the page.
    sections.extend(app.profile.home_card(&app.settings.prefs));
    if !feed.mixes.is_empty() {
        sections.push(mixes(covers, &feed.mixes));
    }
    for section in &feed.sections {
        match section {
            HomeSection::QuickPicks(items) => {
                let size = app.settings.prefs.quick_picks_size;
                aside.extend(quick_picks(covers, items, &app.home, playing, size, side));
            }
            HomeSection::KeepListening(items) => {
                aside.push(keep_listening(covers, items, &app.home, side));
            }
            section
                if section
                    .items()
                    .iter()
                    .any(|item| matches!(item, YTItem::Podcast(_))) =>
            {
                sections.push(podcasts(app, section));
            }
            section => sections.push(shelf_section(app, section, playing)),
        }
    }
    if feed.loading_more {
        sections.push(cards_placeholder(3));
    }
    (aside, sections)
}

/// Swift `sectionView`: only Forgotten Favorites and songs-only server
/// shelves are rows; Daily Discover and the rest are cards.
fn shelf_section<'a>(
    app: &'a App,
    section: &'a HomeSection,
    playing: Option<&str>,
) -> Element<'a, Message> {
    let rows = match section {
        HomeSection::ForgottenFavorites(_) => true,
        HomeSection::HomePage(shelf, _) => shelf.is_songs_only(),
        _ => false,
    };
    let items = section.items();
    let shape = if rows {
        ui::Shelf::Rows
    } else if !app.settings.prefs.hide_videos && YTItem::are_all_videos(items) {
        ui::Shelf::Videos
    } else {
        ui::Shelf::Cards
    };
    ui::shelf(
        &app.covers,
        section.display_title(),
        items,
        shape,
        &ui::songs_of(items),
        playing,
        app.likes(),
    )
}

/// Home's moods: shimmers while Home loads, nothing offline or when it has none.
pub(crate) fn chips(app: &App) -> Vec<Element<'_, Message>> {
    if Connectivity::is_offline() {
        return Vec::new();
    }
    match &app.home.feed {
        Load::Loading => (0..6)
            .map(|_| shimmer(80.0, crate::shell::CONTROL, crate::shell::CONTROL / 2.0))
            .collect(),
        Load::Loaded(feed) => feed
            .chips
            .iter()
            .map(|chip| {
                ui::chip(
                    &chip.title,
                    feed.chip.as_deref() == Some(chip.title.as_str()),
                    Message::Home(Msg::Chip(chip.clone())),
                )
            })
            .collect(),
        Load::Failed(_) => Vec::new(),
    }
}

/// `sections` in `ui::scroll_page`, reporting the viewport so the next page
/// loads near the end. `aside` stays in a column beside them (Swift
/// `sideColumn`), which scrolls on its own when it's too tall.
fn beside<'a>(
    aside: Vec<Element<'a, Message>>,
    side: &Aside,
    sections: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut padding = ui::content_padding();
    let aside = (!aside.is_empty()).then(|| {
        // What sticks out of the covers takes its room from the page's edge.
        padding.left -= MARK_ROOM;
        scrollable(
            column(aside)
                .spacing(ASIDE_SPACING)
                .width(side.width + theme::GUTTER + MARK_ROOM)
                .padding(ui::content_padding().right(MARK_ROOM)),
        )
        .id(ASIDE_SCROLL)
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::hidden(),
        ))
        .height(Length::Fill)
    });
    let page = scrollable(column(sections).spacing(40).padding(padding))
        .id(ui::PAGE_SCROLL)
        .on_scroll(|viewport| Message::Home(Msg::Scrolled(viewport)))
        .direction(theme::scrollbar())
        .style(theme::page_scroll_style)
        .width(Length::Fill)
        .height(Length::Fill);
    Row::new().push(aside).push(page).into()
}

/// The column beside the page.
struct Aside {
    width: f32,
    /// Keep Listening's covers while stacked, and how many show.
    kept: (f32, usize),
}

const ASIDE: Aside = Aside {
    width: 268.0,
    kept: (104.0, 5),
};
const SMALL_ASIDE: Aside = Aside {
    width: 222.0,
    kept: (84.0, 4),
};
const ASIDE_SCROLL: &str = "home-aside";
const ASIDE_SPACING: f32 = 26.0;
/// Between one of its titles and the covers.
const ASIDE_GAP: f32 = 14.0;
/// How far a cover's marks and a turned cover's corners reach past it.
const MARK_ROOM: f32 = 12.0;

/// A title of the column, with its buttons at the end.
fn aside_title<'a>(
    title: &'a str,
    buttons: impl IntoIterator<Item = Element<'a, Message>>,
) -> Element<'a, Message> {
    row![ui::section_title(title), Space::new().width(Length::Fill)]
        .extend(buttons)
        .align_y(Alignment::Center)
        .height(ARROW)
        .into()
}

pub(crate) const ARROW: f32 = 28.0;

/// A round button whose arrow, which points left, is turned by `turn`.
pub(crate) fn arrow<'a>(turn: f32, on_press: Option<Message>) -> Element<'a, Message> {
    let icon = ui::icon(crate::icons::BACK, 16.0)
        .rotation(Radians(turn))
        .opacity(if on_press.is_some() { 1.0 } else { 0.3_f32 });
    button(icon)
        .padding((ARROW - 16.0) / 2.0)
        .on_press_maybe(on_press)
        .style(|_, status| button::Style {
            background: match status {
                button::Status::Hovered => Some(Background::Color(theme::hover())),
                button::Status::Pressed => Some(Background::Color(theme::pressed())),
                _ => None,
            },
            border: Border::default().rounded(theme::PILL),
            ..button::Style::default()
        })
        .into()
}

// MARK: - Quick Picks

/// Space between Quick Picks' cards.
const PICK_GAP: f32 = 8.0;

/// The side of `columns` covers across `width`.
fn pick_side(width: f32, columns: usize) -> f32 {
    ((width + PICK_GAP) / columns as f32 - PICK_GAP).floor()
}

/// Pinned songs, then the section's songs that aren't pinned, in pages of
/// `size`.
fn quick_picks<'a>(
    covers: &'a Covers,
    items: &'a [YTItem],
    home: &'a Home,
    playing: Option<&str>,
    size: QuickPicksSize,
    side: &Aside,
) -> Option<Element<'a, Message>> {
    let cards = picks(&home.pins, items);
    if cards.is_empty() {
        return None;
    }
    let queue: Arc<Vec<SongItem>> =
        Arc::new(cards.iter().map(|(song, _)| (*song).clone()).collect());
    let cover = pick_side(side.width, size.columns());
    let rows = cards.len().div_ceil(size.columns()).min(size.rows()) as f32;
    let area = Size::new(side.width, rows * (cover + PICK_GAP) - PICK_GAP);
    // Pins and settings can leave fewer pages than the one it's on.
    let last = cards.len().div_ceil(size.per_page()) - 1;
    let page = (home.picks_page.target() as usize).min(last);
    let at = home.picks_page.value().min(last as f32);
    let shown = Rectangle::with_size(area).expand(MARK_ROOM);
    let mut pages = stack![Space::new().width(area.width).height(area.height)];
    for (number, cards) in cards.chunks(size.per_page()).enumerate() {
        let away = number as f32 - at;
        if away.abs() >= 1.0 {
            continue;
        }
        let first = number * size.per_page();
        let lines = cards.chunks(size.columns()).enumerate();
        let grid = column(lines.map(|(line, cards)| {
            let cards = cards.iter().enumerate().map(|(column, (song, is_pinned))| {
                let index = first + line * size.columns() + column;
                let is_playing = playing == Some(song.video_id.as_str());
                quick_pick(covers, song, *is_pinned, &queue, index, is_playing, cover)
            });
            row(cards).spacing(PICK_GAP).into()
        }))
        .spacing(PICK_GAP);
        // Far enough apart that no mark of the next one shows.
        let place = Rectangle {
            x: away * shown.width,
            ..Rectangle::with_size(area)
        };
        pages = pages.push(frame(shown, place, grid));
    }
    let turn = |to: Option<usize>| to.map(|page| Message::Home(Msg::PicksPage(page)));
    let arrows = (last > 0).then(|| {
        [
            arrow(0.0, turn(page.checked_sub(1))),
            arrow(
                std::f32::consts::PI,
                turn(Some(page + 1).filter(|page| *page <= last)),
            ),
        ]
    });
    let title = aside_title("Quick Picks", arrows.into_iter().flatten());
    let picks = column![title, pages].spacing(ASIDE_GAP);
    if last == 0 {
        return Some(picks.into());
    }
    let scroll = move |delta| {
        let glided = Glided(crate::kinetic::gliding());
        Message::Home(Msg::PicksScroll(delta, last, glided))
    };
    Some(mouse_area(picks).on_scroll(scroll).into())
}

/// Quick Picks' songs in their order, and whether each is pinned.
pub(crate) fn picks<'a>(pins: &'a [SongItem], items: &'a [YTItem]) -> Vec<(&'a SongItem, bool)> {
    let pinned: HashSet<&str> = pins.iter().map(|song| song.video_id.as_str()).collect();
    let picks = items.iter().filter_map(|item| match item {
        YTItem::Song(song) if !pinned.contains(song.video_id.as_str()) => Some(song),
        _ => None,
    });
    pins.iter()
        .map(|song| (song, true))
        .chain(picks.map(|song| (song, false)))
        .take(QUICK_PICKS_COUNT)
        .collect()
}

/// Square cover with the title over a dark fade, and its marks.
pub(crate) fn quick_pick<'a>(
    covers: &'a Covers,
    song: &'a SongItem,
    is_pinned: bool,
    queue: &Arc<Vec<SongItem>>,
    index: usize,
    playing: bool,
    side: f32,
) -> Element<'a, Message> {
    let fade = Linear::new(Radians(std::f32::consts::PI))
        .add_stop(0.0, Color::TRANSPARENT)
        .add_stop(1.0, Color::from_rgba(0.0, 0.0, 0.0, 0.7));
    let caption = container(
        text(ui::fit(&song.title, side - 16.0, 13.0))
            .size(13)
            .font(theme::weight(Weight::Semibold))
            .color(if playing {
                theme::accent()
            } else {
                Color::WHITE
            })
            .wrapping(text::Wrapping::None),
    )
    .padding(Padding {
        top: 28.0,
        bottom: 6.0,
        left: 8.0,
        right: 8.0,
    })
    .width(side)
    .style(move |_| container::Style {
        background: Some(Background::Gradient(Gradient::Linear(fade))),
        border: Border::default().rounded(iced::border::bottom(8)),
        ..container::Style::default()
    });
    let is_playable = crate::downloads::downloads::is_playable(song);
    let card = stack![
        art(
            covers,
            song.thumbnail_url.as_deref(),
            side,
            8.0,
            is_playable
        ),
        container(caption).align_bottom(side),
    ];
    let is_saved = crate::downloads::downloads::is_saved(&song.video_id);
    let card = ui::marked(card, side, is_saved, is_pinned);
    crate::song_menu::on_right_click(
        ui::clickable(
            card,
            is_playable.then(|| Message::PlayQueue(queue.clone(), index)),
            0.0,
        ),
        song,
        None,
    )
}

/// A cover, faded when it can't play; the placeholder square until it loads.
fn art<'a>(
    covers: &'a Covers,
    url: Option<&str>,
    size: f32,
    radius: f32,
    available: bool,
) -> Element<'a, Message> {
    match url.and_then(|url| covers.get(url)) {
        Some(handle) => image(handle.clone())
            .width(size)
            .height(size)
            .content_fit(ContentFit::Cover)
            .border_radius(radius)
            .opacity(if available { 1.0 } else { ui::GREYED_OUT })
            .into(),
        None => block(size, size, radius, theme::placeholder()),
    }
}

// MARK: - Your Mixes

const MIX_CARD: Size = Size::new(280.0, 88.0);

/// Swift `MixesRow`.
fn mixes<'a>(covers: &'a Covers, mixes: &'a [Mix]) -> Element<'a, Message> {
    let cards = mixes
        .iter()
        .map(|mix| tiles::card(covers, mix_card(mix), MIX_CARD));
    column![
        ui::section_title("Your Mixes"),
        ui::sideways(Row::with_children(cards).spacing(12)),
    ]
    .spacing(14)
    .into()
}

pub(crate) fn mix_card(mix: &Mix) -> tiles::Card<'_> {
    tiles::Card {
        title: mix.title.clone(),
        detail: mix.subtitle.clone(),
        color: Color::from(mix.color),
        cover: (mix.songs.first()).and_then(|song| song.thumbnail_url.as_deref()),
        message: Message::Home(Msg::PlayMix(Arc::new(mix.songs.clone()))),
    }
}

// MARK: - Keep Listening

const KEEP_RADIUS: f32 = 14.0;
/// Swift `cardRadius` and `cardPadding`.
const CARD_RADIUS: f32 = 18.0;
const CARD_PAD: f32 = 12.0;
const TILT_DEGREES: f32 = 6.0;
/// Every other stacked cover is this much lower.
const KEEP_DROP: f32 = 14.0;
/// Room for a stacked cover's turned corners.
const TILT_ROOM: f32 = 6.0;
/// Swift `strokeBorder(cardColor, lineWidth: 2)`: the cover is this far inside
/// a picture in the card's colour.
const KEEP_RING: f32 = 2.0;
/// How far each layered edge peeks out above a playlist cover.
const KEEP_EDGE_STEP: f32 = 5.0;
/// Swift `.spring(duration: 0.45, bounce: 0.25)`.
const SPRING_DURATION: f32 = 0.45;
const SPRING_BOUNCE: f32 = 0.25;
/// The spring has settled by then.
const SPREAD_TIME: Duration = Duration::from_secs(1);

/// Keep Listening's spring, `t` seconds in, settled after `SPREAD_TIME`.
fn spring(t: f32) -> f32 {
    if t >= SPREAD_TIME.as_secs_f32() {
        return 1.0;
    }
    ui::spring(t, SPRING_DURATION, SPRING_BOUNCE)
}

/// Where Keep Listening's cover `index` is, `amount` of the way from the
/// stack to the row. `lift` is the room above every cover.
fn keep_place(index: usize, side: &Aside, lift: f32, amount: f32) -> Rectangle {
    let (size, shown) = side.kept;
    let width = side.width - 2.0 * CARD_PAD;
    let step = (width - 2.0 * TILT_ROOM - size) / (shown - 1) as f32;
    // Those that don't show wait under the last one.
    let order = index.min(shown - 1);
    let stacked = Rectangle {
        x: TILT_ROOM + order as f32 * step,
        y: TILT_ROOM + (order % 2) as f32 * KEEP_DROP,
        width: size,
        height: size + lift,
    };
    // Spread, one row inside the card that scrolls sideways, like the phone.
    let spread = Rectangle {
        x: index as f32 * (size + PICK_GAP),
        y: TILT_ROOM + KEEP_DROP / 2.0,
        width: size,
        height: size + lift,
    };
    between(stacked, spread, amount)
}

/// Keep Listening as one card: covers fanned in a stack, spread out into a
/// row of all of them on click, which scrolls sideways inside the card.
fn keep_listening<'a>(
    covers: &'a Covers,
    items: &'a [YTItem],
    home: &Home,
    side: &Aside,
) -> Element<'a, Message> {
    let toggle = Message::Home(Msg::ToggleKeepListening);
    let spread = home.spread;
    let quarter = std::f32::consts::FRAC_PI_2;
    let turn = if spread { quarter } else { -quarter };
    let title = aside_title("Keep Listening", [arrow(turn, Some(toggle.clone()))]);
    let fan = keep_fan(covers, items, side, spread, home.spread_amount());
    // Stacked, the whole card spreads it.
    button(column![title, fan].spacing(ASIDE_GAP))
        .padding(CARD_PAD)
        .width(side.width)
        .on_press_maybe((!spread).then_some(toggle))
        .style(|_, status| {
            let lit = match status {
                button::Status::Hovered => 0.04,
                button::Status::Pressed => 0.08,
                _ => 0.0,
            };
            button::Style {
                background: Some(Background::Color(blend(theme::menu(), theme::text(), lit))),
                border: Border::default().rounded(CARD_RADIUS),
                text_color: theme::text(),
                ..button::Style::default()
            }
        })
        .into()
}

/// Keep Listening's covers, `amount` of the way from fanned in a stack to
/// spread in a row that scrolls sideways. Spread, each cover opens.
fn keep_fan<'a>(
    covers: &'a Covers,
    items: &'a [YTItem],
    side: &Aside,
    spread: bool,
    amount: f32,
) -> Element<'a, Message> {
    let has_playlist = (items.iter()).any(|item| matches!(item, YTItem::Playlist(_)));
    let lift = if has_playlist {
        2.0 * KEEP_EDGE_STEP
    } else {
        0.0
    };
    let place = |index| keep_place(index, side, lift, amount);
    let stacked = side.kept.1;
    let (height, right) =
        (0..items.len())
            .map(place)
            .fold((0.0, 0.0), |(height, right): (f32, f32), at| {
                (height.max(at.y + at.height), right.max(at.x + at.width))
            });
    let room = TILT_ROOM * (1.0 - amount.clamp(0.0, 1.0));
    let songs = ui::songs_of(items);
    let width = side.width - 2.0 * CARD_PAD;
    let mut fan = stack![Space::new().width(width.max(right)).height(height + room)];
    // The first cover on top: pushed last.
    for (index, item) in items.iter().enumerate().rev() {
        let opacity = if index < stacked {
            1.0
        } else {
            amount.clamp(0.0, 1.0)
        };
        if opacity <= 0.0 {
            continue;
        }
        let place = place(index);
        let sign = if index % 2 == 0 { -1.0 } else { 1.0 };
        let tilt = (sign * TILT_DEGREES * (1.0 - amount)).to_radians();
        let (mut cover, around) = keep_cover(covers, item, place.width, lift, tilt, opacity);
        if spread {
            let open = ui::clickable(cover, ui::open(item, &songs), 0.0);
            let named = crate::downloads::downloads::hint(open, item.title().to_owned());
            cover = ui::item_menu(item, named);
        }
        fan = fan.push(at(around + (place.position() - Point::ORIGIN), cover));
    }
    crate::design::drag::drag(
        scrollable(fan)
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::hidden(),
            ))
            .width(width),
    )
}

/// What `area` needs around its middle once it's turned by `tilt` radians.
pub(crate) fn turned(area: Rectangle, tilt: f32) -> Rectangle {
    let (sin, cos) = tilt.abs().sin_cos();
    let size = Size::new(
        area.width * cos + area.height * sin,
        area.width * sin + area.height * cos,
    );
    Rectangle::new(
        area.center() - Vector::new(size.width / 2.0, size.height / 2.0),
        size,
    )
}

/// One Keep Listening cover, `tilt` radians turned: artists round, playlists
/// with their two layered edges above, every cover ringed in the card's
/// colour so overlapping covers stay apart. Then where it goes, from the
/// corner of its place: iced cuts a turned picture off at its own edges, so
/// each layer gets the room it needs.
fn keep_cover<'a>(
    covers: &'a Covers,
    item: &YTItem,
    size: f32,
    lift: f32,
    tilt: f32,
    opacity: f32,
) -> (Element<'a, Message>, Rectangle) {
    let around = turned(Rectangle::with_size(Size::new(size, size + lift)), tilt);
    let layer = |y: f32, side: f32, height: f32, content: &dyn Fn(Size) -> Element<'a, Message>| {
        let area = Rectangle::new(Point::new((size - side) / 2.0, y), Size::new(side, height));
        turned_layer(around, area, tilt, content)
    };
    let turn = Rotation::Solid(Radians(tilt));
    let radius = if matches!(item, YTItem::Artist(_)) {
        size / 2.0
    } else {
        KEEP_RADIUS
    };
    let picture = |inset: f32, handle: &image::Handle, filter| {
        let side = size - 2.0 * inset;
        layer(lift + inset, side, side, &|room| {
            image(handle.clone())
                .width(room.width)
                .height(room.height)
                .content_fit(ContentFit::Cover)
                .filter_method(filter)
                .border_radius(radius - inset)
                .rotation(turn)
                .opacity(opacity)
                .into()
        })
    };
    let [card, empty] = plain();
    let ring = picture(0.0, card, FilterMethod::Nearest);
    // Liked Music wears the app's Liked Songs heart, not YouTube's picture.
    let liked = matches!(item, YTItem::Playlist(playlist) if ui::is_liked(&playlist.id));
    let (handle, filter) = keep_art(covers, item, liked, empty);
    let art = picture(KEEP_RING, handle, filter);
    let mut layers = stack![Space::new().width(around.width).height(around.height)];
    if matches!(item, YTItem::Playlist(_)) {
        let height = size + 2.0 * KEEP_EDGE_STEP;
        layers = layers.push(layer(0.0, size, height, &|room| {
            // Nearly the cover's width, so the stack reads at this size.
            ui::playlist_edges(size, KEEP_EDGE_STEP, 2.5, KEEP_RADIUS)
                .width(room.width)
                .height(room.height)
                .rotation(turn)
                .opacity(opacity)
                .into()
        }));
    }
    layers = layers.push(ring).push(art);
    if liked {
        let side = size * 0.6;
        layers = layers.push(layer(lift + (size - side) / 2.0, side, side, &|room| {
            crate::stickers::sticker(crate::stickers::HEART, room.width, 0.0)
                .width(room.width)
                .height(room.height)
                .rotation(turn)
                .opacity(opacity)
                .into()
        }));
    }
    (layers.into(), around)
}

/// `area` of a cover turned by `tilt` radians, placed in the room `around`
/// the whole cover needs, with `content` drawn as big as the turned area.
fn turned_layer<'a>(
    around: Rectangle,
    area: Rectangle,
    tilt: f32,
    content: &dyn Fn(Size) -> Element<'a, Message>,
) -> Element<'a, Message> {
    let area = turned(area, tilt);
    at(
        area - (around.position() - Point::ORIGIN),
        content(area.size()),
    )
}

/// The picture on a Keep Listening cover and how it's scaled: Liked
/// Music's pink, the item's cover, or `empty` while it hasn't loaded.
fn keep_art<'a>(
    covers: &'a Covers,
    item: &YTItem,
    liked: bool,
    empty: &'a image::Handle,
) -> (&'a image::Handle, FilterMethod) {
    let cover = item.thumbnail_url().and_then(|url| covers.get(url));
    match cover {
        _ if liked => (liked_fill(), FilterMethod::Nearest),
        Some(cover) => (cover, FilterMethod::Linear),
        None => (empty, FilterMethod::Nearest),
    }
}

/// Liked Songs' pink, as a picture that can be turned.
fn liked_fill() -> &'static image::Handle {
    static PINK: OnceLock<image::Handle> = OnceLock::new();
    PINK.get_or_init(|| image::Handle::from_rgba(1, 1, vec![0xFF, 0x2D, 0x55, 0xFF]))
}

/// Pictures of one colour that can be turned: the card's, and the one of a
/// cover that hasn't loaded, over it.
pub(crate) fn plain() -> &'static [image::Handle; 2] {
    static DARK: OnceLock<[image::Handle; 2]> = OnceLock::new();
    static LIGHT: OnceLock<[image::Handle; 2]> = OnceLock::new();
    let kept = if theme::light() { &LIGHT } else { &DARK };
    kept.get_or_init(|| {
        let (card, over) = (theme::menu(), theme::placeholder());
        let empty = blend(card, Color { a: 1.0, ..over }, over.a);
        [card, empty].map(|color| image::Handle::from_rgba(1, 1, color.into_rgba8().to_vec()))
    })
}

// MARK: - Podcast shelves

const DIAL_WIDTH: f32 = 150.0;
const DIAL_HEIGHT: f32 = 248.0;
const DIAL_ART: f32 = ui::ART_MEDIUM;
const DIAL_INSET: f32 = 12.0;
const DIAL_PLAY: f32 = releases::PLAY;
/// #FFCF4A.
const NEEDLE: Color = Color::from_rgb(1.0, 0.81, 0.29);

/// A shelf with podcasts: radio-dial tiles for the shows, tiles for the rest.
fn podcasts<'a>(app: &'a App, section: &'a HomeSection) -> Element<'a, Message> {
    let songs = ui::songs_of(section.items());
    let cards = section.items().iter().map(|item| match item {
        YTItem::Podcast(podcast) => dial(app, podcast),
        item => ui::tile(
            &app.covers,
            item,
            ui::subtitle(item),
            &songs,
            false,
            ui::lifts(section.items()),
            ui::TILE,
        ),
    });
    column![
        ui::section_title(section.display_title()),
        ui::sideways(Row::with_children(cards).spacing(12)),
    ]
    .spacing(14)
    .into()
}

/// Swift `RadioDialTile`: a show's card styled like a radio dial, with an
/// ON AIR light while one of its episodes plays and a tuning scale whose
/// needle marks the listening progress.
fn dial<'a>(app: &'a App, podcast: &'a PodcastItem) -> Element<'a, Message> {
    let show = podcast.browse_id.as_str();
    let current = app.player.song().is_some_and(|song| {
        app.home
            .episode_shows
            .get(&song.video_id)
            .map(String::as_str)
            == Some(show)
    });
    let playing = current && app.player.state == PlayState::Playing;
    let content = dial_content(app, podcast, playing, dial_progress(app, show, current));
    let tint = releases::colors(app, podcast.thumbnail_url.as_deref());
    let face = releases::backdrop(
        tint,
        Size::new(DIAL_WIDTH, DIAL_HEIGHT),
        container(content).padding(DIAL_INSET),
    );
    let card = releases::opens(face, Route::Podcast(podcast.browse_id.clone()));
    // Over the card rather than inside its button, so its clicks never open the page.
    let play = releases::play_button(
        playing,
        None,
        if current {
            Message::TogglePlay
        } else {
            Message::Home(Msg::PlayShow(podcast.browse_id.clone()))
        },
    );
    stack![
        card,
        container(play)
            .padding(DIAL_INSET)
            .align_right(DIAL_WIDTH)
            .align_bottom(DIAL_HEIGHT),
    ]
    .into()
}

/// How far into `show` the listening is. The playing tile follows the
/// player (`current`); the others show the saved position.
fn dial_progress(app: &App, show: &str, current: bool) -> f32 {
    if current {
        (app.player.position / app.player.duration.max(1.0)) as f32
    } else {
        app.home
            .episode_shows
            .iter()
            .filter(|(_, owner)| owner.as_str() == show)
            .filter_map(|(id, _)| app.episodes.position(id))
            .max_by(|a, b| a.updated_at.total_cmp(&b.updated_at))
            .map_or(0.0, |saved| {
                (saved.position / saved.duration.max(1.0)) as f32
            })
    }
}

/// A dial tile's cover (ON AIR while `playing`), its show's title and
/// author, and the tuning scale at `progress`.
fn dial_content<'a>(
    app: &'a App,
    podcast: &'a PodcastItem,
    playing: bool,
    progress: f32,
) -> Element<'a, Message> {
    let mut cover = stack![ui::cover(
        &app.covers,
        podcast.thumbnail_url.as_deref(),
        DIAL_ART,
        ui::CARD_RADIUS
    )];
    if playing {
        cover = cover.push(container(on_air()).padding(6));
    }
    let white = |alpha| Color::from_rgba(1.0, 1.0, 1.0, alpha);
    let text_width = DIAL_WIDTH - 2.0 * DIAL_INSET;
    let content = column![
        cover,
        Space::new().height(8),
        text(ui::fit(&podcast.title, text_width, 14.0))
            .size(14)
            .font(theme::weight(Weight::Semibold))
            .color(white(1.0))
            .wrapping(text::Wrapping::None),
        text(ui::fit(
            podcast.author.as_deref().unwrap_or("Podcast"),
            text_width,
            12.0
        ))
        .size(12)
        .color(white(0.75))
        .wrapping(text::Wrapping::None),
        Space::new().height(Length::Fill),
        tuning_scale(progress.clamp(0.0, 1.0), text_width - DIAL_PLAY - 10.0),
    ];
    content.into()
}

/// Swift `CurrentEpisodeCard`, over a show's episodes: the one the player
/// holds, else the unfinished one listened to last.
pub fn episode_card<'a>(
    app: &'a App,
    podcast: &'a PodcastDetailInfo,
    songs: &Arc<Vec<SongItem>>,
) -> Option<Element<'a, Message>> {
    const WIDTH: f32 = 560.0;
    let player = &app.player;
    let held = player.song().and_then(|song| {
        let is_held = |episode: &EpisodeItem| episode.video_id == song.video_id;
        podcast.episodes.iter().position(is_held)
    });
    let playing = held.is_some() && player.state == PlayState::Playing;
    let (index, at, length) = match held {
        Some(index) => (index, player.position, player.duration),
        None => {
            let (index, saved) = collections::latest_in_progress(&podcast.episodes, &app.episodes)?;
            (index, saved.position, saved.duration)
        }
    };
    let progress = (at / length.max(1.0)) as f32;
    let episode = &podcast.episodes[index];
    let status = if playing {
        Some(on_air())
    } else if length > 0.0 {
        Some(capsule(
            collections::minutes_left(length - at),
            Color::from_rgba(1.0, 1.0, 1.0, 0.2),
        ))
    } else {
        None
    };
    let room = WIDTH - 2.0 * DIAL_INSET;
    let (content, height) = episode_content(app, episode, status, progress, room);
    let size = Size::new(WIDTH, height);
    let tint = releases::colors(app, podcast.thumbnail_url.as_deref());
    let face = releases::backdrop(tint, size, container(content).padding(DIAL_INSET));
    let press = if held.is_some() {
        Message::TogglePlay
    } else {
        Message::PlayQueue(songs.clone(), index)
    };
    let play = container(releases::play_button(playing, None, press))
        .padding(DIAL_INSET)
        .align_right(size.width)
        .align_bottom(size.height);
    Some(stack![face, play].into())
}

/// The current episode card's words, `room` wide: its cover, `status`
/// and title, its description, date and length, and the tuning scale at
/// `progress`. Then the card's height.
fn episode_content<'a>(
    app: &'a App,
    episode: &'a EpisodeItem,
    status: Option<Element<'a, Message>>,
    progress: f32,
    room: f32,
) -> (Element<'a, Message>, f32) {
    const ART: f32 = 70.0;
    let white = |alpha| Color::from_rgba(1.0, 1.0, 1.0, alpha);
    // Two lines: the words of the first can leave some of it empty.
    let lines =
        |words: &str, width: f32, size: f32| text(ui::fit(words, width * 1.8, size)).size(size);
    let title_room = room - ART - 12.0;
    let title = column![]
        .push(status)
        .push(
            lines(&episode.title, title_room, 14.0)
                .font(theme::weight(Weight::Semibold))
                .color(white(1.0))
                .width(title_room),
        )
        .spacing(6);
    let cover = ui::cover(&app.covers, episode.thumbnail_url.as_deref(), ART, 10.0);
    let about = episode.description_text.as_deref().unwrap_or_default();
    let about = about.split_whitespace().collect::<Vec<_>>().join(" ");
    let about = (!about.is_empty()).then(|| {
        lines(&about, room, 12.0)
            .color(white(0.75))
            .width(Length::Fill)
    });
    let length = (episode.duration > 0).then(|| ui::clock(episode.duration as f64));
    let date = episode.publish_date.clone().filter(|date| !date.is_empty());
    let facts: Vec<String> = date.into_iter().chain(length).collect();
    let height = if about.is_some() { 206.0 } else { 168.0 };
    let content = column![row![cover, title].spacing(12)]
        .push(about)
        .push(
            text(facts.join(" · "))
                .size(11)
                .font(theme::weight(Weight::Semibold))
                .color(white(0.7)),
        )
        .push(Space::new().height(Length::Fill))
        .push(tuning_scale(
            progress.clamp(0.0, 1.0),
            room - DIAL_PLAY - 10.0,
        ))
        .spacing(8);
    (content.into(), height)
}

/// Red capsule that blinks slowly: one blink every 1.6 s.
fn on_air<'a>() -> Element<'a, Message> {
    let phase = (START.elapsed().as_secs_f32() % 1.6) / 0.8;
    let alpha = 1.0 - 0.65 * if phase < 1.0 { phase } else { 2.0 - phase };
    capsule("ON AIR", Color::from_rgba(1.0, 0.23, 0.19, alpha))
}

/// A small white label on a coloured card.
fn capsule<'a>(label: impl text::IntoFragment<'a>, color: Color) -> Element<'a, Message> {
    container(
        text(label)
            .size(9)
            .font(theme::weight(Weight::Black))
            .color(Color::WHITE),
    )
    .padding([3, 6])
    .style(move |_| container::Style {
        background: Some(Background::Color(color)),
        border: Border::default().rounded(8),
        ..container::Style::default()
    })
    .into()
}

/// A tick every 7 px, every fifth one full height, with a glowing needle at
/// `progress`.
fn tuning_scale<'a>(progress: f32, width: f32) -> Element<'a, Message> {
    const HEIGHT: f32 = 22.0;
    let ticks = Row::with_children((0..=(width / 7.0) as usize).map(|i| {
        block(
            1.0,
            if i % 5 == 0 { HEIGHT } else { HEIGHT / 2.0 },
            0.0,
            Color::from_rgba(1.0, 1.0, 1.0, 0.4),
        )
    }))
    .spacing(6)
    .height(HEIGHT)
    .align_y(Alignment::End);
    let needle = container(block(2.0, HEIGHT, 1.0, NEEDLE))
        .padding(Padding::ZERO.left((width - 2.0) * progress));
    container(stack![ticks, needle])
        .width(width)
        .height(DIAL_PLAY)
        .align_y(Alignment::Center)
        .clip(true)
        .into()
}

// MARK: - Placeholders (Swift `ShimmerLoadingView`)

static START: LazyLock<Instant> = LazyLock::new(Instant::now);

/// The placeholder grey, pulsing once every 1.6 s.
fn pulse() -> Color {
    let phase = START.elapsed().as_secs_f32() / 1.6 * std::f32::consts::TAU;
    Color {
        a: 0.07 + 0.04 * phase.sin(),
        ..theme::text()
    }
}

fn block<'a>(width: f32, height: f32, radius: f32, color: Color) -> Element<'a, Message> {
    container(Space::new())
        .width(width)
        .height(height)
        .style(move |_| container::Style {
            background: Some(Background::Color(color)),
            border: Border::default().rounded(radius),
            ..container::Style::default()
        })
        .into()
}

fn shimmer<'a>(width: f32, height: f32, radius: f32) -> Element<'a, Message> {
    block(width, height, radius, pulse())
}

/// The column before the first page: Keep Listening stacked, then Quick Picks.
fn side_placeholders<'a>(
    side: &Aside,
    quick_picks: Option<QuickPicksSize>,
) -> Vec<Element<'a, Message>> {
    let shown = side.kept.1;
    let places = (0..shown)
        .rev()
        .map(|index| keep_place(index, side, 0.0, 0.0));
    let height = side.kept.0 + KEEP_DROP + 2.0 * TILT_ROOM;
    let fan = places.fold(
        stack![
            Space::new()
                .width(side.width - 2.0 * CARD_PAD)
                .height(height)
        ],
        |fan, at| {
            fan.push(
                pin(shimmer(at.width, at.height, KEEP_RADIUS))
                    .x(at.x)
                    .y(at.y),
            )
        },
    );
    let grid = quick_picks.map(|size| {
        let cover = pick_side(side.width, size.columns());
        let line = |_| {
            row((0..size.columns()).map(|_| shimmer(cover, cover, 8.0)))
                .spacing(PICK_GAP)
                .into()
        };
        titled(column((0..size.rows()).map(line)).spacing(PICK_GAP).into())
    });
    let kept = container(titled(fan.into()))
        .padding(CARD_PAD)
        .width(side.width)
        .style(|_| crate::dock::fill(theme::menu(), CARD_RADIUS));
    std::iter::once(kept.into()).chain(grid).collect()
}

/// The page before the first one loads: card and song shelves.
fn placeholders<'a>() -> Vec<Element<'a, Message>> {
    let mut sections = Vec::new();
    sections.push(cards_placeholder(5));
    sections.push(titled(
        Row::with_children((0..8).map(|_| {
            row![
                shimmer(ui::ROW_COVER, ui::ROW_COVER, ui::ROW_RADIUS),
                column![shimmer(170.0, 14.0, 4.0), shimmer(110.0, 12.0, 4.0)].spacing(6),
            ]
            .spacing(12)
            .align_y(Alignment::Center)
            .width(300)
            .into()
        }))
        .spacing(12)
        .wrap()
        .vertical_spacing(12)
        .into(),
    ));
    sections.push(cards_placeholder(5));
    sections
}

/// A mood chip's feed: no local sections; the Podcasts chip has dial tiles.
fn chip_placeholders<'a>(podcasts: bool) -> Vec<Element<'a, Message>> {
    if !podcasts {
        return placeholders();
    }
    (0..3)
        .map(|_| {
            titled(
                row((0..3).map(|_| shimmer(DIAL_WIDTH, DIAL_HEIGHT, 18.0)))
                    .spacing(20)
                    .into(),
            )
        })
        .collect()
}

/// `count` card places: a square cover with two lines under it.
fn cards_placeholder<'a>(count: usize) -> Element<'a, Message> {
    titled(
        row((0..count).map(|_| {
            column![
                shimmer(ui::TILE, ui::TILE, ui::CARD_RADIUS),
                shimmer(130.0, 14.0, 4.0),
                shimmer(90.0, 12.0, 4.0),
            ]
            .spacing(6)
            .into()
        }))
        .spacing(20)
        .into(),
    )
}

fn titled(content: Element<'_, Message>) -> Element<'_, Message> {
    column![shimmer(160.0, 22.0, 6.0), content]
        .spacing(14)
        .into()
}

/// Filled symbols in the app's style; `ui::icon` tints them.
pub mod icons {
    /// `pin.fill`.
    pub const PIN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M8.5 3h7a1 1 0 0 1 .8 1.6L15 6.5v3.8l2.6 2.6a1 1 0 0 1 .4.8V15a1 1 0 0 1-1 1h-4v5l-1 1.5L11 21v-5H7a1 1 0 0 1-1-1v-1.3a1 1 0 0 1 .3-.7L9 10.3V6.5L7.7 4.6A1 1 0 0 1 8.5 3z" fill="#fff"/></svg>"##;
    /// `pin`: the outline for "Pin to Quick Picks".
    pub const PIN_OUTLINE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M8.5 3h7a1 1 0 0 1 .8 1.6L15 6.5v3.8l2.6 2.6a1 1 0 0 1 .4.8V15a1 1 0 0 1-1 1h-4v5l-1 1.5L11 21v-5H7a1 1 0 0 1-1-1v-1.3a1 1 0 0 1 .3-.7L9 10.3V6.5L7.7 4.6A1 1 0 0 1 8.5 3z" fill="none" stroke="#fff" stroke-width="1.6" stroke-linejoin="round"/></svg>"##;
    /// `pin.slash`.
    pub const PIN_SLASH: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M8.5 3h7a1 1 0 0 1 .8 1.6L15 6.5v3.8l2.6 2.6a1 1 0 0 1 .4.8V15a1 1 0 0 1-1 1h-4v5l-1 1.5L11 21v-5H7a1 1 0 0 1-1-1v-1.3a1 1 0 0 1 .3-.7L9 10.3V6.5L7.7 4.6A1 1 0 0 1 8.5 3z" fill="none" stroke="#fff" stroke-width="1.8" stroke-linejoin="round"/><path d="M4 4l16 16" stroke="#fff" stroke-width="2" stroke-linecap="round"/></svg>"##;
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn keep_listening_springs_with_a_small_bounce() {
        assert_eq!(spring(0.0), 0.0);
        let peak = (1..100)
            .map(|ms| spring(ms as f32 / 100.0))
            .fold(0.0, f32::max);
        // Swift's 0.25 bounce overshoots a little, then settles.
        assert!(peak > 1.0 && peak < 1.1, "peak {peak}");
        assert!((spring(0.9) - 1.0).abs() < 0.001);
        assert_eq!(spring(SPREAD_TIME.as_secs_f32()), 1.0);
    }

    #[test]
    fn a_swipe_turns_one_page() {
        let start = Instant::now();
        let ms = |n| start + Duration::from_millis(n);
        let mut swipe = Swipe::default();
        let mut turns = (0..20).filter_map(|n| swipe.moved(-30.0, ms(n * 10)));
        assert_eq!(turns.next(), Some(Turn::On));
        assert_eq!(turns.next(), None);
        // Lifting the fingers, or resting them, starts another.
        assert_eq!(swipe.moved(0.0, ms(200)), None);
        assert_eq!(swipe.moved(60.0, ms(210)), Some(Turn::Back));
        assert_eq!(swipe.moved(60.0, ms(300)), None);
        assert_eq!(swipe.moved(60.0, ms(600)), Some(Turn::Back));
    }

    /// Stacked, every turned cover stays in the card; spread, they make one
    /// row that runs on past it, to scroll sideways.
    #[test]
    fn keep_listening_stacks_in_its_card_and_spreads_in_a_row() {
        for side in [&ASIDE, &SMALL_ASIDE] {
            let width = side.width - 2.0 * CARD_PAD;
            for index in 0..14 {
                let tilt = TILT_DEGREES.to_radians();
                let at = turned(keep_place(index, side, 10.0, 0.0), tilt);
                assert!(at.x >= -1.0 && at.x + at.width <= width + 1.0, "{at:?}");
            }
            let row: Vec<_> = (0..14).map(|i| keep_place(i, side, 10.0, 1.0)).collect();
            assert!(
                row.windows(2)
                    .all(|p| p[0].y == p[1].y && p[0].x + p[0].width < p[1].x)
            );
            assert!(row[13].x + row[13].width > width);
            let last = keep_place(side.kept.1 - 1, side, 0.0, 0.0);
            assert_eq!(last.x + last.width, width - TILT_ROOM);
        }
    }
}
