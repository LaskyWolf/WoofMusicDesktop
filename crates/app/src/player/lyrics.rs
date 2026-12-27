//! The lyrics panel's extras: the "⋯" options menu (Swift `LyricsOptionsMenu`)
//! with its Edit Lyrics and Search Lyrics sheets, the karaoke greeting (`KaraokeCountdownOverlay`) and the lyric share card
//! (`LyricShareComposer`, `ShareCardStudio`), saved as a PNG.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::design::focus::button;
use iced::font::Weight;
use iced::widget::{
    Space, column, container, image, mouse_area, opaque, row, scrollable, slider, stack, text,
    text_editor, text_input, toggler,
};
use iced::{
    Alignment, Background, Border, Color, Element, Length, Padding, Shadow, Subscription, Task,
    Vector,
};
use trop::network::models::yt_item::SongItem;
use trop::player::lyrics::lyrics_manager::LyricSearchResult;
use trop::player::lyrics::lyrics_view;
use trop::player::lyrics::providers::lyrics_provider::LyricsParsing;
use trop::settings::settings_store::SettingsStore;

use super::translation::{self, Translation};
use crate::services::{Artwork, Lyrics, Services};
use crate::{theme, ui};

type Msg = crate::Message;

/// Swift `LyricShareComposer.maxLines`.
const MAX_LINES: usize = 4;
/// The card on screen; the saved PNG is this size times the display scale.
const MENU_WIDTH: f32 = 300.0;
const PICK_SCROLL: &str = "lyric-share-lines";

#[derive(Default)]
pub struct State {
    menu_open: bool,
    /// The song whose lines were scrolled by hand.
    free: Option<String>,
    /// The offset as it was typed: "-" and "1." aren't numbers yet.
    offset: String,
    /// The karaoke switch, saved by the lyrics service.
    pub karaoke: bool,
    /// When the karaoke switch last changed.
    changed: Option<Instant>,
    greeting: Option<Greeting>,
    composer: Option<Composer>,
    sheet: Option<Sheet>,
    /// "Copy Lyrics" was pressed for this song: its row shows "Copied".
    copied: Option<String>,
    pub translation: Translation,
    /// The lyrics service's refresh token the shown lyrics belong to.
    refresh_token: u64,
    /// Dev aid WOOF_SHARE_CARD=pick or style: opens the share card once lyrics show.
    dev_share: Option<String>,
    /// Dev aid WOOF_LYRICS_SHEET=edit, search or translate: opens that sheet once lyrics show.
    dev_sheet: Option<String>,
}

/// The karaoke start or stop greeting at the top of the lyrics.
struct Greeting {
    started: Instant,
    /// Dev aid: the animation held at this many seconds.
    frozen: Option<f32>,
    /// Karaoke after the change: on barks, off yawns.
    on: bool,
    /// Every third start brings the wolf.
    wolf: bool,
}

impl Greeting {
    fn time(&self) -> f32 {
        self.frozen
            .unwrap_or_else(|| self.started.elapsed().as_secs_f32())
    }

    /// About 2 s for the barks, 3 s for the goodbye (Swift `countdown` / `goodbye`).
    fn length(&self) -> f32 {
        if self.on { 2.1 } else { 3.0 }
    }
}

/// Edit Lyrics or Search Lyrics, over the whole window.
enum Sheet {
    /// Swift `EditLyricsSheet`: the lyrics as text with their timestamps.
    Edit {
        video_id: String,
        title: String,
        text: text_editor::Content,
    },
    Search(Search),
    /// Swift `LyricsTranslationSheet`.
    Translate,
}

/// Swift `SearchLyricsSheet`.
struct Search {
    video_id: String,
    /// Used when the query names no artist.
    artist: String,
    duration: f64,
    query: String,
    /// What it searches for, until the results come.
    searching: Option<String>,
    /// `None` until a search ends.
    results: Option<Vec<LyricSearchResult>>,
    expanded: Option<u64>,
}

const SEARCH_INPUT: &str = "lyrics-search";

/// Swift `SearchLyricsSheet.search`: "Adele - Hello" searches Hello by
/// Adele; a title alone keeps the song's artist. `None` for an empty title.
pub fn split_query(raw: &str, artist: &str) -> Option<(String, String)> {
    let raw = raw.trim();
    if let Some((left, right)) = raw.split_once(" - ") {
        let (left, right) = (left.trim(), right.trim());
        if !left.is_empty() && !right.is_empty() {
            return Some((right.to_owned(), left.to_owned()));
        }
    }
    (!raw.is_empty()).then(|| (raw.to_owned(), artist.to_owned()))
}

struct Composer {
    title: String,
    artist: String,
    cover: Option<image::Handle>,
    lines: Vec<String>,
    starts: Vec<Option<f64>>,
    video_id: String,
    /// Picked line indices, in lyric order.
    picked: Vec<usize>,
    /// A fifth line was tapped: the counter turns red.
    full: bool,
}

#[derive(Debug, Clone)]
pub enum Message {
    ToggleMenu,
    CloseMenu,
    Refetch,
    Copy,
    EditLyrics,
    SearchLyrics,
    Edit(text_editor::Action),
    SaveEdit,
    Query(String),
    Search,
    SearchOnline,
    /// Results of a search for this query.
    Found(String, Vec<LyricSearchResult>),
    Expand(u64),
    Choose(u64),
    CloseSheet,
    Karaoke(bool),
    /// Redraws the greeting; it ends on its own.
    Frame,
    /// Reloads the lyrics when word-timed ones arrived in the background.
    CheckRefresh,
    /// With this line picked, or the one playing now.
    ShareCard(Option<usize>),
    Pick(usize),
    /// Opens the studio with the picked lines.
    Next,
    CloseComposer,
    /// The song's lines were scrolled by hand.
    Free(String),
    /// They follow the song again.
    Follow,
    /// What was typed as the offset, in seconds.
    Offset(String),
    Translation(translation::Message),
}

impl From<Message> for Msg {
    fn from(message: Message) -> Self {
        crate::Message::Lyrics(message)
    }
}

/// How long the play button takes to come back after a greeting, s.
const PLAY_BACK: f32 = 0.5;
/// Lines stop cascading in by then, s: 9 × 0.08 delay and a 0.55 s spring.
const CASCADE: f32 = 1.4;

/// SwiftUI `.spring(duration:bounce:)` from 0 to 1, `t` seconds in.
pub fn spring(t: f32, duration: f32, bounce: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    let omega = std::f32::consts::TAU / duration;
    let zeta = 1.0 - bounce;
    let damped = omega * (1.0 - zeta * zeta).sqrt();
    let decay = (-zeta * omega * t).exp();
    1.0 - decay * ((damped * t).cos() + zeta * omega / damped * (damped * t).sin())
}

/// How far an offset that's typed can go either way, in seconds.
const MAX_OFFSET: f64 = 10.0;
/// Swift keeps this many characters of it.
const OFFSET_LENGTH: usize = 7;

/// Digits, a "-" in front and one point.
fn offset_text(typed: &str) -> String {
    let mut text = String::new();
    for character in typed.chars() {
        let fits = character.is_ascii_digit()
            || character == '.' && !text.contains('.')
            || character == '-' && text.is_empty();
        if fits && text.len() < OFFSET_LENGTH {
            text.push(character);
        }
    }
    text
}

fn typed_offset(text: &str) -> f64 {
    let offset: f64 = text.parse().unwrap_or(0.0);
    // -0 is 0, and shows as it.
    offset.clamp(-MAX_OFFSET, MAX_OFFSET) + 0.0
}

fn change_offset(prefs: &SettingsStore, offset: f64) -> Task<Msg> {
    let prefs = SettingsStore {
        lyrics_offset_seconds: offset,
        ..prefs.clone()
    };
    Task::done(crate::Message::Settings(crate::settings::Message::Change(
        prefs,
    )))
}

/// What `update` reads from the app.
pub struct Context<'a> {
    pub services: &'a Arc<Services>,
    pub song: Option<&'a SongItem>,
    pub lyrics: Option<&'a Lyrics>,
    pub artwork: Option<&'a Artwork>,
    pub time: f64,
    pub prefs: &'a SettingsStore,
}

impl State {
    pub fn new(services: &Services) -> Self {
        // Dev aids: WOOF_LYRICS_MENU=1 opens the options; WOOF_GREETING=1.2
        // (or -1.2 for the goodbye, w1.2 for the wolf) holds the greeting at 1.2 s.
        let greeting = std::env::var("WOOF_GREETING").ok().and_then(|value| {
            let wolf = value.starts_with('w');
            let value = value.trim_start_matches('w');
            let at: f32 = value.parse().ok()?;
            Some(Greeting {
                started: Instant::now(),
                frozen: Some(at.abs()),
                on: !value.starts_with('-'),
                wolf,
            })
        });
        Self {
            karaoke: services.karaoke_enabled(),
            refresh_token: services.lyrics_refresh_token(),
            menu_open: std::env::var("WOOF_LYRICS_MENU").is_ok(),
            greeting,
            dev_share: std::env::var("WOOF_SHARE_CARD").ok(),
            dev_sheet: std::env::var("WOOF_LYRICS_SHEET").ok(),
            ..Self::default()
        }
    }

    pub fn update(&mut self, message: Message, cx: Context<'_>) -> Task<Msg> {
        match message {
            message @ (Message::ToggleMenu
            | Message::CloseMenu
            | Message::Refetch
            | Message::Copy
            | Message::EditLyrics) => self.update_toggle_menu(message, cx),
            message @ (Message::SearchLyrics
            | Message::Edit(..)
            | Message::SaveEdit
            | Message::Query(..)) => self.update_search_lyrics(message, cx),
            message @ (Message::Search
            | Message::Found(..)
            | Message::SearchOnline
            | Message::Expand(..)) => self.update_search(message, cx),
            message @ (Message::Choose(..)
            | Message::CloseSheet
            | Message::Karaoke(..)
            | Message::Frame) => self.update_choose(message, cx),
            Message::Translation(message) => {
                if let translation::Message::Open = message {
                    self.menu_open = false;
                    self.sheet = Some(Sheet::Translate);
                }
                self.translation.update(message, cx.services)
            }
            message @ Message::CheckRefresh => self.update_check_refresh(message, cx),
            message @ (Message::ShareCard(..) | Message::Pick(..)) => {
                self.update_share_card(message, cx)
            }
            message @ (Message::Next
            | Message::CloseComposer
            | Message::Free(..)
            | Message::Follow
            | Message::Offset(..)) => self.update_next(message, cx),
        }
    }

    fn update_toggle_menu(&mut self, message: Message, cx: Context<'_>) -> Task<Msg> {
        match message {
            Message::ToggleMenu => {
                self.menu_open = !self.menu_open;
                Task::none()
            }
            Message::CloseMenu => {
                self.menu_open = false;
                Task::none()
            }
            Message::Refetch => {
                self.menu_open = false;
                let Some(song) = cx.song.cloned() else {
                    return Task::none();
                };
                Task::future(cx.services.clone().refetch_lyrics(song))
                    .map(|()| crate::Message::RetryLyrics)
            }
            Message::Copy => {
                let Some(song) = cx.song else {
                    return Task::none();
                };
                match cx.services.lyrics_text(&song.video_id) {
                    Some(lyrics) => {
                        self.copied = Some(song.video_id.clone());
                        iced::clipboard::write(lyrics)
                    }
                    None => Task::none(),
                }
            }
            Message::EditLyrics => {
                self.menu_open = false;
                let Some(song) = cx.song else {
                    return Task::none();
                };
                let text = cx.services.editable_lyrics(&song.video_id);
                self.sheet = Some(Sheet::Edit {
                    video_id: song.video_id.clone(),
                    title: song.title.clone(),
                    text: text_editor::Content::with_text(&text),
                });
                Task::none()
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }

    fn update_search_lyrics(&mut self, message: Message, cx: Context<'_>) -> Task<Msg> {
        match message {
            Message::SearchLyrics => {
                self.menu_open = false;
                let Some(song) = cx.song else {
                    return Task::none();
                };
                self.sheet = Some(Sheet::Search(Search {
                    video_id: song.video_id.clone(),
                    artist: ui::artists(&song.artists),
                    duration: song.duration as f64,
                    query: song.title.clone(),
                    searching: None,
                    results: None,
                    expanded: None,
                }));
                iced::widget::operation::focus(SEARCH_INPUT)
            }
            Message::Edit(action) => {
                if let Some(Sheet::Edit { text, .. }) = &mut self.sheet {
                    text.perform(action);
                }
                Task::none()
            }
            Message::SaveEdit => {
                let Some(Sheet::Edit { video_id, text, .. }) = &self.sheet else {
                    return Task::none();
                };
                let text = text.text();
                if text.trim().is_empty() {
                    return Task::none();
                }
                cx.services.save_lyrics(video_id, &text, None);
                self.sheet = None;
                Task::done(crate::Message::RetryLyrics)
            }
            Message::Query(query) => {
                if let Some(Sheet::Search(search)) = &mut self.sheet {
                    search.query = query;
                }
                Task::none()
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }

    fn update_search(&mut self, message: Message, cx: Context<'_>) -> Task<Msg> {
        match message {
            Message::Search => {
                let Some(Sheet::Search(search)) = &mut self.sheet else {
                    return Task::none();
                };
                let Some((title, artist)) = split_query(&search.query, &search.artist) else {
                    return Task::none();
                };
                let query = search.query.clone();
                search.searching = Some(query.clone());
                search.results = None;
                search.expanded = None;
                Task::perform(
                    cx.services
                        .clone()
                        .search_lyrics(title, artist, search.duration),
                    move |results| crate::Message::Lyrics(Message::Found(query.clone(), results)),
                )
            }
            Message::Found(query, results) => {
                if let Some(Sheet::Search(search)) = &mut self.sheet
                    && search.searching.as_ref() == Some(&query)
                {
                    search.searching = None;
                    search.results = Some(results);
                }
                Task::none()
            }
            Message::SearchOnline => {
                if let Some(Sheet::Search(search)) = &self.sheet {
                    let q = format!("{} lyrics", search.query.trim());
                    if let Ok(url) = reqwest::Url::parse_with_params(
                        "https://www.google.com/search",
                        [("q", q.trim())],
                    ) {
                        crate::comments::comments::open_link(url.as_str());
                    }
                }
                Task::none()
            }
            Message::Expand(id) => {
                if let Some(Sheet::Search(search)) = &mut self.sheet {
                    search.expanded = (search.expanded != Some(id)).then_some(id);
                }
                Task::none()
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }

    fn update_choose(&mut self, message: Message, cx: Context<'_>) -> Task<Msg> {
        match message {
            Message::Choose(id) => {
                let Some(Sheet::Search(search)) = &self.sheet else {
                    return Task::none();
                };
                let Some(result) = search.results.iter().flatten().find(|r| r.id == id) else {
                    return Task::none();
                };
                let raw = LyricsParsing::serialize_lines(&result.lines);
                cx.services
                    .save_lyrics(&search.video_id, &raw, Some(&result.provider_name));
                self.sheet = None;
                Task::done(crate::Message::RetryLyrics)
            }
            Message::CloseSheet => {
                self.sheet = None;
                Task::none()
            }
            Message::Karaoke(on) => {
                self.karaoke = on;
                self.changed = Some(Instant::now());
                cx.services.set_karaoke(on, cx.song);
                let mut prefs = cx.prefs.clone();
                if on {
                    prefs.karaoke_greeting_count += 1;
                }
                self.greeting = Some(Greeting {
                    started: Instant::now(),
                    frozen: None,
                    on,
                    wolf: prefs.karaoke_greeting_count.is_multiple_of(3),
                });
                if on {
                    Task::done(crate::Message::Settings(crate::settings::Message::Change(
                        prefs,
                    )))
                } else {
                    Task::none()
                }
            }
            Message::Frame => {
                if self
                    .greeting
                    .as_ref()
                    .is_some_and(|g| g.frozen.is_none() && g.time() > g.length() + PLAY_BACK)
                {
                    self.greeting = None;
                }
                Task::none()
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }

    fn update_check_refresh(&mut self, message: Message, cx: Context<'_>) -> Task<Msg> {
        match message {
            Message::CheckRefresh if cx.lyrics.is_some() && self.dev_sheet.is_some() => {
                match self.dev_sheet.take().as_deref() {
                    Some("search") => {
                        let open = self.update(Message::SearchLyrics, cx);
                        Task::batch([open, Task::done(crate::Message::Lyrics(Message::Search))])
                    }
                    Some("translate") => Task::done(translation::Message::Open.into()),
                    _ => self.update(Message::EditLyrics, cx),
                }
            }
            Message::CheckRefresh if cx.lyrics.is_some() && self.dev_share.is_some() => {
                let step = self.dev_share.take();
                let open = self.update(Message::ShareCard(None), cx);
                if let Some(composer) = &mut self.composer
                    && step.as_deref() == Some("style")
                {
                    if composer.picked.is_empty() {
                        composer.picked = (0..composer.lines.len().min(2)).collect();
                    }
                    return Task::batch([open, Task::done(crate::Message::Lyrics(Message::Next))]);
                }
                open
            }
            Message::CheckRefresh => {
                let token = cx.services.lyrics_refresh_token();
                if token == self.refresh_token {
                    return Task::none();
                }
                self.refresh_token = token;
                Task::done(crate::Message::RetryLyrics)
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }

    fn update_share_card(&mut self, message: Message, cx: Context<'_>) -> Task<Msg> {
        match message {
            Message::ShareCard(line) => {
                self.menu_open = false;
                let (Some(song), Some(lyrics)) = (cx.song, cx.lyrics) else {
                    return Task::none();
                };
                let lines: Vec<_> = lyrics
                    .lines
                    .iter()
                    .filter(|line| !lyrics_view::is_instrumental_marker(line))
                    .collect();
                // The line playing now starts ticked (Swift `loadLinesIfNeeded`).
                let t = cx.time + cx.prefs.lyrics_offset_seconds;
                let current = match line.and_then(|line| lyrics.lines.get(line)) {
                    Some(picked) => lines.iter().position(|line| std::ptr::eq(*line, picked)),
                    None => lines
                        .iter()
                        .rposition(|line| line.start_time.is_some_and(|start| start <= t)),
                };
                self.composer = Some(Composer {
                    title: song.title.clone(),
                    artist: ui::artists(&song.artists),
                    cover: cx.artwork.map(|artwork| artwork.image.clone()),
                    lines: lines.iter().map(|line| line.text.clone()).collect(),
                    starts: lines.iter().map(|line| line.start_time).collect(),
                    video_id: song.video_id.clone(),
                    picked: current.into_iter().collect(),
                    full: false,
                });
                // The ticked line in view, a little below the top (a one-line row is 40 px).
                let offset = current.map_or(0.0, |index| (index as f32 - 3.0).max(0.0) * 40.0);
                iced::widget::operation::scroll_to(
                    PICK_SCROLL,
                    scrollable::AbsoluteOffset { x: 0.0, y: offset },
                )
            }
            Message::Pick(index) => {
                if let Some(composer) = &mut self.composer {
                    if let Some(at) = composer.picked.iter().position(|&i| i == index) {
                        composer.picked.remove(at);
                        composer.full = false;
                    } else if composer.picked.len() < MAX_LINES {
                        composer.picked.push(index);
                        composer.picked.sort_unstable();
                    } else {
                        composer.full = true;
                    }
                }
                Task::none()
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }

    fn update_next(&mut self, message: Message, cx: Context<'_>) -> Task<Msg> {
        match message {
            Message::Next => {
                let Some(composer) = &self.composer else {
                    return Task::none();
                };
                if composer.picked.is_empty() {
                    return Task::none();
                }
                let content = crate::share_card::Content {
                    lines: composer
                        .picked
                        .iter()
                        .map(|&i| composer.lines[i].clone())
                        .collect(),
                    title: composer.title.clone(),
                    artist: composer.artist.clone(),
                    cover: composer.cover.clone(),
                    start_time: composer.picked.first().and_then(|&i| composer.starts[i]),
                    video_id: Some(composer.video_id.clone()),
                };
                Task::done(crate::Message::OpenStudio(content, true))
            }
            Message::CloseComposer => {
                self.composer = None;
                Task::none()
            }
            Message::Free(song) => {
                self.free = Some(song);
                Task::none()
            }
            Message::Follow => {
                self.free = None;
                Task::none()
            }
            Message::Offset(typed) => {
                let typed = offset_text(&typed);
                let offset = typed_offset(&typed);
                self.offset = typed;
                change_offset(cx.prefs, offset)
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }

    /// `showing`: the lyrics are on screen.
    pub fn subscription(&self, showing: bool) -> Subscription<Msg> {
        let mut list = Vec::new();
        if self.greeting.is_some() {
            list.push(
                iced::time::every(Duration::from_millis(33))
                    .map(|_| crate::Message::Lyrics(Message::Frame)),
            );
        }
        if self.translation.is_downloading() {
            list.push(
                iced::time::every(Duration::from_millis(250))
                    .map(|_| translation::Message::Frame.into()),
            );
        }
        if showing && (self.karaoke || self.dev_share.is_some() || self.dev_sheet.is_some()) {
            list.push(
                iced::time::every(Duration::from_secs(1))
                    .map(|_| crate::Message::Lyrics(Message::CheckRefresh)),
            );
        }
        Subscription::batch(list)
    }

    /// Swift `FullPlayerView`'s `.easeInOut(duration: 0.25)` on `showsKaraoke`:
    /// 1 with karaoke on, 0 off, in between just after the switch.
    pub fn karaoke_shift(&self) -> f32 {
        let on = f32::from(u8::from(self.karaoke));
        let Some(changed) = self.changed else {
            return on;
        };
        let x = (changed.elapsed().as_secs_f32() / 0.25).min(1.0);
        let eased = x * x * (3.0 - 2.0 * x);
        if self.karaoke { eased } else { 1.0 - eased }
    }

    /// Seconds since karaoke came on, while its lines still cascade in.
    pub fn cascade_time(&self) -> Option<f32> {
        let t = self.changed?.elapsed().as_secs_f32();
        (self.karaoke && t < CASCADE).then_some(t)
    }

    /// Swift `KaraokeCountdownOverlay` `replacesPlayButton`: the play button's
    /// size, 0 while the mascot stands in its place.
    pub fn play_scale(&self) -> f32 {
        let Some(greeting) = &self.greeting else {
            return 1.0;
        };
        let t = greeting.time();
        let length = greeting.length();
        if t < length {
            1.0 - spring(t, 0.3, 0.3)
        } else {
            spring(t - length, 0.35, 0.3)
        }
    }

    /// The karaoke greeting, standing where the play button is.
    pub fn greeting(&self) -> Option<Element<'_, Msg>> {
        self.greeting
            .as_ref()
            .filter(|g| g.time() < g.length())
            .map(greeting_view)
    }

    /// The song's lines were scrolled by hand, so they don't follow it.
    pub fn is_free(&self, video_id: &str) -> bool {
        self.free.as_deref() == Some(video_id)
    }

    /// True while a sheet is open: Escape closes it.
    pub fn close_sheet(&mut self) -> bool {
        self.sheet.take().is_some()
    }

    /// The share card composer or a lyrics sheet over the whole window, while one is open.
    pub fn overlay<'a>(&'a self, prefs: &'a SettingsStore) -> Option<Element<'a, Msg>> {
        let (body, close) = match (&self.composer, &self.sheet) {
            (Some(composer), _) => (picker(composer), Message::CloseComposer),
            (None, Some(Sheet::Edit { title, text, .. })) => {
                (edit_sheet(title, text), Message::CloseSheet)
            }
            (None, Some(Sheet::Search(search))) => (search_sheet(search), Message::CloseSheet),
            (None, Some(Sheet::Translate)) => (self.translation.sheet(prefs), Message::CloseSheet),
            (None, None) => return None,
        };
        let scrim = mouse_area(
            container(Space::new())
                .width(Length::Fill)
                .height(Length::Fill)
                .style(|_| container::Style {
                    background: Some(Background::Color(Color {
                        a: 0.6,
                        ..Color::BLACK
                    })),
                    ..container::Style::default()
                }),
        )
        .on_press(crate::Message::Lyrics(close));
        Some(opaque(stack![
            scrim,
            container(opaque(body)).center(Length::Fill)
        ]))
    }

    /// The lyrics header (the "⋯" button), the greeting, and the menu when it is open,
    /// over `lines`.
    pub fn around<'a>(
        &'a self,
        lines: Element<'a, Msg>,
        lyrics: Option<&'a Lyrics>,
        video_id: &'a str,
        prefs: &'a SettingsStore,
    ) -> Element<'a, Msg> {
        let mut layers = stack![lines];
        if let Some(banner) = self.translation.banner() {
            // Above Re-sync.
            let below = if self.is_free(video_id) { 66.0 } else { 16.0 };
            let place = container(banner).padding(Padding::new(16.0).bottom(below));
            layers = layers.push(place.center_x(Length::Fill).align_bottom(Length::Fill));
        }
        if self.menu_open {
            let catcher = mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
                .on_press(crate::Message::Lyrics(Message::CloseMenu));
            layers = layers.push(opaque(catcher)).push(
                container(opaque(self.menu(lyrics, video_id, prefs))).align_right(Length::Fill),
            );
        }
        layers.into()
    }

    /// The "⋯" that opens the options, at the end of the card's tabs.
    pub fn more_button<'a>(&self) -> Element<'a, Msg> {
        let open = self.menu_open;
        button(ui::icon(MORE, 22.0))
            .padding(8)
            .on_press(crate::Message::Lyrics(Message::ToggleMenu))
            .style(move |_, status| button::Style {
                background: (open || status == button::Status::Hovered)
                    .then_some(Background::Color(theme::pressed())),
                border: Border::default().rounded(crate::theme::PILL),
                ..button::Style::default()
            })
            .into()
    }

    fn menu<'a>(
        &'a self,
        lyrics: Option<&'a Lyrics>,
        video_id: &str,
        prefs: &'a SettingsStore,
    ) -> Element<'a, Msg> {
        let has_lines = lyrics.is_some_and(|lyrics| !lyrics.lines.is_empty());
        let change = |edit: fn(&mut SettingsStore, bool)| {
            move |on| {
                let mut prefs = prefs.clone();
                edit(&mut prefs, on);
                crate::Message::Settings(crate::settings::Message::Change(prefs))
            }
        };
        let offset = self.offset_control(prefs);
        let karaoke_note =
            (self.karaoke && lyrics.is_some_and(|lyrics| !lyrics.has_words())).then(|| {
                text("No word-timed lyrics found")
                    .size(12)
                    .color(theme::secondary())
            });
        let copied = self.copied.as_deref() == Some(video_id);
        let list = column![
            menu_action("Edit Lyrics…", None, Some(Message::EditLyrics)),
            menu_action("Search Lyrics…", None, Some(Message::SearchLyrics)),
            menu_action("Refetch Lyrics", None, Some(Message::Refetch)),
            menu_action(
                if copied { "Copied" } else { "Copy Lyrics" },
                None,
                has_lines.then_some(Message::Copy),
            ),
            menu_action(
                "Share Card…",
                None,
                has_lines.then_some(Message::ShareCard(None))
            ),
            divider(),
            offset,
            switch_row(
                "Show Interval Indicator",
                None,
                prefs.show_interval_indicator,
                change(|p, on| p.show_interval_indicator = on),
            ),
            switch_row(
                "Romanize Current Track",
                None,
                prefs.romanize_current_track,
                change(|p, on| p.romanize_current_track = on),
            ),
            Translation::menu_row(prefs),
            switch_row("Karaoke", karaoke_note, self.karaoke, |on| {
                crate::Message::Lyrics(Message::Karaoke(on))
            }),
        ]
        .spacing(2)
        .padding(6);
        // It scrolls where the lyrics' card is shorter than the menu.
        let list = scrollable(list).direction(theme::no_scrollbar());
        menu_panel(list)
    }

    /// The lyric offset: typed seconds, a reset, and a slider with fine steps.
    fn offset_control<'a>(&self, prefs: &'a SettingsStore) -> Element<'a, Msg> {
        let offset = prefs.lyrics_offset_seconds;
        // Typed, unless it changed some other way since.
        let offset_text = if typed_offset(&self.offset) == offset {
            self.offset.clone()
        } else {
            offset.to_string()
        };
        let set_offset = move |value: f64| {
            crate::Message::Settings(crate::settings::Message::Change(SettingsStore {
                lyrics_offset_seconds: ((value * 100.0).round() / 100.0).clamp(-3.0, 3.0),
                ..prefs.clone()
            }))
        };
        let step = |glyph, delta: f64| {
            crate::transport_button(glyph, 16.0, Some(set_offset(offset + delta)))
        };
        let mut offset_title = row![
            text("Lyric Offset")
                .size(14)
                .font(theme::weight(Weight::Medium))
                .width(Length::Fill),
            text_input("0", &offset_text)
                .on_input(|typed| crate::Message::Lyrics(Message::Offset(typed)))
                .size(13)
                .padding([4, 8])
                .width(64)
                .align_x(Alignment::End)
                .style(ui::field_style),
            text("s").size(13).color(theme::secondary()),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if offset != 0.0 {
            offset_title = offset_title.push(
                button(text("Reset").size(13).color(theme::accent_text()))
                    .padding([2, 6])
                    .on_press(set_offset(0.0))
                    .style(|_, _| button::Style::default()),
            );
        }
        column![
            offset_title,
            row![
                step(MINUS, -0.05),
                crate::design::focus::slides(
                    1,
                    None,
                    slider(-3.0..=3.0, offset.clamp(-3.0, 3.0), set_offset)
                        .step(0.1)
                        .style(crate::seek_style)
                ),
                step(PLUS, 0.05),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        ]
        .spacing(6)
        .padding([8, 14])
        .into()
    }
}

/// One row of the menu, dimmed when it has nothing to do.
pub(super) fn menu_action<'a>(
    label: &'a str,
    state: Option<&'a str>,
    message: Option<impl Into<Msg>>,
) -> Element<'a, Msg> {
    let enabled = message.is_some();
    let title = text(label).size(14).font(theme::weight(Weight::Medium));
    let state = state.map(|state| text(state).size(13).color(theme::secondary()));
    button(row![title.width(Length::Fill)].push(state).spacing(8))
        .width(Length::Fill)
        .padding([9, 14])
        .on_press_maybe(message.map(Into::into))
        .style(move |_, status| button::Style {
            background: (status == button::Status::Hovered)
                .then_some(Background::Color(theme::hover())),
            border: Border::default().rounded(crate::theme::PILL),
            text_color: if enabled {
                theme::text()
            } else {
                Color {
                    a: 0.4,
                    ..theme::text()
                }
            },
            ..button::Style::default()
        })
        .into()
}

/// The menu's solid panel: the lyrics under it would show through glass.
fn menu_panel<'a>(list: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    container(list.into())
        .width(MENU_WIDTH)
        .style(|_| container::Style {
            background: Some(Background::Color(theme::menu())),
            border: Border::default().rounded(18).width(1).color(theme::hover()),
            shadow: Shadow {
                color: Color {
                    a: 0.4,
                    ..Color::BLACK
                },
                offset: Vector::new(0.0, 12.0),
                blur_radius: 32.0,
            },
            ..container::Style::default()
        })
        .into()
}

/// A sheet's panel: solid, rounded, with a title row.
pub(super) fn sheet_panel<'a>(
    title: &str,
    trailing: Element<'a, Msg>,
    body: Element<'a, Msg>,
) -> Element<'a, Msg> {
    let header = row![
        text(ui::fit(title, 380.0, 18.0))
            .size(18)
            .font(theme::weight(Weight::Bold))
            .wrapping(text::Wrapping::None)
            .width(Length::Fill),
        trailing,
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    container(column![header, body].spacing(16))
        .width(560)
        .padding(22)
        .style(|_| container::Style {
            background: Some(Background::Color(theme::menu())),
            border: Border::default().rounded(22).width(1).color(theme::hover()),
            shadow: Shadow {
                color: Color {
                    a: 0.5,
                    ..Color::BLACK
                },
                offset: Vector::new(0.0, 16.0),
                blur_radius: 40.0,
            },
            ..container::Style::default()
        })
        .into()
}

/// A quiet text button of a sheet's header.
pub(super) fn sheet_button<'a>(
    label: &'a str,
    message: Option<impl Into<Msg>>,
    strong: bool,
) -> Element<'a, Msg> {
    let enabled = message.is_some();
    button(text(label).size(14).font(theme::weight(if strong {
        Weight::Bold
    } else {
        Weight::Medium
    })))
    .padding([7, 14])
    .on_press_maybe(message.map(Into::into))
    .style(move |_, status| button::Style {
        background: Some(Background::Color(match (strong, status) {
            (true, _) if enabled => theme::accent(),
            (_, button::Status::Hovered) => theme::pressed(),
            _ => theme::hover(),
        })),
        border: Border::default().rounded(crate::theme::PILL),
        text_color: match (strong && enabled, enabled) {
            (true, _) => theme::on_accent(),
            (_, true) => theme::text(),
            _ => Color {
                a: 0.4,
                ..theme::text()
            },
        },
        ..button::Style::default()
    })
    .into()
}

/// Swift `EditLyricsSheet`: the lyrics as editable text, timestamps included.
fn edit_sheet<'a>(title: &'a str, content: &'a text_editor::Content) -> Element<'a, Msg> {
    let can_save = !content.text().trim().is_empty();
    let buttons = row![
        sheet_button("Cancel", Some(Message::CloseSheet), false),
        sheet_button("Save", can_save.then_some(Message::SaveEdit), true),
    ]
    .spacing(8);
    let editor = text_editor(content)
        .on_action(|action| crate::Message::Lyrics(Message::Edit(action)))
        .size(14)
        .height(440)
        .padding(12)
        .style(|_, status| {
            let focused = matches!(status, text_editor::Status::Focused { .. });
            text_editor::Style {
                // Solid: the editor draws in its own layer, over which glass would show the page.
                background: Background::Color(theme::editor()),
                border: Border::default().rounded(12).width(1).color(if focused {
                    theme::accent()
                } else {
                    Color::TRANSPARENT
                }),
                placeholder: theme::secondary(),
                value: theme::text(),
                selection: Color {
                    a: 0.35,
                    ..theme::accent()
                },
            }
        });
    sheet_panel(title, buttons.into(), editor.into())
}

/// Swift `SearchLyricsSheet`: a query, then every provider's match.
fn search_sheet(search: &Search) -> Element<'_, Msg> {
    let field = text_input("Song title — e.g. Adele - Hello", &search.query)
        .id(SEARCH_INPUT)
        .on_input(|query| crate::Message::Lyrics(Message::Query(query)))
        .on_submit(crate::Message::Lyrics(Message::Search))
        .size(14)
        .padding([10, 14])
        .style(ui::field_style);
    let buttons = row![
        sheet_button("Cancel", Some(Message::CloseSheet), false),
        Space::new().width(Length::Fill),
        sheet_button("Search Online", Some(Message::SearchOnline), false),
        sheet_button(
            "Search",
            search.searching.is_none().then_some(Message::Search),
            true
        ),
    ]
    .spacing(8);
    let mut body = column![field, buttons].spacing(12);
    let note = |label: &'static str| {
        container(text(label).size(14).color(theme::secondary()))
            .center_x(Length::Fill)
            .padding([24, 0])
    };
    match &search.results {
        _ if search.searching.is_some() => body = body.push(note("Loading…")),
        Some(results) if results.is_empty() => body = body.push(note("Lyrics not found")),
        Some(results) => {
            let rows = results
                .iter()
                .map(|result| result_row(result, search.expanded));
            body = body.push(
                scrollable(column(rows).spacing(4).padding(Padding::ZERO.right(16)))
                    .direction(theme::no_scrollbar())
                    .height(Length::Shrink),
            );
        }
        None => {}
    }
    sheet_panel(
        "Search Lyrics",
        Space::new().into(),
        container(body).max_height(520.0).into(),
    )
}

/// A result: two lines of preview (all of them when expanded), the provider
/// and a mark when the lines are timed. A click keeps these lyrics.
fn result_row(result: &LyricSearchResult, expanded: Option<u64>) -> Element<'_, Msg> {
    let open = expanded == Some(result.id);
    let preview = if open {
        result
            .lines
            .iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        // Swift's `lineLimit(2)`: each preview line kept to one row.
        result
            .preview_text()
            .lines()
            .map(|line| ui::fit(line, 440.0, 14.0))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let mut caption = row![
        text(result.provider_name.clone())
            .size(12)
            .font(theme::weight(Weight::Medium))
            .color(theme::secondary())
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    if result.is_synced() {
        caption = caption.push(text("Synced").size(12).color(theme::accent_text()));
    }
    let chevron = button(ui::icon(
        if open {
            crate::comments::comments::icons::CHEVRON_UP
        } else {
            crate::comments::comments::icons::CHEVRON_DOWN
        },
        16.0,
    ))
    .padding(6)
    .on_press(crate::Message::Lyrics(Message::Expand(result.id)))
    .style(|_, status| button::Style {
        background: (status == button::Status::Hovered)
            .then_some(Background::Color(theme::pressed())),
        border: Border::default().rounded(14),
        ..button::Style::default()
    });
    let content = row![
        column![text(preview).size(14), caption]
            .spacing(6)
            .width(Length::Fill),
        chevron,
    ]
    .spacing(8);
    ui::clickable(
        content,
        Some(crate::Message::Lyrics(Message::Choose(result.id))),
        10.0,
    )
}

fn divider<'a>() -> Element<'a, Msg> {
    let line = container(Space::new().width(Length::Fill).height(1)).style(|_| container::Style {
        background: Some(Background::Color(theme::pressed())),
        ..container::Style::default()
    });
    container(line).padding([6, 8]).into()
}

pub(super) fn switch_row<'a>(
    label: &'a str,
    note: Option<text::Text<'a>>,
    on: bool,
    message: impl Fn(bool) -> Msg + 'a,
) -> Element<'a, Msg> {
    let title = column![text(label).size(14).font(theme::weight(Weight::Medium))].push(note);
    row![
        title.width(Length::Fill),
        crate::design::focus::stop(
            toggler(on)
                .on_toggle(message)
                .size(20)
                .style(crate::settings::toggle_style),
            10.0
        ),
    ]
    .spacing(12)
    .padding([8, 14])
    .align_y(Alignment::Center)
    .into()
}

/// Swift `KaraokeCountdownOverlay` as a function of time: the dog (or wolf)
/// pops up, cocks its head, barks three times and drops away; on stop it
/// rises, yawns and a 💤 drifts up.
fn greeting_view<'a>(greeting: &Greeting) -> Element<'a, Msg> {
    let (lift, bubbles) = greeting_motion(greeting);
    let mascot = text(if greeting.wolf { "🐺" } else { "🐶" }).size(12.0 + 40.0 * lift);
    let bubble_row = row(bubbles
        .into_iter()
        .map(|(word, progress)| bark_bubble(word, progress)));
    column![
        bubble_row,
        container(mascot)
            .height(Length::Fixed(56.0))
            .align_bottom(Length::Fixed(56.0)),
    ]
    .align_x(Alignment::Center)
    .into()
}

/// A cubic ease-out over 0..1.
fn ease(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

/// How far the mascot is up (0..1), and each bubble's word with its progress.
fn greeting_motion(greeting: &Greeting) -> (f32, Vec<(&'static str, f32)>) {
    let t = greeting.time();
    if !greeting.on {
        let lift = if t < 2.4 {
            ease(t / 0.5)
        } else {
            1.0 - ease((t - 2.4) / 0.6)
        };
        let sleep = if greeting.wolf { "🌙" } else { "💤" };
        return (lift, vec![(sleep, (t - 0.8) / 1.8)]);
    }
    let lift = if t < 1.8 {
        ease(t / 0.4)
    } else {
        1.0 - ease((t - 1.8) / 0.3)
    };
    let (words, starts) = if greeting.wolf {
        (["a-", "woo", "AWOOO!"], [0.9, 1.2, 1.5])
    } else {
        (["woof!", "woof!", "WOOF!"], [0.7, 1.0, 1.3])
    };
    // Each bark pops in, floats up and fades over 0.6 s.
    let bubbles = words
        .into_iter()
        .zip(starts)
        .map(|(word, start)| (word, (t - start) / 0.6))
        .collect();
    (lift, bubbles)
}

/// One bark's bubble, rising and fading as `progress` goes from 0 to 1.
fn bark_bubble<'a>(word: &'static str, progress: f32) -> Element<'a, Msg> {
    let shown = (0.0..1.0).contains(&progress);
    let alpha = if progress < 0.6 {
        1.0
    } else {
        1.0 - (progress - 0.6) / 0.4
    };
    let rise = 26.0 * ease(progress);
    let label = text(word)
        .size(if word.chars().any(char::is_uppercase) {
            17
        } else {
            13
        })
        .font(theme::weight(Weight::Black))
        .color(Color {
            a: alpha,
            ..Color::BLACK
        });
    let bubble = container(label)
        .padding([4, 10])
        .style(move |_| container::Style {
            background: Some(Background::Color(Color {
                a: alpha,
                ..Color::WHITE
            })),
            border: Border::default().rounded(14),
            ..container::Style::default()
        });
    // Keeps its slot while hidden, so the others do not jump.
    let slot: Element<'a, Msg> = if shown {
        bubble.into()
    } else {
        Space::new().into()
    };
    container(slot)
        .height(Length::Fixed(56.0))
        .padding(iced::Padding::ZERO.bottom(rise))
        .align_bottom(Length::Fixed(56.0))
        .width(Length::Fixed(74.0))
        .align_x(Alignment::Center)
        .into()
}

/// Step 1 (Swift `pickStep`): the lines with a tick each, up to four.
fn picker(composer: &Composer) -> Element<'_, Msg> {
    let counter = text(format!("{}/{MAX_LINES}", composer.picked.len()))
        .size(15)
        .font(theme::weight(Weight::Bold))
        .color(if composer.full {
            theme::readable(theme::CLOSE)
        } else {
            theme::secondary()
        });
    let header = row![
        ui::pill_button("Cancel", crate::Message::Lyrics(Message::CloseComposer)),
        column![
            text("Share Card")
                .size(18)
                .font(theme::weight(Weight::Bold)),
            counter,
        ]
        .align_x(Alignment::Center)
        .width(Length::Fill),
        ui::accent_button(
            "Next",
            None,
            (!composer.picked.is_empty()).then_some(crate::Message::Lyrics(Message::Next)),
        ),
    ]
    .align_y(Alignment::Center)
    .padding([16, 18]);
    let lines = column(
        composer
            .lines
            .iter()
            .enumerate()
            .map(|(index, line)| pick_row(index, line, composer.picked.contains(&index))),
    )
    .padding([0, 8]);
    let list = scrollable(lines)
        .id(PICK_SCROLL)
        .direction(theme::no_scrollbar())
        .height(Length::Fill);
    ui::glass_panel(
        11,
        24.0,
        Length::Fixed(560.0),
        Length::Fixed(620.0),
        column![header, list].padding(iced::Padding::ZERO.bottom(10)),
    )
}

/// One line with its tick, picked or not.
fn pick_row(index: usize, line: &str, on: bool) -> Element<'_, Msg> {
    let mark: Element<'_, Msg> = if on {
        container(ui::icon(TICK, 16.0).style(|_, _| iced::widget::svg::Style {
            color: Some(theme::on_accent()),
        }))
        .center(22)
        .style(|_| container::Style {
            background: Some(Background::Color(theme::accent())),
            border: Border::default().rounded(11),
            ..container::Style::default()
        })
        .into()
    } else {
        ui::icon(CIRCLE, 22.0)
            .style(|_, _| iced::widget::svg::Style {
                color: Some(Color {
                    a: 0.35,
                    ..theme::text()
                }),
            })
            .into()
    };
    button(
        row![
            mark,
            text(line)
                .size(15)
                .font(theme::weight(if on {
                    Weight::Semibold
                } else {
                    Weight::Normal
                }))
                .color(if on {
                    theme::text()
                } else {
                    theme::secondary()
                }),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([9, 14])
    .on_press(crate::Message::Lyrics(Message::Pick(index)))
    .style(|_, status| button::Style {
        background: (status == button::Status::Hovered)
            .then_some(Background::Color(theme::hover())),
        border: Border::default().rounded(crate::theme::PILL),
        ..button::Style::default()
    })
    .into()
}

const MORE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="#fff"><circle cx="5.5" cy="12" r="1.8"/><circle cx="12" cy="12" r="1.8"/><circle cx="18.5" cy="12" r="1.8"/></g></svg>"##;
pub(crate) const MINUS: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M6 12h12" stroke="#fff" stroke-width="2.2" stroke-linecap="round"/></svg>"##;
pub(crate) const PLUS: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M6 12h12M12 6v12" stroke="#fff" stroke-width="2.2" stroke-linecap="round"/></svg>"##;
const CIRCLE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="9" fill="none" stroke="#fff" stroke-width="1.8"/></svg>"##;
const TICK: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M5 12.5l4.5 4.5L19 7.5" fill="none" stroke="#fff" stroke-width="2.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;

#[cfg(test)]
mod tests {
    use super::{offset_text, split_query, typed_offset};

    #[test]
    fn a_typed_offset_keeps_only_a_number_up_to_ten_seconds() {
        assert_eq!(offset_text("-1.2.5s-"), "-1.25");
        assert_eq!(offset_text("123456789"), "1234567");
        assert_eq!(typed_offset("-1.25"), -1.25);
        assert_eq!(typed_offset("250"), 10.0);
        for unfinished in ["", "-", ".", "-0"] {
            assert_eq!(typed_offset(unfinished).to_string(), "0");
        }
    }

    #[test]
    fn a_query_with_a_dash_names_the_artist() {
        let q = |raw| split_query(raw, "Song Artist");
        assert_eq!(q("Adele - Hello"), Some(("Hello".into(), "Adele".into())));
        assert_eq!(q("  Hello "), Some(("Hello".into(), "Song Artist".into())));
        assert_eq!(q("- Hello"), Some(("- Hello".into(), "Song Artist".into())));
        assert_eq!(q("   "), None);
    }
}
