//! Now Playing (the big cover over its colours, the lyrics beside it) and the queue panel.

use std::f32::consts::PI;
use std::sync::Arc;

use iced::font::Weight;
use iced::gradient::Linear;
use iced::widget::{
    Column, Space, button, column, container, image, mouse_area, progress_bar, rich_text, row,
    scrollable, text,
};
use iced::{
    Alignment, Background, Border, Color, Element, Gradient, Length, Padding, Point, Radians,
    Rectangle, Shadow, Size, Vector,
};
use trop::networking::models::yt_item::SongItem;
use trop::settings::settings_store::{LyricsAlignment, PlayerBackgroundStyle, SettingsStore};
use trop::utilities::ui_image_color_extraction::{FALLBACK_COLORS, Rgb, darkened};

use crate::services::{Artwork, Lyrics};
use crate::ui::{self, Covers};
use crate::{Load, Message, Route, theme, title_bar, virtual_list};

pub const QUEUE_SCROLL: &str = "queue";
/// A queue row's width beside its text: padding, cover, gaps, the length and the grip.
const QUEUE_CHROME: f32 = 168.0;
const GRIP_WIDTH: f32 = 28.0;

/// A song dragged by its grip in the queue panel (Swift `QueueView.onMove`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueueDrag {
    pub from: usize,
    /// Where it would land, in the queue before the move.
    pub to: usize,
}

impl QueueDrag {
    /// The song shown at row `row` while the dragged one sits at `to`.
    pub fn song_at(&self, row: usize) -> usize {
        let (from, to) = (self.from, self.to);
        if row == to {
            from
        } else if from < to && (from..to).contains(&row) {
            row + 1
        } else if from > to && (to + 1..=from).contains(&row) {
            row - 1
        } else {
            row
        }
    }

    /// The row under `y`, measured from the top of the list.
    pub fn row_at(y: f32, state: &virtual_list::State, len: usize) -> usize {
        let row = ((y + state.offset_y) / ui::TRACK_ROW).max(0.0) as usize;
        row.min(len.saturating_sub(1))
    }
}

/// Room the title, artists and album take under the cover.
pub(crate) const INFO_HEIGHT: f32 = 120.0;
pub(crate) const MAX_COVER: f32 = 640.0;
pub(crate) const COVER_RADIUS: f32 = 18.0;
/// The current lyric line sits two fifths down the lyrics column.
const LINES_ABOVE: u16 = 2;
const LINES_BELOW: u16 = 3;

/// Swift `FullPlayerView` background: the cover's two colours, darkened until
/// white text reads on them, top to bottom, with a glow of the first one at
/// the top. `None` while the artwork loads: Swift's fallback pair. `Solid`
/// fills with the first colour alone.
/// `radius` rounds it while the bar grows into the player.
pub fn background<'a>(
    artwork: Option<&Artwork>,
    style: PlayerBackgroundStyle,
    radius: f32,
) -> Element<'a, Message> {
    let [top, bottom] = artwork.map_or(FALLBACK_COLORS, |artwork| artwork.colors);
    let (top, bottom) = (readable(top), readable(bottom));
    if style == PlayerBackgroundStyle::Solid {
        return container(Space::new())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(top)),
                border: Border::default().rounded(radius),
                ..container::Style::default()
            })
            .into();
    }
    let base = Linear::new(Radians(PI))
        .add_stop(0.0, top)
        .add_stop(1.0, bottom);
    // Swift blurs a circle of the first colour at 45% above centre; a fading
    // band does the same job without a blur pass.
    let glow = Linear::new(Radians(PI))
        .add_stop(0.0, Color { a: 0.45, ..top })
        .add_stop(0.6, Color::TRANSPARENT);
    let fill = |gradient: Linear| {
        container(Space::new())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Background::Gradient(Gradient::Linear(gradient))),
                border: Border::default().rounded(radius),
                ..container::Style::default()
            })
    };
    iced::widget::stack![fill(base), fill(glow)].into()
}

fn readable(color: Rgb) -> Color {
    let [r, g, b] = darkened(color, 0.18);
    Color::from_rgb(r as f32, g as f32, b as f32)
}

/// What the lyrics column shows.
#[derive(Clone, Copy)]
pub struct LyricsPane<'a> {
    pub lyrics: &'a Load<Arc<Lyrics>>,
    /// The playback position, before the lyrics offset.
    pub time: f64,
    pub prefs: &'a SettingsStore,
    pub extras: &'a crate::lyrics::State,
    pub video_id: &'a str,
}

/// Where the full player puts its columns, in window coordinates. The bar
/// grows into this layout, so the morph and the view share it.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    /// The left column: cover, title, controls.
    pub left: Rectangle,
    /// The cover, at the top of the left column.
    pub cover: Rectangle,
    /// The cards on the right.
    pub right: Rectangle,
}

/// Space between the columns.
const GAP: f32 = 40.0;
/// The timeline, transport and buttons under the title.
pub(crate) const CONTROLS_HEIGHT: f32 = 150.0;
const LEFT_MIN: f32 = 280.0;
const LEFT_MAX: f32 = 440.0;

impl Layout {
    /// The columns right of the sidebar's `edge`, under the top bar.
    pub fn new(window: Size, edge: f32) -> Self {
        let x = edge + theme::GUTTER;
        let y = title_bar::HEIGHT + 8.0;
        let width = window.width - theme::CONTENT_RIGHT - x;
        let height = window.height - 2.0 * theme::INSET - y;
        let left = ((width - GAP) * 0.4).clamp(LEFT_MIN, LEFT_MAX);
        let side = (height - CONTROLS_HEIGHT - INFO_HEIGHT)
            .min(left)
            .clamp(160.0, MAX_COVER);
        Layout {
            left: Rectangle::new(Point::new(x, y), Size::new(left, height)),
            cover: Rectangle::new(
                Point::new(x + (left - side) / 2.0, y),
                Size::new(side, side),
            ),
            right: Rectangle::new(
                Point::new(x + left + GAP, y),
                Size::new((width - left - GAP).max(0.0), height),
            ),
        }
    }
}

/// The full player: the cover, title and `controls` on the left, `right`
/// (the cards, or the one a click opened) beside them.
pub fn view<'a>(
    covers: &'a Covers,
    artwork: Option<&'a Artwork>,
    song: &'a SongItem,
    layout: Layout,
    edge: f32,
    controls: Element<'a, Message>,
    right: Element<'a, Message>,
) -> Element<'a, Message> {
    let left = column![stage(covers, artwork, song, layout.cover.width), controls,]
        .spacing(20)
        .align_x(Alignment::Center)
        .width(layout.left.width);
    row![
        left,
        container(right)
            .width(layout.right.width)
            .height(layout.right.height)
    ]
    .spacing(GAP)
    .padding(Padding {
        top: layout.left.y,
        left: layout.left.x - edge,
        ..Padding::ZERO
    })
    .into()
}

/// A card of the full player's right column: a title, a preview, and a click
/// that opens it to the whole column.
pub fn card<'a>(
    glyph: &'static [u8],
    title: &'a str,
    detail: Option<&'a str>,
    preview: Element<'a, Message>,
    open: Message,
) -> Element<'a, Message> {
    let head = row![
        ui::icon(glyph, 16.0).style(|_, _| iced::widget::svg::Style {
            color: Some(theme::accent())
        }),
        text(title).size(15).font(theme::weight(Weight::Semibold)),
        Space::new().width(Length::Fill),
    ]
    .push(detail.map(|detail| text(detail).size(12).color(theme::SECONDARY)))
    .spacing(8)
    .align_y(Alignment::Center);
    let card = container(column![head, preview].spacing(12))
        .padding([14, 16])
        .width(Length::Fill)
        .style(card_style);
    mouse_area(card)
        .on_press(open)
        .interaction(iced::mouse::Interaction::Pointer)
        .into()
}

/// An opened card: the whole column, its own header with a close button.
pub fn panel<'a>(body: Element<'a, Message>) -> Element<'a, Message> {
    container(body)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(card_style)
        .into()
}

/// A panel's title row, closed with `close`.
pub fn panel_header<'a>(
    title: &'a str,
    detail: Option<String>,
    close: Message,
) -> Element<'a, Message> {
    row![
        text(title).size(18).font(theme::weight(Weight::Bold)),
        Space::new().width(Length::Fill),
    ]
    .push(detail.map(|detail| text(detail).size(13).color(theme::SECONDARY)))
    .push(
        button(ui::icon(title_bar::icons::CLOSE, 16.0))
            .padding(6)
            .on_press(close)
            .style(|_, status| button::Style {
                background: (status == button::Status::Hovered)
                    .then_some(Background::Color(theme::HOVER)),
                border: Border::default().rounded(16),
                ..button::Style::default()
            }),
    )
    .spacing(10)
    .align_y(Alignment::Center)
    .padding(Padding {
        top: 14.0,
        right: 10.0,
        bottom: 8.0,
        left: 18.0,
    })
    .into()
}

fn card_style(_: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color {
            a: 0.07,
            ..Color::WHITE
        })),
        border: Border::default().rounded(14).width(1).color(Color {
            a: 0.08,
            ..Color::WHITE
        }),
        ..container::Style::default()
    }
}

/// The Lyrics card: the current line and the next ones, or the first lines
/// of untimed lyrics.
pub fn lyrics_preview(pane: LyricsPane<'_>) -> Element<'_, Message> {
    const LINES: usize = 4;
    let status = |label: &'static str| -> Element<'_, Message> {
        text(label).size(14).color(theme::SECONDARY).into()
    };
    let lyrics = match pane.lyrics {
        Load::Loading => return status("Looking for lyrics…"),
        Load::Failed(_) => return status("Lyrics didn't load."),
        Load::Loaded(lyrics) if lyrics.lines.is_empty() => {
            return status("No lyrics for this song.");
        }
        Load::Loaded(lyrics) => lyrics,
    };
    let time = pane.time + pane.prefs.lyrics_offset_seconds;
    let current = lyrics
        .synced()
        .then(|| {
            lyrics
                .lines
                .iter()
                .rposition(|line| line.start_time.is_some_and(|start| start <= time))
        })
        .flatten();
    let first = current.unwrap_or(0);
    Column::with_children(
        lyrics
            .lines
            .iter()
            .enumerate()
            .skip(first)
            .filter(|(_, line)| !line.text.trim().is_empty())
            .take(LINES)
            .map(|(index, line)| {
                text(line.text.as_str())
                    .size(17)
                    .font(theme::weight(Weight::Bold))
                    .color(if Some(index) == current {
                        theme::accent()
                    } else {
                        theme::SECONDARY
                    })
                    .into()
            }),
    )
    .spacing(6)
    .into()
}

/// The full Lyrics panel's body.
pub fn lyrics_body(pane: LyricsPane<'_>) -> Element<'_, Message> {
    container(lyric_lines(pane)).padding([0, 18]).into()
}

/// The Up Next card: the songs after the current one.
pub fn up_next<'a>(
    covers: &'a Covers,
    songs: &'a [SongItem],
    current: usize,
) -> Element<'a, Message> {
    const ROWS: usize = 3;
    let next: Vec<&SongItem> = songs.iter().skip(current + 1).take(ROWS).collect();
    if next.is_empty() {
        return text("Nothing after this song.")
            .size(14)
            .color(theme::SECONDARY)
            .into();
    }
    Column::with_children(next.into_iter().map(|song| {
        row![
            ui::cover(
                covers,
                song.thumbnail_url.as_deref(),
                ui::THUMB,
                ui::THUMB_RADIUS
            ),
            column![
                text(song.title.as_str())
                    .size(14)
                    .font(theme::weight(Weight::Medium))
                    .wrapping(text::Wrapping::None),
                text(ui::artists(&song.artists))
                    .size(13)
                    .color(theme::SECONDARY)
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(2)
            .clip(true),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .into()
    }))
    .spacing(8)
    .into()
}

/// The cover, `side` wide, with the title and links under it.
fn stage<'a>(
    covers: &'a Covers,
    artwork: Option<&'a Artwork>,
    song: &'a SongItem,
    side: f32,
) -> Element<'a, Message> {
    let width = side;
    let cover: Element<'a, Message> = match artwork {
        Some(artwork) => image(artwork.image.clone())
            .width(side)
            .height(side)
            .border_radius(COVER_RADIUS)
            .into(),
        None => ui::cover(covers, song.thumbnail_url.as_deref(), side, COVER_RADIUS),
    };
    // Swift opens the full-screen cover by pinching it; a click does it here.
    let cover = mouse_area(container(cover).style(|_| container::Style {
        border: Border::default().rounded(COVER_RADIUS),
        shadow: Shadow {
            color: Color {
                a: 0.45,
                ..Color::BLACK
            },
            offset: Vector::new(0.0, 18.0),
            blur_radius: 48.0,
        },
        background: Some(Background::Color(Color::BLACK)),
        ..container::Style::default()
    }))
    .on_press(Message::FullscreenCover(true));
    let mut info = column![
        crate::marquee::marquee(
            &song.title,
            28.0,
            side.max(width.min(420.0)),
            theme::weight(Weight::Bold),
            theme::TEXT,
            true,
        ),
        artist_links(song),
    ]
    .spacing(4)
    .align_x(Alignment::Center);
    if let Some(album) = song.album.as_deref().filter(|album| !album.is_empty()) {
        info = info.push(link(album, 14.0, song.album_id.clone().map(Route::Album)));
    }
    column![cover, info]
        .spacing(28)
        .align_x(Alignment::Center)
        .into()
}

/// Swift `LyricsView` on the player's colours, under the "⋯" options:
/// synced lines keep the current one two fifths down, the others fading
/// with their distance from it.
fn lyric_lines(pane: LyricsPane<'_>) -> Element<'_, Message> {
    let loaded = match pane.lyrics {
        Load::Loaded(lyrics) => Some(&**lyrics),
        _ => None,
    };
    pane.extras
        .around(lines_of(pane), loaded, pane.video_id, pane.prefs)
}

fn lines_of(pane: LyricsPane<'_>) -> Element<'_, Message> {
    let time = pane.time + pane.prefs.lyrics_offset_seconds;
    let lyrics = match pane.lyrics {
        Load::Loading => return note(note_text("Looking for lyrics…")),
        Load::Failed(_) => {
            return note(
                column![
                    note_text("Lyrics didn't load"),
                    ui::pill_button("Try again", Message::RetryLyrics),
                ]
                .spacing(16)
                .into(),
            );
        }
        Load::Loaded(lyrics) if lyrics.lines.is_empty() => {
            return note(note_text("No lyrics for this song"));
        }
        Load::Loaded(lyrics) => lyrics,
    };
    let credit = lyrics.provider.as_deref().map(|provider| {
        container(
            text(format!("Lyrics from {provider}"))
                .size(12)
                .color(theme::SECONDARY),
        )
        .padding([8, 12])
    });
    let hidden = scrollable::Direction::Vertical(scrollable::Scrollbar::hidden());
    let style = LineStyle {
        alignment: pane.prefs.lyrics_alignment,
        romanize: pane.prefs.romanize_current_track,
        karaoke: pane.extras.karaoke,
        intervals: pane.prefs.show_interval_indicator,
        time,
    };
    let lines = |range: std::ops::Range<usize>, distance: &dyn Fn(usize) -> usize| {
        Column::with_children(range.map(|index| lyric_line(lyrics, index, distance(index), style)))
    };
    if !lyrics.synced() {
        // Plain text: every line readable, scrolled by hand.
        let all = lines(0..lyrics.lines.len(), &|_| 1).extend(credit.map(Into::into));
        return scrollable(all)
            .direction(hidden)
            .height(Length::Fill)
            .into();
    }
    // `None` before the first line starts: every line is still ahead.
    let current = lyrics
        .lines
        .iter()
        .rposition(|line| line.start_time.is_some_and(|start| start <= time));
    let distance = |index: usize| current.map_or(index + 1, |current| current.abs_diff(index));
    let ahead = current.map_or(0, |current| current + 1);
    // Anchored to the bottom, the lines just sung stay next to the current one;
    // the wheel scrolls back to the start of the song.
    let sung = scrollable(lines(0..current.unwrap_or(0), &distance))
        .direction(hidden)
        .anchor_bottom()
        .height(Length::Shrink);
    let now: Element<'_, Message> = match current {
        Some(current) => lyric_line(lyrics, current, 0, style),
        None => Space::new().into(),
    };
    column![
        container(sung)
            .height(Length::FillPortion(LINES_ABOVE))
            .align_bottom(Length::FillPortion(LINES_ABOVE)),
        now,
        container(lines(ahead..lyrics.lines.len(), &distance).extend(credit.map(Into::into)))
            .height(Length::FillPortion(LINES_BELOW))
            .clip(true),
    ]
    .into()
}

/// The settings a lyric line is drawn with.
#[derive(Clone, Copy)]
struct LineStyle {
    alignment: LyricsAlignment,
    romanize: bool,
    karaoke: bool,
    intervals: bool,
    /// Playback position plus the lyrics offset.
    time: f64,
}

/// One line, white at `distance` 0 and fading further away (Swift
/// `opacityForDistance` / `scaleForDistance`); a timed one seeks there on click.
/// In karaoke the current line lights its words as they are sung, and an
/// instrumental break after a line shows how long it has left.
fn lyric_line(
    lyrics: &Lyrics,
    index: usize,
    distance: usize,
    style: LineStyle,
) -> Element<'_, Message> {
    let (alpha, size) = match distance {
        0 => (1.0, 34.0),
        1 => (0.7, 33.0),
        2 => (0.55, 32.0),
        _ => (0.4, 32.0),
    };
    let white = |a: f32| Color { a, ..Color::WHITE };
    let align = match style.alignment {
        LyricsAlignment::Left => Alignment::Start,
        LyricsAlignment::Center => Alignment::Center,
        LyricsAlignment::Right => Alignment::End,
    };
    let line = &lyrics.lines[index];
    let words = line
        .words
        .as_ref()
        .filter(|_| style.karaoke && distance == 0);
    let main: Element<'_, Message> = match words {
        Some(words) => {
            let spans: Vec<text::Span<'_, (), iced::Font>> = words
                .iter()
                .flat_map(|word| {
                    // Swift: a last word with no end tag fills over 0.5 s.
                    let end = word.end_time.unwrap_or(word.start_time + 0.5);
                    let progress =
                        (style.time - word.start_time) / (end - word.start_time).max(0.01);
                    fill_pieces(&word.text, progress)
                })
                .map(|(piece, a)| text::Span::new(piece).color(white(a)))
                .collect();
            rich_text(spans)
                .size(size)
                .font(theme::weight(Weight::Bold))
                .line_height(1.2)
                .width(Length::Fill)
                .align_x(align)
                .into()
        }
        None => text(line.text.as_str())
            .size(size)
            .font(theme::weight(Weight::Bold))
            .line_height(1.2)
            .color(white(alpha))
            .width(Length::Fill)
            .align_x(align)
            .into(),
    };
    let mut body = column![main].spacing(2).align_x(align);
    if let Some(romanized) = lyrics.romanized[index].as_ref().filter(|_| style.romanize) {
        body = body.push(
            text(romanized.as_str())
                .size(size * 0.55)
                .color(white(alpha * 0.75))
                .width(Length::Fill)
                .align_x(align),
        );
    }
    // The bar ends slightly before the vocals resume, like Metrolist's -650 ms.
    let gap = lyrics
        .gaps
        .iter()
        .rfind(|gap| gap.after_index == index)
        .filter(|gap| style.intervals && (gap.start..=gap.end - 0.65).contains(&style.time));
    if let Some(gap) = gap {
        let progress = ((style.time - gap.start) / (gap.end - 0.65 - gap.start)) as f32;
        body = body.push(
            container(
                progress_bar(0.0..=1.0, progress)
                    .length(120)
                    .girth(4)
                    .style(|_| progress_bar::Style {
                        background: Background::Color(Color {
                            a: 0.2,
                            ..Color::WHITE
                        }),
                        bar: Background::Color(Color::WHITE),
                        border: Border::default().rounded(2),
                    }),
            )
            .padding([14, 0]),
        );
    }
    let timed = line.start_time.is_some();
    // Swift's context menu has one item, Copy Line; right-click copies at once.
    let copy = Message::CopyLine(line.text.clone());
    let line = button(body)
        .width(Length::Fill)
        .padding([8, 12])
        .on_press_maybe(line.start_time.map(Message::SeekTo))
        .style(move |_, status| button::Style {
            background: (timed && status == button::Status::Hovered)
                .then_some(Background::Color(theme::HOVER)),
            border: Border::default().rounded(14),
            ..button::Style::default()
        });
    mouse_area(line).on_right_press(copy).into()
}

/// Swift `KaraokeRenderer` fills a word left to right with a clip; a span
/// here has one colour, so the word is cut into characters that light up in
/// turn, the one being sung fading in. `progress` is 0 before the word, 1 after.
// ponytail: separate spans break letter joining in cursive scripts (Arabic) during
// the word, and right-to-left words fill backwards, as in Swift; a clipping text widget fixes both.
pub fn fill_pieces(word: &str, progress: f64) -> Vec<(&str, f32)> {
    const DIM: f32 = 0.35;
    let alpha = |sung: f64| DIM + (1.0 - DIM) * sung.clamp(0.0, 1.0) as f32;
    if progress <= 0.0 || progress >= 1.0 {
        return vec![(word, alpha(progress))];
    }
    let lit = progress * word.chars().count() as f64;
    let mut pieces: Vec<(&str, f32)> = Vec::new();
    let mut start = 0;
    let mut last = None;
    for (i, (at, _)) in word.char_indices().enumerate() {
        let a = alpha(lit - i as f64);
        if last.is_some_and(|prev| prev != a) {
            pieces.push((&word[start..at], last.unwrap_or(DIM)));
            start = at;
        }
        last = Some(a);
    }
    pieces.push((&word[start..], last.unwrap_or(DIM)));
    pieces
}

fn note_text(label: &str) -> Element<'_, Message> {
    text(label)
        .size(22)
        .font(theme::weight(Weight::Bold))
        .color(theme::SECONDARY)
        .into()
}

/// A state of the lyrics column, where the current line would be.
fn note(content: Element<'_, Message>) -> Element<'_, Message> {
    column![
        Space::new().height(Length::FillPortion(LINES_ABOVE)),
        container(content).padding([8, 12]),
        Space::new().height(Length::FillPortion(LINES_BELOW)),
    ]
    .into()
}

/// "Artist A, Artist B", each one opening its page when YouTube sent its id.
fn artist_links(song: &SongItem) -> Element<'_, Message> {
    let mut links = row![].align_y(Alignment::Center);
    for (index, artist) in song.artists.iter().enumerate() {
        if index > 0 {
            links = links.push(text(", ").size(17).color(theme::SECONDARY));
        }
        links = links.push(link(
            &artist.name,
            17.0,
            artist.id.clone().map(Route::Artist),
        ));
    }
    links.into()
}

/// Secondary text that turns white and opens `route` on click.
fn link(label: &str, size: f32, route: Option<Route>) -> Element<'_, Message> {
    let has_route = route.is_some();
    button(text(label).size(size))
        .padding(0)
        .on_press_maybe(route.map(Message::Navigate))
        .style(move |_, status| button::Style {
            text_color: if has_route && status == button::Status::Hovered {
                theme::TEXT
            } else {
                theme::SECONDARY
            },
            ..button::Style::default()
        })
        .into()
}

/// The opened Up Next card: every song, the current one in the accent,
/// reordered by their grips. `width` is the panel's.
pub fn queue<'a>(
    covers: &'a Covers,
    state: &virtual_list::State,
    songs: &Arc<Vec<SongItem>>,
    current: usize,
    drag: Option<QueueDrag>,
    width: f32,
) -> Element<'a, Message> {
    let header = panel_header(
        "Up Next",
        Some(match songs.len() {
            1 => "1 song".to_owned(),
            n => format!("{n} songs"),
        }),
        Message::ToggleQueue,
    );
    let text_width = width - QUEUE_CHROME;
    let list = {
        let songs = songs.clone();
        virtual_list::view(
            state,
            QUEUE_SCROLL,
            songs.len(),
            ui::TRACK_ROW,
            Padding::from([0, 8]).bottom(8),
            move |row| {
                let index = drag.map_or(row, |drag| drag.song_at(row));
                let subtitle = ui::artists(&songs[index].artists);
                let track = ui::track_row(
                    covers,
                    &songs,
                    index,
                    true,
                    index == current,
                    subtitle,
                    Some(text_width),
                );
                let grip = mouse_area(
                    container(
                        ui::icon(icons::GRIP, 16.0).style(|_, _| iced::widget::svg::Style {
                            color: Some(theme::SECONDARY),
                        }),
                    )
                    .center(GRIP_WIDTH)
                    .height(ui::TRACK_ROW),
                )
                .on_press(Message::QueueDrag(index))
                .interaction(iced::mouse::Interaction::Grab);
                let lifted = drag.is_some_and(|drag| drag.from == index);
                container(
                    row![container(track).width(Length::Fill), grip].align_y(Alignment::Center),
                )
                .style(move |_| container::Style {
                    background: lifted.then_some(Background::Color(theme::PRESSED)),
                    border: Border::default().rounded(8),
                    ..container::Style::default()
                })
                .into()
            },
            Message::QueueScrolled,
        )
    };
    // Always a mouse area, so the list keeps its scroll position when a drag starts.
    let mut list = mouse_area(list);
    if drag.is_some() {
        list = list
            .on_move(|point| Message::QueueDragMove(point.y))
            .interaction(iced::mouse::Interaction::Grabbing);
    }
    column![header, list].into()
}

mod icons {
    /// Three lines, the reorder grip of a list row.
    pub const GRIP: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M5 8h14M5 12h14M5 16h14" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"/></svg>"##;
}

#[cfg(test)]
mod tests {
    use super::{QueueDrag, fill_pieces};

    #[test]
    fn a_word_fills_left_to_right() {
        assert_eq!(fill_pieces("love ", 0.0), [("love ", 0.35)]);
        assert_eq!(fill_pieces("love ", 1.2), [("love ", 1.0)]);
        // Halfway: "lo" sung, "v" half lit, "e " still dim.
        let half = fill_pieces("love ", 0.5);
        assert_eq!(half.iter().map(|p| p.0).collect::<String>(), "love ");
        assert_eq!(half[0], ("lo", 1.0));
        assert_eq!(half[1].0, "v");
        assert!(half[1].1 > 0.35 && half[1].1 < 1.0);
        assert_eq!(half[2], ("e ", 0.35));
        // Multi-byte characters are cut on their boundaries.
        assert_eq!(fill_pieces("愛してる", 0.5)[0], ("愛し", 1.0));
    }

    /// The rows show the order the queue will have after the drop.
    #[test]
    fn a_drag_previews_the_moved_order() {
        let order = |from, to| -> Vec<usize> {
            let drag = QueueDrag { from, to };
            (0..5).map(|row| drag.song_at(row)).collect()
        };
        assert_eq!(order(1, 3), [0, 2, 3, 1, 4]);
        assert_eq!(order(3, 1), [0, 3, 1, 2, 4]);
        assert_eq!(order(2, 2), [0, 1, 2, 3, 4]);
        let mut queue = vec![0, 1, 2, 3, 4];
        let song = queue.remove(1);
        queue.insert(3, song);
        assert_eq!(queue, order(1, 3), "matches Queue::move_song");
    }
}
