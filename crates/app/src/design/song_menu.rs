//! The song menu (Swift `SongActionsMenu`): right-click a song, or the
//! player's More button. Like, Add to Playlist and Share in a row on top,
//! then Play Next and Add to Queue, Download, and the More, Remove from…
//! and Go To submenus. The playing song's menu also has the Sleep Timer
//! and Listen Together.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::design::focus::button;
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{self, Tree, Widget};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::font::Weight;
use iced::widget::{
    Container, Space, Stack, column, container, mouse_area, row, scrollable, svg, text, text_input,
};
use iced::{
    Alignment, Background, Border, Element, Event, Length, Padding, Point, Rectangle, Size, Vector,
};
use swiftytube::networking::inner_tube_client_uploads::MusicUploads;
use trop::data::entities::playlist_entity::PlaylistEntity;
use trop::detail::artist_kind_service;
use trop::downloads::download_covers::LocalSong;
use trop::home::personalization_service::{RadioOptions, RadioStyle};
use trop::network::models::yt_item::{SongItem, YTArtist};
use trop::player::block_list::BlockList;
use trop::player::sleep_timer::{self, SleepTimer};

use crate::glide::Glide;
use crate::popover::Grow;
use crate::services::SongDetails;
use crate::{Message, Route, theme, ui};

pub(crate) const WIDTH: f32 = 268.0;
/// Song Details lists long values: its panel is wider.
const DETAILS_WIDTH: f32 = 380.0;
pub(crate) const ITEM: f32 = 40.0;
pub(crate) const PAD: f32 = 8.0;
/// The glass shader's id for the menu panel (`dock` and `player` list theirs).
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
    /// The song's row, on a page where songs can be selected.
    pub row: Option<PageRow>,
    /// The playlists that have the song.
    pub having: HashSet<String>,
    /// Those the song is going into or out of.
    pub changing: HashSet<String>,
    /// How far the panel has grown out of the click, and the submenu out of its row.
    pub grown: Glide,
    pub sub_grown: Glide,
}

#[derive(Clone, Copy)]
pub struct PageRow {
    pub index: usize,
    /// It's in a playlist whose songs the user can change.
    pub is_removable: bool,
}

impl Menu {
    pub fn new(song: SongItem, at: Point) -> Self {
        Self {
            song,
            at,
            queue_index: None,
            page: Page::Actions,
            opened_at: at,
            row: None,
            having: HashSet::new(),
            changing: HashSet::new(),
            grown: Self::growing(),
            sub_grown: Glide::at(1.0),
        }
    }

    fn growing() -> Glide {
        let mut glide = Glide::at(0.0);
        glide.go(1.0, GROW);
        glide
    }

    /// Shows `page`, a submenu growing out of the row at `at`.
    pub fn open(&mut self, page: Page, at: Point) {
        if !matches!(page, Page::Actions) && matches!(self.page, Page::Actions) {
            self.sub_grown = Self::growing();
        }
        self.page = page;
        self.opened_at = at;
    }

    pub fn moving(&self) -> bool {
        self.grown.moving() || self.sub_grown.moving()
    }
}

/// How long a panel takes to grow out of the click.
const GROW: Duration = Duration::from_millis(240);

/// What the menu panel lists.
#[derive(Clone, Debug)]
pub enum Page {
    Actions,
    /// After Add to Playlist: the playlists and their song counts, `None`
    /// while they load.
    Playlists(Option<Vec<(PlaylistEntity, i64)>>),
    /// New Playlist from Add to Playlist: the name typed so far.
    NewPlaylist(String),
    /// With the minutes typed.
    Sleep(String),
    /// Swift's More submenu: Start Radio, Pin, Share Lyrics Card.
    More,
    /// The song's artists, to block or allow one.
    Block,
    /// Swift's Remove from… submenu: the queue and the download.
    Remove,
    /// Swift's Go To submenu: Artist, Album, Similar Songs, Song Details.
    GoTo,
    /// Swift `RadioOptionsSheet`: the options Start Radio uses.
    /// and whether Infinite Radio is on.
    Radio(RadioOptions, bool),
    /// Swift `ArtistPickerSheet`: the song's artists, to open one.
    Artists,
    /// Swift `SongDetailsView`: `None` while the extras load.
    Details(Option<Box<SongDetails>>),
    /// Listen Together's room, and its pages.
    Together(crate::together::MenuPage),
    /// Remove Download asks before deleting the file.
    ConfirmRemove,
    /// Delete Upload asks before deleting the account's file.
    ConfirmUpload,
    /// And so does removing the song from the playlist on show.
    ConfirmUnlist,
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
    pub covers: &'a ui::Covers,
    /// The playing song has a music video, and whether it shows.
    pub video: Option<bool>,
    pub sleep: &'a SleepTimer,
    /// The last countdown's length.
    pub sleep_minutes: u64,
    /// A sleep session plays.
    pub sleep_session: bool,
    /// The Listen Together room, and the name and server it uses.
    pub together: &'a crate::together::Room,
    pub prefs: &'a trop::settings::settings_store::SettingsStore,
    /// The account's name and photo.
    pub profile: Option<(&'a str, Option<&'a str>)>,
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
    RadioInfinite(bool),
    /// Starts the radio with the options on the page.
    RadioStart,
    GoTo(Route),
    /// Asks the Listen Together host to play the song.
    Suggest,
    /// Opens the share card studio for the song.
    ShareCard,
    /// Opens the lyric picker for a share card of the playing song.
    ShareLyrics,
    Download,
    /// Deletes the saved file, after the confirmation page.
    RemoveDownload,
    /// Deletes the account's own file, after the confirmation page.
    DeleteUpload,
    /// Opens an artist; one without an id is looked up by name.
    OpenArtist(YTArtist),
    /// Loads the artists' kinds for the picker.
    ShowArtists,
    ShowDetails,
    /// Pins the song to Home's Quick Picks, or unpins it.
    Pin(bool),
    RemoveFromQueue(usize),
    /// Stops the song and empties the queue.
    StopAndClear,
    RemoveFromPlaylist,
    /// Selects the song on its page, to pick others too.
    Select,
    Open(Page),
    /// Shows the playing song's music video, or hides it.
    Video,
    /// Starts a countdown of this many minutes, or turns the timer off.
    Sleep(Option<u64>),
    SleepMinutes(String),
    SleepAtSongEnd,
    /// Calm music for this many minutes, or the end of it.
    SleepSession(Option<u64>),
    /// Never plays the song by itself, or allows it again.
    BlockSong(bool),
    BlockArtist(YTArtist, bool),
}

/// Height of the Like, Add to Playlist and Share row, as the dock's tabs.
const COMPACT: f32 = 68.0;
/// Beside what's in a row.
pub(crate) const ROW_INSET: f32 = 14.0;
/// Height of the line between sections.
const GAP: f32 = 9.0;
/// Swift's destructive red, for Remove from….
const RED: iced::Color = iced::Color::from_rgb(1.0, 0.27, 0.23);

/// The menu over the whole window: a click outside closes it. A submenu
/// opens on top of the actions, over the row that opened it (as iOS's);
/// the actions stay dimmed under it, and a click on them goes back.
pub fn view<'a>(menu: &'a Menu, context: Context<'a>) -> Element<'a, Message> {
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
    let backdrop = mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
        .on_press(Message::CloseMenu)
        .on_right_press(Message::CloseMenu);
    let mut layers = iced::widget::stack![
        iced::widget::opaque(backdrop),
        grow(
            actions,
            menu.at,
            Point::new(x, y),
            Size::new(width, height),
            menu.grown.value()
        )
    ];
    if !matches!(menu.page, Page::Actions) {
        layers = submenu(
            menu,
            &context,
            layers,
            Point::new(x, y),
            Size::new(width, height),
        );
    }
    layers.into()
}

/// The submenu over the dimmed actions, its first row over the row clicked.
fn submenu<'a>(
    menu: &'a Menu,
    context: &Context<'a>,
    layers: Stack<'a, Message>,
    at: Point,
    room: Size,
) -> Stack<'a, Message> {
    let (x, y, width, height) = (at.x, at.y, room.width, room.height);
    let window = context.window;
    let back = Message::MenuAction(Action::Open(Page::Actions));
    let dim = mouse_area(
        container(Space::new().width(width).height(height)).style(|_| container::Style {
            background: Some(Background::Color(iced::Color::from_rgba(
                0.0, 0.0, 0.0, 0.3,
            ))),
            border: Border::default().rounded(RADIUS),
            ..container::Style::default()
        }),
    )
    .on_press(back.clone())
    .on_right_press(back);
    let (sub, sub_width, sub_height) = panel(menu, &menu.page, context, SUB_GLASS);
    // Its first row over the row clicked, nudged right so both edges show.
    let sub_x = (x + SUB_NUDGE)
        .min(window.width - sub_width - theme::INSET)
        .max(theme::INSET);
    let sub_y = (menu.opened_at.y - PAD - ITEM / 2.0)
        .min(window.height - sub_height - theme::INSET)
        .max(theme::INSET);
    layers
        .push(place(iced::widget::opaque(dim), x, y))
        .push(grow(
            sub,
            menu.opened_at,
            Point::new(sub_x, sub_y),
            Size::new(sub_width, sub_height),
            menu.sub_grown.value(),
        ))
}

/// `panel` placed at `x`, `y` in the window.
fn place(panel: Element<'_, Message>, x: f32, y: f32) -> Container<'_, Message> {
    container(panel).padding(Padding {
        top: y,
        left: x,
        ..Padding::ZERO
    })
}

/// Grows out of the click `from`, as the popovers do.
fn grow(
    (list, glass): (Element<'_, Message>, u64),
    from: Point,
    at: Point,
    room: Size,
    grown: f32,
) -> Element<'_, Message> {
    Element::from(Grow {
        from: Rectangle::new(from, Size::ZERO),
        at,
        upward: false,
        room,
        grown,
        surface: crate::dock::surface(glass, RADIUS * grown),
        content: list,
    })
}

/// The submenu panel's glass id, apart from the actions' under it.
const SUB_GLASS: u64 = 17;
/// The menu panels' corner radius: a row's capsule fits its corners.
pub(crate) const RADIUS: f32 = ITEM / 2.0 + PAD;
/// A row's highlight, concentric with the panel: its radius less the margin.
const ROW_RADIUS: f32 = RADIUS - PAD;
/// How far right a submenu sits from the actions under it.
const SUB_NUDGE: f32 = 12.0;
/// One page's glass panel, with its width and height.
fn panel<'a>(
    menu: &'a Menu,
    page: &'a Page,
    context: &Context<'a>,
    glass: u64,
) -> ((Element<'a, Message>, u64), f32, f32) {
    let window = context.window;
    let one = |items| vec![items];
    // A submenu's name on top goes back (as iOS's).
    let submenu = |icon, title, items| vec![vec![back(icon, title, Page::Actions)], items];
    let sections: Vec<Vec<Element<'a, Message>>> = match page {
        Page::Actions => actions(menu, context),
        Page::More => submenu(icons::MORE_CIRCLE, "More", more_items(menu, context)),
        Page::Block => one(block_artist_items(&menu.song)),
        Page::Remove => submenu(icons::REMOVE, "Remove from…", remove_items(menu, context)),
        Page::GoTo => submenu(icons::GO_TO, "Go To", go_to_items(&menu.song)),
        Page::Sleep(minutes) => one(sleep_items(context.sleep, context.sleep_session, minutes)),
        Page::Radio(options, infinite) => one(radio_items(options, *infinite)),
        Page::Playlists(list) => one({
            let mut items = vec![item(icons::PLUS, "New Playlist…", Action::NewPlaylist)];
            match list {
                None => items.push(note("Loading playlists…")),
                Some(list) => items.extend(list.iter().map(|(playlist, count)| {
                    playlist_row(
                        context.covers,
                        playlist,
                        *count,
                        menu.having.contains(&playlist.id),
                    )
                })),
            }
            items
        }),
        Page::NewPlaylist(name) => one(new_playlist_items(name)),
        Page::Artists => one(artist_items(&menu.song)),
        Page::Details(details) => one(detail_items(&menu.song, details.as_deref())),
        Page::Together(page) => {
            context
                .together
                .menu_sections(*page, context.prefs, context.profile, context.covers)
        }
        Page::ConfirmRemove => one(vec![
            note("Remove this download?"),
            red_item(icons::DOWNLOAD, "Remove Download", Action::RemoveDownload),
            item(icons::BACK, "Cancel", Action::Open(Page::Remove)),
        ]),
        Page::ConfirmUpload => one(vec![
            note("Delete from YouTube Music?"),
            note("This can't be undone."),
            red_item(icons::REMOVE, "Delete Upload", Action::DeleteUpload),
            item(icons::BACK, "Cancel", Action::Open(Page::Remove)),
        ]),
        Page::ConfirmUnlist => one(vec![
            note("Remove it from this playlist?"),
            red_item(
                icons::PLAYLIST,
                "Remove from Playlist",
                Action::RemoveFromPlaylist,
            ),
            item(icons::BACK, "Cancel", Action::Open(Page::Remove)),
        ]),
    };
    // Like, Add to Playlist and Share (Swift's compact `ControlGroup`) over
    // the actions.
    let top = matches!(page, Page::Actions).then(|| (compact_row(&menu.song, context), COMPACT));
    let width = match page {
        Page::Details(_) => DETAILS_WIDTH,
        Page::Together(_) => crate::together::MENU_WIDTH,
        _ => WIDTH,
    };
    let (list, width, height) = rows(top, sections, width, window);
    ((list, glass), width, height)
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
    let (list, width, height) = rows(top, sections, width, window);
    let panel = iced::widget::stack![
        // The dock's own glass. A press between the rows stays in the menu.
        iced::widget::opaque(crate::dock::surface(glass, RADIUS)),
        list
    ]
    // The glass fills what it's given: the panel's own size.
    .width(width)
    .height(height);
    (panel.into(), width, height)
}

/// `frame`'s rows, without the glass under them.
fn rows<'a>(
    top: Option<(Element<'a, Message>, f32)>,
    sections: Vec<Vec<Element<'a, Message>>>,
    width: f32,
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
    let list = container(list).width(width).height(height);
    (list.into(), width, height)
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
    let is_local = LocalSong::is_local(&song.video_id);
    let queue = queue_items(context, is_local);
    sections.push(queue);
    sections.push(rest_items(context, is_local));
    let is_removable = menu.row.is_some_and(|row| row.is_removable);
    if context.downloaded || menu.queue_index.is_some() || is_removable || context.playing {
        sections.push(vec![opens(
            icons::REMOVE,
            "Remove from…",
            Page::Remove,
            RED,
        )]);
    }
    sections.push(vec![opens(
        icons::GO_TO,
        "Go To",
        Page::GoTo,
        theme::text(),
    )]);
    sections
}

/// Download, the playing song's rows, and More.
fn rest_items<'a>(context: &Context<'_>, is_local: bool) -> Vec<Element<'a, Message>> {
    let mut rest = Vec::new();
    // Swift `DownloadMenuButton`: nothing once saved.
    if context.downloading {
        rest.push(item_note(icons::DOWNLOAD, "Downloading…"));
    } else if !context.downloaded && !is_local {
        rest.push(item(icons::DOWNLOAD, "Download", Action::Download));
    }
    if context.playing {
        rest.extend(playing_items(context));
    }
    rest.push(opens(icons::MORE_CIRCLE, "More", Page::More, theme::text()));
    rest
}

/// Play Next, Add to Queue, and Suggest to Room for a guest.
fn queue_items<'a>(context: &Context<'_>, is_local: bool) -> Vec<Element<'a, Message>> {
    let mut queue = vec![
        item(icons::PLAY_NEXT, "Play Next", Action::PlayNext),
        item(icons::ADD_QUEUE, "Add to Queue", Action::AddToQueue),
    ];
    if context.together.is_guest() && !is_local {
        queue.push(item(
            crate::together::PEOPLE,
            "Suggest to Room",
            Action::Suggest,
        ));
    }
    queue
}

/// For the playing song: Show or Hide Video, Sleep Timer and Listen Together.
fn playing_items<'a>(context: &Context<'_>) -> Vec<Element<'a, Message>> {
    let mut items: Vec<Element<'a, Message>> = context
        .video
        .map(|is_shown| {
            let (icon, label) = if is_shown {
                (icons::PICTURE, "Hide Video")
            } else {
                (icons::VIDEO, "Show Video")
            };
            item(icon, label, Action::Video)
        })
        .into_iter()
        .collect();
    let sleep = match context.sleep.summary(Instant::now()) {
        Some(summary) => format!("Sleep Timer · {summary}"),
        None => "Sleep Timer…".to_owned(),
    };
    let moon = if context.sleep.is_active() {
        icons::MOON_FILL
    } else {
        icons::MOON
    };
    let left = context.sleep.left(Instant::now());
    let minutes = left.map_or(context.sleep_minutes, |left| left.as_secs().div_ceil(60));
    items.push(item(
        moon,
        &sleep,
        Action::Open(Page::Sleep(minutes.to_string())),
    ));
    let together = (context.together.room_code()).map_or("Listen Together".to_owned(), |code| {
        format!("Together · {code}")
    });
    items.push(opens(
        crate::together::PEOPLE,
        &together,
        Page::Together(crate::together::MenuPage::Main),
        theme::text(),
    ));
    items
}

/// A row's capsule, under the pointer.
fn row_style(_: &iced::Theme, status: button::Status) -> button::Style {
    button::Style {
        background: match status {
            button::Status::Pressed => Some(theme::pressed()),
            button::Status::Hovered => Some(theme::hover()),
            _ => None,
        }
        .map(Background::Color),
        border: Border::default().rounded(ROW_RADIUS),
        text_color: theme::text(),
        ..button::Style::default()
    }
}

/// Swift's compact row: Like, Add to Playlist and Share side by side,
/// each its glyph over its name. Like and Add to Playlist need an account.
fn compact_row<'a>(song: &SongItem, context: &Context<'_>) -> Element<'a, Message> {
    let cell = |icon: &'static [u8], tint, label: &'static str, action: Action| {
        button(
            container(
                column![
                    ui::icon(icon, 24.0).style(move |_, _| svg::Style { color: Some(tint) }),
                    text(label).size(12).font(theme::weight(Weight::Semibold)),
                ]
                .spacing(4)
                .align_x(Alignment::Center),
            )
            .center(Length::Fill),
        )
        .width(Length::Fill)
        .height(COMPACT)
        .padding(0)
        .on_press(Message::MenuAction(action))
        .style(|_, status| button::Style {
            background: Some(Background::Color(
                if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    theme::pressed()
                } else {
                    theme::hover()
                },
            )),
            border: Border::default().rounded(ROW_RADIUS),
            text_color: theme::text(),
            ..button::Style::default()
        })
        .into()
    };
    let mut cells: Vec<Element<'a, Message>> = Vec::new();
    // A song from the user's files is liked only here, and can't join a
    // playlist: those are all on YouTube Music.
    let is_local = LocalSong::is_local(&song.video_id);
    if context.account || is_local {
        cells.push(if context.liked {
            cell(icons::HEART_FILL, RED, "Unlike", Action::Like(false))
        } else {
            cell(icons::HEART, theme::text(), "Like", Action::Like(true))
        });
    }
    if context.account && !is_local {
        cells.push(cell(
            icons::ADD_PLAYLIST,
            theme::text(),
            "Playlist",
            Action::AddToPlaylist,
        ));
    }
    cells.push(cell(
        icons::SHARE,
        theme::text(),
        "Share",
        Action::ShareCard,
    ));
    iced::widget::Row::from_vec(cells)
        .spacing(6)
        .width(Length::Fill)
        .into()
}

/// Swift's More: Start Radio, Pin to Quick Picks, and Share Lyrics Card
/// for the playing song once its lyrics are in.
fn more_items<'a>(menu: &Menu, context: &Context<'_>) -> Vec<Element<'a, Message>> {
    let mut items = Vec::new();
    if !LocalSong::is_local(&menu.song.video_id) {
        items.push(item(icons::RADIO, "Start Radio…", Action::StartRadio));
    }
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
    if menu.row.is_some() {
        items.push(item(icons::CHECK_CIRCLE, "Select", Action::Select));
    }
    items.extend(block_items(&menu.song));
    items
}

/// Never Play This Song and Block Artist, or allowing them again.
fn block_items<'a>(song: &SongItem) -> Vec<Element<'a, Message>> {
    let is_blocked = BlockList::shared().has_song(&song.video_id);
    let mut items = vec![if is_blocked {
        item(
            icons::CHECK_CIRCLE,
            "Allow This Song",
            Action::BlockSong(false),
        )
    } else {
        item(
            icons::BLOCK,
            "Never Play This Song",
            Action::BlockSong(true),
        )
    }];
    match named_artists(song).as_slice() {
        [] => {}
        [artist] => items.push(block_artist_item(artist, None)),
        _ => items.push(opens(
            icons::BLOCK,
            "Block Artist",
            Page::Block,
            theme::text(),
        )),
    }
    items
}

/// Blocks the artist, or allows it. `name` stands for the usual label.
fn block_artist_item<'a>(artist: &YTArtist, name: Option<&str>) -> Element<'a, Message> {
    let is_blocked = BlockList::shared().blocks_artist(artist);
    let (icon, label) = if is_blocked {
        (icons::CHECK_CIRCLE, "Allow Artist")
    } else {
        (icons::BLOCK, "Block Artist")
    };
    let action = Action::BlockArtist(artist.clone(), !is_blocked);
    item(icon, name.unwrap_or(label), action)
}

fn block_artist_items<'a>(song: &SongItem) -> Vec<Element<'a, Message>> {
    (named_artists(song).into_iter())
        .map(|artist| {
            let is_blocked = BlockList::shared().blocks_artist(artist);
            let verb = if is_blocked { "Allow" } else { "Block" };
            block_artist_item(artist, Some(&format!("{verb} {}", artist.name)))
        })
        .collect()
}

/// Swift's Remove from…: the queue, when the menu came from it, and after
/// asking the playlist on show and the download.
fn remove_items<'a>(menu: &Menu, context: &Context<'_>) -> Vec<Element<'a, Message>> {
    let mut items = Vec::new();
    if let Some(index) = menu.queue_index {
        items.push(red_item(
            icons::PLAYLIST,
            "from Queue",
            Action::RemoveFromQueue(index),
        ));
    }
    if menu.row.is_some_and(|row| row.is_removable) {
        items.push(red_item(
            icons::PLAYLIST,
            "from Playlist",
            Action::Open(Page::ConfirmUnlist),
        ));
    }
    if context.downloaded {
        items.push(red_item(
            icons::DOWNLOAD,
            "from Downloads",
            Action::Open(Page::ConfirmRemove),
        ));
    }
    if context.account && menu.song.music_video_type.as_deref() == Some(MusicUploads::VIDEO_TYPE) {
        items.push(red_item(
            icons::REMOVE,
            "from YouTube Music",
            Action::Open(Page::ConfirmUpload),
        ));
    }
    if context.playing {
        items.push(red_item(
            icons::REMOVE,
            "Stop and Clear Queue",
            Action::StopAndClear,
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
    if !LocalSong::is_local(&song.video_id) {
        items.push(item(
            icons::SPARKLES,
            "Similar Songs…",
            Action::GoTo(Route::Similar(song.video_id.clone())),
        ));
    }
    items.push(item(icons::INFO, "Song Details…", Action::ShowDetails));
    items
}

/// A hairline between sections.
pub(crate) fn separator<'a>() -> Element<'a, Message> {
    container(
        container(Space::new().width(Length::Fill).height(1)).style(|_| container::Style {
            background: Some(Background::Color(theme::pressed())),
            ..container::Style::default()
        }),
    )
    .center_y(GAP)
    .padding([0.0, ROW_INSET])
    .into()
}

/// A row opening a submenu, a chevron at its end.
pub(crate) fn opens<'a>(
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

/// A submenu's name on top: back to `to`.
pub(crate) fn back<'a>(icon: &'static [u8], title: &str, to: Page) -> Element<'a, Message> {
    let content = row![
        ui::icon(icons::BACK, 18.0).style(|_, _| svg::Style {
            color: Some(theme::secondary())
        }),
        text(title.to_owned())
            .size(14)
            .font(theme::weight(Weight::Bold))
            .width(Length::Fill),
        ui::icon(icon, 18.0).style(|_, _| svg::Style {
            color: Some(theme::secondary())
        }),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    button(container(content).center_y(ITEM).padding([0.0, ROW_INSET]))
        .width(Length::Fill)
        .padding(0)
        .on_press(Message::MenuAction(Action::Open(to)))
        .style(|_, status| button::Style {
            background: Some(Background::Color(
                if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    theme::pressed()
                } else {
                    theme::hover()
                },
            )),
            border: Border::default().rounded(ROW_RADIUS),
            text_color: theme::text(),
            ..button::Style::default()
        })
        .into()
}

/// A destructive row, in red.
fn red_item<'a>(icon: &'static [u8], label: &str, action: Action) -> Element<'a, Message> {
    red_button(icon, label, Message::MenuAction(action))
}

/// A menu row that removes something.
pub(crate) fn red_button<'a>(
    icon: &'static [u8],
    label: &str,
    message: Message,
) -> Element<'a, Message> {
    menu_row(icon, label, None, RED, message)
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
                color: Some(theme::secondary())
            }),
            text(ui::fit(label, WIDTH - 76.0, 14.0))
                .size(14)
                .color(theme::secondary())
                .wrapping(text::Wrapping::None),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .center_y(ITEM)
    .padding([0.0, ROW_INSET])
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
        Some(details) => stream_items(&mut rows, details),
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

/// The Stream rows: the resolved stream, or else the cached format.
fn stream_items(rows: &mut Vec<Element<'_, Message>>, details: &SongDetails) {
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

fn heading<'a>(label: &'a str) -> Element<'a, Message> {
    container(
        text(label)
            .size(12)
            .font(theme::weight(Weight::Bold))
            .color(theme::secondary()),
    )
    .center_y(ITEM)
    .padding([0.0, ROW_INSET])
    .into()
}

/// A label and its value, the value cut to fit the row.
fn detail<'a>(label: &'a str, value: &str) -> Element<'a, Message> {
    let value = if value.is_empty() { "—" } else { value };
    container(
        row![
            text(label).size(14).color(theme::secondary()),
            Space::new().width(Length::Fill),
            text(ui::fit(value, DETAILS_WIDTH - 140.0, 14.0))
                .size(14)
                .wrapping(text::Wrapping::None),
        ]
        .align_y(Alignment::Center),
    )
    .center_y(ITEM)
    .padding([0.0, ROW_INSET])
    .into()
}

/// A playlist to add the song to. One that has it is grey with a tick, and
/// takes it out.
fn playlist_row<'a>(
    covers: &'a ui::Covers,
    playlist: &'a PlaylistEntity,
    count: i64,
    has_song: bool,
) -> Element<'a, Message> {
    const COVER: f32 = 28.0;
    let end: Element<'a, Message> = if has_song {
        ui::icon(icons::CHECK, 18.0)
            .style(|_, _| svg::Style {
                color: Some(theme::accent_text()),
            })
            .into()
    } else {
        let count = match count {
            0 => String::new(),
            count => count.to_string(),
        };
        text(count).size(13).color(theme::secondary()).into()
    };
    let content = row![
        ui::cover(covers, playlist.thumbnail_url.as_deref(), COVER, 7.0),
        text(ui::fit(&playlist.name, WIDTH - 124.0, 14.0))
            .size(14)
            .font(theme::weight(Weight::Semibold))
            .color(if has_song {
                theme::secondary()
            } else {
                theme::text()
            })
            .wrapping(text::Wrapping::None)
            .width(Length::Fill),
        end,
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    let add = Action::AddTo(playlist.id.clone(), playlist.name.clone());
    button(container(content).center_y(ITEM))
        .width(Length::Fill)
        .padding(Padding {
            left: (ITEM - COVER) / 2.0 + 2.0,
            right: ROW_INSET,
            ..Padding::ZERO
        })
        .on_press(Message::MenuAction(add))
        .style(row_style)
        .into()
}

/// Swift `SleepTimerSheet`: what's left, End of Song, the countdowns, any
/// other length, and Off while one runs.
fn sleep_items<'a>(
    timer: &SleepTimer,
    in_session: bool,
    minutes: &'a str,
) -> Vec<Element<'a, Message>> {
    let now = Instant::now();
    let mut items = Vec::new();
    if let (Some(left), Some(clock)) = (timer.left(now), timer.clock(now)) {
        let ends = jiff::Zoned::now().saturating_add(left);
        items.push(note(format!(
            "{clock} left · pauses at {}",
            ends.strftime("%H:%M")
        )));
    } else if timer.stops_at_song_end {
        items.push(note("Pauses when this song ends"));
    }
    items.push(checked(
        "End of Song",
        Action::SleepAtSongEnd,
        timer.stops_at_song_end,
    ));
    items.extend(sleep_timer::PRESETS.iter().map(|&minutes| {
        let label = match minutes {
            60 => "1 hour".to_owned(),
            m => format!("{m} minutes"),
        };
        checked(
            &label,
            Action::Sleep(Some(minutes)),
            timer.minutes == Some(minutes),
        )
    }));
    let typed = minutes.parse::<u64>().ok().filter(|minutes| *minutes > 0);
    let start = typed.map(|minutes| Message::MenuAction(Action::Sleep(Some(minutes))));
    let custom = row![
        text_input("15", minutes)
            .on_input(|minutes| Message::MenuAction(Action::SleepMinutes(minutes)))
            .on_submit_maybe(start.clone())
            .size(14)
            .padding([6, 10])
            .width(56)
            .align_x(Alignment::Center)
            .style(ui::field_style),
        text("minutes")
            .size(14)
            .font(theme::weight(Weight::Semibold))
            .width(Length::Fill),
        crate::playlist_edit::pill("Start", None, start, false),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    items.push(container(custom).center_y(ITEM).padding([0, 4]).into());
    if timer.is_active() {
        items.push(item(
            crate::downloads::downloads::icons::CLOSE,
            "Turn Off Timer",
            Action::Sleep(None),
        ));
    }
    if in_session {
        items.push(item(
            icons::MOON_FILL,
            "End Sleep Session",
            Action::SleepSession(None),
        ));
    } else if let Some(minutes) = typed {
        items.push(item(
            icons::MOON,
            "Sleep Session",
            Action::SleepSession(Some(minutes)),
        ));
        items.push(note("Calm music, not in your history"));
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
fn radio_items<'a>(options: &RadioOptions, infinite: bool) -> Vec<Element<'a, Message>> {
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
                theme::text()
            } else {
                theme::secondary()
            }),
        }))
        .padding(6)
        .on_press_maybe(enabled.then_some(Message::MenuAction(Action::RadioLimit(limit))))
        .style(|_, status| button::Style {
            background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                .then_some(Background::Color(theme::pressed())),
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
            .color(theme::secondary())
            .width(28)
            .align_x(Alignment::Center),
        step(icons::PLUS, options.limit + 5),
    ]
    .align_y(Alignment::Center);
    items.push(
        container(tracks)
            .center_y(ITEM)
            .padding(Padding {
                left: ROW_INSET,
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
    items.push(checked(
        "Infinite Radio",
        Action::RadioInfinite(!infinite),
        infinite,
    ));
    items.push(note("For every radio, when 5 are left"));
    items.push(item(icons::RADIO, "Start Radio", Action::RadioStart));
    items
}

/// A choice with a check mark when it is the current one.
fn checked<'a>(label: &str, action: Action, on: bool) -> Element<'a, Message> {
    let mark: Element<'a, Message> = if on {
        ui::icon(icons::CHECK, 18.0)
            .style(|_, _| svg::Style {
                color: Some(theme::accent_text()),
            })
            .into()
    } else {
        Space::new().width(18).into()
    };
    let content = row![
        text(label.to_owned())
            .size(14)
            .font(theme::weight(Weight::Semibold))
            .width(Length::Fill),
        mark,
    ]
    .align_y(Alignment::Center);
    button(container(content).center_y(ITEM).padding([0.0, ROW_INSET]))
        .width(Length::Fill)
        .padding(0)
        .on_press(Message::MenuAction(action))
        .style(row_style)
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
    menu_row(icon, label, None, theme::text(), message)
}

/// A row: the glyph, the label in `tint`, and `trailing` at the end.
fn menu_row<'a>(
    icon: &'static [u8],
    label: &str,
    trailing: Option<&'static [u8]>,
    tint: iced::Color,
    message: Message,
) -> Element<'a, Message> {
    let mut content = row![
        ui::icon(icon, 20.0).style(move |_, _| svg::Style { color: Some(tint) }),
        text(ui::fit(label, WIDTH - 104.0, 14.0))
            .size(14)
            .font(theme::weight(Weight::Semibold))
            .color(tint)
            .wrapping(text::Wrapping::None)
            .width(Length::Fill),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    if let Some(trailing) = trailing {
        content = content.push(ui::icon(trailing, 14.0).style(|_, _| svg::Style {
            color: Some(theme::secondary()),
        }));
    }
    button(container(content).center_y(ITEM).padding([0.0, ROW_INSET]))
        .width(Length::Fill)
        .padding(0)
        .on_press(message)
        .style(row_style)
        .into()
}

/// One line: the menu counts a row's height for it, so a longer note is cut.
pub(crate) fn note<'a>(label: impl text::IntoFragment<'a>) -> Element<'a, Message> {
    container(text(label).size(14).color(theme::secondary()))
        .center_y(ITEM)
        .padding([0.0, ROW_INSET])
        .into()
}

/// Right-click on a song opens its menu: `Message::SongMenu`.
pub fn on_right_click<'a>(
    content: impl Into<Element<'a, Message>>,
    song: &SongItem,
    row: Option<(Arc<Vec<SongItem>>, usize)>,
) -> Element<'a, Message> {
    mouse_area(content)
        .on_right_press(Message::SongMenu(Box::new(song.clone()), row))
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
    /// `play.rectangle`.
    pub const VIDEO: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="3" y="5" width="18" height="14" rx="3" fill="none" stroke="#fff" stroke-width="2"/><path d="M10 9.2v5.6a.5.5 0 0 0 .8.4l4-2.8a.5.5 0 0 0 0-.8l-4-2.8a.5.5 0 0 0-.8.4z" fill="#fff"/></svg>"##;
    /// `photo`.
    pub const PICTURE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linejoin="round"><rect x="3" y="5" width="18" height="14" rx="3"/><path d="M3.5 16.5l4.5-4 3.5 3 4-4.5 5 5"/></g><circle cx="8.2" cy="9.2" r="1.4" fill="#fff"/></svg>"##;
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
    /// `doc.on.doc`.
    pub const COPY: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"><rect x="8.5" y="8.5" width="11.5" height="12" rx="2.5"/><path d="M5.5 15.5A1.8 1.8 0 0 1 4 13.7V5.8A2.3 2.3 0 0 1 6.300 3.5H13.500a1.8 1.8 0 0 1 1.8 1.500"/></g></svg>"##;
    pub const LINK: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"><path d="M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1"/><path d="M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1"/></g></svg>"##;
    /// `square.and.arrow.up`.
    pub const SHARE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3v12M8 7l4-4 4 4M8 11H6v9h12v-9h-2"/></g></svg>"##;
    pub const INFO: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="8.5"/><path d="M12 11v5.5M12 7.8v.2"/></g></svg>"##;
    /// `nosign`.
    pub const BLOCK: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="8.5"/><path d="M6.200 6.200l11.600 11.600"/></g></svg>"##;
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
