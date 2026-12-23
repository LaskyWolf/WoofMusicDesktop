//! The dock across the window's bottom (Board, the tabs, recently played, the
//! mini player and Search) and the panel that grows out of it.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::design::focus::button;
use iced::font::Weight;
use iced::gradient::Linear;
use iced::widget::{
    Space, column, container, mouse_area, opaque, row, stack, svg, text, text_input,
};
use iced::{
    Alignment, Background, Border, Color, Element, Gradient, Length, Padding, Point, Radians,
    Rectangle, Size, Task, Vector,
};
use trop::library::history_view_model::HistoryRow;
use trop::network::models::yt_item::SongItem;

use crate::app::tab_glyphs;
use crate::frame::{self, at, frame};
use crate::glide::{self, Glide};
use crate::liquid::{Blob, Bounce, Pose};
use crate::{App, Message, Route, glass, icons, search, theme, tiles, title_bar, ui};

/// What opens above the dock, one at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Board,
    Recent,
    Song,
    Search,
}

impl Panel {
    /// Board and Search cover the window's width; the others hug the bar.
    pub fn wide(self) -> bool {
        matches!(self, Panel::Board | Panel::Search)
    }

    /// The order the dock's buttons come in: contents slide that way.
    fn place(self) -> usize {
        match self {
            Panel::Board => 0,
            Panel::Recent => 1,
            Panel::Song => 2,
            Panel::Search => 3,
        }
    }
}

/// The panel growing from the dock, or turning into another one.
const GROW: Duration = Duration::from_millis(420);
/// The contents of a closing panel going away.
const LEAVE: Duration = Duration::from_millis(180);
/// How far the contents slide when one panel turns into another.
const SLIDE: f32 = 56.0;
/// How far the shade's soft top reaches above and below the top bar's end.
const SHADE_EDGE: f32 = 20.0;
/// The tabs' platter and their pages sliding to the one clicked.
pub const TAB_TIME: Duration = Duration::from_millis(420);
/// Recently played moving up one place.
const SHIFT: Duration = Duration::from_millis(420);

const BAR_GLASS: u64 = 1;
const BOARD_GLASS: u64 = 2;
const SEARCH_GLASS: u64 = 13;
const PANEL_GLASS: u64 = 18;
const LENS_GLASS: u64 = 19;
const PANEL_RADIUS: f32 = 34.0;
/// The blur of the risen panel, menus and popovers, logical px: their text
/// stays readable over any page.
const BLUR: f32 = 24.0;
/// The dock bar is clear glass, like iOS's bars: the page shows through it,
/// barely softened.
const BAR_BLUR: f32 = 0.3;

pub struct Panels {
    pub open: Option<Panel>,
    /// The panel drawn: the open one, or the one closing.
    pub shown: Panel,
    /// The panel this one took over from, and when.
    swap: Option<(Panel, Instant)>,
    /// Where the shape set off from, and when.
    start: (Rectangle, f32),
    moved: Option<Instant>,
    /// 0 the dock's glass, 1 the panel's fill.
    rise: Glide,
    /// How dark the page behind is.
    shade: Glide,
    /// How hidden the contents are.
    veil: Glide,
    /// 0 the tabs, 1 the search field.
    field: Glide,
}

impl Default for Panels {
    fn default() -> Self {
        Self {
            open: None,
            shown: Panel::Song,
            swap: None,
            start: (Rectangle::default(), 0.0),
            moved: None,
            rise: Glide::at(0.0),
            shade: Glide::at(0.0),
            veil: Glide::at(1.0),
            field: Glide::at(0.0),
        }
    }
}

impl Panels {
    pub fn moving(&self) -> bool {
        self.moved.is_some_and(|at| at.elapsed() < GROW)
            || [self.rise, self.shade, self.veil, self.field]
                .iter()
                .any(Glide::moving)
    }

    /// Whether any of the panel is on screen.
    fn visible(&self) -> bool {
        self.open.is_some() || self.moving()
    }

    /// Whether `panel` is open, or on its way out.
    pub fn shows(&self, panel: Panel) -> bool {
        self.visible() && self.shown == panel
    }

    /// Opens `to`, or closes the panel. `now` is its shape at this moment.
    fn go(&mut self, to: Option<Panel>, now: (Rectangle, f32)) {
        if self.open == to {
            return;
        }
        self.start = now;
        self.moved = Some(Instant::now());
        self.swap = match (self.open, to) {
            (Some(from), Some(_)) => Some((from, Instant::now())),
            _ => None,
        };
        if let Some(panel) = to {
            self.shown = panel;
            self.shade.go(if panel.wide() { 0.65 } else { 0.35 }, GROW);
        } else {
            self.shade.go(0.0, GROW);
        }
        let open = f32::from(u8::from(to.is_some()));
        self.rise.go(open, GROW);
        self.veil
            .go(1.0 - open, if to.is_some() { GROW } else { LEAVE });
        self.field
            .go(f32::from(u8::from(to == Some(Panel::Search))), GROW);
        self.open = to;
    }

    /// The panel whose contents show, how far they have slid and how hidden
    /// they are: the old ones leave, then the new ones arrive.
    fn contents(&self) -> (Panel, f32, f32) {
        let veil = self.veil.value();
        let Some((from, at)) = self.swap.filter(|(_, at)| at.elapsed() < GROW) else {
            return (self.shown, 0.0, veil);
        };
        let way = if self.shown.place() > from.place() {
            1.0
        } else {
            -1.0
        };
        let leaving = at.elapsed().as_secs_f32() / LEAVE.as_secs_f32();
        if leaving < 1.0 {
            (from, -way * SLIDE * leaving, veil.max(leaving))
        } else {
            let here = glide::since(at + LEAVE, GROW - LEAVE);
            (self.shown, way * SLIDE * (1.0 - here), veil.max(1.0 - here))
        }
    }
}

/// Where everything in the dock goes, in window coordinates.
#[derive(Debug, Clone, Copy)]
pub struct Layout {
    window: Size,
    /// Labels, the Previous button and some margins go to make room.
    pub small: bool,
    /// How many recently played covers fit.
    pub covers: usize,
    pub board: Rectangle,
    pub bar: Rectangle,
    pub search: Rectangle,
    /// A tab, and the platter on it.
    tab: Size,
    recent: Rectangle,
    cover: f32,
    cover_gap: f32,
    /// Between the clock and the covers.
    aside: f32,
    mini: Rectangle,
}

/// The last press on the dock's glass.
#[derive(Debug, Clone, Copy)]
pub struct Touch {
    /// Where it began, and where the pointer is now.
    anchor: Point,
    at: Point,
    held: bool,
    /// When it began, and when it lets go: a tap plays the whole press.
    since: Option<Instant>,
    lets_go: Option<Instant>,
    /// The glass pressed, and its light: how strong, and how far it spread.
    on: Option<u64>,
    glow: Glide,
    spread: Glide,
    bounce: Bounce,
}

impl Touch {
    pub const REST: Self = Self {
        anchor: Point::ORIGIN,
        at: Point::ORIGIN,
        held: false,
        since: None,
        lets_go: None,
        on: None,
        glow: Glide::at(0.0),
        spread: Glide::at(0.0),
        bounce: Bounce::REST,
    };

    /// How long the light takes to spread to the glass's farthest corner.
    const SPREAD: Duration = Duration::from_millis(500);

    /// On iOS a tap keeps the button big for about half a second (WWDC25
    /// session 219); a press shows for this long at least.
    const SHORTEST: Duration = Duration::from_millis(250);

    pub fn moving(&self) -> bool {
        self.lets_go.is_some() || self.glow.moving() || self.spread.moving() || self.bounce.moving()
    }

    /// Each frame: springs back once a short tap has shown.
    pub fn tick(&mut self, now: Instant) {
        if self.lets_go.is_some_and(|at| at <= now) {
            self.lets_go = None;
            self.bounce.go(0.0);
        }
    }
}

/// Space beside the dock, under it, and between its three parts.
const SIDE: f32 = 20.0;
const UNDER: f32 = 18.0;
const GAP: f32 = 12.0;
/// The bar's inner margin, its left one and above and below what's in it.
const PAD: f32 = 6.0;
/// The mini player's cover, and its corners.
const MINI_COVER: f32 = 46.0;
const MINI_COVER_RADIUS: f32 = 12.0;
/// Around the mini player's parts, and between the cover, the words and the buttons.
const MINI_INSET: f32 = 12.0;
/// The mini player's Play glyph, and Previous's and Next's.
const MINI_PLAY: f32 = 24.0;
const MINI_SKIP: f32 = 20.0;
/// Between two tabs, so what's under one never reaches the next.
const TAB_GAP: f32 = 4.0;
/// Most and fewest covers recently played shows.
const COVERS: (usize, usize) = (2, 8);
/// The tabs, in their order.
pub const TABS: [(Route, &str, &[u8]); 3] = [
    (Route::Home, "Home", crate::shell::icons::HOME),
    (Route::Library, "Library", crate::shell::icons::LIBRARY),
    (Route::Explore, "Explore", crate::shell::icons::EXPLORE),
];

/// `route`'s place among the tabs.
pub fn tab_index(route: &Route) -> Option<usize> {
    TABS.iter().position(|(tab, ..)| tab == route)
}

impl Layout {
    pub fn new(window: Size) -> Self {
        // Below this the full dock with its fewest covers doesn't fit.
        let small = window.width < 1190.0 || window.height < 640.0;
        let pick = |normal: f32, smaller: f32| if small { smaller } else { normal };
        let height = pick(80.0, 64.0);
        let tab = Size::new(pick(122.0, 80.0), height - 2.0 * PAD);
        let tabs = 3.0 * tab.width + 2.0 * TAB_GAP;
        let cover = pick(48.0, 40.0);
        let cover_gap = pick(8.0, 6.0);
        // The clock's platter reaches past it, and not the first cover.
        let aside = (tab.height - cover) / 2.0 + TAB_GAP;
        let inside = pick(16.0, 10.0);
        let margins = (inside, pick(10.0, 6.0));
        let mini = pick(332.0, 256.0);
        // The bar without any covers, then as many as the window leaves room for.
        let bare = PAD + tabs + margins.0 + margins.1 + 2.0 * inside + cover + aside + mini + PAD;
        let room = window.width - 2.0 * (SIDE + height + GAP);
        let covers =
            (((room - bare) / (cover + cover_gap)).max(0.0) as usize).clamp(COVERS.0, COVERS.1);
        let shelf = 2.0 * inside + cover + aside + covers as f32 * (cover + cover_gap) - cover_gap;
        let width = bare - 2.0 * inside - cover - aside + shelf;
        let x = ((window.width - width - 2.0 * (height + GAP)) / 2.0).round();
        let y = window.height - UNDER - height;
        let round = |x: f32| Rectangle::new(Point::new(x, y), Size::new(height, height));
        let bar = Rectangle::new(Point::new(x + height + GAP, y), Size::new(width, height));
        let recent = Rectangle::new(
            Point::new(bar.x + PAD + tabs + margins.0, y + PAD),
            Size::new(shelf, height - 2.0 * PAD),
        );
        Self {
            window,
            small,
            covers,
            board: round(x),
            bar,
            search: round(bar.x + width + GAP),
            tab,
            recent,
            cover,
            cover_gap,
            aside,
            mini: Rectangle::new(
                Point::new(recent.x + shelf + margins.1, y + PAD),
                Size::new(mini, height - 2.0 * PAD),
            ),
        }
    }

    fn radius(&self) -> f32 {
        self.bar.height / 2.0
    }

    /// The mini player's left corners: round with its cover, so its edge
    /// meets the timeline's straight start.
    fn song_corner(&self) -> f32 {
        MINI_COVER_RADIUS + (self.mini.height - MINI_COVER) / 2.0
    }

    /// How far a tab is from the first one.
    fn tab_x(&self, index: usize) -> f32 {
        index as f32 * (self.tab.width + TAB_GAP)
    }

    /// The left and right edges of the platter on `spot`.
    fn platter_on(&self, spot: Spot) -> (f32, f32) {
        let from = |x: f32, width: f32| (x, x + width);
        match spot {
            Spot::Tab(index) => from(self.bar.x + PAD + self.tab_x(index), self.tab.width),
            Spot::Board => from(self.board.x + PAD, self.board.width - 2.0 * PAD),
            Spot::Recent => {
                let wide = self.recent.height;
                from(
                    self.recent.x + self.clock() - (wide - self.cover) / 2.0,
                    wide,
                )
            }
            Spot::Song => from(self.mini.x, self.mini.width),
        }
    }

    /// From the shelf's left edge to the clock.
    fn clock(&self) -> f32 {
        let covers = self.covers as f32 * (self.cover + self.cover_gap) - self.cover_gap;
        (self.recent.width - self.cover - self.aside - covers) / 2.0
    }

    /// From the window's bottom to where a panel's contents end.
    fn floor(&self, panel: Panel) -> f32 {
        match (panel.wide(), self.small) {
            (true, false) => 102.0,
            (true, true) => 86.0,
            (false, false) => 104.0,
            (false, true) => 86.0,
        }
    }

    /// The room a panel's contents have at most.
    pub fn room(&self, panel: Panel) -> Size {
        let height = match (panel.wide(), self.small) {
            (true, false) => 190.0,
            (true, true) => 164.0,
            (false, false) => 188.0,
            (false, true) => 164.0,
        };
        let width = match (panel.wide(), self.small) {
            (true, false) => self.window.width - 48.0,
            (true, true) => self.window.width - 36.0,
            (false, _) => self.bar.width - 4.0,
        };
        Size::new(width, self.window.height - height)
    }

    /// Where `panel`'s contents go when they are `tall`.
    pub fn contents(&self, panel: Panel, tall: f32) -> Rectangle {
        let room = self.room(panel);
        let height = tall.min(room.height);
        Rectangle::new(
            Point::new(
                (self.bar.center_x() - room.width / 2.0)
                    .min(self.window.width - room.width)
                    .max(0.0),
                self.window.height - self.floor(panel) - height,
            ),
            Size::new(room.width, height),
        )
    }

    /// `panel` itself, round its contents and the dock.
    pub fn panel(&self, panel: Panel, tall: f32) -> Rectangle {
        let contents = self.contents(panel, tall);
        // Above the contents; beside the window or the bar; under the dock.
        let (above, beside, below) = match (panel.wide(), self.small) {
            (true, false) => (22.0, 12.0, 10.0),
            (true, true) => (18.0, 8.0, 8.0),
            (false, _) => (18.0, 6.0, 8.0),
        };
        let top = (contents.y - above).max(title_bar::HEIGHT - 2.0);
        let (x, width) = if panel.wide() {
            (beside, self.window.width - 2.0 * beside)
        } else {
            (self.bar.x - beside, self.bar.width + 2.0 * beside)
        };
        Rectangle::new(
            Point::new(x, top),
            Size::new(width, self.window.height - below - top),
        )
    }
}

/// What the platter can mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    Board,
    Tab(usize),
    Recent,
    Song,
}

impl App {
    pub(crate) fn dock(&self) -> Layout {
        Layout::new(self.window)
    }

    /// The open panel's button, or else the tab. With the search field open,
    /// the tab is the first thing in the bar.
    fn spot(&self) -> Option<Spot> {
        let tab = tab_index(&self.stack[0].route);
        match self.panels.open {
            Some(Panel::Board) => Some(Spot::Board),
            Some(Panel::Recent) => Some(Spot::Recent),
            Some(Panel::Song) => Some(Spot::Song),
            Some(Panel::Search) => tab.map(|_| Spot::Tab(0)),
            // History's page marks the clock it opens from.
            None if *self.route() == Route::History => Some(Spot::Recent),
            None => tab.map(Spot::Tab),
        }
    }

    /// After every message: the platter follows what's open. It only moves
    /// along with the dock when the window changes size.
    pub(crate) fn follow_platter(&mut self) {
        let Some(spot) = self.spot() else {
            self.platter = None;
            return;
        };
        let (left, right) = self.dock().platter_on(spot);
        match &mut self.platter {
            Some((blob, at)) if *at != spot => {
                *at = spot;
                blob.go(left, right);
            }
            Some((blob, _)) if blob.is_at(left, right) => {}
            place => *place = Some((Blob::at(left, right), spot)),
        }
    }

    pub(crate) fn platter_moving(&self) -> bool {
        self.platter.as_ref().is_some_and(|(blob, _)| blob.moving())
    }

    /// Where the platter is in this frame.
    fn platter_pose(&self, dock: &Layout) -> Option<Pose> {
        let (blob, _) = self.platter.as_ref()?;
        // Dev aid: WOOF_LENS=0.1 holds the platter that many seconds into
        // its move from Home to Library.
        let held = std::env::var("WOOF_LENS").ok().and_then(|v| v.parse().ok());
        Some(match held {
            Some(t) => Blob::held(
                dock.platter_on(Spot::Tab(0)),
                dock.platter_on(Spot::Tab(1)),
                t,
            ),
            None => blob.pose(),
        })
    }

    /// The platter, and the lens it lifts into: the one under the dock's
    /// buttons, the other over them.
    fn platter_layers(&self, dock: &Layout, down: f32) -> [Option<Element<'_, Message>>; 2] {
        // iOS's lens is 70 pt tall on a bar of 62, and 4.2 pt wider than the
        // platter on each side:
        // <https://github.com/sdegenaar/liquid_glass_widgets/pull/530>
        const BAR: f32 = 62.0;
        const LENS: Size = Size::new(4.2, 70.0);
        // The platter is gone once the lens is up this far.
        const GONE: f32 = 0.15;
        let Some(pose) = self.platter_pose(dock) else {
            return [None, None];
        };
        let lift = pose.lift;
        let shape = |wider: f32, height: f32| {
            let height = height * pose.tall;
            Rectangle::new(
                Point::new(pose.left - wider, dock.bar.center_y() + down - height / 2.0),
                Size::new(pose.right - pose.left + 2.0 * wider, height),
            )
        };
        let left = (1.0 - lift / GONE).max(0.0);
        let platter = (left > 0.0).then(|| {
            // The left corners tighten as the platter reaches the song.
            let half = dock.tab.height * pose.tall / 2.0;
            let near = 1.0 - ((pose.left - dock.mini.x).abs() / dock.tab.width).min(1.0);
            let corner = half + (dock.song_corner() - half) * near;
            let platter = container(Space::new())
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| container::Style {
                    border: Border::default()
                        .rounded(iced::border::Radius::new(theme::PILL).left(corner)),
                    ..fill(theme::platter().scale_alpha(left), theme::PILL)
                });
            at(shape(0.0, dock.tab.height), platter)
        });
        let lens = (lift > 0.0).then(|| {
            let scale = dock.bar.height / BAR;
            let taller = (LENS.height * scale - dock.tab.height) * lift;
            let rect = shape(LENS.width * scale * lift, dock.tab.height + taller);
            at(rect, glass::lens(LENS_GLASS, rect.height / 2.0, lift))
        });
        [platter, lens]
    }

    /// How tall `panel`'s contents would like to be.
    fn tall(&self, panel: Panel) -> f32 {
        match panel {
            Panel::Board => self.board_fit().tall,
            Panel::Recent => recent_tall(self.played_today().len()),
            Panel::Song if self.panel_bleeds() => 500.0,
            Panel::Song => 400.0,
            Panel::Search => self.dock().room(panel).height,
        }
    }

    pub(crate) fn contents_rect(&self, panel: Panel) -> Rectangle {
        self.dock().contents(panel, self.tall(panel))
    }

    /// The song's panel when it's open.
    pub(crate) fn song_panel(&self) -> Rectangle {
        self.dock().panel(Panel::Song, self.tall(Panel::Song))
    }

    /// Where the panel is now, and its corners: between the dock's bar and
    /// its own place while it grows.
    pub(crate) fn panel_shape(&self) -> (Rectangle, f32) {
        let dock = self.dock();
        let to = match self.panels.open {
            Some(panel) => (dock.panel(panel, self.tall(panel)), PANEL_RADIUS),
            None => (dock.bar, dock.radius()),
        };
        // Dev aid: WOOF_RISE=0.4 holds a panel that far grown.
        let held = std::env::var("WOOF_RISE")
            .ok()
            .filter(|_| self.panels.open.is_some())
            .and_then(|v| v.parse().ok());
        let t = match (held, self.panels.moved) {
            (Some(held), _) => held,
            (None, Some(at)) if at.elapsed() < GROW => glide::since(at, GROW),
            _ => return to,
        };
        let (from, radius) = self.panels.start;
        (frame::between(from, to.0, t), radius + (to.1 - radius) * t)
    }

    /// How far the panel has turned from the dock's glass into its own fill.
    pub(crate) fn panel_rise(&self) -> f32 {
        self.panels.rise.value()
    }

    /// Opens `to` (closing whatever is open), or closes the panel.
    pub(crate) fn show_panel(&mut self, to: Option<Panel>) -> Task<Message> {
        let was = self.panels.open;
        if was == to {
            return Task::none();
        }
        let now = self.panel_shape();
        self.panels.go(to, now);
        let closed = match to {
            Some(_) => self.show_popover(None),
            None => Task::none(),
        };
        if was == Some(Panel::Board) {
            self.board.stop_editing();
        }
        let opened = match to {
            Some(Panel::Song) => self.follow_comments(),
            Some(Panel::Search) => iced::widget::operation::focus(search::INPUT),
            Some(Panel::Board) => self.load_explore(),
            Some(Panel::Recent) => self.feeds.read_local(&self.services),
            None => Task::none(),
        };
        Task::batch([closed, opened])
    }

    /// Reads the history: this app's plays, and the account's on YouTube Music.
    pub(crate) fn enter_history(&mut self) -> Task<Message> {
        let signed_in = matches!(self.session, crate::Session::SignedIn(_));
        let history = self.feeds.enter_history(&self.services, signed_in);
        Task::batch([history, self.sync_plays()])
    }

    /// The shade over the page and the open panel with its contents. The
    /// song's is drawn by `player`, which can grow on to the whole window.
    pub(crate) fn panel_layers(&self) -> Vec<Element<'_, Message>> {
        if !self.panels.visible() {
            return Vec::new();
        }
        let mut layers = self.shade_layers();
        let (rect, radius) = self.panel_shape();
        let (panel, slide, veil) = self.panels.contents();
        let place = self.contents_rect(panel);
        let contents = match panel {
            Panel::Board => self.board_view(place),
            Panel::Search => self.search_view(place),
            Panel::Recent => self.recent_popup(place),
            Panel::Song => return self.player_layers(layers, veil, slide),
        };
        layers.push(at(
            rect,
            opaque(glass::frosted(
                PANEL_GLASS,
                radius,
                self.panel_tint(),
                self.panel_blur(),
            )),
        ));
        let moved = Rectangle {
            x: place.x + slide,
            ..place
        };
        // The contents stay above the dock, inside the panel's corners.
        let inside = frame::inside_corners(rect, radius);
        let shown = Rectangle {
            height: (place.y + place.height - inside.y).max(0.0),
            ..inside
        };
        layers.push(frame(shown, moved, contents));
        if veil > 0.0 && self.panels.shown == Panel::Song {
            // About to turn into the player: so does its surface.
            layers.push(at(rect, self.player_paint(radius, veil)));
        } else if veil > 0.0 {
            let solid = panel_fill();
            layers.push(at(
                Rectangle {
                    y: place.y.max(shown.y),
                    height: place.height.min(shown.height),
                    ..shown
                },
                blank().style(move |_| fill(Color { a: veil, ..solid }, 0.0)),
            ));
        }
        layers
    }

    /// The shade over the page under an open panel (white in the light
    /// theme), and while a panel is
    /// open, the press on it that closes the panel.
    fn shade_layers(&self) -> Vec<Element<'_, Message>> {
        let shade = self.panels.shade.value();
        let from = |y: f32, height: f32| {
            Rectangle::new(Point::new(0.0, y), Size::new(self.window.width, height))
        };
        let rest = |y: f32| from(y, (self.window.height - y).max(0.0));
        // White on the light theme's page, where black would turn it grey.
        let veil = if theme::light() {
            Color::WHITE
        } else {
            Color::BLACK
        };
        let dark = Color { a: shade, ..veil };
        // It comes in softly under the top bar.
        let edge = Linear::new(Radians(std::f32::consts::PI))
            .add_stop(0.0, Color::TRANSPARENT)
            .add_stop(1.0, dark);
        let mut layers = vec![
            at(
                from(title_bar::HEIGHT - SHADE_EDGE, 2.0 * SHADE_EDGE),
                blank().style(move |_| container::Style {
                    background: Some(Background::Gradient(Gradient::Linear(edge))),
                    ..container::Style::default()
                }),
            ),
            at(
                rest(title_bar::HEIGHT + SHADE_EDGE),
                blank().style(move |_| fill(dark, 0.0)),
            ),
        ];
        if self.panels.open.is_some() {
            // The top bar stays in reach.
            layers.push(at(
                rest(title_bar::HEIGHT),
                opaque(mouse_area(blank()).on_press(Message::ShowPanel(None))),
            ));
        }
        layers
    }

    /// The panel's blur, from the dock bar's toward a frost as it rises.
    fn panel_blur(&self) -> f32 {
        BAR_BLUR + (BLUR - BAR_BLUR) * self.panels.rise.value()
    }

    /// The panel's glass tint, from the dock bar's toward a solid fill as it rises.
    fn panel_tint(&self) -> Color {
        let rise = self.panels.rise.value();
        let (dock, solid) = (bar_tint(), panel_fill());
        let mix = |a: f32, b: f32| a + (b - a) * rise;
        Color {
            r: mix(dock.r, solid.r),
            g: mix(dock.g, solid.g),
            b: mix(dock.b, solid.b),
            a: mix(dock.a, solid.a),
        }
    }

    /// Whether the dock lies on the player's colours.
    fn dock_on_player(&self) -> bool {
        self.view.grown() > 0.0
            || self.panels.visible()
                && self.panels.rise.value() > 0.5
                && self.panels.contents().0 == Panel::Song
                && self.player.song().is_some()
    }

    /// The dock, `down` px lower than its place while the player fills the
    /// window.
    pub(crate) fn dock_view(&self, down: f32) -> Element<'_, Message> {
        let dock = self.dock();
        // The player is dark in the light theme too, and so is what's on it.
        let on_player = self.dock_on_player();
        let [platter, lens] = self.platter_layers(&dock, down);
        // In the light theme the bar's glass is white, and so are the panels
        // rising from it: black icons. The bar turns dark by itself on the
        // song panel; the round buttons beside it stay on the light page.
        // Only the full-window player is under all of the dock.
        if theme::light() && self.view.grown() <= 0.0 {
            self.dock_layers(&dock, down, on_player, platter, lens)
        } else {
            theme::dark(|| self.dock_layers(&dock, down, on_player, platter, lens))
        }
    }

    /// A press on glass lights it, as on iOS 26: the light spreads from the
    /// press to the glass's borders while held, and fades once let go. A
    /// piece of the dock also springs bigger, and a round button leans after
    /// the pointer.
    pub(crate) fn dock_press(&mut self, at: Option<Point>) {
        let touch = &mut self.touch;
        match at {
            Some(at) if touch.held => touch.at = at,
            Some(at) => {
                *touch = Touch {
                    anchor: at,
                    at,
                    held: true,
                    since: Some(Instant::now()),
                    lets_go: None,
                    on: glass::hit(at),
                    spread: Glide::at(0.0),
                    ..*touch
                };
                touch.glow.go(1.0, Duration::from_millis(150));
                touch.spread.go(1.0, Touch::SPREAD);
                touch.bounce.go(1.0);
            }
            None => {
                touch.held = false;
                // The light stops with the press; it keeps spreading as it fades.
                touch.glow.go(0.0, Duration::from_millis(300));
                let shown = touch
                    .since
                    .map_or(Instant::now(), |at| at + Touch::SHORTEST);
                touch.lets_go = Some(shown.max(Instant::now()));
                touch.tick(Instant::now());
            }
        }
    }

    /// How long ago each tab was chosen, seconds, while its icon moves.
    pub(crate) fn tab_moves(&self) -> [Option<f32>; TABS.len()] {
        let mut moves = [None; TABS.len()];
        if let Some((index, at)) = self.tab_pop
            && let Some(moving) = moves.get_mut(index)
        {
            let t = glide::frame().saturating_duration_since(at).as_secs_f32();
            *moving = (t < tab_glyphs::LONGEST).then_some(t);
        }
        moves
    }

    pub(crate) fn tab_popping(&self) -> bool {
        self.tab_pop
            .is_some_and(|(_, at)| at.elapsed().as_secs_f32() < tab_glyphs::LONGEST)
    }

    /// The press in this frame: where it began, where the pointer is, its
    /// glow and its bounce. Dev aid: WOOF_GLOW=x,y holds a full press there,
    /// and WOOF_GLOW=x,y,dx,dy one dragged by dx, dy.
    fn press_now(&self) -> (Point, Point, f32, f32) {
        let held: Option<Vec<f32>> = std::env::var("WOOF_GLOW")
            .ok()
            .and_then(|v| v.split(',').map(|n| n.parse().ok()).collect());
        if let Some([x, y, rest @ ..]) = held.as_deref() {
            let anchor = Point::new(*x, *y);
            let drag = match rest {
                [dx, dy] => Vector::new(*dx, *dy),
                _ => Vector::ZERO,
            };
            return (anchor, anchor + drag, 1.0, 1.0);
        }
        let touch = &self.touch;
        (
            touch.anchor,
            touch.at,
            touch.glow.value(),
            touch.bounce.value(),
        )
    }

    /// The press's light on the glass in this frame.
    pub(crate) fn glow(&self) -> glass::Glow {
        let (anchor, at, strength, _) = self.press_now();
        if std::env::var_os("WOOF_GLOW").is_some() {
            return glass::Glow {
                at,
                strength,
                spread: 1.0,
                on: glass::hit(anchor),
            };
        }
        glass::Glow {
            at,
            strength,
            spread: self.touch.spread.value(),
            on: self.touch.on,
        }
    }

    /// `rect`, a piece of the dock's glass in the window, as the press
    /// springs it: bigger from the point pressed outward, which stays under
    /// the pointer, and leaning after a drag when it's a round button. With
    /// how much its icon blurs, in px.
    pub(crate) fn bounced(&self, rect: Rectangle) -> (Rectangle, f32) {
        // Measured off WWDC25 session 219 on a round button: about ×1.12
        // held, ×1.16 at the spring's peak; it follows the finger up to 20%
        // of its width. The bar grows by as many points as a button its
        // height, and doesn't lean: a drag along it moves between tabs.
        const GROW: f32 = 0.12;
        const REACH: f32 = 0.2;
        const STRETCH: f32 = 0.3;
        const BLUR: f32 = 3.0;
        let (anchor, at, glow, bounce) = self.press_now();
        if !rect.contains(anchor) {
            return (rect, 0.0);
        }
        let side = rect.width.min(rect.height);
        let round = rect.width - rect.height < 1.0;
        let reach = REACH * side;
        let lean = |d: f32| reach * (d * 0.5 / reach).tanh() * bounce;
        let lean = if round {
            Vector::new(lean(at.x - anchor.x), lean(at.y - anchor.y))
        } else {
            Vector::ZERO
        };
        let grow = GROW * side * bounce;
        let scale =
            |length: f32, lean: f32| (1.0 + grow / length) * (1.0 + STRETCH * lean.abs() / side);
        let (sx, sy) = (scale(rect.width, lean.x), scale(rect.height, lean.y));
        let bounced = Rectangle {
            x: anchor.x + (rect.x - anchor.x) * sx + lean.x,
            y: anchor.y + (rect.y - anchor.y) * sy + lean.y,
            width: rect.width * sx,
            height: rect.height * sy,
        };
        (bounced, BLUR * glow)
    }

    /// A piece of the dock's glass, springing with its press: `place` in the
    /// window, `rect` in the dock.
    fn glass_back(
        &self,
        id: u64,
        place: Rectangle,
        rect: Rectangle,
        radius: f32,
    ) -> Element<'_, Message> {
        let (bounced, _) = self.bounced(place);
        let radius = radius * (bounced.width / place.width).max(bounced.height / place.height);
        // Clicks on the glass stop there, not on the page under it.
        at(bounced, opaque(self.dock_back(id, rect, radius)))
    }

    fn dock_layers<'a>(
        &'a self,
        dock: &Layout,
        down: f32,
        on_player: bool,
        platter: Option<Element<'a, Message>>,
        lens: Option<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        let lower = |rect: Rectangle| Rectangle {
            y: rect.y + down,
            ..rect
        };
        let open = self.panels.open;
        let radius = dock.radius();
        let round = |rect: Rectangle, glyph, size: f32, label: &str, message| {
            let (place, blur) = self.bounced(lower(rect));
            let size = size * place.width / rect.width;
            let face = button(container(soft_icon(glyph, size, blur)).center(Length::Fill))
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(0)
                .on_press(message)
                .style(|_, status| round_style(status));
            at(
                place,
                opaque(crate::downloads::downloads::hint(face, label.to_owned())),
            )
        };
        let (glyph, size, label, message) = search_round(open);
        let toggle = |panel| Message::ShowPanel((open != Some(panel)).then_some(panel));
        let bar = || {
            stack![
                self.glass_back(BAR_GLASS, lower(dock.bar), dock.bar, radius),
                platter,
                self.dock_left(dock, down, on_player),
                at(lower(dock.mini), self.mini(dock)),
                self.dock_progress(dock, down),
            ]
            .into()
        };
        stack![
            self.glass_back(BOARD_GLASS, lower(dock.board), dock.board, radius),
            self.glass_back(SEARCH_GLASS, lower(dock.search), dock.search, radius),
            theme::dark_if(on_player, bar),
            round(
                dock.board,
                crate::shell::icons::BOARD,
                26.0,
                "Board",
                toggle(Panel::Board),
            ),
            round(dock.search, glyph, size, label, message),
            lens,
        ]
        .into()
    }

    /// A dock part's glass, or a plain tint where the open panel covers it.
    fn dock_back(&self, id: u64, rect: Rectangle, radius: f32) -> Element<'_, Message> {
        let rise = self.panels.rise.value();
        let (panel, _) = self.panel_shape();
        if self.panels.visible() && rect.is_within(&panel) {
            // Glass on the panel's own fill would be glass on glass.
            container(Space::new())
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| {
                    let mut tint = theme::hover();
                    tint.a *= rise;
                    fill(tint, radius)
                })
                .into()
        } else {
            bar_surface(id, radius)
        }
    }

    /// The tabs and recently played, or the search field growing over them
    /// from the left while the current tab slides beside it.
    fn dock_left(&self, dock: &Layout, down: f32, on_player: bool) -> Element<'_, Message> {
        let field = self.panels.field.value();
        let top = dock.bar.y + PAD + down;
        let left = dock.bar.x + PAD;
        let mut layers = stack![];
        // As on iOS, the part of a tab under the lens is the one tinted.
        let lens = self
            .platter_pose(dock)
            .filter(|pose| pose.lift > 0.0 && field <= 0.0);
        // Every layer is always there, empty when unused: one appearing in
        // front would shift the tabs' place in the stack, and iced would
        // forget the press on a tab partway through a click.
        let width = dock.tab_x(TABS.len());
        let place = Rectangle::new(Point::new(left, top), Size::new(width, dock.tab.height));
        for part in 0..3 {
            layers =
                layers.push(crate::frame::kept(lens.map(|pose| {
                    lens_tint(dock, pose, place, part, on_player, self.tab_moves())
                })));
        }
        let tabs =
            (field < 1.0).then(|| self.dock_tabs(dock, top, field, lens.is_some(), on_player));
        layers = layers.push(crate::frame::kept(tabs));
        // Drawn from the click on, even while still 0 px wide: the focus
        // `show_panel` asks for only lands on a field that exists.
        if field > 0.0 || self.panels.open == Some(Panel::Search) {
            for layer in self.dock_field(dock, down, field, on_player) {
                layers = layers.push(layer);
            }
        }
        layers.into()
    }

    /// The tabs and the shelf, cut where the growing search field reaches.
    fn dock_tabs(
        &self,
        dock: &Layout,
        top: f32,
        field: f32,
        lensed: bool,
        on_player: bool,
    ) -> Element<'_, Message> {
        let left = dock.bar.x + PAD;
        let end = dock.mini.x;
        let here = self.tab_at();
        // What the growing field hasn't reached yet.
        let edge = left + (end - left) * field;
        let area = Rectangle::new(
            Point::new(left, top),
            Size::new(end - left, dock.bar.height - 2.0 * PAD),
        );
        let mut tabs = row![].spacing(TAB_GAP);
        let moves = self.tab_moves();
        for (index, (route, label, glyph)) in TABS.into_iter().enumerate() {
            // The selected tab is drawn by itself while it moves.
            let gone = field > 0.0 && here.is_some_and(|at| at.round() as usize == index);
            let selected = self.stack[0].route == route;
            tabs = tabs.push(if gone {
                Space::new().width(dock.tab.width).into()
            } else {
                let face = if lensed {
                    Space::new().into()
                } else {
                    tab_face(
                        dock,
                        glyph,
                        label,
                        tab_tint(selected, on_player),
                        moves[index],
                    )
                };
                // Under the lens, a hover would be a second platter.
                let hover = !selected && !lensed;
                tab(dock, face, label, hover, Message::Tab(route))
            });
        }
        frame(
            Rectangle {
                x: edge,
                width: (end - edge).max(0.0),
                ..area
            },
            area,
            stack![
                Space::new().width(Length::Fill).height(Length::Fill),
                tabs,
                container(self.shelf(dock)).padding(Padding::ZERO.left(dock.recent.x - left)),
            ],
        )
    }

    /// The search field growing from the left, and the current tab sliding
    /// beside it, which closes Search.
    fn dock_field(
        &self,
        dock: &Layout,
        down: f32,
        field: f32,
        on_player: bool,
    ) -> [Element<'_, Message>; 2] {
        let top = dock.bar.y + PAD + down;
        let left = dock.bar.x + PAD;
        let end = dock.mini.x;
        // The field and the tab beside it.
        let inset = if dock.small { 46.0 } else { 56.0 };
        let field_rect = Rectangle::new(
            Point::new(
                left + dock.tab.width + 8.0,
                dock.bar.y + down + (dock.bar.height - inset) / 2.0,
            ),
            Size::new((end - left - dock.tab.width - 26.0).max(0.0), inset),
        );
        let shown = Rectangle {
            width: field_rect.width * field,
            ..field_rect
        };
        let index = self.tab_at().map_or(0, |at| at.round() as usize);
        let (_, label, glyph) = &TABS[index];
        let x = left + dock.tab_x(index) * (1.0 - field);
        [
            frame(shown, field_rect, self.search_field(field_rect.height)),
            at(
                Rectangle::new(Point::new(x, top), dock.tab),
                tab(
                    dock,
                    tab_face(
                        dock,
                        glyph,
                        label,
                        tab_tint(true, on_player),
                        self.tab_moves()[index],
                    ),
                    label,
                    false,
                    Message::ShowPanel(None),
                ),
            ),
        ]
    }

    /// The search field in the dock, with the incognito switch at its end.
    fn search_field(&self, height: f32) -> Element<'_, Message> {
        let field = text_input("Search songs, artists, albums", &self.search.query)
            .id(search::INPUT)
            .on_input(Message::SearchFor)
            .on_submit(Message::Search(search::Msg::Submit))
            .size(17)
            .padding(Padding {
                top: (height - 22.0) / 2.0,
                bottom: (height - 22.0) / 2.0,
                left: 48.0,
                right: height + 4.0,
            })
            .style(move |theme, status| {
                let mut style = ui::field_style(theme, status);
                style.border = style.border.rounded(height / 2.0);
                style
            });
        let glyph = ui::icon(search::icons::SEARCH, 20.0).style(|_, _| svg::Style {
            color: Some(theme::secondary()),
        });
        let incognito = search::incognito_button(self.settings.prefs.is_incognito, height - 8.0);
        stack![
            field,
            container(glyph)
                .padding(Padding::ZERO.left(18.0))
                .center_y(Length::Fill),
            container(incognito)
                .padding(Padding::ZERO.right(4.0))
                .align_right(Length::Fill)
                .center_y(Length::Fill),
        ]
        .into()
    }

    /// The clock, then the songs played last, the newest beside the player.
    fn shelf<'a>(&'a self, dock: &Layout) -> Element<'a, Message> {
        let Layout {
            cover,
            aside,
            recent,
            ..
        } = *dock;
        let clock = button(container(ui::icon(search::icons::HISTORY, 24.0)).center(cover))
            .padding(0)
            .on_press(Message::ShowPanel(
                (self.panels.open != Some(Panel::Recent)).then_some(Panel::Recent),
            ))
            .style(|_, status| round_style(status));
        let covers = self.shelf_covers(dock);
        let line = || {
            container(Space::new().width(1).height(Length::Fill))
                .style(|_| fill(theme::pressed(), 0.0))
        };
        // Inside the lines, which are 1 px wide.
        let pad = dock.clock() - 1.0;
        container(
            row![
                line(),
                container(
                    row![clock, covers]
                        .spacing(aside)
                        .align_y(Alignment::Center)
                )
                .padding([0.0, pad])
                .center_y(Length::Fill)
                .width(Length::Fill),
                line(),
            ]
            .align_y(Alignment::Center),
        )
        .padding([(recent.height - cover) / 2.0, 0.0])
        .width(recent.width)
        .height(recent.height)
        .into()
    }

    /// The shelf's covers, sliding left as a new one arrives, or a note
    /// while nothing has played.
    fn shelf_covers<'a>(&'a self, dock: &Layout) -> Element<'a, Message> {
        let Layout {
            cover,
            cover_gap: gap,
            ..
        } = *dock;
        let songs = self.heard();
        if songs.is_empty() {
            return container(
                text("Nothing played yet")
                    .size(13)
                    .color(theme::secondary()),
            )
            .center_y(cover)
            .into();
        }
        // One more than fits: it leaves on the left as a new one arrives.
        let shown = songs.len().min(dock.covers + 1);
        let step = cover + gap;
        let width = dock.covers as f32 * step - gap;
        let start = width + gap - shown as f32 * step;
        let shift = self
            .heard_moved
            .map_or(0.0, |at| 1.0 - glide::since(at, SHIFT));
        let list = Arc::new(
            songs[..shown]
                .iter()
                .map(|song| (*song).clone())
                .collect::<Vec<SongItem>>(),
        );
        let mut layers = stack![Space::new().width(width).height(cover)];
        for (index, song) in songs[..shown].iter().enumerate() {
            let x = start + (shown - 1 - index) as f32 * step + shift * step;
            if x > -cover && (index < dock.covers || shift > 0.0) {
                layers = layers.push(frame(
                    Rectangle::new(Point::ORIGIN, Size::new(width, cover)),
                    Rectangle::new(Point::new(x, 0.0), Size::new(cover, cover)),
                    shelf_cover(
                        &self.covers,
                        song,
                        cover,
                        Message::PlayQueue(list.clone(), index),
                    ),
                ));
            }
        }
        container(layers).width(width).height(cover).into()
    }

    /// The song playing, with its controls. A click opens its panel, where
    /// what's left of the queue takes its place here.
    fn mini<'a>(&'a self, dock: &Layout) -> Element<'a, Message> {
        let player = &self.player;
        let open = self.panels.open == Some(Panel::Song);
        let has_song = player.song().is_some();
        let wide = |glyph: f32| glyph + 2.0 * crate::TRANSPORT_PAD;
        let play = wide(MINI_PLAY);
        let skip = wide(crate::skip_glyph::width(MINI_SKIP));
        let buttons = match (has_song, open, dock.small) {
            (false, ..) => 0.0,
            (_, true, _) => play,
            (_, _, true) => play + skip,
            _ => skip + play + skip,
        };
        let room = dock.mini.width - MINI_COVER - buttons - 4.0 * MINI_INSET;
        if open && has_song {
            let left =
                &player.queue.songs[(player.queue.index + 1).min(player.queue.songs.len())..];
            let face = row![
                container(ui::icon(icons::QUEUE, 24.0)).center(MINI_COVER),
                mini_lines(songs_left(left.len()), minutes_left(left), room),
            ]
            .spacing(MINI_INSET)
            .align_y(Alignment::Center);
            let close = crate::downloads::downloads::hint(
                crate::transport_button(
                    crate::shell::icons::DOWN,
                    MINI_PLAY,
                    Some(Message::ShowPanel(None)),
                ),
                "Close the player".to_owned(),
            );
            return mini_whole(dock, has_song, face.into(), close, None);
        }
        let (art, title, detail) = self.mini_face();
        let face = row![art, mini_lines(title, detail, room)]
            .spacing(MINI_INSET)
            .align_y(Alignment::Center);
        let controls = self.mini_controls(dock, has_song);
        let mini = mini_whole(dock, has_song, face.into(), controls, Some(Panel::Song));
        match player.song() {
            Some(song) => crate::song_menu::on_right_click(mini, song, None),
            None => mini,
        }
    }

    /// The mini player's cover, title and second line, or what stands in
    /// for them without a song.
    fn mini_face(&self) -> (Element<'_, Message>, String, String) {
        let player = &self.player;
        match player.song() {
            Some(song) => (
                ui::cover(
                    &self.covers,
                    song.thumbnail_url.as_deref(),
                    MINI_COVER,
                    MINI_COVER_RADIUS,
                ),
                song.title.clone(),
                match (&player.error, player.starting) {
                    (Some(error), _) => error.clone(),
                    (None, true) => "Loading…".to_owned(),
                    (None, false) => ui::artists(&song.artists),
                },
            ),
            None => (
                container(
                    ui::icon(crate::song_menu::icons::NOTE, 22.0).style(|_, _| svg::Style {
                        color: Some(theme::secondary()),
                    }),
                )
                .center(MINI_COVER)
                .style(|_| fill(theme::hover(), 12.0))
                .into(),
                "The Den Is Quiet".to_owned(),
                "Pick a song to play".to_owned(),
            ),
        }
    }

    /// The mini player's Previous, Play and Next. Without a song there's
    /// nothing to control, and its words need the room.
    fn mini_controls(&self, dock: &Layout, has_song: bool) -> Element<'_, Message> {
        let player = &self.player;
        let playing = player.state == trop::player::player_controller::State::Playing;
        let mut controls = row![].align_y(Alignment::Center);
        if has_song && !dock.small {
            controls = controls.push(crate::transport_content(
                self.skip.glyph(true, MINI_SKIP, true),
                Some(Message::Previous),
            ));
        }
        if has_song {
            let glyph = if playing { icons::PAUSE } else { icons::PLAY };
            controls = controls
                .push(crate::transport_button(
                    glyph,
                    MINI_PLAY,
                    Some(Message::TogglePlay),
                ))
                .push(crate::transport_content(
                    self.skip.glyph(false, MINI_SKIP, player.has_next()),
                    player.has_next().then_some(Message::Next),
                ));
        }
        controls.into()
    }

    /// How far the song is, along the bar's bottom edge under it and round
    /// the corner to the middle of the bar's end. The player shows its own.
    fn dock_progress(&self, dock: &Layout, down: f32) -> Element<'_, Message> {
        const THICK: f32 = 3.0;
        let player = &self.player;
        if player.song().is_none() || self.panels.open == Some(Panel::Song) {
            return Space::new().into();
        }
        let done = if player.duration > 0.0 {
            (player.seeking.unwrap_or(player.position) / player.duration).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let place = Rectangle::new(
            Point::new(dock.mini.x, dock.bar.y + dock.radius() + down),
            Size::new(dock.bar.x + dock.bar.width - dock.mini.x, dock.radius()),
        );
        at(
            place,
            svg(svg::Handle::from_memory(progress_line(
                place.size(),
                THICK,
                done,
                theme::text(),
            )))
            .width(Length::Fill)
            .height(Length::Fill),
        )
    }

    /// The songs played last, newest first, each once and without the one
    /// playing. Only this app's own plays: YouTube's carry no time.
    pub(crate) fn heard(&self) -> Vec<&SongItem> {
        let playing = self.player.song().map(|song| song.video_id.as_str());
        last_heard(
            self.feeds
                .history
                .days
                .iter()
                .flat_map(|day| &day.rows)
                .filter(|row| row.event.is_some())
                .map(|row| &row.song),
            playing,
            COVERS.1 + 1,
        )
    }

    /// Slides the shelf along when a song has joined it.
    pub(crate) fn watch_heard(&mut self) {
        let front = self.heard().first().map(|song| song.video_id.clone());
        if front != self.heard_first {
            // The first read fills the shelf: nothing moves then.
            if self.heard_first.is_some() && front.is_some() {
                self.heard_moved = Some(Instant::now());
            }
            self.heard_first = front;
        }
    }

    pub(crate) fn heard_moving(&self) -> bool {
        self.heard_moved.is_some_and(|at| at.elapsed() < SHIFT)
    }

    /// Swift `HistoryScreenView`: the plays of each day, what they're
    /// searched with, and what's done to the ones picked. This app's own
    /// plays have a button under the pointer that removes them; YouTube
    /// Music's only play.
    /// The dock's clock: the last songs played, and the way to all of them.
    fn recent_popup(&self, place: Rectangle) -> Element<'_, Message> {
        let all = ui::pill_button("See all", Message::Navigate(Route::History));
        let head = row![
            text("Recently played")
                .size(17)
                .font(theme::weight(Weight::Bold)),
            Space::new().width(Length::Fill),
            all,
        ]
        .align_y(Alignment::Center)
        .height(RECENT_HEAD);
        let today = self.played_today();
        if today.is_empty() {
            return column![head, tiles::note("Songs you play show up here.")]
                .padding([0.0, RECENT_SIDE])
                .into();
        }
        let songs: Arc<Vec<SongItem>> =
            Arc::new(today.iter().map(|(song, _)| (*song).clone()).collect());
        let rows = today.iter().enumerate().map(|(index, (_, at))| {
            let width = place.width - 2.0 * RECENT_SIDE;
            ui::song_line(
                &self.covers,
                &songs,
                index,
                false,
                played_at(*at, false),
                width,
                false,
            )
        });
        let list = iced::widget::scrollable(column(rows)).direction(
            iced::widget::scrollable::Direction::Vertical(
                iced::widget::scrollable::Scrollbar::hidden(),
            ),
        );
        column![head, list].padding([0.0, RECENT_SIDE]).into()
    }

    /// Every play of today, newest first; repeats stay, as in History.
    /// Before the first play of the day, the last songs heard.
    fn played_today(&self) -> Vec<(&SongItem, std::time::SystemTime)> {
        let days = &self.feeds.history.days;
        let today: Vec<_> = (days.iter().filter(|day| day.title == "Today"))
            .flat_map(|day| &day.rows)
            .filter_map(|row| Some((&row.song, row.event.as_ref()?.timestamp)))
            .collect();
        if !today.is_empty() {
            return today;
        }
        let when = |id: &str| {
            (days.iter().flat_map(|day| &day.rows))
                .find(|row| row.song.video_id == id)
                .and_then(|row| Some(row.event.as_ref()?.timestamp))
        };
        (self.heard().into_iter().take(RECENT_ROWS))
            .filter_map(|song| Some((song, when(&song.video_id)?)))
            .collect()
    }

    /// Swift `HistoryScreenView`, laid out for a wide window: a side card with
    /// the week's numbers and the days, then the plays as a timeline, newest
    /// first. The search field stays on top while the plays scroll.
    pub(crate) fn history_page(&self) -> Element<'_, Message> {
        let feeds = &self.feeds;
        let selecting = self.collections.in_history();
        // ponytail: filtered and cloned on every redraw; cache it in `Feeds` if a long history stutters.
        let found = feeds.history.filtered(&feeds.query);
        // One queue for all of it, so a play goes on through the days before.
        let songs: Arc<Vec<SongItem>> = Arc::new(
            found
                .iter()
                .flat_map(|day| day.rows.iter().map(|row| row.song.clone()))
                .collect(),
        );
        let head = self.history_head(&songs, selecting);
        let bar = selecting.then(|| self.history_bulk_bar(&songs));

        let has_rail = self.page_width() >= HISTORY_RAIL_FROM;
        let width = if has_rail {
            self.page_width() - HISTORY_RAIL - HISTORY_RAIL_GAP
        } else {
            self.page_width()
        };
        let days = history_folds(&found, selecting);
        let rail = has_rail.then(|| self.history_rail(&found, &days, HISTORY_RAIL));
        let list = self.history_list(&found, &days, &songs, width, selecting);
        let pad = ui::content_padding();
        let list =
            iced::widget::scrollable(container(list).padding(Padding::ZERO.bottom(pad.bottom)))
                .id(ui::PAGE_SCROLL)
                .on_scroll(|viewport| Message::PageScrolled(viewport.absolute_offset().y))
                .direction(theme::scrollbar())
                .style(theme::page_scroll_style)
                .height(Length::Fill);
        let main = column![head].push(bar).push(list).spacing(16);
        container(row![].push(rail).push(main).spacing(HISTORY_RAIL_GAP))
            .padding(Padding { bottom: 0.0, ..pad })
            .into()
    }

    /// History's top row: the search field, and the button that starts picking.
    fn history_head(&self, songs: &[SongItem], selecting: bool) -> Element<'_, Message> {
        use crate::collections::{self, Msg};
        let field = text_input("Search your history", &self.feeds.query)
            .on_input(|query| Message::Feeds(crate::feeds::Msg::Query(query)))
            .size(14)
            .padding([9, 16])
            .width(HISTORY_FIELD)
            .style(|theme, status| {
                let mut style = ui::field_style(theme, status);
                style.border = style.border.rounded(theme::PILL);
                style
            });
        let select = (!songs.is_empty() || selecting).then(|| {
            collections::round_button(
                crate::song_menu::icons::CHECK_CIRCLE,
                Some(Message::Pages(Msg::Select(!selecting))),
                selecting,
            )
        });
        row![field, Space::new().width(Length::Fill)]
            .push(select)
            .spacing(10)
            .align_y(Alignment::Center)
            .into()
    }

    /// The bar of actions on the plays picked in History.
    fn history_bulk_bar(&self, songs: &[SongItem]) -> Element<'_, Message> {
        use crate::collections::{self, Caps, Ctx};
        let cx = Ctx {
            state: &self.collections,
            saved: None,
            account: matches!(self.session, crate::Session::SignedIn(_)),
            likes: self.likes(),
        };
        let caps = Caps {
            remove: false,
            delete: true,
        };
        collections::bulk_bar(cx, songs, caps)
    }

    /// History's plays day by day, or a note when there are none.
    fn history_list(
        &self,
        found: &[trop::library::history_view_model::HistoryDay],
        days: &[Vec<Fold<'_>>],
        songs: &Arc<Vec<SongItem>>,
        width: f32,
        selecting: bool,
    ) -> Element<'_, Message> {
        let feeds = &self.feeds;
        if found.is_empty() {
            let note = if feeds.history.is_loading {
                "Loading…"
            } else if feeds.query.trim().is_empty() {
                "Nothing here yet. Songs show up after you play them."
            } else {
                "No plays match. Check the spelling or try another search."
            };
            return tiles::note(note);
        }
        let mut list = column![].spacing(DAY_GAP);
        for (day, folds) in found.iter().zip(days) {
            let title = row![
                ui::section_title(day.title.clone()),
                text(plays(day.rows.len()))
                    .size(14)
                    .color(theme::secondary()),
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            let lines: Vec<Element<'_, Message>> = (folds.iter())
                .map(|fold| self.history_line(fold, songs, width, selecting))
                .collect();
            list = list.push(
                column![
                    container(title).height(DAY_HEAD).center_y(DAY_HEAD),
                    column(lines)
                ]
                .spacing(DAY_INNER),
            );
        }
        // YouTube Music's own history has no next page: only this app's
        // plays load more. A search reads all of them.
        if feeds.history.has_more_local {
            let more = ui::pill_button("Show older plays", Message::Feeds(crate::feeds::Msg::More));
            list = list.push(container(more).center_x(Length::Fill));
        }
        list.into()
    }

    /// One History line: the time, then the song, or its pick box while picking.
    fn history_line(
        &self,
        fold: &Fold<'_>,
        songs: &Arc<Vec<SongItem>>,
        width: f32,
        selecting: bool,
    ) -> Element<'_, Message> {
        let row = fold.rows[0];
        let when = row
            .event
            .as_ref()
            .map_or_else(String::new, |event| played_at(event.timestamp, false));
        let time = text(when)
            .size(13)
            .color(theme::secondary())
            .width(HISTORY_TIME);
        if selecting {
            let picked = self.collections.picked.contains(&fold.first);
            let pick = crate::collections::pick_row(&self.covers, &row.song, fold.first, picked);
            return container(row![time, pick].align_y(Alignment::Center))
                .height(ui::TRACK_ROW)
                .into();
        }
        let cells = self.history_cells(fold, songs, width, time.into());
        let ids: Vec<i64> = fold
            .rows
            .iter()
            .filter_map(|row| row.event.as_ref()?.id)
            .collect();
        if ids.is_empty() {
            return cells;
        }
        let remove = crate::downloads::downloads::hint(
            crate::transport_button(
                title_bar::icons::CLOSE,
                14.0,
                Some(Message::Feeds(crate::feeds::Msg::Delete(ids))),
            ),
            "Remove from history".to_owned(),
        );
        iced::widget::hover(
            cells,
            container(remove)
                .align_right(Length::Fill)
                .center_y(Length::Fill),
        )
    }

    /// A History line's cells: time, song, album, repeat badge and length.
    fn history_cells<'a>(
        &'a self,
        fold: &Fold<'_>,
        songs: &Arc<Vec<SongItem>>,
        width: f32,
        time: Element<'a, Message>,
    ) -> Element<'a, Message> {
        let song = &fold.rows[0].song;
        let playing = self.player.song().map(|song| song.video_id.as_str());
        let album = if width >= HISTORY_ALBUMS_FROM {
            width * 0.28
        } else {
            0.0
        };
        let name = width - HISTORY_TIME - album - HISTORY_BADGE - HISTORY_LENGTH - HISTORY_REMOVE;
        let line = ui::song_line(
            &self.covers,
            songs,
            fold.first,
            playing == Some(song.video_id.as_str()),
            String::new(),
            name,
            false,
        );
        let small =
            |words: String, width: f32| text(words).size(13).color(theme::secondary()).width(width);
        let times = fold.rows.len();
        let badge = (times > 1).then(|| {
            container(text(format!("×{times}")).size(12).color(theme::secondary()))
                .padding([2, 8])
                .style(|_| fill(theme::hover(), theme::PILL))
        });
        let length = if song.duration > 0 {
            ui::clock(song.duration as f64)
        } else {
            String::new()
        };
        let mut cells = row![time, line].align_y(Alignment::Center);
        if album > 0.0 {
            let name = ui::fit(
                song.album.as_deref().unwrap_or_default(),
                album - 16.0,
                13.0,
            );
            cells = cells.push(small(name, album));
        }
        let cells = cells
            .push(container(badge).width(HISTORY_BADGE))
            .push(small(length, HISTORY_LENGTH).align_x(Alignment::End))
            .push(Space::new().width(HISTORY_REMOVE));
        container(cells)
            .height(ui::TRACK_ROW)
            .center_y(ui::TRACK_ROW)
            .into()
    }

    /// The History side card: this week's plays, time and top artist, then
    /// the days on show, each with a bar for its plays. A day jumps there.
    fn history_rail<'a>(
        &self,
        found: &[trop::library::history_view_model::HistoryDay],
        days: &[Vec<Fold<'_>>],
        width: f32,
    ) -> Element<'a, Message> {
        let numbers = self.history_numbers(width);
        let most = found
            .iter()
            .map(|day| day.rows.len())
            .max()
            .unwrap_or(1)
            .max(1);
        let mut offset = 0.0;
        let rows: Vec<Element<'a, Message>> = found
            .iter()
            .zip(days)
            .map(|(day, folds)| {
                let at = offset;
                offset += DAY_HEAD + DAY_INNER + folds.len() as f32 * ui::TRACK_ROW + DAY_GAP;
                history_day_jump(&day.title, day.rows.len(), most, at)
            })
            .collect();
        let days = iced::widget::scrollable(column(rows).spacing(2)).direction(
            iced::widget::scrollable::Direction::Vertical(
                iced::widget::scrollable::Scrollbar::hidden(),
            ),
        );
        container(column![numbers, days].spacing(12))
            .padding(HISTORY_INSET)
            .width(width)
            .max_height({
                let pad = ui::content_padding();
                self.window.height - pad.top - pad.bottom
            })
            .style(|_| fill(theme::hover(), tiles::RADIUS))
            .into()
    }

    /// The side card's numbers: this week's plays, time and top artist.
    fn history_numbers<'a>(&self, width: f32) -> Element<'a, Message> {
        let week = week_numbers(&self.feeds.history.days, std::time::SystemTime::now());
        let number = |big: String, small: &'static str| -> Element<'a, Message> {
            container(
                column![
                    text(big).size(20).font(theme::weight(Weight::Bold)),
                    text(small).size(12).color(theme::secondary()),
                ]
                .spacing(2),
            )
            .padding([10, 12])
            .width(Length::Fill)
            .style(|_| fill(theme::hover(), 14.0))
            .into()
        };
        let mut numbers = column![
            row![
                number(week.plays.to_string(), "plays this week"),
                number(
                    ui::total_length(week.seconds).replace(" min", " m"),
                    "listened"
                ),
            ]
            .spacing(8)
        ]
        .spacing(8);
        if let Some(artist) = week.top_artist {
            let artist = ui::fit(&artist, width - 2.0 * HISTORY_INSET - 24.0, 16.0);
            numbers = numbers.push(number(artist, "most played artist"));
        }
        numbers.into()
    }
}

/// History's side card and columns.
const HISTORY_RAIL: f32 = 270.0;
const HISTORY_RAIL_GAP: f32 = 24.0;
const HISTORY_FIELD: f32 = 420.0;
const HISTORY_TIME: f32 = 52.0;
const HISTORY_BADGE: f32 = 40.0;
const HISTORY_LENGTH: f32 = 48.0;
const HISTORY_REMOVE: f32 = 30.0;
/// Below this list width, the album column goes.
const HISTORY_ALBUMS_FROM: f32 = 700.0;
/// Below this page width, the side card goes.
const HISTORY_RAIL_FROM: f32 = 760.0;
const HISTORY_INSET: f32 = 14.0;

/// A day on History's side card: its name, a bar for its `count` plays out
/// of the busiest day's `most`, and the count. It scrolls the page to `at`.
fn history_day_jump<'a>(title: &str, count: usize, most: usize, at: f32) -> Element<'a, Message> {
    let done = container(Space::new())
        .width(Length::FillPortion(count as u16))
        .height(4)
        .style(|_| fill(theme::accent(), 2.0));
    let mut meter = row![done];
    if count < most {
        meter = meter.push(Space::new().width(Length::FillPortion((most - count) as u16)));
    }
    let meter = container(meter)
        .width(Length::Fill)
        .style(|_| fill(theme::hover(), 2.0));
    let name = ui::fit(title, 100.0, 14.0);
    button(
        row![
            text(name).size(14).width(104),
            meter,
            text(count.to_string())
                .size(12)
                .color(theme::secondary())
                .width(24)
                .align_x(Alignment::End),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding([8, 10])
    .width(Length::Fill)
    .on_press(Message::ScrollPage(at))
    .style(|_, status| button::Style {
        background: (status == button::Status::Hovered)
            .then_some(Background::Color(theme::hover())),
        border: Border::default().rounded(12),
        text_color: theme::text(),
        ..button::Style::default()
    })
    .into()
}

/// History's layout, which the side card's jumps add up.
const DAY_HEAD: f32 = 36.0;
const DAY_INNER: f32 = 6.0;
const DAY_GAP: f32 = 24.0;

fn plays(count: usize) -> String {
    match count {
        1 => "1 play".to_owned(),
        n => format!("{n} plays"),
    }
}

/// A History line: one play, or a song played several times back to back.
/// `first` is its first play's place in the page's queue.
struct Fold<'a> {
    first: usize,
    rows: Vec<&'a HistoryRow>,
}

/// Each day's lines: back-to-back plays of a song fold into one, except
/// while picking, where each play is its own.
fn history_folds(
    found: &[trop::library::history_view_model::HistoryDay],
    selecting: bool,
) -> Vec<Vec<Fold<'_>>> {
    let mut index = 0;
    found
        .iter()
        .map(|day| {
            let folds = if selecting {
                day.rows.iter().map(|row| vec![row]).collect()
            } else {
                fold_repeats(&day.rows)
            };
            folds
                .into_iter()
                .map(|rows| {
                    let first = index;
                    index += rows.len();
                    Fold { first, rows }
                })
                .collect()
        })
        .collect()
}

/// `rows` with back-to-back plays of one song together.
fn fold_repeats(rows: &[HistoryRow]) -> Vec<Vec<&HistoryRow>> {
    let mut folds: Vec<Vec<&HistoryRow>> = Vec::new();
    for row in rows {
        match folds.last_mut() {
            Some(last) if last[0].song.video_id == row.song.video_id => last.push(row),
            _ => folds.push(vec![row]),
        }
    }
    folds
}

/// What the History side card tells about the last seven days.
#[derive(Debug, Default, PartialEq)]
struct Week {
    plays: usize,
    seconds: i64,
    top_artist: Option<String>,
}

/// This app's plays since a week before `now`. A play counts the time it
/// was heard, or the song's length when that wasn't kept.
// ponytail: only the plays loaded so far; read the event table if the side card must count a long week exactly.
fn week_numbers(
    days: &[trop::library::history_view_model::HistoryDay],
    now: std::time::SystemTime,
) -> Week {
    let since = now - Duration::from_secs(7 * 24 * 3600);
    let mut week = Week::default();
    let mut artists: HashMap<&str, usize> = HashMap::new();
    for row in days.iter().flat_map(|day| &day.rows) {
        let Some(event) = row.event.as_ref().filter(|event| event.timestamp >= since) else {
            continue;
        };
        week.plays += 1;
        week.seconds += if event.play_time > 0 {
            event.play_time / 1000
        } else {
            row.song.duration
        };
        if let Some(artist) = row.song.artists.first() {
            *artists.entry(&artist.name).or_default() += 1;
        }
    }
    week.top_artist = artists
        .into_iter()
        .max_by_key(|(name, count)| (*count, std::cmp::Reverse(*name)))
        .map(|(name, _)| name.to_owned());
    week
}

/// A line `thick` px wide along the bottom of `size`, then up round its right
/// corner, whose radius is `size`'s height. Its first `done` part is bright.
fn progress_line(size: Size, thick: f32, done: f32, color: Color) -> Vec<u8> {
    let half = thick / 2.0;
    let radius = size.height - half;
    let corner = size.width - size.height;
    let long = corner - half + radius * std::f32::consts::FRAC_PI_2;
    // Whole pixels, so the picture is drawn again only when it looks different.
    let bright = (long * done).round();
    let [r, g, b, _] = color.into_rgba8();
    let path = format!(
        r#"<path d="M{half} {bottom}H{corner}A{radius} {radius} 0 0 0 {right} {half}" fill="none" stroke="rgb({r},{g},{b})" stroke-width="{thick}" stroke-linecap="round""#,
        bottom = size.height - half,
        right = size.width - half,
    );
    let mut lines = format!(r#"{path} stroke-opacity=".28"/>"#);
    if bright > 0.0 {
        lines += &format!(r#"{path} stroke-opacity=".85" stroke-dasharray="{bright} {long}"/>"#);
    }
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {} {}">{lines}</svg>"#,
        size.width, size.height
    )
    .into_bytes()
}

/// The popup's heading, and how many songs it lists before the day's first play.
const RECENT_HEAD: f32 = 44.0;
const RECENT_ROWS: usize = 6;
/// Room beside the popup's contents, inside its rounded edge.
const RECENT_SIDE: f32 = 12.0;

/// How tall the popup is with `count` songs to list.
fn recent_tall(count: usize) -> f32 {
    // As tall as the window lets it; then its list scrolls.
    RECENT_HEAD + count.max(1) as f32 * ui::TRACK_ROW
}

/// When a song played: its time, or its date.
pub(crate) fn played_at(when: std::time::SystemTime, date: bool) -> String {
    jiff::Timestamp::try_from(when)
        .map(|when| {
            let when = when.to_zoned(jiff::tz::TimeZone::system());
            when.strftime(if date { "%b %-d" } else { "%H:%M" })
                .to_string()
        })
        .unwrap_or_default()
}

/// `songs` with each one once and `playing` left out, at most `most`.
fn last_heard<'a>(
    songs: impl Iterator<Item = &'a SongItem>,
    playing: Option<&str>,
    most: usize,
) -> Vec<&'a SongItem> {
    let mut seen = std::collections::HashSet::new();
    songs
        .filter(|song| Some(song.video_id.as_str()) != playing)
        .filter(|song| seen.insert(song.video_id.as_str()))
        .take(most)
        .collect()
}

fn songs_left(count: usize) -> String {
    match count {
        0 => "Last song".to_owned(),
        1 => "1 song left".to_owned(),
        n => format!("{n} songs left"),
    }
}

/// How long `songs` play; nothing when their lengths aren't known.
fn minutes_left(songs: &[SongItem]) -> String {
    let seconds: i64 = songs.iter().map(|song| song.duration.max(0)).sum();
    if seconds == 0 {
        return String::new();
    }
    let minutes = ((seconds as f64 / 60.0).round() as i64).max(1);
    match (minutes / 60, minutes % 60) {
        (0, 1) => "1 minute".to_owned(),
        (0, m) => format!("{m} minutes"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// What's left of a pressed menu once it's gone: its glass, fading as the
/// press's light finishes spreading over it.
pub(crate) fn left_behind<'a>(glow: glass::Glow) -> Option<Element<'a, Message>> {
    let id = glow.on?;
    let (rect, radius, fade) = glass::left_behind(glow)?;
    Some(at(rect, glass::fading(id, radius, bar_tint(), BLUR, fade)))
}

/// Menus' and popovers' glass: thick, in the bar's tint.
pub fn surface<'a>(id: u64, radius: f32) -> Element<'a, Message> {
    glass::menu(id, radius, bar_tint(), BLUR)
}

/// `glyph`, blurred by `blur` px: faint copies on two rings around it,
/// fainter on the outer one, so its edges fade out.
// ponytail: a 13-tap blur, as iced has no blur filter for an svg.
fn soft_icon<'a>(glyph: &'static [u8], size: f32, blur: f32) -> Element<'a, Message> {
    if blur < 0.1 {
        return ui::icon(glyph, size).into();
    }
    let copy = |dx: f32, dy: f32, alpha: f32| {
        // An svg's colour drops its alpha: the opacity fades it.
        let faint = ui::icon(glyph, size).opacity(alpha);
        container(faint).padding(Padding {
            top: blur + dy,
            bottom: blur - dy,
            left: blur + dx,
            right: blur - dx,
        })
    };
    let mut layers = stack![copy(0.0, 0.0, 0.3)];
    for (ring, alpha) in [(0.5, 0.2), (1.0, 0.12)] {
        for i in 0..6 {
            let turn = (i as f32 + ring) * std::f32::consts::FRAC_PI_3;
            let (sin, cos) = turn.sin_cos();
            layers = layers.push(copy(blur * ring * cos, blur * ring * sin, alpha));
        }
    }
    layers.into()
}

/// The dock bar's clear glass.
pub(crate) fn bar_surface<'a>(id: u64, radius: f32) -> Element<'a, Message> {
    // No shadow: its layer cuts it off at the bar's square bounds.
    glass::clear(id, radius, bar_tint(), BAR_BLUR)
}

/// A 50% grey veil, measured off Safari's bar on iOS 26 (dark mode), which
/// keeps half of the page's contrast.
const BAR_TINT: Color = Color::from_rgba(0.32, 0.32, 0.32, 0.5);

/// The bars' and menus' glass: `BAR_TINT`, or milky white in the light
/// theme, where what's on it is black. Glass sets how much it covers.
fn bar_tint() -> Color {
    if theme::light() {
        Color::from_rgba(0.97, 0.97, 0.97, BAR_TINT.a)
    } else {
        BAR_TINT
    }
}

/// The panel's fill, a little see-through.
pub fn panel_fill() -> Color {
    if theme::light() {
        Color::from_rgba8(0xF6, 0xF6, 0xF9, 0.95)
    } else {
        Color::from_rgba8(0x1C, 0x1C, 0x1E, 0.93)
    }
}

pub fn fill(color: Color, radius: f32) -> container::Style {
    container::Style {
        background: Some(Background::Color(color)),
        border: Border::default().rounded(radius),
        ..container::Style::default()
    }
}

fn round_style(status: button::Status) -> button::Style {
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: hovered.then(|| Background::Color(theme::hover())),
        border: Border::default().rounded(theme::PILL),
        text_color: theme::text(),
        ..button::Style::default()
    }
}

/// A layer that fills its place, to be styled.
fn blank<'a>() -> container::Container<'a, Message> {
    container(Space::new())
        .width(Length::Fill)
        .height(Length::Fill)
}

/// The dock's round Search button: its glyph, glyph size, label and press.
fn search_round(open: Option<Panel>) -> (&'static [u8], f32, &'static str, Message) {
    if open == Some(Panel::Search) {
        (
            crate::downloads::downloads::icons::CLOSE,
            20.0,
            "Close Search",
            Message::ShowPanel(None),
        )
    } else {
        (
            search::icons::SEARCH,
            26.0,
            "Search",
            Message::ShowPanel(Some(Panel::Search)),
        )
    }
}

/// One of the three runs of tab faces under the lens: before it (`part`
/// 0), under it, tinted (1), and after it (2).
fn lens_tint<'a>(
    dock: &Layout,
    pose: Pose,
    place: Rectangle,
    part: usize,
    on_player: bool,
    moves: [Option<f32>; TABS.len()],
) -> Element<'a, Message> {
    let left = place.x;
    let tabs_end = left + place.width;
    let (from, to, selected) = [
        (left, pose.left, false),
        (pose.left, pose.right, true),
        (pose.right, tabs_end, false),
    ][part];
    let from = from.clamp(left, tabs_end);
    let shown = Rectangle {
        x: from,
        width: (to.min(tabs_end) - from).max(0.0),
        ..place
    };
    let faces = TABS.iter().zip(moves).map(|((_, label, glyph), moving)| {
        tab_face(dock, glyph, label, tab_tint(selected, on_player), moving)
    });
    let faces = iced::widget::Row::with_children(faces).spacing(TAB_GAP);
    frame(shown, place, faces)
}

/// The mini player as one button, with its own buttons on top. A press on a
/// disabled one does nothing, rather than open the player.
fn mini_whole<'a>(
    dock: &Layout,
    has_song: bool,
    face: Element<'a, Message>,
    controls: Element<'a, Message>,
    panel: Option<Panel>,
) -> Element<'a, Message> {
    let corner = dock.song_corner();
    button(
        row![face, opaque(controls)]
            .spacing(MINI_INSET)
            .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .padding(Padding::from([
        (dock.mini.height - MINI_COVER) / 2.0,
        MINI_INSET,
    ]))
    .on_press_maybe(has_song.then_some(Message::ShowPanel(panel)))
    .style(move |_, status| button::Style {
        background: matches!(status, button::Status::Hovered | button::Status::Pressed)
            .then(|| Background::Color(theme::hover())),
        border: Border::default().rounded(iced::border::Radius::new(theme::PILL).left(corner)),
        text_color: theme::text(),
        ..button::Style::default()
    })
    .into()
}

/// The mini player's title and second line, cut to `width`.
fn mini_lines<'a>(title: String, detail: String, width: f32) -> Element<'a, Message> {
    column![
        text(ui::fit(&title, width, 14.0))
            .size(14)
            .font(theme::weight(Weight::Semibold))
            .wrapping(text::Wrapping::None),
        text(ui::fit(&detail, width, 12.0))
            .size(12)
            .color(theme::secondary())
            .wrapping(text::Wrapping::None),
    ]
    .spacing(2)
    .width(width)
    .into()
}

/// A tab's glyph and label: in the accent when selected, as iOS tints them.
/// It may not stand out from the song's colours.
fn tab_tint(selected: bool, on_player: bool) -> Color {
    if selected && !on_player {
        theme::accent_text()
    } else {
        theme::text()
    }
}

/// A tab's glyph over its label. The small dock's tooltip names it instead.
fn tab_face<'a>(
    dock: &Layout,
    glyph: &'static [u8],
    label: &'static str,
    tint: Color,
    moving: Option<f32>,
) -> Element<'a, Message> {
    let size = if dock.small { 26.0 } else { 30.0 };
    // While it moves, its parts reach past the glyph's box: it's drawn
    // bigger, in the same place, so the label doesn't move.
    let (handle, side) = match moving.and_then(|t| tab_glyphs::frame(glyph, t)) {
        Some(frame) => (svg::Handle::from_memory(frame), size * tab_glyphs::ROOM),
        None => (svg::Handle::from_memory(glyph), size),
    };
    let icon = svg::Svg::new(handle)
        .width(side)
        .height(side)
        .style(move |_, _| svg::Style { color: Some(tint) });
    let mut face = column![container(icon).center(size)]
        .spacing(3)
        .align_x(Alignment::Center);
    if !dock.small {
        face = face.push(
            text(label)
                .size(12)
                .line_height(1.2)
                .font(theme::weight(Weight::Semibold))
                .color(tint),
        );
    }
    container(face)
        .center_x(dock.tab.width)
        .center_y(dock.tab.height)
        .into()
}

fn tab<'a>(
    dock: &Layout,
    face: Element<'a, Message>,
    label: &'static str,
    hover: bool,
    message: Message,
) -> Element<'a, Message> {
    let tab = button(face)
        .padding(0)
        .width(dock.tab.width)
        .height(dock.tab.height)
        .on_press(message)
        .style(move |_, status| button::Style {
            background: (hover
                && matches!(status, button::Status::Hovered | button::Status::Pressed))
            .then(|| Background::Color(theme::hover())),
            border: Border::default().rounded(theme::PILL),
            ..button::Style::default()
        });
    if dock.small {
        crate::downloads::downloads::hint(tab, label.to_owned())
    } else {
        tab.into()
    }
}

/// A recently played cover: ringed under the pointer, its song in the
/// tooltip.
fn shelf_cover<'a>(
    covers: &'a ui::Covers,
    song: &'a SongItem,
    side: f32,
    message: Message,
) -> Element<'a, Message> {
    const RADIUS: f32 = 12.0;
    let ring = container(Space::new().width(side).height(side)).style(|_| container::Style {
        border: Border::default()
            .rounded(RADIUS)
            .width(2)
            .color(theme::text()),
        ..container::Style::default()
    });
    let art = iced::widget::hover(
        ui::cover(covers, song.thumbnail_url.as_deref(), side, RADIUS),
        ring,
    );
    let cover = button(art)
        .padding(0)
        .on_press(message)
        .style(|_, _| button::Style::default());
    let artists = ui::artists(&song.artists);
    let name = if artists.is_empty() {
        song.title.clone()
    } else {
        format!("{} · {artists}", song.title)
    };
    crate::song_menu::on_right_click(crate::downloads::downloads::hint(cover, name), song, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(id: &str, artist: &str, ago_days: u64, play_time: i64) -> HistoryRow {
        let now = std::time::SystemTime::now();
        HistoryRow {
            song: SongItem {
                video_id: id.to_owned(),
                artists: vec![trop::network::models::yt_item::YTArtist {
                    name: artist.to_owned(),
                    id: None,
                }],
                duration: 200,
                ..SongItem::default()
            },
            event: Some(trop::data::entities::event::Event {
                id: Some(1),
                song_id: id.to_owned(),
                timestamp: now - Duration::from_secs(ago_days * 24 * 3600),
                play_time,
            }),
        }
    }

    #[test]
    fn back_to_back_plays_fold_into_one_line() {
        let rows = [
            play("a", "X", 0, 0),
            play("a", "X", 0, 0),
            play("b", "X", 0, 0),
            play("a", "X", 0, 0),
        ];
        let sizes: Vec<usize> = fold_repeats(&rows).iter().map(Vec::len).collect();
        assert_eq!(sizes, [2, 1, 1]);
    }

    #[test]
    fn the_week_counts_only_the_last_seven_days() {
        let day = trop::library::history_view_model::HistoryDay {
            title: "Today".into(),
            rows: vec![
                play("a", "Osk", 0, 90_000),
                play("b", "Osk", 1, 0),
                play("c", "Nova", 2, 0),
                play("d", "Nova", 9, 0),
            ],
        };
        let week = week_numbers(&[day], std::time::SystemTime::now());
        assert_eq!(week.plays, 3);
        // 90 s heard, then two songs' 200 s lengths.
        assert_eq!(week.seconds, 490);
        assert_eq!(week.top_artist.as_deref(), Some("Osk"));
    }

    fn song(id: &str, duration: i32) -> SongItem {
        SongItem {
            video_id: id.into(),
            duration: duration as _,
            ..SongItem::default()
        }
    }

    /// From the smallest window up, nothing leaves the window or overlaps.
    #[test]
    fn the_dock_fits_every_window() {
        for width in (880..2600).step_by(20) {
            for height in [560.0, 640.0, 840.0, 1000.0] {
                let window = Size::new(width as f32, height);
                let dock = Layout::new(window);
                let at = format!("{window:?}: {dock:?}");
                assert!(dock.board.x >= SIDE - 1.0, "{at}");
                assert!(
                    dock.search.x + dock.search.width <= window.width - SIDE + 1.0,
                    "{at}"
                );
                assert!((COVERS.0..=COVERS.1).contains(&dock.covers), "{at}");
                assert!(dock.recent.x + dock.recent.width < dock.mini.x, "{at}");
                // What's under a button never reaches the next one.
                let cover = dock.recent.x + dock.clock() + dock.cover + dock.aside;
                let mut end = dock.board.x;
                for spot in [
                    Spot::Board,
                    Spot::Tab(0),
                    Spot::Tab(1),
                    Spot::Tab(2),
                    Spot::Recent,
                ] {
                    let (left, right) = dock.platter_on(spot);
                    assert!(left >= end + TAB_GAP, "{spot:?} {at}");
                    end = right;
                }
                assert!(end + TAB_GAP <= cover, "{at}");
                assert!(dock.platter_on(Spot::Song).0 >= cover, "{at}");
                assert!(
                    dock.mini.x + dock.mini.width < dock.bar.x + dock.bar.width,
                    "{at}"
                );
                for panel in [Panel::Board, Panel::Recent, Panel::Song, Panel::Search] {
                    panel_fits(&dock, panel, &at);
                }
            }
        }
    }

    /// The panel and its contents stay between the title bar and the dock, at any height.
    fn panel_fits(dock: &Layout, panel: Panel, at: &str) {
        for tall in [330.0, 400.0, dock.room(panel).height] {
            let contents = dock.contents(panel, tall);
            let shape = dock.panel(panel, tall);
            assert!(contents.is_within(&shape), "{panel:?} {at}");
            assert!(contents.y + contents.height < dock.bar.y, "{panel:?} {at}");
            assert!(shape.y >= title_bar::HEIGHT - 2.0, "{panel:?} {at}");
            assert!(dock.bar.is_within(&shape), "{panel:?} {at}");
        }
    }

    #[test]
    fn the_shelf_shows_each_song_once_and_not_the_one_playing() {
        let songs = [song("a", 1), song("b", 1), song("a", 1), song("c", 1)];
        let ids = |playing, most| -> Vec<&str> {
            last_heard(songs.iter(), playing, most)
                .iter()
                .map(|song| song.video_id.as_str())
                .collect()
        };
        assert_eq!(ids(None, 9), ["a", "b", "c"]);
        assert_eq!(ids(Some("a"), 9), ["b", "c"]);
        assert_eq!(ids(None, 2), ["a", "b"]);
    }

    #[test]
    fn what_is_left_of_the_queue_is_counted() {
        assert_eq!(songs_left(0), "Last song");
        assert_eq!(songs_left(1), "1 song left");
        assert_eq!(minutes_left(&[]), "");
        assert_eq!(minutes_left(&[song("a", 20)]), "1 minute");
        assert_eq!(minutes_left(&[song("a", 200), song("b", 220)]), "7 minutes");
        assert_eq!(minutes_left(&[song("a", 3600)]), "1 h");
    }

    /// Turning back partway starts from where the panel is.
    #[test]
    fn a_panel_turns_back_from_where_it_is() {
        let mut panels = Panels::default();
        let here = (
            Rectangle::new(Point::new(3.0, 4.0), Size::new(50.0, 60.0)),
            37.0,
        );
        panels.go(Some(Panel::Board), here);
        panels.go(None, here);
        assert_eq!(panels.start, here);
        assert_eq!((panels.open, panels.shown), (None, Panel::Board));
        panels.go(Some(Panel::Search), here);
        assert!(panels.swap.is_none(), "a closed panel hands nothing over");
        panels.go(Some(Panel::Song), here);
        assert_eq!(panels.swap.map(|(from, _)| from), Some(Panel::Search));
    }
}
