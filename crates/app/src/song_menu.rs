//! The song menu (Swift `SongActionsMenu`): right-click a song, or the
//! player's More button. Like, Add to Playlist and Share in a row on top,
//! then Play Next and Add to Queue, Download, and the More, Remove from…
//! and Go To submenus. The playing song's menu also has the Sleep Timer
//! and Listen Together.

use std::time::Instant;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{self, Tree, Widget};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::font::Weight;
use iced::widget::{
    Space, button, column, container, mouse_area, row, scrollable, svg, text, text_input,
};
use iced::{
    Alignment, Background, Border, Element, Event, Length, Padding, Point, Rectangle, Size, Vector,
};
use trop::audio::sleep_timer::{self, SleepTimer};
use trop::database::entities::playlist_entity::PlaylistEntity;
use trop::networking::models::yt_item::{SongItem, YTArtist};
use trop::services::artist_kind_service;
use trop::services::personalization_service::{RadioOptions, RadioStyle};

use crate::services::SongDetails;
use crate::{Message, Route, theme, ui};

const WIDTH: f32 = 232.0;
/// Song Details lists long values: its panel is wider.
const DETAILS_WIDTH: f32 = 380.0;
pub(crate) const ITEM: f32 = 36.0;
pub(crate) const PAD: f32 = 6.0;
/// The glass shader's id for the menu panel (1–3 are the sidebar, player bar and queue).
pub(crate) const GLASS: u64 = 4;

/// An open menu.
pub struct Menu {
    pub song: SongItem,
    /// Window position of the click; the menu opens there.
    pub at: Point,
    /// The song's place in the queue, when the menu came from the queue panel.
    pub queue_index: Option<usize>,
    pub page: Page,
    /// Window position of the click that opened `page`: a submenu lands there.
    pub opened_at: Point,
}

/// What the menu panel lists.
#[derive(Clone, Debug)]
pub enum Page {
    Actions,
    /// After Add to Playlist: the playlists, `None` while they load.
    Playlists(Option<Vec<PlaylistEntity>>),
    /// New Playlist from Add to Playlist: the name typed so far.
    NewPlaylist(String),
    Sleep,
    /// Swift's More submenu: Start Radio, Pin, Share Lyrics Card.
    More,
    /// Swift's Remove from… submenu: the queue and the download.
    Remove,
    /// Swift's Go To submenu: Artist, Album, Similar Songs, Song Details.
    GoTo,
    /// Swift `RadioOptionsSheet`: the options Start Radio uses.
    Radio(RadioOptions),
    /// Swift `ArtistPickerSheet`: the song's artists, to open one.
    Artists,
    /// Swift `SongDetailsView`: `None` while the extras load.
    Details(Option<Box<SongDetails>>),
    /// Remove Download asks before deleting the file.
    ConfirmRemove,
}

/// What the menu needs from the app to label its items.
pub struct Context<'a> {
    pub liked: bool,
    /// The song is saved for offline: Remove from Downloads is offered.
    pub downloaded: bool,
    /// The song is downloading: Download shows it, disabled.
    pub downloading: bool,
    /// Like and Add to Playlist need an account.
    pub account: bool,
    /// The menu's song is the one playing: Sleep Timer and Speed apply to it.
    pub playing: bool,
    pub sleep: &'a SleepTimer,
    /// The Listen Together room's code, while in one.
    pub room: Option<&'a str>,
    /// In a room, not its host: songs can be suggested.
    pub guest: bool,
    /// The playing song's lyrics are loaded: Share Lyrics Card is offered.
    pub lyrics: bool,
    pub window: Size,
    /// The song is pinned to Quick Picks.
    pub pinned: bool,
}

#[derive(Clone, Debug)]
pub enum Action {
    PlayNext,
    AddToQueue,
    Like(bool),
    AddToPlaylist,
    AddTo(String, String),
    NewPlaylist,
    PlaylistName(String),
    /// Creates the playlist with the typed name and adds the song.
    CreatePlaylist,
    /// Opens the radio options.
    StartRadio,
    RadioStyle(RadioStyle),
    /// Tracks: 5...50 in steps of 5.
    RadioLimit(usize),
    RadioExplicit(bool),
    /// Starts the radio with the options on the page.
    RadioStart,
    GoTo(Route),
    /// Asks the Listen Together host to play the song.
    Suggest,
    /// Opens the Listen Together panel.
    ListenTogether,
    /// Opens the share card studio for the song.
    ShareCard,
    /// Opens the lyric picker for a share card of the playing song.
    ShareLyrics,
    Download,
    /// Deletes the saved file, after the confirmation page.
    RemoveDownload,
    /// Opens an artist; one without an id is looked up by name.
    OpenArtist(YTArtist),
    /// Loads the artists' kinds for the picker.
    ShowArtists,
    ShowDetails,
    /// Pins the song to Home's Quick Picks, or unpins it.
    Pin(bool),
    RemoveFromQueue(usize),
    Open(Page),
    /// Starts a countdown of this many minutes, or turns the timer off.
    Sleep(Option<u64>),
    SleepAtSongEnd,
}

/// Height of the Like, Add to Playlist and Share row.
const COMPACT: f32 = 58.0;
/// Height of the line between sections.
const GAP: f32 = 9.0;
/// Swift's destructive red, for Remove from….
const RED: iced::Color = iced::Color::from_rgb(1.0, 0.27, 0.23);

/// The menu over the whole window: a click outside closes it. A submenu
/// opens on top of the actions, over the row that opened it (as iOS's);
/// the actions stay dimmed under it, and a click on them goes back.
pub fn view<'a>(menu: &'a Menu, context: Context<'_>) -> Element<'a, Message> {
    let window = context.window;
    let (actions, width, height) = panel(menu, &Page::Actions, &context, GLASS);
    // Below and right of the cursor, flipped where the window ends.
    let x = menu
        .at
        .x
        .min(window.width - width - theme::INSET)
        .max(theme::INSET);
    let y = if menu.at.y + height > window.height - theme::INSET {
        (menu.at.y - height).max(theme::INSET)
    } else {
        menu.at.y
    };
    let place = |panel, x: f32, y: f32| {
        container(panel).padding(Padding {
            top: y,
            left: x,
            ..Padding::ZERO
        })
    };
    let backdrop = mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
        .on_press(Message::CloseMenu)
        .on_right_press(Message::CloseMenu);
    let mut layers = iced::widget::stack![backdrop, place(actions, x, y)];
    if !matches!(menu.page, Page::Actions) {
        let back = Message::MenuAction(Action::Open(Page::Actions));
        let dim = mouse_area(
            container(Space::new().width(width).height(height)).style(|_| container::Style {
                background: Some(Background::Color(iced::Color::from_rgba(0.0, 0.0, 0.0, 0.3))),
                border: Border::default().rounded(RADIUS),
                ..container::Style::default()
            }),
        )
        .on_press(back.clone())
        .on_right_press(back);
        let (sub, sub_width, sub_height) = panel(menu, &menu.page, &context, SUB_GLASS);
        // Its first row over the row clicked, nudged right so both edges show.
        let sub_x = (x + SUB_NUDGE)
            .min(window.width - sub_width - theme::INSET)
            .max(theme::INSET);
        let sub_y = (menu.opened_at.y - PAD - ITEM / 2.0)
            .min(window.height - sub_height - theme::INSET)
            .max(theme::INSET);
        layers = layers.push(place(dim.into(), x, y)).push(place(sub, sub_x, sub_y));
    }
    layers.into()
}

/// The submenu panel's glass id, apart from the actions' under it.
const SUB_GLASS: u64 = 17;
/// The menu panels' corner radius, round as iOS 26's menus.
const RADIUS: f32 = 20.0;
/// A row's highlight, concentric with the panel: its radius less the margin.
pub(crate) const ROW_RADIUS: f32 = RADIUS - PAD;
/// How far right a submenu sits from the actions under it.
const SUB_NUDGE: f32 = 12.0;
/// Blur under the menu, logical px: frosted enough to read over covers.
const FROST: f32 = 20.0;
/// The menu glass's tint, darker than the controls' so the text stays legible.
const MENU_TINT: iced::Color = iced::Color::from_rgba(0.07, 0.07, 0.08, 0.72);

/// One page's glass panel, with its width and height.
fn panel<'a>(
    menu: &'a Menu,
    page: &'a Page,
    context: &Context<'_>,
    glass: u64,
) -> (Element<'a, Message>, f32, f32) {
    let window = context.window;
    let one = |items| vec![items];
    // A submenu's name on top goes back (as iOS's).
    let submenu = |icon, title, items| vec![vec![back(icon, title)], items];
    let sections: Vec<Vec<Element<'a, Message>>> = match page {
        Page::Actions => actions(menu, context),
        Page::More => submenu(icons::MORE_CIRCLE, "More", more_items(context)),
        Page::Remove => submenu(icons::REMOVE, "Remove from…", remove_items(menu, context)),
        Page::GoTo => submenu(icons::GO_TO, "Go To", go_to_items(&menu.song)),
        Page::Sleep => one(sleep_items(context.sleep)),
        Page::Radio(options) => one(radio_items(options)),
        Page::Playlists(list) => one({
            let mut items = vec![item(icons::PLUS, "New Playlist…", Action::NewPlaylist)];
            match list {
                None => items.push(note("Loading playlists…")),
                Some(list) => items.extend(list.iter().map(|playlist| {
                    item(
                        icons::PLAYLIST,
                        &playlist.name,
                        Action::AddTo(playlist.id.clone(), playlist.name.clone()),
                    )
                })),
            }
            items
        }),
        Page::NewPlaylist(name) => one(new_playlist_items(name)),
        Page::Artists => one(artist_items(&menu.song)),
        Page::Details(details) => one(detail_items(&menu.song, details.as_deref())),
        Page::ConfirmRemove => one(vec![
            note("Remove this download?"),
            red_item(icons::DOWNLOAD, "Remove Download", Action::RemoveDownload),
            item(icons::BACK, "Cancel", Action::Open(Page::Remove)),
        ]),
    };
    // Like, Add to Playlist and Share over the actions (Swift's compact `ControlGroup`).
    let top = matches!(page, Page::Actions).then(|| (compact_row(context), COMPACT));
    let width = match page {
        Page::Details(_) => DETAILS_WIDTH,
        _ => WIDTH,
    };
    frame(top, sections, width, glass, window)
}

/// A frosted menu panel `width` wide: `top` (with its height) over the
/// `sections` of `ITEM`-tall rows, a hairline between each. Returns it with
/// its width and height, at most the window's.
pub(crate) fn frame<'a>(
    top: Option<(Element<'a, Message>, f32)>,
    sections: Vec<Vec<Element<'a, Message>>>,
    width: f32,
    glass: u64,
    window: Size,
) -> (Element<'a, Message>, f32, f32) {
    let sections: Vec<_> = sections.into_iter().filter(|s| !s.is_empty()).collect();
    let rows = sections.iter().map(Vec::len).sum::<usize>() as f32;
    let mut gaps = sections.len().saturating_sub(1) as f32;
    let mut list = column![];
    let mut above = 0.0;
    let topped = top.is_some();
    if let Some((top, height)) = top {
        list = list.push(top);
        above = height;
        gaps += 1.0;
    }
    for (index, section) in sections.into_iter().enumerate() {
        if index > 0 || topped {
            list = list.push(separator());
        }
        list = list.extend(section);
    }
    let height =
        (rows * ITEM + gaps * GAP + above + 2.0 * PAD).min(window.height - 2.0 * theme::INSET);
    let list = scrollable(list.padding(PAD)).direction(scrollable::Direction::Vertical(
        scrollable::Scrollbar::hidden(),
    ));
    let panel = iced::widget::stack![
        crate::glass::frosted(glass, RADIUS, MENU_TINT, FROST),
        list
    ]
    .width(width)
    .height(height);
    (panel.into(), width, height)
}

/// The menu's sections, as Swift's: the adder, the queue, then Download,
/// the timer, Listen Together and More, then Remove from… and Go To.
fn actions<'a>(menu: &Menu, context: &Context<'_>) -> Vec<Vec<Element<'a, Message>>> {
    let song = &menu.song;
    let mut sections = Vec::new();
    // Swift `AddedByMenuItem`; the avatar is not drawn.
    if let Some(adder) = &song.added_by {
        let line = if adder.is_owner {
            format!("Added by {} · Owner", adder.name)
        } else {
            format!("Added by {}", adder.name)
        };
        sections.push(vec![item_note(crate::shell::icons::PERSON, &line)]);
    }
    let mut queue = vec![
        item(icons::PLAY_NEXT, "Play Next", Action::PlayNext),
        item(icons::ADD_QUEUE, "Add to Queue", Action::AddToQueue),
    ];
    if context.guest {
        queue.push(item(
            crate::together::PEOPLE,
            "Suggest to Room",
            Action::Suggest,
        ));
    }
    sections.push(queue);
    let mut rest = Vec::new();
    // Swift `DownloadMenuButton`: nothing once saved.
    if context.downloading {
        rest.push(item_note(icons::DOWNLOAD, "Downloading…"));
    } else if !context.downloaded {
        rest.push(item(icons::DOWNLOAD, "Download", Action::Download));
    }
    if context.playing {
        let sleep = match context.sleep.summary(Instant::now()) {
            Some(summary) => format!("Sleep Timer · {summary}"),
            None => "Sleep Timer…".to_owned(),
        };
        let moon = if context.sleep.is_active() {
            icons::MOON_FILL
        } else {
            icons::MOON
        };
        rest.push(item(moon, &sleep, Action::Open(Page::Sleep)));
        let together = context.room.map_or("Listen Together…".to_owned(), |code| {
            format!("Listen Together · {code}")
        });
        rest.push(item(
            crate::together::PEOPLE,
            &together,
            Action::ListenTogether,
        ));
    }
    rest.push(opens(icons::MORE_CIRCLE, "More", Page::More, theme::TEXT));
    sections.push(rest);
    if context.downloaded || menu.queue_index.is_some() {
        sections.push(vec![opens(
            icons::REMOVE,
            "Remove from…",
            Page::Remove,
            RED,
        )]);
    }
    sections.push(vec![opens(icons::GO_TO, "Go To", Page::GoTo, theme::TEXT)]);
    sections
}

/// Swift's compact row: Like, Add to Playlist and Share side by side,
/// each its glyph over its name. Like and Add to Playlist need an account.
fn compact_row<'a>(context: &Context<'_>) -> Element<'a, Message> {
    let cell = |icon: &'static [u8], label: &'static str, action: Action| {
        button(
            container(
                column![
                    ui::icon(icon, 20.0),
                    text(label).size(11).font(theme::weight(Weight::Medium)),
                ]
                .spacing(5)
                .align_x(Alignment::Center),
            )
            .center_x(Length::Fill),
        )
        .width(Length::Fill)
        .height(COMPACT)
        .padding([10, 2])
        .on_press(Message::MenuAction(action))
        .style(|_, status| button::Style {
            background: Some(Background::Color(
                if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    theme::PRESSED
                } else {
                    theme::HOVER
                },
            )),
            border: Border::default().rounded(ROW_RADIUS),
            text_color: theme::TEXT,
            ..button::Style::default()
        })
        .into()
    };
    let mut cells: Vec<Element<'a, Message>> = Vec::new();
    if context.account {
        cells.push(if context.liked {
            cell(icons::HEART_FILL, "Unlike", Action::Like(false))
        } else {
            cell(icons::HEART, "Like", Action::Like(true))
        });
        cells.push(cell(
            icons::ADD_PLAYLIST,
            "Add to Playlist",
            Action::AddToPlaylist,
        ));
    }
    cells.push(cell(icons::SHARE, "Share", Action::ShareCard));
    iced::widget::Row::from_vec(cells)
        .spacing(6)
        .width(Length::Fill)
        .into()
}

/// Swift's More: Start Radio, Pin to Quick Picks, and Share Lyrics Card
/// for the playing song once its lyrics are in.
fn more_items<'a>(context: &Context<'_>) -> Vec<Element<'a, Message>> {
    let mut items = vec![item(icons::RADIO, "Start Radio…", Action::StartRadio)];
    items.push(if context.pinned {
        item(
            crate::home::icons::PIN_SLASH,
            "Unpin from Quick Picks",
            Action::Pin(false),
        )
    } else {
        item(
            crate::home::icons::PIN_OUTLINE,
            "Pin to Quick Picks",
            Action::Pin(true),
        )
    });
    if context.playing && context.lyrics {
        items.push(item(
            icons::QUOTE,
            "Share Lyrics Card…",
            Action::ShareLyrics,
        ));
    }
    items
}

/// Swift's Remove from…: here the queue, when the menu came from it, and
/// the download, after asking.
fn remove_items<'a>(menu: &Menu, context: &Context<'_>) -> Vec<Element<'a, Message>> {
    let mut items = Vec::new();
    if let Some(index) = menu.queue_index {
        items.push(red_item(
            icons::PLAYLIST,
            "from Queue",
            Action::RemoveFromQueue(index),
        ));
    }
    if context.downloaded {
        items.push(red_item(
            icons::DOWNLOAD,
            "from Downloads",
            Action::Open(Page::ConfirmRemove),
        ));
    }
    items
}

/// Swift's Go To: Artist (asking which of several), Album, Similar Songs
/// and Song Details.
fn go_to_items<'a>(song: &SongItem) -> Vec<Element<'a, Message>> {
    let mut items = Vec::new();
    let named = named_artists(song);
    // Swift `handleViewArtist`: several artists ask which; one opens, by name when it has no id.
    match named.as_slice() {
        [] => {}
        [artist] => items.push(item(
            icons::MIC,
            "Artist",
            match &artist.id {
                Some(id) => Action::GoTo(Route::Artist(id.clone())),
                None => Action::OpenArtist((*artist).clone()),
            },
        )),
        _ => items.push(item(icons::MIC, "Artist", Action::ShowArtists)),
    }
    if let Some(id) = song.album_id.clone() {
        items.push(item(icons::ALBUM, "Album", Action::GoTo(Route::Album(id))));
    }
    items.push(item(
        icons::SPARKLES,
        "Similar Songs…",
        Action::GoTo(Route::Similar(song.video_id.clone())),
    ));
    items.push(item(icons::INFO, "Song Details…", Action::ShowDetails));
    items
}

/// A hairline between sections.
fn separator<'a>() -> Element<'a, Message> {
    container(
        container(Space::new().width(Length::Fill).height(1)).style(|_| container::Style {
            background: Some(Background::Color(theme::PRESSED)),
            ..container::Style::default()
        }),
    )
    .center_y(GAP)
    .padding([0, 4])
    .into()
}

/// A row opening a submenu, a chevron at its end.
fn opens<'a>(
    icon: &'static [u8],
    label: &str,
    page: Page,
    tint: iced::Color,
) -> Element<'a, Message> {
    menu_row(
        icon,
        label,
        Some(icons::FORWARD),
        tint,
        Message::MenuAction(Action::Open(page)),
    )
}

/// A menu row with a chevron, sending `message`.
pub(crate) fn chevron_row<'a>(
    icon: &'static [u8],
    label: &str,
    message: Message,
) -> Element<'a, Message> {
    menu_row(icon, label, Some(icons::FORWARD), theme::TEXT, message)
}

/// A submenu's name on top: back to the actions.
fn back<'a>(icon: &'static [u8], title: &str) -> Element<'a, Message> {
    let content = row![
        ui::icon(icons::BACK, 18.0).style(|_, _| svg::Style {
            color: Some(theme::SECONDARY)
        }),
        text(title.to_owned())
            .size(14)
            .font(theme::weight(Weight::Bold))
            .width(Length::Fill),
        ui::icon(icon, 18.0).style(|_, _| svg::Style {
            color: Some(theme::SECONDARY)
        }),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    button(container(content).center_y(ITEM).padding([0, 10]))
        .width(Length::Fill)
        .padding(0)
        .on_press(Message::MenuAction(Action::Open(Page::Actions)))
        .style(|_, status| button::Style {
            background: Some(Background::Color(
                if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    theme::PRESSED
                } else {
                    theme::HOVER
                },
            )),
            border: Border::default().rounded(ROW_RADIUS),
            text_color: theme::TEXT,
            ..button::Style::default()
        })
        .into()
}

/// A destructive row, in red.
fn red_item<'a>(icon: &'static [u8], label: &str, action: Action) -> Element<'a, Message> {
    menu_row(icon, label, None, RED, Message::MenuAction(action))
}

/// The song's artists the picker lists: no blank names, each name once
/// (the first entry wins).
pub(crate) fn named_artists(song: &SongItem) -> Vec<&YTArtist> {
    let mut seen = std::collections::HashSet::new();
    song.artists
        .iter()
        .filter(|artist| seen.insert(artist.name.trim().to_lowercase()))
        .filter(|artist| !artist.name.trim().is_empty())
        .collect()
}

/// The artists with their kind from MusicBrainz, once it answered.
fn artist_items<'a>(song: &SongItem) -> Vec<Element<'a, Message>> {
    named_artists(song)
        .into_iter()
        .map(|artist| {
            let label = match artist_kind_service::cached_kind(&artist.name) {
                Some(kind) => format!("{} · {kind}", artist.name),
                None => artist.name.clone(),
            };
            let action = match &artist.id {
                Some(id) => Action::GoTo(Route::Artist(id.clone())),
                None => Action::OpenArtist(artist.clone()),
            };
            item(icons::ARTIST, &label, action)
        })
        .collect()
}

/// A line of text with an icon that does nothing when pressed.
fn item_note<'a>(icon: &'static [u8], label: &str) -> Element<'a, Message> {
    container(
        row![
            ui::icon(icon, 18.0).style(|_, _| svg::Style {
                color: Some(theme::SECONDARY)
            }),
            text(ui::fit(label, WIDTH - 60.0, 14.0))
                .size(14)
                .color(theme::SECONDARY)
                .wrapping(text::Wrapping::None),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .center_y(ITEM)
    .padding([0, 10])
    .into()
}

/// Swift `SongDetailsView`: Track, Stream and Stats.
fn detail_items<'a>(song: &SongItem, details: Option<&SongDetails>) -> Vec<Element<'a, Message>> {
    use swiftytube::formatting::count_format::CountFormatInt;
    use swiftytube::formatting::duration_format::DurationFormatInt;

    let duration = if song.duration > 0 {
        song.duration
    } else {
        details.and_then(|d| d.duration).unwrap_or(0)
    };
    let mut rows = vec![heading("Track")];
    rows.push(detail("Title", &song.title));
    rows.push(detail("Artists", &song.artist_names_display()));
    if let Some(album) = &song.album {
        rows.push(detail("Album", album));
    }
    rows.push(detail("Duration", &duration.formatted_duration()));
    rows.push(detail("Video ID", &song.video_id));
    rows.push(heading("Stream"));
    match details {
        None => rows.push(detail("Status", "Loading…")),
        Some(details) => {
            if let Some(stream) = &details.stream {
                rows.push(detail("Client", &stream.client_name));
                rows.push(detail("ITAG", &stream.itag.to_string()));
                rows.push(detail(
                    "Bitrate",
                    &format!("{} kbps", stream.bitrate / 1000),
                ));
                rows.push(detail(
                    "Audio quality",
                    &stream.audio_quality.replace("AUDIO_QUALITY_", ""),
                ));
                if let Some(loudness) = stream.loudness_db {
                    rows.push(detail("Loudness", &format!("{loudness:.1} dB")));
                }
                rows.push(detail(
                    "Expires in",
                    &format!("{}s", stream.expires_in_seconds),
                ));
            } else if let Some(format) = &details.format {
                rows.push(detail("Source", "Cached format"));
                rows.push(detail("ITAG", &format.itag.to_string()));
                rows.push(detail(
                    "Bitrate",
                    &format!("{} kbps", format.bitrate / 1000),
                ));
                if format.content_length > 0 {
                    rows.push(detail(
                        "Size",
                        &ui::format_bytes(format.content_length as u64),
                    ));
                }
            } else {
                rows.push(detail("Status", "Not resolved yet"));
            }
        }
    }
    rows.push(heading("Stats"));
    rows.push(detail(
        "Views",
        &match details {
            None => "Loading…".to_owned(),
            Some(details) => details.views.map_or("Unavailable".to_owned(), |views| {
                views.formatted_views(" views")
            }),
        },
    ));
    rows
}

fn heading<'a>(label: &'a str) -> Element<'a, Message> {
    container(
        text(label)
            .size(12)
            .font(theme::weight(Weight::Bold))
            .color(theme::SECONDARY),
    )
    .center_y(ITEM)
    .padding([0, 10])
    .into()
}

/// A label and its value, the value cut to fit the row.
fn detail<'a>(label: &'a str, value: &str) -> Element<'a, Message> {
    let value = if value.is_empty() { "—" } else { value };
    container(
        row![
            text(label).size(14).color(theme::SECONDARY),
            Space::new().width(Length::Fill),
            text(ui::fit(value, DETAILS_WIDTH - 140.0, 14.0))
                .size(14)
                .wrapping(text::Wrapping::None),
        ]
        .align_y(Alignment::Center),
    )
    .center_y(ITEM)
    .padding([0, 10])
    .into()
}

/// Swift `SleepTimerSheet`: End of Song, the countdowns, and Off while one runs.
fn sleep_items<'a>(timer: &SleepTimer) -> Vec<Element<'a, Message>> {
    let mut items = vec![checked(
        "End of Song",
        Action::SleepAtSongEnd,
        timer.stops_at_song_end,
    )];
    items.extend(sleep_timer::PRESETS.iter().map(|&minutes| {
        let label = match minutes {
            60 => "1 hour".to_owned(),
            90 => "1 hour 30 min".to_owned(),
            m => format!("{m} minutes"),
        };
        checked(
            &label,
            Action::Sleep(Some(minutes)),
            timer.minutes == Some(minutes),
        )
    }));
    if timer.is_active() {
        items.push(item(
            crate::downloads::icons::CLOSE,
            "Turn Off Timer",
            Action::Sleep(None),
        ));
    }
    items
}

/// Swift's New Playlist prompt: a name field, then Create.
fn new_playlist_items<'a>(name: &str) -> Vec<Element<'a, Message>> {
    let field = text_input("Playlist name", name)
        .id(NEW_PLAYLIST_INPUT)
        .on_input(|name| Message::MenuAction(Action::PlaylistName(name)))
        .on_submit(Message::MenuAction(Action::CreatePlaylist))
        .size(14)
        .padding([6, 10])
        .style(ui::field_style);
    vec![
        container(field).center_y(ITEM).padding([0, 4]).into(),
        // Swift names the song; the menu is too narrow for a title.
        note("Adds this song once created."),
        item(icons::PLUS, "Create", Action::CreatePlaylist),
    ]
}

/// The New Playlist name field, focused when it opens.
pub const NEW_PLAYLIST_INPUT: &str = "menu-new-playlist";

/// Swift `RadioOptionsSheet`: Style, Tracks and Include explicit, then Start.
fn radio_items<'a>(options: &RadioOptions) -> Vec<Element<'a, Message>> {
    let mut items: Vec<Element<'a, Message>> = RadioStyle::ALL
        .iter()
        .map(|&style| {
            checked(
                style.display_name(),
                Action::RadioStyle(style),
                options.style == style,
            )
        })
        .collect();
    items.push(note(options.style.description()));
    let step = |icon, limit: usize| {
        let enabled = (5..=50).contains(&limit);
        button(ui::icon(icon, 16.0).style(move |_, _| svg::Style {
            color: Some(if enabled {
                theme::TEXT
            } else {
                theme::SECONDARY
            }),
        }))
        .padding(6)
        .on_press_maybe(enabled.then_some(Message::MenuAction(Action::RadioLimit(limit))))
        .style(|_, status| button::Style {
            background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                .then_some(Background::Color(theme::PRESSED)),
            border: Border::default().rounded(ROW_RADIUS),
            ..button::Style::default()
        })
    };
    let tracks = row![
        text("Tracks")
            .size(14)
            .font(theme::weight(Weight::Medium))
            .width(Length::Fill),
        step(icons::MINUS, options.limit.saturating_sub(5)),
        text(options.limit.to_string())
            .size(14)
            .color(theme::SECONDARY)
            .width(28)
            .align_x(Alignment::Center),
        step(icons::PLUS, options.limit + 5),
    ]
    .align_y(Alignment::Center);
    items.push(
        container(tracks)
            .center_y(ITEM)
            .padding(Padding {
                left: 10.0,
                right: 4.0,
                ..Padding::ZERO
            })
            .into(),
    );
    items.push(checked(
        "Include explicit",
        Action::RadioExplicit(!options.allow_explicit),
        options.allow_explicit,
    ));
    items.push(item(icons::RADIO, "Start Radio", Action::RadioStart));
    items
}

/// A choice with a check mark when it is the current one.
fn checked<'a>(label: &str, action: Action, on: bool) -> Element<'a, Message> {
    let mark: Element<'a, Message> = if on {
        ui::icon(icons::CHECK, 18.0)
            .style(|_, _| svg::Style {
                color: Some(theme::accent()),
            })
            .into()
    } else {
        Space::new().width(18).into()
    };
    let content = row![
        text(label.to_owned())
            .size(14)
            .font(theme::weight(Weight::Medium))
            .width(Length::Fill),
        mark,
    ]
    .align_y(Alignment::Center);
    button(container(content).center_y(ITEM).padding([0, 10]))
        .width(Length::Fill)
        .padding(0)
        .on_press(Message::MenuAction(action))
        .style(|_, status| button::Style {
            background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                .then_some(Background::Color(theme::PRESSED)),
            border: Border::default().rounded(ROW_RADIUS),
            text_color: theme::TEXT,
            ..button::Style::default()
        })
        .into()
}

fn item<'a>(icon: &'static [u8], label: &str, action: Action) -> Element<'a, Message> {
    row_button(icon, label, Message::MenuAction(action))
}

/// A menu row that sends `message`.
pub(crate) fn row_button<'a>(
    icon: &'static [u8],
    label: &str,
    message: Message,
) -> Element<'a, Message> {
    menu_row(icon, label, None, theme::TEXT, message)
}

/// A row: the glyph, the label in `tint`, and `trailing` at the end.
fn menu_row<'a>(
    icon: &'static [u8],
    label: &str,
    trailing: Option<&'static [u8]>,
    tint: iced::Color,
    message: Message,
) -> Element<'a, Message> {
    let glyph = if tint == theme::TEXT {
        theme::SECONDARY
    } else {
        tint
    };
    let mut content = row![
        ui::icon(icon, 18.0).style(move |_, _| svg::Style { color: Some(glyph) }),
        text(ui::fit(label, WIDTH - 84.0, 14.0))
            .size(14)
            .font(theme::weight(Weight::Medium))
            .color(tint)
            .wrapping(text::Wrapping::None)
            .width(Length::Fill),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    if let Some(trailing) = trailing {
        content = content.push(ui::icon(trailing, 14.0).style(|_, _| svg::Style {
            color: Some(theme::SECONDARY),
        }));
    }
    button(container(content).center_y(ITEM).padding([0, 10]))
        .width(Length::Fill)
        .padding(0)
        .on_press(message)
        .style(|_, status| button::Style {
            background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                .then_some(Background::Color(theme::PRESSED)),
            border: Border::default().rounded(ROW_RADIUS),
            text_color: theme::TEXT,
            ..button::Style::default()
        })
        .into()
}

pub(crate) fn note<'a>(label: &'a str) -> Element<'a, Message> {
    container(text(label).size(14).color(theme::SECONDARY))
        .center_y(ITEM)
        .padding([0, 10])
        .into()
}

/// Right-click on a song opens its menu: `Message::SongMenu`.
pub fn on_right_click<'a>(
    content: impl Into<Element<'a, Message>>,
    song: &SongItem,
    queue_index: Option<usize>,
) -> Element<'a, Message> {
    mouse_area(content)
        .on_right_press(Message::SongMenu(Box::new(song.clone()), queue_index))
        .into()
}

/// Wraps the whole window: on a right-click it sends where the cursor is in
/// the window (`Message::RightClickAt`), before the song under it sends
/// `SongMenu`. Inside a scrollable the cursor is in content coordinates, so
/// only the root knows the window position.
pub fn root<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    Element::new(Root {
        content: content.into(),
    })
}

struct Root<'a> {
    content: Element<'a, Message>,
}

impl Widget<Message, iced::Theme, iced::Renderer> for Root<'_> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if let Event::Mouse(mouse::Event::ButtonPressed(button)) = event
            && let Some(at) = cursor.position()
        {
            match button {
                mouse::Button::Right => shell.publish(Message::RightClickAt(at)),
                // Where a submenu's row was clicked, so it opens over it.
                mouse::Button::Left => shell.publish(Message::PressAt(at)),
                _ => {}
            }
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

/// Outline icons in the app's 2 px stroke; `ui::icon` tints them.
pub mod icons {
    pub const PLUS: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 5v14M5 12h14" fill="none" stroke="#fff" stroke-width="2.2" stroke-linecap="round"/></svg>"##;
    pub const MINUS: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M5 12h14" fill="none" stroke="#fff" stroke-width="2.2" stroke-linecap="round"/></svg>"##;
    pub const CHECK: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M5 12.5l4.5 4.5L19 7.5" fill="none" stroke="#fff" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;
    /// `moon.zzz`.
    pub const MOON: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M19.5 14.5A8 8 0 0 1 9.5 4.5a8 8 0 1 0 10 10z" fill="none" stroke="#fff" stroke-width="2" stroke-linejoin="round"/><path d="M14 3h3.2l-3.2 3.6h3.2M18.6 8.2h2.6l-2.6 3h2.6" fill="none" stroke="#fff" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;
    /// `moon.zzz.fill`: the sleep timer is running.
    pub const MOON_FILL: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M19.5 14.5A8 8 0 0 1 9.5 4.5a8 8 0 1 0 10 10z" fill="#fff" stroke="#fff" stroke-width="2" stroke-linejoin="round"/><path d="M14 3h3.2l-3.2 3.6h3.2M18.6 8.2h2.6l-2.6 3h2.6" fill="none" stroke="#fff" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;
    /// `text.insert`.
    pub const PLAY_NEXT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M11 6h10M3 12h18M3 18h18" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/><path d="M3.5 3.2v5.6a.5.5 0 0 0 .8.4l4-2.8a.5.5 0 0 0 0-.8l-4-2.8a.5.5 0 0 0-.8.4z" fill="#fff"/></svg>"##;
    /// `text.append`.
    pub const ADD_QUEUE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M3 6h18M3 12h18M11 18h10" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/><path d="M3.5 15.2v5.6a.5.5 0 0 0 .8.4l4-2.8a.5.5 0 0 0 0-.8l-4-2.8a.5.5 0 0 0-.8.4z" fill="#fff"/></svg>"##;
    /// `text.badge.plus`.
    pub const ADD_PLAYLIST: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M3 6h7M3 12h18M3 18h18M18 2v8M14 6h8" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;
    pub const HEART: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 19.5s-7-4.3-8.6-8.5C2.2 7.9 4.1 5 7.2 5c2 0 3.4 1 4.8 2.8C13.4 6 14.8 5 16.8 5c3.1 0 5 2.9 3.8 6-1.6 4.2-8.6 8.5-8.6 8.5z" fill="none" stroke="#fff" stroke-width="2" stroke-linejoin="round"/></svg>"##;
    pub const HEART_FILL: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 19.5s-7-4.3-8.6-8.5C2.2 7.9 4.1 5 7.2 5c2 0 3.4 1 4.8 2.8C13.4 6 14.8 5 16.8 5c3.1 0 5 2.9 3.8 6-1.6 4.2-8.6 8.5-8.6 8.5z" fill="#fff" stroke="#fff" stroke-width="2" stroke-linejoin="round"/></svg>"##;
    /// `music.note.list`.
    pub const PLAYLIST: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"><path d="M4 6h11M4 11h11M4 16h6"/><circle cx="16.5" cy="17" r="2.5"/><path d="M19 17V9l2-1"/></g></svg>"##;
    /// `dot.radiowaves.left.and.right`.
    pub const RADIO: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="2.4" fill="#fff"/><path d="M8.5 8.5a5 5 0 0 0 0 7M15.5 8.5a5 5 0 0 1 0 7M5.6 5.6a9 9 0 0 0 0 12.8M18.4 5.6a9 9 0 0 1 0 12.8" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"/></svg>"##;
    /// `square.stack`.
    pub const ALBUM: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3.5" y="10" width="17" height="11" rx="2.5"/><path d="M5.5 6.5h13M7.5 3h9"/></g></svg>"##;
    /// `person.fill`: one artist to pick.
    pub const ARTIST: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="#fff"><circle cx="12" cy="7.5" r="4"/><path d="M4 20.4c0-4 3.6-6.4 8-6.4s8 2.4 8 6.4a.6.6 0 0 1-.6.6H4.6a.6.6 0 0 1-.6-.6z"/></g></svg>"##;
    /// `music.mic`: go to an artist.
    pub const MIC: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="15.5" cy="8.5" r="5" fill="#fff"/><path d="M11.4 12.6L4.6 19.4" fill="none" stroke="#fff" stroke-width="3" stroke-linecap="round"/></svg>"##;
    pub const DOWNLOAD: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 4v11M7 10.5l5 5 5-5M5 20h14"/></g></svg>"##;
    pub const LINK: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"><path d="M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1"/><path d="M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1"/></g></svg>"##;
    /// `square.and.arrow.up`.
    pub const SHARE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3v12M8 7l4-4 4 4M8 11H6v9h12v-9h-2"/></g></svg>"##;
    pub const INFO: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="8.5"/><path d="M12 11v5.5M12 7.8v.2"/></g></svg>"##;
    /// `chevron.right`: opens a submenu.
    pub const FORWARD: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M9.5 5.5L16 12l-6.5 6.5" fill="none" stroke="#fff" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;
    /// `ellipsis.circle`.
    pub const MORE_CIRCLE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5" fill="none" stroke="#fff" stroke-width="2"/><g fill="#fff"><circle cx="8" cy="12" r="1.3"/><circle cx="12" cy="12" r="1.3"/><circle cx="16" cy="12" r="1.3"/></g></svg>"##;
    /// `arrow.forward.circle`.
    pub const GO_TO: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="8.5"/><path d="M7.5 12h8.5M12.5 8.5L16 12l-3.5 3.5"/></g></svg>"##;
    /// `quote.bubble`.
    pub const QUOTE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 4c5 0 9 3.1 9 7s-4 7-9 7c-.9 0-1.8-.1-2.6-.3L5 20l.9-3.6C4.1 15 3 13.1 3 11c0-3.9 4-7 9-7z" fill="none" stroke="#fff" stroke-width="2" stroke-linejoin="round"/><g fill="#fff"><path d="M8.2 12.8c0-1.8.7-3 2-3.6l.4.7c-.7.4-1 1-1 1.6h1v2.4H8.2zM12.6 12.8c0-1.8.7-3 2-3.6l.4.7c-.7.4-1 1-1 1.6h1v2.4h-2.4z"/></g></svg>"##;
    pub const BACK: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M14.5 5.5L8 12l6.5 6.5" fill="none" stroke="#fff" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;
    pub const REMOVE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="8.5"/><path d="M8 12h8"/></g></svg>"##;
    pub const MORE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="#fff"><circle cx="5.5" cy="12" r="1.8"/><circle cx="12" cy="12" r="1.8"/><circle cx="18.5" cy="12" r="1.8"/></g></svg>"##;
    pub const SHUFFLE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 7h3.5c2 0 3.2 1 4.3 2.7l2.4 4.6c1.1 1.7 2.3 2.7 4.3 2.7H21M3 17h3.5c1.4 0 2.4-.5 3.2-1.4M13.3 8.4C14.1 7.5 15.1 7 16.5 7H21M18 4l3 3-3 3M18 14l3 3-3 3"/></g></svg>"##;
    /// `speaker.wave.3.fill`.
    pub const VOLUME: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M3 9.6v4.8a1 1 0 0 0 1 1h2.6l4.2 3.5a.6.6 0 0 0 1-.5V5.6a.6.6 0 0 0-1-.5L6.6 8.6H4a1 1 0 0 0-1 1z" fill="#fff"/><path d="M15 9.6a3.4 3.4 0 0 1 0 4.8M17.6 7.2a6.8 6.8 0 0 1 0 9.6M20 5.2a10 10 0 0 1 0 13.6" fill="none" stroke="#fff" stroke-width="1.8" stroke-linecap="round"/></svg>"##;
    /// `speaker.fill`.
    pub const SPEAKER: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M3 9.6v4.8a1 1 0 0 0 1 1h2.6l4.2 3.5a.6.6 0 0 0 1-.5V5.6a.6.6 0 0 0-1-.5L6.6 8.6H4a1 1 0 0 0-1 1z" fill="#fff" transform="translate(4.5 0)"/></svg>"##;
    /// `music.note`.
    pub const NOTE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="#fff"><ellipse cx="8" cy="17.8" rx="3.6" ry="3" transform="rotate(-20 8 17.8)"/><path d="M10.4 4.2a.8.8 0 0 1 1-.8l6.3 1.9a1 1 0 0 1 .7 1v2.6a.6.6 0 0 1-.8.6L12.2 7.8v9.8h-1.8z"/></g></svg>"##;
    /// `checkmark.circle`.
    pub const CHECK_CIRCLE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="8.5"/><path d="M8 12.3l2.7 2.7L16 9.5"/></g></svg>"##;
    /// `bookmark`.
    pub const BOOKMARK: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M6.5 4.5A1.5 1.5 0 0 1 8 3h8a1.5 1.5 0 0 1 1.5 1.5v15.6a.5.5 0 0 1-.8.4L12 16.8l-4.7 3.7a.5.5 0 0 1-.8-.4z" fill="none" stroke="#fff" stroke-width="2" stroke-linejoin="round"/></svg>"##;
    /// `bookmark.fill`.
    pub const BOOKMARK_FILL: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M6.5 4.5A1.5 1.5 0 0 1 8 3h8a1.5 1.5 0 0 1 1.5 1.5v15.6a.5.5 0 0 1-.8.4L12 16.8l-4.7 3.7a.5.5 0 0 1-.8-.4z" fill="#fff" stroke="#fff" stroke-width="2" stroke-linejoin="round"/></svg>"##;
    /// `person.badge.plus`.
    pub const PERSON_PLUS: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"><circle cx="9.5" cy="8" r="3.5"/><path d="M3 20c.7-3.6 3.3-5.5 6.5-5.5s5.8 1.9 6.5 5.5M19.5 7v6M16.5 10h6"/></g></svg>"##;
    /// `person.fill.checkmark`.
    pub const PERSON_CHECK: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="#fff"><circle cx="9.5" cy="8" r="3.8"/><path d="M2.5 20c0-3.6 3-6 7-6s7 2.4 7 6a.6.6 0 0 1-.6.6H3.1a.6.6 0 0 1-.6-.6z"/></g><path d="M16 10.5l2 2 4-4.2" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;
    /// `sparkles`.
    pub const SPARKLES: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="#fff"><path d="M10 3.5l1.6 4.6a3 3 0 0 0 1.8 1.8L18 11.5l-4.6 1.6a3 3 0 0 0-1.8 1.8L10 19.5l-1.6-4.6a3 3 0 0 0-1.8-1.8L2 11.5l4.6-1.6a3 3 0 0 0 1.8-1.8z"/><path d="M18.5 2l.7 1.9a1.3 1.3 0 0 0 .8.8l1.9.7-1.9.7a1.3 1.3 0 0 0-.8.8l-.7 1.9-.7-1.9a1.3 1.3 0 0 0-.8-.8L15 5.4l1.9-.7a1.3 1.3 0 0 0 .8-.8z"/></g></svg>"##;
}
