//! What the board and Search are made of: a titled tile, and the covers,
//! rows and coloured cards that fill one.

use std::sync::Arc;

use crate::design::focus::button;
use iced::font::Weight;
use iced::widget::{Column, Row, Space, column, container, row, scrollable, stack, text};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding, Size};
use trop::network::models::yt_item::{SongItem, YTItem};

use crate::ui::{self, Covers};
use crate::{Message, search, theme};

pub const RADIUS: f32 = 22.0;
/// Space between tiles.
pub const GAP: f32 = 12.0;
/// Space inside a tile, beside and under its contents.
const PAD: f32 = 14.0;
/// Space between covers and cards.
const INNER: f32 = 10.0;
/// The least a cover shrinks to make room for another row.
const COVER: f32 = 100.0;
/// A cover's title and detail under it, or the title alone in a low tile.
const CAPTION: f32 = 44.0;
const TITLE: f32 = 26.0;
/// Below this a cover keeps only its title.
const LOW: f32 = 132.0;
/// A line's cover, and how many lines a list shows at most.
const LINE_COVER: f32 = 44.0;
pub const LINES: usize = 30;

/// Height of a tile's heading.
pub fn heading(small: bool) -> f32 {
    if small { 38.0 } else { 44.0 }
}

/// A tile's fill.
pub fn back<'a>() -> Element<'a, Message> {
    container(Space::new())
        .width(Length::Fill)
        .height(Length::Fill)
        .style(|_| crate::dock::fill(theme::hover(), RADIUS))
        .into()
}

/// A tile's title over its contents, `size` big. `open`: where a click on
/// the title leads. `body` gets the room it has.
pub fn contents<'a>(
    title: impl text::IntoFragment<'a>,
    size: Size,
    small: bool,
    open: Option<Message>,
    body: impl FnOnce(Size) -> Element<'a, Message>,
) -> Element<'a, Message> {
    let head = heading(small);
    let area = Size::new(
        (size.width - 2.0 * PAD).max(0.0),
        (size.height - head - PAD).max(0.0),
    );
    let mut words = row![
        text(title)
            .size(if small { 15 } else { 16 })
            .font(theme::weight(Weight::Bold))
            .wrapping(text::Wrapping::None)
    ]
    .spacing(2)
    .align_y(Alignment::Center);
    if open.is_some() {
        words = words.push(ui::icon(search::icons::CHEVRON_RIGHT, 16.0).style(|_, _| {
            iced::widget::svg::Style {
                color: Some(theme::secondary()),
            }
        }));
    }
    let opens = open.is_some();
    let head = button(words)
        .padding([5, 8])
        .on_press_maybe(open)
        .style(move |_, status| button::Style {
            background: (opens && status == button::Status::Hovered)
                .then_some(Background::Color(theme::hover())),
            border: Border::default().rounded(theme::PILL),
            text_color: theme::text(),
            ..button::Style::default()
        });
    column![
        container(head)
            .padding(Padding::ZERO.left(PAD - 8.0))
            .center_y(heading(small))
            .clip(true),
        container(
            container(body(area))
                .width(area.width)
                .height(area.height)
                .clip(true)
        )
        .padding(Padding::ZERO.left(PAD)),
    ]
    .width(size.width)
    .height(size.height)
    .into()
}

/// A whole tile.
pub fn tile<'a>(
    title: impl text::IntoFragment<'a>,
    size: Size,
    small: bool,
    open: Option<Message>,
    body: impl FnOnce(Size) -> Element<'a, Message>,
) -> Element<'a, Message> {
    stack![back(), contents(title, size, small, open, body)]
        .width(size.width)
        .height(size.height)
        .into()
}

/// A line in the middle of a tile with nothing else to show.
pub fn note<'a>(line: impl text::IntoFragment<'a>) -> Element<'a, Message> {
    container(
        text(line)
            .size(14)
            .color(theme::secondary())
            .align_x(Alignment::Center),
    )
    .center(Length::Fill)
    .into()
}

/// How many of `count` squares go across and down `area`, and their side,
/// with `caption` px under each: as many rows as `count` reaches, and the
/// columns that leave the thinner strip of it empty.
fn squares(area: Size, caption: f32, count: usize) -> (usize, usize, f32) {
    let mut down = ((area.height + INNER) / (COVER + caption + INNER))
        .floor()
        .max(1.0);
    loop {
        let tall = ((area.height - INNER * (down - 1.0)) / down - caption).max(1.0);
        let fit = (area.width + INNER) / (tall + INNER);
        let side = |across: f32| {
            ((area.width - INNER * (across - 1.0)) / across)
                .min(tall)
                .max(1.0)
        };
        let (fewer, more) = (fit.floor().max(1.0), fit.ceil().max(1.0));
        let beside = area.width - fewer * (tall + INNER) + INNER;
        let under = down * (tall - side(more));
        let across = if beside < under { fewer } else { more };
        if down == 1.0 || count as f32 > across * (down - 1.0) {
            return (across as usize, down as usize, side(across));
        }
        down -= 1.0;
    }
}

/// How many cards at least `least` big fit across and down `area`, at most
/// `count` in all, and the size that fills it.
fn cells(area: Size, least: Size, count: usize) -> (usize, usize, Size) {
    let fit = |room: f32, one: f32| ((room + INNER) / (one + INNER)).floor().max(1.0);
    let across = fit(area.width, least.width).min(count.max(1) as f32);
    let needed = (count as f32 / across).ceil().max(1.0);
    let down = fit(area.height, least.height).min(needed);
    let share = |room: f32, n: f32| ((room - INNER * (n - 1.0)) / n).max(1.0);
    let size = Size::new(
        share(area.width, across),
        // A card or two in a tall tile don't stretch down all of it.
        share(area.height, down).min(2.0 * least.height),
    );
    (across as usize, down as usize, size)
}

/// `cards` in lines of `across`.
fn grid<'a>(cards: Vec<Element<'a, Message>>, across: usize) -> Element<'a, Message> {
    let mut cards = cards.into_iter();
    let mut lines = Column::new().spacing(INNER);
    loop {
        let line: Vec<_> = cards.by_ref().take(across).collect();
        if line.is_empty() {
            return lines.into();
        }
        lines = lines.push(Row::with_children(line).spacing(INNER));
    }
}

/// As many of `items` as fit `area`, as covers with their titles. `open`:
/// what a click on one does, given the songs among them.
pub fn covers<'a>(
    covers: &'a Covers,
    items: Vec<(&'a YTItem, String)>,
    area: Size,
    open: impl Fn(&YTItem, &Arc<Vec<SongItem>>) -> Option<Message>,
) -> Element<'a, Message> {
    let caption = if area.height < LOW { TITLE } else { CAPTION };
    let (across, down, side) = squares(area, caption, items.len());
    let items: Vec<_> = items.into_iter().take(across * down).collect();
    let songs = Arc::new(
        items
            .iter()
            .filter_map(|(item, _)| match item {
                YTItem::Song(song) => Some(song.clone()),
                _ => None,
            })
            .collect::<Vec<SongItem>>(),
    );
    let cards = items
        .into_iter()
        .map(|(item, detail)| {
            let radius = if matches!(item, YTItem::Artist(_)) {
                side / 2.0
            } else {
                ui::CARD_RADIUS
            };
            let mut card = column![
                ui::cover(covers, item.thumbnail_url(), side, radius),
                Space::new().height(4),
                text(ui::fit(item.title(), side, 13.0))
                    .size(13)
                    .font(theme::weight(Weight::Medium))
                    .wrapping(text::Wrapping::None),
            ]
            .width(side);
            if caption == CAPTION {
                card = card.push(
                    text(ui::fit(&detail, side, 12.0))
                        .size(12)
                        .color(theme::secondary())
                        .wrapping(text::Wrapping::None),
                );
            }
            let opens = open(item, &songs);
            ui::item_menu(
                item,
                ui::clickable(
                    container(card).height(side + caption).clip(true),
                    opens,
                    0.0,
                ),
            )
        })
        .collect();
    grid(cards, across)
}

/// As many picture cards as fit `area`: `card(index, side)` draws each.
pub fn pictures<'a>(
    count: usize,
    area: Size,
    card: impl Fn(usize, f32) -> Element<'a, Message>,
) -> Element<'a, Message> {
    let (across, down, side) = squares(area, 0.0, count);
    let cards = (0..count.min(across * down))
        .map(|index| card(index, side))
        .collect();
    grid(cards, across)
}

/// A coloured card: a genre, or a mix with a cover.
pub struct Card<'a> {
    pub title: String,
    pub detail: String,
    pub color: Color,
    pub cover: Option<&'a str>,
    pub message: Message,
}

/// The least a genre's card shrinks to, and one with a cover.
pub const GENRE_CARD: Size = Size::new(130.0, 52.0);
pub const WIDE_CARD: Size = Size::new(180.0, 56.0);

/// As many of `cards` as fit `area`, each at least `least` big.
pub fn cards<'a>(
    covers: &'a Covers,
    cards: Vec<Card<'a>>,
    area: Size,
    least: Size,
) -> Element<'a, Message> {
    let (across, down, size) = cells(area, least, cards.len());
    let cards = cards.into_iter().take(across * down);
    grid(
        cards.map(|found| card(covers, found, size)).collect(),
        across,
    )
}

pub fn card<'a>(covers: &'a Covers, card: Card<'a>, size: Size) -> Element<'a, Message> {
    let color = under_white(card.color);
    let side = (size.height - 16.0).min(size.width * 0.4);
    let taken = if card.cover.is_some() {
        side + 16.0
    } else {
        12.0
    };
    let room = (size.width - 12.0 - taken).max(0.0);
    let mut words = column![
        text(ui::fit(&card.title, room, 15.0))
            .size(15)
            .font(theme::weight(Weight::Bold))
            .wrapping(text::Wrapping::None)
    ]
    .spacing(1);
    if !card.detail.is_empty() && size.height >= 48.0 {
        words = words.push(
            text(ui::fit(&card.detail, room, 12.0))
                .size(12)
                .wrapping(text::Wrapping::None),
        );
    }
    let mut layers = stack![
        Space::new().width(size.width).height(size.height),
        container(words)
            .padding(Padding::ZERO.left(12.0))
            .center_y(size.height),
    ];
    if let Some(url) = card.cover {
        layers = layers.push(
            container(ui::cover(covers, Some(url), side, 8.0))
                .padding(8)
                .align_right(size.width)
                .center_y(size.height),
        );
    }
    button(layers)
        .padding(0)
        .on_press(card.message)
        .style(move |_, status| button::Style {
            background: Some(Background::Color(if status == button::Status::Hovered {
                // Darker, so the white title stays readable.
                mix(color, Color::BLACK, 0.2)
            } else {
                color
            })),
            border: Border::default().rounded(14),
            text_color: Color::WHITE,
            ..button::Style::default()
        })
        .into()
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    Color::from_rgb(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
    )
}

/// `color`, as dark as white text on it needs.
pub fn under_white(color: Color) -> Color {
    readable_on(color, Color::WHITE)
}

/// `color`, as dark as it needs to be on the lighter `paper`, or under text
/// of that colour: a contrast of 4.5 to 1.
pub fn readable_on(color: Color, paper: Color) -> Color {
    let most = (paper.relative_luminance() + 0.05) / 4.5 - 0.05;
    (0..10)
        .map(|step| mix(color, Color::BLACK, step as f32 / 10.0))
        .find(|color| color.relative_luminance() <= most)
        .unwrap_or(Color::BLACK)
}

/// `lines`, scrolling.
pub fn list<'a>(lines: impl IntoIterator<Item = Element<'a, Message>>) -> Element<'a, Message> {
    scrollable(
        // Clear of the scrollbar.
        Column::with_children(lines).padding(Padding::ZERO.right(SCROLLBAR)),
    )
    .direction(theme::no_scrollbar())
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// The room a list's scrollbar takes beside its lines.
pub const SCROLLBAR: f32 = 14.0;

/// `songs` as rows, `width` wide.
pub fn songs<'a>(
    covers: &'a Covers,
    songs: &Arc<Vec<SongItem>>,
    playing: Option<&str>,
    width: f32,
    with_radio: bool,
) -> Element<'a, Message> {
    list(songs.iter().take(LINES).enumerate().map(|(index, song)| {
        let end = if song.duration > 0 {
            ui::clock(song.duration as f64)
        } else {
            String::new()
        };
        ui::song_line(
            covers,
            songs,
            index,
            playing == Some(song.video_id.as_str()),
            end,
            width - SCROLLBAR,
            with_radio,
        )
    }))
}

/// A picture beside a title and a detail.
pub fn line<'a>(
    picture: Element<'a, Message>,
    title: &str,
    detail: &str,
    width: f32,
    message: Option<Message>,
) -> Element<'a, Message> {
    let room = (width - LINE_COVER - 12.0 - 16.0).max(0.0);
    let mut words = column![
        text(ui::fit(title, room, 14.0))
            .size(14)
            .font(theme::weight(Weight::Medium))
            .wrapping(text::Wrapping::None)
    ]
    .spacing(2);
    if !detail.is_empty() {
        words = words.push(
            text(ui::fit(detail, room, 13.0))
                .size(13)
                .color(theme::secondary())
                .wrapping(text::Wrapping::None),
        );
    }
    let content = row![picture, words.width(Length::Fill)]
        .spacing(12)
        .align_y(Alignment::Center);
    ui::clickable(container(content).padding([4, 8]), message, 0.0)
}

/// An item as a line.
pub fn item<'a>(covers: &'a Covers, item: &'a YTItem, width: f32) -> Element<'a, Message> {
    let radius = if matches!(item, YTItem::Artist(_)) {
        LINE_COVER / 2.0
    } else {
        8.0
    };
    ui::item_menu(
        item,
        line(
            ui::cover(covers, item.thumbnail_url(), LINE_COVER, radius),
            item.title(),
            &ui::subtitle(item),
            width,
            ui::open(item, &Arc::default()),
        ),
    )
}

/// A picture for `line`.
pub fn picture<'a>(covers: &'a Covers, url: Option<&str>) -> Element<'a, Message> {
    ui::cover(covers, url, LINE_COVER, 8.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_and_cards_stay_inside_their_tile() {
        for width in (150..1400).step_by(37) {
            for height in (70..700).step_by(23) {
                let area = Size::new(width as f32, height as f32);
                let total = |n: usize, one: f32| n as f32 * (one + INNER) - INNER;
                for (caption, count) in [(0.0, 18), (TITLE, 3), (CAPTION, 0), (CAPTION, 40)] {
                    let (across, down, side) = squares(area, caption, count);
                    assert!(total(across, side) <= area.width + 0.5, "{area:?}");
                    assert!(
                        total(down, side + caption) <= area.height + 0.5,
                        "{area:?} {caption}"
                    );
                    // No row is left empty.
                    assert!(down == 1 || count > across * (down - 1), "{area:?} {count}");
                }
                for count in [1, 2, 5, 40] {
                    let (across, down, size) = cells(area, Size::new(130.0, 52.0), count);
                    assert!(total(across, size.width) <= area.width + 0.5, "{area:?}");
                    assert!(total(down, size.height) <= area.height + 0.5, "{area:?}");
                }
            }
        }
    }

    #[test]
    fn white_is_readable_on_every_card() {
        for color in [
            Color::WHITE,
            Color::from_rgb8(0xFF, 0xD6, 0x00),
            Color::from_rgb8(0x2F, 0x6F, 0xDB),
            Color::BLACK,
        ] {
            let contrast = 1.05 / (under_white(color).relative_luminance() + 0.05);
            assert!(contrast >= 4.49, "{color:?}: {contrast}");
        }
        // Dark enough already: left alone.
        let blue = Color::from_rgb8(0x20, 0x30, 0x80);
        assert_eq!(under_white(blue), blue);
    }
}
