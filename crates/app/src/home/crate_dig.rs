//! Crate Dig, the game on Home while offline (Swift `CrateDig.swift`). The pup
//! shows the middle of a cover, and you look for its record. It has no sound,
//! so downloaded songs keep playing, and it never uses the internet.
//! `trop::home::crate_dig_round` has its rules.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use crate::design::focus::button;
use ::image::{DynamicImage, RgbaImage, imageops};
use iced::font::Weight;
use iced::mouse::{self, ScrollDelta};
use iced::widget::canvas::{self, Action, Canvas, Geometry};
use iced::widget::image::Handle;
use iced::widget::{Space, column, container, image, row, stack, svg, text};
use iced::{
    Alignment, Background, Border, Color, ContentFit, Element, Event, Length, Padding, Point,
    Rectangle, Size, Subscription, Task, Vector, border, window,
};
use trop::home::crate_dig_round::{CoverSample, CrateDigRound};
use trop::network::connectivity::Connectivity;
use trop::network::models::yt_item::SongItem;

use crate::frame::at;
use crate::glide::{Glide, through};
use crate::woof_look::hex;
use crate::{
    App, Message, Route, crate_covers, downloads, glass, pup, scroll_page_to, stickers, theme, ui,
};

// MARK: - Records

/// A record in the crate.
#[derive(Debug, Clone)]
pub struct Record {
    cover: Handle,
    /// The middle of the cover.
    clue: Handle,
    /// Too plain for a clue.
    is_plain: bool,
    sample: Vec<u8>,
}

impl Record {
    /// How much of a cover's side the clue shows, around its middle.
    const CLUE_PART: f32 = 0.4;
    /// A drawn cover's side in pixels. Saved covers are up to 720. A picture
    /// under 2 MB shows at once, without a blank frame.
    const DRAWN_SIDE: u32 = 600;

    fn new(cover: &RgbaImage) -> Self {
        let sample = |part: &RgbaImage| {
            imageops::thumbnail(part, CoverSample::SIDE, CoverSample::SIDE).into_raw()
        };
        let handle = |part: &RgbaImage| {
            Handle::from_rgba(part.width(), part.height(), part.as_raw().clone())
        };
        let edge = |side: u32| (side as f32 * (1.0 - Self::CLUE_PART) / 2.0) as u32;
        let (x, y) = (edge(cover.width()), edge(cover.height()));
        let (width, height) = (cover.width() - 2 * x, cover.height() - 2 * y);
        let middle = imageops::crop_imm(cover, x, y, width, height).to_image();
        Self {
            cover: handle(cover),
            clue: handle(&middle),
            is_plain: CoverSample::is_plain(&sample(&middle)),
            sample: sample(cover),
        }
    }

    /// The drawn covers, for a crate with nothing saved.
    pub fn drawn() -> Vec<Self> {
        let picture = |art| {
            let mut content = String::new();
            let mut brush = stickers::Brush {
                out: &mut content,
                edge: None,
            };
            brush.draw(art, None);
            stickers::pixels([0.0, 0.0, 100.0, 100.0], &content, Self::DRAWN_SIDE)
        };
        crate_covers::ALL
            .into_iter()
            .filter_map(picture)
            .map(|cover| Self::new(&cover))
            .collect()
    }

    /// The records of a round: downloaded songs with covers that are all
    /// different, then drawn ones. It reads files, so it blocks.
    pub fn deal(songs: &[SongItem], file_for: impl Fn(&str) -> Option<PathBuf>) -> Vec<Self> {
        /// The most covers it opens to find different ones.
        const MAX_OPENED: usize = 60;
        // Songs from one album share its cover, so it's opened once.
        let mut seen = HashSet::new();
        let files = crate::collections::shuffled(songs)
            .into_iter()
            .filter_map(|song| file_for(song.thumbnail_url.as_deref()?))
            .filter(|file| seen.insert(file.clone()))
            .take(MAX_OPENED);
        let mut records: Vec<Self> = Vec::new();
        for file in files {
            if records.len() == CrateDigRound::RECORD_COUNT {
                break;
            }
            let Ok(cover) = ::image::open(&file).map(DynamicImage::into_rgba8) else {
                log::warn!("Could not open the saved cover {}", file.display());
                continue;
            };
            let record = Self::new(&cover);
            let is_new = |other: &Self| !CoverSample::is_same(&other.sample, &record.sample);
            if records.iter().all(is_new) {
                records.push(record);
            }
        }
        if records.len() < CrateDigRound::RECORD_COUNT {
            let mut drawn = Self::drawn();
            fastrand::shuffle(&mut drawn);
            drawn.truncate(CrateDigRound::RECORD_COUNT - records.len());
            records.extend(drawn);
        }
        fastrand::shuffle(&mut records);
        records
    }
}

// MARK: - Game

/// How long a pulled record stays up, and how long it takes to rise or go back.
const PULL_TIME: f32 = 0.35;
const LIFT_TIME: f32 = 0.2;
const SETTLE_TIME: Duration = Duration::from_millis(300);
const MENU_TIME: Duration = Duration::from_millis(250);
const TICK: Duration = Duration::from_millis(100);
/// Swift `GlyphScript.pop`.
const POP: [(f32, f32); 3] = [(0.0, 0.8), (0.14, 1.16), (0.3, 1.0)];

pub struct Game {
    records: Vec<Record>,
    round: Option<CrateDigRound>,
    /// The record in front. It's between two records while one flips.
    position: Glide,
    /// The record that was pulled out last, and when.
    pulled: Option<(usize, Instant)>,
    /// When the last wrong record was pulled.
    mistake_at: Option<Instant>,
    /// When the clue last changed.
    clue_at: Option<Instant>,
    /// 1 while the menu covers the crate.
    menu: Glide,
    is_loading: bool,
    /// The window isn't in front.
    is_away: bool,
    last_score: Option<u32>,
    is_new_best: bool,
}

impl Default for Game {
    fn default() -> Self {
        Self {
            records: Vec::new(),
            round: None,
            position: Glide::at(0.0),
            pulled: None,
            mistake_at: None,
            clue_at: None,
            menu: Glide::at(1.0),
            is_loading: false,
            is_away: false,
            last_score: None,
            is_new_best: false,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// The drawn covers, for the crate behind the menu.
    Drawn(Vec<Record>),
    Start,
    Dealt(Vec<Record>),
    /// Flips to a place between two records.
    Flip(f32),
    /// Stops on the record nearest to a place.
    Settle(f32),
    /// Goes this many records on.
    Turn(f32),
    /// Pulls out the record in front.
    Pull,
    /// Seconds went by.
    Spend(f64),
    Focus(bool),
    Stop,
}

impl Game {
    pub fn is_playing(&self) -> bool {
        self.round.is_some()
    }

    pub fn moving(&self) -> bool {
        let is_fresh =
            |at: Option<Instant>, time: f32| at.is_some_and(|at| at.elapsed().as_secs_f32() < time);
        let pop = POP[POP.len() - 1].0;
        self.position.moving()
            || self.menu.moving()
            || is_fresh(self.pulled.map(|(_, at)| at), PULL_TIME + LIFT_TIME)
            || is_fresh(self.mistake_at, pop)
            || is_fresh(self.clue_at, pop)
    }

    fn front(&self) -> usize {
        self.place(self.position.target()) as usize
    }

    /// The whole place nearest to `place` that has a record.
    fn place(&self, place: f32) -> f32 {
        let last = self.records.len().saturating_sub(1);
        place.round().clamp(0.0, last as f32)
    }

    fn settle(&mut self, place: f32) {
        self.position.go(self.place(place), SETTLE_TIME);
    }

    /// From 0 in the crate to 1 pulled out.
    fn lift(&self, record: usize) -> f32 {
        let Some((_, at)) = self.pulled.filter(|(pulled, _)| *pulled == record) else {
            return 0.0;
        };
        let time = at.elapsed().as_secs_f32();
        let up = crate::glide::ease(time / LIFT_TIME);
        let down = crate::glide::ease((time - PULL_TIME) / LIFT_TIME);
        up - down
    }

    fn pull(&mut self) {
        let now = Instant::now();
        let is_up = |at: Instant| at.elapsed().as_secs_f32() < PULL_TIME;
        if self.pulled.is_some_and(|(_, at)| is_up(at)) {
            return;
        }
        let record = self.front();
        self.settle(record as f32);
        let Some(round) = &mut self.round else { return };
        self.pulled = Some((record, now));
        if round.pull(record) {
            self.clue_at = Some(now);
        } else {
            self.mistake_at = Some(now);
        }
    }

    /// Ends the round. `best` is the best score so far.
    fn stop(&mut self, best: u32) {
        let Some(ended) = self.round.take() else {
            return;
        };
        self.last_score = Some(ended.found);
        self.is_new_best = ended.found > best;
        self.settle(self.position.target());
        self.menu.go(1.0, MENU_TIME);
    }
}

impl App {
    /// Whether offline Home is the page on screen.
    pub(crate) fn offline_home_shows(&self) -> bool {
        Connectivity::is_offline() && *self.route() == Route::Home && !self.now_playing
    }

    pub(crate) fn update_crate_dig(&mut self, msg: Msg) -> Task<Message> {
        let game = &mut self.crate_dig;
        match msg {
            Msg::Drawn(records) => {
                if game.records.is_empty() {
                    game.records = records;
                }
                if dev_place().is_some() {
                    return self.update_crate_dig(Msg::Start);
                }
            }
            Msg::Start if game.is_playing() || game.is_loading => {}
            Msg::Start => {
                game.is_loading = true;
                let songs = self.downloads.listed.songs.clone();
                return Task::perform(self.services.clone().crate_records(songs), |records| {
                    Message::CrateDig(Msg::Dealt(records))
                });
            }
            Msg::Dealt(_) if !game.is_loading => {}
            Msg::Dealt(records) => {
                game.is_loading = false;
                if records.len() < 2 {
                    return self.notify("Crate Dig couldn't load its records.");
                }
                let plain: Vec<bool> = records.iter().map(|record| record.is_plain).collect();
                *game = Game {
                    records,
                    round: Some(CrateDigRound::new(&plain)),
                    last_score: game.last_score,
                    menu: game.menu,
                    ..Game::default()
                };
                game.menu.go(0.0, MENU_TIME);
                if let Some(place) = dev_place() {
                    game.position = Glide::at(place);
                }
                return scroll_page_to(0.0);
            }
            Msg::Flip(place) if game.is_playing() => {
                let last = game.records.len().saturating_sub(1) as f32;
                game.position = Glide::at(place.clamp(0.0, last));
            }
            Msg::Settle(place) if game.is_playing() => game.settle(place),
            Msg::Turn(by) if game.is_playing() => game.settle(game.position.target() + by),
            Msg::Flip(_) | Msg::Settle(_) | Msg::Turn(_) => {}
            Msg::Pull => game.pull(),
            Msg::Spend(seconds) => {
                if let Some(round) = &mut game.round {
                    round.spend(seconds);
                }
            }
            Msg::Focus(is_focused) => game.is_away = !is_focused,
            Msg::Stop => return self.stop_crate_dig(),
        }
        if (self.crate_dig.round.as_ref()).is_some_and(CrateDigRound::is_over) {
            return self.stop_crate_dig();
        }
        Task::none()
    }

    fn stop_crate_dig(&mut self) -> Task<Message> {
        self.crate_dig.stop(self.defaults.crate_dig_best);
        match self.crate_dig.last_score {
            Some(score) if self.crate_dig.is_new_best => {
                self.defaults.crate_dig_best = score;
                self.save_defaults()
            }
            _ => Task::none(),
        }
    }

    /// The round's clock. It stops when the card or the app is out of sight.
    pub(crate) fn crate_dig_subscription(&self) -> Subscription<Message> {
        if !self.crate_dig.is_playing() || !self.offline_home_shows() {
            return Subscription::none();
        }
        let focus = window::events().filter_map(|(_, event)| match event {
            window::Event::Focused => Some(Message::CrateDig(Msg::Focus(true))),
            window::Event::Unfocused => Some(Message::CrateDig(Msg::Focus(false))),
            _ => None,
        });
        if self.crate_dig.is_away || self.panels.open.is_some() || self.popup_open() {
            return focus;
        }
        Subscription::batch([focus, Subscription::run(seconds)])
    }
}

/// Dev aid: WOOF_DIG=2.5 starts a round between the third and fourth records.
/// It needs WOOF_OFFLINE=1.
fn dev_place() -> Option<f32> {
    std::env::var("WOOF_DIG").ok()?.parse().ok()
}

/// Counts from when it starts, so a pause costs nothing.
fn seconds() -> impl iced::futures::Stream<Item = Message> {
    iced::futures::stream::unfold(Instant::now(), |last| async move {
        tokio::time::sleep(TICK).await;
        let now = Instant::now();
        let passed = (now - last).as_secs_f64();
        Some((Message::CrateDig(Msg::Spend(passed)), now))
    })
}

// MARK: - Scene

/// Everything below is in the drawing's own units: mobile's landscape scene,
/// since a desktop page is wide. The card scales it to fit.
const SCENE: Size = Size::new(490.0, 270.0);
/// Where the floor starts.
const FLOOR: f32 = 210.0;
/// The middle of the speech bubble.
const BUBBLE: Point = Point::new(158.0, 80.0);
/// The middle of the top edge of the front record.
const RECORD: Point = Point::new(350.0, 70.0);
const RECORD_SIDE: f32 = 176.0;
const CLUE_SIDE: f32 = 100.0;
/// From the top of the front record to the bottom of the crate.
const CRATE_HEIGHT: f32 = 198.0;

const WALL: Color = hex(0x3a2418);
const FLOOR_COLOR: Color = hex(0x26170f);
const WOOD: u32 = 0xb5622f;
const DARK_WOOD: u32 = 0x8a4b2c;

/// The pup, the empty speech bubble and the back of the crate.
static BACK: LazyLock<svg::Handle> = LazyLock::new(|| {
    /// The neck of the pup, whose head is all that shows.
    const PUP: &str = "translate(60 190) scale(2)";
    /// Turns the bubble's tail from the left toward the pup, in degrees.
    const TAIL_TURN: f32 = -45.0;
    draw_scene(|brush| {
        brush.out.push_str(&format!("<g transform=\"{PUP}\">"));
        stickers::cut_out(brush.out, pup::EDGE, |brush| {
            pup::front_collar(brush);
            pup::front_face(brush, false);
        });
        brush.out.push_str("</g>");
        brush.oval(BUBBLE.x, BUBBLE.y, 58.0, 58.0, 0xffffff);
        let tail = format!(
            "transform=\"translate({} {}) rotate({TAIL_TURN})\"",
            BUBBLE.x, BUBBLE.y
        );
        brush.group(&tail, |brush| brush.fill("M-56 4L-78 14L-54 22Z", 0xffffff));
        let board = [RECORD.x - 119.0, RECORD.y - 36.0, 238.0, 26.0, 6.0];
        brush.bar(board, DARK_WOOD);
    })
});

/// The front of the crate, which hides the bottom of the records.
static FRONT: LazyLock<svg::Handle> = LazyLock::new(|| {
    draw_scene(|brush| {
        let place = format!("transform=\"translate({} {})\"", RECORD.x, RECORD.y);
        brush.group(&place, |brush| {
            brush.fill("M-129 140L129 140L119 198L-119 198Z", WOOD);
            brush.line("M-125 158L125 158M-121 180L121 180", DARK_WOOD, 5.0);
        });
    })
});

fn draw_scene(draw: impl FnOnce(&mut stickers::Brush)) -> svg::Handle {
    let mut out = String::new();
    draw(&mut stickers::Brush {
        out: &mut out,
        edge: None,
    });
    stickers::document([0.0, 0.0, SCENE.width, SCENE.height], None, &out)
}

/// Where a record is and how much of it shows. `depth` is how many records are
/// in front of it: those behind the front one are smaller and higher, and one
/// that's flipped, at -1, folds down toward you. `lift` goes from 0 in the
/// crate to 1 pulled out.
fn place(depth: f32, lift: f32) -> (Rectangle, f32) {
    /// How many records show.
    const VISIBLE: f32 = 5.0;
    /// The white edge, outside the record's side.
    const EDGE: f32 = 3.0;
    /// How much smaller, and how much higher, each record is than the one in
    /// front of it.
    const SHRINK: f32 = 0.06;
    const RISE: f32 = 13.0;
    const FALL_DISTANCE: f32 = 130.0;
    const LIFT_DISTANCE: f32 = 64.0;
    let fall = (-depth).clamp(0.0, 1.0);
    let back = depth.max(0.0);
    let opacity = if depth < 0.0 {
        1.0 - (fall - 0.6).max(0.0) / 0.4
    } else {
        (VISIBLE - depth).clamp(0.0, 1.0)
    };
    let drop = fall * FALL_DISTANCE - back * RISE - lift * (1.0 - fall) * LIFT_DISTANCE;
    // It shrinks toward the middle of its top.
    let across = 1.0 - back * SHRINK;
    let down = across * (1.0 - fall * 0.9);
    let side = RECORD_SIDE + EDGE * 2.0;
    let rect = Rectangle {
        x: RECORD.x - side / 2.0 * across,
        y: RECORD.y + drop - EDGE * down,
        width: side * across,
        height: side * down,
    };
    (rect, opacity)
}

/// Between a record's cover and its edge, as part of the whole.
const EDGE_PART: f32 = 3.0 / (RECORD_SIDE + 6.0);

// MARK: - Card

const RADIUS: f32 = 18.0;
/// The End Game button and the card's frosted menu.
const CLOSE_GLASS: u64 = 22;
const MENU_GLASS: u64 = 21;

/// The game's card, as wide as the page.
pub fn card(app: &App, width: f32) -> Element<'_, Message> {
    theme::dark(|| field(app, width))
}

fn field(app: &App, width: f32) -> Element<'_, Message> {
    /// As big as the scene gets.
    const MAX_SCALE: f32 = 1.5;
    const MIN_HEIGHT: f32 = 200.0;
    /// A little of the next section shows under the card.
    const GAP: f32 = 16.0;
    let game = &app.crate_dig;
    let room = app.window.height - ui::CONTENT_PADDING.top - ui::CONTENT_PADDING.bottom;
    let size = Size::new(
        width,
        (SCENE.height * MAX_SCALE).min((room - GAP).max(MIN_HEIGHT)),
    );
    let scale = (size.width / SCENE.width).min(size.height / SCENE.height);
    let scene = Rectangle {
        x: (size.width - SCENE.width * scale) / 2.0,
        y: size.height - SCENE.height * scale,
        width: SCENE.width * scale,
        height: SCENE.height * scale,
    };
    let mut layers = stack![wall(scale), at(scene, svg(BACK.clone()))]
        .width(size.width)
        .height(size.height)
        .push(clue(game, scene, scale));
    for (index, record) in game.records.iter().enumerate().rev() {
        let (rect, opacity) = place(index as f32 - game.position.value(), game.lift(index));
        if opacity > 0.0 {
            layers = layers.push(cover(record, on_card(scene, scale, rect), opacity, scale));
        }
    }
    layers = layers.push(at(scene, svg(FRONT.clone())));
    if let Some(round) = &game.round {
        let dig = Dig {
            front: on_card(
                scene,
                scale,
                Rectangle {
                    x: RECORD.x - RECORD_SIDE / 2.0,
                    y: RECORD.y,
                    width: RECORD_SIDE,
                    height: CRATE_HEIGHT,
                },
            ),
            scale,
            place: game.front() as f32,
        };
        let dig = Canvas::new(dig).width(Length::Fill).height(Length::Fill);
        layers = layers.push(dig).push(hud(round, game.mistake_at));
    }
    let menu_shown = game.menu.value();
    if menu_shown > 0.0 {
        layers = layers.push(menu(game, app.defaults.crate_dig_best, menu_shown));
    }
    layers.into()
}

/// Where `rect`, in the scene, goes on the card.
fn on_card(scene: Rectangle, scale: f32, rect: Rectangle) -> Rectangle {
    Rectangle {
        x: scene.x + rect.x * scale,
        y: scene.y + rect.y * scale,
        width: rect.width * scale,
        height: rect.height * scale,
    }
}

/// The card's wall, with the floor at its bottom.
fn wall<'a>(scale: f32) -> Element<'a, Message> {
    let floor = container(Space::new().width(Length::Fill).height(Length::Fill)).style(|_| {
        container::Style {
            background: Some(Background::Color(FLOOR_COLOR)),
            border: Border::default().rounded(border::bottom(RADIUS)),
            ..container::Style::default()
        }
    });
    container(
        container(floor)
            .height((SCENE.height - FLOOR) * scale)
            .width(Length::Fill),
    )
    .align_bottom(Length::Fill)
    .width(Length::Fill)
    .style(|_| container::Style {
        background: Some(Background::Color(WALL)),
        border: Border::default().rounded(RADIUS),
        ..container::Style::default()
    })
    .into()
}

/// The round's clue in the speech bubble, popping in.
fn clue<'a>(game: &Game, scene: Rectangle, scale: f32) -> Option<Element<'a, Message>> {
    let clue = (game.round.as_ref()).and_then(|round| game.records.get(round.target))?;
    let side = CLUE_SIDE * pop(game.clue_at);
    let rect = Rectangle::new(
        BUBBLE - Vector::new(side / 2.0, side / 2.0),
        Size::new(side, side),
    );
    let picture = image(clue.clue.clone())
        .width(Length::Fill)
        .height(Length::Fill)
        .border_radius(side * scale / 2.0);
    Some(at(on_card(scene, scale, rect), picture))
}

/// A record's cover in its white sleeve edge, at `rect` on the card.
fn cover<'a>(record: &Record, rect: Rectangle, opacity: f32, scale: f32) -> Element<'a, Message> {
    let cover = image(record.cover.clone())
        .width(Length::Fill)
        .height(Length::Fill)
        .content_fit(ContentFit::Fill)
        .opacity(opacity);
    let cover = container(cover)
        .padding([rect.height * EDGE_PART, rect.width * EDGE_PART])
        .style(move |_| container::Style {
            background: Some(Background::Color(Color::WHITE.scale_alpha(opacity))),
            border: Border::default().rounded(5.0 * scale),
            ..container::Style::default()
        });
    at(rect, cover)
}

/// How big something is that pops at `at`.
fn pop(at: Option<Instant>) -> f32 {
    at.map_or(1.0, |at| through(&POP, at.elapsed().as_secs_f32()))
}

/// The time left and the score, and what ends the round.
fn hud(round: &CrateDigRound, mistake_at: Option<Instant>) -> Element<'_, Message> {
    const SIZE: f32 = 17.0;
    const LINE: f32 = 22.0;
    const CLOSE: f32 = 36.0;
    let line = |content: String, scale: f32| {
        container(
            text(content)
                .size(SIZE * scale)
                .font(theme::weight(Weight::ExtraBold))
                .color(Color::WHITE)
                .wrapping(text::Wrapping::None),
        )
        .center_y(LINE)
    };
    let score = column![
        line(ui::clock(round.time_left.ceil()), pop(mistake_at)),
        line(format!("{} found", round.found), 1.0),
    ];
    let close = button(container(ui::icon(downloads::downloads::icons::CLOSE, 16.0)).center(CLOSE))
        .padding(0)
        .on_press(Message::CrateDig(Msg::Stop))
        .style(|_, status| button::Style {
            background: match status {
                button::Status::Hovered => Some(Background::Color(theme::hover())),
                button::Status::Pressed => Some(Background::Color(theme::pressed())),
                _ => None,
            },
            border: Border::default().rounded(CLOSE / 2.0),
            ..button::Style::default()
        });
    let close = ui::glass_hug(CLOSE_GLASS, CLOSE / 2.0, close);
    row![
        container(score).padding(Padding::ZERO.top(8).left(8)),
        Space::new().width(Length::Fill),
        downloads::downloads::hint(close, "End Game".to_owned()),
    ]
    .padding(8)
    .into()
}

/// Before the first round, then after each one. `shown` is how much of it
/// shows, from 0 to 1.
fn menu(game: &Game, best: u32, shown: f32) -> Element<'_, Message> {
    const BLUR: f32 = 20.0;
    const WIDTH: f32 = 420.0;
    const TINT: Color = Color::from_rgba(0.09, 0.06, 0.05, 0.78);
    let title = match game.last_score {
        None => "Crate Dig".to_owned(),
        Some(1) => "1 record found".to_owned(),
        Some(score) => format!("{score} records found"),
    };
    let play = if game.last_score.is_none() {
        "Play"
    } else {
        "Play Again"
    };
    let mut content = column![
        text(title)
            .size(28)
            .font(theme::weight(Weight::ExtraBold))
            .color(Color::WHITE.scale_alpha(shown)),
        text(message(game.last_score, game.is_new_best, best))
            .size(15)
            .color(Color::WHITE.scale_alpha(0.85 * shown))
            .align_x(Alignment::Center),
    ]
    .spacing(8)
    .align_x(Alignment::Center)
    .max_width(WIDTH);
    if game.menu.target() > 0.0 {
        let start = (!game.is_loading).then_some(Message::CrateDig(Msg::Start));
        let button = ui::accent_button(play, Some(crate::icons::PLAY), start);
        content = content.push(container(button).padding(Padding::ZERO.top(6)));
    }
    let frost = glass::matte(MENU_GLASS, RADIUS, TINT.scale_alpha(shown), BLUR * shown);
    stack![frost, container(content).center(Length::Fill).padding(16)].into()
}

fn message(last_score: Option<u32>, is_new_best: bool, best: u32) -> String {
    let your_best = format!("Your best is {best}.");
    match (last_score, best) {
        (Some(_), _) if is_new_best => "That's your best score yet.".to_owned(),
        (Some(_), 0) => "The records move around each time.".to_owned(),
        (Some(_), _) => your_best,
        (None, _) => {
            let rules = "Find the record the pup's clue comes from. Drag up or down to flip \
                         through the crate, and click the front record to pull it out.";
            if best > 0 {
                format!("{rules} {your_best}")
            } else {
                rules.to_owned()
            }
        }
    }
}

// MARK: - Digging

/// Takes the mouse over the crate: dragging down flips to the next record and
/// up goes back, as the wheel does, and a click pulls out the front one.
struct Dig {
    /// What you click to pull out the front record.
    front: Rectangle,
    /// How big one of the drawing's units is.
    scale: f32,
    /// The record in front.
    place: f32,
}

#[derive(Default)]
struct Hand {
    press: Option<Press>,
    /// What the wheel turned since the last record.
    wheel: f32,
}

struct Press {
    at: Point,
    /// The record in front when it began.
    place: f32,
    is_on_front: bool,
    moved: Vector,
}

impl Dig {
    /// How far a drag flips one record, and how far a click can move.
    const FLIP_DISTANCE: f32 = 55.0;
    const CLICK_DISTANCE: f32 = 8.0;

    /// Where a press dragged to, or nothing while it could be a click.
    fn dragged(&self, press: &Press) -> Option<f32> {
        let distance = press.moved.x.hypot(press.moved.y);
        (distance >= Self::CLICK_DISTANCE * self.scale)
            .then_some(press.place + press.moved.y / (Self::FLIP_DISTANCE * self.scale))
    }
}

impl canvas::Program<Message> for Dig {
    type State = Hand;

    fn update(
        &self,
        hand: &mut Hand,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Message>> {
        let send = |msg| Some(Action::publish(Message::CrateDig(msg)).and_capture());
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let on_card = cursor.position_in(bounds)?;
                hand.press = Some(Press {
                    at: cursor.position()?,
                    place: self.place,
                    is_on_front: self.front.contains(on_card),
                    moved: Vector::ZERO,
                });
                Some(Action::capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let press = hand.press.as_mut()?;
                press.moved = cursor.position()? - press.at;
                send(Msg::Flip(self.dragged(press)?))
            }
            // Wherever the button comes up, so no record stays half flipped.
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let press = hand.press.take()?;
                match self.dragged(&press) {
                    Some(place) => send(Msg::Settle(place)),
                    None if press.is_on_front => send(Msg::Pull),
                    None => send(Msg::Settle(press.place)),
                }
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) if cursor.is_over(bounds) => {
                hand.wheel -= match delta {
                    ScrollDelta::Lines { y, .. } => *y,
                    ScrollDelta::Pixels { y, .. } => y / Self::FLIP_DISTANCE,
                };
                let records = hand.wheel.trunc();
                hand.wheel -= records;
                if records == 0.0 {
                    // The page doesn't scroll under the game.
                    return Some(Action::capture());
                }
                send(Msg::Turn(records))
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        _: &Hand,
        _: &iced::Renderer,
        _: &iced::Theme,
        _: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        Vec::new()
    }

    fn mouse_interaction(
        &self,
        hand: &Hand,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        match (&hand.press, cursor.position_in(bounds)) {
            (Some(_), _) => mouse::Interaction::Grabbing,
            (None, Some(point)) if self.front.contains(point) => mouse::Interaction::Pointer,
            (None, Some(_)) => mouse::Interaction::Grab,
            (None, None) => mouse::Interaction::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_crate_is_filled_with_different_drawn_covers() {
        let records = Record::deal(&[], |_| None);
        assert_eq!(records.len(), CrateDigRound::RECORD_COUNT);
        for (index, record) in records.iter().enumerate() {
            let is_same = |other: &Record| CoverSample::is_same(&other.sample, &record.sample);
            assert!(!records[index + 1..].iter().any(is_same));
        }
        assert!(records.iter().filter(|record| !record.is_plain).count() > 1);
    }

    #[test]
    fn songs_with_one_cover_share_a_record() {
        let dir = std::env::temp_dir().join(format!("woof-crate-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, red) in [("a", 250), ("a-again", 247), ("b", 20)] {
            let cover = ::image::RgbImage::from_pixel(720, 720, ::image::Rgb([red, 40, 40]));
            cover.save(dir.join(name).with_extension("jpg")).unwrap();
        }
        std::fs::write(dir.join("broken.jpg"), "not a picture").unwrap();
        let songs = ["a", "a", "a-again", "b", "broken", "missing"].map(|name| SongItem {
            thumbnail_url: Some(name.to_owned()),
            ..SongItem::default()
        });
        let records = Record::deal(&songs, |name| {
            let file = dir.join(name).with_extension("jpg");
            file.is_file().then_some(file)
        });
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(records.len(), CrateDigRound::RECORD_COUNT);
        let reds = |record: &&Record| record.sample[1].abs_diff(40) < 6 && record.is_plain;
        assert_eq!(records.iter().filter(reds).count(), 2);
    }

    #[test]
    fn a_pull_takes_the_front_record_and_waits_for_the_last_one() {
        let mut game = Game {
            records: Record::drawn(),
            round: Some(CrateDigRound::new(&[false; CrateDigRound::RECORD_COUNT])),
            ..Game::default()
        };
        let target = game.round.as_ref().unwrap().target;
        game.position = Glide::at(target as f32 + 0.3);
        game.pull();
        assert_eq!(game.round.as_ref().unwrap().found, 1);
        assert_eq!(game.position.target(), target as f32);
        game.pull();
        let round = game.round.as_ref().unwrap();
        assert_eq!((round.found, round.time_left), (1, CrateDigRound::SECONDS));
        game.stop(0);
        assert!(game.is_new_best && game.last_score == Some(1) && !game.is_playing());
    }
}
