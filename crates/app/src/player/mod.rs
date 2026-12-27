//! The player: a panel over the dock, or the whole window. Both, and every
//! step of growing from one to the other, are one `Face` drawn by one view.

pub(crate) mod bleed;
pub(crate) mod equalizer;
pub(crate) mod follow;
pub(crate) mod looks;
pub(crate) mod lyrics;
pub(crate) mod marquee;
pub(crate) mod now_playing;
mod panels;
pub(crate) mod share_card;
pub(crate) mod skip_glyph;
pub(crate) mod sleep_glow;
pub(crate) mod song_fonts;
pub(crate) mod speed_dial;
pub(crate) mod transitions;
pub(crate) mod translation;
mod transport;
pub(crate) mod videos;
pub(crate) mod virtual_list;

use std::time::Duration;

use crate::design::focus::button;
use iced::font::Weight;
use iced::widget::{Space, column, container, mouse_area, opaque, row, slider, stack, text};
use iced::{
    Alignment, Background, Border, Color, Element, Length, Padding, Point, Rectangle, Size, Task,
};
use trop::network::models::yt_item::SongItem;
use trop::player::player_controller::State as PlayState;
use trop::settings::settings_store::{LyricsAlignment, PlayerStyle};

use crate::devices::devices_button;
use crate::dock::Panel;
use crate::frame::{self, at, between, frame};
use crate::glide::Glide;
use crate::{App, Load, Message, Session, downloads, icons, song_menu, theme, title_bar, ui};
use crate::{PlaybackSpeed, transport_button, transport_content};

/// The panel growing to the whole window, and back.
const GROW: Duration = Duration::from_millis(560);
/// The whole window's cover taking its video's shape, and back.
const WIDEN: Duration = Duration::from_millis(250);
/// One card opening as the other folds.
const FOLD: Duration = Duration::from_millis(420);
/// Height of the seek slider, its touch area.
const SLIDER: f32 = 16.0;
/// A folded card: its header alone.
const HEAD: f32 = 66.0;
const CARD_RADIUS: f32 = 24.0;
/// Narrower, Up Next's buttons leave its count no room.
const COUNT_ROOM: f32 = 380.0;
const CARD_PAD: f32 = 12.0;
/// The karaoke greeting: three bark slots over the mascot.
const GREETING: Size = Size::new(222.0, 112.0);
const GLASS: u64 = 20;

/// What the top card shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Card {
    Lyrics,
    Comments,
}

/// What the player remembers of itself.
pub struct View {
    /// 0 the panel, 1 the whole window.
    grow: Glide,
    /// In the whole window, 0 with a square cover and 1 with a video's.
    wide: Glide,
    /// It opened without its panel: it unfolds out of the mini player, and
    /// folds back there, over whatever was open.
    unfolds: bool,
    pub card: Card,
    /// In the panel, 0 with Up Next open and 1 with the top card open.
    fold: Glide,
    /// Up Next lists the whole queue, not just what's after the song.
    pub whole_queue: bool,
}

impl Default for View {
    fn default() -> Self {
        Self {
            grow: Glide::at(0.0),
            wide: Glide::at(0.0),
            unfolds: false,
            card: Card::Lyrics,
            fold: Glide::at(0.0),
            whole_queue: false,
        }
    }
}

impl View {
    /// Opened at start, with nothing to grow from.
    pub fn open() -> Self {
        Self {
            grow: Glide::at(1.0),
            unfolds: true,
            ..Self::default()
        }
    }

    pub fn moving(&self) -> bool {
        self.grow.moving() || self.wide.moving() || self.fold.moving()
    }

    /// How much of the window it fills.
    pub fn grown(&self) -> f32 {
        // Dev aid: WOOF_MORPH=0.4 holds it that far grown.
        std::env::var("WOOF_MORPH")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or_else(|| self.grow.value())
    }

    /// Gives the whole window's cover a video's shape, or makes it square.
    pub fn widen(&mut self, is_wide: bool) {
        self.wide.go(f32::from(u8::from(is_wide)), WIDEN);
    }

    /// Whether the top card is open, or opening, in the panel.
    pub fn top_open(&self) -> bool {
        self.fold.target() == 1.0
    }

    /// Opens the top card, or Up Next, and folds the other.
    pub fn open_top(&mut self, open: bool) {
        self.fold.go(f32::from(u8::from(open)), FOLD);
    }
}

/// Where each part of the player goes and how big it is.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Face {
    bg: Rectangle,
    radius: f32,
    pub cover: Rectangle,
    corner: f32,
    /// How much the cover's right and bottom edges fade out.
    fade: f32,
    /// The title over the artist.
    words: Rectangle,
    title: f32,
    artist: f32,
    /// Downloaded, like and more.
    pub actions: Rectangle,
    /// Song or Video, when there's a video.
    switch: Rectangle,
    lyric: Rectangle,
    seek: Rectangle,
    times: Rectangle,
    dial: Rectangle,
    transport: Rectangle,
    /// This app's mixer volume, under the transport.
    volume: Rectangle,
    /// The scale of Swift's points.
    u: f32,
    top: Rectangle,
    bottom: Rectangle,
    /// The cards' heights when open: what's in them is laid out in these.
    top_open: f32,
    bottom_open: f32,
    /// The current lyric line's size.
    lyrics: f32,
}

/// The sizes one face is drawn in.
struct Sizes {
    title: f32,
    artist: f32,
    u: f32,
    gap: f32,
}

impl Sizes {
    fn words(&self) -> f32 {
        (self.title * 1.3 + self.artist * 1.3 + 2.0).ceil()
    }

    fn transport(&self) -> f32 {
        play_size(self.u) + 12.0
    }

    fn line(&self) -> f32 {
        (24.0 * self.u).max(20.0)
    }

    /// The rows from the lyric line down, with the speed dial this open.
    fn rows(&self, dial: f32) -> f32 {
        3.0 * self.gap
            + 3.0 * self.line()
            + SLIDER
            + 2.0
            + self.transport()
            + speed_dial::ROOM * self.u * dial
    }
}

fn play_size(u: f32) -> f32 {
    // Swift's play glyph is 34 pt, 0.6 of its icon.
    34.0 * u / 0.6
}

/// The icons of More, whose dots are lost when it's smaller, and Devices,
/// and their buttons with the padding.
const MORE: f32 = 24.0;
const MORE_BUTTON: f32 = MORE + 12.0;
/// Between the buttons beside the title.
const ACTION_GAP: f32 = 12.0;

/// Song or Video, at the column's top right.
const SWITCH: Size = Size::new(132.0, 34.0);

/// How tall the buttons beside the title are.
fn actions_height(u: f32) -> f32 {
    (40.0 * u).max(MORE_BUTTON)
}

/// The widths of the buttons beside the title.
fn actions_width(u: f32, downloaded: bool, like: bool) -> f32 {
    let mut width = 2.0 * MORE_BUTTON + ACTION_GAP * u;
    if downloaded {
        width += (22.0 + ACTION_GAP) * u;
    }
    if like {
        width += (40.0 + ACTION_GAP) * u;
    }
    width
}

impl Face {
    /// Puts the rows under the words, from `y` down.
    fn place_rows(&mut self, x: f32, width: f32, mut y: f32, sizes: &Sizes, dial: f32) {
        let mut row = |height: f32, gap: f32| {
            let rect = Rectangle::new(Point::new(x, y), Size::new(width, height));
            y += height + gap;
            rect
        };
        self.lyric = row(sizes.line(), sizes.gap);
        self.seek = row(SLIDER, 2.0);
        self.times = row(sizes.line(), sizes.gap);
        self.dial = Rectangle {
            height: speed_dial::HEIGHT * sizes.u * dial.min(1.0),
            ..row(speed_dial::ROOM * sizes.u * dial - sizes.gap, sizes.gap)
        };
        self.transport = row(sizes.transport(), sizes.gap);
        self.volume = row(sizes.line(), 0.0);
        self.title = sizes.title;
        self.artist = sizes.artist;
        self.u = sizes.u;
    }

    fn empty() -> Self {
        let none = Rectangle::default();
        Self {
            bg: none,
            radius: 0.0,
            cover: none,
            corner: 16.0,
            fade: 0.0,
            words: none,
            title: 0.0,
            artist: 0.0,
            actions: none,
            switch: none,
            lyric: none,
            seek: none,
            times: none,
            dial: none,
            transport: none,
            volume: none,
            u: 1.0,
            top: none,
            bottom: none,
            top_open: 0.0,
            bottom_open: 0.0,
            lyrics: 20.0,
        }
    }

    /// The panel's face: the song beside the cards, in `place`. With the
    /// panel's shape, now and when open, its cover is Immersive: it runs
    /// from the panel's corner and fades out, as over the whole window.
    fn panel(
        place: Rectangle,
        bleeds: Option<((Rectangle, f32), Rectangle)>,
        small: bool,
        dial: f32,
        fold: f32,
        actions: impl Fn(f32) -> f32,
    ) -> Self {
        let pick = |normal: f32, smaller: f32| if small { smaller } else { normal };
        let sizes = Sizes {
            title: pick(21.0, 17.0),
            artist: pick(15.0, 13.0),
            u: pick(0.78, 0.68),
            gap: pick(8.0, 6.0),
        };
        let mut face = Self::empty();
        let gap = pick(24.0, 14.0);
        let left = pick(14.0, 6.0);
        let inside = place.width - left - pick(4.0, 0.0);
        let side = (inside - gap) * 4.0 / 9.0;
        let x = place.x + left;
        let words = sizes.words();
        let actions = actions(sizes.u);
        let button = actions_height(sizes.u);
        face.switch = Rectangle::new(Point::new(x + side - SWITCH.width, place.y), SWITCH);
        // Small, the words sit under the cover.
        let under = if small { words + sizes.gap } else { 0.0 };
        let rows = sizes.rows(dial) + sizes.gap + under;
        let cover = pick(132.0, side).min(place.height - rows).max(56.0);
        let y = place.y + ((place.height - rows - cover) / 2.0).max(0.0);
        let aside = if small { (side - cover) / 2.0 } else { 0.0 };
        face.cover = Rectangle::new(Point::new(x + aside, y), Size::new(cover, cover));
        let mut below = y + cover + sizes.gap;
        // Where the rows start under the words.
        let mut rows_at = under;
        if let Some(((shape, radius), open)) = bleeds {
            rows_at = words + sizes.gap;
            below = place.y + place.height - sizes.rows(dial) - under;
            if !small {
                below -= words + sizes.gap;
            }
            // The title sits on its last, faint part. It grows with the
            // panel, so it keeps inside the corners and off the dock.
            let size = Size::new(x + side + gap - open.x, below + words * 0.4 - open.y);
            face.cover = Rectangle::new(
                shape.position(),
                Size::new(
                    size.width * shape.width / open.width,
                    size.height * shape.height / open.height,
                ),
            );
            (face.corner, face.fade) = (radius, 1.0);
        }
        let stacked = small || bleeds.is_some();
        let at = Point::new(x, if stacked { below } else { y });
        face.place_words(stacked, at, side, cover, words, Size::new(actions, button));
        face.place_rows(x, side, below + rows_at, &sizes, dial);

        face.place_panel_cards(
            Rectangle {
                x: x + side + gap,
                width: inside - side - gap,
                ..place
            },
            fold,
        );
        face
    }

    /// Puts the words and the action buttons (`actions` big): under the
    /// cover from `at` when `stacked`, else beside the cover at `at`.
    fn place_words(
        &mut self,
        stacked: bool,
        at: Point,
        side: f32,
        cover: f32,
        words: f32,
        actions: Size,
    ) {
        let Point { x, y } = at;
        let button = actions.height;
        if stacked {
            self.words = Rectangle::new(
                Point::new(x, y),
                Size::new(side - actions.width - 8.0, words),
            );
            self.actions = Rectangle::new(
                Point::new(x + side - actions.width, y + (words - button) / 2.0),
                actions,
            );
        } else {
            let beside = x + cover + 18.0;
            let top = y + (cover - words - 8.0 - button) / 2.0;
            self.words =
                Rectangle::new(Point::new(beside, top), Size::new(x + side - beside, words));
            self.actions = Rectangle::new(Point::new(beside - 4.0, top + words + 8.0), actions);
        }
    }

    /// Puts the panel's two cards in `cards`, the top one `fold` of the way open.
    fn place_panel_cards(&mut self, cards: Rectangle, fold: f32) {
        let open = (cards.height - HEAD - 10.0).max(HEAD);
        let top = HEAD + (open - HEAD) * fold;
        self.top = Rectangle {
            height: top,
            ..cards
        };
        self.bottom = Rectangle {
            y: cards.y + top + 10.0,
            height: cards.height - top - 10.0,
            ..cards
        };
        (self.top_open, self.bottom_open) = (open, open);
        self.lyrics = 20.0;
    }

    /// Puts the window's two cards in `cards`, split by `small`'s shares.
    fn place_window_cards(&mut self, cards: Rectangle, small: bool) {
        let (top, bottom) = if small { (11.0, 9.0) } else { (3.0, 2.0) };
        let room = cards.height - 12.0;
        self.top = Rectangle {
            height: room * top / (top + bottom),
            ..cards
        };
        self.bottom = Rectangle {
            y: cards.y + self.top.height + 12.0,
            height: room - self.top.height,
            ..cards
        };
        (self.top_open, self.bottom_open) = (self.top.height, self.bottom.height);
        self.lyrics = 26.0;
    }

    /// The whole window's face. `bleeds`: the cover runs from the window's
    /// corner and fades out; otherwise it's over the song, square or `wide`
    /// of the way to a video's shape.
    fn window(
        window: Size,
        small: bool,
        dial: f32,
        bleeds: bool,
        wide: f32,
        actions: impl Fn(f32) -> f32,
    ) -> Self {
        let pick = |normal: f32, smaller: f32| if small { smaller } else { normal };
        let sizes = Sizes {
            title: pick(30.0, 23.0),
            artist: pick(18.0, 15.0),
            u: pick(1.0, 0.76),
            gap: pick(10.0, 7.0),
        };
        let mut face = Self::empty();
        face.bg = Rectangle::new(Point::ORIGIN, window);
        let area = Rectangle::new(
            Point::new(pick(48.0, 24.0), title_bar::HEIGHT - pick(4.0, 8.0)),
            Size::ZERO,
        );
        let gap = pick(40.0, 20.0);
        let side = (window.width - area.x - pick(40.0, 20.0) - gap) / 2.0;
        let end = window.height - pick(36.0, 18.0);
        let words = sizes.words();
        let actions = actions(sizes.u);
        let button = actions_height(sizes.u);
        let rows = end - sizes.rows(dial);
        let y = rows - sizes.gap - words;
        face.words = Rectangle::new(
            Point::new(area.x, y),
            Size::new((side - actions - 12.0).max(0.0), words),
        );
        face.actions = Rectangle::new(
            Point::new(area.x + side - actions, y + (words - button) / 2.0),
            Size::new(actions, button),
        );
        face.switch = Rectangle::new(Point::new(area.x + side - SWITCH.width, area.y), SWITCH);
        face.place_rows(area.x, side, rows, &sizes, dial);
        if bleeds {
            // The title sits on its last, faint part; the open dial takes
            // its room from it.
            let height = (window.height * pick(0.66, 0.52)).max(y + words * 0.4)
                - speed_dial::ROOM * sizes.u * dial;
            face.cover = Rectangle::new(Point::ORIGIN, Size::new(area.x + side + gap, height));
            (face.corner, face.fade) = (0.0, 1.0);
        } else {
            let room = y - area.y - 2.0 * sizes.gap;
            let cover = |shape: f32| {
                let width = side.min(room * shape).max(56.0);
                let size = Size::new(width, width / shape);
                let corner = Point::new(
                    area.x + (side - size.width) / 2.0,
                    area.y + (room - size.height) / 2.0 + sizes.gap,
                );
                Rectangle::new(corner, size)
            };
            face.cover = between(cover(1.0), cover(ui::VIDEO_SHAPE), wide);
        }
        face.place_window_cards(
            Rectangle::new(
                Point::new(area.x + side + gap, area.y),
                Size::new(side, end - area.y),
            ),
            small,
        );
        face
    }

    /// `t` of the way from `a` to `b`.
    fn mix(a: &Self, b: &Self, t: f32) -> Self {
        let n = |a: f32, b: f32| a + (b - a) * t;
        let r = |a, b| between(a, b, t);
        Self {
            bg: r(a.bg, b.bg),
            radius: n(a.radius, b.radius),
            cover: r(a.cover, b.cover),
            corner: n(a.corner, b.corner),
            fade: n(a.fade, b.fade),
            words: r(a.words, b.words),
            title: n(a.title, b.title),
            artist: n(a.artist, b.artist),
            actions: r(a.actions, b.actions),
            switch: r(a.switch, b.switch),
            lyric: r(a.lyric, b.lyric),
            seek: r(a.seek, b.seek),
            times: r(a.times, b.times),
            dial: r(a.dial, b.dial),
            transport: r(a.transport, b.transport),
            volume: r(a.volume, b.volume),
            u: n(a.u, b.u),
            top: r(a.top, b.top),
            bottom: r(a.bottom, b.bottom),
            top_open: n(a.top_open, b.top_open),
            bottom_open: n(a.bottom_open, b.bottom_open),
            lyrics: n(a.lyrics, b.lyrics),
        }
    }
}

impl App {
    /// The song's comments load once its cards can show them.
    pub(crate) fn follow_comments(&mut self) -> Task<Message> {
        let video_id = self.player.song().map(|song| song.video_id.clone());
        self.comments
            .follow(&self.services.comments, video_id.as_deref())
    }

    /// The player grows to the whole window: out of its panel, or without
    /// it out of the mini player.
    pub(crate) fn open_now_playing(&mut self) -> Task<Message> {
        if self.now_playing || self.player.song().is_none() {
            return Task::none();
        }
        // On its way back it keeps growing as it was shrinking.
        if self.view.grow.value() == 0.0 {
            self.view.unfolds = self.panels.open != Some(Panel::Song);
        }
        self.now_playing = true;
        self.view.grow.go(1.0, GROW);
        self.follow_comments()
    }

    /// It shrinks back to where it grew from. The page under it left the
    /// widget tree, and with it its scroll position: that comes back too.
    pub(crate) fn close_now_playing(&mut self) -> Task<Message> {
        if !self.now_playing {
            return Task::none();
        }
        self.now_playing = false;
        self.view.grow.go(0.0, GROW);
        crate::scroll_page_to(self.stack.last().map_or(0.0, |entry| entry.offset))
    }

    /// It covers the whole window: nothing behind it shows.
    pub(crate) fn player_covers(&self) -> bool {
        self.now_playing && self.view.grown() == 1.0 && self.player.song().is_some()
    }

    /// And nothing behind it needs drawing: its panel isn't what grew.
    pub(crate) fn player_alone(&self) -> bool {
        self.player_covers() && self.view.unfolds
    }

    fn face_parts(&self) -> (f32, bool, bool) {
        let dial = self.speed_dial.map_or(0.0, |dial| dial.amount());
        let downloaded = self
            .player
            .song()
            .is_some_and(|song| self.downloads.saved.contains(&song.video_id));
        let like = matches!(self.session, Session::SignedIn(_));
        (dial, downloaded, like)
    }

    /// The whole window's face.
    pub(crate) fn window_face(&self) -> Face {
        let (dial, downloaded, like) = self.face_parts();
        Face::window(
            self.window,
            self.dock().small,
            dial,
            self.cover_bleeds(),
            self.view.wide.value(),
            |u| actions_width(u, downloaded, like),
        )
    }

    /// The face between the panel and the window, where it is now.
    pub(crate) fn face(&self) -> Face {
        let t = self.view.grown();
        let window = self.window_face();
        if t == 1.0 || self.view.unfolds && t > 0.0 {
            return window;
        }
        let (dial, downloaded, like) = self.face_parts();
        let shape = self.panel_shape();
        let mut panel = Face::panel(
            self.contents_rect(Panel::Song),
            self.panel_bleeds().then(|| (shape, self.song_panel())),
            self.dock().small,
            dial,
            self.view.fold.value(),
            |u| actions_width(u, downloaded, like),
        );
        (panel.bg, panel.radius) = shape;
        if t == 0.0 {
            return panel;
        }
        Face::mix(&panel, &window, t)
    }

    /// Where the song's menu opens: under its More button.
    pub(crate) fn more_at(&self) -> Point {
        if self.now_playing || self.panels.open == Some(Panel::Song) {
            let Rectangle {
                x,
                y,
                width,
                height,
            } = self.face().actions;
            Point::new(x + width, y + height)
        } else {
            let mini = self.dock().bar;
            Point::new(mini.x + mini.width, mini.y)
        }
    }

    /// The Immersive cover with its artwork or video loaded. Any other has
    /// its own shape.
    fn cover_bleeds(&self) -> bool {
        (self.current_artwork().is_some() || self.video(1.0).is_some())
            && self.settings.prefs.player_style == PlayerStyle::Immersive
    }

    /// The panel's cover is Immersive. It keeps its shape while the artwork
    /// of the next song loads.
    pub(crate) fn panel_bleeds(&self) -> bool {
        self.settings.prefs.player_style == PlayerStyle::Immersive
            && self
                .player
                .song()
                .is_some_and(|song| song.thumbnail_url.is_some())
    }

    /// Whether the panel or the whole window shows the song, or still does
    /// on its way out.
    pub(crate) fn player_seen(&self) -> bool {
        self.now_playing
            || self.view.grown() > 0.0
            || self.panels.shows(Panel::Song)
            || (self.panels.shows(Panel::Board) && self.board.shows(crate::board::Tile::Playing))
    }

    /// The panel, on top of `layers`, its contents `slide` px aside and
    /// hidden by `veil` while it opens or closes. Grown, it fills the window.
    pub(crate) fn player_layers<'a>(
        &'a self,
        mut layers: Vec<Element<'a, Message>>,
        veil: f32,
        slide: f32,
    ) -> Vec<Element<'a, Message>> {
        let face = self.face();
        // About to turn into another panel: so does its surface.
        let next = (self.panels.shown != Panel::Song).then(crate::dock::panel_fill);
        layers.push(theme::dark(|| {
            self.face_view(&face, self.view.grown(), veil, slide, next)
        }));
        layers
    }

    /// The player unfolding out of the mini player, or settled over the
    /// whole window.
    pub(crate) fn unfolded(&self) -> Option<Element<'_, Message>> {
        let t = self.view.grown();
        if t == 0.0 || !self.view.unfolds || self.player.song().is_none() {
            return None;
        }
        let face = self.window_face();
        let window = face.bg;
        let shown = between(self.dock().bar, window, t);
        Some(
            stack![
                // Nothing behind it can be clicked while it moves.
                opaque(Space::new().width(Length::Fill).height(Length::Fill)),
                frame(
                    shown,
                    window,
                    theme::dark(|| self.face_view(&face, 1.0, 0.0, 0.0, None)),
                )
            ]
            .into(),
        )
    }

    /// `face`, `t` of the way from the panel to the window. `next` is the
    /// surface it is turning into.
    fn face_view<'a>(
        &'a self,
        face: &Face,
        t: f32,
        veil: f32,
        slide: f32,
        next: Option<Color>,
    ) -> Element<'a, Message> {
        let paint = |alpha| self.player_paint(face.radius, alpha);
        let rise = self.panel_rise().max(t);
        let mut layers = stack![].width(Length::Fill).height(Length::Fill);
        if rise < 1.0 {
            layers = layers.push(at(face.bg, crate::dock::surface(GLASS, face.radius)));
        }
        layers = layers.push(at(face.bg, opaque(paint(rise))));
        let Some(song) = self.player.song() else {
            return layers.into();
        };
        // What's in it moves with its panel and stays inside it.
        let whole = Rectangle::new(Point::ORIGIN, self.window);
        let moved = Rectangle { x: slide, ..whole };
        let shown = frame::inside_corners(face.bg, face.radius);
        if face.fade > 0.0 {
            // It reaches the panel's edges, and rounds its corner itself.
            layers = layers.push(self.face_cover(face));
        }
        layers = layers.push(frame(shown, moved, self.song_side(song, face)));
        layers = layers.push(frame(shown, moved, self.cards(song, face, t)));
        if veil > 0.0 {
            layers = layers.push(at(
                face.bg,
                match next {
                    Some(color) => container(Space::new())
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .style({
                            let radius = face.radius;
                            move |_| crate::dock::fill(Color { a: veil, ..color }, radius)
                        })
                        .into(),
                    None => paint(veil),
                },
            ));
        }
        layers.into()
    }

    /// The player's surface.
    pub(crate) fn player_paint(&self, radius: f32, alpha: f32) -> Element<'_, Message> {
        now_playing::background(&self.colors, &self.settings.prefs, radius, alpha)
    }

    /// Everything about the song playing, and the cover when it doesn't fade.
    fn song_side<'a>(&'a self, song: &'a SongItem, face: &Face) -> Element<'a, Message> {
        let player = &self.player;
        let u = face.u;
        let time = player.seeking.unwrap_or(player.position);
        let duration = player.duration.max(0.0);

        let line = |content: Element<'a, Message>| container(content).center_y(Length::Fill);
        let all = || Space::new().width(Length::Fill).height(Length::Fill);
        // The full-screen cover opens with F11 only.
        let cover: Element<'a, Message> = if self.now_playing {
            all().into()
        } else {
            self.opens(all().into())
        };
        let layers = stack![
            all(),
            if face.fade > 0.0 {
                all().into()
            } else {
                self.face_cover(face)
            },
            at(face.cover, cover),
            at(face.words, line(self.song_words(song, face))),
            at(face.actions, line(self.song_actions(song, u))),
            at(face.lyric, line(self.sung_line(song, face))),
        ];
        // Swift hides the cover and title in karaoke because its lyrics take
        // their place; here the lyrics have their own card, so both stay.
        let mut layers = layers.push(stack![
            at(face.seek, seek_slider(time, duration)),
            at(face.times, line(self.times(time, duration, u))),
            at(
                face.transport,
                container(self.song_transport(face)).center(Length::Fill)
            ),
        ]);
        if let Some(volume) = self.stream_volume {
            layers = layers.push(at(face.volume, volume_row(volume, u)));
        }
        if let Some(greeting) = self.greeting_layer(face) {
            layers = layers.push(greeting);
        }
        if let Some(shows_video) = self.video_choice() {
            layers = layers.push(at(
                face.switch,
                container(video_switch(shows_video)).align_right(Length::Fill),
            ));
        }
        // The dial unfolds downward under the times, keeping its size.
        if face.dial.height > 0.0 {
            let has_pitch = (self.services.player.as_ref()).is_some_and(|it| it.has_pitch());
            let view = speed_dial::view(
                self.speed.rate,
                has_pitch.then_some(self.speed.pitch),
                (duration > 0.0).then_some(duration - time),
                u,
            );
            let whole = Rectangle {
                height: speed_dial::HEIGHT * u,
                ..face.dial
            };
            layers = layers.push(frame(face.dial, whole, view));
        }
        layers.into()
    }

    /// `content`, which opens the player on a press while it is a panel.
    fn opens<'a>(&self, content: Element<'a, Message>) -> Element<'a, Message> {
        if self.now_playing {
            content
        } else {
            mouse_area(content)
                .on_press(Message::ToggleNowPlaying)
                .interaction(iced::mouse::Interaction::Pointer)
                .into()
        }
    }

    /// The song's title, which opens the player, over its artists.
    fn song_words<'a>(&'a self, song: &'a SongItem, face: &Face) -> Element<'a, Message> {
        let own = (theme::weight(Weight::Bold), face.title);
        let (font, size) = self.song_title_font(face.title).unwrap_or(own);
        // The room above the artists stays the same.
        let size = size.min(face.title * 1.2);
        column![
            self.opens(marquee::marquee(
                &song.title,
                size,
                face.title,
                face.words.width,
                font,
                theme::text(),
                false,
            )),
            self.artist_link(song, face.words.width, face.artist),
        ]
        .spacing(2)
        .into()
    }

    /// The buttons beside the title: saved, Like, devices and More.
    fn song_actions<'a>(&'a self, song: &'a SongItem, u: f32) -> Element<'a, Message> {
        let mut actions = row![].spacing(ACTION_GAP * u).align_y(Alignment::Center);
        if self.downloads.saved.contains(&song.video_id) {
            actions = actions.push(ui::saved_mark(ui::MARK * u));
        }
        if matches!(self.session, Session::SignedIn(_)) {
            actions = actions.push(self.like_button(song, u));
        }
        actions
            .push(devices_button(MORE))
            .push(transport_button(
                song_menu::icons::MORE,
                MORE,
                Some(Message::MoreMenu),
            ))
            .into()
    }

    /// The transport: the skips' centres 96 pt from play's.
    fn song_transport<'a>(&'a self, face: &Face) -> Element<'a, Message> {
        let player = &self.player;
        let playing = player.state == PlayState::Playing;
        let u = face.u;
        let slot = |content: button::Button<'a, Message>| {
            container(content).center_x((96.0 * u).min(face.transport.width / 3.0))
        };
        let skip = 37.0 * u;
        let play_scale = self.lyrics_extras.play_scale();
        row![
            slot(transport_content(
                self.skip.glyph(true, skip, true),
                Some(Message::Previous)
            )),
            slot(transport_content(
                ui::icon(
                    if playing { icons::PAUSE } else { icons::PLAY },
                    play_size(u) * play_scale.max(0.0)
                )
                .into(),
                (play_scale > 0.5).then_some(Message::TogglePlay),
            )),
            slot(transport_content(
                self.skip.glyph(false, skip, player.has_next()),
                player.has_next().then_some(Message::Next)
            )),
        ]
        .align_y(Alignment::Center)
        .into()
    }

    /// Swift `KaraokeCountdownOverlay`: the mascot stands where play is,
    /// its barks rising above it.
    fn greeting_layer<'a>(&'a self, face: &Face) -> Option<Element<'a, Message>> {
        let greeting = self.lyrics_extras.greeting()?;
        let middle = face.transport.center();
        let place = Rectangle::new(
            Point::new(
                middle.x - GREETING.width / 2.0,
                middle.y + 28.0 - GREETING.height,
            ),
            GREETING,
        );
        // The goodbye has one bubble, not three: centred all the same.
        Some(at(
            place,
            container(greeting)
                .center_x(Length::Fill)
                .align_bottom(Length::Fill),
        ))
    }

    /// The cover: the Immersive one fades into the colours behind it, the
    /// others are rounded squares with a shadow.
    fn face_cover(&self, face: &Face) -> Element<'_, Message> {
        let Face {
            cover,
            corner,
            fade,
            ..
        } = *face;
        // The full-screen cover shows the video then; the shader draws one
        // at a time.
        if self.looks.cover.is_some() && self.player_covers() && self.video(1.0).is_some() {
            return Space::new().width(Length::Fill).height(Length::Fill).into();
        }
        let image = self.cover_image(cover.width.min(cover.height), corner, fade);
        if fade > 0.0 {
            return at(cover, image);
        }
        // The shadow needs room outside the cover.
        let room = 48.0;
        let around = Rectangle {
            x: cover.x - room,
            y: cover.y - room,
            width: cover.width + 2.0 * room,
            height: cover.height + 2.0 * room,
        };
        let shadow =
            container(Space::new().width(cover.width).height(cover.height)).style(move |_| {
                container::Style {
                    background: Some(Background::Color(theme::pressed())),
                    border: Border::default().rounded(corner),
                    shadow: iced::Shadow {
                        color: Color::from_rgba(0.0, 0.0, 0.0, 0.35),
                        offset: iced::Vector::new(0.0, 8.0),
                        blur_radius: 20.0,
                    },
                    ..container::Style::default()
                }
            });
        stack![
            at(around, container(shadow).padding(room)),
            at(cover, image)
        ]
        .into()
    }

    /// The cover's picture, `side` px square while the artwork loads, then
    /// the artwork or the video, and a note if the video fails.
    fn cover_image(&self, side: f32, corner: f32, fade: f32) -> Element<'_, Message> {
        let artwork = self.current_artwork().map(|artwork| &artwork.image);
        let video = (self.video(1.0)).or_else(|| self.animated.player_video());
        let mut image = stack![].width(Length::Fill).height(Length::Fill);
        if artwork.is_none() && fade == 0.0 {
            let url = self
                .player
                .song()
                .and_then(|song| song.thumbnail_url.as_deref());
            let small = ui::cover(&self.covers, url, side, corner);
            image = image.push(container(small).center(Length::Fill));
        }
        if artwork.is_some() || video.is_some() {
            image = image.push(bleed::cover(artwork, video, fade, corner));
        }
        image.push(self.video_problem()).into()
    }

    /// The line being sung (Swift `PlayerLyricPreview`).
    fn sung_line<'a>(&'a self, song: &SongItem, face: &Face) -> Element<'a, Message> {
        let prefs = &self.settings.prefs;
        let time = self.player.seeking.unwrap_or(self.player.position) - self.lyrics_lag();
        let Some(line) = self
            .lyrics
            .as_ref()
            .filter(|(id, _)| *id == song.video_id)
            .and_then(|(_, lyrics)| match lyrics {
                Load::Loaded(lyrics) => {
                    now_playing::current_line(lyrics, time + prefs.lyrics_offset_seconds)
                }
                _ => None,
            })
        else {
            return Space::new().into();
        };
        let size = (15.0 * face.u).max(13.0);
        let shown = ui::fit(line, face.lyric.width, size);
        let own = (theme::weight(Weight::Medium), size);
        let (font, size) = self.lyrics_font(size).unwrap_or(own);
        let alignment = match prefs.lyrics_alignment {
            LyricsAlignment::Left => Alignment::Start,
            LyricsAlignment::Center => Alignment::Center,
            LyricsAlignment::Right => Alignment::End,
        };
        container(
            text(shown)
                .size(size)
                .font(font)
                .shaping(text::Shaping::Advanced)
                .color(Color {
                    a: 0.82,
                    ..theme::text()
                })
                .wrapping(text::Wrapping::None),
        )
        .align_x(alignment)
        .width(Length::Fill)
        .into()
    }

    /// The time played, the speed chip and the song's length, or away from
    /// 1× the time left at that speed.
    fn times<'a>(&self, time: f64, duration: f64, u: f32) -> Element<'a, Message> {
        let size = (12.0 * u).max(11.0);
        let clock = |seconds: f64| {
            text(ui::clock(seconds))
                .size(size)
                .color(theme::secondary())
        };
        // Swift's chip: accent-filled away from 1×; the open dial stands in for it.
        let rate = self.speed.rate;
        let changed = (rate - 1.0).abs() > 0.001;
        let lit = changed || self.speed.pitch != 0;
        let dial = self.speed_dial.map_or(0.0, |dial| dial.amount());
        let shown = 1.0 - dial.clamp(0.0, 1.0);
        let speed = button(
            text(PlaybackSpeed::label(rate))
                .size(size)
                .font(theme::weight(Weight::Bold)),
        )
        .padding([2.0, 9.0])
        .on_press_maybe((shown == 1.0).then_some(Message::SpeedDial(true)))
        .style(move |_, status| {
            let white = |a| Color::from_rgba(1.0, 1.0, 1.0, a);
            let (fill, edge) = if lit {
                (
                    Color {
                        a: 0.55,
                        ..theme::accent()
                    },
                    theme::accent(),
                )
            } else if status == button::Status::Hovered {
                (white(0.22), white(0.2))
            } else {
                (white(0.14), white(0.2))
            };
            let fade = |color: Color| Color {
                a: color.a * shown,
                ..color
            };
            button::Style {
                background: Some(Background::Color(fade(fill))),
                border: Border::default()
                    .rounded(theme::PILL)
                    .width(1)
                    .color(fade(edge)),
                text_color: fade(theme::text()),
                ..button::Style::default()
            }
        });
        let end = if changed {
            text(format!("−{}", ui::clock((duration - time).max(0.0) / rate)))
                .size(size)
                .color(theme::secondary())
        } else {
            clock(duration)
        };
        row![
            container(clock(time)).width(Length::Fill),
            speed,
            container(end).align_right(Length::Fill),
        ]
        .align_y(Alignment::Center)
        .into()
    }

    /// Swift `PlayerLikeButton`: a 26 pt heart, as WoofPlay's `VoteSticker`.
    fn like_button<'a>(&'a self, song: &'a SongItem, u: f32) -> Element<'a, Message> {
        let liked = self.liked.contains(&song.video_id);
        crate::vote::vote(
            crate::stickers::HEART,
            liked,
            26.0 * u,
            40.0 * u,
            theme::text().scale_alpha(0.6),
            Message::Like(Box::new(song.clone()), !liked),
        )
    }

    /// The artist under the title, opening their page; an error or
    /// "Loading…" in its place while the song starts.
    fn artist_link<'a>(
        &'a self,
        song: &'a SongItem,
        width: f32,
        size: f32,
    ) -> Element<'a, Message> {
        let player = &self.player;
        match (&player.error, player.starting) {
            (Some(error), _) => text(ui::fit(error, width, size))
                .size(size)
                .color(theme::secondary())
                .into(),
            (None, true) => text("Loading…").size(size).color(theme::secondary()).into(),
            // ponytail: several artists open the first; the song menu asks which.
            (None, false) => button(
                text(ui::fit(&ui::artists(&song.artists), width, size))
                    .size(size)
                    .wrapping(text::Wrapping::None),
            )
            .padding(0)
            .on_press_maybe(
                song_menu::named_artists(song)
                    .first()
                    .map(|artist| Message::OpenArtist((*artist).clone())),
            )
            .style(|_, status| button::Style {
                text_color: if status == button::Status::Hovered {
                    theme::text()
                } else {
                    theme::secondary()
                },
                ..button::Style::default()
            })
            .into(),
        }
    }

    /// Swift `showsKaraoke`, eased: the full player shows word-timed lyrics
    /// with karaoke on, so the cover and the title make way for them.
    fn karaoke_shown(&self, song: &SongItem) -> f32 {
        let words = self.lyrics.as_ref().is_some_and(|(id, lyrics)| {
            *id == song.video_id && matches!(lyrics, Load::Loaded(lyrics) if lyrics.has_words())
        });
        if self.now_playing && self.view.card == Card::Lyrics && words {
            self.lyrics_extras.karaoke_shift()
        } else {
            0.0
        }
    }

    pub(crate) fn lyrics_pane<'a>(
        &'a self,
        song: &'a SongItem,
        size: f32,
    ) -> Option<now_playing::LyricsPane<'a>> {
        let (_, lyrics) = self
            .lyrics
            .as_ref()
            .filter(|(id, _)| *id == song.video_id)?;
        let own = (theme::weight(Weight::Bold), size);
        let (font, size) = self.lyrics_font(size).unwrap_or(own);
        Some(now_playing::LyricsPane {
            lyrics,
            time: self.player.seeking.unwrap_or(self.player.position) - self.lyrics_lag(),
            prefs: &self.settings.prefs,
            extras: &self.lyrics_extras,
            video_id: &song.video_id,
            size,
            font,
        })
    }

    /// Lyrics and Comments over Up Next. In the panel one of the two is
    /// open and the other folded to its header.
    fn cards<'a>(&'a self, song: &'a SongItem, face: &Face, t: f32) -> Element<'a, Message> {
        let queue = &self.player.queue;
        let first = self.queue_first();
        let count = queue.songs.len() - first;
        stack![
            Space::new().width(Length::Fill).height(Length::Fill),
            // Swift drops the lyrics panel's glass in karaoke.
            card(
                face.top,
                face.top_open,
                1.0 - self.karaoke_shown(song),
                self.cards_head(song, face, t),
                || self.cards_top_body(song, face)
            ),
            card(
                face.bottom,
                face.bottom_open,
                1.0,
                self.queue_title(face, count),
                || self.queue_body(face, count, first)
            ),
        ]
        .into()
    }

    /// The top card's header: the Lyrics and Comments tabs, the lyrics'
    /// menu, and Full screen while the player isn't.
    fn cards_head<'a>(&'a self, song: &'a SongItem, face: &Face, t: f32) -> Element<'a, Message> {
        let top_shown = self.now_playing || self.view.top_open();
        let tab =
            |card: Card, label: &'a str| card_tab(top_shown && self.view.card == card, card, label);
        let mut head = row![
            tab(Card::Lyrics, "Lyrics"),
            tab(Card::Comments, "Comments"),
            Space::new().width(Length::Fill),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        if self.view.card == Card::Lyrics && self.lyrics_pane(song, face.lyrics).is_some() {
            head = head.push(self.lyrics_extras.more_button());
        }
        if t < 1.0 {
            head = head.push(downloads::downloads::hint(
                button(
                    container(ui::icon(crate::shell::icons::EXPAND, 20.0).opacity(1.0_f32 - t))
                        .center(40.0),
                )
                .padding(0)
                .on_press_maybe((!self.now_playing).then_some(Message::ToggleNowPlaying))
                .style(|_, status| button::Style {
                    background: (status == button::Status::Hovered)
                        .then_some(Background::Color(theme::hover())),
                    border: Border::default().rounded(theme::PILL),
                    ..button::Style::default()
                }),
                "Full screen".to_owned(),
            ));
        }
        head.into()
    }

    /// The top card's body: the lyrics, a note while they load, or the comments.
    fn cards_top_body<'a>(&'a self, song: &'a SongItem, face: &Face) -> Element<'a, Message> {
        match (self.view.card, self.lyrics_pane(song, face.lyrics)) {
            (Card::Lyrics, Some(pane)) => now_playing::lyrics_body(pane),
            (Card::Lyrics, None) => container(
                text("Looking for lyrics…")
                    .size(14)
                    .color(theme::secondary()),
            )
            .center(Length::Fill)
            .into(),
            (Card::Comments, _) => self
                .comments
                .view(&self.covers, matches!(self.session, Session::SignedIn(_))),
        }
    }

    /// Up Next's header: its title and count, Shuffle, Repeat and Show all
    /// while it is open, and a press that opens it while folded.
    fn queue_title<'a>(&'a self, face: &Face, count: usize) -> Element<'a, Message> {
        let full = self.now_playing;
        let mut title = row![
            text("Up Next").size(20).font(theme::weight(Weight::Bold)),
            text(match count {
                0 => String::new(),
                _ if face.bottom.width < COUNT_ROOM => String::new(),
                1 => "1 song".to_owned(),
                n => format!("{n} songs"),
            })
            .size(13)
            .color(theme::secondary())
            .width(Length::Fill),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        if full || !self.view.top_open() {
            title = self.queue_pills(title);
        }
        let folded = !full && self.view.top_open();
        if folded {
            title = title.push(container(ui::icon(crate::shell::icons::UP, 20.0)).center(40.0));
        }
        let title = container(title)
            .padding(Padding::ZERO.left(8.0))
            .center_y(Length::Fill);
        if folded {
            crate::design::focus::stop(
                mouse_area(title)
                    .on_press(Message::ShowQueue)
                    .interaction(iced::mouse::Interaction::Pointer),
                14.0,
            )
        } else {
            title.into()
        }
    }

    /// Swift's `playbackPillsRow` at the end of `title`: Shuffle and
    /// Repeat, then Show all or Show next once songs have played.
    fn queue_pills<'a>(
        &self,
        title: iced::widget::Row<'a, Message>,
    ) -> iced::widget::Row<'a, Message> {
        let queue = &self.player.queue;
        let mut title = title
            .push(queue_button(
                song_menu::icons::SHUFFLE,
                "Shuffle",
                queue.is_shuffle_on,
                (queue.songs.len() > 1).then_some(Message::Shuffle),
            ))
            .push(queue_button(
                icons::REPEAT,
                "Repeat this song",
                queue.is_repeat_on,
                Some(Message::Repeat),
            ));
        if queue.index > 0 {
            // The songs already played are in the queue too.
            title = title.push(ui::pill_button(
                if self.view.whole_queue {
                    "Show next"
                } else {
                    "Show all"
                },
                Message::WholeQueue,
            ));
        }
        title
    }

    /// Up Next's songs, or a note when none come after this one.
    fn queue_body<'a>(&'a self, face: &Face, count: usize, first: usize) -> Element<'a, Message> {
        if count == 0 {
            return container(
                column![
                    text("Nothing after this song.")
                        .size(14)
                        .color(theme::secondary()),
                    self.extend_radio(),
                ]
                .align_x(Alignment::Center),
            )
            .center(Length::Fill)
            .into();
        }
        let queue = &self.player.queue;
        now_playing::queue(
            &self.covers,
            &self.queue_list,
            &queue.songs,
            queue.index,
            first,
            self.queue_drag,
            face.bottom.width - 2.0 * CARD_PAD,
            self.extend_radio(),
        )
    }

    /// Extend Radio after the last song of Up Next. A guest's queue is the room's.
    fn extend_radio(&self) -> Option<Element<'_, Message>> {
        let player = &self.player;
        if player.song().is_none() || self.together.is_guest() {
            return None;
        }
        let (label, message) = if player.is_extending {
            ("Finding songs…", None)
        } else {
            ("Extend Radio", Some(Message::ExtendRadio))
        };
        let failed = (player.extend_failed_at == Some(player.queue.songs.len())).then(|| {
            text("No more songs found. Check your connection and try again.")
                .size(13)
                .color(theme::secondary())
        });
        let content = column![ui::pill_button(label, message)]
            .push(failed)
            .spacing(8)
            .align_x(Alignment::Center);
        Some(
            container(content)
                .center_x(Length::Fill)
                .padding([14, 0])
                .into(),
        )
    }

    /// The queue's first song Up Next shows.
    pub(crate) fn queue_first(&self) -> usize {
        let queue = &self.player.queue;
        if self.view.whole_queue {
            0
        } else {
            (queue.index + 1).min(queue.songs.len())
        }
    }
}

/// Shuffle or Repeat beside Up Next, brighter with its word when it's on.
fn queue_button<'a>(
    glyph: &'static [u8],
    label: &str,
    is_on: bool,
    message: Option<Message>,
) -> Element<'a, Message> {
    let state = if is_on { "on" } else { "off" };
    downloads::downloads::hint(
        button(
            container(ui::icon(glyph, 18.0).opacity(if is_on { 1.0_f32 } else { 0.7 }))
                .center(36.0),
        )
        .padding(0)
        .on_press_maybe(message)
        .style(move |_, status| button::Style {
            background: match (is_on, status) {
                (true, _) => Some(theme::pressed()),
                (_, button::Status::Hovered) => Some(theme::hover()),
                _ => None,
            }
            .map(Background::Color),
            border: Border::default().rounded(theme::PILL),
            ..button::Style::default()
        }),
        format!("{label}: {state}"),
    )
}

/// The song's cover or its video. Dark under it, so its words show on any cover.
fn video_switch<'a>(shows_video: bool) -> Element<'a, Message> {
    let side = |label, is_on: bool| {
        button(
            container(
                text(label)
                    .size(13)
                    .font(theme::weight(Weight::Semibold))
                    .color(Color::WHITE),
            )
            .center(Length::Fill),
        )
        .padding(0)
        .width(Length::Fill)
        .height(Length::Fill)
        .on_press_maybe((!is_on).then_some(Message::Video(crate::videos::Msg::Toggle)))
        .style(move |_, status| {
            let alpha = match (is_on, status) {
                (true, _) => 0.26,
                (_, button::Status::Hovered) => 0.12,
                _ => 0.0,
            };
            button::Style {
                background: Some(Background::Color(Color::WHITE.scale_alpha(alpha))),
                border: Border::default().rounded(theme::PILL),
                ..button::Style::default()
            }
        })
    };
    container(row![side("Song", !shows_video), side("Video", shows_video)].spacing(2))
        .padding(3)
        .width(SWITCH.width)
        .height(SWITCH.height)
        .style(|_| crate::dock::fill(Color::BLACK.scale_alpha(0.62), theme::PILL))
        .into()
}

/// A tab in the top card's header, shaded while `on`.
fn card_tab(on: bool, card: Card, label: &str) -> button::Button<'_, Message> {
    button(
        text(label)
            .size(15)
            .font(theme::weight(Weight::Semibold))
            .wrapping(text::Wrapping::None),
    )
    .padding([9, 14])
    .on_press(Message::ShowCard(card))
    .style(move |_, status| button::Style {
        background: if on {
            Some(Background::Color(theme::pressed()))
        } else {
            (status == button::Status::Hovered).then_some(Background::Color(theme::hover()))
        },
        border: Border::default().rounded(theme::PILL),
        text_color: if on {
            theme::text()
        } else {
            theme::secondary()
        },
        ..button::Style::default()
    })
}

/// A card in `rect` with its header. Its body keeps the place it has when
/// the card is `open` tall, and is cut off where the card ends.
fn card<'a>(
    rect: Rectangle,
    open: f32,
    glass: f32,
    head: Element<'a, Message>,
    body: impl FnOnce() -> Element<'a, Message>,
) -> Element<'a, Message> {
    let back = container(Space::new())
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::Style {
            border: Border::default()
                .rounded(CARD_RADIUS)
                .width(1)
                .color(Color::from_rgba(1.0, 1.0, 1.0, 0.08 * glass)),
            ..crate::dock::fill(Color::from_rgba(1.0, 1.0, 1.0, 0.07 * glass), CARD_RADIUS)
        });
    let inside = Rectangle {
        x: rect.x + CARD_PAD,
        width: (rect.width - 2.0 * CARD_PAD).max(0.0),
        y: rect.y + CARD_PAD,
        height: HEAD - 2.0 * CARD_PAD,
    };
    let mut layers = stack![at(rect, back), at(inside, head)];
    // As it folds the body's end is cut off just above the card's.
    let place = Rectangle {
        y: rect.y + HEAD,
        height: (open - HEAD - CARD_PAD).max(0.0),
        ..inside
    };
    let shown = Rectangle {
        height: (rect.height - HEAD - CARD_PAD).min(place.height),
        ..place
    };
    if shown.height > 1.0 {
        layers = layers.push(frame::frame(shown, place, body()));
    }
    layers.into()
}

/// The seek bar at `time` of `duration` seconds.
fn seek_slider<'a>(time: f64, duration: f64) -> Element<'a, Message> {
    crate::design::focus::slides(
        10,
        Some(Message::Seek),
        slider(
            0.0..=duration.max(0.001),
            time.min(duration),
            Message::Seeking,
        )
        .on_release(Message::Seek)
        .step(0.5)
        .height(SLIDER)
        .style(thick_seek),
    )
}

/// `seek_style` with a thick rounded track.
/// This app's mixer volume: a quiet speaker, the slider, a loud one.
fn volume_row<'a>(volume: f32, u: f32) -> Element<'a, Message> {
    let icon = |svg| ui::icon(svg, (18.0 * u).max(14.0));
    row![
        icon(crate::icons::QUIET),
        crate::design::focus::slides(
            5,
            None,
            slider(0.0..=1.0, volume, Message::SetStreamVolume)
                .step(0.01_f32)
                .height(SLIDER)
                .style(thick_seek)
        ),
        icon(crate::icons::LOUD),
    ]
    .spacing(10.0 * u)
    .align_y(Alignment::Center)
    .into()
}

pub(crate) fn thick_seek(theme: &iced::Theme, status: slider::Status) -> slider::Style {
    let mut style = crate::seek_style(theme, status);
    style.rail.width = 6.0;
    style.rail.border = Border::default().rounded(3);
    style.rail.backgrounds.1 = Background::Color(Color {
        a: 0.25,
        ..theme::text()
    });
    style
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dock::Layout;

    fn inside(rect: Rectangle, outer: Rectangle) -> bool {
        rect.x >= outer.x - 0.5
            && rect.y >= outer.y - 0.5
            && rect.x + rect.width <= outer.x + outer.width + 0.5
            && rect.y + rect.height <= outer.y + outer.height + 0.5
    }

    /// Every part stays inside the player, the rows in order, with the dial
    /// shut or open, either card open, at every window size.
    #[test]
    fn every_part_fits() {
        for window in [
            (880.0, 560.0),
            (1080.0, 640.0),
            (1280.0, 840.0),
            (1680.0, 1000.0),
        ] {
            let window = Size::new(window.0, window.1);
            let dock = Layout::new(window);
            let place = dock.contents(Panel::Song, 500.0);
            let open = dock.panel(Panel::Song, 500.0);
            let whole = Rectangle::new(Point::ORIGIN, window);
            for dial in [0.0, 1.0] {
                let actions = |u| actions_width(u, true, true);
                let bleeds = Some(((open, 34.0), open));
                let panels =
                    [(None, 0.0), (None, 0.5), (None, 1.0), (bleeds, 0.0)].map(|(bleeds, fold)| {
                        let face = Face::panel(place, bleeds, dock.small, dial, fold, actions);
                        (face, if bleeds.is_some() { open } else { place })
                    });
                let windows = [(true, 0.0), (false, 0.0), (false, 1.0)].map(|(bleeds, wide)| {
                    (
                        Face::window(window, dock.small, dial, bleeds, wide, actions),
                        whole,
                    )
                });
                for (face, outer) in panels.into_iter().chain(windows) {
                    face_fits(&face, outer, &format!("{window:?} dial {dial}: {face:#?}"));
                }
            }
        }
    }

    /// Every part sits inside the face's outline, the text rows stack, and nothing is squeezed.
    fn face_fits(face: &Face, outer: Rectangle, note: &str) {
        for rect in [
            face.cover,
            face.words,
            face.actions,
            face.switch,
            face.lyric,
            face.seek,
            face.times,
            face.transport,
            face.top,
            face.bottom,
        ] {
            assert!(inside(rect, outer), "{rect:?} {note}");
        }
        for pair in [
            face.words,
            face.lyric,
            face.seek,
            face.times,
            face.transport,
        ]
        .windows(2)
        {
            assert!(pair[0].y + pair[0].height <= pair[1].y + 0.5, "{note}");
        }
        assert!(face.words.width > 90.0, "{note}");
        assert!(
            face.top.height >= HEAD && face.bottom.height >= HEAD,
            "{note}"
        );
        assert!(
            face.transport.x + face.transport.width < face.top.x,
            "{note}"
        );
    }

    /// Both ends of the growth are the faces themselves, so nothing jumps.
    #[test]
    fn growing_starts_and_ends_on_the_real_faces() {
        let actions = |u| actions_width(u, false, true);
        let window = Size::new(1280.0, 840.0);
        let place = Layout::new(window).contents(Panel::Song, 400.0);
        let panel = Face::panel(place, None, false, 0.0, 0.0, actions);
        let full = Face::window(window, false, 0.0, true, 0.0, actions);
        let show = |face: &Face| format!("{face:?}");
        assert_eq!(show(&Face::mix(&panel, &full, 0.0)), show(&panel));
        let end = Face::mix(&panel, &full, 1.0);
        assert!((end.cover.width - full.cover.width).abs() < 0.01);
        assert!((end.transport.y - full.transport.y).abs() < 0.01);
    }
}
