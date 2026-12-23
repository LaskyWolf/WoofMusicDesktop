//! `Trop/Audio/Lyrics/ShareCardStudio.swift`: the 9:16 share card (a
//! background, a framed cover, the picked lyric lines, stickers, the time and
//! a QR code) and the studio that styles it and saves it as a picture or a
//! looping video. Lyric cards and the song menu's Share Card both open it.

use std::f32::consts::{PI, TAU};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use crate::design::focus::button;
use iced::advanced::graphics::Mesh;
use iced::advanced::graphics::color::pack;
use iced::advanced::graphics::mesh::{Indexed, Renderer as _, SolidVertex2D};
use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::renderer::{self, Renderer as _};
use iced::advanced::widget::{Tree, Widget};
use iced::font::Weight;
use iced::gradient::Linear;
use iced::widget::canvas::{self, Frame, LineDash, Path, Stroke};
use iced::widget::{
    Space, column, container, image, mouse_area, pin, progress_bar, responsive, row, scrollable,
    stack, text,
};
use iced::{
    Alignment, Background, Border, Color, Element, Font, Gradient, Length, Point, Radians,
    Rectangle, Shadow, Size, Subscription, Task, Transformation, Vector, mouse,
};
use serde::{Deserialize, Serialize};
use trop::downloads::download_covers::LocalSong;
use trop::player::now_playing::PlayerDefaults;
use trop::recap::badge_tally::BadgeKind;
use trop::settings::settings_store::write_whole;

use crate::picture::{self, Painter};
use crate::{Message, stickers, theme, ui};

pub const WIDTH: f32 = 360.0;
pub const HEIGHT: f32 = 640.0;
/// One loop of the moving parts (Swift `ShareCardVideo.seconds`).
const LOOP_SECONDS: u32 = 4;
const PAPER: Color = Color::from_rgb(1.0, 0.98, 0.94);
const INK: Color = Color::from_rgb(0.11, 0.08, 0.13);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Backdrop {
    #[default]
    Glow,
    Equalizer,
    Paws,
    Halftone,
    Confetti,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FrameKind {
    #[default]
    Polaroid,
    Ticket,
    Cassette,
    Vinyl,
    Cd,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TextKind {
    #[default]
    Paper,
    Marker,
    Typewriter,
    Chat,
}

const BACKDROPS: [(Backdrop, &str); 5] = [
    (Backdrop::Glow, "Cover Glow"),
    (Backdrop::Equalizer, "Equalizer"),
    (Backdrop::Paws, "Paws"),
    (Backdrop::Halftone, "Halftone"),
    (Backdrop::Confetti, "Confetti"),
];
const FRAMES: [(FrameKind, &str); 5] = [
    (FrameKind::Polaroid, "Polaroid"),
    (FrameKind::Ticket, "Ticket"),
    (FrameKind::Cassette, "Cassette"),
    (FrameKind::Vinyl, "Vinyl"),
    (FrameKind::Cd, "CD"),
];
const TEXTS: [(TextKind, &str); 4] = [
    (TextKind::Paper, "Paper"),
    (TextKind::Marker, "Marker"),
    (TextKind::Typewriter, "Typewriter"),
    (TextKind::Chat, "Chat"),
];

/// The last look, kept for the next card (Swift's `shareCard.*` keys).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Style {
    pub background: Backdrop,
    pub frame: FrameKind,
    pub text: TextKind,
    pub palette: usize,
    pub shows_timestamp: bool,
    pub shows_code: bool,
    /// The colour the palettes are mixed from. Not kept: each card starts on
    /// the app's accent.
    #[serde(skip)]
    pub color: Color,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            background: Backdrop::Glow,
            frame: FrameKind::Polaroid,
            text: TextKind::Paper,
            palette: 0,
            shows_timestamp: true,
            shows_code: false,
            color: theme::accent(),
        }
    }
}

impl Style {
    fn path() -> Option<PathBuf> {
        PlayerDefaults::default_path().map(|path| path.with_file_name("share_card.json"))
    }

    fn load() -> Self {
        Self::path()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn save(self) -> Task<Message> {
        let Some(path) = Self::path() else {
            return Task::none();
        };
        Task::future(tokio::task::spawn_blocking(move || {
            if let Ok(json) = serde_json::to_vec(&self)
                && let Err(error) = write_whole(&path, &json)
            {
                log::warn!("Share card look not saved: {error}");
            }
        }))
        .discard()
    }
}

/// What a card shows, whatever its look.
#[derive(Clone, Debug)]
pub struct Content {
    pub lines: Vec<String>,
    pub title: String,
    pub artist: String,
    pub cover: Option<image::Handle>,
    /// Where the first picked line starts, in seconds; `None` for a song card.
    pub start_time: Option<f64>,
    pub video_id: Option<String>,
}

impl Content {
    /// The song link; with `at_line`, it starts playback at the first picked line.
    fn link(&self, at_line: bool) -> Option<String> {
        let id = self
            .video_id
            .as_ref()
            .filter(|id| !LocalSong::is_local(id))?;
        let mut address = format!("https://music.youtube.com/watch?v={id}");
        if at_line && let Some(start) = self.start_time.filter(|s| *s >= 1.0) {
            address += &format!("&t={}", start as i64);
        }
        Some(address)
    }
}

/// How many palettes the card offers.
const PALETTES: usize = 5;

/// Three of `accent`'s shades: deep, dark, the accent, light and pale.
/// Each palette is a different mix of them.
fn palette(accent: Color, index: usize) -> [Color; 3] {
    let deep = mix(accent, Color::BLACK, 0.7);
    let dark = mix(accent, Color::BLACK, 0.4);
    let light = mix(accent, Color::WHITE, 0.35);
    let pale = mix(accent, Color::WHITE, 0.75);
    match index % PALETTES {
        0 => [deep, accent, light],
        1 => [dark, light, pale],
        2 => [deep, dark, accent],
        3 => [accent, light, pale],
        _ => [deep, accent, pale],
    }
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    Color::from_rgb(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
    )
}

fn alpha(color: Color, a: f32) -> Color {
    Color { a, ..color }
}

/// A badge's sticker on the card, placed by the user.
#[derive(Clone, Debug)]
struct Sticker {
    badge: BadgeKind,
    /// Centre, as a fraction of the card's width and height.
    x: f32,
    y: f32,
    scale: f32,
}

struct Drag {
    index: usize,
    moved: bool,
}

/// The tray's tabs; Text shows only on a lyric card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Look,
    Frame,
    Text,
    Colours,
    Stickers,
    Extras,
}

/// The action bar's two menus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Copy,
    Save,
}

pub struct Studio {
    content: Content,
    style: Style,
    tab: Tab,
    menu: Option<Menu>,
    stickers: Vec<Sticker>,
    /// The badges the account has earned, whose stickers it can use;
    /// `None` while they're counted.
    earned: Option<Vec<BadgeKind>>,
    drag: Option<Drag>,
    started: Instant,
    phase: f32,
    code: Option<image::Handle>,
    making: Option<Output>,
    made: Option<(Output, Made)>,
    /// How many of the video's pictures are ready.
    drawn: Arc<AtomicU32>,
    copied: bool,
    /// Back returns to the lyric picker.
    pub from_lyrics: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    Image,
    Video,
    Copy,
}

/// The saved file, unless it's only copied.
type Made = Result<Option<PathBuf>, String>;

#[derive(Debug, Clone)]
pub enum Msg {
    Background(Backdrop),
    Frame(FrameKind),
    Text(TextKind),
    Palette(usize),
    /// The card's colour, by accent name.
    Color(&'static str),
    Tab(Tab),
    /// Opens or closes a menu of the action bar.
    Menu(Option<Menu>),
    Timestamp(bool),
    Code(bool),
    AddSticker(BadgeKind),
    /// The badges the account has earned.
    Earned(Vec<BadgeKind>),
    ClearStickers,
    /// The button went down on this sticker.
    Grab(usize),
    /// The cursor moved over the card, in card points.
    Move(Point),
    Release,
    /// The wheel turned over this sticker.
    Resize(usize, f32),
    Shuffle,
    Tick,
    CopyLink,
    Make(Output),
    /// For the studio that started then: it can be another by now.
    Made(Instant, Made),
    /// Back to the lyric picker, or closes a song card.
    Back,
    Done,
}

/// A value in 0..1 that changes with each call (Swift's `.random`).
fn random() -> f32 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    noise(nanos as usize, 7)
}

impl Studio {
    pub fn new(content: Content, from_lyrics: bool) -> Self {
        let mut studio = Self {
            content,
            style: Style::load(),
            tab: Tab::Look,
            menu: None,
            stickers: Vec::new(),
            earned: None,
            drag: None,
            started: Instant::now(),
            phase: 0.3,
            code: None,
            making: None,
            made: None,
            drawn: Arc::default(),
            copied: false,
            from_lyrics,
        };
        studio.refresh_code();
        studio
    }

    fn refresh_code(&mut self) {
        self.code = self
            .style
            .shows_code
            .then(|| self.content.link(self.style.shows_timestamp))
            .flatten()
            .and_then(|link| qr_code(&link));
    }

    /// `Back` and `Done` are the app's: they close the studio.
    pub fn update(&mut self, message: Msg) -> Task<Message> {
        match message {
            message @ (Msg::Background(..)
            | Msg::Frame(..)
            | Msg::Text(..)
            | Msg::Palette(..)
            | Msg::Color(..)
            | Msg::Timestamp(..)
            | Msg::Code(..)
            | Msg::Shuffle
            | Msg::AddSticker(..)
            | Msg::ClearStickers) => self.update_background(message),
            message @ (Msg::Grab(..)
            | Msg::Move(..)
            | Msg::Release
            | Msg::Resize(..)
            | Msg::Tick
            | Msg::CopyLink) => self.update_grab(message),
            Msg::Earned(earned) => {
                self.earned = Some(earned);
                Task::none()
            }
            Msg::Tab(tab) => {
                self.tab = tab;
                self.menu = None;
                Task::none()
            }
            Msg::Menu(menu) => {
                self.menu = menu;
                Task::none()
            }
            message @ (Msg::Make(..) | Msg::Made(..) | Msg::Back | Msg::Done) => {
                self.update_make(message)
            }
        }
    }

    fn update_background(&mut self, message: Msg) -> Task<Message> {
        let restyled = match message {
            Msg::Background(kind) => {
                self.style.background = kind;
                true
            }
            Msg::Frame(kind) => {
                self.style.frame = kind;
                true
            }
            Msg::Text(kind) => {
                self.style.text = kind;
                true
            }
            Msg::Palette(index) => {
                self.style.palette = index;
                true
            }
            Msg::Color(name) => {
                self.style.color = theme::accent_named(name);
                true
            }
            Msg::Timestamp(on) => {
                self.style.shows_timestamp = on;
                self.refresh_code();
                true
            }
            Msg::Code(on) => {
                self.style.shows_code = on;
                self.refresh_code();
                true
            }
            Msg::Shuffle => {
                let pick = |n: usize, salt: usize| {
                    (noise(random().to_bits() as usize, salt) * n as f32) as usize % n
                };
                self.style.background = BACKDROPS[pick(5, 1)].0;
                self.style.frame = FRAMES[pick(5, 2)].0;
                self.style.text = TEXTS[pick(4, 3)].0;
                self.style.palette = pick(PALETTES, 4);
                true
            }
            Msg::AddSticker(badge) => {
                self.stickers.push(Sticker {
                    badge,
                    x: 0.25 + 0.5 * random(),
                    y: 0.3 + 0.4 * noise(random().to_bits() as usize, 9),
                    scale: 1.0,
                });
                false
            }
            Msg::ClearStickers => {
                self.stickers.clear();
                false
            }
            _ => unreachable!("`update` sends only these here"),
        };
        if restyled {
            self.made = None;
            return self.style.save();
        }
        Task::none()
    }

    fn update_grab(&mut self, message: Msg) -> Task<Message> {
        let restyled = match message {
            Msg::Grab(index) => {
                self.drag = Some(Drag {
                    index,
                    moved: false,
                });
                false
            }
            Msg::Move(point) => {
                if let Some(drag) = &mut self.drag
                    && let Some(sticker) = self.stickers.get_mut(drag.index)
                {
                    drag.moved = true;
                    sticker.x = (point.x / WIDTH).clamp(0.05, 0.95);
                    sticker.y = (point.y / HEIGHT).clamp(0.05, 0.95);
                }
                false
            }
            // Swift: a tap removes a sticker; a drag moves it.
            Msg::Release => {
                if let Some(drag) = self.drag.take()
                    && !drag.moved
                    && drag.index < self.stickers.len()
                {
                    self.stickers.remove(drag.index);
                }
                false
            }
            Msg::Resize(index, delta) => {
                if let Some(sticker) = self.stickers.get_mut(index) {
                    sticker.scale = (sticker.scale * (1.0 + delta * 0.1)).clamp(0.5, 3.0);
                }
                false
            }
            Msg::Tick => {
                // It holds still while it's made, as in Swift.
                if self.making.is_none() {
                    self.phase = (self.started.elapsed().as_secs_f32() / LOOP_SECONDS as f32) % 1.0;
                }
                false
            }
            Msg::CopyLink => {
                self.copied = true;
                self.menu = None;
                return match self.content.link(self.style.shows_timestamp) {
                    Some(link) => iced::clipboard::write(link),
                    None => Task::none(),
                };
            }
            _ => unreachable!("`update` sends only these here"),
        };
        if restyled {
            self.made = None;
            return self.style.save();
        }
        Task::none()
    }

    fn update_make(&mut self, message: Msg) -> Task<Message> {
        let restyled = match message {
            Msg::Make(output) => {
                if self.making.is_some() {
                    return Task::none();
                }
                self.making = Some(output);
                self.menu = None;
                self.made = None;
                self.drawn.store(0, Ordering::Relaxed);
                let (content, style) = (self.content.clone(), self.style);
                let (stickers, phase) = (self.stickers.clone(), self.phase);
                let (code, drawn) = (self.code.clone(), self.drawn.clone());
                let id = self.started;
                return Task::perform(
                    tokio::task::spawn_blocking(move || {
                        let mut painter = Painter::new(content.cover.iter().chain(&code))?;
                        let mut draw = |phase| {
                            let card =
                                card(&content, style, &stickers, phase, code.as_ref(), false);
                            painter.draw(card, Size::new(WIDTH, HEIGHT))
                        };
                        let name = format!("{} – {}", content.title, content.artist);
                        match output {
                            Output::Image => picture::save(&draw(phase), &name).map(Some),
                            Output::Video => picture::save_video(LOOP_SECONDS, &name, &drawn, draw),
                            Output::Copy => picture::copy(draw(phase)).map(|()| None),
                        }
                    }),
                    move |made| {
                        let made = made.unwrap_or_else(|error| Err(error.to_string()));
                        Message::Studio(Msg::Made(id, made))
                    },
                );
            }
            Msg::Made(id, made) => {
                if id == self.started
                    && let Some(output) = self.making.take()
                {
                    if let Err(error) = &made {
                        log::warn!("Share card not made ({output:?}): {error}");
                    }
                    self.made = Some((output, made));
                }
                false
            }
            Msg::Back | Msg::Done => false,
            _ => unreachable!("`update` sends only these here"),
        };
        if restyled {
            self.made = None;
            return self.style.save();
        }
        Task::none()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut list = Vec::new();
        // ponytail: 30 fps while the studio is open; Swift pauses with Reduce Motion.
        list.push(iced::time::every(Duration::from_millis(33)).map(|_| Message::Studio(Msg::Tick)));
        if self.drag.is_some() {
            list.push(iced::event::listen_with(|event, _, _| match event {
                iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                    Some(Message::Studio(Msg::Release))
                }
                _ => None,
            }));
        }
        Subscription::batch(list)
    }

    /// The window is the room it has: below 688 px the options scroll and the
    /// card scrolls, so Save, Cancel and Done stay reachable.
    pub fn view(&self) -> Element<'_, Message> {
        responsive(|window| {
            container(self.panel(window.height))
                .center(Length::Fill)
                .into()
        })
        .into()
    }

    fn panel(&self, window_height: f32) -> Element<'_, Message> {
        let height = (HEIGHT + 48.0).min((window_height - 24.0).max(240.0));
        let card = mouse_area(card(
            &self.content,
            self.style,
            &self.stickers,
            self.phase,
            self.code.as_ref(),
            true,
        ))
        .on_move(|point| Message::Studio(Msg::Move(point)));
        let card = container(card).style(|_| container::Style {
            border: Border::default().rounded(20),
            shadow: Shadow {
                color: alpha(Color::BLACK, 0.3),
                offset: Vector::new(0.0, 8.0),
                blur_radius: 16.0,
            },
            ..container::Style::default()
        });
        let card: Element<'_, Message> = if height < HEIGHT + 48.0 {
            scrollable(card).direction(theme::no_scrollbar()).into()
        } else {
            card.into()
        };
        let side = self.tray(height - 48.0);
        let content = row![card, side].spacing(28).padding(24);
        ui::glass_panel(
            11,
            24.0,
            Length::Fixed(WIDTH + TRAY + 28.0 + 48.0),
            Length::Fixed(height),
            content,
        )
    }

    /// The header, the tabs, the open tab's options and the action bar.
    fn tray(&self, height: f32) -> Element<'_, Message> {
        let close = button(container(text("✕").size(15)).center(34))
            .padding(0)
            .on_press(Message::Studio(Msg::Back))
            .style(round_button);
        let header = row![
            crate::downloads::downloads::hint(
                close,
                if self.from_lyrics { "Back" } else { "Cancel" }.to_owned()
            ),
            column![
                text("Share card")
                    .size(20)
                    .font(theme::weight(Weight::Bold)),
                text(ui::fit(&self.content.title, TRAY - 150.0, 12.0))
                    .size(12)
                    .color(theme::secondary()),
            ]
            .width(Length::Fill),
            chip("Shuffle".into(), false, Message::Studio(Msg::Shuffle)),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let options: Element<'_, Message> = match self.tab {
            Tab::Look => self.look_tiles(),
            Tab::Frame => self.frame_tiles(),
            Tab::Text => chips(
                TEXTS
                    .iter()
                    .map(|&(kind, label)| (label.into(), self.style.text == kind, Msg::Text(kind)))
                    .collect(),
            ),
            Tab::Colours => self.colours(),
            Tab::Stickers => column![
                self.sticker_row(),
                text("Drag to move, scroll to resize, click to remove.")
                    .size(11)
                    .color(theme::secondary()),
            ]
            .spacing(8)
            .into(),
            Tab::Extras => self.toggles(),
        };
        column![
            header,
            self.tabs(),
            scrollable(container(options).padding(iced::Padding::ZERO.top(4)))
                .direction(theme::no_scrollbar())
                .height(Length::Fill),
            self.actions(),
        ]
        .spacing(14)
        .width(Length::Fixed(TRAY))
        .height(Length::Fixed(height))
        .into()
    }

    /// The tabs this card has: Text only with lyric lines, Extras only when it
    /// can show the time or a QR code.
    fn tabs(&self) -> Element<'_, Message> {
        let extras = self.content.start_time.is_some() || self.content.link(false).is_some();
        let tabs = [
            (Tab::Look, "Look", true),
            (Tab::Frame, "Frame", true),
            (Tab::Text, "Text", !self.content.lines.is_empty()),
            (Tab::Colours, "Colours", true),
            (Tab::Stickers, "Stickers", true),
            (Tab::Extras, "Extras", extras),
        ];
        let tabs = tabs.into_iter().filter(|tab| tab.2).map(|(tab, label, _)| {
            let on = self.tab == tab;
            button(
                container(text(label).size(12).font(theme::weight(Weight::Semibold)))
                    .center_x(Length::Fill),
            )
            .width(Length::Fill)
            .padding([6, 2])
            .on_press(Message::Studio(Msg::Tab(tab)))
            .style(move |_, status| button::Style {
                background: Some(Background::Color(match (on, status) {
                    (true, _) => theme::pressed(),
                    (false, button::Status::Hovered) => theme::hover(),
                    (false, _) => Color::TRANSPARENT,
                })),
                border: Border::default().rounded(theme::PILL),
                text_color: if on {
                    theme::text()
                } else {
                    theme::secondary()
                },
                ..button::Style::default()
            })
            .into()
        });
        container(iced::widget::Row::with_children(tabs).spacing(2))
            .padding(3)
            .style(|_| container::Style {
                background: Some(Background::Color(theme::hover())),
                border: Border::default().rounded(theme::PILL),
                ..container::Style::default()
            })
            .into()
    }

    /// A small picture of each look in the card's colours.
    fn look_tiles(&self) -> Element<'_, Message> {
        let style = self.style;
        tiles(
            self.content.cover.as_ref(),
            BACKDROPS.iter().map(|&(kind, label)| {
                let look = Style {
                    background: kind,
                    ..style
                };
                (label, style.background == kind, Msg::Background(kind), look)
            }),
        )
    }

    /// A small picture of each frame on the card's look.
    fn frame_tiles(&self) -> Element<'_, Message> {
        let style = self.style;
        tiles(
            self.content.cover.as_ref(),
            FRAMES.iter().map(|&(kind, label)| {
                let look = Style {
                    frame: kind,
                    ..style
                };
                (label, style.frame == kind, Msg::Frame(kind), look)
            }),
        )
    }

    /// The card's colour, then the five mixes of it.
    fn colours(&self) -> Element<'_, Message> {
        let mut hint = row![
            text("Starts on your accent colour.")
                .size(12)
                .color(theme::secondary())
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if self.style.color != theme::accent() {
            let accent = theme::ACCENTS
                .iter()
                .find(|(_, color)| *color == theme::accent())
                .map_or("Default", |(name, _)| *name);
            hint = hint.push(
                button(
                    text("Use my accent")
                        .size(12)
                        .font(theme::weight(Weight::Semibold))
                        .color(theme::accent_text()),
                )
                .padding(0)
                .style(|_, _| button::Style::default())
                .on_press(Message::Studio(Msg::Color(accent))),
            );
        }
        column![
            group("Colour"),
            ui::accent_picker(self.style.color, 6, |name| Message::Studio(Msg::Color(
                name
            ))),
            group("Mix"),
            self.swatches(),
            hint,
        ]
        .spacing(10)
        .into()
    }

    /// One round swatch per colour palette.
    fn swatches(&self) -> Element<'_, Message> {
        let style = self.style;
        row((0..PALETTES).map(|index| {
            let [a, b, _] = palette(style.color, index);
            let selected = style.palette == index;
            button(Space::new().width(30).height(30))
                .padding(0)
                .on_press(Message::Studio(Msg::Palette(index)))
                .style(move |_, _| button::Style {
                    background: Some(Background::Gradient(Gradient::Linear(
                        Linear::new(Radians(2.4)).add_stop(0.0, b).add_stop(1.0, a),
                    ))),
                    border: Border::default()
                        .rounded(15)
                        .width(if selected { 3 } else { 1 })
                        .color(if selected {
                            theme::text()
                        } else {
                            theme::pressed()
                        }),
                    ..button::Style::default()
                })
                .into()
        }))
        .spacing(10)
        .into()
    }

    /// The stickers of the badges the account has earned, with Clear first
    /// once a sticker is on the card.
    fn sticker_row(&self) -> Element<'_, Message> {
        let Some(earned) = &self.earned else {
            return Space::new().height(34).into();
        };
        if earned.is_empty() {
            return text("Earn badges in Profile to unlock stickers.")
                .size(12)
                .color(theme::secondary())
                .into();
        }
        let mut stickers = earned
            .iter()
            .map(|&badge| {
                let art = crate::recap::badge_art::art(badge);
                crate::downloads::downloads::hint(
                    button(container(stickers::sticker(art, 26.0, 0.0)).center(40))
                        .padding(0)
                        .on_press(Message::Studio(Msg::AddSticker(badge)))
                        .style(round_button),
                    badge.name().to_owned(),
                )
            })
            .collect::<Vec<Element<'_, Message>>>();
        if !self.stickers.is_empty() {
            stickers.insert(
                0,
                button(
                    container(text("Clear").size(12).color(theme::readable(theme::CLOSE)))
                        .center_y(40),
                )
                .padding([0, 10])
                .on_press(Message::Studio(Msg::ClearStickers))
                .style(round_button)
                .into(),
            );
        }
        let count = text(format!(
            "{} of {} badges earned. Earn more in Profile.",
            earned.len(),
            BadgeKind::ALL.len()
        ))
        .size(12)
        .color(theme::secondary());
        column![
            iced::widget::Row::with_children(stickers)
                .spacing(4)
                .wrap()
                .vertical_spacing(4),
            count,
        ]
        .spacing(8)
        .into()
    }

    /// The Time and QR Code switches, each shown only when the card can have it.
    fn toggles(&self) -> Element<'_, Message> {
        let style = self.style;
        let mut toggles = row![].spacing(6);
        if self.content.start_time.is_some() {
            toggles = toggles.push(chip(
                "Time".into(),
                style.shows_timestamp,
                Message::Studio(Msg::Timestamp(!style.shows_timestamp)),
            ));
        }
        if self.content.link(false).is_some() {
            toggles = toggles.push(chip(
                "QR Code".into(),
                style.shows_code,
                Message::Studio(Msg::Code(!style.shows_code)),
            ));
        }
        toggles.into()
    }

    /// The status line, the open menu's choices and the bar: Copy, Save, Done.
    fn actions(&self) -> Element<'_, Message> {
        let make = |output| {
            let idle = self.making.is_none();
            idle.then_some(Message::Studio(Msg::Make(output)))
        };
        let label = |output, idle, making| {
            if self.making == Some(output) {
                making
            } else {
                idle
            }
        };
        let toggle = |menu: Menu, [closed, open_label]: [&'static str; 2]| {
            let open = self.menu == Some(menu);
            ui::pill_button(
                if open { open_label } else { closed },
                Message::Studio(Msg::Menu((!open).then_some(menu))),
            )
        };
        let choices: Option<Element<'_, Message>> = self.menu.map(|menu| {
            let mut choices = row![].spacing(8);
            match menu {
                Menu::Copy => {
                    choices = choices.push(ui::pill_button(
                        label(Output::Copy, "Copy Image", "Copying…"),
                        make(Output::Copy),
                    ));
                    if self.content.link(false).is_some() {
                        choices = choices
                            .push(ui::pill_button("Copy Link", Message::Studio(Msg::CopyLink)));
                    }
                }
                Menu::Save => {
                    choices = choices
                        .push(ui::pill_button(
                            label(Output::Image, "Save Image", "Saving…"),
                            make(Output::Image),
                        ))
                        .push(ui::pill_button(
                            label(Output::Video, "Save Video", "Saving…"),
                            make(Output::Video),
                        ));
                }
            }
            container(choices)
                .padding(8)
                .style(|_| container::Style {
                    background: Some(Background::Color(theme::hover())),
                    border: Border::default().rounded(18),
                    ..container::Style::default()
                })
                .into()
        });
        let copied = self.copied.then(|| {
            text("The link is copied.")
                .size(12)
                .color(theme::secondary())
        });
        column![]
            .push(self.status())
            .push(copied)
            .push(choices)
            .push(
                row![
                    toggle(Menu::Copy, ["Copy ▾", "Copy ▴"]),
                    toggle(Menu::Save, ["Save ▾", "Save ▴"]),
                    Space::new().width(Length::Fill),
                    ui::accent_button("Done", None, Some(Message::Studio(Msg::Done))),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .spacing(8)
            .into()
    }

    /// How far along the video is, or how the last thing made went.
    fn status(&self) -> Option<Element<'_, Message>> {
        if self.making == Some(Output::Video) {
            let drawn = self.drawn.load(Ordering::Relaxed) as f32;
            let all = picture::frames(LOOP_SECONDS) as f32;
            return Some(
                column![
                    text(if drawn < all {
                        "Drawing the video…"
                    } else {
                        "Finishing the video…"
                    })
                    .size(12)
                    .color(theme::secondary()),
                    progress_bar(0.0..=all, drawn).girth(4).style(|_| {
                        progress_bar::Style {
                            background: theme::hover().into(),
                            bar: theme::accent().into(),
                            border: Border::default().rounded(2),
                        }
                    }),
                ]
                .spacing(6)
                .into(),
            );
        }
        let line = match self.made.as_ref()? {
            (_, Ok(Some(path))) => format!("Saved to {}", path.display()),
            (Output::Copy, Ok(None)) => "The image is copied.".to_owned(),
            // Only closing the studio stops a video.
            (_, Ok(None)) => return None,
            (Output::Image, Err(error)) => format!("The image was not saved: {error}"),
            (Output::Copy, Err(error)) => format!("The image was not copied: {error}"),
            (Output::Video, Err(error)) => format!("The video was not saved: {error}"),
        };
        let failed = matches!(self.made, Some((_, Err(_))));
        let color = if failed {
            theme::readable(theme::CLOSE)
        } else {
            theme::secondary()
        };
        Some(text(line).size(12).color(color).into())
    }
}

const TRAY: f32 = 360.0;
/// A small card in the Look and Frame tabs.
const TILE: Size = Size::new(58.0, 103.0);

/// A wrapping row of small cards with their names.
fn tiles<'a>(
    cover: Option<&image::Handle>,
    options: impl Iterator<Item = (&'static str, bool, Msg, Style)>,
) -> Element<'a, Message> {
    let tiles = options.map(|(label, on, msg, look)| {
        // A canvas draws its pictures over its shapes, so the frame, the
        // cover and what lies on the cover are three layers.
        let cover = cover.cloned();
        let picture = stack![
            paint(TILE.width, TILE.height, move |frame, size| {
                sketch(frame, size, look);
            }),
            paint(TILE.width, TILE.height, move |frame, size| {
                if let Some(cover) = &cover {
                    sketch_cover(frame, size, look.frame, cover);
                }
            }),
            paint(TILE.width, TILE.height, move |frame, size| {
                sketch_over(frame, size, look.frame);
            }),
        ];
        let picture = container(picture)
            .padding(2)
            .style(move |_| container::Style {
                border: Border::default().rounded(11).width(2).color(if on {
                    theme::accent()
                } else {
                    Color::TRANSPARENT
                }),
                ..container::Style::default()
            });
        button(
            column![
                picture,
                text(label)
                    .size(11)
                    .font(theme::weight(Weight::Semibold))
                    .color(if on {
                        theme::text()
                    } else {
                        theme::secondary()
                    }),
            ]
            .spacing(5)
            .align_x(Alignment::Center),
        )
        .padding(0)
        .on_press(Message::Studio(msg))
        .style(|_, _| button::Style::default())
        .into()
    });
    iced::widget::Row::with_children(tiles)
        .spacing(10)
        .wrap()
        .vertical_spacing(12)
        .into()
}

/// A card drawn small: its look still, and its frame as a simple shape.
fn sketch(frame: &mut Frame, size: Size, look: Style) {
    let colors = palette(look.color, look.palette);
    let k = size.width / WIDTH;
    let card = Path::rounded_rectangle(Point::ORIGIN, size, 8.0.into());
    frame.fill(&card, colors[0]);
    frame.with_save(|frame| {
        frame.scale(k);
        let full = Size::new(WIDTH, HEIGHT);
        if look.background == Backdrop::Glow {
            for light in Light::glows(colors, 0.3) {
                frame.fill(
                    &Path::circle(light.center, light.radius * 0.6),
                    alpha(light.color, 0.55),
                );
            }
        }
        backdrop(frame, full, look.background, colors, 0.3);
        let paper = Color::from_rgb(1.0, 0.97, 0.9);
        let dark = Color::from_rgb(0.13, 0.13, 0.15);
        match look.frame {
            FrameKind::Polaroid => {
                frame.fill_rectangle(
                    Point::new(77.0, 52.0),
                    Size::new(206.0, 262.0),
                    Color::WHITE,
                );
                frame.fill_rectangle(Point::new(88.0, 63.0), Size::new(184.0, 184.0), colors[1]);
            }
            FrameKind::Ticket => {
                frame.with_save(|frame| {
                    frame.translate(Vector::new(28.0, 200.0));
                    frame.fill(&ticket_shape(Size::new(304.0, 142.0)), paper);
                });
                frame.fill_rectangle(Point::new(50.0, 216.0), Size::new(110.0, 110.0), colors[1]);
            }
            FrameKind::Cassette => {
                frame.fill(
                    &Path::rounded_rectangle(
                        Point::new(24.0, 150.0),
                        Size::new(312.0, 198.0),
                        14.0.into(),
                    ),
                    dark,
                );
                frame.fill_rectangle(Point::new(46.0, 166.0), Size::new(268.0, 128.0), colors[1]);
            }
            FrameKind::Vinyl => {
                frame.fill(&Path::circle(Point::new(230.0, 152.0), 100.0), dark);
                frame.fill_rectangle(Point::new(60.0, 52.0), Size::new(200.0, 200.0), colors[1]);
            }
            FrameKind::Cd => {
                let middle = Point::new(180.0, 177.0);
                frame.fill(&Path::circle(middle, 125.0), colors[1]);
            }
        }
    });
}

/// Where a sketch's frame shows the cover, in card points, and how round it is.
fn cover_spot(kind: FrameKind) -> (Rectangle, f32) {
    let at = |x, y, side| Rectangle::new(Point::new(x, y), Size::new(side, side));
    match kind {
        FrameKind::Polaroid => (at(88.0, 63.0, 184.0), 0.0),
        FrameKind::Ticket => (at(50.0, 216.0, 110.0), 6.0),
        // The label is wide: the square cover sits in its middle.
        FrameKind::Cassette => (at(116.0, 166.0, 128.0), 0.0),
        FrameKind::Vinyl => (at(60.0, 52.0, 200.0), 0.0),
        FrameKind::Cd => (at(55.0, 52.0, 250.0), 125.0),
    }
}

/// The cover in a sketch's frame.
fn sketch_cover(frame: &mut Frame, size: Size, kind: FrameKind, cover: &image::Handle) {
    let (spot, round) = cover_spot(kind);
    let mut picture = canvas::Image::new(cover.clone()).snap(false);
    picture.border_radius = round.into();
    frame.with_save(|frame| {
        frame.scale(size.width / WIDTH);
        frame.draw_image(spot, picture);
    });
}

/// What lies on a sketch's cover: a tape's paper strip and reels, a CD's hole.
fn sketch_over(frame: &mut Frame, size: Size, kind: FrameKind) {
    let paper = Color::from_rgb(1.0, 0.97, 0.9);
    let dark = Color::from_rgb(0.13, 0.13, 0.15);
    frame.with_save(|frame| {
        frame.scale(size.width / WIDTH);
        match kind {
            FrameKind::Cassette => {
                frame.fill_rectangle(Point::new(46.0, 166.0), Size::new(268.0, 34.0), paper);
                for x in [124.0, 236.0] {
                    frame.fill(&Path::circle(Point::new(x, 246.0), 20.0), Color::WHITE);
                }
            }
            FrameKind::Cd => {
                let middle = Point::new(180.0, 177.0);
                frame.fill(&Path::circle(middle, 19.0), alpha(Color::WHITE, 0.6));
                frame.fill(&Path::circle(middle, 7.0), dark);
            }
            _ => {}
        }
    });
}

/// A wrapping row of choice chips.
fn chips<'a>(options: Vec<(String, bool, Msg)>) -> Element<'a, Message> {
    iced::widget::Row::with_children(
        options
            .into_iter()
            .map(|(label, on, msg)| chip(label, on, Message::Studio(msg))),
    )
    .spacing(6)
    .wrap()
    .vertical_spacing(6)
    .into()
}

fn group(title: &str) -> Element<'_, Message> {
    container(
        text(title.to_uppercase())
            .size(11)
            .font(theme::weight(Weight::Semibold))
            .color(theme::secondary()),
    )
    .padding(iced::Padding::ZERO.top(6))
    .into()
}

fn chip<'a>(label: String, selected: bool, message: Message) -> Element<'a, Message> {
    button(text(label).size(13).font(theme::weight(Weight::Semibold)))
        .padding([6, 12])
        .on_press(message)
        .style(move |_, status| button::Style {
            background: Some(Background::Color(match (selected, status) {
                (true, _) => theme::accent(),
                (false, button::Status::Hovered) => theme::pressed(),
                (false, _) => theme::hover(),
            })),
            border: Border::default().rounded(crate::theme::PILL),
            text_color: if selected {
                theme::on_accent()
            } else {
                theme::text()
            },
            ..button::Style::default()
        })
        .into()
}

fn round_button(_: &iced::Theme, status: button::Status) -> button::Style {
    button::Style {
        background: Some(Background::Color(if status == button::Status::Hovered {
            theme::pressed()
        } else {
            theme::hover()
        })),
        border: Border::default().rounded(crate::theme::PILL),
        text_color: theme::text(),
        ..button::Style::default()
    }
}

/// A QR code of `link`, one pixel per module with a light edge; drawn without smoothing.
fn qr_code(link: &str) -> Option<image::Handle> {
    let code = qrcode::QrCode::with_error_correction_level(link, qrcode::EcLevel::M).ok()?;
    let width = code.width();
    let pixels = code
        .to_colors()
        .into_iter()
        .flat_map(|module| match module {
            qrcode::Color::Dark => [0, 0, 0, 255],
            qrcode::Color::Light => [255, 255, 255, 255],
        })
        .collect::<Vec<u8>>();
    Some(image::Handle::from_rgba(width as u32, width as u32, pixels))
}

// MARK: - Card

/// The 9:16 card. `phase` (0..1) is one loop of the moving parts.
fn card<'a>(
    content: &'a Content,
    style: Style,
    stickers: &'a [Sticker],
    phase: f32,
    code: Option<&'a image::Handle>,
    editing: bool,
) -> Element<'a, Message> {
    let colors = palette(style.color, style.palette);
    let mut layout = column![
        Space::new().height(52),
        container(frame_view(content, style.frame, colors, phase)).center_x(Length::Fill),
        Space::new().height(Length::Fill),
    ];
    if !content.lines.is_empty() {
        layout = layout
            .push(lines_view(&content.lines, style.text, colors))
            .push(Space::new().height(Length::Fill));
    }
    let timestamp = content
        .start_time
        .filter(|_| style.shows_timestamp)
        .map(|start| format!("▶ {}", ui::clock(start)));
    layout = layout.push(
        container(footer(timestamp, code, colors[1])).padding(iced::Padding {
            left: 24.0,
            right: 24.0,
            bottom: 26.0,
            top: 16.0,
        }),
    );
    let mut layers = stack![
        paint(WIDTH, HEIGHT, move |frame, size| {
            backdrop(frame, size, style.background, colors, phase);
        }),
        layout,
    ];
    if style.background == Backdrop::Glow {
        layers = layers.push_under(Element::new(Glow {
            ground: colors[0],
            lights: Light::glows(colors, phase),
        }));
    }
    for (index, sticker) in stickers.iter().enumerate() {
        layers = layers.push(sticker_view(index, sticker, editing));
    }
    container(layers)
        .width(WIDTH)
        .height(HEIGHT)
        .clip(true)
        .into()
}

/// One sticker pinned where it sits; while editing it can be grabbed and scrolled to resize.
fn sticker_view(index: usize, sticker: &Sticker, editing: bool) -> Element<'_, Message> {
    let side = 52.0 * sticker.scale;
    let art = crate::recap::badge_art::art(sticker.badge);
    let mut emoji: Element<'_, Message> = container(stickers::sticker(art, side, 0.0))
        .center(side * 1.3)
        .into();
    if editing {
        emoji = mouse_area(emoji)
            .on_press(Message::Studio(Msg::Grab(index)))
            .on_scroll(move |delta| {
                let y = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => y,
                    mouse::ScrollDelta::Pixels { y, .. } => y / 40.0,
                };
                Message::Studio(Msg::Resize(index, y))
            })
            .interaction(mouse::Interaction::Grab)
            .into();
    }
    pin(emoji)
        .x(sticker.x * WIDTH - side * 0.65)
        .y(sticker.y * HEIGHT - side * 0.65)
        .into()
}

fn footer(
    timestamp: Option<String>,
    code: Option<&image::Handle>,
    paw: Color,
) -> Element<'_, Message> {
    let paw = iced::widget::svg(stickers::tinted(stickers::PAW, paw, 14.0, -12.0))
        .width(14.0 * stickers::ROOM)
        .height(14.0 * stickers::ROOM);
    let badge = container(
        row![
            paw,
            text("WOOF MUSIC")
                .size(12)
                .font(theme::weight(Weight::ExtraBold))
                .color(INK),
        ]
        .spacing(3)
        .align_y(Alignment::Center),
    )
    .padding([4, 12])
    .style(|_| container::Style {
        background: Some(Background::Color(alpha(PAPER, 0.92))),
        border: Border::default().rounded(14),
        ..container::Style::default()
    });
    let mut credit = column![badge].spacing(6);
    if let Some(timestamp) = timestamp {
        credit = credit.push(
            text(timestamp)
                .size(13)
                .font(Font {
                    weight: Weight::Bold,
                    ..Font::MONOSPACE
                })
                .color(Color::WHITE),
        );
    }
    match code {
        Some(code) => row![
            credit.width(Length::Fill),
            container(
                image(code.clone())
                    .width(64)
                    .height(64)
                    .filter_method(image::FilterMethod::Nearest),
            )
            .padding(6)
            .style(|_| container::Style {
                background: Some(Background::Color(Color::WHITE)),
                border: Border::default().rounded(8),
                ..container::Style::default()
            }),
        ]
        .align_y(Alignment::End)
        .into(),
        None => container(credit.align_x(Alignment::Center))
            .center_x(Length::Fill)
            .into(),
    }
}

// MARK: - Frames

fn cover_image(
    content: &Content,
    colors: [Color; 3],
    side: f32,
    radius: f32,
) -> Element<'_, Message> {
    match &content.cover {
        Some(cover) => image(cover.clone())
            .width(side)
            .height(side)
            .content_fit(iced::ContentFit::Cover)
            .border_radius(radius)
            .into(),
        None => {
            let wash = Linear::new(Radians(2.4))
                .add_stop(0.0, colors[1])
                .add_stop(1.0, colors[0]);
            container(ui::icon(crate::song_menu::icons::NOTE, side * 0.3))
                .center(side)
                .style(move |_| container::Style {
                    background: Some(Background::Gradient(Gradient::Linear(wash))),
                    border: Border::default().rounded(radius),
                    ..container::Style::default()
                })
                .into()
        }
    }
}

fn titles<'a>(
    content: &'a Content,
    size: f32,
    width: f32,
    color: Color,
    center: bool,
) -> Element<'a, Message> {
    let align = if center {
        Alignment::Center
    } else {
        Alignment::Start
    };
    column![
        text(ui::fit(&content.title, width, size))
            .size(size)
            .font(theme::weight(Weight::Bold))
            .color(color),
        text(ui::fit(&content.artist, width, size * 0.76))
            .size(size * 0.76)
            .font(theme::weight(Weight::Semibold))
            .color(alpha(color, 0.65)),
    ]
    .spacing(2)
    .align_x(align)
    .width(width)
    .into()
}

fn drop_shadow(blur: f32, y: f32, a: f32) -> Shadow {
    Shadow {
        color: alpha(Color::BLACK, a),
        offset: Vector::new(0.0, y),
        blur_radius: blur,
    }
}

// ponytail: frames and lines stand straight; Swift tilts some a few degrees,
// which iced widgets can't do.
fn frame_view<'a>(
    content: &'a Content,
    kind: FrameKind,
    colors: [Color; 3],
    phase: f32,
) -> Element<'a, Message> {
    match kind {
        // The cover as a taped photo with the title written under it.
        FrameKind::Polaroid => {
            let side = 184.0;
            let photo = container(
                column![
                    cover_image(content, colors, side, 0.0),
                    titles(content, 17.0, side, INK, true),
                ]
                .spacing(10),
            )
            .padding(iced::Padding {
                top: 11.0,
                left: 11.0,
                right: 11.0,
                bottom: 14.0,
            })
            .style(|_| container::Style {
                background: Some(Background::Color(Color::WHITE)),
                shadow: drop_shadow(10.0, 6.0, 0.3),
                ..container::Style::default()
            });
            let tape = container(Space::new().width(92).height(26)).style(|_| container::Style {
                background: Some(Background::Color(alpha(Color::WHITE, 0.55))),
                shadow: drop_shadow(1.0, 1.0, 0.1),
                ..container::Style::default()
            });
            stack![
                container(photo).padding(iced::Padding::ZERO.top(13)),
                container(tape).center_x(side + 22.0),
            ]
            .into()
        }
        // A concert ticket with punched notches on both sides.
        FrameKind::Ticket => {
            let (w, h) = (304.0, 142.0);
            let body = row![
                cover_image(content, colors, 110.0, 6.0),
                column![
                    text("ADMIT ONE · WOOF")
                        .size(10)
                        .font(Font {
                            weight: Weight::Bold,
                            ..Font::MONOSPACE
                        })
                        .color(alpha(INK, 0.55)),
                    titles(content, 19.0, 136.0, INK, false),
                ]
                .spacing(8),
            ]
            .spacing(14)
            .align_y(Alignment::Center)
            .padding([16, 22]);
            stack![
                paint(w, h, |frame, size| {
                    frame.fill(&ticket_shape(size), Color::from_rgb(1.0, 0.97, 0.9));
                }),
                container(body).width(w).height(h).center_y(h),
            ]
            .into()
        }
        // A tape: the cover is its label, the title on a paper strip, two
        // reels turning in the window.
        FrameKind::Cassette => {
            let (w, h) = (312.0, 198.0);
            let label = Size::new(268.0, 128.0);
            let cover: Element<'_, Message> = match &content.cover {
                Some(cover) => image(cover.clone())
                    .width(label.width)
                    .height(label.height)
                    .content_fit(iced::ContentFit::Cover)
                    .border_radius(8)
                    .into(),
                None => container(Space::new())
                    .width(label.width)
                    .height(label.height)
                    .style(move |_| container::Style {
                        background: Some(Background::Gradient(Gradient::Linear(
                            Linear::new(Radians(2.4))
                                .add_stop(0.0, colors[1])
                                .add_stop(1.0, colors[0]),
                        ))),
                        border: Border::default().rounded(8),
                        ..container::Style::default()
                    })
                    .into(),
            };
            let strip = container(
                row![
                    text(ui::fit(&content.title, 150.0, 15.0))
                        .size(15)
                        .font(theme::weight(Weight::Bold))
                        .color(INK),
                    text(ui::fit(&content.artist, 80.0, 12.0))
                        .size(12)
                        .font(theme::weight(Weight::Semibold))
                        .color(alpha(INK, 0.6)),
                    Space::new().width(Length::Fill),
                    text("A")
                        .size(14)
                        .font(theme::weight(Weight::ExtraBold))
                        .color(INK),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([0, 12])
            .width(label.width)
            .height(34)
            .center_y(34)
            .style(|_| container::Style {
                background: Some(Background::Color(PAPER)),
                border: Border {
                    radius: iced::border::Radius {
                        top_left: 8.0,
                        top_right: 8.0,
                        bottom_right: 0.0,
                        bottom_left: 0.0,
                    },
                    ..Border::default()
                },
                ..container::Style::default()
            });
            let window = paint(176.0, 52.0, move |frame, size| {
                tape_window(frame, size, phase)
            });
            container(stack![
                paint(w, h, cassette_shell),
                pin(cover).x(22).y(16),
                pin(strip).x(22).y(16),
                pin(window).x(68).y(70),
            ])
            .width(w)
            .height(h)
            .style(|_| container::Style {
                border: Border::default().rounded(14),
                shadow: drop_shadow(12.0, 8.0, 0.45),
                ..container::Style::default()
            })
            .into()
        }
        // The record half out of its sleeve, turning once per loop.
        FrameKind::Vinyl => {
            let side = 200.0;
            let label = colors[1];
            let sleeve =
                container(cover_image(content, colors, side, 4.0)).style(|_| container::Style {
                    shadow: Shadow {
                        color: alpha(Color::BLACK, 0.4),
                        offset: Vector::new(4.0, 6.0),
                        blur_radius: 10.0,
                    },
                    ..container::Style::default()
                });
            column![
                stack![
                    container(paint(side, side, move |frame, size| {
                        record(frame, size, label, phase * TAU);
                    }))
                    .padding(iced::Padding::ZERO.left(70)),
                    sleeve,
                ],
                container(titles(content, 18.0, 280.0, Color::WHITE, true)).center_x(280),
            ]
            .spacing(14)
            .align_x(Alignment::Center)
            .into()
        }
        // The cover printed on a CD, turning once per loop.
        FrameKind::Cd => {
            let side = 250.0;
            // ponytail: the printed cover stands still and the sheen turns; iced's
            // image rotation turns the square, not the rounded disc.
            let disc: Element<'_, Message> = match &content.cover {
                Some(cover) => image(cover.clone())
                    .width(side)
                    .height(side)
                    .content_fit(iced::ContentFit::Cover)
                    .border_radius(side / 2.0)
                    .into(),
                None => container(Space::new())
                    .width(side)
                    .height(side)
                    .style(move |_| container::Style {
                        background: Some(Background::Gradient(Gradient::Linear(
                            Linear::new(Radians(2.4 + phase * TAU))
                                .add_stop(0.0, colors[1])
                                .add_stop(1.0, colors[0]),
                        ))),
                        border: Border::default().rounded(side / 2.0),
                        ..container::Style::default()
                    })
                    .into(),
            };
            column![
                container(stack![
                    disc,
                    paint(side, side, move |frame, size| cd_overlay(
                        frame,
                        size,
                        phase * TAU
                    )),
                ])
                .style(|_| container::Style {
                    border: Border::default().rounded(125),
                    shadow: drop_shadow(12.0, 8.0, 0.4),
                    ..container::Style::default()
                }),
                container(titles(content, 18.0, 280.0, Color::WHITE, true)).center_x(280),
            ]
            .spacing(16)
            .align_x(Alignment::Center)
            .into()
        }
    }
}

// MARK: - Lines

fn lines_view<'a>(lines: &'a [String], kind: TextKind, colors: [Color; 3]) -> Element<'a, Message> {
    let size = if lines.len() <= 2 { 21.0 } else { 17.0 };
    let rows = lines.iter().enumerate().map(|(index, line)| {
        let even = index % 2 == 0;
        let line = line.as_str();
        match kind {
            TextKind::Paper => paper_line(line, size, even),
            TextKind::Marker => marker_line(line, size, colors),
            TextKind::Typewriter => typewriter_line(line, size, colors),
            TextKind::Chat => chat_line(line, size, even, colors),
        }
    });
    container(column(rows).spacing(12).width(Length::Fill))
        .padding([0, 28])
        .into()
}

/// A paper slip, every other one set in from the left.
fn paper_line(line: &str, size: f32, even: bool) -> Element<'_, Message> {
    container(
        container(
            text(line)
                .size(size)
                .font(theme::weight(Weight::Bold))
                .color(INK),
        )
        .padding([8, 12])
        .style(|_| container::Style {
            background: Some(Background::Color(PAPER)),
            border: Border::default().rounded(6),
            shadow: drop_shadow(0.0, 2.0, 0.18),
            ..container::Style::default()
        }),
    )
    .padding(iced::Padding::ZERO.left(if even { 0.0 } else { 18.0 }))
    .into()
}

/// A highlighter stroke behind the lower half of the words.
fn marker_line(line: &str, size: f32, colors: [Color; 3]) -> Element<'_, Message> {
    let words = |color: Color| {
        text(line)
            .size(size + 3.0)
            .font(Font {
                weight: Weight::Black,
                style: iced::font::Style::Italic,
                ..theme::FONT
            })
            .color(color)
    };
    let band = colors[1];
    let highlight = container(
        Space::new()
            .width(Length::Fill)
            .height((size * 0.55) as u32),
    )
    .style(move |_| container::Style {
        background: Some(Background::Color(alpha(band, 0.85))),
        ..container::Style::default()
    });
    // The words are the base layer; the stroke sits under them, at the bottom.
    stack![words(Color::WHITE)]
        .push_under(
            container(highlight)
                .align_bottom(Length::Fill)
                .padding(iced::Padding::ZERO.bottom(2)),
        )
        .push_under(
            container(words(alpha(colors[0], 0.9))).padding(iced::Padding {
                top: 2.0,
                left: 2.0,
                ..iced::Padding::ZERO
            }),
        )
        .into()
}

/// A typed strip with an accent bar on its left edge.
fn typewriter_line(line: &str, size: f32, colors: [Color; 3]) -> Element<'_, Message> {
    let accent = colors[1];
    stack![
        container(
            text(line)
                .size(size - 2.0)
                .font(Font {
                    weight: Weight::Bold,
                    ..Font::MONOSPACE
                })
                .color(INK),
        )
        .padding([7, 12])
        .width(Length::Fill)
        .style(|_| container::Style {
            background: Some(Background::Color(Color::from_rgb(0.96, 0.94, 0.89))),
            ..container::Style::default()
        }),
        container(Space::new().width(4).height(Length::Fill)).style(move |_| {
            container::Style {
                background: Some(Background::Color(accent)),
                ..container::Style::default()
            }
        }),
    ]
    .into()
}

/// The lines answer each other, like messages.
fn chat_line(line: &str, size: f32, even: bool, colors: [Color; 3]) -> Element<'_, Message> {
    let fill = if even {
        Color::WHITE
    } else {
        mix(colors[2], Color::WHITE, 0.6)
    };
    let bubble = container(
        text(line)
            .size(size - 1.0)
            .font(theme::weight(Weight::Semibold))
            .color(INK),
    )
    .padding([9, 14])
    .max_width(260)
    .style(move |_| container::Style {
        background: Some(Background::Color(fill)),
        border: Border::default().rounded(iced::border::Radius {
            top_left: 18.0,
            top_right: 18.0,
            bottom_left: if even { 4.0 } else { 18.0 },
            bottom_right: if even { 18.0 } else { 4.0 },
        }),
        ..container::Style::default()
    });
    container(bubble)
        .width(Length::Fill)
        .align_x(if even {
            Alignment::Start
        } else {
            Alignment::End
        })
        .into()
}

// MARK: - Drawing

/// A canvas that runs `draw` on a `width` × `height` frame.
pub fn paint<'a>(
    width: f32,
    height: f32,
    draw: impl Fn(&mut Frame, Size) + 'a,
) -> Element<'a, Message> {
    struct Painter<F>(F);
    impl<F: Fn(&mut Frame, Size)> canvas::Program<Message> for Painter<F> {
        type State = ();
        fn draw(
            &self,
            _: &(),
            renderer: &iced::Renderer,
            _: &iced::Theme,
            bounds: Rectangle,
            _: mouse::Cursor,
        ) -> Vec<canvas::Geometry> {
            let mut frame = Frame::new(renderer, bounds.size());
            (self.0)(&mut frame, bounds.size());
            vec![frame.into_geometry()]
        }
    }
    canvas(Painter(draw)).width(width).height(height).into()
}

use iced::widget::canvas::Canvas;
fn canvas<P: canvas::Program<Message>>(program: P) -> Canvas<P, Message> {
    Canvas::new(program)
}

/// A repeatable 0..1 value (Swift `ShareCardBackgroundView.noise`).
fn noise(index: usize, salt: usize) -> f32 {
    let value = ((index as f64) * 12.9898 + (salt as f64) * 78.233).sin() * 43_758.545_3;
    (value - value.floor()) as f32
}

/// A soft round light.
struct Light {
    center: Point,
    radius: f32,
    color: Color,
}

impl Light {
    /// Two glows circling in opposite directions and breathing twice per loop.
    fn glows(colors: [Color; 3], phase: f32) -> [Self; 2] {
        let angle = phase * TAU;
        let breath = 40.0 * (2.0 * angle).sin();
        let (x, y) = (0.18 * angle.cos(), 0.12 * angle.sin());
        [
            Self {
                center: Point::new(WIDTH * (0.3 + x), HEIGHT * (0.25 + y)),
                radius: 340.0 + breath,
                color: colors[1],
            },
            Self {
                center: Point::new(WIDTH * (0.75 - x), HEIGHT * (0.72 - y)),
                radius: 300.0 - breath,
                color: alpha(colors[2], 0.85),
            },
        ]
    }

    /// A fan of triangles that fade from the centre to nothing at the edge:
    /// SwiftUI's RadialGradient, which iced's canvas lacks.
    fn mesh(&self) -> Indexed<SolidVertex2D> {
        const EDGES: u32 = 96;
        let (edge, middle) = (pack(alpha(self.color, 0.0)), pack(self.color));
        let mut vertices = vec![SolidVertex2D {
            position: [self.center.x, self.center.y],
            color: middle,
        }];
        vertices.extend((0..EDGES).map(|n| {
            let (sin, cos) = (TAU * n as f32 / EDGES as f32).sin_cos();
            let Point { x, y } = self.center;
            SolidVertex2D {
                position: [x + self.radius * cos, y + self.radius * sin],
                color: edge,
            }
        }));
        let indices = (0..EDGES).flat_map(|n| [0, n + 1, (n + 1) % EDGES + 1]);
        Indexed {
            vertices,
            indices: indices.collect(),
        }
    }
}

/// [`Backdrop::Glow`].
struct Glow {
    ground: Color,
    lights: [Light; 2],
}

impl Widget<Message, iced::Theme, iced::Renderer> for Glow {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, _: &mut Tree, _: &iced::Renderer, limits: &Limits) -> Node {
        iced::advanced::layout::atomic(limits, Length::Fill, Length::Fill)
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut iced::Renderer,
        _: &iced::Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let quad = renderer::Quad {
            bounds,
            ..renderer::Quad::default()
        };
        renderer.fill_quad(quad, self.ground);
        for light in &self.lights {
            renderer.draw_mesh(Mesh::Solid {
                buffers: light.mesh(),
                transformation: Transformation::translate(bounds.x, bounds.y),
                clip_bounds: Rectangle::with_size(bounds.size()),
            });
        }
    }
}

fn backdrop(frame: &mut Frame, size: Size, kind: Backdrop, colors: [Color; 3], phase: f32) {
    let full = Path::rectangle(Point::ORIGIN, size);
    let (w, h) = (size.width, size.height);
    match kind {
        // A layer of its own, below.
        Backdrop::Glow => {}
        Backdrop::Equalizer => equalizer(frame, &full, w, h, colors, phase),
        Backdrop::Paws => paws(frame, &full, w, h, colors, phase),
        Backdrop::Halftone => halftone(frame, &full, w, h, colors),
        Backdrop::Confetti => confetti(frame, &full, w, h, colors, phase),
    }
    // Darker toward the bottom, so the lines and the footer stand out on light covers.
    frame.fill(
        &full,
        canvas::gradient::Linear::new(Point::new(0.0, h / 2.0), Point::new(0.0, h))
            .add_stop(0.0, Color::TRANSPARENT)
            .add_stop(1.0, alpha(Color::BLACK, 0.25)),
    );
}

/// Bars along the bottom; each bounces a whole number of times per loop.
fn equalizer(frame: &mut Frame, full: &Path, w: f32, h: f32, colors: [Color; 3], phase: f32) {
    frame.fill(
        full,
        canvas::gradient::Linear::new(Point::ORIGIN, Point::new(0.0, h))
            .add_stop(0.0, colors[0])
            .add_stop(1.0, colors[1]),
    );
    let count = 18;
    let gap = 6.0;
    let width = (w - gap * (count as f32 + 1.0)) / count as f32;
    for index in 0..count {
        let bounces = (1 + index % 3) as f32;
        let wave = ((phase * bounces + noise(index, 4)) * TAU).sin();
        let height = h * (0.18 + 0.16 * (wave + 1.0) + 0.12 * noise(index, 5));
        let x = gap + index as f32 * (width + gap);
        let top = h - height;
        frame.fill(
            &Path::rounded_rectangle(
                Point::new(x, top),
                Size::new(width, height + width / 2.0),
                (width / 2.0).into(),
            ),
            canvas::gradient::Linear::new(Point::new(x, top), Point::new(x, h))
                .add_stop(0.0, colors[2])
                .add_stop(1.0, alpha(colors[2], 0.25)),
        );
    }
}

/// Paw prints drifting up two rows and right one cell per loop.
/// Paw stickers in rows, tilted left and right, drifting down one row per loop.
fn paws(frame: &mut Frame, full: &Path, w: f32, h: f32, colors: [Color; 3], phase: f32) {
    frame.fill(full, colors[1]);
    let (cell, size) = (84.0, 40.0);
    let side = size * stickers::ROOM;
    // Two pictures for the whole card: the same SVG is drawn from iced's cache.
    let tilted =
        [-18.0, 18.0].map(|degrees| stickers::tinted(stickers::PAW, colors[2], size, degrees));
    let mut row = 0;
    let mut y = -cell + phase * cell;
    while y < h + cell {
        let mut x = if row % 2 == 0 { 0.0 } else { cell / 2.0 };
        while x < w + cell {
            let bounds = Rectangle::new(
                Point::new(x - side / 2.0, y - side / 2.0),
                Size::new(side, side),
            );
            frame.draw_svg(
                bounds,
                iced::advanced::svg::Svg::new(tilted[row % 2].clone()),
            );
            x += cell;
        }
        y += cell;
        row += 1;
    }
}

/// Dots on a gradient, growing toward the bottom.
fn halftone(frame: &mut Frame, full: &Path, w: f32, h: f32, colors: [Color; 3]) {
    frame.fill(
        full,
        canvas::gradient::Linear::new(Point::ORIGIN, Point::new(w, h))
            .add_stop(0.0, colors[2])
            .add_stop(1.0, colors[1]),
    );
    let step = 12.0;
    let dot = alpha(colors[0], 0.55);
    let mut y = 0.0;
    while y < h + step {
        // Dots grow toward the bottom, like a comic print.
        let radius = 0.8 + 3.4 * y / h;
        let mut x = 0.0;
        while x < w + step {
            frame.fill(&Path::circle(Point::new(x, y), radius), dot);
            x += step;
        }
        y += step;
    }
}

/// Pieces fall one or two card heights per loop.
fn confetti(frame: &mut Frame, full: &Path, w: f32, h: f32, colors: [Color; 3], phase: f32) {
    frame.fill(full, colors[0]);
    let palette = [colors[1], colors[2], Color::WHITE];
    for index in 0..46 {
        let laps = (1 + index % 2) as f32;
        let fall = (noise(index, 2) + phase * laps).fract();
        let x = noise(index, 1) * w;
        let y = fall * (h + 40.0) - 20.0;
        frame.with_save(|frame| {
            frame.translate(Vector::new(x, y));
            frame.rotate(Radians((noise(index, 3) + phase * laps) * TAU));
            frame.fill(
                &Path::rounded_rectangle(Point::new(-4.0, -7.0), Size::new(8.0, 14.0), 2.0.into()),
                palette[index % 3],
            );
        });
    }
}

/// A rounded ticket with a semicircle punched out of each side.
fn ticket_shape(size: Size) -> Path {
    let (w, h, r, notch) = (size.width, size.height, 12.0, 13.0);
    Path::new(|b| {
        b.move_to(Point::new(r, 0.0));
        b.line_to(Point::new(w - r, 0.0));
        b.arc_to(Point::new(w, 0.0), Point::new(w, r), r);
        // Notches as quarter circles in Béziers: `arc` would start a new outline.
        let (cy, k) = (h / 2.0, notch * 0.5523);
        b.line_to(Point::new(w, cy - notch));
        b.bezier_curve_to(
            Point::new(w - k, cy - notch),
            Point::new(w - notch, cy - k),
            Point::new(w - notch, cy),
        );
        b.bezier_curve_to(
            Point::new(w - notch, cy + k),
            Point::new(w - k, cy + notch),
            Point::new(w, cy + notch),
        );
        b.line_to(Point::new(w, h - r));
        b.arc_to(Point::new(w, h), Point::new(w - r, h), r);
        b.line_to(Point::new(r, h));
        b.arc_to(Point::new(0.0, h), Point::new(0.0, h - r), r);
        b.line_to(Point::new(0.0, cy + notch));
        b.bezier_curve_to(
            Point::new(k, cy + notch),
            Point::new(notch, cy + k),
            Point::new(notch, cy),
        );
        b.bezier_curve_to(
            Point::new(notch, cy - k),
            Point::new(k, cy - notch),
            Point::new(0.0, cy - notch),
        );
        b.line_to(Point::new(0.0, r));
        b.arc_to(Point::ORIGIN, Point::new(r, 0.0), r);
        b.close();
    })
}

/// The cassette's body: a dark shell, a screw in each corner and the notch
/// at the bottom with its two holes.
fn cassette_shell(frame: &mut Frame, size: Size) {
    let (w, h) = (size.width, size.height);
    frame.fill(
        &Path::rounded_rectangle(Point::ORIGIN, size, 14.0.into()),
        canvas::gradient::Linear::new(Point::ORIGIN, Point::new(0.0, h))
            .add_stop(0.0, Color::from_rgb(0.2, 0.2, 0.23))
            .add_stop(1.0, Color::from_rgb(0.13, 0.13, 0.15)),
    );
    for (x, y) in [
        (12.0, 12.0),
        (w - 12.0, 12.0),
        (12.0, h - 12.0),
        (w - 12.0, h - 12.0),
    ] {
        frame.fill(
            &Path::circle(Point::new(x, y), 4.0),
            Color::from_rgb(0.07, 0.07, 0.08),
        );
        frame.fill(
            &Path::circle(Point::new(x, y), 3.0),
            Color::from_rgb(0.47, 0.47, 0.5),
        );
    }
    let (left, right, top) = (56.0, w - 56.0, h - 36.0);
    let notch = Path::new(|b| {
        b.move_to(Point::new(left + 18.0, top));
        b.line_to(Point::new(right - 18.0, top));
        b.line_to(Point::new(right, h));
        b.line_to(Point::new(left, h));
        b.close();
    });
    frame.fill(&notch, Color::from_rgb(0.11, 0.11, 0.13));
    for x in [0.3, 0.7] {
        let x = left + (right - left) * x;
        frame.fill(
            &Path::circle(Point::new(x, top + 20.0), 4.0),
            Color::from_rgb(0.05, 0.05, 0.05),
        );
    }
}

/// The cassette's window: tape wound on two reels, more on the left, and the
/// reels turning twice per loop.
fn tape_window(frame: &mut Frame, size: Size, phase: f32) {
    let (w, h) = (size.width, size.height);
    frame.fill(
        &Path::rounded_rectangle(Point::ORIGIN, size, (h / 2.0).into()),
        Color::from_rgba(0.07, 0.07, 0.08, 0.88),
    );
    let tape = Color::from_rgb(0.27, 0.19, 0.14);
    frame.fill_rectangle(Point::new(58.0, 15.0), Size::new(w - 116.0, 22.0), tape);
    let (left, right) = (Point::new(28.0, h / 2.0), Point::new(w - 28.0, h / 2.0));
    frame.fill(&Path::circle(left, 24.0), tape);
    frame.fill(&Path::circle(right, 20.0), tape);
    for middle in [left, right] {
        frame.with_save(|frame| {
            frame.translate(Vector::new(middle.x, middle.y));
            frame.scale(0.7_f32);
            reel(frame, Point::ORIGIN, phase * TAU * 2.0);
        });
    }
}

/// A cassette reel: a dashed ring round a hub, turned by `turn`.
fn reel(frame: &mut Frame, center: Point, turn: f32) {
    frame.with_save(|frame| {
        frame.translate(Vector::new(center.x, center.y));
        frame.rotate(Radians(turn));
        frame.stroke(
            &Path::circle(Point::ORIGIN, 22.5),
            Stroke {
                width: 7.0,
                line_dash: LineDash {
                    segments: &[5.0, 5.0],
                    offset: 0,
                },
                ..Stroke::default().with_color(alpha(Color::WHITE, 0.85))
            },
        );
        frame.fill(&Path::circle(Point::ORIGIN, 7.0), alpha(Color::WHITE, 0.9));
    });
}

/// Two soft wedges of light, turned by `turn`: Swift's angular sheen.
pub(crate) fn sheen(frame: &mut Frame, center: Point, radius: f32, turn: f32, colors: [Color; 2]) {
    for (index, color) in colors.into_iter().enumerate() {
        let start = turn + index as f32 * PI + 0.3;
        frame.fill(
            &Path::new(|b| {
                b.move_to(center);
                b.arc(canvas::path::Arc {
                    center,
                    radius,
                    start_angle: Radians(start),
                    end_angle: Radians(start + 0.9),
                });
                b.close();
            }),
            color,
        );
    }
}

fn record(frame: &mut Frame, size: Size, label: Color, turn: f32) {
    let r = size.width / 2.0;
    let c = Point::new(r, r);
    frame.fill(&Path::circle(c, r), Color::from_rgb(0.07, 0.07, 0.07));
    for ring in 0..9 {
        frame.stroke(
            &Path::circle(c, r - 10.0 - ring as f32 * 7.0),
            Stroke::default()
                .with_color(alpha(Color::WHITE, 0.07))
                .with_width(1.0),
        );
    }
    // Light catching the grooves.
    sheen(
        frame,
        c,
        r,
        turn,
        [alpha(Color::WHITE, 0.1), alpha(Color::WHITE, 0.06)],
    );
    frame.fill(&Path::circle(c, r * 0.34), label);
    frame.fill(&Path::circle(c, 4.0), Color::BLACK);
}

/// The disc's rainbow sheen, the clear ring and the hole over the printed cover.
fn cd_overlay(frame: &mut Frame, size: Size, turn: f32) {
    let r = size.width / 2.0;
    let c = Point::new(r, r);
    sheen(
        frame,
        c,
        r,
        turn,
        [
            Color::from_rgba(0.0, 1.0, 1.0, 0.2),
            Color::from_rgba(1.0, 0.4, 0.7, 0.18),
        ],
    );
    let ring = Path::circle(c, r * 0.15);
    frame.fill(&ring, alpha(Color::WHITE, 0.35));
    frame.stroke(
        &ring,
        Stroke::default()
            .with_color(alpha(Color::WHITE, 0.5))
            .with_width(1.0),
    );
    frame.fill(
        &Path::circle(c, r * 0.06),
        Color::from_rgb(0.07, 0.07, 0.09),
    );
    frame.stroke(
        &Path::circle(c, r - 0.5),
        Stroke::default()
            .with_color(alpha(Color::WHITE, 0.35))
            .with_width(1.0),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_starts_at_the_first_line_when_asked() {
        let content = Content {
            lines: vec!["Hello".into()],
            title: "Hello".into(),
            artist: "Adele".into(),
            cover: None,
            start_time: Some(61.7),
            video_id: Some("abc".into()),
        };
        assert_eq!(
            content.link(true).as_deref(),
            Some("https://music.youtube.com/watch?v=abc&t=61")
        );
        assert_eq!(
            content.link(false).as_deref(),
            Some("https://music.youtube.com/watch?v=abc")
        );
        // Each palette is a different mix of the accent's shades.
        let mixes: std::collections::HashSet<_> = (0..PALETTES)
            .map(|i| format!("{:?}", palette(theme::accent(), i)))
            .collect();
        assert_eq!(mixes.len(), PALETTES);
        assert!(qr_code("https://music.youtube.com/watch?v=abc").is_some());
    }

    #[test]
    fn a_saved_card_is_full_size_and_has_its_cover_and_code() {
        let red = [200, 30, 30, 255];
        let content = Content {
            lines: vec!["Howling at the moon tonight".into(), "With you".into()],
            title: "Moonlit Paws".into(),
            artist: "The Pack".into(),
            cover: Some(image::Handle::from_rgba(2, 2, red.repeat(4))),
            start_time: Some(61.7),
            video_id: Some("abc".into()),
        };
        let code = qr_code(&content.link(true).unwrap()).unwrap();
        let stickers = [Sticker {
            badge: BadgeKind::LoyalPup,
            x: 0.8,
            y: 0.5,
            scale: 1.5,
        }];
        let images = content.cover.iter().chain([&code]);
        let mut painter = Painter::new(images).unwrap();
        for phase in [0.0, 0.5] {
            let style = Style::default();
            let view = card(&content, style, &stickers, phase, Some(&code), false);
            let picture = painter.draw(view, Size::new(WIDTH, HEIGHT));
            assert_eq!(picture.dimensions(), (1080, 1920));
            let count = |color: [u8; 4]| picture.pixels().filter(|it| it.0 == color).count();
            assert!(count(red) > 100_000);
            assert!(count([0, 0, 0, 255]) > 1_000);
        }
    }
}
