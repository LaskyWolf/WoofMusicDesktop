//! Explore's "New albums and singles" (`NewReleasesSection.swift`): a shelf of
//! tall cards in their covers' colours, each with a record behind its cover.
//! The record comes out and spins while its album plays. Home's radio dials
//! take the same colours (`ReleaseColors`).

use std::collections::{HashMap, HashSet};
use std::f32::consts::TAU;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use crate::design::focus::button;
use iced::font::Weight;
use iced::gradient::Linear;
use iced::widget::canvas::{Frame, Path, Stroke};
use iced::widget::{Row, Space, column, container, pin, row, stack, svg, text};
use iced::{
    Alignment, Background, Border, Color, Element, Gradient, Length, Padding, Point, Radians,
    Shadow, Size, Task, Vector,
};
use trop::explore::explore_view_model::NewReleases;
use trop::network::models::home_page::ExploreSection;
use trop::network::models::yt_item::{AlbumItem, YTItem};
use trop::utilities::ui_image_color_extraction::Rgb;

use crate::share_card::{paint, sheen};
use crate::tiles::under_white;
use crate::{App, Detail, Load, Message, PlayState, Route, icons, services, theme, ui};

const BACKDROP_RADIUS: f32 = 22.0;
const INSET: f32 = 12.0;
const GAP: f32 = 10.0;
const CARD: Size = Size::new(150.0, 267.0);
pub(crate) const RADIUS: f32 = 18.0;
const COVER: f32 = ui::ART_MEDIUM;
const COVER_RADIUS: f32 = 10.0;
const DISC: f32 = COVER - 4.0;
/// How far the record comes out from behind its cover.
const DISC_SLIDE: f32 = 20.0;
const SAVE: f32 = 38.0;
/// The bookmark sticker inside it.
const SAVE_STICKER: f32 = 28.0;
pub(crate) const PLAY: f32 = 50.0;
/// The glow below a card has this much room.
const GLOW: f32 = 14.0;
const GREY: Color = Color::from_rgb(0.22, 0.22, 0.22);
const FADE: f32 = 0.4;
/// `PlayPauseGlyph.spinnerDelay`.
const SPINNER_DELAY: Duration = Duration::from_millis(500);
/// 33⅓ turns a minute.
const TURNS_PER_SECOND: f32 = 100.0 / 180.0;

static START: LazyLock<Instant> = LazyLock::new(Instant::now);

#[derive(Debug, Clone)]
pub enum Msg {
    Colors(String, Option<[Rgb; 2]>),
    Play(String),
    Save(String),
    Loaded(String, Action, Result<Arc<Detail>, String>),
}

/// What a card's button does once its album has loaded.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    Play,
    Save,
}

#[derive(Default)]
pub struct State {
    /// `None` when Explore didn't send the shelf.
    pub shelf: Option<NewReleases>,
    /// Each cover's colours, and when they came.
    // ponytail: never emptied, fine for two small shelves.
    colors: HashMap<String, ([Rgb; 2], Instant)>,
    /// Covers that still have to load before their colours are known.
    wanted: HashSet<String>,
    last_color: Option<Instant>,
    /// The album that will play once it has loaded, and since when it loads.
    starting: Option<(String, Instant)>,
    /// Albums that will be saved, or taken out, once they have loaded.
    saving: HashSet<String>,
    /// The album a card played last, and its songs: they may not name it.
    started: Option<(String, HashSet<String>)>,
    disc: Disc,
}

/// Which record is out. It goes back in for a moment at every song change,
/// and stays in once another album plays.
#[derive(Default)]
struct Disc {
    /// The album and song playing.
    on: Option<(String, String)>,
    /// The album before the last change.
    before: Option<String>,
    changed: Option<Instant>,
}

impl Disc {
    /// How long a record stays in while another is put on.
    const SWAP: f32 = 0.45;
    const REST: f32 = 1.5;

    fn follow(&mut self, on: Option<(String, String)>, now: Instant) {
        if self.on != on {
            self.before = self.on.take().map(|(album, _)| album);
            self.on = on;
            self.changed = Some(now);
        }
    }

    fn time(&self, now: Instant) -> f32 {
        self.changed
            .map_or(Self::REST, |at| now.duration_since(at).as_secs_f32())
    }

    /// How far out the record of `album` is: 0 in, 1 out.
    fn out(&self, album: &str, now: Instant) -> f32 {
        // `.spring(response: 0.5, dampingFraction: 0.72)`
        let spring = |t: f32| ui::spring(t.max(0.0), 0.5, 1.0 - 0.72);
        let time = self.time(now);
        let was = self.before.as_deref() == Some(album);
        let is = self.on.as_ref().is_some_and(|(on, _)| on == album);
        match (was, is) {
            (true, true) => 1.0 - spring(time) + spring(time - Self::SWAP),
            (true, false) => 1.0 - spring(time),
            (false, true) => spring(time),
            (false, false) => 0.0,
        }
    }
}

impl App {
    pub(crate) fn update_releases(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            Msg::Colors(url, colors) => {
                if let Some(colors) = colors {
                    let now = Instant::now();
                    self.releases.colors.insert(url, (colors, now));
                    self.releases.last_color = Some(now);
                }
                Task::none()
            }
            Msg::Play(id) if self.playing_album() == Some(id.as_str()) => {
                Task::done(Message::TogglePlay)
            }
            Msg::Play(id) => {
                self.releases.starting = Some((id.clone(), Instant::now()));
                self.with_album(id, Action::Play)
            }
            Msg::Save(id) => {
                if self.releases.saving.insert(id.clone()) {
                    self.with_album(id, Action::Save)
                } else {
                    Task::none()
                }
            }
            Msg::Loaded(id, action, result) => {
                let is_wanted = match action {
                    Action::Play => self
                        .releases
                        .starting
                        .take_if(|(starting, _)| *starting == id)
                        .is_some(),
                    Action::Save => self.releases.saving.remove(&id),
                };
                if !is_wanted {
                    return Task::none();
                }
                let detail = match result {
                    Ok(detail) => detail,
                    Err(error) => return self.notify(&error),
                };
                let route = Route::Album(id.clone());
                if action == Action::Save {
                    if let Some(key) = route.key() {
                        self.details.insert(key, Load::Loaded(detail));
                    }
                    return self.toggle_saved(&route);
                }
                let Detail::Album { songs, .. } = detail.as_ref() else {
                    return Task::none();
                };
                if songs.is_empty() {
                    return self.notify("This album has no songs to play.");
                }
                let ids = songs.iter().map(|song| song.video_id.clone()).collect();
                self.releases.started = Some((id, ids));
                self.play(songs.clone(), 0)
            }
        }
    }

    /// Does `action` with the album, which may have to load first.
    fn with_album(&self, id: String, action: Action) -> Task<Message> {
        let route = Route::Album(id.clone());
        let done = move |result| Message::Releases(Msg::Loaded(id.clone(), action, result));
        match route.key().and_then(|key| self.details.get(&key)) {
            Some(Load::Loaded(detail)) => Task::done(done(Ok(detail.clone()))),
            _ => Task::perform(self.services.clone().load_detail(route), move |result| {
                done(result.map(Arc::new))
            }),
        }
    }

    /// Finds the covers' colours, once they have loaded.
    pub(crate) fn find_colors(&mut self, urls: impl IntoIterator<Item = String>) -> Task<Message> {
        let tasks: Vec<_> = urls
            .into_iter()
            .filter(|url| !self.releases.colors.contains_key(url))
            .filter_map(|url| {
                let Some(cover) = self.covers.get(&url).cloned() else {
                    self.releases.wanted.insert(url);
                    return None;
                };
                let colors = services::cover_colors(cover);
                Some(Task::perform(colors, move |colors| {
                    Message::Releases(Msg::Colors(url.clone(), colors))
                }))
            })
            .collect();
        Task::batch(tasks)
    }

    /// A cover has loaded.
    pub(crate) fn cover_loaded(&mut self, url: String) -> Task<Message> {
        if self.releases.wanted.remove(&url) {
            self.find_colors([url])
        } else {
            Task::none()
        }
    }

    /// The album of the current song.
    fn playing_album(&self) -> Option<&str> {
        let song = self.player.song()?;
        match &self.releases.started {
            Some((album, songs)) if songs.contains(&song.video_id) => Some(album),
            _ => song.album_id.as_deref(),
        }
    }

    /// After every message: the record follows the song.
    pub(crate) fn follow_disc(&mut self) {
        let song = self.player.song().map(|song| song.video_id.clone());
        let on = self.playing_album().map(str::to_owned).zip(song);
        self.releases.disc.follow(on, Instant::now());
    }

    /// Something on a card moves: its colours, its record or its spinner.
    pub(crate) fn releases_moving(&self) -> bool {
        let state = &self.releases;
        if state
            .last_color
            .is_some_and(|at| at.elapsed().as_secs_f32() < FADE)
        {
            return true;
        }
        if *self.route() != Route::Explore || self.player_covers() {
            return false;
        }
        let on_shelf = self.new_releases().is_some_and(|section| {
            section
                .items
                .iter()
                .any(|item| Some(item.id()) == self.playing_album())
        });
        state.starting.is_some()
            || state.disc.time(Instant::now()) < Disc::REST
            || on_shelf && self.player.state == PlayState::Playing
    }

    /// Explore's shelf of new releases.
    pub(crate) fn new_releases(&self) -> Option<&ExploreSection> {
        let id = self.releases.shelf.as_ref()?.section_id;
        match &self.explore {
            Some(Load::Loaded(sections)) => sections.iter().find(|section| section.id == id),
            _ => None,
        }
    }
}

/// The covers' colours at the card's top left and bottom right, pale in the
/// light theme for black text: grey until they're known, then they fade in.
fn card_colors(app: &App, cover: Option<&str>) -> [Color; 2] {
    if !theme::light() {
        return colors(app, cover);
    }
    let Some(([first, last], t)) = found_colors(app, cover) else {
        return [PALE, PALE];
    };
    let faded = |color, white| mix(PALE, mix(color, Color::WHITE, white), t);
    [faded(first, 0.8), faded(last, 0.6)]
}

const PALE: Color = Color::from_rgb(0.9, 0.9, 0.91);

/// What's written on a release card: white, or black on the light theme's pale card.
fn ink(alpha: f32) -> Color {
    let ink = if theme::light() {
        Color::BLACK
    } else {
        Color::WHITE
    };
    ink.scale_alpha(alpha)
}

/// The covers' colours at the card's top left and bottom right: grey until
/// they're known, then they fade in. White text stays readable on both.
pub(crate) fn colors(app: &App, cover: Option<&str>) -> [Color; 2] {
    let Some(([first, last], t)) = found_colors(app, cover) else {
        return [GREY, GREY];
    };
    let faded = |color, black| mix(GREY, under_white(mix(color, Color::BLACK, black)), t);
    [faded(first, 0.1), faded(last, 0.45)]
}

/// The cover's colours once they're known, and how far they have faded in.
pub(crate) fn found_colors(app: &App, cover: Option<&str>) -> Option<([Color; 2], f32)> {
    let (colors, at) = app.releases.colors.get(cover?)?;
    let t = (at.elapsed().as_secs_f32() / FADE).min(1.0);
    let color = |[r, g, b]: Rgb| Color::from_rgb(r as f32, g as f32, b as f32);
    Some((colors.map(color), t * t * (3.0 - 2.0 * t)))
}

fn mix(from: Color, to: Color, t: f32) -> Color {
    let mix = |from: f32, to: f32| from + (to - from) * t;
    Color::from_rgb(mix(from.r, to.r), mix(from.g, to.g), mix(from.b, to.b))
}

/// `content` on the covers' colours, darker towards the bottom, with a glow below.
pub(crate) fn backdrop<'a>(
    [from, to]: [Color; 2],
    size: Size,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let fill = move |gradient: Linear, shadow: Shadow| container::Style {
        background: Some(Background::Gradient(Gradient::Linear(gradient))),
        border: Border::default().rounded(RADIUS),
        shadow,
        ..container::Style::default()
    };
    let shade = container(content)
        .width(size.width)
        .height(size.height)
        .style(move |_| {
            // Darker towards the bottom; on a pale card, lighter.
            let bottom = if from.r + from.g + from.b > 2.1 {
                Color::WHITE.scale_alpha(0.4)
            } else {
                Color::BLACK.scale_alpha(0.4)
            };
            let shade = Linear::new(Radians(std::f32::consts::PI))
                .add_stop(0.35, Color::TRANSPARENT)
                .add_stop(1.0, bottom);
            fill(shade, Shadow::default())
        });
    container(shade)
        .style(move |_| {
            let diagonal = Linear::new(Radians(2.4))
                .add_stop(0.0, from)
                .add_stop(1.0, to);
            let glow = Shadow {
                color: to.scale_alpha(0.5),
                offset: Vector::new(0.0, 5.0),
                blur_radius: 8.0,
            };
            fill(diagonal, glow)
        })
        .into()
}

/// A card that opens `route`, outlined under the pointer.
pub(crate) fn opens<'a>(card: Element<'a, Message>, route: Route) -> Element<'a, Message> {
    button(card)
        .padding(0)
        .on_press(Message::Navigate(route))
        .style(|_, status| button::Style {
            border: Border::default().rounded(RADIUS).width(2).color(
                if status == button::Status::Hovered {
                    theme::text().scale_alpha(0.35)
                } else {
                    Color::TRANSPARENT
                },
            ),
            text_color: theme::text(),
            ..button::Style::default()
        })
        .into()
}

/// The round Play button of the cards, a spinner while its songs load.
pub(crate) fn play_button<'a>(
    playing: bool,
    loading_since: Option<Instant>,
    message: Message,
) -> Element<'a, Message> {
    let glyph: Element<'a, Message> =
        if loading_since.is_some_and(|at| at.elapsed() >= SPINNER_DELAY) {
            spinner(PLAY * 0.38)
        } else {
            let icon = if playing { icons::PAUSE } else { icons::PLAY };
            ui::icon(icon, 18.0)
                .style(|_, _| svg::Style {
                    color: Some(theme::on_accent()),
                })
                .into()
        };
    button(container(glyph).center(PLAY))
        .padding(0)
        .on_press_maybe(loading_since.is_none().then_some(message))
        .style(|_, status| button::Style {
            background: Some(Background::Color(if status == button::Status::Hovered {
                theme::accent_hover()
            } else {
                theme::accent()
            })),
            border: Border::default().rounded(theme::PILL),
            ..button::Style::default()
        })
        .into()
}

fn spinner<'a>(side: f32) -> Element<'a, Message> {
    let turn = START.elapsed().as_secs_f32() * TAU;
    paint(side, side, move |frame, size| {
        let arc = Path::new(|path| {
            path.arc(iced::widget::canvas::path::Arc {
                center: frame_middle(size),
                radius: size.width / 2.0 - 1.5,
                start_angle: Radians(turn),
                end_angle: Radians(turn + TAU * 0.7),
            });
        });
        let stroke = Stroke::default()
            .with_color(theme::on_accent())
            .with_width(2.5);
        frame.stroke(&arc, stroke);
    })
}

fn frame_middle(size: Size) -> Point {
    Point::new(size.width / 2.0, size.height / 2.0)
}

/// Swift `NewReleasesSection`.
pub(crate) fn section<'a>(app: &'a App, section: &'a ExploreSection) -> Element<'a, Message> {
    let cards = section.items.iter().filter_map(|item| match item {
        YTItem::Album(album) => Some(card(app, item, album)),
        _ => None,
    });
    // The glow and the hover outline keep their room inside the scroll.
    let cards = Row::with_children(cards)
        .spacing(GAP)
        .padding(Padding::from([0.0, INSET]).bottom(GLOW));
    container(
        column![
            container(ui::section_title("New albums and singles")).padding([0.0, INSET + 2.0]),
            ui::sideways(cards),
        ]
        .spacing(INSET),
    )
    .padding(Padding::ZERO.top(INSET + 2.0))
    .width(Length::Fill)
    .clip(true)
    .style(|_| container::Style {
        background: Some(Background::Color(theme::placeholder())),
        border: Border::default().rounded(BACKDROP_RADIUS),
        ..container::Style::default()
    })
    .into()
}

/// Swift `NewReleaseCard`: the cover over its record, what it is and from
/// when, the title, the artists, then Save and Play.
fn card<'a>(app: &'a App, item: &'a YTItem, album: &'a AlbumItem) -> Element<'a, Message> {
    let state = &app.releases;
    let id = album.browse_id.as_str();
    let is_current = app.playing_album() == Some(id);
    let is_playing = is_current && app.player.state == PlayState::Playing;
    let cover_url = album.thumbnail_url.as_deref();
    let tint = card_colors(app, cover_url);

    let kind = state.shelf.as_ref().and_then(|shelf| shelf.kinds.get(id));

    let slide = state.disc.out(id, Instant::now()) * DISC_SLIDE;
    let margin = (COVER - DISC) / 2.0;
    let disc = pin(record(tint[0], is_playing)).x(margin + slide).y(margin);
    let cover = container(ui::cover(&app.covers, cover_url, COVER, COVER_RADIUS)).style(|_| {
        container::Style {
            border: Border::default().rounded(COVER_RADIUS),
            shadow: Shadow {
                color: Color::BLACK.scale_alpha(0.35),
                offset: Vector::new(2.0, 4.0),
                blur_radius: 6.0,
            },
            ..container::Style::default()
        }
    });
    let cover = ui::marked(
        cover,
        COVER,
        crate::downloads::downloads::is_complete(id),
        false,
    );

    let words = card_words(album, kind);
    let content = column![
        stack![
            Space::new().width(CARD.width - INSET).height(COVER),
            disc,
            cover
        ],
        words,
    ]
    .spacing(10);
    // The record comes out past the text's right edge.
    let content = container(content).padding(Padding::from(INSET).right(0.0));
    let face = opens(backdrop(tint, CARD, content), Route::Album(id.to_owned()));

    let save = app.album_saved(id).map(|saved| save_button(saved, id));
    let starting = state.starting.as_ref();
    let loading_since = starting.and_then(|(starting, at)| (starting == id).then_some(*at));
    let play = Message::Releases(Msg::Play(id.to_owned()));
    let buttons = row![]
        .push(save)
        .push(play_button(is_playing, loading_since, play))
        .spacing(8)
        .align_y(Alignment::Center);
    // Over the card rather than inside its button, so their clicks never open the page.
    let buttons = container(buttons)
        .padding(INSET)
        .align_right(CARD.width)
        .align_bottom(CARD.height);
    ui::item_menu(item, stack![face, buttons].into())
}

/// What the release is and its year, its title, then its artists.
fn card_words<'a>(album: &'a AlbumItem, kind: Option<&String>) -> Element<'a, Message> {
    let meta: Vec<String> = kind
        .cloned()
        .into_iter()
        .chain(album.year.map(|year| year.to_string()))
        .collect();
    let artists: Vec<&str> = album.artists.iter().map(|a| a.name.as_str()).collect();
    let width = CARD.width - 2.0 * INSET;
    let line = |words: &str, size: f32, weight: Weight, alpha: f32| {
        text(ui::fit(words, width, size))
            .size(size)
            .font(theme::weight(weight))
            .color(ink(alpha))
            .wrapping(text::Wrapping::None)
    };
    let line_of =
        |words: String, size, weight| (!words.is_empty()).then(|| line(&words, size, weight, 0.85));
    column![]
        .push(line_of(meta.join(" · "), 11.0, Weight::Semibold))
        .push(line(&album.title, 15.0, Weight::Semibold, 1.0))
        .push(line_of(artists.join(", "), 12.0, Weight::Normal))
        .spacing(2)
        .into()
}

/// The bookmark that saves the album to the library, or removes it.
fn save_button<'a>(saved: bool, id: &str) -> Element<'a, Message> {
    crate::vote::vote(
        crate::stickers::BOOKMARK,
        saved,
        SAVE_STICKER,
        SAVE,
        ink(0.6),
        Message::Releases(Msg::Save(id.to_owned())),
    )
}

/// Swift `VinylDisc`: the record turns, the light on it stays.
fn record<'a>(label: Color, spinning: bool) -> Element<'a, Message> {
    let turn = if spinning {
        (START.elapsed().as_secs_f32() * TURNS_PER_SECOND).fract() * TAU
    } else {
        0.0
    };
    let record = paint(DISC, DISC, move |frame, size| {
        draw_record(frame, size, label, turn);
    });
    container(record)
        .style(|_| container::Style {
            border: Border::default().rounded(DISC / 2.0),
            shadow: Shadow {
                color: Color::BLACK.scale_alpha(0.35),
                offset: Vector::new(1.0, 3.0),
                blur_radius: 4.0,
            },
            ..container::Style::default()
        })
        .into()
}

fn draw_record(frame: &mut Frame, size: Size, label: Color, turn: f32) {
    let middle = frame_middle(size);
    let side = size.width;
    let white = |alpha| Color::WHITE.scale_alpha(alpha);
    frame.fill(
        &Path::circle(middle, side / 2.0),
        Color::from_rgb8(20, 20, 20),
    );
    for ring in 1..7 {
        let across = side * (0.42 + ring as f32 * 0.09);
        let stroke = Stroke::default().with_color(white(0.09)).with_width(0.75);
        frame.stroke(&Path::circle(middle, across / 2.0), stroke);
    }
    // Its edge shows on dark cards too.
    let edge = Stroke::default().with_color(white(0.2)).with_width(1.0);
    frame.stroke(&Path::circle(middle, side / 2.0 - 0.5), edge);
    sheen(frame, middle, side / 2.0, 0.0, [white(0.1), white(0.06)]);
    frame.fill(&Path::circle(middle, side * 0.18), label);
    // Off the middle, so the turning shows.
    frame.with_save(|frame| {
        frame.translate(middle - Point::ORIGIN);
        frame.rotate(Radians(turn));
        let mark = Size::new(side * 0.09, 2.0);
        let at = Point::new(side * 0.045, -1.0);
        frame.fill(&Path::rounded_rectangle(at, mark, 1.0.into()), white(0.55));
    });
    frame.fill(&Path::circle(middle, 2.0), Color::BLACK);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_record_swaps_at_every_song_and_stays_in_for_another_album() {
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs_f32(seconds);
        let song = |album: &str, id: &str| Some((album.to_owned(), id.to_owned()));
        let is = |value: f32, wanted: f32| (value - wanted).abs() < 0.02;
        let mut disc = Disc::default();
        assert!(is(disc.out("a", start), 0.0));

        disc.follow(song("a", "1"), start);
        assert!(is(disc.out("a", after(2.0)), 1.0));
        // Nothing changed, so it doesn't start again.
        disc.follow(song("a", "1"), after(2.0));
        assert!(is(disc.out("a", after(2.1)), 1.0));

        disc.follow(song("a", "2"), after(3.0));
        assert!(disc.out("a", after(3.0 + Disc::SWAP)) < 0.1);
        assert!(is(disc.out("a", after(5.0)), 1.0));

        disc.follow(song("b", "3"), after(6.0));
        assert!(is(disc.out("a", after(8.0)), 0.0));
        assert!(is(disc.out("b", after(8.0)), 1.0));
    }
}
