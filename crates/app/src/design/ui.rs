//! Widgets shared by the pages: covers, tiles, song rows, buttons, text helpers.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::design::focus::button;
use iced::font::Weight;
use iced::widget::{
    Space, Stack, column, container, image, pin, row, scrollable, stack, svg, text, text_input,
};
use iced::{Alignment, Background, Border, Color, ContentFit, Element, Length, Padding, Size};
use trop::network::models::yt_item::{EpisodeItem, SongItem, YTArtist, YTItem};

use crate::{Message, Route, glass, stickers, theme, woof_look};

// Cover sizes and corners from Swift `DesignTokens`, logical px. Covers are
// fetched at twice the size for HiDPI.
/// Carousel cards: Swift `artLarge` (160) made bigger for the desktop.
pub const TILE: f32 = 180.0;
/// A video's width for its height.
pub const VIDEO_SHAPE: f32 = 16.0 / 9.0;
/// Quick Picks cards and the radio dials' covers (`artMedium`).
pub const ART_MEDIUM: f32 = 115.0;
/// Song rows (`YouTubeListItemView.artSize`).
pub const ROW_COVER: f32 = 56.0;
// Radii rounder than the Swift tokens: those draw continuous (squircle)
// corners, which read rounder than iced's circular ones at the same size.
/// Song rows' covers (`YouTubeListItemView.artRadius`).
pub const ROW_RADIUS: f32 = 10.0;
/// Cards and their covers (`cardRadius`).
pub const CARD_RADIUS: f32 = 12.0;
/// Width of the text next to a row cover in a song cell.
pub const SONG_TEXT: f32 = 216.0;
/// A `song_cell` with its cover, its gap and its padding.
const SONG_ROW: f32 = SONG_TEXT + ROW_COVER + 28.0;

/// Downloaded covers by their original URL.
pub type Covers = HashMap<String, image::Handle>;

/// Space around a page's scrolling content. It clears the top bar and the
/// dock: the page scrolls under both (see `fade`).
pub const CONTENT_PADDING: Padding = Padding {
    top: crate::title_bar::HEIGHT + 12.0,
    right: theme::GUTTER,
    bottom: theme::DOCK_ROOM,
    left: theme::GUTTER,
};

/// `CONTENT_PADDING`, clear of the dock.
pub fn content_padding() -> Padding {
    CONTENT_PADDING
}

/// Id of the page scrollable: navigation saves and restores its offset.
pub const PAGE_SCROLL: &str = "page";

/// A page's scrolling column of sections.
pub fn scroll_page<'a>(sections: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    let mut padding = content_padding();
    if theme::page_cover().is_some() {
        // `header_with` leaves room for the cover, which starts at the top.
        padding.top = 0.0;
    }
    scrollable(column(sections).spacing(40).padding(padding))
        .id(PAGE_SCROLL)
        .on_scroll(|viewport| Message::PageScrolled(viewport.absolute_offset().y))
        .direction(theme::scrollbar())
        .style(theme::page_scroll_style)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// Around a tile and a `media_row`, for their hover.
pub const TILE_PAD: f32 = 6.0;
pub const ROW_PAD: f32 = 8.0;

/// After a video's address in `Covers`: its whole picture, for a wide card.
/// Without it, the cover is square.
pub const WIDE: &str = "#wide";

/// The covers of a shelf's first items. The cards of videos can be square or
/// wide.
pub fn cover_urls(
    items: &[YTItem],
    limit: usize,
    are_videos: bool,
) -> impl Iterator<Item = String> + '_ {
    let urls = items.iter().take(limit).filter_map(YTItem::thumbnail_url);
    urls.flat_map(move |url| {
        let wide = are_videos.then(|| format!("{url}{WIDE}"));
        std::iter::once(url.to_owned()).chain(wide)
    })
}

/// The account's liked songs, for the cards' hearts; `None` for a guest.
pub type Likes<'a> = Option<&'a HashSet<String>>;

/// A song card's heart, and its gap from the title and artist.
const HEART: f32 = 30.0;
/// The heart sticker inside it.
const HEART_STICKER: f32 = 20.0;
const HEART_GAP: f32 = 6.0;

fn card_list<'a>(
    covers: &'a Covers,
    items: &'a [YTItem],
    songs: &Arc<Vec<SongItem>>,
    playing: Option<&str>,
    likes: Likes<'a>,
    wide: bool,
) -> iced::widget::Row<'a, Message> {
    let size = Size::new(if wide { TILE * VIDEO_SHAPE } else { TILE }, TILE);
    cards(covers, items, songs, playing, likes, size)
}

/// `size` is the pictures': wide for videos.
pub fn cards<'a>(
    covers: &'a Covers,
    items: &'a [YTItem],
    songs: &Arc<Vec<SongItem>>,
    playing: Option<&str>,
    likes: Likes<'a>,
    size: Size,
) -> iced::widget::Row<'a, Message> {
    let lift = lifts(items);
    iced::widget::Row::with_children(items.iter().map(|item| {
        let is_playing = playing.is_some() && item.video_id() == playing;
        card(
            covers,
            item,
            subtitle(item),
            songs,
            is_playing,
            lift,
            size,
            likes,
        )
    }))
}

/// What a search found: tiles, or compact song cells when every item is a
/// song. The song whose id is `playing` shows its title in teal.
pub fn found_items<'a>(
    covers: &'a Covers,
    items: &'a [YTItem],
    playing: Option<&str>,
) -> Element<'a, Message> {
    let no_songs = Arc::default();
    let is_playing = |item: &YTItem| playing.is_some() && item.video_id() == playing;
    if items.iter().all(|item| matches!(item, YTItem::Song(_))) {
        iced::widget::Row::with_children(
            items
                .iter()
                .map(|item| song_cell(covers, item, &no_songs, is_playing(item))),
        )
        .spacing(12)
        .wrap()
        .vertical_spacing(4)
        .into()
    } else {
        card_list(covers, items, &no_songs, playing, None, false)
            .spacing(20)
            .wrap()
            .vertical_spacing(24)
            .into()
    }
}

/// What a shelf shows its items as.
#[derive(PartialEq)]
pub enum Shelf {
    /// Songs, stacked four high.
    Rows,
    Cards,
    /// Wide cards.
    Videos,
}

/// Swift `HorizontalSection`: a titled shelf that scrolls sideways. A click on
/// one of `songs` plays them all from there; see `open`.
pub fn shelf<'a>(
    covers: &'a Covers,
    title: &'a str,
    items: &'a [YTItem],
    shape: Shelf,
    songs: &Arc<Vec<SongItem>>,
    playing: Option<&str>,
    likes: Likes<'a>,
) -> Element<'a, Message> {
    let content: Element<'a, Message> = if shape == Shelf::Rows {
        let is_playing = |item: &YTItem| playing.is_some() && item.video_id() == playing;
        iced::widget::Row::with_children(items.chunks(4).map(|column| {
            iced::widget::Column::with_children(
                column
                    .iter()
                    .map(|item| song_cell(covers, item, songs, is_playing(item))),
            )
            .spacing(4)
            .into()
        }))
        .spacing(12)
        .into()
    } else {
        card_list(covers, items, songs, playing, likes, shape == Shelf::Videos)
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
    crate::design::drag::drag(
        scrollable(content)
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::hidden(),
            ))
            .width(Length::Shrink),
    )
}

pub fn section_title<'a>(title: impl text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    text(title).size(22).font(theme::weight(Weight::Bold))
}

/// The songs among `items`, in order, to play as a queue.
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

/// What a click on `item` does: open its page, or play it within `songs`. One
/// that isn't among them plays with its radio.
pub fn open(item: &YTItem, songs: &Arc<Vec<SongItem>>) -> Option<Message> {
    match item {
        YTItem::Song(_) | YTItem::Episode(_) if !is_playable(item) => None,
        YTItem::Song(_) | YTItem::Episode(_) => {
            let id = item.video_id()?;
            Some(match songs.iter().position(|song| song.video_id == id) {
                Some(index) => Message::PlayQueue(songs.clone(), index),
                None => Message::PlayWithRadio(Box::new(match item {
                    YTItem::Song(song) => song.clone(),
                    YTItem::Episode(episode) => episode_song(episode),
                    _ => return None,
                })),
            })
        }
        YTItem::Album(album) => Some(Message::Navigate(Route::Album(album.browse_id.clone()))),
        YTItem::Artist(artist) => Some(Message::Navigate(Route::Artist(artist.browse_id.clone()))),
        // YouTube's own Liked Music is the app's Liked Songs.
        YTItem::Playlist(playlist) if is_liked(&playlist.id) => {
            Some(Message::Navigate(Route::LikedSongs))
        }
        YTItem::Playlist(playlist) => Some(Message::Navigate(Route::Playlist(playlist.id.clone()))),
        YTItem::Podcast(podcast) => {
            Some(Message::Navigate(Route::Podcast(podcast.browse_id.clone())))
        }
    }
}

/// YouTube's Liked Music playlist, by its id.
pub fn is_liked(id: &str) -> bool {
    matches!(id, "LM" | "VLLM")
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
    side: f32,
) -> Element<'a, Message> {
    let size = Size::new(side, side);
    card(covers, item, subtitle, songs, playing, lift, size, None)
}

/// A `tile`, or a video's card: its picture is wider than it's high.
#[allow(clippy::too_many_arguments)]
fn card<'a>(
    covers: &'a Covers,
    item: &'a YTItem,
    subtitle: String,
    songs: &Arc<Vec<SongItem>>,
    playing: bool,
    lift: bool,
    size: Size,
    likes: Likes<'a>,
) -> Element<'a, Message> {
    let round = matches!(item, YTItem::Artist(_));
    let shown = shown(is_playable(item));
    let Size { width, height } = size;
    let radius = if round { height / 2.0 } else { CARD_RADIUS };
    let url = item.thumbnail_url();
    let picture = if width > height {
        url.and_then(|url| covers.get(&format!("{url}{WIDE}")))
    } else {
        url.and_then(|url| covers.get(url))
    };
    let art = faded_picture(picture, size, radius, shown);
    let art = marked(art, width, is_saved(item), false);
    let art: Element<'a, Message> = if lift {
        let mut layers =
            Stack::new().push(Space::new().width(width).height(height + PLAYLIST_LIFT));
        if matches!(item, YTItem::Playlist(_)) {
            layers = layers.push(playlist_edges(width, EDGE_STEP, EDGE_INSET, CARD_RADIUS));
        }
        layers
            .push(container(art).padding(Padding::ZERO.top(PLAYLIST_LIFT)))
            .into()
    } else {
        art
    };
    let heart = match (item, likes) {
        (YTItem::Song(song), Some(likes)) => Some(heart(song, likes.contains(&song.video_id))),
        _ => None,
    };
    let text_width = if heart.is_some() {
        width - HEART - HEART_GAP
    } else {
        width
    };
    let words = column![
        text(fit(item.title(), text_width, 14.0))
            .size(14)
            .font(theme::weight(Weight::Medium))
            .color(title_color(playing).scale_alpha(shown))
            .wrapping(text::Wrapping::None),
        text(fit(&subtitle, text_width, 13.0))
            .size(13)
            .color(theme::secondary().scale_alpha(shown))
            .wrapping(text::Wrapping::None),
    ]
    .spacing(4)
    .width(text_width)
    .clip(true);
    let words = row![words]
        .push(heart)
        .spacing(HEART_GAP)
        .align_y(Alignment::Center);
    let content = column![art, words].spacing(4).width(width);
    item_menu(item, clickable(content, open(item, songs), TILE_PAD))
}

/// Swift `RowHeartButton`, on song cards, as WoofPlay's `VoteSticker`. Its
/// press never reaches the card.
fn heart<'a>(song: &SongItem, liked: bool) -> Element<'a, Message> {
    let heart = crate::vote::vote(
        crate::stickers::HEART,
        liked,
        HEART_STICKER,
        HEART,
        theme::missing(),
        Message::Like(Box::new(song.clone()), !liked),
    );
    let label = if liked { "Unlike" } else { "Like" };
    crate::downloads::downloads::hint(heart, label.to_owned())
}

/// Swift `PlaylistEdgeMetrics` for a tile's cover.
pub const EDGE_STEP: f32 = 4.0;
pub const EDGE_INSET: f32 = 12.0;
pub const PLAYLIST_LIFT: f32 = 2.0 * EDGE_STEP;

/// A row of these items lifts its tiles for a playlist's edges.
pub fn lifts(items: &[YTItem]) -> bool {
    items.iter().any(|item| matches!(item, YTItem::Playlist(_)))
}

/// Swift `PlaylistEdges`, a playlist's mark: two narrower cards peeking out
/// `step` apart above a `size` cover, in Swift's `systemGray4` and
/// `systemGray2`. It is `2 * step` taller than the cover, which sits at its bottom.
pub fn playlist_edges<'a>(size: f32, step: f32, inset: f32, radius: f32) -> iced::widget::Svg<'a> {
    let height = size + 2.0 * step;
    let (back, front) = if theme::light() {
        ("#D1D1D6", "#AEAEB2")
    } else {
        ("#3A3A3C", "#636366")
    };
    let doc = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size} {height}"><rect x="{back_x}" width="{back_w}" height="{size}" rx="{radius}" fill="{back}"/><rect x="{inset}" y="{step}" width="{front_w}" height="{size}" rx="{radius}" fill="{front}"/></svg>"##,
        back_x = 2.0 * inset,
        back_w = size - 4.0 * inset,
        front_w = size - 2.0 * inset,
    );
    svg(svg::Handle::from_memory(doc.into_bytes()))
        .width(size)
        .height(height)
}

/// The sticker for something saved on this computer, in a row.
pub const MARK: f32 = 28.0;
/// Bigger, on a cover.
pub const COVER_MARK: f32 = 36.0;
/// What a row's mark takes from its text.
const MARK_SPACE: f32 = MARK * stickers::ROOM + 14.0;
/// How far a mark sticks out past its cover's corner.
const MARK_OVERHANG: f32 = 5.0;

pub fn saved_mark<'a>(size: f32) -> svg::Svg<'a> {
    stickers::sticker(stickers::DOWNLOAD, size, 8.0)
}

/// A row's saved sticker. Just saved, it drops in from above (Swift
/// `glyphMotion(.arrowDrop)`).
fn row_mark<'a>(video_id: &str) -> Element<'a, Message> {
    const FALL: f32 = 12.0;
    let t = crate::downloads::downloads::landing(video_id);
    // Eases out: fast at first, settling at the end.
    let lift = FALL * (1.0 - t).powi(3);
    container(saved_mark(MARK).opacity((t * 2.0).min(1.0)))
        .padding(Padding::ZERO.bottom(lift))
        .into()
}

/// While `video_id` downloads, an accent tint grows behind its row with the
/// progress, with a solid bar along the bottom (Swift `DownloadCellProgressView`).
fn with_progress<'a>(row: Element<'a, Message>, video_id: &str) -> Element<'a, Message> {
    let Some(done) = crate::downloads::downloads::progress(video_id) else {
        return row;
    };
    let share = |part: f32| Length::FillPortion((part * 1000.0).round().max(1.0) as u16);
    let tint = column![
        container(Space::new())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_| container::Style::default().background(theme::accent().scale_alpha(0.18))),
        container(Space::new())
            .width(Length::Fill)
            .height(3)
            .style(|_| container::Style::default().background(theme::accent())),
    ];
    let behind = row![
        container(tint).width(share(done)).height(Length::Fill),
        Space::new().width(share(1.0 - done)),
    ]
    .height(Length::Fill);
    stack![behind, row].into()
}

/// `cover`, `width` wide, with the saved sticker over its top right corner and
/// the pin over its top left one. They don't take any space.
pub fn marked<'a>(
    cover: impl Into<Element<'a, Message>>,
    width: f32,
    is_saved: bool,
    is_pinned: bool,
) -> Element<'a, Message> {
    // The sticker's own room for its shadow isn't part of the overhang.
    let out = MARK_OVERHANG + COVER_MARK * (stickers::ROOM - 1.0) / 2.0;
    let at = |mark: svg::Svg<'a>, x: f32| pin(mark).x(x).y(-out);
    let mut layers = stack![cover.into()];
    if is_saved {
        let x = width + out - COVER_MARK * stickers::ROOM;
        layers = layers.push(at(saved_mark(COVER_MARK), x));
    }
    if is_pinned {
        let pin = stickers::sticker(stickers::PIN, COVER_MARK, -16.0);
        layers = layers.push(at(pin, -out));
    }
    layers.into()
}

/// How visible something is that can't play now (Swift `greyedOut`).
// ponytail: Swift also takes away the cover's colour. iced can't recolour a
// picture, so it only fades; a grey copy of each cover would do it.
pub const GREYED_OUT: f32 = 0.4;

/// How visible a song is.
fn shown(is_playable: bool) -> f32 {
    if is_playable { 1.0 } else { GREYED_OUT }
}

/// Only songs and episodes can be out of reach; pages always open.
fn is_playable(item: &YTItem) -> bool {
    match item {
        YTItem::Song(song) => crate::downloads::downloads::is_playable(song),
        YTItem::Episode(episode) => crate::downloads::downloads::is_reachable(&episode.video_id),
        _ => true,
    }
}

pub(crate) fn is_saved(item: &YTItem) -> bool {
    match item {
        YTItem::Song(song) => crate::downloads::downloads::is_saved(&song.video_id),
        YTItem::Episode(episode) => crate::downloads::downloads::is_saved(&episode.video_id),
        YTItem::Album(_) | YTItem::Playlist(_) => {
            crate::downloads::downloads::is_complete(item.id())
        }
        _ => false,
    }
}

/// Song in a songs-only section (Quick picks): a compact cell.
pub fn song_cell<'a>(
    covers: &'a Covers,
    item: &'a YTItem,
    songs: &Arc<Vec<SongItem>>,
    playing: bool,
) -> Element<'a, Message> {
    let press = open(item, songs);
    media_row(covers, item, &subtitle(item), press, playing, SONG_ROW)
}

/// The cover beside the title and `subtitle`, `width` px wide.
pub fn media_row<'a>(
    covers: &'a Covers,
    item: &'a YTItem,
    subtitle: &str,
    on_press: Option<Message>,
    playing: bool,
    width: f32,
) -> Element<'a, Message> {
    const GAP: f32 = 12.0;
    let mut room = width - 2.0 * ROW_PAD - ROW_COVER - GAP;
    if is_saved(item) {
        room -= MARK_SPACE;
    }
    let shown = shown(is_playable(item));
    let radius = if matches!(item, YTItem::Artist(_)) {
        ROW_COVER / 2.0
    } else {
        ROW_RADIUS
    };
    let content = row![
        faded_cover(covers, item.thumbnail_url(), ROW_COVER, radius, shown),
        column![
            text(fit(item.title(), room, 14.0))
                .size(14)
                .font(theme::weight(Weight::Medium))
                .color(title_color(playing).scale_alpha(shown))
                .wrapping(text::Wrapping::None),
            text(fit(subtitle, room, 13.0))
                .size(13)
                .color(theme::secondary().scale_alpha(shown))
                .wrapping(text::Wrapping::None),
        ]
        .spacing(2)
        .width(Length::Fill)
        .clip(true),
    ]
    .push(is_saved(item).then(|| saved_mark(MARK)))
    .spacing(GAP)
    .align_y(Alignment::Center)
    .width(width - 2.0 * ROW_PAD);
    item_menu(item, clickable(content, on_press, ROW_PAD))
}

/// Teal for the playing song's title, white otherwise.
fn title_color(playing: bool) -> Color {
    if playing {
        theme::accent_text()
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
    SongRow {
        subtitle,
        room: queue,
        show_cover,
        in_queue: queue.is_some(),
        ..SongRow::new(covers, songs, index, playing)
    }
    .view()
}

/// A row where every song is saved, so none has the mark.
pub fn saved_row<'a>(
    covers: &'a Covers,
    songs: &Arc<Vec<SongItem>>,
    index: usize,
    playing: bool,
) -> Element<'a, Message> {
    SongRow {
        shows_mark: false,
        ..SongRow::new(covers, songs, index, playing)
    }
    .view()
}

/// What a song's row has beside its text: the cover, the gaps and padding,
/// and the widest end.
pub const SONG_CHROME: f32 = 40.0 + 2.0 * 14.0 + 16.0 + 44.0;

/// A song outside the queue in a column `width` px wide: its cover, title and
/// artists, with `end` at the end.
pub fn song_line<'a>(
    covers: &'a Covers,
    songs: &Arc<Vec<SongItem>>,
    index: usize,
    playing: bool,
    end: String,
    width: f32,
    with_radio: bool,
) -> Element<'a, Message> {
    SongRow {
        end,
        with_radio,
        room: Some((width - SONG_CHROME).max(0.0)),
        ..SongRow::new(covers, songs, index, playing)
    }
    .view()
}

/// The row they all draw.
struct SongRow<'a> {
    covers: &'a Covers,
    songs: &'a Arc<Vec<SongItem>>,
    index: usize,
    playing: bool,
    subtitle: String,
    end: String,
    /// Room for the text in a column: it ends with an ellipsis there instead
    /// of a cut glyph.
    room: Option<f32>,
    /// Its cover, or its number.
    show_cover: bool,
    shows_mark: bool,
    in_queue: bool,
    /// A click plays it and its radio, instead of the list.
    with_radio: bool,
}

impl<'a> SongRow<'a> {
    fn new(covers: &'a Covers, songs: &'a Arc<Vec<SongItem>>, index: usize, playing: bool) -> Self {
        let song = &songs[index];
        Self {
            covers,
            songs,
            index,
            playing,
            subtitle: artists(&song.artists),
            end: if song.duration > 0 {
                clock(song.duration as f64)
            } else {
                String::new()
            },
            room: None,
            show_cover: true,
            shows_mark: true,
            in_queue: false,
            with_radio: false,
        }
    }

    /// Nothing in it borrows the songs, so it can outlive them.
    fn view<'b>(self) -> Element<'b, Message> {
        let song = &self.songs[self.index];
        let is_playable = crate::downloads::downloads::is_playable(song);
        // The queue's own song stays as it is.
        let shown = shown(is_playable || self.in_queue && self.playing);
        let lead = self.lead(song, shown);
        let play = self.play_message(song);
        let is_marked = self.shows_mark && crate::downloads::downloads::is_saved(&song.video_id);
        let mark = if is_marked { MARK_SPACE } else { 0.0 };
        let (title, subtitle) = match self.room.map(|room| room - mark) {
            Some(room) => (
                fit(&song.title, room, 14.0),
                fit(&self.subtitle, room, 13.0),
            ),
            None => (song.title.clone(), self.subtitle),
        };
        let secondary = theme::secondary().scale_alpha(shown);
        let content = row![
            lead,
            column![
                text(title)
                    .size(14)
                    .font(theme::weight(Weight::Medium))
                    .color(title_color(self.playing).scale_alpha(shown))
                    .wrapping(text::Wrapping::None),
                text(subtitle)
                    .size(13)
                    .color(secondary)
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(2)
            .width(Length::Fill)
            .clip(true),
        ]
        .push(is_marked.then(|| row_mark(&song.video_id)))
        .push(text(self.end).size(13).color(secondary))
        .spacing(14)
        .align_y(Alignment::Center)
        .height(TRACK_ROW);
        let row = clickable(
            container(content).padding([0, 8]),
            is_playable.then_some(play),
            0.0,
        );
        let row = with_progress(row, &song.video_id);
        let place = Some((self.songs.clone(), self.index));
        crate::song_menu::on_right_click(row, song, place)
    }

    /// The row's start: the song's cover, or its number in the list.
    fn lead<'b>(&self, song: &SongItem, shown: f32) -> Element<'b, Message> {
        if self.show_cover {
            return faded_cover(self.covers, song.thumbnail_url.as_deref(), 40.0, 6.0, shown);
        }
        let color = if self.playing {
            theme::accent_text()
        } else {
            theme::secondary()
        };
        let number = text((self.index + 1).to_string()).size(14);
        container(number.color(color.scale_alpha(shown)))
            .center_x(28)
            .into()
    }

    /// What a click sends: the song and its radio, or the list from the song.
    fn play_message(&self, song: &SongItem) -> Message {
        if self.with_radio {
            Message::PlayWithRadio(Box::new(song.clone()))
        } else {
            Message::PlayQueue(self.songs.clone(), self.index)
        }
    }
}

/// A song, episode, album, playlist or artist opens its menu on right-click.
pub fn item_menu<'a>(item: &YTItem, element: Element<'a, Message>) -> Element<'a, Message> {
    match item {
        YTItem::Song(song) => crate::song_menu::on_right_click(element, song, None),
        YTItem::Episode(episode) => {
            crate::song_menu::on_right_click(element, &episode_song(episode), None)
        }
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
    header_with(art, title, &[], lines, play, None, None)
}

pub const HEADER_COVER: f32 = 220.0;
pub const HEADER_TITLE: f32 = 34.0;

/// On a page with a big cover, the text is centred below that, without `art`.
/// Else `header` with its own cover element, the names it's `by`, which open their
/// pages, something beside Play, and a row of action pills under it.
pub fn header_with<'a>(
    art: Element<'a, Message>,
    title: &'a str,
    by: &[YTArtist],
    lines: Vec<String>,
    play: Option<Message>,
    beside_play: Option<Element<'a, Message>>,
    actions: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let (font, size) = theme::page_title().unwrap_or((theme::weight(Weight::Bold), HEADER_TITLE));
    let big_cover = theme::page_cover();
    // Basic shaping spaces a variable font's letters as in its default weight.
    let heading = text(title)
        .size(size)
        .font(font)
        .shaping(text::Shaping::Advanced);
    let mut info = match big_cover {
        Some(_) => column![heading.align_x(Alignment::Center)].align_x(Alignment::Center),
        None => column![heading],
    }
    .spacing(6);
    if !by.is_empty() {
        info = info.push(
            iced::widget::Row::with_children(by.iter().enumerate().map(|(index, artist)| {
                let comma = if index + 1 < by.len() { "," } else { "" };
                let name = text(format!("{}{comma}", artist.name))
                    .size(16)
                    .font(theme::weight(Weight::Semibold));
                let open = artist
                    .id
                    .clone()
                    .map(|id| Message::Navigate(crate::Route::Artist(id)));
                button(name)
                    .padding(0)
                    .on_press_maybe(open)
                    .style(|_, status| button::Style {
                        text_color: if status == button::Status::Hovered {
                            theme::accent_text()
                        } else {
                            theme::text()
                        },
                        ..button::Style::default()
                    })
                    .into()
            }))
            .spacing(6)
            .wrap(),
        );
    }
    for line in lines.into_iter().filter(|line| !line.is_empty()) {
        // Stronger than `secondary`: it's on the page's blurred cover.
        info = info.push(text(line).size(14).color(theme::text().scale_alpha(0.8)));
    }
    let play = play.map(|play| accent_button("Play", Some(crate::icons::PLAY), Some(play)));
    if play.is_some() || beside_play.is_some() {
        info = info.push(Space::new().height(8)).push(
            row![]
                .push(play)
                .push(beside_play)
                .spacing(8)
                .align_y(Alignment::Center),
        );
    }
    if let Some(actions) = actions {
        info = info.push(Space::new().height(0)).push(actions);
    }
    if let Some(height) = big_cover {
        return container(info.max_width(720))
            .center_x(Length::Fill)
            .padding(Padding::ZERO.top(height * crate::page_cover::TEXT_TOP))
            .into();
    }
    row![art, info.width(Length::Fill)]
        .spacing(28)
        .align_y(Alignment::End)
        .into()
}

/// The cover once downloaded, a dark square until then.
pub fn cover<'a>(
    covers: &Covers,
    url: Option<&str>,
    size: f32,
    radius: f32,
) -> Element<'a, Message> {
    faded_cover(covers, url, size, radius, 1.0)
}

fn faded_cover<'a>(
    covers: &Covers,
    url: Option<&str>,
    size: f32,
    radius: f32,
    opacity: f32,
) -> Element<'a, Message> {
    let picture = url.and_then(|url| covers.get(url));
    faded_picture(picture, Size::new(size, size), radius, opacity)
}

fn faded_picture<'a>(
    picture: Option<&image::Handle>,
    size: Size,
    radius: f32,
    opacity: f32,
) -> Element<'a, Message> {
    let picture = picture.map(|handle| {
        image(handle.clone())
            .width(size.width)
            .height(size.height)
            .content_fit(ContentFit::Cover)
            .border_radius(radius)
            .opacity(opacity)
    });
    // It stays behind the picture, which takes a few frames to decode.
    container(picture.map_or_else(|| Space::new().into(), Element::from))
        .width(size.width)
        .height(size.height)
        .style(move |_| container::Style {
            background: Some(Background::Color(theme::placeholder())),
            border: Border::default().rounded(radius),
            ..container::Style::default()
        })
        .into()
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
// ponytail: estimates glyph widths by kind (East Asian, capital, other)
// instead of measuring; a run of W can still clip. Measure with the
// renderer's paragraph if that shows.
pub fn fit(text: &str, width: f32, size: f32) -> String {
    let room = width / size;
    if self::width(text, 1.0) <= room {
        return text.to_owned();
    }
    let mut used = wide('…');
    let kept: String = text
        .chars()
        .take_while(|c| {
            used += wide(*c);
            used <= room
        })
        .collect();
    format!("{}…", kept.trim_end())
}

/// About how wide `text` is, as `fit` counts it.
pub fn width(text: &str, size: f32) -> f32 {
    text.chars().map(wide).sum::<f32>() * size
}

fn wide(c: char) -> f32 {
    match c {
        '\u{2E80}'.. => 1.0,
        c if c.is_uppercase() => 0.72,
        _ => 0.55,
    }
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
        Some(error) => centered(woof_look::empty(
            woof_look::Page::Error,
            "This page could not load",
            error,
            Some(pill_button("Try again", retry)),
        )),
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

pub fn pill_button<'a>(
    label: &'a str,
    message: impl Into<Option<Message>>,
) -> Element<'a, Message> {
    button(text(label).size(14).font(theme::weight(Weight::Medium)))
        .padding([8, 16])
        .on_press_maybe(message.into())
        .style(|_, status| button::Style {
            background: Some(Background::Color(if status == button::Status::Hovered {
                theme::pressed()
            } else {
                theme::hover()
            })),
            border: Border::default().rounded(crate::theme::PILL),
            text_color: if status == button::Status::Disabled {
                theme::secondary()
            } else {
                theme::text()
            },
            ..button::Style::default()
        })
        .into()
}

/// A filter chip (Swift `FilterChipBar`): white when selected. It shrinks
/// while pressed (Swift `ZoomPressStyle`).
pub fn chip<'a>(
    label: impl text::IntoFragment<'a>,
    selected: bool,
    message: Message,
) -> Element<'a, Message> {
    crate::design::zoom::zoom(chip_button(label, selected, message))
}

fn chip_button<'a>(
    label: impl text::IntoFragment<'a>,
    selected: bool,
    message: Message,
) -> button::Button<'a, Message> {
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
                theme::on_accent()
            } else {
                theme::text()
            },
            ..button::Style::default()
        })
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
            color: Some(theme::on_accent()),
        }));
    }
    button(content.push(text(label).size(14).font(theme::weight(Weight::Bold))))
        .padding([8, 18])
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
            text_color: theme::on_accent(),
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

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn capitals_and_east_asian_letters_are_wider() {
        assert_eq!(fit("montagem", 45.0, 10.0), "montagem");
        assert_eq!(fit("MONTAGEM", 45.0, 10.0), "MONTA…");
        assert_eq!(fit("愛してる", 40.0, 10.0), "愛してる");
        assert_eq!(fit("愛してる", 39.0, 10.0), "愛して…");
        assert_eq!(fit("any", 0.0, 10.0), "…");
    }
}

/// A family's swatch, and a shade's in the open family.
const MAIN_SWATCH: f32 = 34.0;
const SHADE_SWATCH: f32 = 28.0;

/// One swatch per accent family. The family of `chosen` opens under them with
/// all its shades, so picking a family shows its shades. Settings and the
/// share card use it.
pub fn accent_picker<'a>(
    chosen: Color,
    per_row: usize,
    pick: impl Fn(&'static str) -> Message,
) -> Element<'a, Message> {
    let family = theme::ACCENT_FAMILIES
        .iter()
        .find(|names| names.iter().any(|name| theme::accent_named(name) == chosen));
    // Every swatch gets an equal share of the width, so the rows fill it.
    let cell = |swatch: Element<'a, Message>| container(swatch).center_x(Length::Fill).into();
    let mains = theme::ACCENT_FAMILIES.chunks(per_row).map(|row| {
        let swatches = row.iter().map(|names| {
            let open = family == Some(names);
            cell(accent_swatch(
                names[0],
                chosen,
                MAIN_SWATCH,
                open,
                pick(names[0]),
            ))
        });
        iced::widget::Row::with_children(swatches)
            .width(Length::Fill)
            .into()
    });
    let mains = iced::widget::Column::with_children(mains).spacing(14);
    let shades = family.map(|names| {
        let shades = names.iter().map(|&name| {
            cell(
                column![
                    accent_swatch(name, chosen, SHADE_SWATCH, false, pick(name)),
                    text(name)
                        .size(11)
                        .color(if theme::accent_named(name) == chosen {
                            theme::text()
                        } else {
                            theme::secondary()
                        }),
                ]
                .spacing(6)
                .align_x(Alignment::Center)
                .into(),
            )
        });
        container(iced::widget::Row::with_children(shades).width(Length::Fill))
            .padding([12, 10])
            .width(Length::Fill)
            .style(|_| container::Style {
                background: Some(Background::Color(theme::placeholder())),
                border: Border::default().rounded(18),
                ..container::Style::default()
            })
    });
    column![mains]
        .push(shades)
        .spacing(14)
        .width(Length::Fill)
        .into()
}

/// A round swatch of the accent `name`: ticked when it's `chosen`, ringed
/// when `open` (its family is showing its shades).
fn accent_swatch<'a>(
    name: &'static str,
    chosen: Color,
    side: f32,
    open: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let color = theme::accent_named(name);
    let mark: Element<'a, Message> = if chosen == color {
        icon(crate::song_menu::icons::CHECK, side * 0.45)
            .style(move |_, _| svg::Style {
                color: Some(theme::on(color)),
            })
            .into()
    } else {
        Space::new().into()
    };
    let swatch = button(container(mark).center(side))
        .padding(0)
        .on_press(on_press)
        .style(move |_, status| button::Style {
            background: Some(Background::Color(color)),
            border: Border::default().rounded(theme::PILL).width(2).color(
                if status == button::Status::Hovered {
                    theme::text()
                } else {
                    Color::TRANSPARENT
                },
            ),
            ..button::Style::default()
        });
    // The ring sits a little outside the swatch, like a selected tab.
    container(swatch)
        .padding(3)
        .style(move |_| container::Style {
            border: Border::default()
                .rounded(theme::PILL)
                .width(2)
                .color(if open { color } else { Color::TRANSPARENT }),
            ..container::Style::default()
        })
        .into()
}
