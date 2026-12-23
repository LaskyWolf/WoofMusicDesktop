//! Library: Liked Songs, My Top 100 and Downloads on cards with their
//! stickers, then a shelf of covers for each kind. A click opens its page.

pub(crate) mod cover_crop;
#[allow(clippy::module_inception)]
mod library;
mod likes;
pub(crate) mod playlist_edit;

use std::f32::consts::{FRAC_PI_2, PI};
use std::time::Duration;

use crate::design::focus::button;
use iced::font::Weight;
use iced::widget::image::FilterMethod;
use iced::widget::operation::scroll_to;
use iced::widget::{
    Row, Space, column, container, hover, image, pin, row, scrollable, stack, svg, text,
};
use iced::{
    Alignment, Background, Border, Color, ContentFit, Element, Length, Padding, Point, Radians,
    Rectangle, Rotation, Shadow, Size, Task, Vector,
};
use trop::network::models::yt_item::YTItem;
use trop::settings::settings_store::{LibraryLayout, LibrarySort};

use crate::collections::Do;
use crate::downloads::downloads::hint;
use crate::glide::Glide;
use crate::pages::LibraryFilter;
use crate::services::Library;
use crate::shell::{Shortcut, items_of, shortcuts};
use crate::{
    App, Load, Message, Route, Session, collections, downloads, home, icons, pages, search,
    stickers, theme, ui, woof_look,
};

/// Between two covers.
const GAP: f32 = 18.0;
/// The same without the room round each for its hover.
const TILE_GAP: f32 = GAP - 2.0 * ui::TILE_PAD;
/// The covers' side and corners.
const SIDE: f32 = 168.0;
const SMALL_SIDE: f32 = 132.0;
const COVER_RADIUS: f32 = 14.0;
/// Between two shelves, and between a heading and its covers.
const SHELF_GAP: f32 = 30.0 - ui::TILE_PAD;
const HEADING_GAP: f32 = 12.0 - ui::TILE_PAD;
/// Between two rows of an open shelf.
const ROW_SPACE: f32 = 10.0;
/// The least width of an open shelf's rows, when they're a list, and what's
/// between two.
const LIST_ROW: f32 = 300.0;
const LIST_GAP: f32 = 12.0;
const PLAY: f32 = 40.0;

/// The stickers' cards: what's between two, their corners, how far Play is
/// from them, and how much of the sticker's colour they take, then under the
/// pointer.
const CARD_GAP: f32 = 12.0;
const CARD_RADIUS: f32 = 26.0;
const CARD_PLAY: f32 = 18.0;
const CARD_TINTS: [f32; 2] = [0.17, 0.26];
/// A window from this width up has room for all that's on them.
const CARDS_WIDE: f32 = 1400.0;

struct CardSize {
    /// How wide each is, beside the others.
    shares: [f32; 3],
    height: f32,
    sticker: f32,
    label: f32,
    padding: f32,
    /// Between the sticker and its name.
    gap: f32,
}

const CARDS: CardSize = CardSize {
    shares: [1.7, 1.0, 1.0],
    height: 148.0,
    sticker: 100.0,
    label: 17.0,
    padding: 22.0,
    gap: 16.0,
};
const SMALL_CARDS: CardSize = CardSize {
    shares: [1.0; 3],
    height: 108.0,
    sticker: 66.0,
    label: 14.0,
    padding: 14.0,
    gap: 10.0,
};

/// The fan of covers on Liked Songs' card: a cover's side, what shows of it
/// beside the next one, and what's kept free after them, for Play.
const FAN: f32 = 84.0;
const FAN_STEP: f32 = 50.0;
const FAN_END: f32 = 54.0;
/// How far each leans, in degrees.
const FAN_TILTS: [f32; 4] = [-7.0, 4.0, -3.0, 6.0];

/// How long the arrows take to slide a shelf.
const SLIDE_TIME: Duration = Duration::from_millis(420);

#[derive(Clone, Debug)]
pub enum Msg {
    /// Shows all of a shelf's covers at once, or slides them sideways again.
    Open(LibraryFilter),
    Scrolled(LibraryFilter, f32),
    /// Slides a shelf there.
    Slide(LibraryFilter, f32),
    Run(Do, Route),
    Sort(LibrarySort),
}

fn send(msg: Msg) -> Message {
    Message::Library(msg)
}

/// By `LibraryFilter`, where there's one for each.
#[derive(Default)]
pub struct State {
    open: [bool; LibraryFilter::ALL.len()],
    /// How far each shelf is scrolled.
    at: [f32; LibraryFilter::ALL.len()],
    slides: [Option<Glide>; LibraryFilter::ALL.len()],
}

impl State {
    /// Dev aid: WOOF_SHELVES=1 opens every shelf.
    pub fn new() -> Self {
        Self {
            open: [std::env::var("WOOF_SHELVES").is_ok(); LibraryFilter::ALL.len()],
            ..Self::default()
        }
    }

    pub fn moving(&self) -> bool {
        self.slides.iter().any(Option::is_some)
    }

    /// Another page opens: what still scrolls would move that one.
    pub fn stop(&mut self) {
        self.slides = Default::default();
    }

    /// The page starts again from its top.
    pub fn restart(&mut self) {
        *self = Self {
            open: self.open,
            ..Self::default()
        };
    }
}

/// Something in the library, with its subtitle when there's one.
type Saved = (YTItem, String);

fn subtitle_of((item, subtitle): &Saved) -> String {
    if subtitle.is_empty() {
        ui::subtitle(item)
    } else {
        subtitle.clone()
    }
}

struct Shelf<'a> {
    kind: LibraryFilter,
    title: &'static str,
    items: &'a [Saved],
    /// The covers' side.
    side: f32,
    /// How many there are in a row, and each one's width with its padding.
    /// `None` when they slide sideways.
    rows: Option<(usize, f32)>,
}

impl Shelf<'_> {
    /// Between the starts of two covers on a shelf that slides.
    fn step(&self) -> f32 {
        self.side + GAP
    }

    /// How far it can slide.
    fn most(&self, width: f32) -> f32 {
        (self.items.len() as f32 * self.step() - TILE_GAP - width).max(0.0)
    }
}

/// How many `least` wide things, `gap` apart, fit in `width`, and how wide
/// each gets.
fn across(width: f32, least: f32, gap: f32) -> (usize, f32) {
    let columns = ((width + gap) / (least + gap)).floor().max(1.0);
    (columns as usize, (width + gap) / columns - gap)
}

/// Where a shelf goes from `at` with an arrow, by the covers that show whole.
fn slide(at: f32, step: f32, width: f32, most: f32, forward: bool) -> f32 {
    let by = (width / step).floor().max(1.0) * step;
    (at + if forward { by } else { -by }).clamp(0.0, most)
}

fn scroll_id(kind: LibraryFilter) -> &'static str {
    match kind {
        LibraryFilter::Playlists => "library-playlists",
        LibraryFilter::Albums => "library-albums",
        LibraryFilter::Artists => "library-artists",
        LibraryFilter::Podcasts => "library-podcasts",
    }
}

fn scroll_shelf_to(kind: LibraryFilter, x: f32) -> Task<Message> {
    scroll_to(scroll_id(kind), scrollable::AbsoluteOffset { x, y: 0.0 })
}

impl App {
    pub(crate) fn update_library(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            Msg::Open(kind) => {
                let open = &mut self.shelves.open[kind as usize];
                *open = !*open;
                self.shelves.slides[kind as usize] = None;
                self.place_shelves()
            }
            Msg::Scrolled(kind, at) => {
                if self.shelves.slides[kind as usize].is_none() {
                    self.shelves.at[kind as usize] = at;
                }
                Task::none()
            }
            Msg::Slide(kind, to) => {
                let index = kind as usize;
                let from = Glide::at(self.shelves.at[index]);
                let slide = self.shelves.slides[index].get_or_insert(from);
                slide.go(to, SLIDE_TIME);
                Task::none()
            }
            Msg::Run(what, route) => self.run_page(what, route),
            Msg::Sort(sort) => {
                let mut prefs = self.settings.prefs.clone();
                prefs.library_sort = sort;
                let saved = self.settings.change(prefs, &self.services);
                self.shelves.restart();
                Task::batch([saved, self.reload_library(), self.place_shelves()])
            }
        }
    }

    pub(crate) fn library_frame(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        for (kind, _) in LibraryFilter::ALL {
            let slide = &mut self.shelves.slides[kind as usize];
            if let Some(glide) = *slide {
                let at = glide.value();
                self.shelves.at[kind as usize] = at;
                slide.take_if(|glide| !glide.moving());
                tasks.push(scroll_shelf_to(kind, at));
            }
        }
        Task::batch(tasks)
    }

    /// Scrolls the shelves to where they were. Their places on the page have
    /// changed, and iced keeps a scroll area's offset by its place.
    pub(crate) fn place_shelves(&self) -> Task<Message> {
        Task::batch(
            LibraryFilter::ALL
                .map(|(kind, _)| scroll_shelf_to(kind, self.shelves.at[kind as usize])),
        )
    }

    /// What the page shows: the kind picked at the top, or a shelf for each.
    fn library_shelves(&self) -> Vec<Shelf<'_>> {
        let Some(Load::Loaded(library)) = &self.library else {
            return Vec::new();
        };
        let picked = (self.library_filter).filter(|picked| !items_of(library, *picked).is_empty());
        let side = if self.dock().small { SMALL_SIDE } else { SIDE };
        let is_list = self.settings.prefs.library_layout == LibraryLayout::List;
        let width = self.shelf_width();
        LibraryFilter::ALL
            .into_iter()
            .filter(|(kind, _)| picked.is_none_or(|picked| picked == *kind))
            .filter_map(|(kind, title)| {
                let items = items_of(library, kind);
                let open = picked.is_some() || self.shelves.open[kind as usize];
                let rows = open.then(|| {
                    if is_list {
                        across(width, LIST_ROW, LIST_GAP)
                    } else {
                        across(width, side + 2.0 * ui::TILE_PAD, TILE_GAP)
                    }
                });
                (!items.is_empty()).then_some(Shelf {
                    kind,
                    title,
                    items,
                    side,
                    rows,
                })
            })
            .collect()
    }

    /// A guest sees the shortcuts and how to sign in.
    pub(crate) fn library_page(&self) -> Element<'_, Message> {
        let library = match &self.library {
            Some(Load::Loaded(library)) => library,
            Some(Load::Failed(error)) => return ui::status(Some(error), Message::Retry),
            _ => return ui::status(None, Message::Retry),
        };
        if !matches!(self.session, Session::SignedIn(_)) {
            let sign_in = pages::sign_in(
                matches!(self.session, Session::SigningIn),
                &self.cookie_header,
                self.sign_in_error.as_deref(),
            );
            return row![self.side_shortcuts(library), sign_in].into();
        }
        let is_empty =
            (LibraryFilter::ALL.into_iter()).all(|(kind, _)| items_of(library, kind).is_empty());
        let shelves = self.library_shelves();
        let mut page = column![].spacing(SHELF_GAP);
        page = page.push(downloads::downloads::library_card());
        page = page.push(self.library_cards(library));
        page = page.extend(shelves.into_iter().map(|shelf| self.library_shelf(shelf)));
        if is_empty {
            let (title, line) = if self.syncing {
                ("Syncing your library…", "It shows up here once it's done.")
            } else {
                (
                    "Your library is empty",
                    "Saved playlists, albums and artists show up here.",
                )
            };
            let empty = woof_look::empty(woof_look::Page::Library, title, line, None);
            page = page.push(container(empty).center_x(Length::Fill));
        }
        ui::scroll_page(vec![page.into()])
    }

    /// The stickers' cards.
    fn library_cards<'a>(&'a self, library: &'a Library) -> Element<'a, Message> {
        let size = if self.dock().small {
            &SMALL_CARDS
        } else {
            &CARDS
        };
        let shares: f32 = size.shares.iter().sum();
        let gaps = CARD_GAP * (size.shares.len() - 1) as f32;
        let share = (self.page_width() - gaps) / shares;
        let cards = (shortcuts(library).into_iter().zip(size.shares))
            .map(|(card, part)| self.library_card(card, size, share * part));
        // The room a cover has round it, so the same is left below.
        container(Row::with_children(cards).spacing(CARD_GAP))
            .padding(Padding::ZERO.bottom(ui::TILE_PAD))
            .into()
    }

    /// A sticker with its name, the first covers when they're Liked Songs',
    /// and Play.
    fn library_card<'a>(
        &'a self,
        card: Shortcut<'a>,
        size: &CardSize,
        width: f32,
    ) -> Element<'a, Message> {
        let wide = self.window.width >= CARDS_WIDE;
        let is_liked = card.route == Route::LikedSongs;
        let sticker = woof_look::overhang(
            stickers::sticker(card.art, size.sticker, card.tilt),
            size.sticker * (stickers::ROOM - 1.0) / 2.0,
        );
        let room = width - 2.0 * size.padding - size.sticker - size.gap;
        let words = column![
            woof_look::sticker_label(card.title, Color::WHITE, size.label, 0.0, room, 1.0),
            container(
                text(card.subtitle)
                    .size(13)
                    .color(theme::text().scale_alpha(0.78))
                    .wrapping(text::Wrapping::None),
            )
            .padding(Padding::ZERO.left(2)),
        ]
        .spacing(7);
        let content = row![sticker, words]
            .spacing(size.gap)
            .align_y(Alignment::Center);
        let content = container(content)
            .padding([0.0, size.padding])
            .width(width)
            .center_y(size.height);

        let small = self.dock().small;
        let mut layers = stack![content];
        if is_liked && !small {
            layers = layers.extend(self.fan(card.urls, size, width, wide));
        }
        let route = card.route;
        let play = card.has_songs && !small && (is_liked || wide);
        let play = play.then(|| {
            let play = send(Msg::Run(Do::Play, route.clone()));
            pin(circle(icons::PLAY, PLAY, true, play))
                .x(width - PLAY - CARD_PLAY)
                .y(size.height - PLAY - CARD_PLAY)
        });
        let [fill, under] =
            CARD_TINTS.map(|amount| woof_look::blend(theme::menu(), card.tint, amount));
        let card = button(layers)
            .padding(0)
            .on_press(Message::Navigate(route))
            .style(card_style(fill, under));
        stack![card].push(play).into()
    }

    /// Liked Songs' first covers fanned out at the card's end, with their shadows.
    fn fan<'a>(
        &'a self,
        urls: &[String],
        size: &CardSize,
        width: f32,
        wide: bool,
    ) -> Vec<Element<'a, Message>> {
        let count = if wide { FAN_TILTS.len() } else { 2 };
        let covers = &urls[..urls.len().min(count)];
        let end = width - size.padding - FAN_END;
        let start = end - FAN - FAN_STEP * covers.len().saturating_sub(1) as f32;
        covers
            .iter()
            .zip(FAN_TILTS)
            .enumerate()
            .flat_map(|(index, (url, tilt))| {
                let x = start + FAN_STEP * index as f32;
                let at = Point::new(x, (size.height - FAN) / 2.0);
                self.fan_cover(url, at, tilt.to_radians())
            })
            .collect()
    }

    /// A cover turned by `tilt` radians with its corner at `at`, over its
    /// shadow.
    fn fan_cover<'a>(&'a self, url: &str, at: Point, tilt: f32) -> [Element<'a, Message>; 2] {
        /// How much smaller the shadow, which isn't turned, is on each side:
        /// the cover's corners hide it.
        const INSET: f32 = 5.0;
        let place = Rectangle::new(at, Size::new(FAN, FAN));
        let shadow = container(Space::new())
            .width(FAN - 2.0 * INSET)
            .height(FAN - 2.0 * INSET)
            .style(|_| container::Style {
                border: Border::default().rounded(COVER_RADIUS),
                shadow: Shadow {
                    color: Color::BLACK.scale_alpha(0.33),
                    offset: Vector::new(0.0, 5.0),
                    blur_radius: 14.0,
                },
                ..container::Style::default()
            });
        let (picture, filter) = match self.covers.get(url) {
            Some(cover) => (cover, FilterMethod::Linear),
            None => (&home::plain()[1], FilterMethod::Nearest),
        };
        // iced cuts a turned picture off at its own edges.
        let room = home::turned(place, tilt);
        let picture = image(picture.clone())
            .width(room.width)
            .height(room.height)
            .content_fit(ContentFit::Cover)
            .filter_method(filter)
            .border_radius(COVER_RADIUS)
            .rotation(Rotation::Solid(Radians(tilt)));
        [
            pin(shadow).x(at.x + INSET).y(at.y + INSET).into(),
            pin(picture).x(room.x).y(room.y).into(),
        ]
    }

    fn library_shelf<'a>(&'a self, shelf: Shelf<'a>) -> Element<'a, Message> {
        let heading = self.heading(&shelf);
        let Shelf {
            kind,
            items,
            side,
            rows,
            ..
        } = shelf;
        let past_sides = Padding::ZERO.horizontal(-ui::TILE_PAD);
        let mut content = column![heading];
        let Some((columns, width)) = rows else {
            let tiles = items.iter().map(|saved| self.tile(saved, side));
            let tiles = scrollable(Row::with_children(tiles).spacing(TILE_GAP))
                .id(scroll_id(kind))
                .direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::hidden(),
                ))
                .on_scroll(move |view| send(Msg::Scrolled(kind, view.absolute_offset().x)))
                .width(Length::Fill);
            return content
                .push(
                    container(crate::design::drag::drag(tiles))
                        .padding(past_sides.top(HEADING_GAP)),
                )
                .into();
        };
        let is_list = self.settings.prefs.library_layout == LibraryLayout::List;
        for (index, items) in items.chunks(columns).enumerate() {
            let cells = items.iter().map(|saved| {
                if is_list {
                    self.line(saved, width)
                } else {
                    self.tile(saved, width - 2.0 * ui::TILE_PAD)
                }
            });
            let (across, down) = if is_list {
                (LIST_GAP, 0.0)
            } else {
                (TILE_GAP, ROW_SPACE)
            };
            let top = if index == 0 { HEADING_GAP } else { down };
            content = content.push(
                container(Row::with_children(cells).spacing(across)).padding(past_sides.top(top)),
            );
        }
        content.into()
    }

    /// The shelf's name, which opens it, and the
    /// arrows that slide it.
    fn heading<'a>(&self, shelf: &Shelf<'_>) -> Element<'a, Message> {
        let kind = shelf.kind;
        let mut name = row![
            ui::section_title(shelf.title),
            text(shelf.items.len().to_string())
                .size(15)
                .font(theme::weight(Weight::Medium))
                .color(theme::secondary()),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        // The kind picked at the top is always open.
        let opens = self.library_filter != Some(kind);
        if opens {
            let turn = if shelf.rows.is_some() { FRAC_PI_2 } else { 0.0 };
            name = name.push(
                ui::icon(search::icons::CHEVRON_RIGHT, 15.0)
                    .rotation(turn)
                    .style(|_, _| svg::Style {
                        color: Some(theme::secondary()),
                    }),
            );
        }
        let name = ui::clickable(name, opens.then(|| send(Msg::Open(kind))), ui::TILE_PAD);
        let name = container(name).padding(Padding::ZERO.left(-ui::TILE_PAD));
        let mut heading = row![name, Space::new().width(Length::Fill)]
            .spacing(4)
            .align_y(Alignment::Center);
        let width = self.shelf_width();
        let most = shelf.most(width);
        if shelf.rows.is_none() && most > 0.0 {
            let state = &self.shelves;
            let slides = state.slides[kind as usize];
            // Where it's going: a second click goes on from there.
            let at = slides.map_or(state.at[kind as usize], |slide| slide.target());
            let arrow = |turn, forward| {
                let to = slide(at, shelf.step(), width, most, forward);
                // Closer than a pixel is there.
                let press = ((to - at).abs() >= 1.0).then(|| send(Msg::Slide(kind, to)));
                home::arrow(turn, press)
            };
            heading = heading
                .push(Space::new().width(6))
                .push(hint(arrow(0.0, false), format!("Earlier {}", shelf.title)))
                .push(hint(arrow(PI, true), format!("More {}", shelf.title)));
        }
        heading.into()
    }

    /// A cover with its name below. Its Play button shows under the pointer.
    fn tile<'a>(&'a self, saved: &'a Saved, side: f32) -> Element<'a, Message> {
        const PLAY_INSET: f32 = 8.0;
        let (item, _) = saved;
        let is_playlist = matches!(item, YTItem::Playlist(_));
        let lifted = if is_playlist { ui::PLAYLIST_LIFT } else { 0.0 };
        let radius = if matches!(item, YTItem::Artist(_)) {
            side / 2.0
        } else {
            COVER_RADIUS
        };
        let cover = ui::cover(&self.covers, item.thumbnail_url(), side, radius);
        let cover = ui::marked(cover, side, ui::is_saved(item), false);
        let words =
            container(words(item.title(), &subtitle_of(saved), side)).padding(Padding::ZERO.top(4));
        let mut layers = stack![Space::new().width(side).height(side + lifted)];
        if is_playlist {
            layers = layers.push(ui::playlist_edges(
                side,
                ui::EDGE_STEP,
                ui::EDGE_INSET,
                COVER_RADIUS,
            ));
        }
        let layers = layers.push(container(cover).padding(Padding::ZERO.top(lifted)));
        let route = collections::route_of(item);
        let press = route.clone().map(Message::Navigate);
        let tile = ui::clickable(column![layers, words].width(side), press, ui::TILE_PAD);
        let play = route.map(|route| {
            let at = ui::TILE_PAD + side - PLAY - PLAY_INSET;
            pin(circle(
                icons::PLAY,
                PLAY,
                true,
                send(Msg::Run(Do::Play, route)),
            ))
            .x(at)
            .y(at + lifted)
        });
        let tile = match play {
            Some(play) => hover(tile, play),
            None => tile,
        };
        ui::item_menu(item, tile)
    }

    /// A row of an open shelf, when Library Layout is List.
    fn line<'a>(&'a self, saved: &'a Saved, width: f32) -> Element<'a, Message> {
        let (item, _) = saved;
        let press = collections::route_of(item).map(Message::Navigate);
        ui::media_row(&self.covers, item, &subtitle_of(saved), press, false, width)
    }

    /// Width of the rows of covers. The room round each for its hover goes
    /// past the page's sides, so the covers line up with the cards.
    fn shelf_width(&self) -> f32 {
        self.page_width() + 2.0 * ui::TILE_PAD
    }
}

/// The title and the line under it.
fn words<'a>(title: &str, subtitle: &str, width: f32) -> Element<'a, Message> {
    column![
        text(ui::fit(title, width, 14.0))
            .size(14)
            .font(theme::weight(Weight::Medium))
            .wrapping(text::Wrapping::None),
        text(ui::fit(subtitle, width, 13.0))
            .size(13)
            .color(theme::secondary())
            .wrapping(text::Wrapping::None),
    ]
    .spacing(4)
    .width(width)
    .clip(true)
    .into()
}

/// A round button: in the accent, or a wash of the text's colour.
fn circle<'a>(
    glyph: &'static [u8],
    side: f32,
    is_accent: bool,
    message: Message,
) -> Element<'a, Message> {
    let glyph = ui::icon(glyph, (side * 0.46).round()).style(move |_, _| svg::Style {
        color: Some(if is_accent {
            theme::on_accent()
        } else {
            theme::text()
        }),
    });
    button(container(glyph).center(side))
        .padding(0)
        .on_press(message)
        .style(move |_, status| {
            let under = !matches!(status, button::Status::Active);
            let fill = match (is_accent, under) {
                (true, false) => theme::accent(),
                (true, true) => theme::accent_hover(),
                (false, false) => theme::text().scale_alpha(0.12),
                (false, true) => theme::text().scale_alpha(0.22),
            };
            button::Style {
                background: Some(Background::Color(fill)),
                border: Border::default().rounded(theme::PILL),
                ..button::Style::default()
            }
        })
        .into()
}

/// A library card's tint, `under` while hovered or pressed.
fn card_style(fill: Color, under: Color) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| button::Style {
        background: Some(Background::Color(if status != button::Status::Active {
            under
        } else {
            fill
        })),
        border: Border::default().rounded(CARD_RADIUS),
        text_color: theme::text(),
        ..button::Style::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_fill_an_open_shelf() {
        // Two fit exactly, and the third doesn't.
        assert_eq!(across(210.0, 100.0, 10.0), (2, 100.0));
        assert_eq!(across(319.0, 100.0, 10.0), (2, 154.5));
        // There's always one.
        assert_eq!(across(50.0, 100.0, 10.0), (1, 50.0));
    }

    #[test]
    fn the_arrows_go_by_whole_covers_and_stop_at_the_ends() {
        let forward = slide(0.0, 100.0, 350.0, 500.0, true);
        assert_eq!(forward, 300.0);
        assert_eq!(slide(forward, 100.0, 350.0, 500.0, true), 500.0);
        assert_eq!(slide(forward, 100.0, 350.0, 500.0, false), 0.0);
        // A cover wider than the shelf still moves on.
        assert_eq!(slide(0.0, 100.0, 50.0, 500.0, true), 100.0);
    }
}
