//! Now Playing (the big cover over its colours, the lyrics beside it) and the queue panel.

use std::f32::consts::PI;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::design::focus::button;
use iced::font::Weight;
use iced::gradient::Linear;
use iced::widget::{
    Column, Space, column, container, mouse_area, progress_bar, rich_text, row, scrollable, text,
};
use iced::{Alignment, Background, Border, Color, Element, Gradient, Length, Padding, Radians};
use trop::network::models::yt_item::SongItem;
use trop::player::lyrics::lyrics_service::{LyricLine, LyricWord};
use trop::settings::settings_store::{
    LyricsAlignment, PlayerBackgroundStyle, PlayerStyle, SettingsStore,
};
use trop::utilities::ui_image_color_extraction::{FALLBACK_COLORS, Rgb, darkened};

use crate::follow::Follow;
use crate::lyrics::Message as LyricsMessage;
use crate::services::{Artwork, Lyrics};
use crate::ui::{self, Covers};
use crate::{Load, Message, collections, theme, tiles, virtual_list};

pub const QUEUE_SCROLL: &str = "queue";
/// A queue row's width beside its text: padding, cover, gaps, the length and the grip.
const QUEUE_CHROME: f32 = 168.0;
const GRIP_WIDTH: f32 = 28.0;
/// Space after the last queue row.
const QUEUE_END: f32 = 12.0;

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

    /// The song under `y`, measured from the top of a list that starts at
    /// the queue's song `first`.
    pub fn row_at(y: f32, state: &virtual_list::State, first: usize, len: usize) -> usize {
        let row = ((y + state.offset_y) / ui::TRACK_ROW).max(0.0) as usize;
        (first + row).min(len.saturating_sub(1))
    }
}

/// The current lyric line sits two fifths down the lyrics column.
const LINES_ABOVE: u16 = 2;
const LINES_BELOW: u16 = 3;

/// The player's two colours. A new cover's blend in (Swift's
/// `.easeInOut(duration: 0.8)`), and the last ones stay while it loads.
#[derive(Clone, Copy)]
pub struct Colors {
    from: [Rgb; 2],
    to: [Rgb; 2],
    changed: Option<Instant>,
}

impl Default for Colors {
    fn default() -> Self {
        Self {
            from: FALLBACK_COLORS,
            to: FALLBACK_COLORS,
            changed: None,
        }
    }
}

impl Colors {
    const TIME: Duration = Duration::from_millis(800);

    /// `None` is a song without a cover.
    pub fn go(&mut self, artwork: Option<&Artwork>) {
        self.show(artwork.map_or(FALLBACK_COLORS, |artwork| artwork.colors));
    }

    pub fn show(&mut self, colors: [Rgb; 2]) {
        self.go_at(colors, Instant::now());
    }

    fn go_at(&mut self, to: [Rgb; 2], now: Instant) {
        if self.to != to {
            *self = Self {
                from: self.at(now),
                to,
                changed: Some(now),
            };
        }
    }

    fn at(&self, now: Instant) -> [Rgb; 2] {
        let t = self.changed.map_or(1.0, |changed| {
            (now.duration_since(changed).as_secs_f64() / Self::TIME.as_secs_f64()).min(1.0)
        });
        let t = t * t * (3.0 - 2.0 * t);
        std::array::from_fn(|color| {
            std::array::from_fn(|part| {
                self.from[color][part] * (1.0 - t) + self.to[color][part] * t
            })
        })
    }

    pub fn moving(&self) -> bool {
        self.changed
            .is_some_and(|changed| changed.elapsed() < Self::TIME)
    }
}

/// Swift `FullPlayerView` background: the cover's two colours, darkened until
/// white text reads on them, top to bottom, with a glow of the first one at
/// the top. `Solid`
/// fills with the first colour alone. The Card style has its own gradient
/// (`card_stops`).
/// `radius` rounds it and `alpha` is how solid it is while its panel opens.
pub fn background<'a>(
    colors: &Colors,
    prefs: &SettingsStore,
    radius: f32,
    alpha: f32,
) -> Element<'a, Message> {
    let [top, bottom] = colors.at(Instant::now());
    let base = top;
    let faded = |color: Color| color.scale_alpha(alpha);
    let (top, bottom) = (faded(readable(top)), faded(readable(bottom)));
    if prefs.player_background_style == PlayerBackgroundStyle::Solid {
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
    if prefs.player_style == PlayerStyle::Card {
        let [(at_top, upper), (at_middle, lower)] = card_stops(base);
        return fill(
            Linear::new(Radians(PI))
                .add_stop(at_top, faded(upper))
                .add_stop(at_middle, faded(lower)),
        )
        .into();
    }
    let base = Linear::new(Radians(PI))
        .add_stop(0.0, top)
        .add_stop(1.0, bottom);
    // Swift blurs a circle of the first colour at 45% above centre; a fading
    // band does the same job without a blur pass.
    let glow = Linear::new(Radians(PI))
        .add_stop(0.0, top.scale_alpha(0.45))
        .add_stop(0.6, Color::TRANSPARENT);
    iced::widget::stack![fill(base), fill(glow)].into()
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    Color::from_rgb(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
    )
}

/// Swift's Card background: the cover's first colour, 15% toward black at
/// the top and 60% from the middle (55%) down, where the controls sit.
fn card_stops([r, g, b]: Rgb) -> [(f32, Color); 2] {
    let base = Color::from_rgb(r as f32, g as f32, b as f32);
    [
        (0.0, mix(base, Color::BLACK, 0.15)),
        (0.55, mix(base, Color::BLACK, 0.6)),
    ]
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
    /// The current line's size; the others are a little smaller.
    pub size: f32,
    pub font: iced::Font,
}

/// Swift `PlayerLyricPreview`: the line being sung at `time`, or the first
/// one before the song's first timed line (and for untimed lyrics).
pub fn current_line(lyrics: &Lyrics, time: f64) -> Option<&str> {
    let first = lyrics.lines.first()?;
    let line = lyrics
        .lines
        .iter()
        .rev()
        .find(|line| line.start_time.is_some_and(|start| start <= time))
        .unwrap_or(first);
    Some(line.text.as_str())
}

/// The lines alone, without the options.
pub fn lyrics_preview(pane: LyricsPane<'_>) -> Element<'_, Message> {
    lines_of(pane)
}

/// The Lyrics card's body: the lines under the "⋯" options.
pub fn lyrics_body(pane: LyricsPane<'_>) -> Element<'_, Message> {
    lyric_lines(pane)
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
    let lyrics = match loaded_lines(pane.lyrics) {
        Ok(lyrics) => lyrics,
        Err(note) => return note,
    };
    // Swift `LyricsView` hides the provider caption in karaoke.
    let karaoke = pane.extras.karaoke && lyrics.has_words();
    let credit = lyrics
        .provider
        .as_deref()
        .filter(|_| !karaoke)
        .map(|provider| provider_credit(provider, pane.prefs.lyrics_alignment));
    let hidden = scrollable::Direction::Vertical(scrollable::Scrollbar::hidden());
    let style = LineStyle {
        alignment: pane.prefs.lyrics_alignment,
        karaoke: pane.extras.karaoke,
        intervals: pane.prefs.show_interval_indicator,
        time,
        size: pane.size,
        font: pane.font,
    };
    // The credit comes before the lines.
    let first = usize::from(credit.is_some());
    // `None` before the first line starts: every line is still ahead.
    let current = lyrics
        .lines
        .iter()
        .rposition(|line| line.start_time.is_some_and(|start| start <= time));
    let cascade = pane
        .extras
        .cascade_time()
        .filter(|_| karaoke)
        .map(|t| move |index: usize| cascade_at(t, index, current.unwrap_or(0)));
    let shown = |index: usize| cascade.map_or((0.0, 1.0), |at| at(index));
    let lines = |distance: &dyn Fn(usize) -> usize| -> Vec<Element<'_, Message>> {
        let lines = (0..lyrics.lines.len()).map(|index| {
            let romanized = lyrics.romanized[index].as_deref();
            let under = (pane.extras.translation.line(lyrics, index))
                .or(romanized.filter(|_| pane.prefs.romanize_current_track));
            lyric_line(lyrics, index, under, distance(index), style, shown(index).1)
        });
        credit.into_iter().chain(lines).collect()
    };
    if !lyrics.synced() {
        // Plain text: every line readable, scrolled by hand.
        return scrollable(Column::with_children(lines(&|_| 1)))
            .direction(hidden)
            .height(Length::Fill)
            .into();
    }
    let distance = |index: usize| current.map_or(index + 1, |current| current.abs_diff(index));
    let free = pane.extras.is_free(pane.video_id);
    let list = Follow {
        line: first + current.unwrap_or(0),
        lines: lines(&distance),
        drops: (0..first)
            .map(|_| 0.0)
            .chain((0..lyrics.lines.len()).map(|index| shown(index).0))
            .collect(),
        key: pane.video_id,
        free,
        on_scroll: Message::Lyrics(LyricsMessage::Free(pane.video_id.to_owned())),
    };
    if !free {
        return list.into();
    }
    iced::widget::stack![Element::from(list), resync_button()].into()
}

/// The lyrics with lines to show, or the note that stands in for them:
/// still loading, failed (with a retry), or none for this song.
fn loaded_lines(lyrics: &Load<Arc<Lyrics>>) -> Result<&Lyrics, Element<'_, Message>> {
    match lyrics {
        Load::Loading => Err(note(note_text("Looking for lyrics…"))),
        Load::Failed(_) => Err(note(
            column![
                note_text("Lyrics didn't load"),
                ui::pill_button("Try again", Message::RetryLyrics),
            ]
            .spacing(16)
            .into(),
        )),
        Load::Loaded(lyrics) if lyrics.lines.is_empty() => {
            Err(note(note_text("No lyrics for this song")))
        }
        Load::Loaded(lyrics) => Ok(lyrics),
    }
}

/// The "Lyrics from …" caption above the lines.
fn provider_credit(provider: &str, alignment: LyricsAlignment) -> Element<'_, Message> {
    container(
        text(format!("Lyrics from {provider}"))
            .size(12)
            .color(theme::secondary()),
    )
    .padding([8, 12])
    .width(Length::Fill)
    .align_x(aligned(alignment))
    .into()
}

/// The "Re-sync" pill at the bottom, shown while the lines scroll freely.
fn resync_button<'a>() -> Element<'a, Message> {
    let back = button(
        row![
            ui::icon(crate::settings::icons::SYNC, 16.0),
            text("Re-sync")
                .size(14)
                .font(theme::weight(Weight::Semibold)),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding([10, 16])
    .on_press(Message::Lyrics(LyricsMessage::Follow))
    .style(|_, status| button::Style {
        // Over the lines, so nothing shows through it.
        background: Some(Background::Color(if status == button::Status::Hovered {
            Color::from_rgb(0.36, 0.36, 0.38)
        } else {
            Color::from_rgb(0.26, 0.26, 0.28)
        })),
        border: Border::default().rounded(theme::PILL),
        text_color: Color::WHITE,
        ..button::Style::default()
    });
    container(back)
        .padding(16)
        .center_x(Length::Fill)
        .align_bottom(Length::Fill)
        .into()
}

/// Swift `LyricsView`'s karaoke cascade, `t` s after karaoke came on: how
/// far below its place line `index` is and how visible. Lines from three
/// above the sung one `active` drop in one after another, 0.08 s apart.
// ponytail: Swift also wags each line ±3°; iced can't rotate text, so it only drops.
fn cascade_at(t: f32, index: usize, active: usize) -> (f32, f32) {
    let order = (index as f32 - active as f32 + 3.0).clamp(0.0, 9.0);
    let t = t - order * 0.08;
    let drop = 40.0 * (1.0 - crate::lyrics::spring(t, 0.55, 0.3));
    (drop, (t / 0.2).clamp(0.0, 1.0))
}

fn aligned(alignment: LyricsAlignment) -> Alignment {
    match alignment {
        LyricsAlignment::Left => Alignment::Start,
        LyricsAlignment::Center => Alignment::Center,
        LyricsAlignment::Right => Alignment::End,
    }
}

/// The settings a lyric line is drawn with.
#[derive(Clone, Copy)]
struct LineStyle {
    alignment: LyricsAlignment,
    karaoke: bool,
    intervals: bool,
    /// Playback position plus the lyrics offset.
    time: f64,
    /// The current line's size.
    size: f32,
    font: iced::Font,
}

/// One line with its translation or romanization under it, white at `distance` 0 and fading further away (Swift
/// `opacityForDistance` / `scaleForDistance`); a timed one seeks there on click.
/// In karaoke the current line lights its words as they are sung, and an
/// instrumental break after a line shows how long it has left.
fn lyric_line<'a>(
    lyrics: &'a Lyrics,
    index: usize,
    under: Option<&'a str>,
    distance: usize,
    style: LineStyle,
    shown: f32,
) -> Element<'a, Message> {
    let (alpha, scale) = distance_look(distance);
    let size = style.size * scale;
    let white = |a: f32| Color {
        a: a * shown,
        ..Color::WHITE
    };
    let align = aligned(style.alignment);
    let line = &lyrics.lines[index];
    let words = line
        .words
        .as_ref()
        .filter(|_| style.karaoke && distance == 0);
    let main: Element<'_, Message> = match words {
        Some(words) => {
            let spans: Vec<text::Span<'_, (), iced::Font>> = sung_pieces(words, style.time)
                .map(|(piece, a)| text::Span::new(piece).color(white(a)))
                .collect();
            rich_text(spans)
                .size(size)
                .font(style.font)
                .line_height(1.2)
                .width(Length::Fill)
                .align_x(align)
                .into()
        }
        None => text(line.text.as_str())
            .size(size)
            .font(style.font)
            .shaping(text::Shaping::Advanced)
            .line_height(1.2)
            .color(white(alpha))
            .width(Length::Fill)
            .align_x(align)
            .into(),
    };
    let mut body = column![main].spacing(2).align_x(align);
    if let Some(under) = under {
        body = body.push(
            text(under)
                .size(size * 0.55)
                .shaping(text::Shaping::Advanced)
                .color(white(alpha * 0.75))
                .width(Length::Fill)
                .align_x(align),
        );
    }
    if let Some(bar) = interval_bar(lyrics, index, style) {
        body = body.push(bar);
    }
    clickable_line(body.into(), line, index, style.size)
}

/// The drawn line as a button: a timed one seeks to its start on click, and a
/// right click opens its menu.
fn clickable_line<'a>(
    body: Element<'a, Message>,
    line: &LyricLine,
    index: usize,
    size: f32,
) -> Element<'a, Message> {
    let timed = line.start_time.is_some();
    let menu = Message::Pages(collections::Msg::Line(Some(index), line.text.clone()));
    let line = button(body)
        .width(Length::Fill)
        .padding([(size * 0.24).round(), 12.0])
        .on_press_maybe(line.start_time.map(Message::SeekTo))
        .style(move |_, status| button::Style {
            background: (timed && status == button::Status::Hovered)
                .then_some(Background::Color(theme::hover())),
            border: Border::default().rounded(14),
            ..button::Style::default()
        });
    mouse_area(line).on_right_press(menu).into()
}

/// The opacity and scale of a line `distance` lines from the current one.
fn distance_look(distance: usize) -> (f32, f32) {
    match distance {
        0 => (1.0, 1.0),
        1 => (0.7, 0.97),
        2 => (0.55, 0.94),
        _ => (0.4, 0.94),
    }
}

/// Each word's pieces with how lit they are at `time`.
fn sung_pieces(words: &[LyricWord], time: f64) -> impl Iterator<Item = (&str, f32)> {
    words.iter().flat_map(move |word| {
        // Swift: a last word with no end tag fills over 0.5 s.
        let end = word.end_time.unwrap_or(word.start_time + 0.5);
        let progress = (time - word.start_time) / (end - word.start_time).max(0.01);
        fill_pieces(&word.text, progress)
    })
}

/// How far the instrumental break after line `index` has gone, as a bar,
/// while it lasts. The bar ends slightly before the vocals resume, like
/// Metrolist's -650 ms.
fn interval_bar<'a>(
    lyrics: &Lyrics,
    index: usize,
    style: LineStyle,
) -> Option<Element<'a, Message>> {
    let gap = lyrics
        .gaps
        .iter()
        .rfind(|gap| gap.after_index == index)
        .filter(|gap| style.intervals && (gap.start..=gap.end - 0.65).contains(&style.time))?;
    let progress = ((style.time - gap.start) / (gap.end - 0.65 - gap.start)) as f32;
    Some(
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
        .padding([14, 0])
        .into(),
    )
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
        .size(18)
        .font(theme::weight(Weight::Bold))
        .color(theme::secondary())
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

/// The handle a list row is dragged by. Dimmed while rows can't be moved.
pub fn grip<'a>(press: Option<Message>) -> Element<'a, Message> {
    let glyph = ui::icon(icons::GRIP, 16.0)
        .opacity(if press.is_some() { 1.0 } else { 0.25_f32 })
        .style(|_, _| iced::widget::svg::Style {
            color: Some(theme::secondary()),
        });
    let mut area = mouse_area(container(glyph).center(GRIP_WIDTH).height(ui::TRACK_ROW));
    if let Some(press) = press {
        area = area
            .on_press(press)
            .interaction(iced::mouse::Interaction::Grab);
    }
    area.into()
}

/// A list row, marked while it is the one being dragged.
pub fn lift<'a>(content: Element<'a, Message>, lifted: bool) -> Element<'a, Message> {
    container(content)
        .style(move |_| container::Style {
            background: lifted.then_some(Background::Color(theme::pressed())),
            border: Border::default().rounded(8),
            ..container::Style::default()
        })
        .into()
}

/// The Up Next card's body: the queue from its song `first` on, the current
/// one in the accent, reordered by their grips. `width` is the list's.
#[expect(clippy::too_many_arguments)]
pub fn queue<'a>(
    covers: &'a Covers,
    state: &virtual_list::State,
    songs: &Arc<Vec<SongItem>>,
    current: usize,
    first: usize,
    drag: Option<QueueDrag>,
    width: f32,
    end: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let text_width = width - QUEUE_CHROME - tiles::SCROLLBAR;
    let list = {
        let songs = songs.clone();
        virtual_list::view(
            state,
            QUEUE_SCROLL,
            songs.len() - first,
            ui::TRACK_ROW,
            // The grips stay clear of the scrollbar.
            Padding::ZERO.bottom(QUEUE_END).right(tiles::SCROLLBAR),
            move |row| {
                let row = first + row;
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
                let grip = grip(Some(Message::QueueDrag(index)));
                let lifted = drag.is_some_and(|drag| drag.from == index);
                let content =
                    row![container(track).width(Length::Fill), grip].align_y(Alignment::Center);
                lift(content.into(), lifted)
            },
            end,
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
    list.into()
}

mod icons {
    /// Three lines, the reorder grip of a list row.
    pub const GRIP: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M5 8h14M5 12h14M5 16h14" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"/></svg>"##;
}

#[cfg(test)]
mod tests {
    use super::{
        Colors, FALLBACK_COLORS, Instant, QueueDrag, cascade_at, current_line, fill_pieces,
    };
    use crate::services::Lyrics;
    use trop::player::lyrics::lyrics_service::LyricLine;

    #[test]
    fn new_colours_blend_from_the_ones_on_screen() {
        let (start, time) = (Instant::now(), Colors::TIME);
        let [red, blue] = [[[1.0, 0.0, 0.0]; 2], [[0.0, 0.0, 1.0]; 2]];
        let mut colors = Colors::default();
        colors.go_at(red, start);
        assert_eq!(colors.at(start), FALLBACK_COLORS);
        assert_eq!(colors.at(start + time), red);
        // Skipped halfway: it goes on from the colour on screen.
        let half = start + time / 2;
        let there = colors.at(half);
        colors.go_at(blue, half);
        assert_eq!(colors.at(half), there);
        assert_eq!(colors.at(half + time), blue);
    }

    /// The panel shows the line being sung, the first one before it starts.
    #[test]
    fn the_preview_follows_the_sung_line() {
        let lyrics = |lines: Vec<LyricLine>| Lyrics {
            lines,
            romanized: Vec::new(),
            provider: None,
            gaps: Vec::new(),
        };
        let timed = lyrics(vec![
            LyricLine::new("one", Some(5.0)),
            LyricLine::new("two", Some(10.0)),
        ]);
        assert_eq!(current_line(&timed, 0.0), Some("one"));
        assert_eq!(current_line(&timed, 7.0), Some("one"));
        assert_eq!(current_line(&timed, 12.0), Some("two"));
        let plain = lyrics(vec![LyricLine::new("only", None)]);
        assert_eq!(current_line(&plain, 30.0), Some("only"));
        assert_eq!(current_line(&lyrics(Vec::new()), 0.0), None);
    }

    /// Karaoke's lines drop in from 40 px below, three above the sung one first.
    #[test]
    fn karaoke_lines_cascade_in_one_after_another() {
        assert_eq!(cascade_at(0.0, 2, 5), (40.0, 0.0));
        let (drop, alpha) = cascade_at(0.1, 2, 5);
        assert!(drop < 40.0 && (alpha - 0.5).abs() < 1e-5);
        // The sung line waits 0.24 s; lines far below wait no more than 0.72 s.
        assert_eq!(cascade_at(0.2, 5, 5).1, 0.0);
        assert_eq!(cascade_at(0.7, 40, 5).1, 0.0);
        let (drop, alpha) = cascade_at(1.4, 40, 5);
        assert!(drop.abs() < 1.0 && alpha == 1.0);
    }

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
