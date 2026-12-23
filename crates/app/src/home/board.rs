//! The board: tiles the user picks, sizes and puts in order, in a panel over
//! the dock. Holding a tile, or Edit, lets them change it.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::design::focus::button;
use iced::font::Weight;
use iced::keyboard::key::Named;
use iced::mouse::Interaction;
use iced::widget::{Space, container, mouse_area, opaque, row, scrollable, stack, svg, text};
use iced::{
    Alignment, Background, Border, Color, Element, Length, Padding, Point, Rectangle, Size, Task,
    Vector,
};
use trop::network::models::home_page::{ExploreSection, ExploreSectionKind, HomeSection};
use trop::network::models::yt_item::{SongItem, YTItem};

use crate::dock::{Panel, fill};
use crate::frame::{at, between};
use crate::glide::{self, Glide};
use crate::pages::LibraryFilter;
use crate::tiles::{self, GAP, RADIUS};
use crate::{App, Load, Message, Route, Session, home, now_playing, pages, player, theme, ui};

/// The heading over the tiles, and the tallest button in it.
const HEAD: f32 = 48.0;
const BUTTON: f32 = 40.0;
/// How much of the next row shows when there are more than fit.
const MORE: f32 = 40.0;
/// Holding a tile this long starts editing; moving further than this doesn't.
const HOLD: Duration = Duration::from_millis(500);
const STILL: f32 = 6.0;
/// Tiles gliding to their new places.
const MOVE: Duration = Duration::from_millis(380);
/// A dragged tile this near the top or bottom scrolls the board, this fast.
const EDGE: f32 = 36.0;
const SCROLL_SPEED: f32 = 600.0;
/// Songs the Up Next tile shows at most.
const QUEUE: usize = 12;
const SCROLL: &str = "board";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tile {
    Picks,
    Queue,
    Lyrics,
    Keep,
    Releases,
    Mixes,
    Genres,
    Saved,
    Playlists,
    Artists,
    Albums,
    Podcasts,
    History,
    Trending,
    Discover,
    Playing,
}

/// Every tile, its name in the settings file and its title.
const TILES: [(Tile, &str, &str); 16] = [
    (Tile::Picks, "picks", "Quick Picks"),
    (Tile::Queue, "queue", "Up Next"),
    (Tile::Lyrics, "lyrics", "Lyrics"),
    (Tile::Keep, "keep", "Keep Listening"),
    (Tile::Releases, "releases", "New Releases"),
    (Tile::Mixes, "mixes", "Your Mixes"),
    (Tile::Genres, "genres", "Moods & genres"),
    (Tile::Saved, "saved", "Saved"),
    (Tile::Playlists, "playlists", "Playlists"),
    (Tile::Artists, "artists", "Artists"),
    (Tile::Albums, "albums", "Albums"),
    (Tile::Podcasts, "pods", "Podcasts"),
    (Tile::History, "history", "Recently Played"),
    (Tile::Trending, "trending", "Trending"),
    (Tile::Discover, "discover", "Daily Discover"),
    (Tile::Playing, "playing", "Now Playing"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Small,
    Wide,
    Tall,
    Large,
}

const SHAPES: [(Shape, &str, (usize, usize)); 4] = [
    (Shape::Small, "small", (1, 1)),
    (Shape::Wide, "wide", (1, 2)),
    (Shape::Tall, "tall", (2, 1)),
    (Shape::Large, "large", (2, 2)),
];

impl Shape {
    /// How many rows and columns it takes.
    fn spans(self) -> (usize, usize) {
        SHAPES[self as usize].2
    }

    /// The shape nearest to `rows` by `columns`.
    fn nearest(rows: f32, columns: f32) -> Self {
        let span = |n: f32| n.round().clamp(1.0, 2.0) as usize;
        match (span(rows), span(columns)) {
            (1, 1) => Self::Small,
            (1, _) => Self::Wide,
            (_, 1) => Self::Tall,
            _ => Self::Large,
        }
    }
}

type Tiles = Vec<(Tile, Shape)>;

fn start() -> Tiles {
    vec![
        (Tile::Picks, Shape::Large),
        (Tile::Queue, Shape::Tall),
        (Tile::Lyrics, Shape::Small),
        (Tile::Playing, Shape::Small),
        (Tile::Playlists, Shape::Wide),
        (Tile::Mixes, Shape::Small),
        (Tile::Genres, Shape::Small),
    ]
}

/// What the pointer holds.
#[derive(Debug, Clone, Copy)]
struct Held {
    tile: Tile,
    /// Where it was pressed, in the window.
    at: Point,
    grip: Grip,
}

#[derive(Debug, Clone, Copy)]
enum Grip {
    /// Not long enough yet to pick it up; which press it is.
    Waiting(u64),
    /// Picked up this far from the tile's corner.
    Drag(Vector),
    /// By its corner, from this shape.
    Resize(Shape),
}

pub struct Board {
    tiles: Tiles,
    editing: bool,
    /// The tiles before Reset, until something else changes.
    undo: Option<Tiles>,
    /// The tile the keys change.
    selected: Option<Tile>,
    held: Option<Held>,
    presses: u64,
    pointer: Point,
    /// How far it has scrolled.
    offset: f32,
    /// Where the tiles set off from, and when.
    from: Vec<(Tile, Rectangle)>,
    moved: Option<Instant>,
    /// How much taller than its tiles it still is after they moved.
    stretch: Glide,
    /// When a drag at the edge last scrolled it.
    scrolled: Option<Instant>,
}

impl Default for Board {
    fn default() -> Self {
        Self::saved(None)
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    Edit,
    Done,
    Reset,
    Undo,
    Add(Tile),
    Remove(Tile),
    /// Pressed while editing, on the tile or on its corner.
    Grab(Tile),
    Corner(Tile),
    /// The press with this number has lasted long enough.
    Hold(u64),
    Moved(Point),
    Released,
    Scrolled(f32),
    Key(Named, bool),
    /// Opens the player over the whole window from this tile.
    Player(Tile),
}

impl Board {
    /// The saved tiles; names this version doesn't know are skipped. A board
    /// saved without tiles stays empty.
    pub fn saved(saved: Option<&[(String, String)]>) -> Self {
        let tiles = saved.map_or_else(start, |saved| {
            let mut tiles = Tiles::new();
            for (tile, shape) in saved {
                let tile = TILES.iter().find(|(_, name, _)| name == tile);
                let shape = SHAPES.iter().find(|(_, name, _)| name == shape);
                if let (Some((tile, ..)), Some((shape, ..))) = (tile, shape)
                    && tiles.iter().all(|(there, _)| there != tile)
                {
                    tiles.push((*tile, *shape));
                }
            }
            tiles
        });
        Self {
            tiles,
            editing: false,
            undo: None,
            selected: None,
            held: None,
            presses: 0,
            pointer: Point::ORIGIN,
            offset: 0.0,
            from: Vec::new(),
            moved: None,
            stretch: Glide::at(0.0),
            scrolled: None,
        }
    }

    /// What to save: nothing while it's as it came.
    fn names(&self) -> Option<Vec<(String, String)>> {
        (self.tiles != start()).then(|| {
            self.tiles
                .iter()
                .map(|(tile, shape)| {
                    (
                        TILES[*tile as usize].1.to_owned(),
                        SHAPES[*shape as usize].1.to_owned(),
                    )
                })
                .collect()
        })
    }

    pub fn editing(&self) -> bool {
        self.editing
    }

    pub fn stop_editing(&mut self) {
        self.editing = false;
        self.undo = None;
        self.selected = None;
        self.held = None;
    }

    /// Whether the pointer holds a tile.
    pub fn holding(&self) -> bool {
        self.held.is_some()
    }

    pub fn moving(&self) -> bool {
        self.gliding() || self.stretch.moving() || self.scrolled.is_some()
    }

    fn gliding(&self) -> bool {
        self.moved.is_some_and(|at| at.elapsed() < MOVE)
    }

    pub fn shows(&self, tile: Tile) -> bool {
        self.place(tile).is_some()
    }

    fn place(&self, tile: Tile) -> Option<usize> {
        self.tiles.iter().position(|(there, _)| *there == tile)
    }

    /// Puts `tile` where `to` is: after it on the way on, before it on the
    /// way back.
    fn put(&mut self, tile: Tile, to: usize) {
        if let Some(from) = self.place(tile) {
            let moved = self.tiles.remove(from);
            self.tiles.insert(to.min(self.tiles.len()), moved);
        }
    }

    fn remove(&mut self, tile: Tile) {
        let Some(at) = self.place(tile) else {
            return;
        };
        self.tiles.remove(at);
        if self.selected == Some(tile) {
            self.selected = self
                .tiles
                .get(at.min(self.tiles.len().saturating_sub(1)))
                .map(|(tile, _)| *tile);
        }
    }

    fn shape(&mut self, tile: Tile, shape: Shape) {
        if let Some(at) = self.place(tile) {
            self.tiles[at].1 = shape;
        }
    }
}

/// Each tile, in order, takes the first free spot it fits in: their rows and
/// columns, and how many rows there are.
fn pack(tiles: &[(Tile, Shape)], columns: usize) -> (Vec<(usize, usize)>, usize) {
    let mut taken = HashSet::new();
    let mut rows = 1;
    let spots = tiles
        .iter()
        .map(|(_, shape)| {
            let (high, wide) = shape.spans();
            let mut spot = 0;
            loop {
                let (r, c) = (spot / columns, spot % columns);
                let cells = || (r..r + high).flat_map(|y| (c..c + wide).map(move |x| (y, x)));
                if c + wide <= columns && cells().all(|cell| !taken.contains(&cell)) {
                    taken.extend(cells());
                    rows = rows.max(r + high);
                    return (r, c);
                }
                spot += 1;
            }
        })
        .collect();
    (spots, rows)
}

/// How the board's tiles are laid out.
pub struct Fit {
    /// How tall all of it would like to be, with its heading.
    pub tall: f32,
    /// The tiles' places, from the top left of what scrolls.
    rects: Vec<Rectangle>,
    /// How tall what scrolls is.
    height: f32,
    cell: Size,
    grid: (usize, usize),
}

impl Fit {
    fn spot(&self, (row, column): (usize, usize), (high, wide): (usize, usize)) -> Rectangle {
        let along = |n: usize, one: f32| n as f32 * (one + GAP);
        Rectangle::new(
            Point::new(along(column, self.cell.width), along(row, self.cell.height)),
            Size::new(
                along(wide, self.cell.width) - GAP,
                along(high, self.cell.height) - GAP,
            ),
        )
    }
}

/// The board is as tall as its rows. With more than fit in `room`, it
/// scrolls, and a strip of the next row shows.
fn fitting(tiles: &[(Tile, Shape)], room: Size, small: bool) -> Fit {
    let (columns, most) = if small { (3, 2) } else { (4, 3) };
    let (spots, rows) = pack(tiles, columns);
    // The scrollbar goes beside the tiles.
    let (more, bar) = if rows > most {
        (MORE, tiles::SCROLLBAR)
    } else {
        (0.0, 0.0)
    };
    let cell = Size::new(
        (room.width - bar - (columns - 1) as f32 * GAP) / columns as f32,
        (room.height - HEAD - (most - 1) as f32 * GAP - more) / most as f32,
    );
    let height = rows as f32 * (cell.height + GAP) - GAP;
    let mut fit = Fit {
        tall: if more > 0.0 {
            room.height
        } else {
            HEAD + height
        },
        rects: Vec::new(),
        height,
        cell,
        grid: (rows, columns),
    };
    fit.rects = spots
        .into_iter()
        .zip(tiles)
        .map(|(spot, (_, shape))| fit.spot(spot, shape.spans()))
        .collect();
    fit
}

const LIBRARY_FAILED: &str = "Your library didn't load. Try again from Library.";

impl App {
    pub(crate) fn board_fit(&self) -> Fit {
        let dock = self.dock();
        let mut fit = fitting(&self.board.tiles, dock.room(Panel::Board), dock.small);
        fit.tall += self.board.stretch.value();
        fit
    }

    /// Where the tiles are on screen, in the window.
    fn board_area(&self) -> Rectangle {
        let place = self.contents_rect(Panel::Board);
        Rectangle {
            y: place.y + HEAD,
            height: (place.height - HEAD).max(0.0),
            ..place
        }
    }

    /// A point of the window from the top left of what scrolls.
    fn on_board(&self, at: Point) -> Point {
        let area = self.board_area();
        Point::new(at.x - area.x, at.y - area.y + self.board.offset)
    }

    /// Where each tile is at this moment.
    fn board_rects(&self, fit: &Fit) -> Vec<(Tile, Rectangle)> {
        let board = &self.board;
        let t = match board.moved {
            Some(at) if board.gliding() => glide::since(at, MOVE),
            _ => 1.0,
        };
        board
            .tiles
            .iter()
            .zip(&fit.rects)
            .map(|((tile, _), to)| {
                if let Some(Held {
                    tile: held,
                    grip: Grip::Drag(grab),
                    ..
                }) = board.held
                    && held == *tile
                {
                    return (
                        *tile,
                        Rectangle::new(self.on_board(board.pointer) - grab, to.size()),
                    );
                }
                let from = board.from.iter().find(|(there, _)| there == tile);
                (*tile, from.map_or(*to, |(_, from)| between(*from, *to, t)))
            })
            .collect()
    }

    /// Makes `change`, with the tiles gliding to their new places, and saves.
    fn change_board(&mut self, change: impl FnOnce(&mut Board)) -> Task<Message> {
        let fit = self.board_fit();
        let before = self.board.tiles.clone();
        let from = self.board_rects(&fit);
        change(&mut self.board);
        if self.board.tiles == before {
            return Task::none();
        }
        self.board.undo = None;
        self.board.from = from;
        self.board.moved = Some(Instant::now());
        self.board.stretch = Glide::at(0.0);
        let after = self.board_fit();
        self.board.stretch = Glide::at(fit.tall - after.tall);
        self.board.stretch.go(0.0, MOVE);
        self.board.offset = self.board.offset.min(self.board_end(&after));
        self.defaults.board = self.board.names();
        self.save_defaults()
    }

    /// How far it scrolls.
    fn board_end(&self, fit: &Fit) -> f32 {
        (fit.height - (fit.tall - HEAD)).max(0.0)
    }

    fn scroll_board(&mut self, to: f32) -> Task<Message> {
        self.board.offset = to.clamp(0.0, self.board_end(&self.board_fit()));
        crate::scroll_to(
            SCROLL,
            scrollable::AbsoluteOffset {
                x: 0.0,
                y: self.board.offset,
            },
        )
    }

    /// Scrolls just enough to show the selected tile.
    fn show_selected(&mut self) -> Task<Message> {
        let fit = self.board_fit();
        let Some(tile) = self.board.selected.and_then(|tile| self.board.place(tile)) else {
            return Task::none();
        };
        let rect = fit.rects[tile];
        let seen = self.board_area().height;
        let to = self
            .board
            .offset
            .max(rect.y + rect.height - seen)
            .min(rect.y);
        self.scroll_board(to)
    }

    /// A press anywhere. On a tile, holding it starts editing.
    pub(crate) fn press_board(&mut self, at: Point) -> Task<Message> {
        self.board.held = None;
        if self.panels.open != Some(Panel::Board)
            || self.board.editing
            || self.now_playing
            || self.popup_open()
            || !self.board_area().contains(at)
        {
            return Task::none();
        }
        let point = self.on_board(at);
        let fit = self.board_fit();
        let Some(index) = fit.rects.iter().position(|rect| rect.contains(point)) else {
            return Task::none();
        };
        self.board.presses += 1;
        let press = self.board.presses;
        self.board.pointer = at;
        self.board.held = Some(Held {
            tile: self.board.tiles[index].0,
            at,
            grip: Grip::Waiting(press),
        });
        Task::perform(tokio::time::sleep(HOLD), move |()| {
            Message::Board(Msg::Hold(press))
        })
    }

    /// Picks `tile` up where the pointer is.
    fn lift(&mut self, tile: Tile, at: Point) {
        let rects = self.board_rects(&self.board_fit());
        if let Some((_, rect)) = rects.iter().find(|(there, _)| *there == tile) {
            self.board.selected = Some(tile);
            self.board.pointer = at;
            self.board.held = Some(Held {
                tile,
                at,
                grip: Grip::Drag(self.on_board(at) - rect.position()),
            });
        }
    }

    pub(crate) fn update_board(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            msg @ (Msg::Edit
            | Msg::Done
            | Msg::Reset
            | Msg::Undo
            | Msg::Add(..)
            | Msg::Remove(..)
            | Msg::Grab(..)
            | Msg::Corner(..)
            | Msg::Hold(..)
            | Msg::Moved(..)) => self.update_board_edit(msg),
            msg @ (Msg::Released | Msg::Scrolled(..) | Msg::Key(..) | Msg::Player(..)) => {
                self.update_board_released(msg)
            }
        }
    }

    fn update_board_edit(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            Msg::Edit => self.board.editing = true,
            Msg::Done => self.board.stop_editing(),
            Msg::Reset => {
                let old = self.board.tiles.clone();
                let changed = self.change_board(|board| board.tiles = start());
                self.board.undo = Some(old);
                return changed;
            }
            Msg::Undo => {
                if let Some(old) = self.board.undo.take() {
                    return self.change_board(|board| board.tiles = old);
                }
            }
            Msg::Add(tile) => {
                if self.board.place(tile).is_some() {
                    return Task::none();
                }
                let changed = self.change_board(|board| {
                    board.tiles.push((tile, Shape::Small));
                    board.selected = Some(tile);
                });
                return Task::batch([changed, self.show_selected()]);
            }
            Msg::Remove(tile) => return self.change_board(|board| board.remove(tile)),
            Msg::Grab(tile) => self.lift(tile, self.press),
            Msg::Corner(tile) => {
                if let Some(index) = self.board.place(tile) {
                    self.board.selected = Some(tile);
                    self.board.held = Some(Held {
                        tile,
                        at: self.press,
                        grip: Grip::Resize(self.board.tiles[index].1),
                    });
                }
            }
            Msg::Hold(press) => {
                if let Some(Held {
                    tile,
                    grip: Grip::Waiting(waiting),
                    ..
                }) = self.board.held
                    && waiting == press
                {
                    self.board.editing = true;
                    self.lift(tile, self.board.pointer);
                }
            }
            Msg::Moved(to) => return self.drag_board(to),
            _ => unreachable!("`update_board` sends only these here"),
        }
        Task::none()
    }

    fn update_board_released(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            Msg::Released => {
                let rects = self.board_rects(&self.board_fit());
                if let Some(Held {
                    grip: Grip::Drag(_),
                    ..
                }) = self.board.held.take()
                {
                    // It glides from the pointer into its place.
                    self.board.from = rects;
                    self.board.moved = Some(Instant::now());
                }
                self.board.scrolled = None;
            }
            Msg::Scrolled(offset) => self.board.offset = offset,
            Msg::Key(key, shift) => return self.key_on_board(key, shift),
            Msg::Player(tile) => {
                if tile == Tile::Lyrics {
                    self.view.card = player::Card::Lyrics;
                }
                return self.open_now_playing();
            }
            _ => unreachable!("`update_board` sends only these here"),
        }
        Task::none()
    }

    fn drag_board(&mut self, to: Point) -> Task<Message> {
        self.board.pointer = to;
        let Some(held) = self.board.held else {
            return Task::none();
        };
        match held.grip {
            Grip::Waiting(_) => {
                if held.at.distance(to) > STILL {
                    self.board.held = None;
                }
                Task::none()
            }
            Grip::Resize(from) => {
                let cell = self.board_fit().cell;
                let (rows, columns) = from.spans();
                let shape = Shape::nearest(
                    rows as f32 + (to.y - held.at.y) / (cell.height + GAP),
                    columns as f32 + (to.x - held.at.x) / (cell.width + GAP),
                );
                self.change_board(|board| board.shape(held.tile, shape))
            }
            Grip::Drag(_) => {
                let area = self.board_area();
                let near = to.y < area.y + EDGE || to.y > area.y + area.height - EDGE;
                self.board.scrolled = if near && self.board_end(&self.board_fit()) > 0.0 {
                    self.board.scrolled.or_else(|| Some(Instant::now()))
                } else {
                    None
                };
                self.drop_at(held.tile)
            }
        }
    }

    /// Puts the dragged tile in the place of the one under the pointer, once
    /// the tiles stand still.
    fn drop_at(&mut self, tile: Tile) -> Task<Message> {
        if self.board.gliding() {
            return Task::none();
        }
        let point = self.on_board(self.board.pointer);
        let under = self
            .board_fit()
            .rects
            .iter()
            .position(|rect| rect.contains(point));
        match under {
            Some(to) => self.change_board(|board| board.put(tile, to)),
            None => Task::none(),
        }
    }

    /// Each frame: a tile dragged to the edge scrolls the board.
    pub(crate) fn board_frame(&mut self, now: Instant) -> Task<Message> {
        let (Some(last), Some(held)) = (self.board.scrolled, self.board.held) else {
            return Task::none();
        };
        self.board.scrolled = Some(now);
        let area = self.board_area();
        let way = if self.board.pointer.y < area.center_y() {
            -1.0
        } else {
            1.0
        };
        // A late frame doesn't jump.
        let time = now.saturating_duration_since(last).as_secs_f32().min(0.05);
        let scrolled = self.scroll_board(self.board.offset + way * SCROLL_SPEED * time);
        Task::batch([scrolled, self.drop_at(held.tile)])
    }

    /// The arrows move the selected tile, with Shift they resize it, Tab
    /// selects the next one and Delete removes it.
    fn key_on_board(&mut self, key: Named, shift: bool) -> Task<Message> {
        let count = self.board.tiles.len();
        if !self.board.editing || count == 0 || self.board.holding() {
            return Task::none();
        }
        let at = self.board.selected.and_then(|tile| self.board.place(tile));
        let next = match (key, at) {
            (Named::Tab, Some(at)) if shift => Some((at + count - 1) % count),
            (Named::Tab, Some(at)) => Some((at + 1) % count),
            (Named::Tab, None) if shift => Some(count - 1),
            (_, None) => Some(0),
            _ => None,
        };
        if let Some(next) = next {
            self.board.selected = Some(self.board.tiles[next].0);
            return self.show_selected();
        }
        let Some(at) = at else {
            return Task::none();
        };
        let (tile, shape) = self.board.tiles[at];
        let changed = match (key, shift) {
            (Named::Delete | Named::Backspace, _) => self.change_board(|board| board.remove(tile)),
            (Named::ArrowLeft | Named::ArrowUp, false) => {
                self.change_board(|board| board.put(tile, at.saturating_sub(1)))
            }
            (Named::ArrowRight | Named::ArrowDown, false) => {
                self.change_board(|board| board.put(tile, at + 1))
            }
            (_, false) => Task::none(),
            (_, true) => {
                let shape = resized(shape, key);
                self.change_board(|board| board.shape(tile, shape))
            }
        };
        Task::batch([changed, self.show_selected()])
    }

    // MARK: - View

    pub(crate) fn board_view(&self, place: Rectangle) -> Element<'_, Message> {
        let board = &self.board;
        let head = container(self.board_head())
            .height(HEAD)
            .padding(Padding::ZERO.left(8.0).bottom(HEAD - BUTTON));
        if board.tiles.is_empty() && !board.editing {
            return iced::widget::column![
                head,
                tiles::note("There are no tiles here yet. Press Edit to add some.")
            ]
            .into();
        }
        let fit = self.board_fit();
        let small = self.dock().small;
        let mut layers = stack![Space::new().width(place.width).height(fit.height)];
        let lifted = self.board_lifted();
        if board.editing {
            for spot in self.empty_spots(&fit, lifted) {
                layers = layers.push(at(spot, empty_spot()));
            }
        }
        // In the same order wherever they are, so a moved tile's list stays
        // where it was scrolled to. The one picked up is on top.
        let rects = self.board_rects(&fit);
        let rect_of = |tile: Tile| rects.iter().find(|(there, _)| *there == tile);
        for (tile, ..) in TILES {
            layers = match rect_of(tile).filter(|_| lifted != Some(tile)) {
                Some((_, rect)) => {
                    layers.push(at(*rect, self.board_tile(tile, rect.size(), small, false)))
                }
                None => layers.push(Space::new()),
            };
        }
        if let Some((tile, rect)) = lifted.and_then(rect_of) {
            layers = layers.push(at(*rect, self.board_tile(*tile, rect.size(), small, true)));
        }
        iced::widget::column![
            head,
            scrollable(layers)
                .id(SCROLL)
                .direction(theme::no_scrollbar())
                .on_scroll(|view| Message::Board(Msg::Scrolled(view.absolute_offset().y)))
                .width(Length::Fill)
                .height(Length::Fill),
        ]
        .into()
    }

    /// The tile being dragged, if any.
    fn board_lifted(&self) -> Option<Tile> {
        self.board.held.and_then(|held| match held.grip {
            Grip::Drag(_) => Some(held.tile),
            _ => None,
        })
    }

    /// The grid's places no tile covers, the lifted one's place among them.
    fn empty_spots(&self, fit: &Fit, lifted: Option<Tile>) -> Vec<Rectangle> {
        let (rows, columns) = fit.grid;
        (0..rows * columns)
            .map(|cell| fit.spot((cell / columns, cell % columns), (1, 1)))
            .filter(|spot| {
                let mut placed = self.board.tiles.iter().zip(&fit.rects);
                !placed.any(|((tile, _), rect)| lifted != Some(*tile) && rect.intersects(spot))
            })
            .collect()
    }

    fn board_head(&self) -> Element<'_, Message> {
        let board = &self.board;
        let say = |msg| Message::Board(msg);
        let title = text("Your board")
            .size(20)
            .font(theme::weight(Weight::Bold))
            .wrapping(text::Wrapping::None);
        let mut head = row![title].spacing(14).align_y(Alignment::Center);
        if !board.editing {
            return head
                .push(Space::new().width(Length::Fill))
                .push(ui::pill_button("Edit", say(Msg::Edit)))
                .into();
        }
        let off = TILES
            .into_iter()
            .filter(|(tile, ..)| board.place(*tile).is_none())
            .map(|(tile, _, title)| add_chip(title, say(Msg::Add(tile))));
        head = head.push(
            container(ui::sideways(row(off).spacing(8)))
                .width(Length::Fill)
                .clip(true),
        );
        if board.undo.is_some() {
            head = head.push(ui::pill_button("Undo reset", say(Msg::Undo)));
        } else if board.tiles != start() {
            head = head.push(ui::pill_button("Reset", say(Msg::Reset)));
        }
        head.push(ui::accent_button("Done", None, Some(say(Msg::Done))))
            .into()
    }

    fn board_tile(
        &self,
        tile: Tile,
        size: Size,
        small: bool,
        lifted: bool,
    ) -> Element<'_, Message> {
        let editing = self.board.editing;
        let opens = self.tile_opens(tile).filter(|_| !editing);
        let contents = || {
            tiles::contents(TILES[tile as usize].2, size, small, opens, |area| {
                self.tile_body(tile, area)
            })
        };
        // The lyrics are on the song's colours, as in the player.
        let song = tile == Tile::Lyrics && self.player.song().is_some();
        let art = (tile == Tile::Playing)
            .then(|| self.playing_art())
            .flatten();
        let face = if let Some(art) = art {
            // Dark under the heading, so it reads on any cover.
            let scrim = container(Space::new())
                .width(Length::Fill)
                .height(2.0 * tiles::heading(small))
                .style(|_| container::Style {
                    background: Some(Background::Gradient(
                        iced::gradient::Linear::new(iced::Radians(std::f32::consts::PI))
                            .add_stop(0.0, Color::from_rgba(0.0, 0.0, 0.0, 0.55))
                            .add_stop(1.0, Color::TRANSPARENT)
                            .into(),
                    )),
                    border: Border::default().rounded(iced::border::Radius::new(0.0).top(RADIUS)),
                    ..container::Style::default()
                });
            theme::dark(|| stack![art, scrim, contents()].into())
        } else if song {
            theme::dark(|| stack![self.player_paint(RADIUS, 1.0), contents()].into())
        } else {
            let back = if lifted { lifted_back() } else { tiles::back() };
            stack![back, contents()].into()
        };
        if !editing {
            return face;
        }
        self.editing_tile(tile, face, lifted)
    }

    /// A tile while the board is edited: `face` half hidden and out of
    /// reach, with Remove, the resize corner, and a ring while selected.
    fn editing_tile<'a>(
        &self,
        tile: Tile,
        face: Element<'a, Message>,
        lifted: bool,
    ) -> Element<'a, Message> {
        let whole = || {
            container(Space::new())
                .width(Length::Fill)
                .height(Length::Fill)
        };
        // Half hidden and out of reach. The tile itself stays as bright.
        let veil = Color {
            a: 0.5,
            ..crate::dock::panel_fill()
        };
        let shield = mouse_area(stack![
            whole().style(move |_| fill(veil, RADIUS)),
            tiles::back()
        ])
        .on_press(Message::Board(Msg::Grab(tile)))
        .interaction(if lifted {
            Interaction::Grabbing
        } else {
            Interaction::Grab
        });
        let corner = mouse_area(ui::icon(CORNER, 40.0))
            .on_press(Message::Board(Msg::Corner(tile)))
            .interaction(Interaction::ResizingDiagonallyDown);
        let selected = self.board.selected == Some(tile);
        stack![
            face,
            opaque(shield),
            container(crate::downloads::downloads::hint(
                remove_button(tile),
                format!("Remove {}", TILES[tile as usize].2)
            ))
            .padding(Padding::ZERO.top(6.0).right(8.0))
            .align_right(Length::Fill),
            container(corner)
                .align_right(Length::Fill)
                .align_bottom(Length::Fill),
            whole().style(move |_| container::Style {
                border: Border::default()
                    .rounded(RADIUS)
                    .width(if selected { 2.0 } else { 0.0 })
                    .color(theme::text()),
                ..container::Style::default()
            }),
        ]
        .into()
    }

    /// Where a tile's heading leads.
    fn tile_opens(&self, tile: Tile) -> Option<Message> {
        match tile {
            Tile::Picks | Tile::Keep | Tile::Mixes | Tile::Discover => {
                Some(Message::Tab(Route::Home))
            }
            Tile::Releases | Tile::Genres | Tile::Trending => Some(Message::Tab(Route::Explore)),
            Tile::Saved | Tile::Artists | Tile::Albums | Tile::Playlists | Tile::Podcasts => {
                Some(Message::Tab(Route::Library))
            }
            Tile::Queue | Tile::Lyrics | Tile::Playing => self
                .player
                .song()
                .map(|_| Message::Board(Msg::Player(tile))),
            Tile::History => Some(Message::Navigate(Route::History)),
        }
    }

    /// The song's cover filling a card; `None` without one. A plain image:
    /// `bleed::cover` keeps one set of values for every copy on screen, so a
    /// second one would move the player's cover here.
    fn playing_art(&self) -> Option<Element<'_, Message>> {
        let artwork = self.current_artwork()?;
        Some(
            iced::widget::image(artwork.image.clone())
                .content_fit(iced::ContentFit::Cover)
                .width(Length::Fill)
                .height(Length::Fill)
                .border_radius(RADIUS)
                .into(),
        )
    }

    pub(crate) fn tile_body(&self, tile: Tile, area: Size) -> Element<'_, Message> {
        match tile {
            Tile::Picks => self.picks_tile(area),
            Tile::Queue => self.queue_tile(area),
            Tile::Playing => self.playing_tile(area),
            Tile::Lyrics => self.lyrics_tile(),
            Tile::Keep => self.keep_tile(area),
            Tile::Discover => self.discover_tile(area),
            Tile::Mixes => self.mixes_tile(area),
            Tile::Releases => self.releases_tile(area),
            Tile::Trending => self.trending_tile(area),
            Tile::Genres => self.genres(area),
            Tile::Saved => self.saved_tile(area),
            Tile::Playlists => self.library_covers(LibraryFilter::Playlists, area),
            Tile::Artists => self.library_covers(LibraryFilter::Artists, area),
            Tile::Albums => self.library_covers(LibraryFilter::Albums, area),
            Tile::Podcasts => self.library_covers(LibraryFilter::Podcasts, area),
            Tile::History => self.history_tile(area),
        }
    }

    /// The id of the song playing, if any.
    fn playing_id(&self) -> Option<&str> {
        self.player.song().map(|song| song.video_id.as_str())
    }

    /// Quick Picks as pictures. Guests have no Quick Picks: Home's first
    /// songs stand in.
    fn picks_tile(&self, area: Size) -> Element<'_, Message> {
        let covers = &self.covers;
        let playing = self.playing_id();
        let items = self
            .home_items(|section| matches!(section, HomeSection::QuickPicks(_)))
            .or_else(|| {
                self.home_items(|section| {
                    matches!(section, HomeSection::HomePage(..)) && section.is_songs_only()
                })
            });
        let picks = home::picks(&self.home.pins, items.unwrap_or_default());
        if picks.is_empty() {
            return self.home_note("Songs picked for you show up here.");
        }
        let queue: Arc<Vec<SongItem>> =
            Arc::new(picks.iter().map(|(song, _)| (*song).clone()).collect());
        tiles::pictures(picks.len(), area, |index, side| {
            let (song, pinned) = picks[index];
            let now = playing == Some(song.video_id.as_str());
            home::quick_pick(covers, song, pinned, &queue, index, now, side)
        })
    }

    /// The songs after the one playing.
    fn queue_tile(&self, area: Size) -> Element<'_, Message> {
        let covers = &self.covers;
        let songs = &self.player.queue.songs;
        let next = (self.player.queue.index + 1).min(songs.len());
        if next == songs.len() {
            return tiles::note(if self.playing_id().is_some() {
                "Nothing after this song."
            } else {
                "What plays next shows up here."
            });
        }
        let end = songs.len().min(next + QUEUE);
        let room = area.width - tiles::SCROLLBAR - ui::SONG_CHROME;
        tiles::list((next..end).map(|index| {
            let artists = ui::artists(&songs[index].artists);
            ui::track_row(covers, songs, index, true, false, artists, Some(room))
        }))
    }

    /// The cover, or the video when the song shows one.
    fn playing_tile(&self, area: Size) -> Element<'_, Message> {
        match self.player.song() {
            // The cover fills the whole card, under the heading.
            Some(_) if self.playing_art().is_some() => Space::new().into(),
            Some(song) => {
                let side = area.width.min(area.height);
                container(ui::cover(
                    &self.covers,
                    song.thumbnail_url.as_deref(),
                    side,
                    RADIUS,
                ))
                .center(Length::Fill)
                .into()
            }
            None => tiles::note("Play a song to see its cover here."),
        }
    }

    /// The lyrics of the song playing.
    fn lyrics_tile(&self) -> Element<'_, Message> {
        match self.player.song() {
            Some(song) => match self.lyrics_pane(song, 18.0) {
                Some(pane) => now_playing::lyrics_preview(pane),
                None => tiles::note("Looking for lyrics…"),
            },
            None => tiles::note("Play a song to see its lyrics."),
        }
    }

    /// Home's Keep Listening as covers.
    fn keep_tile(&self, area: Size) -> Element<'_, Message> {
        let items = self.home_items(|section| matches!(section, HomeSection::KeepListening(_)));
        match items {
            Some(items) => tiles::covers(&self.covers, with_subtitles(items), area, ui::open),
            None => self.home_note("What you play a lot shows up here."),
        }
    }

    /// Home's Daily Discover, or its first section of cards, as covers.
    fn discover_tile(&self, area: Size) -> Element<'_, Message> {
        let items = self
            .home_items(|section| matches!(section, HomeSection::DailyDiscover(_)))
            .or_else(|| self.home_items(|section| !section.is_songs_only()));
        match items {
            Some(items) => tiles::covers(&self.covers, with_subtitles(items), area, ui::open),
            None => self.home_note("New music for you shows up here."),
        }
    }

    /// Home's mixes as cards.
    fn mixes_tile(&self, area: Size) -> Element<'_, Message> {
        let Load::Loaded(feed) = &self.home.feed else {
            return self.home_note("");
        };
        if feed.mixes.is_empty() {
            return tiles::note("Play some songs and your mixes show up here.");
        }
        let cards = feed.mixes.iter().map(crate::home::mix_card);
        tiles::cards(&self.covers, cards.collect(), area, tiles::WIDE_CARD)
    }

    /// What's new from the artists followed, else Explore's new releases.
    fn releases_tile(&self, area: Size) -> Element<'_, Message> {
        let covers = &self.covers;
        let news = self.feeds.activity.as_deref().unwrap_or_default();
        if !news.is_empty() {
            let width = area.width - tiles::SCROLLBAR;
            return tiles::list(news.iter().take(tiles::LINES).map(|item| {
                let open = item
                    .album_id
                    .clone()
                    .map(|album| Message::Feeds(crate::feeds::Msg::Open(item.id.clone(), album)));
                tiles::line(
                    tiles::picture(covers, item.thumbnail.as_deref()),
                    &item.message,
                    item.time.as_deref().unwrap_or_default(),
                    width,
                    open,
                )
            }));
        }
        let section = self.explore_section(|section| {
            section.kind == ExploreSectionKind::Cards && !section.items.is_empty()
        });
        match section {
            Some(section) => tiles::covers(covers, with_subtitles(&section.items), area, ui::open),
            None => self.explore_note("New releases show up here."),
        }
    }

    /// Explore's trending section, or its first rows of songs.
    fn trending_tile(&self, area: Size) -> Element<'_, Message> {
        let covers = &self.covers;
        let section = self
            .explore_section(|section| {
                section.title.to_lowercase().contains("trending") && !section.items.is_empty()
            })
            .or_else(|| {
                self.explore_section(|section| {
                    section.kind == ExploreSectionKind::Rows && !section.items.is_empty()
                })
            });
        let Some(section) = section else {
            return self.explore_note("Nothing is trending right now.");
        };
        let songs = ui::songs_of(&section.items);
        if songs.len() == section.items.len() {
            tiles::songs(covers, &songs, self.playing_id(), area.width, true)
        } else {
            tiles::covers(covers, with_subtitles(&section.items), area, ui::open)
        }
    }

    /// The Library's shortcuts as cards.
    fn saved_tile(&self, area: Size) -> Element<'_, Message> {
        match &self.library {
            Some(Load::Loaded(library)) => {
                let cards = crate::shell::shortcuts(library).map(|card| tiles::Card {
                    title: card.title.to_owned(),
                    detail: card.subtitle,
                    color: card.tint,
                    cover: card.urls.first().map(String::as_str),
                    message: Message::Navigate(card.route),
                });
                tiles::cards(&self.covers, cards.into(), area, tiles::WIDE_CARD)
            }
            Some(Load::Failed(_)) => tiles::note(LIBRARY_FAILED),
            _ => tiles::note("Loading…"),
        }
    }

    /// The songs played last.
    fn history_tile(&self, area: Size) -> Element<'_, Message> {
        let songs: Vec<_> = self.heard().into_iter().cloned().collect();
        if songs.is_empty() {
            return tiles::note("Nothing here yet. Songs show up after you play them.");
        }
        tiles::songs(
            &self.covers,
            &Arc::new(songs),
            self.playing_id(),
            area.width,
            false,
        )
    }

    /// Explore's genres as cards.
    pub(crate) fn genres(&self, area: Size) -> Element<'_, Message> {
        match &self.explore {
            Some(Load::Loaded(sections)) => {
                let cards = pages::genre_cards(sections);
                if cards.is_empty() {
                    return tiles::note("There are no genres to show.");
                }
                tiles::cards(&self.covers, cards, area, tiles::GENRE_CARD)
            }
            _ => self.explore_note(""),
        }
    }

    /// The library's items of one kind as covers.
    pub(crate) fn library_covers(&self, kind: LibraryFilter, area: Size) -> Element<'_, Message> {
        let items = match self.library_or_note() {
            Ok(library) => crate::shell::items_of(library, kind),
            Err(note) => return tiles::note(note),
        };
        if items.is_empty() {
            return tiles::note(match kind {
                LibraryFilter::Playlists => "Playlists you save show up here.",
                LibraryFilter::Albums => "Albums you save show up here.",
                LibraryFilter::Artists => "Artists you follow show up here.",
                LibraryFilter::Podcasts => "Podcasts you save show up here.",
            });
        }
        let items = items
            .iter()
            .map(|(item, detail)| {
                let detail = if detail.is_empty() {
                    ui::subtitle(item)
                } else {
                    detail.clone()
                };
                (item, detail)
            })
            .collect();
        tiles::covers(&self.covers, items, area, ui::open)
    }

    fn library_or_note(&self) -> Result<&crate::services::Library, &'static str> {
        match (&self.session, &self.library) {
            (Session::SignedIn(_), Some(Load::Loaded(library))) => Ok(library),
            (Session::SignedIn(_), Some(Load::Failed(_))) => Err(LIBRARY_FAILED),
            (Session::SignedIn(_), _) => Err("Loading…"),
            _ => Err("Sign in from Library to see yours here."),
        }
    }

    /// The items of Home's first section like this that has any.
    fn home_items(&self, wanted: impl Fn(&HomeSection) -> bool) -> Option<&[YTItem]> {
        let Load::Loaded(feed) = &self.home.feed else {
            return None;
        };
        feed.sections
            .iter()
            .find(|section| wanted(section) && !section.items().is_empty())
            .map(|section| section.items())
    }

    fn explore_section(&self, wanted: impl Fn(&ExploreSection) -> bool) -> Option<&ExploreSection> {
        match &self.explore {
            Some(Load::Loaded(sections)) => sections.iter().find(|section| wanted(section)),
            _ => None,
        }
    }

    fn home_note<'a>(&self, empty: &'a str) -> Element<'a, Message> {
        tiles::note(match &self.home.feed {
            Load::Loading => "Loading…",
            Load::Failed(_) => "Home didn't load. Try again from Home.",
            Load::Loaded(_) => empty,
        })
    }

    fn explore_note<'a>(&self, empty: &'a str) -> Element<'a, Message> {
        tiles::note(match &self.explore {
            None | Some(Load::Loading) => "Loading…",
            Some(Load::Failed(_)) => "Explore didn't load. Try again from Explore.",
            Some(Load::Loaded(_)) => empty,
        })
    }
}

fn with_subtitles(items: &[YTItem]) -> Vec<(&YTItem, String)> {
    items
        .iter()
        .map(|item| (item, ui::subtitle(item)))
        .collect()
}

/// A picked up tile: solid, over a soft shadow.
/// `shape` one cell wider, narrower, shorter or taller by the arrow `key`.
fn resized(shape: Shape, key: Named) -> Shape {
    let (rows, columns) = shape.spans();
    let (rows, columns) = (rows as f32, columns as f32);
    match key {
        Named::ArrowLeft => Shape::nearest(rows, columns - 1.0),
        Named::ArrowRight => Shape::nearest(rows, columns + 1.0),
        Named::ArrowUp => Shape::nearest(rows - 1.0, columns),
        Named::ArrowDown => Shape::nearest(rows + 1.0, columns),
        _ => shape,
    }
}

/// The outline of an empty place on the board while it is edited.
fn empty_spot<'a>() -> Element<'a, Message> {
    container(Space::new().width(Length::Fill).height(Length::Fill))
        .style(|_| container::Style {
            border: Border::default()
                .rounded(RADIUS)
                .width(1.5)
                .color(theme::pressed()),
            ..container::Style::default()
        })
        .into()
}

/// The button that takes `tile` off the board.
fn remove_button<'a>(tile: Tile) -> button::Button<'a, Message> {
    button(container(ui::icon(crate::lyrics::MINUS, 18.0)).center(32))
        .padding(0)
        .on_press(Message::Board(Msg::Remove(tile)))
        .style(|_, status| button::Style {
            background: Some(Background::Color(if status == button::Status::Hovered {
                theme::CLOSE
            } else {
                theme::pressed()
            })),
            border: Border::default().rounded(theme::PILL),
            ..button::Style::default()
        })
}

fn lifted_back<'a>() -> Element<'a, Message> {
    container(tiles::back())
        .style(|_| container::Style {
            background: Some(Background::Color(Color {
                a: 1.0,
                ..crate::dock::panel_fill()
            })),
            border: Border::default().rounded(RADIUS),
            shadow: iced::Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.4),
                offset: Vector::new(0.0, 8.0),
                blur_radius: 20.0,
            },
            ..container::Style::default()
        })
        .into()
}

/// Adds a tile: a plus and its title.
fn add_chip<'a>(title: &'a str, message: Message) -> Element<'a, Message> {
    let face = row![
        ui::icon(crate::lyrics::PLUS, 16.0).style(|_, _| svg::Style {
            color: Some(theme::text()),
        }),
        text(title)
            .size(14)
            .font(theme::weight(Weight::Medium))
            .wrapping(text::Wrapping::None),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    button(face)
        .padding(Padding::from([7, 16]).left(11))
        .on_press(message)
        .style(|_, status| button::Style {
            background: Some(Background::Color(if status == button::Status::Hovered {
                theme::pressed()
            } else {
                theme::hover()
            })),
            border: Border::default().rounded(theme::PILL),
            text_color: theme::text(),
            ..button::Style::default()
        })
        .into()
}

/// A tile's bottom right corner, to pull.
const CORNER: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 40"><path d="M31 9v7a15 15 0 0 1-15 15H9" fill="none" stroke="#fff" stroke-width="4" stroke-linecap="round"/></svg>"##;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_and_shapes_are_listed_in_their_order() {
        for (index, (tile, ..)) in TILES.iter().enumerate() {
            assert_eq!(*tile as usize, index);
        }
        for (index, (shape, _, (rows, columns))) in SHAPES.iter().enumerate() {
            assert_eq!(*shape as usize, index);
            assert_eq!(Shape::nearest(*rows as f32, *columns as f32), *shape);
        }
        assert_eq!(Shape::nearest(0.2, 7.0), Shape::Wide);
    }

    #[test]
    fn each_tile_takes_the_first_spot_it_fits() {
        let (spots, rows) = pack(&start(), 4);
        assert_eq!(
            spots,
            [(0, 0), (0, 2), (0, 3), (1, 3), (2, 0), (2, 2), (2, 3)]
        );
        assert_eq!(rows, 3);
        // A small tile fills the hole a wide one left.
        let tiles = [
            (Tile::Picks, Shape::Wide),
            (Tile::Queue, Shape::Wide),
            (Tile::Keep, Shape::Small),
        ];
        assert_eq!(pack(&tiles, 3), (vec![(0, 0), (1, 0), (0, 2)], 2));
    }

    /// Nothing overlaps or leaves the board, however it's filled.
    #[test]
    fn tiles_never_overlap() {
        for (room, small) in [
            (Size::new(1232.0, 650.0), false),
            (Size::new(844.0, 396.0), true),
        ] {
            for turn in 0..4 {
                let tiles: Vec<_> = TILES
                    .iter()
                    .enumerate()
                    .map(|(n, (tile, ..))| (*tile, SHAPES[(n * 3 + turn) % 4].0))
                    .collect();
                for count in 0..=tiles.len() {
                    fits_apart(&fitting(&tiles[..count], room, small), room);
                }
            }
        }
    }

    /// Every tile stays in the room, clear of the scrollbar when it scrolls, and off the others.
    fn fits_apart(fit: &Fit, room: Size) {
        assert!(fit.tall <= room.height + 0.5);
        let scrolls = HEAD + fit.height > fit.tall + 0.5;
        for (n, rect) in fit.rects.iter().enumerate() {
            let end = rect.x + rect.width;
            assert!(end <= room.width + 0.5);
            assert!(!scrolls || end <= room.width - tiles::SCROLLBAR + 0.5);
            assert!(rect.y + rect.height <= fit.height + 0.5);
            assert!(
                fit.rects[..n]
                    .iter()
                    .all(|other| other.intersection(rect).is_none())
            );
        }
    }

    #[test]
    fn saving_and_reading_gives_the_same_board() {
        let mut board = Board::default();
        assert_eq!(board.names(), None, "unchanged: nothing to save");
        board.put(Tile::Picks, 2);
        board.remove(Tile::Playing);
        board.shape(Tile::Queue, Shape::Wide);
        let names = board.names().unwrap();
        assert_eq!(Board::saved(Some(&names)).tiles, board.tiles);

        // From another version: unknown and repeated tiles are skipped.
        let names = [
            ("radio", "small"),
            ("queue", "huge"),
            ("keep", "wide"),
            ("keep", "small"),
        ]
        .map(|(tile, shape)| (tile.to_owned(), shape.to_owned()));
        assert_eq!(
            Board::saved(Some(&names)).tiles,
            [(Tile::Keep, Shape::Wide)]
        );
        assert!(
            Board::saved(Some(&[])).tiles.is_empty(),
            "emptied on purpose"
        );
    }

    #[test]
    fn a_tile_goes_after_the_one_ahead_and_before_the_one_behind() {
        let mut board = Board::default();
        board.put(Tile::Picks, 2);
        assert_eq!(board.place(Tile::Picks), Some(2));
        assert_eq!(board.place(Tile::Lyrics), Some(1));
        board.put(Tile::Picks, 0);
        assert_eq!(board.tiles, start());
        board.put(Tile::Genres, 99);
        assert_eq!(board.tiles, start());
    }

    #[test]
    fn removing_the_selected_tile_selects_the_next() {
        let mut board = Board {
            selected: Some(Tile::Genres),
            ..Board::default()
        };
        board.remove(Tile::Genres);
        assert_eq!(board.selected, Some(Tile::Mixes));
        for (tile, _) in start() {
            board.remove(tile);
        }
        assert_eq!((board.tiles.len(), board.selected), (0, None));
    }
}
