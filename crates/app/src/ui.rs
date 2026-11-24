//! Widgets shared by the pages: covers, tiles, song rows, buttons, text helpers.

use std::collections::HashMap;
use std::sync::Arc;

use iced::font::Weight;
use iced::gradient::Linear;
use iced::widget::{
    Space, Stack, button, column, container, image, row, scrollable, stack, svg, text, text_input,
};
use iced::{
    Alignment, Background, Border, Color, ContentFit, Element, Gradient, Length, Padding, Radians,
};
use trop::networking::models::yt_item::{EpisodeItem, SongItem, YTArtist, YTItem};

use crate::{Message, Route, glass, theme};

// Cover sizes and corners from Swift `DesignTokens`, logical px. Covers are
// fetched at twice the size for HiDPI.
/// Carousel cards: Swift `artLarge` (160) made bigger for the desktop.
pub const TILE: f32 = 180.0;
/// Quick Picks cards and the radio dials' covers (`artMedium`).
pub const ART_MEDIUM: f32 = 115.0;
/// Song rows (`YouTubeListItemView.artSize`).
pub const ROW_COVER: f32 = 56.0;
/// Small row covers: the sidebar and the player bar (`thumbSmall`).
pub const THUMB: f32 = 40.0;
// Radii rounder than the Swift tokens: those draw continuous (squircle)
// corners, which read rounder than iced's circular ones at the same size.
pub const THUMB_RADIUS: f32 = 8.0;
/// Song rows' covers (`YouTubeListItemView.artRadius`).
pub const ROW_RADIUS: f32 = 10.0;
/// Cards and their covers (`cardRadius`).
pub const CARD_RADIUS: f32 = 12.0;
/// Width of the text next to a row cover in a song cell.
pub const SONG_TEXT: f32 = 216.0;

/// Downloaded covers by their original URL.
pub type Covers = HashMap<String, image::Handle>;

/// Space around the scrolling content, inside the area the shell gives a
/// page (right of the sidebar, under the top bar and title): above the player bar.
/// The top clears the title: the page scrolls up under it (see `fade`).
pub const CONTENT_PADDING: Padding = Padding {
    top: 8.0 + theme::TITLE_HEIGHT,
    right: theme::CONTENT_RIGHT,
    bottom: theme::FAB + 2.0 * theme::INSET + 32.0,
    left: theme::GUTTER,
};

/// Id of the page scrollable: navigation saves and restores its offset.
pub const PAGE_SCROLL: &str = "page";

/// A page's scrolling column of sections.
pub fn scroll_page<'a>(sections: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    scrollable(column(sections).spacing(40).padding(CONTENT_PADDING))
        .id(PAGE_SCROLL)
        .on_scroll(|viewport| Message::PageScrolled(viewport.absolute_offset().y))
        .direction(theme::scrollbar())
        .style(theme::page_scroll_style)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// A titled section: tiles, or compact song cells when every item is a song.
/// The song whose id is `playing` shows its title in teal.
pub fn section<'a>(
    covers: &'a Covers,
    title: &'a str,
    items: &'a [YTItem],
    limit: usize,
    playing: Option<&str>,
) -> Element<'a, Message> {
    column![
        section_title(title),
        section_items(covers, items, limit, playing)
    ]
    .spacing(14)
    .into()
}

/// A section's body without its title.
pub fn section_items<'a>(
    covers: &'a Covers,
    items: &'a [YTItem],
    limit: usize,
    playing: Option<&str>,
) -> Element<'a, Message> {
    let songs = songs_of(items);
    let lift = lifts(items);
    let items = items.iter().take(limit);
    let songs_only = items.clone().all(|item| matches!(item, YTItem::Song(_)));
    let is_playing = |item: &YTItem| playing.is_some() && item.video_id() == playing;
    if songs_only {
        iced::widget::Row::with_children(
            items.map(|item| song_cell(covers, item, &songs, is_playing(item))),
        )
        .spacing(12)
        .wrap()
        .vertical_spacing(4)
        .into()
    } else {
        iced::widget::Row::with_children(
            items.map(|item| tile(covers, item, subtitle(item), &songs, is_playing(item), lift)),
        )
        .spacing(20)
        .wrap()
        .vertical_spacing(24)
        .into()
    }
}

/// Swift `HorizontalSection`: a titled shelf that scrolls sideways. Songs-only
/// shelves stack their rows four high (`songsSection`); the rest are cards
/// (`mixedSection`).
pub fn shelf<'a>(
    covers: &'a Covers,
    title: &'a str,
    items: &'a [YTItem],
    rows: bool,
    playing: Option<&str>,
) -> Element<'a, Message> {
    let songs = songs_of(items);
    let is_playing = |item: &YTItem| playing.is_some() && item.video_id() == playing;
    let lift = lifts(items);
    let content: Element<'a, Message> = if rows {
        iced::widget::Row::with_children(items.chunks(4).map(|column| {
            iced::widget::Column::with_children(
                column
                    .iter()
                    .map(|item| song_cell(covers, item, &songs, is_playing(item))),
            )
            .spacing(4)
            .into()
        }))
        .spacing(12)
        .into()
    } else {
        iced::widget::Row::with_children(
            items
                .iter()
                .map(|item| tile(covers, item, subtitle(item), &songs, is_playing(item), lift)),
        )
        .spacing(4)
        .align_y(Alignment::Start)
        .into()
    };
    column![section_title(title), sideways(content)]
        .spacing(14)
        .into()
}

/// Content that scrolls sideways, its scrollbar hidden (Swift `showsIndicators: false`).
pub fn sideways<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    scrollable(content)
        .direction(scrollable::Direction::Horizontal(
            scrollable::Scrollbar::hidden(),
        ))
        .width(Length::Shrink)
        .into()
}

pub fn section_title<'a>(title: impl text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    text(title).size(22).font(theme::weight(Weight::Bold))
}

/// The songs among `items`, in order: the queue a click in this section plays.
pub fn songs_of(items: &[YTItem]) -> Arc<Vec<SongItem>> {
    Arc::new(
        items
            .iter()
            .filter_map(|item| match item {
                YTItem::Song(song) => Some(song.clone()),
                YTItem::Episode(episode) => Some(episode_song(episode)),
                _ => None,
            })
            .collect(),
    )
}

/// A podcast episode as a queue entry.
pub fn episode_song(episode: &EpisodeItem) -> SongItem {
    SongItem {
        video_id: episode.video_id.clone(),
        title: episode.title.clone(),
        artists: episode.artists.clone(),
        duration: episode.duration,
        thumbnail_url: episode.thumbnail_url.clone(),
        music_video_type: Some("MUSIC_VIDEO_TYPE_PODCAST_EPISODE".into()),
        ..SongItem::default()
    }
}

/// What a click on `item` does: play it within `songs`, or open its page.
pub fn open(item: &YTItem, songs: &Arc<Vec<SongItem>>) -> Option<Message> {
    match item {
        YTItem::Song(_) | YTItem::Episode(_) => {
            let id = item.video_id()?;
            let index = songs.iter().position(|song| song.video_id == id)?;
            Some(Message::PlayQueue(songs.clone(), index))
        }
        YTItem::Album(album) => Some(Message::Navigate(Route::Album(album.browse_id.clone()))),
        YTItem::Artist(artist) => Some(Message::Navigate(Route::Artist(artist.browse_id.clone()))),
        YTItem::Playlist(playlist) => Some(Message::Navigate(Route::Playlist(playlist.id.clone()))),
        YTItem::Podcast(podcast) => {
            Some(Message::Navigate(Route::Podcast(podcast.browse_id.clone())))
        }
    }
}

/// Album, playlist, artist… tile: cover with title and subtitle below.
/// `lift` leaves room above the cover for a playlist's layered edges; a row
/// with a playlist lifts every card, so the covers stay aligned (Swift
/// `reservesPlaylistLift`).
pub fn tile<'a>(
    covers: &'a Covers,
    item: &'a YTItem,
    subtitle: String,
    songs: &Arc<Vec<SongItem>>,
    playing: bool,
    lift: bool,
) -> Element<'a, Message> {
    let round = matches!(item, YTItem::Artist(_));
    let art = cover(
        covers,
        item.thumbnail_url(),
        TILE,
        if round { TILE / 2.0 } else { CARD_RADIUS },
    );
    let art: Element<'a, Message> = if lift {
        let mut layers = Stack::new().push(Space::new().width(TILE).height(TILE + PLAYLIST_LIFT));
        if matches!(item, YTItem::Playlist(_)) {
            layers = layers.push(playlist_edges(TILE, EDGE_STEP, EDGE_INSET, CARD_RADIUS));
        }
        layers
            .push(container(art).padding(Padding::ZERO.top(PLAYLIST_LIFT)))
            .into()
    } else {
        art
    };
    let content = column![
        art,
        text(fit(item.title(), TILE, 14.0))
            .size(14)
            .font(theme::weight(Weight::Medium))
            .color(title_color(playing))
            .wrapping(text::Wrapping::None),
        // A fully saved album or playlist shows Swift's `DownloadedGlyph` after the subtitle.
        row![
            text(fit(&subtitle, TILE - 24.0, 13.0))
                .size(13)
                .color(theme::secondary())
                .wrapping(text::Wrapping::None),
            Space::new().width(Length::Fill),
            downloaded_glyph(item),
        ],
    ]
    .spacing(4)
    .width(TILE)
    .clip(true);
    song_menu(item, clickable(content, open(item, songs), 6.0))
}

/// Swift `PlaylistEdgeMetrics` for a tile's cover.
const EDGE_STEP: f32 = 4.0;
const EDGE_INSET: f32 = 12.0;
const PLAYLIST_LIFT: f32 = 2.0 * EDGE_STEP;

/// A row of these items lifts its tiles for a playlist's edges.
pub fn lifts(items: &[YTItem]) -> bool {
    items.iter().any(|item| matches!(item, YTItem::Playlist(_)))
}

/// Swift `PlaylistEdges`, a playlist's mark: two narrower cards peeking out
/// `step` apart above a `size` cover, in Swift's dark `systemGray4` and
/// `systemGray2`. It is `2 * step` taller than the cover, which sits at its bottom.
pub fn playlist_edges<'a>(size: f32, step: f32, inset: f32, radius: f32) -> iced::widget::Svg<'a> {
    let height = size + 2.0 * step;
    let doc = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size} {height}"><rect x="{back_x}" width="{back_w}" height="{size}" rx="{radius}" fill="#3A3A3C"/><rect x="{inset}" y="{step}" width="{front_w}" height="{size}" rx="{radius}" fill="#636366"/></svg>"##,
        back_x = 2.0 * inset,
        back_w = size - 4.0 * inset,
        front_w = size - 2.0 * inset,
    );
    svg(svg::Handle::from_memory(doc.into_bytes()))
        .width(size)
        .height(height)
}

fn downloaded_glyph<'a>(item: &YTItem) -> Element<'a, Message> {
    if !matches!(item, YTItem::Album(_) | YTItem::Playlist(_))
        || !crate::downloads::is_complete(item.id())
    {
        return Space::new().into();
    }
    svg(svg::Handle::from_memory(crate::downloads::icons::DOWNLOAD))
        .width(14)
        .height(14)
        .style(|_, _| svg::Style {
            color: Some(theme::accent()),
        })
        .into()
}

/// Song in a songs-only section (Quick picks): a compact cell.
pub fn song_cell<'a>(
    covers: &'a Covers,
    item: &'a YTItem,
    songs: &Arc<Vec<SongItem>>,
    playing: bool,
) -> Element<'a, Message> {
    let content = row![
        cover(covers, item.thumbnail_url(), ROW_COVER, ROW_RADIUS),
        column![
            text(fit(item.title(), SONG_TEXT, 14.0))
                .size(14)
                .font(theme::weight(Weight::Medium))
                .color(title_color(playing))
                .wrapping(text::Wrapping::None),
            text(fit(&subtitle(item), SONG_TEXT, 13.0))
                .size(13)
                .color(theme::secondary())
                .wrapping(text::Wrapping::None),
        ]
        .spacing(2)
        .clip(true),
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .width(SONG_TEXT + ROW_COVER + 12.0);
    song_menu(item, clickable(content, open(item, songs), 8.0))
}

/// Teal for the playing song's title, white otherwise.
fn title_color(playing: bool) -> Color {
    if playing {
        theme::accent()
    } else {
        theme::text()
    }
}

/// Height of a `track_row`.
pub const TRACK_ROW: f32 = 52.0;

/// Full-width track row of an album, playlist or the queue: number or cover,
/// title, `subtitle` (usually the artists), length. `playing` highlights the
/// current song. `queue` is the text width in the queue panel's narrow
/// column; the song menu then offers Remove from Queue.
pub fn track_row<'a>(
    covers: &'a Covers,
    songs: &Arc<Vec<SongItem>>,
    index: usize,
    show_cover: bool,
    playing: bool,
    subtitle: String,
    queue: Option<f32>,
) -> Element<'a, Message> {
    let song = &songs[index];
    // In a narrow column the text ends with an ellipsis instead of a cut glyph.
    let (title, subtitle) = match queue {
        Some(width) => (fit(&song.title, width, 14.0), fit(&subtitle, width, 13.0)),
        None => (song.title.clone(), subtitle),
    };
    let lead: Element<'a, Message> = if show_cover {
        cover(covers, song.thumbnail_url.as_deref(), 40.0, 6.0)
    } else {
        container(text((index + 1).to_string()).size(14).color(if playing {
            theme::accent()
        } else {
            theme::secondary()
        }))
        .center_x(28)
        .into()
    };

    let content = row![
        lead,
        column![
            text(title)
                .size(14)
                .font(theme::weight(Weight::Medium))
                .color(title_color(playing))
                .wrapping(text::Wrapping::None),
            text(subtitle)
                .size(13)
                .color(theme::secondary())
                .wrapping(text::Wrapping::None),
        ]
        .spacing(2)
        .width(Length::Fill)
        .clip(true),
        text(if song.duration > 0 {
            clock(song.duration as f64)
        } else {
            String::new()
        })
        .size(13)
        .color(theme::secondary()),
    ]
    .spacing(14)
    .align_y(Alignment::Center)
    .height(TRACK_ROW);
    crate::song_menu::on_right_click(
        clickable(
            container(content).padding([0, 8]),
            Some(Message::PlayQueue(songs.clone(), index)),
            0.0,
        ),
        song,
        queue.map(|_| index),
    )
}

/// A song item opens its menu on right-click; other items are left as they are.
fn song_menu<'a>(item: &YTItem, element: Element<'a, Message>) -> Element<'a, Message> {
    match item {
        YTItem::Song(song) => crate::song_menu::on_right_click(element, song, None),
        YTItem::Album(_) | YTItem::Playlist(_) | YTItem::Artist(_) => {
            crate::collections::on_right_click(element, item)
        }
        _ => element,
    }
}

/// Big header of a detail page: cover, title, subtitle lines, play button.
pub fn header<'a>(
    covers: &'a Covers,
    thumbnail: Option<&str>,
    round: bool,
    title: &'a str,
    lines: Vec<String>,
    play: Option<Message>,
) -> Element<'a, Message> {
    let art = cover(
        covers,
        thumbnail,
        HEADER_COVER,
        if round { HEADER_COVER / 2.0 } else { 14.0 },
    );
    header_with(art, title, lines, play, None)
}

const HEADER_COVER: f32 = 220.0;

/// `header` with its own cover element and a row of action pills under Play.
pub fn header_with<'a>(
    art: Element<'a, Message>,
    title: &'a str,
    lines: Vec<String>,
    play: Option<Message>,
    actions: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut info = column![text(title).size(34).font(theme::weight(Weight::Bold))].spacing(6);
    for line in lines.into_iter().filter(|line| !line.is_empty()) {
        info = info.push(text(line).size(14).color(theme::secondary()));
    }
    if let Some(play) = play {
        info = info.push(Space::new().height(10)).push(accent_button(
            "Play",
            Some(crate::icons::PLAY),
            Some(play),
        ));
    }
    if let Some(actions) = actions {
        info = info.push(actions);
    }
    row![art, info.width(Length::Fill)]
        .spacing(28)
        .align_y(Alignment::End)
        .into()
}

/// The cover once downloaded, a dark square until then.
pub fn cover<'a>(
    covers: &'a Covers,
    url: Option<&str>,
    size: f32,
    radius: f32,
) -> Element<'a, Message> {
    match url.and_then(|url| covers.get(url)) {
        Some(handle) => image(handle.clone())
            .width(size)
            .height(size)
            .content_fit(ContentFit::Cover)
            .border_radius(radius)
            .into(),
        None => container(Space::new())
            .width(size)
            .height(size)
            .style(move |_| container::Style {
                background: Some(Background::Color(theme::placeholder())),
                border: Border::default().rounded(radius),
                ..container::Style::default()
            })
            .into(),
    }
}

pub fn subtitle(item: &YTItem) -> String {
    match item {
        YTItem::Song(song) => artists(&song.artists),
        YTItem::Album(album) => {
            let names = artists(&album.artists);
            match album.year {
                Some(year) if names.is_empty() => year.to_string(),
                Some(year) => format!("{names} • {year}"),
                None => names,
            }
        }
        YTItem::Artist(_) => "Artist".to_owned(),
        YTItem::Playlist(playlist) => playlist
            .author
            .clone()
            .unwrap_or_else(|| "Playlist".to_owned()),
        YTItem::Podcast(_) => "Podcast".to_owned(),
        YTItem::Episode(episode) => artists(&episode.artists),
    }
}

pub fn artists(artists: &[YTArtist]) -> String {
    artists
        .iter()
        .map(|artist| artist.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// "3 h 12 min" or "42 min" for a total length in seconds.
pub fn total_length(seconds: i64) -> String {
    let minutes = seconds / 60;
    match (minutes / 60, minutes % 60) {
        (0, 0) => String::new(),
        (0, m) => format!("{m} min"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// Shortens `text` with an ellipsis so it fits `width` at font `size`.
// ponytail: estimates Inter's average glyph width (0.55 em) instead of
// measuring; wide glyphs (W, CJK) can still clip. Measure with the renderer's
// paragraph if that shows.
pub fn fit(text: &str, width: f32, size: f32) -> String {
    let max = (width / (size * 0.55)).floor() as usize;
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let kept: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", kept.trim_end())
}

/// "3:51", or "1:57:00" from an hour on.
pub fn clock(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

pub fn centered<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .padding(CONTENT_PADDING)
        .center(Length::Fill)
        .into()
}

/// "Loading…" or an error with a retry button, for a page that has no data yet.
pub fn status<'a>(error: Option<&'a str>, retry: Message) -> Element<'a, Message> {
    match error {
        None => centered(text("Loading…").color(theme::secondary())),
        Some(error) => centered(
            column![
                text("This page could not load")
                    .size(18)
                    .font(theme::weight(Weight::Bold)),
                text(error).size(13).color(theme::secondary()),
                pill_button("Try again", retry),
            ]
            .spacing(10)
            .align_x(Alignment::Center),
        ),
    }
}

pub fn icon<'a>(bytes: &'static [u8], size: f32) -> svg::Svg<'a> {
    svg(svg::Handle::from_memory(bytes))
        .width(size)
        .height(size)
        .style(|_, _| svg::Style {
            color: Some(theme::text()),
        })
}

/// A clickable area with the hover and press wash; inert when `message` is `None`.
pub fn clickable<'a>(
    content: impl Into<Element<'a, Message>>,
    message: Option<Message>,
    pad: f32,
) -> Element<'a, Message> {
    button(content)
        .padding(pad)
        .on_press_maybe(message)
        .style(|_, status| button::Style {
            background: match status {
                button::Status::Hovered => Some(Background::Color(theme::hover())),
                button::Status::Pressed => Some(Background::Color(theme::pressed())),
                _ => None,
            },
            border: Border::default().rounded(12),
            text_color: theme::text(),
            ..button::Style::default()
        })
        .into()
}

pub fn pill_button<'a>(label: &'a str, message: Message) -> Element<'a, Message> {
    button(text(label).size(14).font(theme::weight(Weight::Medium)))
        .padding([8, 16])
        .on_press(message)
        .style(|_, status| button::Style {
            background: Some(Background::Color(if status == button::Status::Hovered {
                theme::pressed()
            } else {
                theme::hover()
            })),
            border: Border::default().rounded(crate::theme::PILL),
            text_color: theme::text(),
            ..button::Style::default()
        })
        .into()
}

/// A filter chip (Swift `FilterChipBar`): white when selected.
pub fn chip<'a>(label: &'a str, selected: bool, message: Message) -> Element<'a, Message> {
    button(text(label).size(14).font(theme::weight(Weight::Medium)))
        .padding([7, 16])
        .on_press(message)
        .style(move |_, status| button::Style {
            // Swift `FilterChipBar`: the selected chip in the accent.
            background: Some(Background::Color(match (selected, status) {
                (true, _) => theme::accent(),
                (false, button::Status::Hovered) => theme::pressed(),
                (false, _) => theme::hover(),
            })),
            border: Border::default().rounded(crate::theme::PILL),
            text_color: if selected {
                theme::background()
            } else {
                theme::text()
            },
            ..button::Style::default()
        })
        .into()
}

/// Teal button with dark text: white on teal is too faint to read.
pub fn accent_button<'a>(
    label: &'a str,
    icon_bytes: Option<&'static [u8]>,
    message: Option<Message>,
) -> Element<'a, Message> {
    let mut content = row![].spacing(8).align_y(Alignment::Center);
    if let Some(bytes) = icon_bytes {
        content = content.push(icon(bytes, 16.0).style(|_, _| svg::Style {
            color: Some(theme::background()),
        }));
    }
    button(content.push(text(label).size(15).font(theme::weight(Weight::Bold))))
        .padding([10, 22])
        .on_press_maybe(message)
        .style(|_, status| button::Style {
            background: Some(Background::Color(match status {
                button::Status::Hovered => theme::accent_hover(),
                button::Status::Disabled => Color {
                    a: 0.4,
                    ..theme::accent()
                },
                _ => theme::accent(),
            })),
            border: Border::default().rounded(crate::theme::PILL),
            text_color: theme::background(),
            ..button::Style::default()
        })
        .into()
}

/// A text field on the dark glass: teal outline while focused.
pub fn field_style(_: &iced::Theme, status: text_input::Status) -> text_input::Style {
    text_input::Style {
        background: Background::Color(theme::field()),
        border: Border::default().rounded(14).width(1).color(match status {
            text_input::Status::Focused { .. } => Color {
                a: 0.6,
                ..theme::accent()
            },
            _ => theme::hover(),
        }),
        icon: theme::secondary(),
        placeholder: theme::secondary(),
        value: theme::text(),
        selection: Color {
            a: 0.4,
            ..theme::accent()
        },
    }
}

/// A glass panel: the glass under `content`, both filling `width` × `height`.
pub fn glass_panel<'a>(
    id: u64,
    radius: f32,
    width: Length,
    height: Length,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    stack![
        glass::glass(id, radius, theme::glass_tint()),
        content.into()
    ]
    .width(width)
    .height(height)
    .into()
}

/// Glass sized to `content`: the content lays out first, the glass under it.
pub fn glass_hug<'a>(
    id: u64,
    radius: f32,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    stack![content.into()]
        .push_under(glass::glass(id, radius, theme::glass_tint()))
        .into()
}

/// A faint wash of the accent behind everything. `fade.wgsl` repeats its gradient.
pub fn wash<'a>() -> Element<'a, Message> {
    let (from, to) = theme::wash();
    let gradient = Linear::new(Radians(2.4))
        .add_stop(0.0, Color { a: 0.30, ..from })
        .add_stop(0.55, Color { a: 0.08, ..to })
        .add_stop(1.0, Color::TRANSPARENT);
    container(Space::new())
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: Some(Background::Gradient(Gradient::Linear(gradient))),
            ..container::Style::default()
        })
        .into()
}

/// A size for people: `12.5 MB`, decimal units like the Swift `ByteCountFormatter`.
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1000 {
        return format!("{bytes} bytes");
    }
    let mut value = bytes as f64 / 1000.0;
    let mut unit = 0;
    // 999.96 prints as 1000.0: that is already the next unit.
    while value >= 999.95 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

/// SwiftUI's `spring(duration:bounce:)` going from 0 to 1, `t` seconds in:
/// stiffness (2π / duration)², damped to `1 - bounce` of critical.
pub fn spring(t: f32, duration: f32, bounce: f32) -> f32 {
    let omega = std::f32::consts::TAU / duration;
    let zeta = 1.0 - bounce;
    let damped = omega * (1.0 - zeta * zeta).sqrt();
    let decay = (-zeta * omega * t).exp();
    1.0 - decay * ((damped * t).cos() + zeta * omega / damped * (damped * t).sin())
}

#[cfg(test)]
mod format_bytes_tests {
    use super::format_bytes;

    #[test]
    fn sizes_use_decimal_units() {
        assert_eq!(format_bytes(0), "0 bytes");
        assert_eq!(format_bytes(999), "999 bytes");
        assert_eq!(format_bytes(12_500_000), "12.5 MB");
        assert_eq!(format_bytes(3_200_000_000), "3.2 GB");
    }

    #[test]
    fn a_size_that_rounds_up_to_1000_moves_to_the_next_unit() {
        assert_eq!(format_bytes(999_999), "1.0 MB");
        assert_eq!(format_bytes(999_950_000), "1.0 GB");
    }
}
