//! Home (Swift `HomeScreenView`, `KeepListeningStrip`, `MixesRow`,
//! `RadioDialTile`, `ChipsRowView` and `ShimmerLoadingView`): mood chips,
//! Keep Listening, Your Mixes, Quick Picks with the pinned songs first,
//! YouTube's shelves and the account's own sections.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use iced::font::Weight;
use iced::gradient::Linear;
use iced::mouse;
use iced::widget::{
    Row, Space, Stack, button, column, container, image, mouse_area, row, scrollable, stack, svg,
    text,
};
use iced::{
    Alignment, Background, Border, Color, ContentFit, Element, Gradient, Length, Padding, Radians,
    Subscription, Task,
};
use trop::audio::player_controller::player_controller::State as PlayState;
use trop::networking::models::home_page::{HomePageChip, HomeSection};
use trop::networking::models::yt_item::{PodcastItem, SongItem, YTItem};
use trop::settings::settings_store::QuickPicksSize;

use crate::services::{HomeFeed, QUICK_PICKS_COUNT, Services};
use crate::ui::{self, Covers};
use crate::{App, Detail, Load, Message, Route, theme};

/// Home's state in the app.
pub struct Home {
    pub feed: Load<HomeFeed>,
    /// Songs pinned to Quick Picks, newest pin first.
    pub pins: Vec<SongItem>,
    /// Keep Listening is spread out.
    pub spread: bool,
    /// When Keep Listening last spread or stacked, for its spring.
    pub spread_at: Option<Instant>,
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

    /// Keep Listening's spring is still moving.
    pub fn spreading(&self) -> bool {
        self.spread_at.is_some_and(|at| at.elapsed() < SPREAD_TIME)
    }
}

impl Default for Home {
    fn default() -> Self {
        Self {
            feed: Load::Loading,
            pins: Vec::new(),
            spread: false,
            spread_at: None,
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
        Task::perform(services.clone().home_phase2(), updated),
    ])
}

impl App {
    pub(crate) fn update_home(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            Msg::Updated(load, _) if load != self.services.home_generation() => Task::none(),
            Msg::Updated(_, feed) => {
                // Until YouTube's page or the saved one is in, the placeholders stay.
                if !feed.has_page && !matches!(self.home.feed, Load::Loaded(_)) {
                    return Task::none();
                }
                self.show_home(feed)
            }
            Msg::ChipsWheel(delta) => {
                // iced's scroll areas move 60 px per wheel line.
                let down = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => y * 60.0,
                    mouse::ScrollDelta::Pixels { y, .. } => y,
                };
                iced::widget::operation::scroll_by(
                    CHIPS_SCROLL,
                    scrollable::AbsoluteOffset { x: -down, y: 0.0 },
                )
            }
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
            Msg::ToggleKeepListening => {
                self.home.spread = !self.home.spread;
                // ponytail: a toggle mid-spring restarts it from the other end; carry the spring's position if that jump shows.
                self.home.spread_at = Some(Instant::now());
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
        }
    }

    /// Shows `feed` and loads its covers and the pinned songs'.
    pub(crate) fn show_home(&mut self, feed: HomeFeed) -> Task<Message> {
        self.home.pins = self.services.pins();
        self.home.episode_shows = self.services.episode_shows();
        let urls: Vec<String> = feed
            .sections
            .iter()
            .flat_map(|section| section.items().iter().take(QUICK_PICKS_COUNT))
            .filter_map(|item| item.thumbnail_url().map(str::to_owned))
            .chain(
                self.home
                    .pins
                    .iter()
                    .filter_map(|song| song.thumbnail_url.clone()),
            )
            .collect();
        self.home.feed = Load::Loaded(feed);
        self.fetch_covers(urls)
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
        if busy && matches!(self.route(), Route::Home) {
            iced::time::every(Duration::from_millis(50)).map(|_| Message::Home(Msg::Pulse))
        } else {
            Subscription::none()
        }
    }
}

// MARK: - Page

pub(crate) fn view(app: &App) -> Element<'_, Message> {
    let feed = match &app.home.feed {
        Load::Loaded(feed) => feed,
        Load::Loading => {
            let prefs = &app.settings.prefs;
            return page(
                placeholders(prefs.show_quick_picks.then_some(prefs.quick_picks_size)),
                true,
            );
        }
        Load::Failed(error) => return ui::status(Some(error), Message::Retry),
    };
    let covers = &app.covers;
    let playing = app.player.song().map(|song| song.video_id.as_str());
    let mut sections: Vec<Element<'_, Message>> = Vec::new();
    if feed.chip_loading {
        // YouTube localises chip titles; "Podcast" matches English and Italian.
        let podcasts = feed
            .chip
            .as_deref()
            .is_some_and(|chip| chip.to_lowercase().contains("podcast"));
        sections.extend(chip_placeholders(podcasts));
    } else {
        // Swift shows the Recap card in Keep Listening's place.
        let recap = app.profile.home_card(&app.settings.prefs);
        let has_recap = recap.is_some();
        sections.extend(recap);
        for section in &feed.sections {
            match section {
                HomeSection::QuickPicks(items) => {
                    let size = app.settings.prefs.quick_picks_size;
                    let side = pick_side(app.page_width());
                    sections.extend(quick_picks(
                        covers,
                        items,
                        &app.home.pins,
                        playing,
                        size,
                        side,
                    ));
                }
                HomeSection::KeepListening(items) => {
                    if !has_recap {
                        sections.push(keep_listening(
                            covers,
                            items,
                            app.home.spread,
                            app.home.spread_amount(),
                        ));
                    }
                }
                section
                    if section
                        .items()
                        .iter()
                        .any(|item| matches!(item, YTItem::Podcast(_))) =>
                {
                    sections.push(podcasts(app, section));
                }
                // Swift `sectionView`: only Forgotten Favorites and songs-only
                // server shelves are rows; Daily Discover and the rest are cards.
                section => {
                    let rows = match section {
                        HomeSection::ForgottenFavorites(_) => true,
                        HomeSection::HomePage(shelf, _) => shelf.is_songs_only(),
                        _ => false,
                    };
                    sections.push(ui::shelf(
                        covers,
                        section.display_title(),
                        section.items(),
                        rows,
                        playing,
                    ));
                }
            }
        }
        if feed.loading_more {
            sections.push(cards_placeholder(3));
        }
    }
    page(sections, !feed.chips.is_empty())
}

const CHIPS_SCROLL: &str = "home-chips";
/// The chips' glass ids, one per chip from here up.
const CHIP_GLASS: u64 = 200;

/// Height of the chips row under Home's title, with its gaps above and below.
pub(crate) const CHIPS: f32 = CHIPS_TOP + CHIP_HEIGHT + 12.0;
/// Room between the title's tabs and the chips.
const CHIPS_TOP: f32 = 10.0;
const CHIP_HEIGHT: f32 = 34.0;

/// Home's mood chips, which stay under the title while the page scrolls:
/// shimmers while Home loads, nothing when it has none.
pub(crate) fn chips(app: &App) -> Option<Element<'_, Message>> {
    let row: Element<'_, Message> = match &app.home.feed {
        Load::Loading => Row::with_children((0..6).map(|_| shimmer(80.0, CHIP_HEIGHT, 17.0)))
            .spacing(8)
            .into(),
        Load::Loaded(feed) if !feed.chips.is_empty() => {
            // Frosted, since the page scrolls under them.
            let chips = Row::with_children(feed.chips.iter().enumerate().map(|(index, chip)| {
                ui::glass_hug(
                    CHIP_GLASS + index as u64,
                    CHIP_HEIGHT / 2.0,
                    ui::chip(
                        &chip.title,
                        feed.chip.as_deref() == Some(chip.title.as_str()),
                        Message::Home(Msg::Chip(chip.clone())),
                    ),
                )
            }))
            .spacing(8);
            let chips = scrollable(chips)
                .id(CHIPS_SCROLL)
                .direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::hidden(),
                ))
                .width(Length::Shrink);
            // A mouse wheel only turns up and down: that moves the chips sideways.
            mouse_area(chips)
                .on_scroll(|delta| Message::Home(Msg::ChipsWheel(delta)))
                .into()
        }
        _ => return None,
    };
    Some(
        container(row)
            .padding(Padding {
                top: CHIPS_TOP,
                left: ui::CONTENT_PADDING.left,
                right: ui::CONTENT_PADDING.right,
                ..Padding::ZERO
            })
            .height(CHIPS)
            .into(),
    )
}

/// `ui::scroll_page`, reporting the viewport so the next page loads near the
/// end; `chips` leaves room at the top for the chips row.
fn page(sections: Vec<Element<'_, Message>>, chips: bool) -> Element<'_, Message> {
    let mut padding = ui::CONTENT_PADDING;
    if chips {
        padding.top += CHIPS;
    }
    scrollable(column(sections).spacing(40).padding(padding))
        .id(ui::PAGE_SCROLL)
        .on_scroll(|viewport| Message::Home(Msg::Scrolled(viewport)))
        .direction(theme::scrollbar())
        .style(theme::page_scroll_style)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

// MARK: - Quick Picks

const PICK: f32 = ui::ART_MEDIUM;
/// Space between Quick Picks cards, and between their pages.
const PICK_GAP: f32 = 8.0;

/// Quick Picks cards' side: as many columns as fit at Swift's `artMedium`,
/// grown to fill the page's `width` exactly.
fn pick_side(width: f32) -> f32 {
    let across = ((width + PICK_GAP) / (PICK + PICK_GAP)).floor().max(1.0);
    ((width - PICK_GAP * (across - 1.0)) / across)
        .floor()
        .max(PICK)
}

/// Pinned songs, then the section's songs that aren't pinned, in pages of the Quick Picks size
/// that wrap side by side.
fn quick_picks<'a>(
    covers: &'a Covers,
    items: &'a [YTItem],
    pins: &'a [SongItem],
    playing: Option<&str>,
    size: QuickPicksSize,
    side: f32,
) -> Option<Element<'a, Message>> {
    let pinned: HashSet<&str> = pins.iter().map(|song| song.video_id.as_str()).collect();
    let picks = items.iter().filter_map(|item| match item {
        YTItem::Song(song) if !pinned.contains(song.video_id.as_str()) => Some(song),
        _ => None,
    });
    let cards: Vec<(&SongItem, bool)> = pins
        .iter()
        .map(|song| (song, true))
        .chain(picks.map(|song| (song, false)))
        .take(QUICK_PICKS_COUNT)
        .collect();
    if cards.is_empty() {
        return None;
    }
    let queue: Arc<Vec<SongItem>> =
        Arc::new(cards.iter().map(|(song, _)| (*song).clone()).collect());
    let pages = cards
        .chunks(size.per_page())
        .enumerate()
        .map(|(page, cards)| {
            column(
                cards
                    .chunks(size.columns())
                    .enumerate()
                    .map(|(line, cards)| {
                        row(cards.iter().enumerate().map(|(column, (song, is_pinned))| {
                            let index = page * size.per_page() + line * size.columns() + column;
                            let is_playing = playing == Some(song.video_id.as_str());
                            quick_pick(covers, song, *is_pinned, &queue, index, is_playing, side)
                        }))
                        .spacing(PICK_GAP)
                        .into()
                    }),
            )
            .spacing(PICK_GAP)
            .into()
        });
    Some(
        column![
            ui::section_title("Quick Picks"),
            // Pages side by side, as close as the cards inside them, centred.
            container(ui::sideways(Row::with_children(pages).spacing(PICK_GAP)))
                .center_x(Length::Fill),
        ]
        .spacing(14)
        .into(),
    )
}

/// Square cover with the title over a dark fade, and a pin when pinned.
fn quick_pick<'a>(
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
    let mut card = stack![
        art(
            covers,
            song.thumbnail_url.as_deref(),
            side,
            8.0,
            0.0,
            song.is_available()
        ),
        container(caption).align_bottom(side),
    ];
    if is_pinned {
        card = card.push(
            container(ui::icon(icons::PIN, 12.0).style(|_, _| svg::Style {
                color: Some(theme::accent()),
            }))
            .padding(6)
            .align_right(side),
        );
    }
    crate::song_menu::on_right_click(
        ui::clickable(card, Some(Message::PlayQueue(queue.clone(), index)), 0.0),
        song,
        None,
    )
}

/// A cover image tilted by `tilt` radians and faded when unavailable; the
/// placeholder square until it loads.
fn art<'a>(
    covers: &'a Covers,
    url: Option<&str>,
    size: f32,
    radius: f32,
    tilt: f32,
    available: bool,
) -> Element<'a, Message> {
    match url.and_then(|url| covers.get(url)) {
        Some(handle) => image(handle.clone())
            .width(size)
            .height(size)
            .content_fit(ContentFit::Cover)
            .border_radius(radius)
            .rotation(Radians(tilt))
            .opacity(if available { 1.0_f32 } else { 0.4 })
            .into(),
        None => block(size, size, radius, theme::placeholder()),
    }
}

// MARK: - Keep Listening

const KEEP_COVER: f32 = 60.0;
/// The card is frosted glass; this is its glass id.
const KEEP_GLASS: u64 = 15;
const KEEP_CARD_RADIUS: f32 = 18.0;
const KEEP_RADIUS: f32 = 10.0;
const KEEP_PADDING: f32 = 12.0;
/// Room for the tilted covers' corners inside the scroll area.
const TILT_ROOM: f32 = 4.0;
const STACKED_STEP: f32 = 24.0;
const SPREAD_STEP: f32 = 66.0;
const STACKED_LIMIT: usize = 8;
const TILT_DEGREES: f32 = 5.0;
/// How far each layered edge peeks out above a playlist cover.
const KEEP_EDGE_STEP: f32 = 5.0;
/// Room above every cover for a playlist's two layered edges.
const KEEP_LIFT: f32 = 2.0 * KEEP_EDGE_STEP;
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

/// Keep Listening as one card: the title on top, covers fanned in a stack
/// below it, spread out on click. `amount` runs from 0 (stacked) to 1
/// (spread) while the spring moves; `spread` is where it's going.
fn keep_listening<'a>(
    covers: &'a Covers,
    items: &'a [YTItem],
    spread: bool,
    amount: f32,
) -> Element<'a, Message> {
    let toggle = Message::Home(Msg::ToggleKeepListening);
    let trailing: Element<'a, Message> = if spread {
        button(ui::icon(crate::icons::BACK, 16.0).style(|_, _| svg::Style {
            color: Some(theme::secondary()),
        }))
        .padding(6)
        .on_press(toggle.clone())
        .style(|_, status| button::Style {
            background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                .then_some(Background::Color(theme::pressed())),
            border: Border::default().rounded(crate::theme::PILL),
            ..button::Style::default()
        })
        .into()
    } else {
        text("Click to spread")
            .size(13)
            .color(theme::secondary())
            .into()
    };
    let header = row![
        text("Keep Listening")
            .size(20)
            .font(theme::weight(Weight::Bold)),
        Space::new().width(Length::Fill),
        trailing,
    ]
    .align_y(Alignment::Center)
    .height(28);

    // Stacked, the first eight covers overlap and the rest wait under the
    // eighth; spread, every cover has its place. The spring moves between them.
    let stacked = items.len().min(STACKED_LIMIT);
    let at = |index: usize| {
        let folded = index.min(stacked.saturating_sub(1)) as f32 * STACKED_STEP;
        folded + (index as f32 * SPREAD_STEP - folded) * amount
    };
    let width = (at(items.len().saturating_sub(1)) + KEEP_COVER).max(KEEP_COVER);
    let songs = ui::songs_of(items);
    let mut fan = Stack::new().push(Space::new().width(width).height(KEEP_COVER + KEEP_LIFT));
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
        let sign = if index % 2 == 0 { -1.0 } else { 1.0 };
        let tilt = (sign * TILT_DEGREES * (1.0 - amount)).to_radians();
        let mut cover = keep_cover(covers, item, tilt, opacity);
        if spread {
            let open = ui::clickable(cover, ui::open(item, &songs), 0.0);
            cover = match item {
                YTItem::Song(song) => crate::song_menu::on_right_click(open, song, None),
                _ => open,
            };
        }
        fan = fan.push(container(cover).padding(Padding::ZERO.left(at(index))));
    }
    // Edge to edge inside the card, so spread covers scroll under its rounded edge.
    let fan = container(fan).padding([TILT_ROOM, KEEP_PADDING]);
    let covers_row: Element<'a, Message> = if spread {
        ui::sideways(fan)
    } else {
        container(fan).width(Length::Fill).clip(true).into()
    };
    let card = container(
        column![container(header).padding([0.0, KEEP_PADDING]), covers_row]
            .spacing(8.0 - TILT_ROOM),
    )
    .padding(Padding {
        top: KEEP_PADDING,
        bottom: KEEP_PADDING - TILT_ROOM,
        ..Padding::ZERO
    })
    .width(Length::Fill);
    if spread {
        matte(card)
    } else {
        // Stacked, the whole card spreads it.
        let card = button(card)
            .padding(0)
            .on_press(toggle)
            .style(|_, status| button::Style {
                border: Border::default().rounded(KEEP_CARD_RADIUS).width(1).color(
                    if status == button::Status::Hovered {
                        Color {
                            a: 0.2,
                            ..theme::text()
                        }
                    } else {
                        Color::TRANSPARENT
                    },
                ),
                text_color: theme::text(),
                ..button::Style::default()
            });
        matte(card)
    }
}

/// The card's glass, without the bright rim along its edge.
fn matte<'a>(card: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    iced::widget::stack![card.into()]
        .push_under(crate::glass::matte(
            KEEP_GLASS,
            KEEP_CARD_RADIUS,
            theme::glass_tint(),
        ))
        .into()
}

/// One Keep Listening cover, `tilt` radians turned: artists round, playlists
/// with their two layered edges above, every cover ringed in the card's
/// colour so overlapping covers stay apart.
fn keep_cover<'a>(
    covers: &'a Covers,
    item: &YTItem,
    tilt: f32,
    opacity: f32,
) -> Element<'a, Message> {
    let round = matches!(item, YTItem::Artist(_));
    let radius = if round { KEEP_COVER / 2.0 } else { KEEP_RADIUS };
    let art: Element<'a, Message> = match item.thumbnail_url().and_then(|url| covers.get(url)) {
        Some(handle) => image(handle.clone())
            .width(KEEP_COVER)
            .height(KEEP_COVER)
            .content_fit(ContentFit::Cover)
            .border_radius(radius)
            .rotation(Radians(tilt))
            .opacity(opacity)
            .into(),
        None => block(KEEP_COVER, KEEP_COVER, radius, theme::placeholder()),
    };
    let ring = svg(svg::Handle::from_memory(ring(KEEP_COVER, radius, round)))
        .width(KEEP_COVER)
        .height(KEEP_COVER)
        .rotation(Radians(tilt))
        .opacity(opacity);
    let mut layers = Stack::new().push(
        Space::new()
            .width(KEEP_COVER)
            .height(KEEP_COVER + KEEP_LIFT),
    );
    if matches!(item, YTItem::Playlist(_)) {
        layers = layers.push(
            // Nearly the cover's width, so the stack reads at this size.
            ui::playlist_edges(KEEP_COVER, KEEP_EDGE_STEP, 2.5, KEEP_RADIUS)
                .rotation(Radians(tilt))
                .opacity(opacity),
        );
    }
    layers
        .push(container(stack![art, ring]).padding(Padding::ZERO.top(KEEP_LIFT)))
        .into()
}

/// Swift `strokeBorder(cardColor, lineWidth: 2)`: a 2 px ring inside a cover's
/// edge, in the glass card's tint.
fn ring(size: f32, radius: f32, round: bool) -> Vec<u8> {
    let [r, g, b, a] = theme::glass_tint().into_rgba8();
    let colour = format!(
        r#"#{r:02X}{g:02X}{b:02X}" stroke-opacity="{:.2}"#,
        f32::from(a) / 255.0
    );
    let shape = if round {
        format!(
            r#"<circle cx="{c}" cy="{c}" r="{rr}""#,
            c = size / 2.0,
            rr = size / 2.0 - 1.0
        )
    } else {
        format!(
            r#"<rect x="1" y="1" width="{w}" height="{w}" rx="{rx}""#,
            w = size - 2.0,
            rx = radius - 1.0
        )
    };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size} {size}">{shape} fill="none" stroke="{colour}" stroke-width="2"/></svg>"#
    )
    .into_bytes()
}

// MARK: - Podcast shelves

const DIAL_WIDTH: f32 = 150.0;
const DIAL_HEIGHT: f32 = 248.0;
const DIAL_ART: f32 = ui::ART_MEDIUM;
const DIAL_INSET: f32 = 12.0;
const DIAL_PLAY: f32 = 44.0;
/// #FFCF4A.
const NEEDLE: Color = Color::from_rgb(1.0, 0.81, 0.29);

/// A shelf with podcasts: radio-dial tiles for the shows, tiles for the rest.
fn podcasts<'a>(app: &'a App, section: &'a HomeSection) -> Element<'a, Message> {
    let songs = ui::songs_of(section.items());
    let cards = section.items().iter().take(10).map(|item| match item {
        YTItem::Podcast(podcast) => dial(app, podcast),
        item => ui::tile(
            &app.covers,
            item,
            ui::subtitle(item),
            &songs,
            false,
            ui::lifts(section.items()),
        ),
    });
    column![
        ui::section_title(section.display_title()),
        Row::with_children(cards)
            .spacing(20)
            .wrap()
            .vertical_spacing(24),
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
    // The playing tile follows the player; the others show the saved position.
    let progress = if current {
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
    };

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
        tuning_scale(progress.clamp(0.0, 1.0)),
    ];
    let [from, to] = backdrop(show);
    let fill = Linear::new(Radians(2.4))
        .add_stop(0.0, from)
        .add_stop(1.0, to);
    let card = button(
        container(content)
            .padding(DIAL_INSET)
            .width(DIAL_WIDTH)
            .height(DIAL_HEIGHT)
            .style(move |_| container::Style {
                background: Some(Background::Gradient(Gradient::Linear(fill))),
                border: Border::default().rounded(18),
                ..container::Style::default()
            }),
    )
    .padding(0)
    .on_press(Message::Navigate(Route::Podcast(podcast.browse_id.clone())))
    .style(|_, status| button::Style {
        border: Border::default().rounded(18).width(2).color(
            if status == button::Status::Hovered {
                Color {
                    a: 0.35,
                    ..theme::text()
                }
            } else {
                Color::TRANSPARENT
            },
        ),
        text_color: theme::text(),
        ..button::Style::default()
    });
    // Over the card rather than inside its button, so its clicks never open the page.
    let play = button(
        container(
            ui::icon(
                if playing {
                    crate::icons::PAUSE
                } else {
                    crate::icons::PLAY
                },
                18.0,
            )
            .style(|_, _| svg::Style {
                color: Some(theme::background()),
            }),
        )
        .center(DIAL_PLAY),
    )
    .padding(0)
    .on_press(if current {
        Message::TogglePlay
    } else {
        Message::Home(Msg::PlayShow(podcast.browse_id.clone()))
    })
    .style(|_, status| button::Style {
        background: Some(Background::Color(if status == button::Status::Hovered {
            theme::accent_hover()
        } else {
            theme::accent()
        })),
        border: Border::default().rounded(DIAL_PLAY / 2.0),
        ..button::Style::default()
    });
    stack![
        card,
        container(play)
            .padding(DIAL_INSET)
            .align_right(DIAL_WIDTH)
            .align_bottom(DIAL_HEIGHT),
    ]
    .into()
}

/// Red capsule that blinks slowly: one blink every 1.6 s.
fn on_air<'a>() -> Element<'a, Message> {
    let phase = (START.elapsed().as_secs_f32() % 1.6) / 0.8;
    let alpha = 1.0 - 0.65 * if phase < 1.0 { phase } else { 2.0 - phase };
    container(
        text("ON AIR")
            .size(9)
            .font(theme::weight(Weight::Black))
            .color(Color::WHITE),
    )
    .padding([3, 6])
    .style(move |_| container::Style {
        background: Some(Background::Color(Color::from_rgba(1.0, 0.23, 0.19, alpha))),
        border: Border::default().rounded(8),
        ..container::Style::default()
    })
    .into()
}

/// A tick every 7 px, every fifth one full height, with a glowing needle at
/// `progress`; room is left at the right for the play button.
fn tuning_scale<'a>(progress: f32) -> Element<'a, Message> {
    const HEIGHT: f32 = 22.0;
    let width = DIAL_WIDTH - 2.0 * DIAL_INSET - DIAL_PLAY - 10.0;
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

/// The card's two colours: Swift takes them from the artwork; here a palette
/// picked from the show id, so a show keeps its colours.
// ponytail: palette instead of artwork colours; extract them from the cover
// (`ui_image_color_extraction`) if the tiles look too alike.
fn backdrop(show: &str) -> [Color; 2] {
    let index = show.bytes().map(usize::from).sum::<usize>() % theme::PALETTES.len();
    let (first, last) = theme::PALETTES[index];
    let mix = |c: Color, black: f32| {
        Color::from_rgb(
            c.r * (1.0 - black),
            c.g * (1.0 - black),
            c.b * (1.0 - black),
        )
    };
    [mix(first, 0.1), mix(last, 0.45)]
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

/// Home before the first page: chips, Keep Listening, Quick Picks, then card
/// and song shelves, in the order `HomeViewModel` sorts sections.
fn placeholders<'a>(quick_picks: Option<QuickPicksSize>) -> Vec<Element<'a, Message>> {
    let mut sections = Vec::new();
    // Keep Listening folded: the title, then the tilted covers' places.
    let mut fan = Stack::new();
    for index in (0..6).rev() {
        fan = fan.push(
            container(shimmer(KEEP_COVER, KEEP_COVER, 10.0))
                .padding(Padding::ZERO.left(index as f32 * STACKED_STEP)),
        );
    }
    sections.push(ui::glass_hug(
        KEEP_GLASS,
        KEEP_CARD_RADIUS,
        container(column![shimmer(140.0, 22.0, 6.0), container(fan).padding([4, 0])].spacing(10))
            .padding(12)
            .width(Length::Fill),
    ));
    if let Some(size) = quick_picks {
        let grid = column((0..size.rows()).map(|_| {
            row((0..size.columns()).map(|_| shimmer(PICK, PICK, 8.0)))
                .spacing(8)
                .into()
        }))
        .spacing(8);
        sections.push(titled(grid.into()));
    }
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
        return placeholders(None).split_off(1);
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
    use super::{PICK, PICK_GAP, SPREAD_TIME, pick_side, spring};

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

    /// The columns that fit fill the page edge to edge.
    #[test]
    fn quick_picks_fill_the_page() {
        for width in [574.0, 770.0, 1200.0] {
            let side = pick_side(width);
            assert!(side >= PICK);
            let across = ((width + PICK_GAP) / (side + PICK_GAP)).floor();
            let used = across * side + (across - 1.0) * PICK_GAP;
            assert!(width - used < across, "{width}: {used}");
        }
        assert_eq!(pick_side(50.0), PICK);
    }
}
