//! `Trop/Profile/`: the Profile page (account, Woof Recap, badges) and the
//! Recap story, slides that advance every few seconds. `trop::recap`
//! computes the stats and badges.

pub(crate) mod badge_art;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use crate::design::focus::button;
use iced::font::Weight;
use iced::widget::{
    Column, Row, Space, Stack, column, container, mouse_area, opaque, pin, progress_bar, row,
    stack, svg, text,
};
use iced::{
    Alignment, Background, Border, Color, Element, Length, Padding, Point, Rectangle, Size,
    Subscription, Task,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use swiftytube::networking::inner_tube_client::InnerTubeClient;
use trop::library::history_view_model::{HistoryViewModel, RemoteSection};
use trop::recap::badge_tally::{BadgeKind, RecapBadge, grouped};
use trop::recap::recap_service::{self as recap, Interval, RecapSong, RecapStats};
use trop::settings::settings_store::SettingsStore;

use crate::account::tv;
use crate::badge_art::art;
use crate::picture::{self, Painter};
use crate::services::{Artwork, Services};
use crate::stickers::{Art, missing, sticker};
use crate::woof_look::{
    self, CutOut, PUP_ASPECT, blend as mix, fitting, hex, lowered, standing_pup, sticker_label,
    turned,
};
use crate::{Message, Session, frame, settings, share_card, stickers, theme, ui};
use swiftytube::auth::account_info::AccountInfo;
use swiftytube::auth::profile_storage::{Registry, SavedProfile};
use trop::player::player_controller::MpvDeck;

/// How big the account's photo is on its page.
pub(crate) const PHOTO: f32 = 96.0;
const SLIDE_SECONDS: f32 = 4.0;
const TICK_MS: u64 = 50;
const CARD_WIDTH: f32 = 402.0;
const CARD_HEIGHT: f32 = 740.0;
const SIDE_PADDING: f32 = 24.0;
const SLIDE_WIDTH: f32 = CARD_WIDTH - SIDE_PADDING * 2.0;
/// Space round the story in its window.
const CARD_MARGIN: f32 = 20.0;
const SHARE_SIZE: Size = Size::new(360.0, 640.0);

/// A slide's colours: its ground, the text on it, softer text, and bars.
#[derive(Clone, Copy)]
struct Look {
    ground: Color,
    ink: Color,
    soft: Color,
    bar: Color,
}

/// The month's label and the biggest week, the same in light and dark.
const LABEL: Color = hex(0xffe23a);
const BEST: Color = hex(0x1f4fd8);
const PAPER: Color = hex(0xfdfdfb);
const PAPER_INK: Color = hex(0x1a1b20);
const PAPER_SOFT: Color = hex(0x4a4c55);
/// How far the recap paper leans, in degrees.
const TURN: f32 = -1.5;
/// The recap paper's label and value sizes, and the step between its rows.
const TEXT: f32 = 17.0;
const VALUE: f32 = 20.0;
const STEP: f32 = 54.0;
const PADDING: Size = Size::new(22.0, 32.0);

/// When a slide's last part has come in, in seconds.
const ENTRANCE: f32 = 4.0;
/// How long a slide's ground takes to become the next one's.
const FADE: f32 = 0.35;

#[derive(Default)]
pub struct Profile {
    /// Last month, while its card is on Home.
    home_card: Option<Interval>,
    /// Home checked for the card in this run.
    home_checked: bool,
    badges: Vec<RecapBadge>,
    last_month: Option<Interval>,
    shows_all: bool,
    selected: Option<BadgeKind>,
    /// Sign Out was clicked and asks first.
    pub asks_sign_out: bool,
    tv: tv::State,
    story: Option<Story>,
    /// The Recap paused the song that was playing; Close plays it again.
    pub paused_music: bool,
}

struct Story {
    interval: Interval,
    month: String,
    /// `None` while it loads.
    stats: Option<Option<RecapStats>>,
    /// YouTube Music's history couldn't be read, so its plays aren't counted.
    partial: bool,
    artwork: Option<Artwork>,
    slide: usize,
    /// When the slide came on screen, and the one before it.
    shown_at: Instant,
    last_slide: usize,
    /// Every part is in, even if the slide came on screen only just now.
    entered: bool,
    /// 0...1 through the slide on screen.
    progress: f32,
    paused: bool,
    cursor_x: f32,
    saving: bool,
    saved: Option<Result<PathBuf, String>>,
    /// The month's top song, playing under the slides. Dropped, it stops.
    music: Option<MpvDeck>,
    /// Plays the soft tick of each new slide.
    ticks: Option<MpvDeck>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slide {
    Intro,
    Time,
    Artist,
    Song,
    Badges,
    Summary,
}

#[derive(Debug, Clone)]
pub enum Msg {
    HomeCard(Option<Interval>),
    Loaded(Vec<RecapBadge>, Option<Interval>),
    ShowAll(bool),
    Select(Option<BadgeKind>),
    AskSignOut(bool),
    Tv(tv::Msg),
    Open(Interval),
    /// The stats, and whether YouTube Music's history is missing from them.
    StatsLoaded(Interval, Option<RecapStats>, bool),
    ArtworkLoaded(Interval, Option<Artwork>),
    Tick,
    Cursor(Point),
    Press,
    Next,
    Previous,
    Pause,
    Replay,
    Close,
    Save,
    Saved(Result<PathBuf, String>),
    /// The top song's stream, for the music under the slides.
    MusicFound(Interval, Option<String>),
}

/// What the page needs from the app.
pub struct Cx {
    pub services: Arc<Services>,
    pub signed_in: bool,
    /// A podcast speed other than 1× was picked (Time Bender).
    pub time_bent: bool,
}

impl Profile {
    /// Profile opened, or a recap closed: badges, and whether last month has a recap.
    pub fn enter(&mut self, cx: &Cx) -> Task<Message> {
        // Dev aid: WOOF_SIGN_OUT=1 asks as if Sign Out was clicked.
        self.asks_sign_out = std::env::var("WOOF_SIGN_OUT").is_ok();
        let db = cx.services.db.clone();
        let time_bent = cx.time_bent;
        let last = recap::last_month(Timestamp::now(), &TimeZone::system());
        let found = has_history(cx, last);
        Task::perform(
            async move {
                let badges = tokio::task::spawn_blocking(move || {
                    recap::lifetime_badges(&db, time_bent, &TimeZone::system())
                })
                .await
                .unwrap_or_default();
                (badges, found.await.then_some(last))
            },
            |(badges, last)| Message::Profile(Msg::Loaded(badges, last)),
        )
    }

    /// Swift `RecapHomeCard`: in the first week of a month, Home shows last
    /// month's recap when it has history and ✕ did not hide it.
    pub fn enter_home(&mut self, cx: &Cx, prefs: &SettingsStore) -> Task<Message> {
        let tz = TimeZone::system();
        let now = Timestamp::now();
        let last = recap::last_month(now, &tz);
        let in_window = now.to_zoned(tz.clone()).day() <= HOME_CARD_DAYS
            || std::env::var("WOOF_RECAP_CARD").is_ok();
        if self.home_checked
            || !in_window
            || !prefs.track_play_history
            || prefs.recap_dismissed_month == month_key(last, &tz)
        {
            return Task::none();
        }
        self.home_checked = true;
        Task::perform(has_history(cx, last), move |found| {
            Message::Profile(Msg::HomeCard(found.then_some(last)))
        })
    }

    /// The card, unless ✕ hid it or play history is off.
    pub fn home_card(&self, prefs: &SettingsStore) -> Option<Element<'_, Message>> {
        let interval = self.home_card?;
        let tz = TimeZone::system();
        let key = month_key(interval, &tz);
        if !prefs.track_play_history || prefs.recap_dismissed_month == key {
            return None;
        }
        let month = recap::month_name(interval, &tz);
        let mut hidden = prefs.clone();
        hidden.recap_dismissed_month = key;
        let look = woof_look::look();
        let (ground, ink) = (look.ground, look.ink);
        let body = column![
            text(format!("Your {month} recap is ready"))
                .size(21)
                .font(theme::BRICOLAGE),
            text("Your time, top song and new badges").size(15),
        ]
        .spacing(4);
        let card = button(
            container(body)
                .height(HOME_CARD_HEIGHT)
                .align_y(Alignment::Center),
        )
        .padding(Padding {
            left: HOME_PUP_WIDTH + 12.0,
            right: 48.0,
            ..Padding::ZERO
        })
        .width(Length::Fill)
        .on_press(Message::Profile(Msg::Open(interval)))
        .style(move |_, status| button::Style {
            background: Some(Background::Color(match status {
                button::Status::Hovered | button::Status::Pressed => mix(ground, ink, 0.08),
                _ => ground,
            })),
            border: Border::default().rounded(HOME_CARD_RADIUS),
            text_color: ink,
            ..button::Style::default()
        });
        let pup = home_pup();
        let close = home_close(ink, hidden);
        Some(
            stack![
                card,
                pup,
                container(close).width(Length::Fill).align_x(Alignment::End)
            ]
            .into(),
        )
    }

    pub fn update(&mut self, message: Msg, cx: &Cx) -> Task<Message> {
        match message {
            message @ (Msg::HomeCard(..)
            | Msg::Loaded(..)
            | Msg::ShowAll(..)
            | Msg::Select(..)
            | Msg::AskSignOut(..)) => self.update_home_card(message),
            Msg::Tv(message) => self.tv.update(message),
            message @ Msg::Open(..) => self.update_open(message, cx),
            message @ Msg::StatsLoaded(..) => self.update_stats_loaded(message, cx),
            message @ (Msg::MusicFound(..)
            | Msg::ArtworkLoaded(..)
            | Msg::Tick
            | Msg::Cursor(..)) => self.update_music_found(message, cx),
            message @ (Msg::Press
            | Msg::Next
            | Msg::Previous
            | Msg::Pause
            | Msg::Replay
            | Msg::Close) => self.update_press(message, cx),
            message @ (Msg::Save | Msg::Saved(..)) => self.update_save(message),
        }
    }

    fn update_home_card(&mut self, message: Msg) -> Task<Message> {
        match message {
            Msg::HomeCard(interval) => {
                self.home_card = interval;
                Task::none()
            }
            Msg::Loaded(badges, last) => {
                self.badges = badges;
                self.last_month = last;
                Task::none()
            }
            Msg::ShowAll(all) => {
                self.shows_all = all;
                Task::none()
            }
            Msg::Select(kind) => {
                self.selected = kind;
                Task::none()
            }
            Msg::AskSignOut(asks) => {
                self.asks_sign_out = asks;
                Task::none()
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }

    fn update_open(&mut self, message: Msg, cx: &Cx) -> Task<Message> {
        match message {
            Msg::Open(interval) => {
                self.story = Some(Story {
                    interval,
                    month: recap::month_name(interval, &TimeZone::system()),
                    stats: None,
                    partial: false,
                    artwork: None,
                    slide: 0,
                    shown_at: Instant::now(),
                    entered: false,
                    last_slide: 0,
                    progress: 0.0,
                    paused: false,
                    cursor_x: CARD_WIDTH,
                    saving: false,
                    saved: None,
                    music: None,
                    ticks: cx.services.player.as_ref().and_then(|p| p.lone_deck().ok()),
                });
                let db = cx.services.db.clone();
                let client = cx.services.client.clone();
                let (signed_in, time_bent) = (cx.signed_in, cx.time_bent);
                Task::perform(
                    async move {
                        let tz = TimeZone::system();
                        let remote = youtube_history(client, signed_in).await;
                        let partial = remote.is_none();
                        let remote = remote.unwrap_or_default();
                        let plays = recap::remote_plays(&remote, interval, Timestamp::now(), &tz);
                        let stats = tokio::task::spawn_blocking(move || {
                            recap::compute(&db, &plays, interval, time_bent, &tz)
                                .inspect_err(|error| log::error!("Recap failed: {error}"))
                                .ok()
                        })
                        .await;
                        (stats.ok().flatten(), partial)
                    },
                    move |(stats, partial)| {
                        Message::Profile(Msg::StatsLoaded(interval, stats, partial))
                    },
                )
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }

    fn update_stats_loaded(&mut self, message: Msg, cx: &Cx) -> Task<Message> {
        match message {
            Msg::StatsLoaded(interval, stats, partial) => {
                let Some(story) = self.story.as_mut().filter(|s| s.interval == interval) else {
                    return Task::none();
                };
                let cover = stats.as_ref().and_then(|stats| {
                    stats
                        .top_song
                        .as_ref()
                        .and_then(|s| s.thumbnail_url.clone())
                });
                let artists = stats.iter().flat_map(|stats| &stats.top_artists);
                let pictures = artists.filter_map(|a| a.thumbnail_url.clone()).collect();
                story.stats = Some(stats);
                story.partial = partial;
                story.shown_at = Instant::now();
                let artwork = match cover {
                    Some(url) => Task::perform(cx.services.clone().artwork(url), move |art| {
                        Message::Profile(Msg::ArtworkLoaded(interval, art))
                    }),
                    None => Task::none(),
                };
                let top = story
                    .stats
                    .as_ref()
                    .and_then(|stats| stats.as_ref()?.top_song.clone());
                let music = match top {
                    Some(song) => {
                        Task::perform(cx.services.clone().resolve(song.id), move |found| {
                            Message::Profile(Msg::MusicFound(
                                interval,
                                found.ok().map(|(url, _)| url),
                            ))
                        })
                    }
                    None => Task::none(),
                };
                Task::batch([artwork, music, Task::done(Message::FetchCovers(pictures))])
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }

    fn update_music_found(&mut self, message: Msg, cx: &Cx) -> Task<Message> {
        match message {
            Msg::MusicFound(interval, url) => {
                let Some(story) = self.story.as_mut().filter(|s| s.interval == interval) else {
                    return Task::none();
                };
                let (Some(url), Some(player)) = (url, &cx.services.player) else {
                    return Task::none();
                };
                let Ok(deck) = player.lone_deck() else {
                    return Task::none();
                };
                // ponytail: a third of the way in stands for the chorus; the
                // track analyzer could find the real one if this misses often.
                let started = [("volume", "0"), ("start", "33%"), ("loop-file", "inf")]
                    .into_iter()
                    .all(|(name, value)| deck.set(name, value).is_ok());
                if !started || deck.command("loadfile", &[&url, "replace"]).is_err() {
                    return Task::none();
                }
                let _ = deck.set("pause", if story.paused { "yes" } else { "no" });
                story.music = Some(deck.clone());
                let loudest = MUSIC_VOLUME * player.volume();
                Task::perform(fade_in(deck, loudest), |_| ()).discard()
            }
            Msg::ArtworkLoaded(interval, artwork) => {
                if let Some(story) = self.story.as_mut().filter(|s| s.interval == interval) {
                    story.artwork = artwork;
                }
                Task::none()
            }
            Msg::Tick => {
                if let Some(story) = &mut self.story {
                    story.progress += TICK_MS as f32 / 1000.0 / SLIDE_SECONDS;
                    if story.progress >= 1.0 {
                        story.step(1);
                    }
                }
                Task::none()
            }
            Msg::Cursor(point) => {
                if let Some(story) = &mut self.story {
                    story.cursor_x = point.x;
                }
                Task::none()
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }

    fn update_press(&mut self, message: Msg, cx: &Cx) -> Task<Message> {
        match message {
            // Swift: a tap on the left third goes back, anywhere else forward.
            Msg::Press => {
                if let Some(story) = &mut self.story {
                    let back = story.cursor_x < CARD_WIDTH / 3.0;
                    story.step(if back { -1 } else { 1 });
                }
                Task::none()
            }
            Msg::Next | Msg::Previous => {
                if let Some(story) = &mut self.story {
                    story.step(if matches!(message, Msg::Next) { 1 } else { -1 });
                }
                Task::none()
            }
            Msg::Pause => {
                if let Some(story) = &mut self.story {
                    story.paused = !story.paused;
                    if let Some(music) = &story.music {
                        let _ = music.set("pause", if story.paused { "yes" } else { "no" });
                    }
                    // Paused, every part is in. They don't come in again after it.
                    story.entered = true;
                }
                Task::none()
            }
            Msg::Replay => {
                if let Some(story) = &mut self.story {
                    story.show(0);
                    story.progress = 0.0;
                    story.saved = None;
                }
                Task::none()
            }
            Msg::Close => {
                self.selected = None;
                if self.story.take().is_some() {
                    // Badges may have changed while the recap was open.
                    return self.enter(cx);
                }
                Task::none()
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }

    fn update_save(&mut self, message: Msg) -> Task<Message> {
        match message {
            Msg::Save => {
                let Some(story) = &mut self.story else {
                    return Task::none();
                };
                let Some(Some(stats)) = story.stats.clone().filter(|_| !story.saving) else {
                    return Task::none();
                };
                story.saving = true;
                story.saved = None;
                let (month, cover) = (story.month.clone(), story.artwork.clone());
                Task::perform(
                    tokio::task::spawn_blocking(move || {
                        let mut painter = Painter::new(cover.iter().map(|cover| &cover.image))?;
                        let card = share_card(&stats, &month, cover.as_ref());
                        let picture = painter.draw(card, SHARE_SIZE);
                        picture::save(&picture, &format!("Woof Recap {month}"))
                    }),
                    |saved| {
                        let saved = saved.unwrap_or_else(|error| Err(error.to_string()));
                        Message::Profile(Msg::Saved(saved))
                    },
                )
            }
            Msg::Saved(result) => {
                if let Some(story) = &mut self.story {
                    story.saving = false;
                    story.saved = Some(result);
                }
                Task::none()
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }

    /// Escape closes the badge or the story.
    pub fn is_open(&self) -> bool {
        self.story.is_some() || self.selected.is_some()
    }

    /// A slide's parts are still coming in.
    pub fn moving(&self) -> bool {
        self.story
            .as_ref()
            .is_some_and(|story| story.stats.is_some() && story.time() < ENTRANCE)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let running = self.story.as_ref().is_some_and(|story| {
            !story.paused && story.slides().len() > story.slide + 1 && story.stats.is_some()
        });
        if running {
            iced::time::every(std::time::Duration::from_millis(TICK_MS))
                .map(|_| Message::Profile(Msg::Tick))
        } else {
            Subscription::none()
        }
    }

    /// The Profile page.
    pub fn view<'a>(
        &'a self,
        covers: &'a ui::Covers,
        session: &'a Session,
        track_history: bool,
        profiles: &'a Registry,
        changing: bool,
        sync: &'a crate::sync::sync::State,
    ) -> Element<'a, Message> {
        let (name, photo, signed_in) = match session {
            Session::SignedIn(Some(Ok(info))) => {
                (info.name.as_str(), info.thumbnail_url.as_deref(), true)
            }
            Session::SignedIn(_) => ("Signed in", None, true),
            _ => ("Not Signed In", None, false),
        };
        let details = match session {
            Session::SignedIn(Some(Ok(info))) => Some(info),
            _ => None,
        };
        let avatar = avatar(covers, photo, signed_in);
        let handle = match details {
            Some(info) => info.channel_handle.as_deref(),
            None if signed_in => None,
            None => Some("Recap and badges use this computer's history"),
        };
        let header = column![
            avatar,
            text(name).size(22).font(theme::weight(Weight::Bold)),
        ]
        .push(handle.map(|line| text(line).size(14).color(theme::secondary())))
        .spacing(10)
        .align_x(Alignment::Center)
        .width(Length::Fill);

        let account = account(details, signed_in);
        let sign_out = signed_in.then(|| self.sign_out());
        let accounts = accounts(covers, profiles, signed_in, changing);
        let recap_section = self.recap_section(track_history);
        let badges = self.badges_section();

        let synced = column![
            Space::new().height(32),
            ui::section_title("Sync"),
            Space::new().height(12),
            sync.card(),
        ];
        let diagnostics = column![
            Space::new().height(24),
            settings::group(vec![settings::diagnostics_row()]),
        ];

        column![header, account, Space::new().height(32), recap_section]
            .push(badges)
            .push(synced)
            .push(accounts)
            .push(sign_out)
            .push(self.tv.card())
            .push(diagnostics)
            .into()
    }

    /// The Sign Out row, or its confirmation.
    fn sign_out<'a>(&self) -> Element<'a, Message> {
        let row: Element<'a, Message> = if self.asks_sign_out {
            // The sentence wraps beside the buttons in a narrow window.
            row![
                column![
                    text("Sign out of this account?").size(15),
                    text(
                        "Its library and downloads stay on this computer for when you sign back in."
                    )
                    .size(13)
                    .color(theme::secondary()),
                ]
                .spacing(4)
                .width(Length::Fill),
                crate::playlist_edit::danger_button("Sign Out", Message::SignOut),
                ui::pill_button("Cancel", Message::Profile(Msg::AskSignOut(false))),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .padding([14, 18])
            .into()
        } else {
            row_button(
                text("Sign Out")
                    .size(15)
                    .color(theme::readable(theme::CLOSE))
                    .into(),
                Some(Message::Profile(Msg::AskSignOut(true))),
            )
        };
        column![Space::new().height(24), settings::group(vec![row])].into()
    }

    /// Woof Recap: this month's and last month's recap rows.
    fn recap_section<'a>(&self, track_history: bool) -> Column<'a, Message> {
        let tz = TimeZone::system();
        let now = Timestamp::now();
        let open = |interval| track_history.then_some(Message::Profile(Msg::Open(interval)));
        let mut recaps = vec![recap_row(
            CALENDAR,
            "This Month's Recap".to_owned(),
            open(recap::month_to_date(now, &tz)),
        )];
        if let Some(last) = self.last_month {
            recaps.push(recap_row(
                CALENDAR,
                format!("{} Recap", recap::month_name(last, &tz)),
                open(last),
            ));
        }
        let mut recap_section = column![
            ui::section_title("Woof Recap"),
            Space::new().height(12),
            settings::group(recaps)
        ];
        if !track_history {
            recap_section = recap_section.push(
                container(settings::caption(
                    "Turn on Track Play History in Settings to build your recap.",
                ))
                .padding([8, 18]),
            );
        }
        recap_section
    }

    /// The badge grid with its Show All button.
    fn badges_section(&self) -> Option<Column<'_, Message>> {
        let shown = if self.shows_all {
            &self.badges[..]
        } else {
            &self.badges[..FIRST_BADGES.min(self.badges.len())]
        };
        let rows = shown.chunks(BADGE_COLUMNS).map(|badges| {
            let tiles = badges.iter().map(|badge| {
                button(badge_tile(badge))
                    .padding([8, 0])
                    .on_press(Message::Profile(Msg::Select(Some(badge.kind))))
                    .style(|_, status| button::Style {
                        background: (status == button::Status::Hovered)
                            .then_some(Background::Color(theme::hover())),
                        border: Border::default().rounded(16),
                        text_color: theme::text(),
                        ..button::Style::default()
                    })
                    .into()
            });
            row(tiles).spacing(BADGE_SPACING).into()
        });
        let unlocked = self.badges.iter().filter(|b| b.is_unlocked).count();
        (!self.badges.is_empty()).then(|| {
            let more = if self.shows_all {
                "Show Fewer Badges".to_owned()
            } else {
                format!("Show All {} Badges", self.badges.len())
            };
            column![
                Space::new().height(32),
                ui::section_title(format!("Badges, {unlocked} of {}", self.badges.len())),
                Space::new().height(16),
                container(column(rows).spacing(10)).center_x(Length::Fill),
                Space::new().height(16),
                container(
                    button(text(more).size(15).font(theme::weight(Weight::Semibold)))
                        .padding([8, 16])
                        .on_press(Message::Profile(Msg::ShowAll(!self.shows_all)))
                        .style(|_, status| button::Style {
                            background: (status == button::Status::Hovered)
                                .then_some(Background::Color(theme::hover())),
                            border: Border::default().rounded(theme::PILL),
                            text_color: theme::accent_text(),
                            ..button::Style::default()
                        })
                )
                .center_x(Length::Fill),
                Space::new().height(12),
                settings::caption("Badges come from what this account played on this computer."),
            ]
        })
    }

    /// The badge sheet or the story, over everything.
    pub fn overlay<'a>(
        &'a self,
        covers: &'a ui::Covers,
        window: Size,
    ) -> Option<Element<'a, Message>> {
        let (body, dim) = match (&self.story, self.selected) {
            (Some(story), _) => (story.view(covers, window), 0.85),
            (None, Some(kind)) => {
                let badge = self.badges.iter().find(|b| b.kind == kind)?;
                (badge_detail(badge), 0.6)
            }
            (None, None) => return None,
        };
        let scrim = mouse_area(
            container(Space::new())
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(Color {
                        a: dim,
                        ..Color::BLACK
                    })),
                    ..container::Style::default()
                }),
        )
        .on_press(Message::Profile(Msg::Close));
        Some(opaque(stack![
            scrim,
            container(opaque(body))
                .center(Length::Fill)
                .padding(CARD_MARGIN)
        ]))
    }
}

/// Days at the start of a month that the Home card shows.
const HOME_CARD_DAYS: i8 = 7;
const HOME_CARD_HEIGHT: f32 = 132.0;
const HOME_CARD_RADIUS: f32 = 22.0;
const HOME_PUP_WIDTH: f32 = 126.0;

const BADGE_COLUMNS: usize = 4;
/// Three rows, so the accounts under them stay close.
const FIRST_BADGES: usize = BADGE_COLUMNS * 3;
const BADGE_WIDTH: f32 = 132.0;
const BADGE_SPACING: f32 = 6.0;

/// "2026-9": Swift's key for the recap month.
fn month_key(interval: Interval, tz: &TimeZone) -> String {
    let date = interval.start.to_zoned(tz.clone()).date();
    format!("{}-{}", date.year(), date.month())
}

/// Swift `RecapService.hasHistory`: anything played in `interval`, by this
/// app or in the account's YouTube Music history.
fn has_history(cx: &Cx, interval: Interval) -> impl Future<Output = bool> + use<> {
    let db = cx.services.db.clone();
    let client = cx.services.client.clone();
    let signed_in = cx.signed_in;
    async move {
        let local = tokio::task::spawn_blocking(move || recap::has_local_history(&db, interval))
            .await
            .unwrap_or(false);
        local || {
            let sections = youtube_history(client, signed_in).await.unwrap_or_default();
            let tz = TimeZone::system();
            !recap::remote_plays(&sections, interval, Timestamp::now(), &tz).is_empty()
        }
    }
}

/// The account's YouTube Music history, empty when signed out. `None` when it
/// couldn't be read.
async fn youtube_history(
    client: Arc<InnerTubeClient>,
    signed_in: bool,
) -> Option<Vec<RemoteSection>> {
    if !signed_in {
        return Some(Vec::new());
    }
    HistoryViewModel::read_remote(client)
        .await
        .inspect_err(|error| log::warn!("Recap has no YouTube Music history: {error}"))
        .ok()
}

/// Dev aid: WOOF_RECAP=this|last opens that month's recap once the session is
/// back; WOOF_RECAP_SLIDE=n pauses it on slide n.
pub fn dev_open() -> Task<Message> {
    let tz = TimeZone::system();
    let now = Timestamp::now();
    let interval = match std::env::var("WOOF_RECAP").as_deref() {
        Ok("this") => recap::month_to_date(now, &tz),
        Ok("last") => recap::last_month(now, &tz),
        _ => return Task::none(),
    };
    let slide: usize = std::env::var("WOOF_RECAP_SLIDE")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    let then: Vec<Message> = (0..slide).map(|_| Message::Profile(Msg::Next)).collect();
    Task::future(tokio::time::sleep(std::time::Duration::from_secs(2)))
        .then(move |_| {
            Task::done(Message::Profile(Msg::Open(interval)))
                .chain(Task::done(Message::Profile(Msg::Pause)))
        })
        .chain(
            Task::future(tokio::time::sleep(std::time::Duration::from_secs(8)))
                .then(move |_| Task::batch(then.clone().into_iter().map(Task::done))),
        )
}

impl Story {
    fn slides(&self) -> Vec<Slide> {
        let Some(Some(stats)) = &self.stats else {
            return Vec::new();
        };
        if stats.is_empty() {
            return Vec::new();
        }
        let mut list = vec![Slide::Intro, Slide::Time];
        if !stats.top_artists.is_empty() {
            list.push(Slide::Artist);
        }
        if stats.top_song.is_some() {
            list.push(Slide::Song);
        }
        // The shelf only gets a slide when the month unlocked something.
        if !stats.new_badges.is_empty() {
            list.push(Slide::Badges);
        }
        list.push(Slide::Summary);
        list
    }

    fn step(&mut self, by: i32) {
        let last = self.slides().len().saturating_sub(1);
        let next = (self.slide as i32 + by).clamp(0, last as i32) as usize;
        if next != self.slide || by < 0 {
            self.progress = 0.0;
            self.show(next);
        } else {
            self.progress = 1.0;
        }
    }

    fn show(&mut self, slide: usize) {
        self.last_slide = self.slide;
        self.slide = slide;
        self.shown_at = Instant::now();
        self.entered = false;
        if let (Some(ticks), Some(tick)) = (&self.ticks, tick_file()) {
            let _ = ticks.command("loadfile", &[&tick.to_string_lossy(), "replace"]);
        }
    }

    /// Seconds since the slide came on screen.
    fn time(&self) -> f32 {
        self.shown_at.elapsed().as_secs_f32()
    }

    fn view<'a>(&'a self, covers: &'a ui::Covers, window: Size) -> Element<'a, Message> {
        let slides = self.slides();
        let look_of = |slide: usize| slides.get(slide).map_or(Look::mint(), Slide::look);
        let look = look_of(self.slide);
        // A lower window shrinks the whole story.
        let height = (window.height - CARD_MARGIN * 2.0).clamp(1.0, CARD_HEIGHT);
        let page = Page {
            scale: height / CARD_HEIGHT,
            // Paused, the parts would stop part way.
            time: if self.paused || self.entered {
                ENTRANCE
            } else {
                self.time()
            },
            look,
        };
        let stats = match &self.stats {
            Some(Some(stats)) if !stats.is_empty() => Some(stats),
            _ => None,
        };
        let mut layers = stack![Space::new().width(Length::Fill).height(Length::Fill)];
        match (stats, slides.get(self.slide)) {
            (Some(stats), Some(&slide)) => {
                layers = self.slide_layers(layers, page, stats, slide, covers);
            }
            _ if self.stats.is_none() => {
                layers = layers.push(
                    container(text("Loading…").size(17).color(look.ink)).center(Length::Fill),
                );
            }
            _ => layers = layers.push(self.empty(page)),
        }
        layers = layers.push(self.chrome(slides.len(), look));
        let faded = (page.time / FADE).min(1.0);
        let ground = mix(look_of(self.last_slide).ground, look.ground, faded);
        container(layers)
            .width(page.s(CARD_WIDTH))
            .height(height)
            .clip(true)
            .style(move |_| container::Style {
                background: Some(Background::Color(ground)),
                border: Border::default().rounded(24),
                text_color: Some(look.ink),
                ..container::Style::default()
            })
            .into()
    }

    /// One slide of the story, with the tap area and, last, the summary buttons.
    fn slide_layers<'a>(
        &'a self,
        mut layers: Stack<'a, Message>,
        page: Page,
        stats: &'a RecapStats,
        slide: Slide,
        covers: &'a ui::Covers,
    ) -> Stack<'a, Message> {
        let cover = self.artwork.as_ref();
        let content = match slide {
            Slide::Intro => intro(page, &self.month),
            Slide::Time => time_slide(page, stats, self.partial),
            Slide::Artist => artist(page, stats, covers),
            Slide::Song => song(page, stats, cover),
            Slide::Badges => badges_slide(page, stats, &self.month),
            Slide::Summary => summary(page, stats, &self.month),
        };
        layers = layers
            .push(
                container(content)
                    .padding(Padding {
                        top: page.s(96.0),
                        left: page.s(SIDE_PADDING),
                        right: page.s(SIDE_PADDING),
                        bottom: page.s(16.0),
                    })
                    .width(Length::Fill)
                    .height(Length::Fill),
            )
            .push(
                mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
                    .on_move(|point| Message::Profile(Msg::Cursor(point)))
                    .on_press(Message::Profile(Msg::Press)),
            );
        if slide == Slide::Summary {
            layers = layers.push(
                container(self.summary_buttons(page.look))
                    .padding([16.0, page.s(SIDE_PADDING)])
                    .height(Length::Fill)
                    .align_y(Alignment::End),
            );
        }
        layers
    }

    /// Loading failed or there is nothing to show yet.
    fn empty<'a>(&self, page: Page) -> Element<'a, Message> {
        let (title, line) = if matches!(self.stats, Some(None)) {
            ("The recap didn’t open", "Close it and try again.")
        } else if self.partial {
            ("Your history didn’t load", "Close it and try again.")
        } else {
            ("Nothing to sniff yet", "Play some music and come back.")
        };
        let still = Page {
            time: ENTRANCE,
            ..page
        };
        container(
            column![
                standing_pup(page.s(220.0 * PUP_ASPECT), 1.0),
                still.title(title, 27.0, 1, 0.0),
                still.body(line.to_owned(), 0.0),
            ]
            .spacing(12)
            .align_x(Alignment::Center),
        )
        .center(Length::Fill)
        .into()
    }

    /// The slide bars, the title and the close button.
    fn chrome(&self, count: usize, look: Look) -> Element<'_, Message> {
        let ink = look.ink;
        let bars = row((0..count).map(|i| {
            let fill = match i.cmp(&self.slide) {
                std::cmp::Ordering::Less => 1.0,
                std::cmp::Ordering::Equal => self.progress.min(1.0),
                std::cmp::Ordering::Greater => 0.0,
            };
            progress_bar(0.0..=1.0, fill)
                .girth(4)
                .style(move |_| progress_bar::Style {
                    background: Background::Color(Color { a: 0.24, ..ink }),
                    bar: Background::Color(ink),
                    border: Border::default().rounded(2),
                })
                .into()
        }))
        .spacing(4)
        .padding(Padding::ZERO.right(8));
        let mut top = row![
            text("Woof Recap")
                .size(15)
                .font(theme::weight(Weight::Semibold))
                .width(Length::Fill),
        ]
        .align_y(Alignment::Center)
        .spacing(4);
        if count > 1 {
            let icon = if self.paused { PLAY } else { PAUSE };
            top = top.push(chrome_button(icon, ink, Message::Profile(Msg::Pause)));
        }
        top = top.push(chrome_button(CLOSE, ink, Message::Profile(Msg::Close)));
        column![bars, top]
            .spacing(6)
            .padding(Padding {
                top: 12.0,
                left: 16.0,
                right: 8.0,
                bottom: 0.0,
            })
            .width(Length::Fill)
            .into()
    }

    fn summary_buttons(&self, look: Look) -> Element<'_, Message> {
        let face =
            |label: &'static str, icon: &'static [u8], message: Msg, fill: Color, ink: Color| {
                let icon = ui::icon(icon, 16.0).style(move |_, _| svg::Style { color: Some(ink) });
                let label = text(label).size(16).font(theme::weight(Weight::Semibold));
                button(
                    container(row![icon, label].spacing(8).align_y(Alignment::Center))
                        .center_x(Length::Fill),
                )
                .padding([14, 0])
                .width(Length::Fill)
                .on_press(Message::Profile(message))
                .style(move |_, status| button::Style {
                    background: Some(Background::Color(if status == button::Status::Hovered {
                        mix(fill, ink, 0.1)
                    } else {
                        fill
                    })),
                    border: Border::default().rounded(theme::PILL),
                    text_color: ink,
                    ..button::Style::default()
                })
            };
        let replay = mix(look.ground, look.ink, 0.13);
        let mut buttons = column![].spacing(10);
        if let Some(saved) = &self.saved {
            let line = match saved {
                Ok(path) => format!("Saved to {}", path.display()),
                Err(error) => format!("Not saved: {error}"),
            };
            buttons = buttons.push(text(line).size(12).color(look.soft));
        }
        buttons
            .push(
                row![
                    face("Replay", REPLAY, Msg::Replay, replay, look.ink),
                    face(
                        if self.saving {
                            "Saving…"
                        } else {
                            "Save Image"
                        },
                        crate::downloads::downloads::icons::DOWNLOAD,
                        Msg::Save,
                        look.ink,
                        look.ground
                    ),
                ]
                .spacing(10),
            )
            .into()
    }
}

impl Look {
    fn new(light: [u32; 4], dark: [u32; 4]) -> Self {
        let [ground, ink, soft, bar] = if theme::light() { light } else { dark };
        Self {
            ground: hex(ground),
            ink: hex(ink),
            soft: hex(soft),
            bar: hex(bar),
        }
    }

    fn mint() -> Self {
        Self::new(
            [0x52d3a2, 0x04261a, 0x0b4130, 0x0f7a56],
            [0x0b3a2a, 0xf3fff9, 0xb9e3d1, 0x52d3a2],
        )
    }
}

impl Slide {
    fn look(&self) -> Look {
        match self {
            Self::Intro | Self::Summary => Look::mint(),
            // Sun, rose, sky and night.
            Self::Time => Look::new(
                [0xffe23a, 0x1a1b20, 0x4a4110, 0xf09a1a],
                [0x403600, 0xfffbe0, 0xe9dc96, 0xf0a92b],
            ),
            Self::Artist => Look::new(
                [0xffc4d8, 0x4a0f2a, 0x742347, 0xe0457f],
                [0x521535, 0xfff0f6, 0xf5bfd5, 0xff7fae],
            ),
            Self::Song => Look::new(
                [0xbfe4ff, 0x0d2a52, 0x24497a, 0x1f4fd8],
                [0x12365f, 0xeff8ff, 0xb5d6f2, 0x62a6ff],
            ),
            Self::Badges => Look::new(
                [0x23305f, 0xeaf5ff, 0xbccbee, 0x8fa1d0],
                [0x1b2449, 0xeaf5ff, 0xbccbee, 0x8fa1d0],
            ),
        }
    }
}

// MARK: - Entrances

/// How far `content` starts below its place as it fades in.
const RISE: f32 = 14.0;

/// What a slide is drawn with. Its sizes are for a card of `CARD_HEIGHT`.
#[derive(Clone, Copy)]
struct Page {
    scale: f32,
    /// Seconds since the slide came in.
    time: f32,
    look: Look,
}

impl Page {
    fn s(self, size: f32) -> f32 {
        size * self.scale
    }

    /// Fades in on its way up: from 0 to 1.
    fn rise(self, delay: f32) -> f32 {
        let t = ((self.time - delay) / 0.6).clamp(0.0, 1.0);
        1.0 - (1.0 - t).powi(3)
    }

    /// Springs out of nothing, for stickers and bars.
    fn pop(self, delay: f32) -> f32 {
        ui::spring((self.time - delay).max(0.0), 0.5, 0.5)
    }

    fn risen<'a>(
        self,
        content: impl Into<Element<'a, Message>>,
        delay: f32,
    ) -> Element<'a, Message> {
        lowered(content, self.s(RISE) * (1.0 - self.rise(delay)))
    }

    /// Text that rises in.
    fn words(self, line: String, size: f32, ink: Color, delay: f32) -> text::Text<'static> {
        text(line).size(size).color(Color {
            a: self.rise(delay),
            ..ink
        })
    }

    /// A heading. It shrinks before it's cut off.
    fn title(self, line: &str, size: f32, lines: u8, delay: f32) -> Element<'static, Message> {
        self.title_in(line, size, lines, SLIDE_WIDTH, delay)
    }

    fn title_in(
        self,
        line: &str,
        size: f32,
        lines: u8,
        width: f32,
        delay: f32,
    ) -> Element<'static, Message> {
        /// How much of each line words fill when there's more than one.
        const WRAPPED: f32 = 0.8;
        const LEAST: f32 = 0.6;
        let room = match lines {
            1 => width,
            lines => width * f32::from(lines) * WRAPPED,
        };
        let (line, size) = fitting(line, self.s(size), self.s(room), LEAST);
        let title = self
            .words(line, size, self.look.ink, delay)
            .font(theme::BRICOLAGE)
            .line_height(1.1);
        self.risen(title, delay)
    }

    fn body(self, line: String, delay: f32) -> Element<'static, Message> {
        self.risen(self.words(line, self.s(17.0), self.look.soft, delay), delay)
    }

    /// A sticker that pops into a square of `size`.
    fn sticker(self, art: Art, size: f32, degrees: f32, delay: f32) -> Element<'static, Message> {
        let size = self.s(size);
        let shown = size * self.pop(delay);
        let picture: Element<'static, Message> = if shown < 1.0 {
            Space::new().into()
        } else {
            let room = (shown * stickers::ROOM - size).max(0.0) / 2.0;
            woof_look::overhang(sticker(art, shown, degrees), room)
        };
        container(picture).center(Length::Fixed(size)).into()
    }

    fn label(
        self,
        line: &str,
        fill: Color,
        size: f32,
        degrees: f32,
        delay: f32,
    ) -> Element<'static, Message> {
        let (width, size) = (self.s(SLIDE_WIDTH), self.s(size));
        sticker_label(line, fill, size, degrees, width, self.pop(delay))
    }

    /// A cover that grows with a twist and goes a little too far.
    fn cut_out<'a>(self, cut_out: CutOut<'a>, delay: f32) -> Element<'a, Message> {
        let zoom = ui::spring((self.time - delay).max(0.0), 0.8, 0.4);
        if self.time < delay {
            let side = self.s(cut_out.side);
            return Space::new().width(side).height(side).into();
        }
        CutOut {
            side: self.s(cut_out.side),
            radius: self.s(cut_out.radius),
            edge: self.s(cut_out.edge),
            degrees: cut_out.degrees - 10.0 * (1.0 - zoom),
            scale: 0.3 + 0.7 * zoom,
            ..cut_out
        }
        .view()
    }
}

// MARK: - Slides

/// Such as "1 day, 23 hours".
fn time(minutes: i64, units: usize) -> String {
    let parts = [
        (minutes / 1440, "day"),
        (minutes % 1440 / 60, "hour"),
        (minutes % 60, "minute"),
    ];
    let parts: Vec<_> = parts
        .into_iter()
        .filter(|(amount, _)| *amount > 0)
        .take(units)
        .map(|(amount, unit)| count(amount, unit))
        .collect();
    if parts.is_empty() {
        return "0 minutes".to_owned();
    }
    parts.join(", ")
}

/// Such as "7h".
fn short_time(minutes: i64) -> String {
    if minutes >= 60 {
        format!("{}h", minutes / 60)
    } else {
        format!("{minutes}m")
    }
}

fn count(number: i64, word: &str) -> String {
    let plural = if number == 1 { "" } else { "s" };
    format!("{} {word}{plural}", grouped(number))
}

fn intro(page: Page, month: &str) -> Element<'static, Message> {
    const PUP_HEIGHT: f32 = 360.0;
    const PUP_WIDTH: f32 = PUP_HEIGHT * PUP_ASPECT;
    const LEFT: f32 = (SLIDE_WIDTH - PUP_WIDTH) / 2.0;
    // Where each sticker's top left corner goes, round the pup.
    let place = |element, x: f32, y: f32| pin(element).x(page.s(x)).y(page.s(y));
    let pup = stack![
        Space::new()
            .width(page.s(SLIDE_WIDTH))
            .height(page.s(PUP_HEIGHT)),
        place(
            page.risen(standing_pup(page.s(PUP_WIDTH), page.rise(0.2)), 0.2),
            LEFT,
            0.0
        ),
        place(
            page.sticker(art(BadgeKind::BingeListener), 112.0, -12.0, 1.0),
            LEFT - 33.0,
            67.0
        ),
        place(
            page.sticker(stickers::HEART, 92.0, 11.0, 1.2),
            LEFT + PUP_WIDTH - 92.0 + 23.0,
            31.0
        ),
        place(
            page.sticker(art(BadgeKind::PodcastSage), 100.0, 8.0, 1.4),
            LEFT + PUP_WIDTH - 100.0 + 33.0,
            PUP_HEIGHT - 100.0 - 84.0
        ),
    ];
    column![
        page.title("Your month in music", 34.0, 1, 0.1),
        page.label(month, LABEL, 54.0, -5.0, 0.4),
        page.body(
            "The pup kept track. Let’s hear what you played.".into(),
            0.8
        ),
        Space::new().height(Length::Fill),
        pup,
    ]
    .spacing(page.s(22.0))
    .into()
}

fn time_slide(page: Page, stats: &RecapStats, partial: bool) -> Element<'static, Message> {
    const CLOCK: f32 = 92.0;
    let weeks = &stats.weekly_minutes;
    // Too early in the month, there are no weeks to compare.
    let best = (weeks.len() > 1)
        .then(|| (0..weeks.len()).max_by_key(|week| weeks[*week]))
        .flatten();
    let total = stats.total_minutes;
    let mut summary = format!("That’s {} of tail-wagging.", time(total, 2));
    if let Some(best) = best {
        let loudest = time(weeks[best], 1);
        summary += &format!(" Week {} was your loudest, with {loudest}.", best + 1);
    }
    if partial {
        summary = "YouTube Music’s history didn’t load, so some plays are missing. \
                   Close this and try again."
            .to_owned();
    }
    // Counts up for about 1.2 seconds, slower towards the end.
    let left = 1.0 - ((page.time - 0.4) / 1.2).clamp(0.0, 1.0);
    let counted = (total as f32 * (1.0 - left.powi(3))).round() as i64;
    // Its size is for the whole number, so it doesn't change on the way.
    let (_, size) = fitting(&grouped(total), page.s(104.0), page.s(SLIDE_WIDTH), 0.5);
    let chart = match best {
        Some(best) => week_bars(page, weeks, best),
        None => container(page.risen(
            standing_pup(page.s(320.0 * PUP_ASPECT), page.rise(1.8)),
            1.8,
        ))
        .center_x(Length::Fill)
        .into(),
    };
    let slide = column![
        page.title_in("You listened for", 34.0, 1, SLIDE_WIDTH - 84.0, 0.1),
        text(grouped(counted))
            .size(size)
            .font(theme::BRICOLAGE)
            .line_height(1.1),
        page.title(if total == 1 { "minute" } else { "minutes" }, 34.0, 1, 0.4),
        Space::new().height(page.s(12.0)),
        page.body(summary, 1.4),
        Space::new().height(Length::Fill),
        chart,
    ];
    let still = Page {
        time: ENTRANCE,
        ..page
    };
    stack![
        slide,
        pin(still.sticker(stickers::CLOCK, CLOCK, 9.0, 0.0))
            .x(page.s(SLIDE_WIDTH - CLOCK + 10.0))
            .y(page.s(-20.0)),
    ]
    .into()
}

fn week_bars(page: Page, weeks: &[i64], best: usize) -> Element<'static, Message> {
    const HEIGHT: f32 = 200.0;
    const SHORTEST: f32 = 26.0;
    const EDGE: f32 = 5.0;
    const RADIUS: f32 = 13.0;
    const GAP: f32 = 12.0;
    let top = weeks.iter().copied().max().unwrap_or(0).max(1) as f32;
    let gaps = weeks.len().saturating_sub(1) as f32;
    let width = page.s((SLIDE_WIDTH - GAP * gaps) / weeks.len() as f32);
    let bars = weeks.iter().enumerate().map(|(week, &minutes)| {
        let pop = page.pop(1.8 + week as f32 * 0.15);
        let height = page.s((HEIGHT * minutes as f32 / top).max(SHORTEST));
        let fill = if week == best { BEST } else { page.look.bar };
        let size = Size::new(width * pop, height * pop);
        // The same white edge and shadow as a sticker's.
        let room = woof_look::ROOM;
        let mut out = String::new();
        let mut brush = stickers::Brush {
            out: &mut out,
            edge: None,
        };
        let [r, g, b, _] = fill.into_rgba8();
        let edge = page.s(EDGE) * pop;
        let radius = page.s(RADIUS) * pop;
        brush.bar([0.0, 0.0, size.width, size.height, radius + edge], 0xffffff);
        brush.bar(
            [
                edge,
                edge,
                (size.width - edge * 2.0).max(0.0),
                (size.height - edge * 2.0).max(0.0),
                radius,
            ],
            u32::from_be_bytes([0, r, g, b]),
        );
        let full = [
            -room,
            -room,
            size.width + room * 2.0,
            size.height + room * 2.0,
        ];
        let bar = svg(stickers::document(full, Some(1.0), &out))
            .width(full[2])
            .height(full[3]);
        column![
            container(woof_look::overhang(bar, room))
                .center_x(width)
                .center_y(height),
            text(format!("Week {}", week + 1))
                .size(page.s(15.0))
                .font(theme::weight(Weight::Semibold))
                .wrapping(text::Wrapping::None),
        ]
        .spacing(page.s(8.0))
        .align_x(Alignment::Center)
        .into()
    });
    row(bars)
        .spacing(page.s(GAP))
        .align_y(Alignment::End)
        .into()
}

fn artist<'a>(page: Page, stats: &'a RecapStats, covers: &'a ui::Covers) -> Element<'a, Message> {
    const PICTURE: f32 = 204.0;
    let Some(top) = stats.top_artists.first() else {
        return Space::new().into();
    };
    let picture = CutOut {
        picture: top.thumbnail_url.as_ref().and_then(|url| covers.get(url)),
        icon: PERSON,
        side: PICTURE,
        radius: PICTURE / 2.0,
        edge: 10.0,
        degrees: -4.0,
        scale: 1.0,
    };
    let listened = format!("{} over {}", time(top.minutes, 1), count(top.plays, "play"));
    let shown = page.rise(2.0);
    let others = stats.top_artists.iter().enumerate().skip(1);
    let others = column(others.map(|(place, artist)| {
        let picture = if shown > 0.0 {
            ui::cover(
                covers,
                artist.thumbnail_url.as_deref(),
                page.s(40.0),
                page.s(20.0),
            )
        } else {
            Space::new().width(page.s(40.0)).height(page.s(40.0)).into()
        };
        let (ink, soft) = (page.look.ink, page.look.soft);
        row![
            page.words((place + 1).to_string(), page.s(20.0), ink, 2.0)
                .font(theme::BRICOLAGE)
                .width(page.s(18.0)),
            picture,
            page.words(
                ui::fit(&artist.name, page.s(200.0), page.s(17.0)),
                page.s(17.0),
                ink,
                2.0
            )
            .font(theme::weight(Weight::Semibold))
            .width(Length::Fill),
            page.words(short_time(artist.minutes), page.s(17.0), soft, 2.0),
        ]
        .spacing(page.s(12.0))
        .align_y(Alignment::Center)
        .into()
    }))
    .spacing(page.s(14.0));
    column![
        page.title("Your top artist", 34.0, 1, 0.1),
        Space::new().height(page.s(30.0)),
        page.cut_out(picture, 0.3),
        // It sits on the picture's edge.
        container(page.label(&top.name, Color::WHITE, 34.0, 3.0, 1.0))
            .padding(Padding::ZERO.top(page.s(-26.0))),
        Space::new().height(page.s(14.0)),
        page.body(listened, 1.3),
        Space::new().height(Length::Fill),
        page.risen(others, 2.0),
    ]
    .width(Length::Fill)
    .align_x(Alignment::Center)
    .into()
}

fn song_cover(cover: Option<&Artwork>) -> CutOut<'_> {
    CutOut {
        picture: cover.map(|art| &art.image),
        icon: crate::song_menu::icons::NOTE,
        side: 204.0,
        radius: 24.0,
        edge: 8.0,
        degrees: -3.0,
        scale: 1.0,
    }
}

fn song<'a>(page: Page, stats: &'a RecapStats, cover: Option<&'a Artwork>) -> Element<'a, Message> {
    let mut slide = column![page.title("Your top song", 34.0, 1, 0.1)]
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center);
    if let Some(song) = &stats.top_song {
        slide = slide
            .push(Space::new().height(page.s(32.0)))
            .push(page.cut_out(song_cover(cover), 0.3))
            .push(Space::new().height(page.s(26.0)))
            .push(centered_title(page, song))
            .push(Space::new().height(page.s(10.0)));
        for line in song
            .artist
            .clone()
            .into_iter()
            .chain([format!("Played {}", count(song.plays, "time"))])
        {
            slide = slide.push(page.body(ui::fit(&line, page.s(SLIDE_WIDTH), page.s(17.0)), 1.1));
        }
    }
    slide = slide.push(Space::new().height(Length::Fill));
    if let Some(badge) = stats.new_badges.first() {
        const DELAY: f32 = 1.8;
        const ART: f32 = 116.0;
        const GAP: f32 = 14.0;
        let width = SLIDE_WIDTH - ART - GAP;
        slide = slide.push(
            row![
                page.sticker(art(badge.kind), ART, -7.0, DELAY),
                column![
                    page.title_in(badge.kind.name(), 27.0, 1, width, DELAY),
                    page.body(format!("New badge: {}", badge.kind.summary()), DELAY),
                ]
                .spacing(page.s(4.0))
                .width(Length::Fill),
            ]
            .spacing(page.s(GAP))
            .align_y(Alignment::Center),
        );
    }
    slide.into()
}

/// The song's name, on up to three lines.
fn centered_title(page: Page, song: &RecapSong) -> Element<'static, Message> {
    const LINES: f32 = 3.0;
    let room = page.s(SLIDE_WIDTH * LINES * 0.8);
    let (line, size) = fitting(&song.title, page.s(27.0), room, 0.6);
    let title = page
        .words(line, size, page.look.ink, 0.9)
        .font(theme::BRICOLAGE)
        .line_height(1.1)
        .align_x(Alignment::Center);
    page.risen(title, 0.9)
}

fn badges_slide(page: Page, stats: &RecapStats, month: &str) -> Element<'static, Message> {
    /// How far each place leans, in degrees.
    const LEANS: [f32; 6] = [-7.0, 5.0, 4.0, -5.0, 6.0, -3.0];
    /// As many as fit.
    const LIMIT: usize = 12;
    const GAP: f32 = 8.0;
    let new = &stats.new_badges;
    let mut summary = format!(
        "You’ve earned {} of {}",
        stats.unlocked_count(),
        stats.badges.len()
    );
    match new.len().saturating_sub(LIMIT) {
        0 => {}
        1 => summary += ". The other new one is on your profile.",
        more => summary += &format!(". The other {more} new ones are on your profile."),
    }
    let shown = &new[..new.len().min(LIMIT)];
    let (columns, size) = match shown.len() {
        0..=4 => (2, 142.0),
        5..=9 => (3, 100.0),
        _ => (4, 62.0),
    };
    let small = columns == 4;
    let width = (SLIDE_WIDTH - GAP * (columns as f32 - 1.0)) / columns as f32;
    let rows = shown.chunks(columns).enumerate().map(|(line, badges)| {
        let tiles = badges.iter().enumerate().map(|(column_, badge)| {
            let place = line * columns + column_;
            let delay = 0.6 + place as f32 * 0.15;
            let (text_size, lines) = if small { (13.0, 2) } else { (19.0, 1) };
            let name = page.title_in(badge.kind.name(), text_size, lines, width, delay);
            column![
                page.sticker(art(badge.kind), size, LEANS[place % LEANS.len()], delay),
                name,
            ]
            .spacing(page.s(4.0))
            .width(page.s(width))
            .align_x(Alignment::Center)
            .into()
        });
        row(tiles).spacing(page.s(GAP)).into()
    });
    let title = format!("{} in {month}", count(new.len() as i64, "new badge"));
    column![
        page.title(&title, 34.0, 2, 0.1),
        page.body(summary, 0.3),
        Space::new().height(Length::Fill),
        column(rows).spacing(page.s(if small { 12.0 } else { 24.0 })),
        Space::new().height(Length::Fill),
    ]
    .spacing(page.s(8.0))
    .into()
}

/// The story's buttons go under this.
fn summary(page: Page, stats: &RecapStats, month: &str) -> Element<'static, Message> {
    /// Only the pup's head shows above the paper.
    const PUP_WIDTH: f32 = 200.0;
    const HEAD: f32 = 146.0;
    const OVERLAP: f32 = 10.0;
    let (width, head) = (page.s(PUP_WIDTH), page.s(HEAD));
    let shown = page.rise(0.6);
    let lower = page.s(RISE) * (1.0 - shown);
    let left = (page.s(SLIDE_WIDTH) - width) / 2.0;
    let pup = stack![
        Space::new().width(Length::Fill).height(head),
        frame::frame(
            Rectangle::new(Point::ORIGIN, Size::new(page.s(SLIDE_WIDTH), head)),
            Rectangle::new(
                Point::new(left, lower),
                Size::new(width, width / PUP_ASPECT)
            ),
            standing_pup(width, shown),
        ),
    ];
    let mut rows = vec![("Time", count(stats.total_minutes, "minute"))];
    if let Some(artist) = stats.top_artists.first() {
        rows.push(("Top artist", artist.name.clone()));
    }
    if let Some(song) = &stats.top_song {
        rows.push(("Top song", song.title.clone()));
    }
    column![
        page.title(&format!("That was your {month}"), 34.0, 2, 0.1),
        Space::new().height(page.s(18.0)),
        pup,
        container(page.risen(paper(page, rows, stats), 0.3))
            .padding(Padding::ZERO.top(page.s(-OVERLAP))),
    ]
    .into()
}

/// The month on a sheet of paper that leans a little, with its text.
fn paper(
    page: Page,
    rows: Vec<(&'static str, String)>,
    stats: &RecapStats,
) -> Element<'static, Message> {
    const BADGE: f32 = 40.0;
    const LIMIT: usize = 3;
    let room = woof_look::ROOM;
    let size = Size::new(
        SLIDE_WIDTH,
        PADDING.height * 2.0 + STEP * rows.len() as f32 + BADGE,
    );
    let shown = Size::new(page.s(size.width), page.s(size.height));
    let full = Size::new(shown.width + room * 2.0, shown.height + room * 2.0);
    let middle = Point::new(full.width / 2.0, full.height / 2.0);
    let alpha = page.rise(0.3);

    let sheet = paper_sheet(page.scale, size, full, middle, alpha);

    let unlocked: Vec<_> = stats.badges.iter().filter(|b| b.is_unlocked).collect();
    let more = match unlocked.len() {
        0 => "None yet".to_owned(),
        all if all > LIMIT => format!("+{}", all - LIMIT),
        _ => String::new(),
    };
    let (_, more_size) = fitting(&more, VALUE, size.width, 1.0);
    let more_width = if more.is_empty() {
        0.0
    } else {
        woof_look::width_of(&more, more_size, theme::BRICOLAGE) + 4.0
    };
    let badges_y = size.height / 2.0 - PADDING.height - BADGE / 2.0;
    // The stickers end where the number starts.
    let badges = unlocked.iter().take(LIMIT).collect::<Vec<_>>();
    let first_x = size.width / 2.0 - PADDING.width - more_width - BADGE * badges.len() as f32;
    let stickers = badges.into_iter().enumerate().map(|(place, badge)| {
        let x = first_x + BADGE * place as f32 + BADGE / 2.0;
        let (sin, cos) = TURN.to_radians().sin_cos();
        let turned = Point::new(x * cos - badges_y * sin, x * sin + badges_y * cos);
        pin(page.sticker(art(badge.kind), BADGE, TURN, 0.3))
            .x(middle.x + page.s(turned.x - BADGE / 2.0))
            .y(middle.y + page.s(turned.y - BADGE / 2.0))
            .into()
    });
    let stickers: Vec<Element<'static, Message>> = stickers.collect();

    let words = paper_words(page.scale, size, full, middle, alpha, rows, more, badges_y);
    let layers = stickers
        .into_iter()
        .fold(stack![sheet, words], |layers, sticker| layers.push(sticker));
    woof_look::overhang(layers, room)
}

/// The recap paper's sheet, leaning by `TURN`.
fn paper_sheet(scale: f32, size: Size, full: Size, middle: Point, alpha: f32) -> svg::Svg<'static> {
    let mut out = String::new();
    let mut brush = stickers::Brush {
        out: &mut out,
        edge: None,
    };
    let place = format!(
        "transform=\"translate({} {}) rotate({TURN}) scale({})\"",
        middle.x, middle.y, scale
    );
    let [r, g, b, _] = PAPER.into_rgba8();
    brush.group(&place, |brush| {
        brush.bar(
            [
                -size.width / 2.0,
                -size.height / 2.0,
                size.width,
                size.height,
                26.0,
            ],
            u32::from_be_bytes([0, r, g, b]),
        );
    });
    svg(stickers::document(
        [0.0, 0.0, full.width, full.height],
        Some(1.0),
        &out,
    ))
    .width(full.width)
    .height(full.height)
    .opacity(alpha)
}

/// The recap paper's rows: a label on the left, its value on the right.
#[allow(clippy::too_many_arguments)]
fn paper_words(
    scale: f32,
    size: Size,
    full: Size,
    middle: Point,
    alpha: f32,
    rows: Vec<(&'static str, String)>,
    more: String,
    badges_y: f32,
) -> Element<'static, Message> {
    share_card::paint(full.width, full.height, move |frame, _| {
        turned(frame, middle, TURN, scale, |frame| {
            let (left, right) = (
                -size.width / 2.0 + PADDING.width,
                size.width / 2.0 - PADDING.width,
            );
            let mut write = |line: String, x: f32, y: f32, is_value: bool| {
                frame.fill_text(iced::widget::canvas::Text {
                    content: line,
                    position: Point::new(x, y),
                    color: Color {
                        a: alpha,
                        ..if is_value { PAPER_INK } else { PAPER_SOFT }
                    },
                    size: if is_value { VALUE } else { TEXT }.into(),
                    font: if is_value {
                        theme::BRICOLAGE
                    } else {
                        theme::FONT
                    },
                    align_x: if is_value {
                        text::Alignment::Right
                    } else {
                        text::Alignment::Left
                    },
                    align_y: iced::alignment::Vertical::Center,
                    shaping: text::Shaping::Advanced,
                    ..iced::widget::canvas::Text::default()
                });
            };
            let mut y = -size.height / 2.0 + PADDING.height + VALUE / 2.0;
            for (title, value) in &rows {
                let value_width = size.width - PADDING.width * 2.0 - 110.0;
                write((*title).to_owned(), left, y, false);
                let (value, _) = fitting(value, VALUE, value_width, 1.0);
                write(value, right, y, true);
                y += STEP;
            }
            write("Badges".to_owned(), left, badges_y, false);
            write(more.clone(), right, badges_y, true);
        });
    })
}

// MARK: - Share

/// The picture Save Image writes. It's always light, so it looks the same
/// wherever it's shared.
fn share_card<'a>(
    stats: &'a RecapStats,
    month: &str,
    cover: Option<&'a Artwork>,
) -> Element<'a, Message> {
    const PADDING: f32 = 30.0;
    const PUP: f32 = 124.0;
    const BADGE: f32 = 56.0;
    let woof_look::Look { ground, ink, .. } = woof_look::LIGHT;
    let page = Page {
        scale: 1.0,
        time: ENTRANCE,
        look: Look {
            ground,
            ink,
            soft: ink,
            bar: ink,
        },
    };
    let width = SHARE_SIZE.width - PADDING * 2.0;
    let total = stats.total_minutes;
    let mut card = column![
        page.title_in("My month in music", 24.0, 1, width, 0.0),
        Space::new().height(10),
        sticker_label(month, LABEL, 42.0, -4.0, width, 1.0),
        Space::new().height(12),
        page.title_in(&grouped(total), 84.0, 1, width, 0.0),
        page.title_in(
            if total == 1 {
                "minute listened"
            } else {
                "minutes listened"
            },
            22.0,
            1,
            width,
            0.0
        ),
    ];
    card = share_tops(card, page, stats, cover, width);
    let shelf = share_shelf(page, stats, BADGE);
    let pup_height = PUP / PUP_ASPECT;
    container(stack![
        container(card)
            .padding(PADDING)
            .width(SHARE_SIZE.width)
            .height(SHARE_SIZE.height),
        pin(standing_pup(PUP, 1.0))
            .x(SHARE_SIZE.width - PUP - 8.0)
            .y(SHARE_SIZE.height - pup_height - 8.0),
        pin(shelf).x(20.0).y(SHARE_SIZE.height - BADGE - 20.0),
    ])
    .width(SHARE_SIZE.width)
    .height(SHARE_SIZE.height)
    .style(move |_| container::Style {
        background: Some(Background::Color(ground)),
        text_color: Some(ink),
        ..container::Style::default()
    })
    .into()
}

/// The share card's top song with its cover, and its top artist.
fn share_tops<'a>(
    mut card: Column<'a, Message>,
    page: Page,
    stats: &'a RecapStats,
    cover: Option<&'a Artwork>,
    width: f32,
) -> Column<'a, Message> {
    const PUP_ROOM: f32 = 110.0;
    if let Some(song) = &stats.top_song {
        const COVER: f32 = 104.0;
        const GAP: f32 = 14.0;
        let picture = CutOut {
            side: COVER,
            radius: 14.0,
            edge: 5.0,
            ..song_cover(cover)
        };
        card = card.push(Space::new().height(20)).push(
            row![
                picture.view(),
                page.title_in(&song.title, 18.0, 3, width - COVER - GAP, 0.0),
            ]
            .spacing(GAP)
            .align_y(Alignment::Center),
        );
    }
    if let Some(artist) = stats.top_artists.first() {
        card = card
            .push(Space::new().height(18))
            // The pup's ears come up this far.
            .push(page.title_in(&artist.name, 22.0, 1, width - PUP_ROOM, 0.0))
            .push(text("My top artist").size(16));
    }
    card
}

/// The share card's badges: the new ones, or else all unlocked, and how many more.
fn share_shelf<'a>(page: Page, stats: &'a RecapStats, size: f32) -> Row<'a, Message> {
    const LIMIT: usize = 3;
    let unlocked: Vec<_> = stats.badges.iter().filter(|b| b.is_unlocked).collect();
    let badges = match &stats.new_badges[..] {
        [] => unlocked,
        new => new.iter().collect(),
    };
    let mut shelf = row(badges
        .iter()
        .take(LIMIT)
        .map(|badge| page.sticker(art(badge.kind), size, 0.0, 0.0)))
    .spacing(2)
    .align_y(Alignment::Center);
    if badges.len() > LIMIT {
        let more = format!("+{}", badges.len() - LIMIT);
        shelf = shelf.push(text(more).size(20).font(theme::BRICOLAGE));
    }
    shelf
}

// MARK: - Badges

/// A badge's sticker, or its empty place in grey until it's earned.
fn badge_art(badge: &RecapBadge, size: f32) -> svg::Svg<'static> {
    if badge.is_unlocked {
        sticker(art(badge.kind), size, 0.0)
    } else {
        missing(art(badge.kind), size)
    }
}

fn badge_progress<'a>(badge: &RecapBadge, width: f32) -> Element<'a, Message> {
    container(
        progress_bar(0.0..=1.0, badge.progress as f32)
            .girth(4)
            .style(|_| progress_bar::Style {
                background: Background::Color(theme::pressed()),
                bar: Background::Color(theme::accent()),
                border: Border::default().rounded(2),
            }),
    )
    .width(width)
    .into()
}

fn badge_tile(badge: &RecapBadge) -> Element<'_, Message> {
    let progress = (!badge.is_unlocked)
        .then(|| container(badge_progress(badge, 64.0)).padding(Padding::ZERO.top(4)));
    column![
        badge_art(badge, 88.0),
        text(badge.kind.name())
            .size(14)
            .font(theme::weight(Weight::Semibold)),
        text(if badge.is_unlocked {
            "Earned"
        } else {
            &badge.progress_text
        })
        .size(13)
        .color(theme::secondary()),
    ]
    .push(progress)
    .spacing(2)
    .width(BADGE_WIDTH)
    .align_x(Alignment::Center)
    .into()
}

/// Swift `BadgeDetailView`.
fn badge_detail(badge: &RecapBadge) -> Element<'_, Message> {
    let status = |line: String| text(line).size(17).font(theme::weight(Weight::Semibold));
    let mut detail = column![
        badge_art(badge, 188.0),
        text(badge.kind.name()).size(28).font(theme::BRICOLAGE),
        text(badge.kind.summary())
            .size(16)
            .color(theme::secondary())
            .align_x(Alignment::Center),
    ]
    .spacing(12)
    .align_x(Alignment::Center);
    if let Some(day) = badge.earned_on {
        let day = day.to_zoned(TimeZone::system());
        detail = detail.push(status(format!("Earned on {}", day.strftime("%B %-d, %Y"))));
    } else if badge.is_unlocked {
        detail = detail.push(status("Earned".to_owned()));
    } else {
        detail = detail
            .push(badge_progress(badge, 220.0))
            .push(status(badge.progress_text.clone()));
    }
    container(detail)
        .padding([32, 24])
        .width(380)
        .align_x(Alignment::Center)
        .style(|_| container::Style {
            background: Some(Background::Color(theme::menu())),
            border: Border::default().rounded(20),
            text_color: Some(theme::text()),
            ..container::Style::default()
        })
        .into()
}

// MARK: - Rows

/// A whole-row button inside a `settings::group`.
/// Swift `ProfileView` accounts section: switch to a saved account, add another.
fn accounts<'a>(
    covers: &'a ui::Covers,
    profiles: &'a Registry,
    signed_in: bool,
    changing: bool,
) -> Element<'a, Message> {
    if !signed_in && profiles.profiles.is_empty() {
        return Space::new().into();
    }
    let current = profiles.current.as_deref();
    let mut rows: Vec<Element<'a, Message>> = profiles
        .profiles
        .iter()
        .map(|profile| account_row(covers, profile, current, changing))
        .collect();
    // Another account's session can't be saved over this one until this one is saved.
    let can_add =
        !changing && current.is_some_and(|id| profiles.profiles.iter().any(|p| p.id == id));
    rows.push(add_account_row(can_add));
    column![
        Space::new().height(32),
        ui::section_title("Accounts"),
        Space::new().height(12),
        settings::group(rows),
        container(settings::caption(if changing {
            "Accounts can't change while songs are downloading."
        } else {
            "Each account keeps its own library and downloads on this computer."
        }))
        .padding([8, 18]),
    ]
    .into()
}

/// A saved account, with a check on the one signed in now.
fn account_row<'a>(
    covers: &'a ui::Covers,
    profile: &'a SavedProfile,
    current: Option<&str>,
    changing: bool,
) -> Element<'a, Message> {
    let is_current = Some(profile.id.as_str()) == current;
    let mark: Element<'a, Message> = if is_current {
        ui::icon(crate::song_menu::icons::CHECK, 16.0).into()
    } else {
        Space::new().into()
    };
    row_button(
        row![
            ui::cover(covers, profile.thumbnail_url.as_deref(), 32.0, 16.0),
            text(profile.name.as_str()).size(15).width(Length::Fill),
            mark,
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .into(),
        (!is_current && !changing).then(|| Message::SwitchProfile(profile.id.clone())),
    )
}

/// Add Account, dimmed while it can't add one.
fn add_account_row<'a>(can_add: bool) -> Element<'a, Message> {
    row_button(
        row![
            ui::icon(crate::song_menu::icons::PERSON_PLUS, 16.0).opacity(if can_add {
                1.0_f32
            } else {
                0.4
            }),
            text("Add Account").size(15).color(if can_add {
                theme::accent_text()
            } else {
                theme::secondary()
            }),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .into(),
        can_add.then_some(Message::AddAccount),
    )
}

fn row_button<'a>(label: Element<'a, Message>, message: Option<Message>) -> Element<'a, Message> {
    button(label)
        .padding([14, 18])
        .width(Length::Fill)
        .on_press_maybe(message)
        .style(|_, status| button::Style {
            background: (status == button::Status::Hovered)
                .then_some(Background::Color(theme::hover())),
            border: Border::default().rounded(16),
            text_color: theme::text(),
            ..button::Style::default()
        })
        .into()
}

fn recap_row<'a>(
    icon: &'static [u8],
    title: String,
    open: Option<Message>,
) -> Element<'a, Message> {
    let enabled = open.is_some();
    let fade = if enabled { 1.0 } else { 0.4 };
    let accent = theme::accent();
    row_button(
        row![
            svg(svg::Handle::from_memory(icon))
                .width(18)
                .height(18)
                .opacity(fade)
                .style(move |_, _| svg::Style {
                    color: Some(accent)
                }),
            text(title)
                .size(15)
                .color(Color {
                    a: fade,
                    ..theme::text()
                })
                .width(Length::Fill),
            ui::icon(PLAY, 12.0).opacity(0.5 * fade),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .into(),
        open,
    )
}

fn chrome_button<'a>(icon: &'static [u8], ink: Color, message: Message) -> Element<'a, Message> {
    let icon = ui::icon(icon, 14.0).style(move |_, _| svg::Style { color: Some(ink) });
    button(container(icon).center(32))
        .padding(0)
        .on_press(message)
        .style(move |_, status| button::Style {
            background: (status == button::Status::Hovered)
                .then_some(Background::Color(Color { a: 0.13, ..ink })),
            border: Border::default().rounded(theme::PILL),
            ..button::Style::default()
        })
        .into()
}

/// `calendar`.
const CALENDAR: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"><rect x="3.5" y="5" width="17" height="15.5" rx="3"/><path d="M3.5 10h17M8 3v4M16 3v4"/></g></svg>"##;
const PLAY: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M7 4.8v14.4a1 1 0 0 0 1.5.86l11.6-7.2a1 1 0 0 0 0-1.72L8.5 3.94A1 1 0 0 0 7 4.8z" fill="#fff"/></svg>"##;
const PAUSE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="6" y="4.5" width="4" height="15" rx="1.2" fill="#fff"/><rect x="14" y="4.5" width="4" height="15" rx="1.2" fill="#fff"/></svg>"##;
const CLOSE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M6 6l12 12M18 6L6 18" stroke="#fff" stroke-width="2.6" stroke-linecap="round"/></svg>"##;
/// `arrow.counterclockwise`.
const REPLAY: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 4.5a7.5 7.5 0 1 1-6.5 3.75"/><path d="M14.5 2L12 4.5 14.5 7"/></g></svg>"##;
/// `pencil`.
const PENCIL: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M4 20l1-4.6L16.6 3.8a1.6 1.6 0 0 1 2.3 0l1.3 1.3a1.6 1.6 0 0 1 0 2.3L8.6 19z" fill="#fff"/></svg>"##;
const PERSON: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="#fff"><circle cx="12" cy="8" r="4.4"/><path d="M3.8 20.5a8.2 7 0 0 1 16.4 0z"/></g></svg>"##;

/// How loud the Recap's music is, beside the player's own volume (0...100).
const MUSIC_VOLUME: f64 = 80.0;

/// Brings the music up over a second and a half.
async fn fade_in(deck: MpvDeck, loudest: f64) {
    const STEPS: u32 = 15;
    for step in 1..=STEPS {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let _ = deck.set(
            "volume",
            &format!("{:.1}", loudest * f64::from(step) / f64::from(STEPS)),
        );
    }
}

/// The slide tick, written to the cache once.
fn tick_file() -> Option<&'static std::path::Path> {
    static TICK: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    TICK.get_or_init(|| {
        let path = dirs::cache_dir()?.join("WoofMusic").join("recap-tick.wav");
        std::fs::create_dir_all(path.parent()?).ok()?;
        std::fs::write(&path, tick_wav()).ok()?;
        Some(path)
    })
    .as_deref()
}

/// A soft, short tick: two quiet tones that fade out in 90 ms, as a WAV file.
fn tick_wav() -> Vec<u8> {
    const RATE: u32 = 44_100;
    let count = RATE * 90 / 1000;
    let samples = (0..count).map(|n| {
        let t = n as f32 / RATE as f32;
        let tone = (std::f32::consts::TAU * 1320.0 * t).sin()
            + 0.5 * (std::f32::consts::TAU * 880.0 * t).sin();
        (tone * (-t * 45.0).exp() * 0.12 * f32::from(i16::MAX)) as i16
    });
    let data = count * 2;
    let mut wav = Vec::with_capacity(44 + data as usize);
    wav.extend(b"RIFF");
    wav.extend((36 + data).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes()); // PCM
    wav.extend(1u16.to_le_bytes()); // mono
    wav.extend(RATE.to_le_bytes());
    wav.extend((RATE * 2).to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(data.to_le_bytes());
    for sample in samples {
        wav.extend(sample.to_le_bytes());
    }
    wav
}

/// The profile photo; signed in, a button with a pencil that changes it.
fn avatar<'a>(
    covers: &'a ui::Covers,
    photo: Option<&'a str>,
    signed_in: bool,
) -> Element<'a, Message> {
    let avatar = ui::cover(covers, photo, PHOTO, PHOTO / 2.0);
    if signed_in {
        let pencil = container(ui::icon(PENCIL, 14.0))
            .center(32)
            .style(|_| container::Style {
                background: Some(Background::Color(theme::menu())),
                border: Border::default().rounded(theme::PILL),
                ..container::Style::default()
            });
        let picture = stack![
            avatar,
            container(pencil)
                .align_x(Alignment::End)
                .align_y(Alignment::End)
                .width(PHOTO)
                .height(PHOTO)
        ];
        let change = button(picture)
            .padding(0)
            .on_press(Message::ChangePicture)
            .style(|_, status| button::Style {
                border: Border::default()
                    .rounded(theme::PILL)
                    .width(if status == button::Status::Hovered {
                        2
                    } else {
                        0
                    })
                    .color(theme::accent_text()),
                ..button::Style::default()
            });
        crate::downloads::downloads::hint(change, "Change Profile Picture".to_owned())
    } else {
        avatar
    }
}

/// The account's email, or the Sign In row when signed out.
fn account<'a>(details: Option<&'a AccountInfo>, signed_in: bool) -> Element<'a, Message> {
    if signed_in {
        match details.and_then(|info| info.email.as_deref()) {
            Some(email) => column![
                Space::new().height(28),
                settings::group(vec![
                    container(
                        row![
                            text("Email").size(15).width(Length::Fill),
                            text(email).size(15).color(theme::secondary()),
                        ]
                        .spacing(12)
                    )
                    .padding([14, 18])
                    .into()
                ]),
            ]
            .into(),
            None => Space::new().into(),
        }
    } else {
        column![
            Space::new().height(28),
            settings::group(vec![row_button(
                text("Sign In to YouTube Music")
                    .size(15)
                    .color(theme::accent_text())
                    .into(),
                Some(Message::SignIn),
            )]),
            container(settings::caption("Sign in to sync your library.")).padding([8, 18]),
        ]
        .into()
    }
}

/// The pup on the Home recap card; only its top part fits, so it looks out over the card's edge.
fn home_pup<'a>() -> Element<'a, Message> {
    let place = Rectangle::new(
        Point::new(6.0, 6.0),
        Size::new(HOME_PUP_WIDTH, HOME_PUP_WIDTH / PUP_ASPECT),
    );
    let shown = Rectangle::new(
        Point::ORIGIN,
        Size::new(HOME_PUP_WIDTH + 12.0, HOME_CARD_HEIGHT),
    );
    frame::frame(shown, place, standing_pup(HOME_PUP_WIDTH, 1.0))
}

/// The ✕ that hides the Home recap card for this month.
fn home_close<'a>(ink: Color, hidden: SettingsStore) -> button::Button<'a, Message> {
    button(
        container(ui::icon(CLOSE, 14.0).style(move |_, _| svg::Style { color: Some(ink) }))
            .center(44),
    )
    .padding(0)
    .on_press(Message::Settings(settings::Message::Change(hidden)))
    .style(move |_, status| button::Style {
        background: (status == button::Status::Hovered)
            .then_some(Background::Color(Color { a: 0.12, ..ink })),
        border: Border::default().rounded(theme::PILL),
        ..button::Style::default()
    })
}

#[cfg(test)]
mod tests {
    use super::{short_time, tick_wav, time};

    #[test]
    fn the_tick_is_a_whole_wav_file() {
        let wav = tick_wav();
        assert_eq!(&wav[..4], b"RIFF");
        let size = u32::from_le_bytes(wav[4..8].try_into().unwrap()) as usize;
        assert_eq!(size + 8, wav.len());
        let data = u32::from_le_bytes(wav[40..44].try_into().unwrap()) as usize;
        assert_eq!(data + 44, wav.len());
    }

    #[test]
    fn listening_time_reads_as_its_biggest_units() {
        assert_eq!(time(0, 2), "0 minutes");
        assert_eq!(time(45, 2), "45 minutes");
        assert_eq!(time(61, 2), "1 hour, 1 minute");
        assert_eq!(time(2825, 2), "1 day, 23 hours");
        assert_eq!(time(2825, 1), "1 day");
        assert_eq!(short_time(45), "45m");
        assert_eq!(short_time(441), "7h");
    }
}
