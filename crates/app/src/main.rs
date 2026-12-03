//! WoofMusic Desktop: window, navigation, player and queue (see docs/MILESTONES.md).
// No console window behind the app on Windows.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod backdrop;
mod badge_art;
mod bleed;
mod board;
mod collections;
mod comments;
mod corners;
mod cover_crop;
mod crate_covers;
mod crate_dig;
#[cfg(target_os = "linux")]
// Tests never write the real desktop entry, so its code is unused there.
#[cfg_attr(test, allow(dead_code))]
mod desktop_entry;
mod devices;
mod dock;
mod downloads;
mod equalizer;
mod fade;
mod feeds;
mod follow;
mod frame;
mod glass;
mod glide;
mod home;
mod integrations;
mod kinetic;
mod library;
mod links;
mod liquid;
mod login;
mod looks;
mod lyrics;
mod marquee;
mod media_controls;
mod messages;
mod now_playing;
mod offline;
mod pages;
mod picture;
mod player;
mod playlist_edit;
mod popover;
mod problems;
mod profile;
mod pup;
mod releases;
mod search;
mod services;
mod settings;
mod share_card;
mod shell;
mod skip_glyph;
mod sleep_glow;
mod song_menu;
mod speed_dial;
mod stickers;
mod sync;
mod theme;
mod tiles;
mod title_bar;
mod together;
mod transitions;
mod ui;
mod videos;
mod virtual_list;
mod wash;
mod welcome;
mod woof_look;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use iced::font::Weight;
use iced::widget::operation::{focus, scroll_to};
use iced::widget::{Space, button, container, opaque, scrollable, slider, stack, text};
use iced::{
    Background, Border, Color, Element, Length, Padding, Point, Size, Subscription, Task, keyboard,
    window,
};
use swiftytube::streaming::stream_cache::StreamCache;
use trop::audio::crossfade::{NowPlayingState, TransitionSettings};
use trop::audio::now_playing::{PlayerDefaults, Queue, SavedQueue};
use trop::audio::playback_speed::PlaybackSpeed;
use trop::audio::player_controller::player_controller::State as PlayState;
use trop::audio::sleep_timer::{self, SleepTimer};
use trop::audio::sponsor_block::{Segment, SponsorBlock};
use trop::database::entities::playlist_entity::PlaylistEntity;
use trop::detail::detail_models::{
    AlbumDetailInfo, ArtistDetailInfo, PlaylistDetailInfo, PodcastDetailInfo,
};
use trop::networking::models::home_page::{ExploreSection, MoodItem};
use trop::networking::models::yt_item::{SongItem, YTItem};
use trop::playback::episode_playback_store::{self, EpisodePlaybackStore};
use trop::services::download_covers::LocalSong;
use trop::services::personalization_service::RadioOptions;
use trop::settings::play_sync;
use trop::settings::settings_store::write_whole;
use trop::settings::settings_sync::SyncedSettings;
use trop::utilities::connectivity::Connectivity;

use dock::Panel;
use glide::Glide;
use pages::LibraryFilter;
use popover::Popover;
use services::{Artwork, Library, Lyrics, Services};
use swiftytube::auth::account_info::AccountInfo;
use swiftytube::auth::profile_storage::{Registry, base_dir};
use transitions::Transitions;
use trop::playback::playback_state_service::{PlayRecord, PlaybackStateService};
use trop::playback::youtube_history_report::YouTubeHistoryReport;

pub(crate) const APP_ID: &str = "com.laskywolf.woofmusic";

/// Rows past this many get no cover download until long lists are virtualized.
pub(crate) const MAX_ROW_COVERS: usize = 300;

/// Previous restarts the song instead once it has played this long, in seconds.
const RESTART_AFTER: f64 = 3.0;

/// After this many songs failed in a row, only a saved one can follow.
const MAX_FAILURES_IN_A_ROW: usize = 3;

/// Tall enough for Home's Quick Picks to show whole above the dock.
const WINDOW_SIZE: Size = Size::new(1280.0, 840.0);
/// How far past the top bar the page fades back in.
const FADE_PAST: f32 = 16.0;

pub fn main() -> iced::Result {
    #[cfg(target_os = "linux")]
    desktop_entry::name_the_sound();
    match std::env::args().nth(1).as_deref() {
        Some("--login") => login::run(false),
        Some("--refresh") => login::run(true),
        _ => {}
    }
    // RUST_LOG=info shows the player's and the crossfade's log.
    problems::init();
    if links::launched().is_some_and(|opened| links::hand_over(&opened)) {
        return Ok(());
    }
    let app = iced::application(App::new, App::update, App::view);
    theme::inter()
        .fold(app, |app, font| app.font(font))
        .title("WoofMusic")
        .subscription(App::subscription)
        .font(include_bytes!("../assets/Bricolage.ttf").as_slice())
        .font(include_bytes!("../assets/GreatVibes.ttf").as_slice())
        .default_font(theme::FONT)
        .style(|_, _| iced::theme::Style {
            background_color: backdrop::clear(),
            text_color: theme::text(),
        })
        .scale_factor(|app| app.zoom)
        .window(window::Settings {
            icon: window_icon(),
            size: dev_size().unwrap_or(WINDOW_SIZE),
            // Dev aid: WOOF_MAXIMIZED=1 opens it maximized.
            maximized: std::env::var("WOOF_MAXIMIZED").is_ok(),
            min_size: Some(Size::new(880.0, 560.0)),
            decorations: false,
            // `close_window` closes it.
            exit_on_close_request: false,
            transparent: backdrop::transparent(),
            #[cfg(target_os = "linux")]
            platform_specific: window::settings::PlatformSpecific {
                application_id: APP_ID.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .run()
}

/// A page the app can show. The dock's tabs start a new stack; the others push.
#[derive(Debug, Clone, PartialEq)]
pub enum Route {
    Home,
    Library,
    Explore,
    Album(String),
    Artist(String),
    Playlist(String),
    Podcast(String),
    Mood(MoodItem),
    /// Library shortcuts, read from the database.
    LikedSongs,
    TopSongs,
    /// Saved songs and downloads in progress.
    Downloads,
    /// Songs like this one (Swift `SimilarSongsView`).
    Similar(String),
    /// One category of the settings.
    SettingsTab(settings::Tab),
    Equalizer,
    /// The account, Woof Recap and badges.
    Profile,
    /// Every play, newest first.
    History,
    /// What Enter in the Search panel found.
    Search,
}

impl Route {
    /// Cache key of a detail page's data; `None` for the tabs.
    fn key(&self) -> Option<String> {
        match self {
            Route::Album(id) => Some(format!("album:{id}")),
            Route::Artist(id) => Some(format!("artist:{id}")),
            Route::Playlist(id) => Some(format!("playlist:{id}")),
            Route::Podcast(id) => Some(format!("podcast:{id}")),
            Route::Mood(mood) => Some(format!(
                "mood:{}:{}",
                mood.title,
                mood.params.as_deref().unwrap_or_default()
            )),
            Route::LikedSongs => Some("liked".to_owned()),
            Route::TopSongs => Some("top100".to_owned()),
            Route::Downloads => Some("downloads".to_owned()),
            Route::Similar(id) => Some(format!("similar:{id}")),
            Route::Home
            | Route::Library
            | Route::Explore
            | Route::SettingsTab(_)
            | Route::Equalizer
            | Route::Profile
            | Route::History
            | Route::Search => None,
        }
    }
}

/// A page on the navigation stack and how far it was scrolled.
struct Entry {
    route: Route,
    offset: f32,
}

/// The loaded data of a detail page. `songs` is the queue its Play button starts.
#[derive(Debug)]
pub enum Detail {
    Album {
        info: AlbumDetailInfo,
        songs: Arc<Vec<SongItem>>,
    },
    Artist {
        info: ArtistDetailInfo,
        songs: Arc<Vec<SongItem>>,
        shelves: Vec<YTItem>,
    },
    Playlist {
        info: PlaylistDetailInfo,
        songs: Arc<Vec<SongItem>>,
    },
    Podcast {
        info: PodcastDetailInfo,
        songs: Arc<Vec<SongItem>>,
    },
    Mood(Vec<ExploreSection>),
    /// Liked Songs or My Top 100.
    Songs(Arc<Vec<SongItem>>),
}

impl Detail {
    /// Album tracks come without cover and often without artists: they take the album's.
    fn album(info: AlbumDetailInfo) -> Self {
        let songs = info
            .songs
            .iter()
            .cloned()
            .map(|mut song| {
                song.thumbnail_url = song.thumbnail_url.or_else(|| info.thumbnail_url.clone());
                if song.artists.is_empty() {
                    song.artists = info.artists.clone();
                }
                song
            })
            .collect();
        Self::Album {
            songs: Arc::new(songs),
            info,
        }
    }

    fn artist(info: ArtistDetailInfo) -> Self {
        Self::Artist {
            songs: Arc::new(info.songs.clone()),
            shelves: pages::artist_items(&info),
            info,
        }
    }

    fn playlist(info: PlaylistDetailInfo) -> Self {
        Self::Playlist {
            songs: Arc::new(info.songs.clone()),
            info,
        }
    }

    /// The episodes as songs, one for one, so a row's index plays its episode.
    fn podcast(info: PodcastDetailInfo) -> Self {
        let songs = info.episodes.iter().map(ui::episode_song).collect();
        Self::Podcast {
            songs: Arc::new(songs),
            info,
        }
    }

    fn cover_urls(&self) -> Vec<String> {
        let songs = |songs: &[SongItem]| {
            songs
                .iter()
                .take(MAX_ROW_COVERS)
                .filter_map(|song| song.thumbnail_url.clone())
                .collect::<Vec<_>>()
        };
        match self {
            Detail::Album { info, .. } => info.thumbnail_url.iter().cloned().collect(),
            Detail::Artist { info, shelves, .. } => info
                .thumbnail_url
                .iter()
                .cloned()
                .chain(songs(&info.songs))
                .chain(
                    shelves
                        .chunk_by(|a, b| pages::is_song(a) == pages::is_song(b))
                        .flat_map(|items| {
                            ui::cover_urls(items, items.len(), pages::is_song(&items[0]))
                        }),
                )
                .collect(),
            Detail::Playlist { info, .. } => info
                .thumbnail_url
                .iter()
                .cloned()
                .chain(songs(&info.songs))
                .collect(),
            Detail::Podcast { info, songs: list } => info
                .thumbnail_url
                .iter()
                .cloned()
                .chain(songs(list))
                .collect(),
            Detail::Mood(sections) => explore_covers(sections),
            Detail::Songs(list) => songs(list),
        }
    }
}

struct App {
    services: Arc<Services>,
    /// The saved accounts (Swift `AccountState.profiles`).
    profiles: Registry,
    /// An account is being added or opened.
    switching: bool,
    /// What opens above the dock.
    panels: dock::Panels,
    popovers: popover::Popovers,
    /// The player's own state: how far it fills the window, its cards.
    view: player::View,
    board: board::Board,
    /// Where the tabs' platter is (a tab's index).
    tabs: Glide,
    /// The tabs' pages slide along with it.
    pages_slide: bool,
    /// The newest song on the dock's shelf, and when one last joined it.
    heard_first: Option<String>,
    heard_moved: Option<Instant>,
    /// The speed dial under the player's timeline, opening or closing.
    speed_dial: Option<speed_dial::Dial>,
    maximized: bool,
    /// How much bigger everything is than in a small window. `window` is the
    /// window's size divided by it.
    zoom: f32,
    /// Never empty: the last entry is the page on screen.
    stack: Vec<Entry>,
    home: home::Home,
    crate_dig: crate_dig::Game,
    videos: videos::Videos,
    /// Over everything until it's done.
    welcome: Option<welcome::Welcome>,
    /// How much of the Offline badge replaces Home's title.
    offline_title: Glide,
    /// `None` until Explore is first opened.
    explore: Option<Load<Vec<ExploreSection>>>,
    releases: releases::State,
    /// The family chip chosen on Explore.
    explore_family: Option<String>,
    details: HashMap<String, Load<Arc<Detail>>>,
    search: search::State,
    covers: ui::Covers,
    /// Covers that couldn't be loaded, to try again later.
    missing_covers: HashSet<String>,
    /// Covers asked for, until `Message::Cover` answers.
    loading_covers: HashSet<String>,
    /// `None` until Library first opens; reloaded each time it opens.
    library: Option<Load<Library>>,
    library_filter: Option<LibraryFilter>,
    shelves: library::State,
    /// A library sync is running.
    syncing: bool,
    player: Player,
    /// The player fills the window, or is growing to.
    now_playing: bool,
    comments: comments::Comments,
    /// The current song's lyrics, with its video id; fetched as each song starts.
    lyrics: Option<(String, Load<Arc<Lyrics>>)>,
    queue_list: virtual_list::State,
    queue_drag: Option<now_playing::QueueDrag>,
    /// The current song's large cover and colours, with its video id.
    artwork: Option<(String, Artwork)>,
    /// The player's colours, from that cover.
    colors: now_playing::Colors,
    wash: wash::Wash,
    /// The dock's platter, and what it marks.
    platter: Option<(liquid::Blob, dock::Spot)>,
    /// Counts how long each song plays, for My Top 100 and history.
    plays: PlaybackStateService,
    /// The current song's play as YouTube Music's history knows it, once it counts as listened.
    report: Option<Arc<YouTubeHistoryReport>>,
    /// The History and Activity pages.
    feeds: feeds::Feeds,
    profile: profile::Profile,
    /// The share card studio, over everything while open.
    studio: Option<share_card::Studio>,
    /// Listen Together: the room and its panel.
    together: together::Room,
    /// Crossfades and AutoMix between songs; `None` without libmpv.
    transitions: Option<Transitions>,
    session: Session,
    /// Counts the changes of account.
    sessions: u32,
    /// Why the last sign-in did not finish, under the sign-in button.
    sign_in_error: Option<String>,
    /// The cookie-paste fallback's field.
    cookie_header: String,
    downloads: downloads::Downloads,
    settings: settings::State,
    /// Settings sync with WoofMusic on iPhone.
    sync: sync::State,
    devices: devices::Devices,
    /// The open song menu.
    menu: Option<song_menu::Menu>,
    /// Where the last right-click was, in the window: the song menu opens there.
    right_click: Point,
    /// Where the last left press was, in the window.
    press: Point,
    window: Size,
    /// The account's liked songs (Swift `LikeStore`).
    liked: HashSet<String>,
    /// A short message above the dock, with its id so a newer one is not cleared early.
    notice: Option<(u64, String)>,
    /// Repeat, volume, equalizer and podcast speed, as saved.
    defaults: PlayerDefaults,
    speed: PlaybackSpeed,
    sleep: SleepTimer,
    /// When the playing song is expected to end: see `predicted_end`.
    song_end: Option<Instant>,
    skip: skip_glyph::Skip,
    looks: looks::Looks,
    /// The playing song's non-music parts.
    sponsor: SponsorBlock,
    /// Where podcast episodes and long videos stopped.
    episodes: EpisodePlaybackStore,
    /// The queue as last written to `queue.json` (Persist Queue).
    saved_queue: SavedQueue,
    playlist_edit: playlist_edit::State,
    collections: collections::State,
    /// The newest music link being opened; an older one's answer is dropped.
    link_request: u64,
    /// The lyrics options, karaoke greeting and share card.
    lyrics_extras: lyrics::State,
    /// This app's volume in the system mixer, 0–1, once sound plays.
    stream_volume: Option<f32>,
}

pub enum Session {
    Guest,
    /// The login window is open, or pasted cookies are being checked.
    SigningIn,
    /// The account's name and photo, `None` while they load.
    SignedIn(Option<Result<AccountInfo, String>>),
}

/// The queue and what the player shows.
#[derive(Default)]
struct Player {
    /// The songs, the current one, Play Next, shuffle and repeat.
    queue: Queue,
    state: PlayState,
    position: f64,
    duration: f64,
    /// The stream is being resolved; the bar shows the song before audio starts.
    starting: bool,
    error: Option<String>,
    /// Counts play requests, so a slow stream for a skipped song is dropped.
    request: u64,
    /// Where the seek slider is while it is dragged; `Tick` leaves it alone.
    seeking: Option<f64>,
    /// Where a retried song picks up after a load error (Swift `resumeOnLoad`).
    resume_at: Option<f64>,
    /// When each song last failed to load, so a second failure stops instead
    /// of retrying forever.
    failures: HashMap<String, Instant>,
    /// Songs that failed since one last loaded.
    failures_in_a_row: usize,
    /// The app moved to this song by itself: if it fails, the next one plays.
    /// A song the user picked stays, with its error.
    skips_on_failure: bool,
    /// The song loading stays paused.
    starts_paused: bool,
    /// The song playing is the same one, so the new one goes on from where it is
    /// once it has loaded.
    keeps_time: bool,
    /// The song `plays` counts. Its play time is saved after the queue may
    /// already hold other songs, so the row is named from here.
    tracked: Option<SongItem>,
}

impl Player {
    fn song(&self) -> Option<&SongItem> {
        self.queue.song()
    }

    /// Songs that can't play now are passed over.
    fn next_index(&self) -> Option<usize> {
        self.queue.next_index(downloads::is_playable)
    }

    fn previous_index(&self) -> Option<usize> {
        self.queue.previous_index(downloads::is_playable)
    }

    fn has_next(&self) -> bool {
        self.next_index().is_some()
    }

    /// Swift `skipFailedSong`: what plays after a song that failed. After a
    /// network error, or several failures in a row, only a saved song can
    /// follow: the others would fail too.
    fn after_failure(
        &mut self,
        is_network: bool,
        is_playable: impl Fn(&SongItem) -> bool,
        is_saved: impl Fn(&str) -> bool,
    ) -> Option<usize> {
        self.failures_in_a_row += 1;
        let needs_saved = is_network || self.failures_in_a_row >= MAX_FAILURES_IN_A_ROW;
        self.queue
            .next_index(|song| is_playable(song) && (!needs_saved || is_saved(&song.video_id)))
    }
}

enum Load<T> {
    Loading,
    Loaded(T),
    Failed(String),
}

#[derive(Debug, Clone)]
pub enum Message {
    /// The player's volume row moved.
    SetStreamVolume(f32),
    TitleBar(title_bar::Message),
    /// The window should close.
    CloseWindow(window::Id),
    Devices(devices::Msg),
    /// Opens this card from the top bar, or closes it.
    Popover(Option<Popover>),
    /// This picture, blurred for behind its page.
    Wash(String, Option<Arc<wash::Picture>>),
    Resized(Size),
    /// The desktop switched between light and dark.
    SystemTheme(iced::theme::Mode),
    /// The window's size while everything was this much bigger, and whether
    /// it's maximized.
    Measured {
        size: Size,
        maximized: bool,
        zoom: f32,
    },
    /// Push a page.
    Navigate(Route),
    /// The artist a song menu looked up by name, and the page it was asked from.
    ArtistFound(Route, String),
    /// An artist's page, looked up by name when the song carries no id.
    OpenArtist(trop::networking::models::yt_item::YTArtist),
    /// A tab in the dock: start over from that page.
    Tab(Route),
    /// A single mood or genre among Explore's filters. From another one's
    /// page it takes that page's place.
    OpenMood(MoodItem),
    /// Opens a panel above the dock in place of any other, or closes it.
    ShowPanel(Option<Panel>),
    /// The player's Lyrics and Comments tabs; the open one closes again.
    ShowCard(player::Card),
    /// Opens Up Next in the player's panel.
    ShowQueue,
    /// Up Next lists the whole queue, or only what's after the song.
    WholeQueue,
    Board(board::Msg),
    /// Typed in the search field: opens Search.
    SearchFor(String),
    FocusSearch,
    /// Opens or closes the speed dial, from the player's speed chip.
    SpeedDial(bool),
    /// From the speed dial: clamped to 0.5...3 and snapped to 0.05.
    SetSpeed(f64),
    Back,
    PageScrolled(f32),
    /// Scrolls the page to this offset, like the user did.
    ScrollPage(f32),
    LibraryLoaded(Result<Library, String>),
    Synced,
    /// A filter chip: shows only that section, or everything again.
    LibraryFilter(LibraryFilter),
    Library(library::Msg),
    /// YouTube's Home page is in, or failed with nothing to show.
    HomeLoaded(u64, Result<services::HomeFeed, String>),
    Home(home::Msg),
    ExploreLoaded(Result<services::Explore, String>),
    Releases(releases::Msg),
    /// For the account that had this number of `sessions`.
    DetailLoaded(u32, String, Result<Arc<Detail>, String>),
    Search(search::Msg),
    /// A music link from the search box or the command line.
    OpenLink(String),
    LinkOpenedOutside(links::Opened),
    LinkOpened(u64, Result<services::LinkTarget, String>),
    /// Reload the page on screen after a failure.
    Retry,
    Cover(String, Option<iced::widget::image::Handle>),
    /// Play `songs` from `index` on.
    PlayQueue(Arc<Vec<SongItem>>, usize),
    /// Plays a song, then its radio (Swift `playSingleWithRadio`).
    PlayWithRadio(Box<SongItem>),
    RadioAdded(String, Result<(Vec<SongItem>, usize), String>),
    Resolved(u64, Result<(String, Option<f64>), services::PlayError>),
    /// The computer went offline, or came back.
    ConnectionChanged,
    TogglePlay,
    Next,
    Previous,
    /// The seek slider moved; the song jumps there on release (`Seek`).
    Seeking(f64),
    Seek,
    Tick,
    Artwork(String, Option<Artwork>),
    /// Grows the player to the whole window, or shrinks it back.
    ToggleNowPlaying,
    Comments(comments::Msg),
    LyricsLoaded(String, Result<Arc<Lyrics>, String>),
    RetryLyrics,
    /// A lyric line was clicked: the song jumps to where it starts.
    SeekTo(f64),
    SkipFrame(std::time::Instant),
    /// Explore's family chip; `None` goes back to all genres.
    ExploreFamily(Option<String>),
    /// The path chips of a sub-genre: back to Explore with the family chosen.
    ExplorePath(String),
    /// Opens YouTube Studio in the browser to change the profile picture.
    ChangePicture,
    /// Opens or closes the full-screen cover.
    FullscreenCover(bool),
    LooksFrame(std::time::Instant),
    /// Right-click on a lyric line.
    QueueScrolled(scrollable::Viewport),
    /// The grip of this queue song was pressed.
    QueueDrag(usize),
    /// The cursor moved to this height in the queue list during a drag.
    QueueDragMove(f32),
    /// The mouse button came up: the dragged song lands.
    QueueDrop,
    /// Escape: closes what's on top, one thing at a time.
    Dismiss,
    Snapshot(window::Screenshot),
    SignIn,
    CookieInput(String),
    ImportCookies,
    SignOut,
    /// The session at start, after sign-out, or once a sign-in finished: signed in or not.
    SessionReady(bool),
    /// The login window or the pasted cookies answered. Only this ends `SigningIn`.
    /// Whether the app must restart on the account's own data.
    SignInDone(Result<bool, String>),
    Account(Result<AccountInfo, String>),
    /// `profiles.json` changed: read it again.
    /// Whether the app must restart on the account's own data.
    ProfilesChanged(bool),
    AddAccount,
    /// `true`: the new account has its own data, so the app restarts on it.
    AccountAdded(Result<bool, String>),
    SwitchProfile(String),
    ProfileSwitched(Result<(), String>),
    /// Another saved account to switch to, or none.
    SignedOut(bool),
    Download(downloads::Msg),
    /// Creating, renaming, deleting and editing playlists.
    PlaylistEdit(playlist_edit::Msg),
    Pages(collections::Msg),
    /// The Settings page.
    Settings(settings::Message),
    Sync(sync::Msg),
    /// The lyrics options menu, karaoke and the share card.
    Lyrics(lyrics::Message),
    /// A Playback setting changed: transitions use it from the next song.
    Transitions(TransitionSettings),
    /// Sent by `song_menu::root` before the song under the cursor sends `SongMenu`.
    RightClickAt(Point),
    /// Sent by `song_menu::root` on a left press: a submenu opens over it.
    PressAt(Point),
    /// Opens the song menu; the index is the song's place in the queue panel.
    /// With its list and its place there, when it's a row.
    SongMenu(Box<SongItem>, Option<(Arc<Vec<SongItem>>, usize)>),
    /// The player's More button: the menu of the playing song.
    MoreMenu,
    MenuAction(song_menu::Action),
    CloseMenu,
    MenuPlaylists(Vec<(PlaylistEntity, i64)>),
    /// An answer nobody needs to act on; the window still draws again (an artist kind arrived).
    Noop,
    MenuDetails(String, Box<services::SongDetails>),
    Likes(HashSet<String>),
    Like(Box<SongItem>, bool),
    Liked(Box<SongItem>, bool, Result<(), String>),
    /// A radio for the song with this id, to follow it in the queue.
    Radio(String, Result<(Vec<SongItem>, usize), String>),
    /// The queue ran out: a radio of the song that ended (Swift `autoplaySimilar`).
    AutoplayRadio(String, Result<(Vec<SongItem>, usize), String>),
    /// The playlist's id, empty for a new one, and its name.
    AddedToPlaylist(String, String, Result<(), String>),
    ClearNotice(u64),
    /// Shows a sentence above the dock.
    Notify(String),
    Shuffle,
    Repeat,
    /// From the system's media controls, 0...1.
    Volume(f64),
    /// Loads the page on screen again.
    Refresh,
    /// The window is in front again.
    Focused,
    /// Liked Songs' sort, or My Top 100's period.
    SongOrder(services::SongOrder),
    Equalizer(equalizer::Msg),
    /// SponsorBlock's segments for a song.
    Segments(String, Vec<Segment>),
    SkipNonMusic(bool),
    /// The History and Activity pages.
    Feeds(feeds::Msg),
    Profile(profile::Msg),
    CrateDig(crate_dig::Msg),
    Video(videos::Msg),
    Welcome(welcome::Msg),
    /// Opens the share card studio; `true` when it comes from the lyric picker.
    OpenStudio(share_card::Content, bool),
    Studio(share_card::Msg),
    Together(together::Msg),
    /// Loads these covers into the cache.
    FetchCovers(Vec<String>),
}

impl App {
    fn new() -> (Self, Task<Message>) {
        let services = Services::new();
        let settings = settings::State::new(&services);
        let mut stack = vec![Entry {
            route: settings.start_route(),
            offset: 0.0,
        }];
        match dev_route() {
            Some(route) if route.key().is_none() => stack[0].route = route,
            Some(route) => stack.push(Entry { route, offset: 0.0 }),
            None => {}
        }
        let mut app = Self {
            profiles: Registry::load(),
            switching: false,
            panels: dock::Panels::default(),
            popovers: popover::Popovers::default(),
            view: player::View::default(),
            board: board::Board::default(),
            tabs: Glide::at(dock::tab_index(&stack[0].route).unwrap_or(0) as f32),
            pages_slide: false,
            heard_first: None,
            heard_moved: None,
            speed_dial: None,
            services: services.clone(),
            maximized: false,
            zoom: 1.0,
            stack,
            home: home::Home::default(),
            crate_dig: crate_dig::Game::default(),
            videos: videos::Videos::default(),
            offline_title: Glide::at(0.0),
            explore: None,
            releases: releases::State::default(),
            // Dev aid: WOOF_FAMILY=Pop opens Explore with that family chosen.
            explore_family: std::env::var("WOOF_FAMILY").ok(),
            details: HashMap::new(),
            search: search::State::default(),
            covers: HashMap::new(),
            missing_covers: HashSet::new(),
            loading_covers: HashSet::new(),
            library: None,
            library_filter: None,
            shelves: library::State::new(),
            syncing: false,
            player: Player::default(),
            // Dev aid: WOOF_NOW_PLAYING=1 opens the full player once a song plays.
            now_playing: std::env::var("WOOF_NOW_PLAYING").is_ok(),
            lyrics: None,
            queue_list: virtual_list::State::default(),
            queue_drag: None,
            artwork: None,
            colors: now_playing::Colors::default(),
            wash: wash::Wash::default(),
            platter: None,
            plays: PlaybackStateService::default(),
            report: None,
            feeds: feeds::Feeds::default(),
            profile: profile::Profile::default(),
            studio: None,
            together: together::Room::default(),
            comments: comments::Comments::default(),
            transitions: services
                .player
                .clone()
                .map(|player| Transitions::new(player, transition_settings())),
            // Dev aid: WOOF_SIGNED_IN=1 shows the signed-in pages without a session.
            sessions: 0,
            session: if std::env::var("WOOF_SIGNED_IN").is_ok() {
                Session::SignedIn(None)
            } else {
                Session::Guest
            },
            sign_in_error: None,
            cookie_header: String::new(),
            downloads: downloads::Downloads::default(),
            menu: None,
            right_click: Point::ORIGIN,
            press: Point::ORIGIN,
            window: dev_size().unwrap_or(WINDOW_SIZE),
            liked: HashSet::new(),
            notice: None,
            defaults: PlayerDefaults::default_path()
                .map(|path| PlayerDefaults::load(&path))
                .unwrap_or_default(),
            speed: PlaybackSpeed::default(),
            sleep: SleepTimer::default(),
            song_end: None,
            skip: skip_glyph::Skip::default(),
            looks: looks::Looks::default(),
            sponsor: SponsorBlock::default(),
            saved_queue: SavedQueue::default(),
            episodes: EpisodePlaybackStore::default_path()
                .map(|path| EpisodePlaybackStore::load(&path))
                .unwrap_or_default(),
            playlist_edit: playlist_edit::State::default(),
            collections: collections::State::default(),
            link_request: 0,
            lyrics_extras: lyrics::State::new(&services),
            stream_volume: None,
            settings,
            sync: sync::State::load(),
            devices: devices::Devices::new(base_dir().map(|dir| dir.join("device_id"))),
            welcome: welcome::Welcome::first(),
        };
        // Swift `restoreQueueIfNeeded`: back on the last song, not playing.
        // WOOF_MENU restores it too, for the menu on a profile without network.
        if (app.settings.prefs.persist_queue || std::env::var("WOOF_MENU").is_ok())
            && let Some(saved) = SavedQueue::default_path().map(|path| SavedQueue::load(&path))
            && let Some(queue) = Queue::restored(&saved)
        {
            app.player.queue = queue;
            app.saved_queue = saved;
        }
        app.player.queue.is_repeat_on = app.defaults.repeat;
        if app.now_playing {
            app.view = player::View::open();
        }
        // Dev aids: WOOF_LYRICS=1 and WOOF_COMMENTS=1 open that card.
        for (name, card) in [
            ("WOOF_LYRICS", player::Card::Lyrics),
            ("WOOF_COMMENTS", player::Card::Comments),
        ] {
            if std::env::var(name).is_ok() {
                app.view.card = card;
                app.view.open_top(true);
            }
        }
        app.board = board::Board::saved(app.defaults.board.as_deref());
        // Dev aid: WOOF_LOOK=cover|bloom|sleep starts that player look;
        // sleep:5 starts the night sky 5 s in, sleep:-12 12 s before the end.
        match std::env::var("WOOF_LOOK").as_deref() {
            // cover:0.4 is 0.4 s into the opening when the snapshot is taken.
            Ok(look) if look.starts_with("cover") => {
                let into = look.strip_prefix("cover:").and_then(|s| s.parse().ok());
                let shot = std::env::var("WOOF_SNAPSHOT_DELAY")
                    .ok()
                    .and_then(|ms| ms.parse().ok())
                    .map(Duration::from_millis);
                let opened = match (into, shot) {
                    (Some(into), Some(shot)) => {
                        Instant::now() + shot - Duration::from_secs_f32(into)
                    }
                    _ => Instant::now(),
                };
                app.looks.open_cover(opened);
            }
            Ok("bloom") => app.looks.bloom_start(Instant::now()),
            Ok(look) if look.starts_with("sleep:-") => {
                let left: f32 = look["sleep:-".len()..].parse().unwrap_or(5.0);
                let now = Instant::now();
                app.sleep
                    .start(1, now - Duration::from_secs_f32(60.0 - left));
            }
            Ok(look) if look.starts_with("sleep") => {
                let into = look.strip_prefix("sleep:").and_then(|s| s.parse().ok());
                let ended = Instant::now() - Duration::from_secs_f32(into.unwrap_or(0.0));
                app.looks.slept(ended, "Sweet dreams");
            }
            _ => {}
        }
        app.speed.show_rates = app.defaults.podcast_speeds.clone();
        let time_bent = app.note_time_bent();
        if let Some(player) = &services.player {
            player.set_volume(app.defaults.volume);
            player.set_equalizer(app.defaults.equalizer());
        }
        // Dev aid: WOOF_SEARCH=query searches at start; WOOF_TYPE=query only
        // types it.
        let search = match (std::env::var("WOOF_SEARCH"), std::env::var("WOOF_TYPE")) {
            (Ok(query), _) => {
                app.search.query = query;
                Task::done(Message::Search(search::Msg::Submit))
            }
            (_, Ok(query)) => Task::done(Message::Search(search::Msg::Input(query))),
            _ => links::launched().map_or(Task::none(), |opened| {
                Task::done(Message::OpenLink(opened.link))
            }),
        };
        let enter = app.enter();
        let restored = app.song_changed();
        let panel = app.start_panel();
        let panel = app.show_panel(panel);
        let popover = app.start_popover();
        let popover = app.show_popover(popover);
        if std::env::var("WOOF_PANEL").is_ok_and(|panel| panel == "edit") {
            let _ = app.update_board(board::Msg::Edit);
        }
        let saved = downloads::load(&services);
        // Dev aid: WOOF_SCROLL=px scrolls the page once it has loaded.
        let scroll = match std::env::var("WOOF_SCROLL")
            .ok()
            .and_then(|v| v.parse().ok())
        {
            Some(offset) => {
                Task::future(tokio::time::sleep(Duration::from_secs(10))).then(move |_| {
                    // scroll_to moves the page without its on_scroll: report it too.
                    Task::batch([
                        scroll_page_to(offset),
                        Task::done(Message::PageScrolled(offset)),
                    ])
                })
            }
            None => Task::none(),
        };
        let stats = app.settings.stats(&services);
        let menu = if app.player.song().is_some() && std::env::var("WOOF_MENU").is_ok() {
            // Once the window is up and the session back.
            Task::future(tokio::time::sleep(Duration::from_secs(2))).then(|_| dev_menu())
        } else {
            Task::none()
        };
        (
            app,
            Task::batch([
                // Home loads once the saved session is back, so it is the account's Home.
                Task::perform(services.clone().restore(), Message::SessionReady),
                Task::future(services.trim_covers()).discard(),
                enter,
                restored,
                time_bent,
                panel,
                popover,
                search,
                scroll,
                snapshot_task(),
                media_controls::attach(),
                saved,
                settings::load(),
                sync::load_code(),
                stats,
                profile::dev_open(),
                backdrop::apply(),
                menu,
                iced::system::theme().map(Message::SystemTheme),
            ]),
        )
    }

    fn route(&self) -> &Route {
        &self.stack.last().expect("the stack is never empty").route
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.handle(message);
        self.persist_queue();
        let changed = self
            .sync
            .watch(&self.settings.prefs, self.defaults.skip_non_music);
        self.follow_welcome();
        self.follow_disc();
        self.follow_platter();
        let late = self.follow_devices();
        Task::batch([task, self.follow_video(), changed, self.follow_wash(), late])
    }

    /// Swift `persistQueueState` after every change of the queue, while
    /// Persist Queue is on.
    // ponytail: writes on the UI thread; the file is small and changes only with the queue.
    fn persist_queue(&mut self) {
        let prefs = &self.settings.prefs;
        if !prefs.persist_queue
            || prefs.is_incognito
            || self.player.queue.is_saved_as(&self.saved_queue)
        {
            return;
        }
        self.saved_queue = self.player.queue.saved();
        if let Some(path) = SavedQueue::default_path()
            && let Err(error) = self.saved_queue.save(&path)
        {
            log::warn!("Could not save the queue: {error}");
        }
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            message @ (Message::Popover(..)
            | Message::TitleBar(..)
            | Message::CloseWindow(..)
            | Message::Devices(..)
            | Message::SystemTheme(..)
            | Message::Resized(..)
            | Message::RightClickAt(..)
            | Message::PressAt(..)
            | Message::SongMenu(..)
            | Message::SpeedDial(..)
            | Message::SetSpeed(..)) => self.handle_popover(message),
            message @ (Message::MoreMenu
            | Message::CloseMenu
            | Message::MenuAction(..)
            | Message::Noop
            | Message::MenuDetails(..)
            | Message::MenuPlaylists(..)
            | Message::Likes(..)
            | Message::Like(..)) => self.handle_more_menu(message),
            message @ (Message::Liked(..)
            | Message::Radio(..)
            | Message::PlayWithRadio(..)
            | Message::RadioAdded(..)) => self.handle_liked(message),
            message @ (Message::AutoplayRadio(..)
            | Message::AddedToPlaylist(..)
            | Message::ClearNotice(..)) => self.handle_autoplay_radio(message),
            message @ (Message::Shuffle
            | Message::Refresh
            | Message::Focused
            | Message::SongOrder(..)
            | Message::Volume(..)
            | Message::Repeat
            | Message::Equalizer(..)
            | Message::Segments(..)
            | Message::SkipNonMusic(..)
            | Message::Measured { .. }) => self.handle_shuffle(message),
            message @ (Message::OpenMood(..)
            | Message::ShowPanel(..)
            | Message::ShowCard(..)
            | Message::ShowQueue
            | Message::WholeQueue
            | Message::Board(..)
            | Message::SearchFor(..)
            | Message::FocusSearch) => self.handle_open_mood(message),
            message @ (Message::Navigate(..)
            | Message::ArtistFound(..)
            | Message::OpenArtist(..)
            | Message::Tab(..)) => self.handle_navigate(message),
            message @ (Message::Back
            | Message::PageScrolled(..)
            | Message::ScrollPage(..)
            | Message::SignIn
            | Message::CookieInput(..)
            | Message::ImportCookies
            | Message::SignOut
            | Message::SignedOut(..)) => self.handle_back(message),
            message @ (Message::Notify(..) | Message::ProfilesChanged(..)) => {
                self.handle_notify(message)
            }
            message @ (Message::AddAccount
            | Message::AccountAdded(..)
            | Message::SwitchProfile(..)
            | Message::ProfileSwitched(..)
            | Message::SignInDone(..)) => self.handle_add_account(message),
            message @ (Message::SessionReady(..)
            | Message::Download(..)
            | Message::PlaylistEdit(..)
            | Message::Pages(..)) => self.handle_session_ready(message),
            message @ (Message::Account(..)
            | Message::LibraryLoaded(..)
            | Message::Synced
            | Message::LibraryFilter(..)
            | Message::Library(..)
            | Message::HomeLoaded(..)) => self.handle_account(message),
            message @ (Message::Home(..)
            | Message::Releases(..)
            | Message::ExploreLoaded(..)
            | Message::DetailLoaded(..)) => self.handle_home(message),
            message @ (Message::Search(..)
            | Message::Retry
            | Message::Wash(..)
            | Message::Cover(..)
            | Message::ConnectionChanged
            | Message::PlayQueue(..)
            | Message::LinkOpenedOutside(..)) => self.handle_search(message),
            message @ (Message::OpenLink(..) | Message::LinkOpened(..)) => {
                self.handle_open_link(message)
            }
            message @ Message::Resolved(..) => self.handle_resolved(message),
            message @ (Message::TogglePlay
            | Message::Next
            | Message::FullscreenCover(..)
            | Message::LooksFrame(..)
            | Message::ExploreFamily(..)) => self.handle_toggle_play(message),
            message @ (Message::ExplorePath(..)
            | Message::ChangePicture
            | Message::SkipFrame(..)
            | Message::SetStreamVolume(..)
            | Message::Seeking(..)
            | Message::Seek
            | Message::Artwork(..)) => self.handle_explore_path(message),
            message @ (Message::ToggleNowPlaying
            | Message::Comments(..)
            | Message::LyricsLoaded(..)
            | Message::RetryLyrics
            | Message::SeekTo(..)
            | Message::QueueScrolled(..)
            | Message::QueueDrag(..)
            | Message::QueueDragMove(..)) => self.handle_toggle_now_playing(message),
            message @ Message::QueueDrop => self.handle_queue_drop(message),
            message @ (Message::Dismiss | Message::Previous) => self.handle_dismiss(message),
            message @ (Message::Tick
            | Message::Settings(..)
            | Message::CrateDig(..)
            | Message::Video(..)
            | Message::Welcome(..)
            | Message::Sync(..)) => self.handle_tick(message),
            message @ (Message::Profile(..)
            | Message::OpenStudio(..)
            | Message::Studio(..)
            | Message::Together(..)
            | Message::FetchCovers(..)) => self.handle_profile(message),
            message @ (Message::Feeds(..) | Message::Lyrics(..)) => self.handle_feeds(message),
            message @ (Message::Transitions(..) | Message::Snapshot(..)) => {
                self.handle_transitions(message)
            }
        }
    }

    /// The panel open at start: Search when it's the start page. Dev aid:
    /// WOOF_PANEL=board|song|search opens that one, WOOF_PANEL=edit
    /// the board being edited.
    fn start_panel(&self) -> Option<Panel> {
        let page = std::env::var("WOOF_PAGE");
        match std::env::var("WOOF_PANEL").as_deref() {
            Ok("board" | "edit") => Some(Panel::Board),
            Ok("song") => Some(Panel::Song),
            Ok("search") => Some(Panel::Search),
            Ok("recent") => Some(Panel::Recent),
            _ if page.as_deref() == Ok("search") || std::env::var("WOOF_SEARCH").is_ok() => {
                Some(Panel::Search)
            }
            _ if page.is_err() && self.settings.starts_on_search() => Some(Panel::Search),
            _ => None,
        }
    }

    /// Dev aids: WOOF_PANEL=new|notifications|account|devices opens that card, and
    /// WOOF_CROP=photo.jpg crops that photo.
    fn start_popover(&mut self) -> Option<Popover> {
        if let Ok(photo) = std::env::var("WOOF_CROP") {
            let photo = std::fs::read(photo).ok();
            let photo = photo.and_then(|bytes| cover_crop::decode(&bytes));
            self.playlist_edit.crop = photo.map(|photo| cover_crop::Crop::new(None, photo));
        }
        let popover = match std::env::var("WOOF_PANEL").as_deref() {
            Ok("new") => Popover::NewPlaylist,
            Ok("notifications") => Popover::Notifications,
            Ok("account") => Popover::Account,
            Ok("devices") => {
                self.press = self.dock().bar.center();
                return Some(Popover::Devices);
            }
            _ => return None,
        };
        // About where the top bar's buttons are.
        self.press = Point::new(
            self.window.width - title_bar::BUTTONS - 80.0,
            title_bar::HEIGHT / 2.0,
        );
        Some(popover)
    }

    /// Where the tabs' platter sits, from 0 on the first tab, sliding
    /// between them; `None` on a page that isn't a tab's.
    pub(crate) fn tab_at(&self) -> Option<f32> {
        if let Some(at) = dev_slide() {
            return Some(at);
        }
        dock::tab_index(&self.stack[0].route)?;
        Some(self.tabs.value())
    }

    /// Explore's data: its page, and the genres in Search and on the board.
    pub(crate) fn load_explore(&mut self) -> Task<Message> {
        if self.explore.is_some() {
            return Task::none();
        }
        self.explore = Some(Load::Loading);
        Task::perform(self.services.clone().load_explore(), Message::ExploreLoaded)
    }

    /// Asks for the window's size, which the toolkit gives divided by `zoom`.
    fn measure(&self) -> Task<Message> {
        let zoom = self.zoom;
        window::latest().and_then(move |id| {
            window::size(id).then(move |size| {
                window::is_maximized(id).then(move |maximized| {
                    // Full screen counts as maximized: square corners, no resize edges.
                    window::mode(id).map(move |mode| Message::Measured {
                        size,
                        maximized: maximized || mode == window::Mode::Fullscreen,
                        zoom,
                    })
                })
            })
        })
    }

    /// Starts loading what the page on screen needs, unless it is loaded or loading.
    fn enter(&mut self) -> Task<Message> {
        self.collections.reset();
        self.shelves.stop();
        match self.route().clone() {
            Route::Home => {
                let cx = self.profile_cx();
                let recap = self.profile.enter_home(&cx, &self.settings.prefs);
                Task::batch([recap, self.sync(false)])
            }
            // Read again each time: songs were added and downloaded meanwhile.
            Route::Library => Task::batch([
                self.reload_library(),
                self.sync(false),
                self.place_shelves(),
            ]),
            Route::SettingsTab(tab) => Task::batch([
                settings::load(),
                self.update_sync(sync::Msg::Opened),
                self.settings
                    .update(settings::Message::Tab(tab), &self.services),
            ]),
            Route::Equalizer | Route::Search => Task::none(),
            Route::History => self.enter_history(),
            Route::Profile => {
                let cx = self.profile_cx();
                Task::batch([self.profile.enter(&cx), self.sync_plays()])
            }
            Route::Explore => self.load_explore(),
            route => self.load_page(route),
        }
    }

    /// Loads the data of an album, artist, playlist… unless it's there or on its way.
    fn load_page(&mut self, route: Route) -> Task<Message> {
        let Some(key) = route.key() else {
            return Task::none();
        };
        if self.details.contains_key(&key) {
            return Task::none();
        }
        self.details.insert(key.clone(), Load::Loading);
        self.load_detail(key, route)
    }

    /// Saves play time and history off the UI thread.
    fn save_plays(&mut self, records: Vec<PlayRecord>) -> Task<Message> {
        let Some(PlayRecord::PlayTime { video_id, .. } | PlayRecord::Playback { video_id, .. }) =
            records.first()
        else {
            return Task::none();
        };
        let song = (self.player.tracked.clone()).filter(|song| song.video_id == *video_id);
        let played = records
            .iter()
            .any(|record| matches!(record, PlayRecord::Playback { .. }));
        if let Some(song) = song.as_ref().filter(|_| played)
            && !self.settings.prefs.is_incognito
        {
            self.feeds.mark_heard(song);
        }
        let save = Task::future(self.services.clone().save_plays(song, records)).discard();
        if played {
            // A new play in the history: the dock's shelf shows it.
            save.chain(self.feeds.read_local(&self.services))
        } else {
            save
        }
    }

    /// Sends the play to YouTube Music's history (Swift `YouTubeHistoryReport`):
    /// opens it once it counts as listened (`PlayRecord::Playback`), then reports
    /// the time played every 30 s and when the song ends (`last`).
    fn report_plays(
        &mut self,
        records: &[PlayRecord],
        elapsed: Duration,
        last: bool,
    ) -> Task<Message> {
        let mut tasks = Vec::new();
        let url = (self.report.as_ref()).and_then(|r| r.watch(elapsed.as_secs_f64(), last));
        if let Some(url) = url {
            tasks.push(Task::future(self.services.clone().send_report(url)).discard());
        }
        if last {
            self.report = None;
        }
        // Incognito: songs stay out of YouTube Music's history.
        for record in records.iter().filter(|_| !self.settings.prefs.is_incognito) {
            // YouTube doesn't know the songs from the user's files.
            if let PlayRecord::Playback { video_id, ms, .. } = record
                && !LocalSong::is_local(video_id)
            {
                let report = Arc::new(YouTubeHistoryReport::new(video_id));
                // A play recorded as it ends has no later reports.
                if !last {
                    self.report = Some(report.clone());
                }
                let seconds = *ms as f64 / 1000.0;
                tasks.push(
                    Task::future(self.services.clone().start_report(report, seconds)).discard(),
                );
            }
        }
        Task::batch(tasks)
    }

    /// Swift `SyncBridge`: `forceFullSync` when asked for, or else
    /// `checkAndSyncIfStale`.
    fn sync(&mut self, forced: bool) -> Task<Message> {
        if self.syncing || !matches!(self.session, Session::SignedIn(_)) {
            return Task::none();
        }
        self.syncing = true;
        Task::perform(self.services.clone().sync_library(forced), |()| {
            Message::Synced
        })
    }

    /// Swift's pull to refresh, for the page on screen. It keeps what it
    /// shows until the new data is in.
    fn refresh(&mut self) -> Task<Message> {
        if self.popovers.open == Some(Popover::Notifications) {
            return self.feeds.refresh_activity(&self.services);
        }
        match self.route().clone() {
            Route::Home => Task::batch([load_home(&self.services), self.sync(false)]),
            Route::History => self.enter_history(),
            Route::Explore => {
                Task::perform(self.services.clone().load_explore(), Message::ExploreLoaded)
            }
            Route::Library => Task::batch([self.sync(true), self.reload_library()]),
            route => self.reload_page(route),
        }
    }

    fn play(&mut self, songs: Arc<Vec<SongItem>>, index: usize) -> Task<Message> {
        // A click in the queue panel moves within the queue, keeping shuffle
        // and Play Next (Swift `moveQueueIndex`).
        if Arc::ptr_eq(&songs, &self.player.queue.songs) {
            if !songs.get(index).is_some_and(downloads::is_playable) {
                return Task::none();
            }
            self.player.queue.move_to(index);
            return self.start();
        }
        let mut queue = self.player.queue.clone();
        queue.set(&songs, index);
        // Offline, the first saved song from there on starts. With none,
        // what is playing goes on.
        let first = (queue.index..queue.songs.len())
            .find(|index| downloads::is_playable(&queue.songs[*index]));
        let Some(first) = first else {
            return if songs.is_empty() {
                Task::none()
            } else if Connectivity::is_offline() {
                self.notify("You're offline, and these songs aren't downloaded.")
            } else {
                self.notify("These songs can't be played.")
            };
        };
        queue.index = first;
        self.player.queue = queue;
        self.start()
    }

    /// Swift `NowPlaying.stopped` at the end of a song: repeat it, play the
    /// next one, or continue with a radio of it (Autoplay Similar).
    fn song_ended(&mut self) -> Task<Message> {
        if self.sleep.stops_at_song_end {
            self.sleep.cancel();
            let message = self.sleep.finish_message();
            self.looks.slept(Instant::now(), message);
            return Task::none();
        }
        if self.player.queue.is_repeat_on {
            return self.start();
        }
        if self.player.has_next() {
            let next = self.next();
            self.player.skips_on_failure = true;
            return next;
        }
        let Some(song) = self.player.song() else {
            return Task::none();
        };
        if !self.settings.prefs.autoplay_similar {
            return Task::none();
        }
        let video_id = song.video_id.clone();
        Task::perform(
            self.services
                .clone()
                .radio(video_id.clone(), RadioOptions::default()),
            move |result| Message::AutoplayRadio(video_id, result),
        )
    }

    fn menu_action(&mut self, action: song_menu::Action) -> Task<Message> {
        use song_menu::Action;
        let Some(mut menu) = self.menu.take() else {
            return Task::none();
        };
        let song = menu.song.clone();
        match action {
            Action::PlayNext => {
                self.player.queue.enqueue_next(song);
                self.notify("Playing next")
            }
            Action::AddToQueue => {
                self.player.queue.append(std::slice::from_ref(&song));
                self.notify("Added to the queue")
            }
            Action::Like(liked) => self.like(song, liked),
            Action::AddToPlaylist => {
                menu.open(song_menu::Page::Playlists(None), self.press);
                self.menu = Some(menu);
                Task::perform(self.services.clone().playlists(), Message::MenuPlaylists)
            }
            Action::AddTo(playlist_id, name) => {
                // It stays open, to add the song to others too.
                let is_new = menu.added.insert(playlist_id.clone());
                self.menu = Some(menu);
                if !is_new {
                    return Task::none();
                }
                let added = self
                    .services
                    .clone()
                    .add_to_playlist(playlist_id.clone(), song.video_id);
                Task::perform(added, move |result| {
                    Message::AddedToPlaylist(playlist_id, name, result)
                })
            }
            Action::NewPlaylist => {
                menu.page = song_menu::Page::NewPlaylist(String::new());
                self.menu = Some(menu);
                iced::widget::operation::focus(song_menu::NEW_PLAYLIST_INPUT)
            }
            Action::PlaylistName(name) => {
                menu.page = song_menu::Page::NewPlaylist(name);
                self.menu = Some(menu);
                Task::none()
            }
            Action::CreatePlaylist => {
                let song_menu::Page::NewPlaylist(name) = &menu.page else {
                    return Task::none();
                };
                let title = name.trim().to_owned();
                if title.is_empty() {
                    self.menu = Some(menu);
                    return Task::none();
                }
                Task::perform(
                    self.services
                        .clone()
                        .create_playlist_with(title.clone(), vec![song.video_id]),
                    move |result| {
                        let added = result.and_then(|(_, added)| added);
                        Message::AddedToPlaylist(String::new(), title.clone(), added)
                    },
                )
            }
            Action::StartRadio => {
                menu.open(
                    song_menu::Page::Radio(self.settings.prefs.radio_options()),
                    self.press,
                );
                self.menu = Some(menu);
                Task::none()
            }
            Action::RadioStyle(_) | Action::RadioLimit(_) | Action::RadioExplicit(_) => {
                if let song_menu::Page::Radio(options) = &mut menu.page {
                    match action {
                        Action::RadioStyle(style) => options.style = style,
                        Action::RadioLimit(limit) => options.limit = limit,
                        Action::RadioExplicit(on) => options.allow_explicit = on,
                        _ => {}
                    }
                }
                self.menu = Some(menu);
                Task::none()
            }
            Action::RadioStart => {
                let song_menu::Page::Radio(options) = menu.page else {
                    return Task::none();
                };
                let mut prefs = self.settings.prefs.clone();
                prefs.save_radio_options(options);
                Task::batch([
                    self.settings
                        .update(settings::Message::Change(prefs), &self.services),
                    self.start_radio(song, options),
                ])
            }
            Action::GoTo(route) => self.update(Message::Navigate(route)),
            Action::ShareLyrics => self.update(Message::Lyrics(lyrics::Message::ShareCard(None))),
            Action::Suggest => {
                self.menu = None;
                self.update(Message::Together(together::Msg::Suggest(Box::new(song))))
            }
            Action::ShareCard => {
                let content = share_card::Content {
                    lines: Vec::new(),
                    title: song.title.clone(),
                    artist: ui::artists(&song.artists),
                    cover: None,
                    colors: trop::utilities::ui_image_color_extraction::FALLBACK_COLORS,
                    start_time: None,
                    video_id: Some(song.video_id.clone()),
                };
                // The cover first, so the card opens complete.
                match song.thumbnail_url.clone() {
                    Some(url) => Task::perform(self.services.clone().artwork(url), move |art| {
                        let mut content = content.clone();
                        if let Some(art) = art {
                            content.cover = Some(art.image);
                            content.colors = art.colors;
                        }
                        Message::OpenStudio(content, false)
                    }),
                    None => Task::done(Message::OpenStudio(content, false)),
                }
            }
            Action::Download => self.update_download(downloads::Msg::Start(Box::new(song))),
            Action::RemoveDownload => {
                self.update_download(downloads::Msg::RemoveSongs(vec![song.video_id]))
            }
            Action::OpenArtist(artist) => self.update(Message::OpenArtist(artist)),
            Action::ShowArtists => {
                let kinds = song_menu::named_artists(&song)
                    .into_iter()
                    .map(|artist| {
                        Task::perform(
                            self.services.clone().artist_kind(artist.name.clone()),
                            |_| Message::Noop,
                        )
                    })
                    .collect::<Vec<_>>();
                menu.open(song_menu::Page::Artists, self.press);
                self.menu = Some(menu);
                Task::batch(kinds)
            }
            Action::ShowDetails => {
                menu.page = song_menu::Page::Details(None);
                self.menu = Some(menu);
                let id = song.video_id.clone();
                Task::perform(
                    self.services
                        .clone()
                        .song_details(id.clone(), song.duration),
                    move |details| Message::MenuDetails(id.clone(), Box::new(details)),
                )
            }
            Action::Pin(pinned) => self.pin(song, pinned),
            Action::RemoveFromQueue(index) => {
                self.player.queue.remove(index);
                Task::none()
            }
            Action::StopAndClear => self.stop_and_clear(),
            Action::Open(page) => {
                menu.open(page, self.press);
                self.menu = Some(menu);
                Task::none()
            }
            Action::Video => self.update_videos(videos::Msg::Toggle),
            Action::Select => {
                if let Some(row) = menu.row {
                    self.collections.select(row.index);
                }
                Task::none()
            }
            Action::RemoveFromPlaylist => {
                let Some(row) = menu.row else {
                    return Task::none();
                };
                self.collections.select(row.index);
                self.remove_picked()
            }
            Action::SleepMinutes(minutes) => {
                menu.page = song_menu::Page::Sleep(sleep_timer::digits(&minutes));
                self.menu = Some(menu);
                Task::none()
            }
            Action::Sleep(Some(minutes)) => {
                let minutes = minutes.clamp(1, sleep_timer::LONGEST);
                self.sleep.start(minutes, Instant::now());
                self.defaults.sleep_minutes = minutes;
                let summary = self.sleep.summary(Instant::now()).unwrap_or_default();
                Task::batch([
                    self.notify(&format!("Sleep timer: {summary}")),
                    self.save_defaults(),
                ])
            }
            Action::Sleep(None) => {
                self.sleep.cancel();
                self.notify("Sleep timer off")
            }
            Action::SleepAtSongEnd => {
                self.sleep.stop_at_song_end();
                self.notify("Pausing at the end of this song")
            }
        }
    }

    /// Swift `LikeStore.toggle`: the heart changes at once and comes back if the account says no.
    fn like(&mut self, song: SongItem, liked: bool) -> Task<Message> {
        if liked {
            self.liked.insert(song.video_id.clone());
        } else {
            self.liked.remove(&song.video_id);
        }
        let song = Box::new(song);
        Task::perform(
            self.services.clone().set_liked((*song).clone(), liked),
            move |result| Message::Liked(song, liked, result),
        )
    }

    /// For the hearts on song cards. A guest has no account to like with.
    fn likes(&self) -> ui::Likes<'_> {
        matches!(self.session, Session::SignedIn(_)).then_some(&self.liked)
    }

    fn load_likes(&self) -> Task<Message> {
        Task::perform(self.services.clone().liked_ids(), Message::Likes)
    }

    pub(crate) fn reload_library(&self) -> Task<Message> {
        Task::perform(self.services.clone().load_library(), Message::LibraryLoaded)
    }

    /// Covers that weren't found are tried again: the connection is back, or
    /// more of them are saved now.
    fn retry_covers(&mut self) -> Task<Message> {
        let urls = std::mem::take(&mut self.missing_covers);
        self.fetch_covers(urls)
    }

    /// Swift `TropApp` and `HomeScreenView`, when `Connectivity` changes.
    fn connection_changed(&mut self) -> Task<Message> {
        let covers = self.retry_covers();
        let is_offline = Connectivity::is_offline();
        let synced = if is_offline {
            Task::none()
        } else {
            let connected = self.update(Message::Devices(devices::Msg::Returned));
            Task::batch([connected, self.update_sync(sync::Msg::Timer)])
        };
        self.offline_title
            .go(f32::from(u8::from(is_offline)), offline::TITLE_TIME);
        // Home is a different page now, and its game starts over.
        self.crate_dig = crate_dig::Game::default();
        let top = if *self.route() == Route::Home {
            scroll_page_to(0.0)
        } else {
            Task::none()
        };
        if is_offline {
            let drawn = async { tokio::task::spawn_blocking(crate_dig::Record::drawn).await };
            let drawn = Task::perform(drawn, |records| {
                Message::CrateDig(crate_dig::Msg::Drawn(records.unwrap_or_default()))
            });
            let home = if *self.route() == Route::Explore {
                self.update(Message::Tab(Route::Home))
            } else {
                Task::none()
            };
            // A guest's downloads are among its shortcuts too.
            let library = self.reload_library();
            let saved = self.fetch_saved_covers();
            return Task::batch([covers, top, home, library, saved, drawn]);
        }
        let has_page = matches!(&self.home.feed, Load::Loaded(feed) if feed.has_page);
        let home = if has_page {
            Task::none()
        } else {
            if matches!(self.home.feed, Load::Failed(_)) {
                self.home.feed = Load::Loading;
            }
            load_home(&self.services)
        };
        let saved = downloads::fill_covers(&self.services);
        Task::batch([covers, top, home, saved, synced])
    }

    /// Swift `PlaybackQueue.startRadio`: plays `song` unless it is playing,
    /// then fills the queue with its radio.
    fn start_radio(&mut self, song: SongItem, options: RadioOptions) -> Task<Message> {
        let video_id = song.video_id.clone();
        let play = if self
            .player
            .song()
            .is_some_and(|current| current.video_id == video_id)
        {
            Task::none()
        } else {
            self.player.queue.set(std::slice::from_ref(&song), 0);
            self.start()
        };
        self.looks.bloom_start(Instant::now());
        let radio = Task::perform(
            self.services.clone().radio(video_id.clone(), options),
            move |result| Message::Radio(video_id, result),
        );
        Task::batch([play, radio, self.notify("Starting radio…")])
    }

    fn radio_loaded(
        &mut self,
        video_id: String,
        result: Result<(Vec<SongItem>, usize), String>,
    ) -> Task<Message> {
        let is_current = |song: &SongItem| song.video_id == video_id;
        if !self.player.song().is_some_and(is_current) {
            return Task::none();
        }
        let Ok((songs, _)) = result.inspect_err(|error| log::warn!("Radio failed: {error}")) else {
            self.looks.bloom_loaded(Instant::now(), &[], 0);
            return self.notify("The radio did not load.");
        };
        let added = self.follow_with_radio(&video_id, songs);
        self.looks.bloom_loaded(Instant::now(), &added, added.len());
        self.notify(&format!("Radio: {} songs up next", added.len()))
    }

    /// Puts a radio around the song it's built from, if that one still plays.
    /// Returns the songs after it.
    fn follow_with_radio(&mut self, video_id: &str, mut songs: Vec<SongItem>) -> Vec<SongItem> {
        let current = self.player.song().filter(|song| song.video_id == video_id);
        let Some(current) = current.cloned() else {
            return Vec::new();
        };
        let index = match songs.iter().position(|song| song.video_id == video_id) {
            Some(found) => {
                // Swift `preservingArtists`.
                if current.artists.len() > songs[found].artists.len() {
                    songs[found].artists = current.artists;
                }
                found
            }
            None => {
                songs.insert(0, current);
                0
            }
        };
        self.player.queue.replace_with_radio(&songs, index);
        songs.split_off(index + 1)
    }

    /// Accounts can't change while one is opening, or while songs download or
    /// are added: they would land in the wrong profile.
    fn changing_account(&self) -> bool {
        self.switching || self.downloads.is_adding || self.services.downloads.is_downloading()
    }

    /// Shows `message` above the dock for a few seconds.
    fn notify(&mut self, message: &str) -> Task<Message> {
        let id = self.notice.as_ref().map_or(0, |(id, _)| id + 1);
        self.notice = Some((id, message.to_owned()));
        Task::future(tokio::time::sleep(Duration::from_secs(3)))
            .map(move |_| Message::ClearNotice(id))
    }

    /// Time left before the sleep timer pauses: its countdown, or the rest of
    /// the song when it stops at the song's end (Swift `secondsUntilEnd`).
    fn sleep_left(&self, now: Instant) -> Option<Duration> {
        self.sleep.left(now).or_else(|| {
            (self.sleep.stops_at_song_end && self.player.duration > 0.0).then(|| {
                self.song_end.map_or_else(
                    || {
                        Duration::from_secs_f64(
                            (self.player.duration - self.player.position).max(0.0),
                        )
                    },
                    |end| end.saturating_duration_since(now),
                )
            })
        })
    }

    /// Swift `SleepTimer.fire`: pause, and say good night.
    fn fall_asleep(&mut self) -> Task<Message> {
        let finished = self.finish_transition();
        if let Some(player) = &self.services.player {
            player.set_paused(true);
        }
        self.read_player();
        let message = self.sleep.finish_message();
        self.looks.slept(Instant::now(), message);
        finished
    }

    /// Jumps over a non-music part the song just reached (Swift `SponsorBlock`).
    fn skip_non_music(&mut self) {
        // Before the file has loaded (no duration yet) mpv refuses the seek,
        // and the segment would count as skipped.
        if !self.defaults.skip_non_music
            || self.player.state != PlayState::Playing
            || self.player.duration <= 0.0
            || self.player.seeking.is_some()
        {
            return;
        }
        let Some(player) = &self.services.player else {
            return;
        };
        if player.is_crossfading() {
            return;
        }
        if let Some(end) = self.sponsor.skip_to(self.player.position) {
            log::info!("Skipping a non-music part to {end:.1} s");
            player.seek(end);
        }
    }

    /// Remembers where a playing episode or long video is (Swift
    /// `EpisodePlaybackStore.savePosition`).
    fn save_episode(&mut self) -> Task<Message> {
        let Some(song) = self.player.song() else {
            return Task::none();
        };
        let long = self.player.duration >= 600.0 || is_episode(song);
        if self.player.state != PlayState::Playing
            || !long
            || self.settings.prefs.is_incognito
            || !self.episodes.save_position(
                &song.video_id,
                self.player.position,
                self.player.duration,
                episode_playback_store::now_seconds(),
            )
        {
            return Task::none();
        }
        self.write_episodes()
    }

    /// The song played to its end: next time it starts from the top.
    fn mark_played(&mut self) -> Task<Message> {
        match self.player.song() {
            Some(song) if self.episodes.clear(&song.video_id.clone()) => self.write_episodes(),
            _ => Task::none(),
        }
    }

    fn write_episodes(&mut self) -> Task<Message> {
        let Some(path) = EpisodePlaybackStore::default_path() else {
            return Task::none();
        };
        let bytes = self.episodes.encoded();
        let save = settings::save_in_order(move || write_whole(&path, &bytes));
        Task::future(async move {
            if let Some(Err(error)) = save.await {
                log::warn!("Could not save the episode positions: {error}");
            }
        })
        .discard()
    }

    /// A show's speed other than 1× earns the Time Bender badge for good.
    fn note_time_bent(&mut self) -> Task<Message> {
        let bent = |rate: &f64| (rate - 1.0).abs() > 0.001;
        if self.settings.prefs.time_bender || !self.speed.show_rates.values().any(bent) {
            return Task::none();
        }
        let prefs = trop::settings::settings_store::SettingsStore {
            time_bender: true,
            ..self.settings.prefs.clone()
        };
        self.settings.change(prefs, &self.services)
    }

    /// Shares the plays of the account that's signed in, when they're the
    /// ones this run uses.
    fn sync_plays(&mut self) -> Task<Message> {
        let Session::SignedIn(info) = &self.session else {
            return Task::none();
        };
        if !self.profiles.is_open() {
            return Task::none();
        }
        let email = info
            .as_ref()
            .and_then(|info| info.as_ref().ok()?.email.as_deref());
        match play_sync::account_id(&self.services.client.current_auth(), email) {
            Some(id) => self.sync.sync_plays(id, &self.services.db),
            None => Task::none(),
        }
    }

    /// Plays from another device were added or deleted.
    fn plays_changed(&mut self) -> Task<Message> {
        let mut tasks = vec![
            self.feeds.read_local(&self.services),
            self.reload_page(Route::TopSongs),
        ];
        if *self.route() == Route::Profile {
            let cx = self.profile_cx();
            tasks.push(self.profile.enter(&cx));
        }
        Task::batch(tasks)
    }

    fn save_defaults(&mut self) -> Task<Message> {
        self.defaults.repeat = self.player.queue.is_repeat_on;
        self.defaults.podcast_speeds = self.speed.show_rates.clone();
        if let Some(player) = &self.services.player {
            self.defaults.volume = player.volume();
        }
        let defaults = self.defaults.clone();
        Task::future(settings::save_in_order(move || {
            let Some(path) = PlayerDefaults::default_path() else {
                return;
            };
            if let Err(error) = defaults.save(&path) {
                log::warn!("Could not save the player settings: {error}");
            }
        }))
        .discard()
    }

    /// What sync applies goes the same way as a change in Settings.
    fn update_sync(&mut self, message: sync::Msg) -> Task<Message> {
        let is_saved = matches!(message, sync::Msg::CodeSaved(_, Ok(())));
        let syncs_plays = message.syncs_plays();
        let plays_changed = matches!(message, sync::Msg::PlaysSynced(_, true, _));
        let skip_non_music = self.defaults.skip_non_music;
        let mut synced = self.sync.settings(&self.settings.prefs, skip_non_music);
        let task = self.sync.update(message, &mut synced);
        let SyncedSettings {
            prefs,
            transitions,
            skip_non_music,
        } = synced;
        let mut tasks = Vec::new();
        if prefs != self.settings.prefs {
            tasks.push(self.settings.change(prefs, &self.services));
        }
        if transitions != self.sync.transitions {
            tasks.push(self.handle(Message::Transitions(transitions)));
        }
        if skip_non_music != self.defaults.skip_non_music {
            tasks.push(self.handle(Message::SkipNonMusic(skip_non_music)));
        }
        // After the settings' own saves (`save_in_order`).
        tasks.push(self.sync.save());
        tasks.push(task);
        if is_saved {
            tasks.push(self.welcome_code());
        }
        if plays_changed {
            tasks.push(self.plays_changed());
        }
        if syncs_plays || self.sync.plays_again() {
            tasks.push(self.sync_plays());
        }
        Task::batch(tasks)
    }

    fn next(&mut self) -> Task<Message> {
        let Some(index) = self.player.next_index() else {
            return Task::none();
        };
        self.player.queue.move_to(index);
        self.start()
    }

    /// Moves past a song that couldn't play, if another one can follow it.
    fn skip_failed(&mut self, is_network: bool) -> Task<Message> {
        if self.devices.is_arriving() {
            return Task::none();
        }
        // Nor does one start after a song that was paused as it loaded.
        if self.player.starts_paused {
            return Task::none();
        }
        let next =
            self.player
                .after_failure(is_network, downloads::is_playable, downloads::is_saved);
        let Some(index) = next else {
            return Task::none();
        };
        self.player.queue.move_to(index);
        let start = self.start();
        self.player.skips_on_failure = true;
        start
    }

    /// The current song's stream failed at `position`: drop its cached link
    /// and load a fresh one from there. A second failure within 30 s
    /// moves on to the next song instead, like Swift.
    fn recover(&mut self, position: f64) -> Task<Message> {
        let Some(song) = self.player.song() else {
            return Task::none();
        };
        let video_id = song.video_id.clone();
        let now = Instant::now();
        let recent = self.player.failures.get(&video_id);
        if recent.is_some_and(|at| now.duration_since(*at) < Duration::from_secs(30)) {
            self.player.error = Some("This song keeps failing to play.".to_owned());
            return self.skip_failed(false);
        }
        log::info!("Playback failed for {video_id}; retrying with a fresh stream");
        self.player.failures.insert(video_id.clone(), now);
        self.player.skips_on_failure = true;
        // One that never played still starts where it had to.
        if position > 0.0 {
            self.player.resume_at = Some(position);
        }
        StreamCache::shared().remove(&video_id);
        self.player.request += 1;
        let request = self.player.request;
        self.player.starting = true;
        Task::perform(self.services.clone().resolve(video_id), move |result| {
            Message::Resolved(request, result)
        })
    }

    /// Resolves the stream of the queue's current song; `Resolved` plays it.
    fn start(&mut self) -> Task<Message> {
        let Some(song) = self.player.song() else {
            return Task::none();
        };
        let video_id = song.video_id.clone();
        // An episode picks up where it stopped (Swift `playEpisode`).
        self.player.resume_at = self
            .episodes
            .position(&video_id)
            .and_then(|saved| saved.resume_at());
        if let Some(transitions) = &mut self.transitions {
            transitions.reset("a song was loaded");
        }
        self.player.request += 1;
        let request = self.player.request;
        self.player.starting = true;
        self.player.skips_on_failure = false;
        self.player.starts_paused = false;
        self.player.keeps_time = false;
        Task::batch([
            Task::perform(self.services.clone().resolve(video_id), move |result| {
                Message::Resolved(request, result)
            }),
            self.song_changed(),
        ])
    }

    /// Swift `stopAndClear`: stops the song and empties the queue.
    fn stop_and_clear(&mut self) -> Task<Message> {
        if let Some(transitions) = &mut self.transitions {
            transitions.reset("stopped");
        }
        let episode = self.save_episode();
        if let Some(player) = &self.services.player {
            player.stop();
        }
        let now = Instant::now();
        let elapsed = self.plays.elapsed(now);
        let finished = self.plays.stop_tracking(now);
        let reported = self.report_plays(&finished, elapsed, true);
        let saved = self
            .save_plays(finished)
            .chain(Task::done(Message::Sync(sync::Msg::SongEnded)));
        let is_repeat_on = self.player.queue.is_repeat_on;
        self.player = Player {
            // A stream still on its way is dropped.
            request: self.player.request + 1,
            ..Player::default()
        };
        self.player.queue.is_repeat_on = is_repeat_on;
        self.lyrics = None;
        self.sleep.cancel();
        self.read_player();
        // `Tick` stops without a song, so Discord hears of it here.
        integrations::tick(&self.player, self.settings.prefs.is_incognito);
        let full = self.close_now_playing();
        let panel = if self.panels.open == Some(Panel::Song) {
            self.show_panel(None)
        } else {
            Task::none()
        };
        Task::batch([episode, reported, saved, full, panel])
    }

    /// The queue's current song changed, loaded or crossfaded into: count
    /// its plays, fetch its cover, colours and lyrics.
    fn song_changed(&mut self) -> Task<Message> {
        let Some(song) = self.player.song() else {
            return Task::none();
        };
        let video_id = song.video_id.clone();
        let cover = song.thumbnail_url.clone();
        let now = Instant::now();
        let elapsed = self.plays.elapsed(now);
        let finished = self.plays.stop_tracking(now);
        self.plays.start_tracking(&video_id);
        let reported = self.report_plays(&finished, elapsed, true);
        let saved = self
            .save_plays(finished)
            .chain(Task::done(Message::Sync(sync::Msg::SongEnded)));
        let saved = Task::batch([saved, reported]);
        self.player.tracked = self.player.song().cloned();
        self.watch_heard();
        self.player.error = None;
        self.player.position = 0.0;
        self.player.duration = 0.0;
        self.player.seeking = None;
        let artwork = self.fetch_artwork(cover.clone());
        let segments = if self.defaults.skip_non_music && self.sponsor.track(&video_id) {
            let id = video_id.clone();
            Task::perform(
                self.services.clone().sponsor_segments(video_id.clone()),
                move |segments| Message::Segments(id.clone(), segments),
            )
        } else {
            Task::none()
        };
        Task::batch([
            self.fetch_covers(cover),
            artwork,
            saved,
            self.fetch_lyrics(),
            segments,
            if self.now_playing || self.panels.open == Some(Panel::Song) {
                self.follow_comments()
            } else {
                Task::none()
            },
        ])
    }

    /// Loads the song's cover, unless it's there already.
    fn fetch_artwork(&mut self, cover: Option<String>) -> Task<Message> {
        let id = self.player.song().map(|song| song.video_id.clone());
        match (id, cover) {
            (Some(id), Some(url)) if self.artwork.as_ref().is_none_or(|(old, _)| *old != id) => {
                Task::perform(self.services.clone().artwork(url), move |artwork| {
                    Message::Artwork(id.clone(), artwork)
                })
            }
            _ => {
                let artwork = self.current_artwork().cloned();
                self.colors.go(artwork.as_ref());
                Task::none()
            }
        }
    }

    /// Drives crossfades and AutoMix; when the decks swapped, the queue moves
    /// on to the song now playing.
    fn tick_transitions(&mut self) -> Task<Message> {
        // A Listen Together guest plays what the room plays: no mixes of its own.
        let mixing = self
            .transitions
            .as_ref()
            .is_some_and(|t| t.mixing_into().is_some());
        if self.together.blocks_transitions(mixing) || self.devices.is_arriving() {
            return Task::none();
        }
        let Some(transitions) = &mut self.transitions else {
            return Task::none();
        };
        let player = &self.player;
        let np = NowPlayingState {
            video_id: player.song().map(|song| song.video_id.as_str()),
            next_video_id: player
                .next_index()
                .map(|index| player.queue.songs[index].video_id.as_str()),
            is_playing: player.state == PlayState::Playing,
            current_time: player.position,
            duration: player.duration,
            is_repeat_on: player.queue.is_repeat_on,
            stops_at_song_end: self.sleep.stops_at_song_end,
        };
        let task = transitions.tick(&np, &self.services);
        Task::batch([task, self.advance_if_promoted()])
    }

    /// Ends a running crossfade at once (pause or seek).
    fn finish_transition(&mut self) -> Task<Message> {
        let Some(transitions) = &mut self.transitions else {
            return Task::none();
        };
        let task = transitions.finish_now();
        Task::batch([task, self.advance_if_promoted()])
    }

    fn advance_if_promoted(&mut self) -> Task<Message> {
        let Some(promoted) = self
            .transitions
            .as_ref()
            .and_then(Transitions::take_promoted)
        else {
            return Task::none();
        };
        // Songs may have been added in front of it just before the decks swapped.
        let is_promoted = |song: &SongItem| song.video_id == promoted;
        let Some(index) = self.player.queue.next_index(is_promoted) else {
            return Task::none();
        };
        self.player.queue.move_to(index);
        self.player.starting = false;
        let changed = self.song_changed();
        self.read_player();
        changed
    }

    /// Fetches the current song's lyrics, so they are there when Now Playing shows them.
    fn fetch_lyrics(&mut self) -> Task<Message> {
        let Some(song) = self.player.song().cloned() else {
            return Task::none();
        };
        let video_id = song.video_id.clone();
        self.lyrics = Some((video_id.clone(), Load::Loading));
        let song = self.lyrics_song(song);
        Task::perform(self.services.clone().lyrics(song), move |result| {
            Message::LyricsLoaded(video_id.clone(), result)
        })
    }

    /// Starts downloading the covers not cached or already requested.
    fn fetch_covers(&mut self, urls: impl IntoIterator<Item = String>) -> Task<Message> {
        let mut tasks = Vec::new();
        for url in urls {
            if self.covers.contains_key(&url) || !self.loading_covers.insert(url.clone()) {
                continue;
            }
            let cover = self
                .services
                .clone()
                .cover(url.clone(), (ui::TILE * 2.0) as i64);
            tasks.push(Task::perform(cover, move |handle| {
                Message::Cover(url.clone(), handle)
            }));
        }
        Task::batch(tasks)
    }

    /// The signed-in account's name and picture.
    fn account_info(&self) -> Option<(&str, Option<&str>)> {
        match &self.session {
            Session::SignedIn(Some(Ok(info))) => {
                Some((info.name.as_str(), info.thumbnail_url.as_deref()))
            }
            _ => None,
        }
    }

    fn update_together(&mut self, message: together::Msg) -> Task<Message> {
        let mut prefs = self.settings.prefs.clone();
        match message {
            together::Msg::Name(name) => prefs.listen_together_username = name,
            together::Msg::Server(url) => prefs.listen_together_server_url = url,
            together::Msg::UseDefaultServer => {
                prefs.listen_together_server_url =
                    trop::listen_together::DEFAULT_SERVER_URL.to_owned();
            }
            message => {
                let player = &self.player;
                let queue = &player.queue;
                let cx = together::Cx {
                    services: self.services.clone(),
                    server_url: prefs.listen_together_server_url,
                    username: prefs.listen_together_username,
                    account: self.account_info().map(|(name, _)| name.to_owned()),
                    np: together::Playback {
                        song: player.song().cloned(),
                        playing: player.state == PlayState::Playing,
                        position: player.position,
                        duration: player.duration,
                        loading: player.starting || player.duration <= 0.0,
                        upcoming: queue
                            .songs
                            .iter()
                            .skip(queue.index + 1)
                            .take(100)
                            .cloned()
                            .collect(),
                        mixing_into: self.transitions.as_ref().and_then(Transitions::mixing_into),
                    },
                };
                let (task, effects) = self.together.update(message, &cx);
                let applied: Vec<_> = effects
                    .into_iter()
                    .map(|effect| self.apply(effect))
                    .collect();
                return Task::batch(applied).chain(task);
            }
        }
        self.settings
            .update(settings::Message::Change(prefs), &self.services)
    }

    /// Does what the Listen Together room asks of the player.
    fn apply(&mut self, effect: together::Effect) -> Task<Message> {
        match effect {
            together::Effect::Load(songs) => {
                self.player.queue.set(&songs, 0);
                self.start()
            }
            together::Effect::SetQueue(songs) => {
                self.player.queue.set(&songs, 0);
                Task::none()
            }
            together::Effect::Seek(position) => {
                if let Some(player) = &self.services.player {
                    player.seek(position);
                }
                self.player.position = position;
                Task::none()
            }
            together::Effect::Paused(paused) => {
                if let Some(player) = &self.services.player {
                    player.set_paused(paused);
                }
                self.read_player();
                Task::none()
            }
            together::Effect::EnqueueNext(song) => {
                self.player.queue.enqueue_next(*song);
                Task::none()
            }
        }
    }

    fn read_player(&mut self) {
        if let Some(player) = &self.services.player {
            self.player.state = player.play_state();
            self.player.position = player.current_time();
            self.player.duration = player.duration();
        }
        let volume = self.services.player.as_ref().map_or(1.0, |it| it.volume());
        media_controls::publish(&self.player, volume, &self.services.downloads.covers);
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subscriptions = vec![
            window::resize_events().map(|(_, size)| Message::Resized(size)),
            iced::system::theme_changes().map(Message::SystemTheme),
            keyboard::listen().filter_map(shortcut),
            window::events().filter_map(|(_, event)| {
                matches!(event, window::Event::Focused).then_some(Message::Focused)
            }),
            media_controls::events(),
            Subscription::run(connection_changes),
            window::close_requests().map(Message::CloseWindow),
            links::subscription(),
        ];
        if self.player.song().is_some() {
            // Lyric lines change on the beat; crossfades plan and start on a 0.25 s tick (Swift).
            // Karaoke fills words within a word's length: redraw more often.
            let every = match (self.showing_lyrics(), self.lyrics_extras.karaoke) {
                (true, true) => 50,
                (true, false) => 150,
                _ => 250,
            };
            subscriptions
                .push(iced::time::every(Duration::from_millis(every)).map(|_| Message::Tick));
        }
        if self.queue_drag.is_some() {
            // The drop lands wherever the button comes up, even outside the panel.
            subscriptions.push(iced::event::listen_with(|event, _, _| match event {
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )) => Some(Message::QueueDrop),
                _ => None,
            }));
        }
        if self.playlist_edit.dragging() {
            subscriptions.push(iced::event::listen_with(|event, _, _| match event {
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )) => Some(Message::PlaylistEdit(playlist_edit::Msg::Drop)),
                _ => None,
            }));
        }
        if self.board.holding() {
            // Wherever the pointer goes and the button comes up.
            subscriptions.push(iced::event::listen_with(|event, _, _| {
                let msg = match event {
                    iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                        board::Msg::Moved(position)
                    }
                    iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                        iced::mouse::Button::Left,
                    )) => board::Msg::Released,
                    _ => return None,
                };
                Some(Message::Board(msg))
            }));
        }
        if self.board.editing() && !self.now_playing && !self.popup_open() {
            subscriptions.push(keyboard::listen().filter_map(board_key));
        }
        if self.panels.open == Some(Panel::Search) {
            // The search field takes Escape for itself: that closes Search too.
            subscriptions.push(iced::event::listen_with(|event, status, _| {
                match (event, status) {
                    (
                        iced::Event::Keyboard(keyboard::Event::KeyPressed {
                            key: keyboard::Key::Named(keyboard::key::Named::Escape),
                            repeat: false,
                            ..
                        }),
                        iced::event::Status::Captured,
                    ) => Some(Message::Dismiss),
                    _ => None,
                }
            }));
        }
        if self.downloads.running() {
            subscriptions.push(
                iced::time::every(Duration::from_millis(100))
                    .map(|_| Message::Download(downloads::Msg::Tick)),
            );
        }
        subscriptions.push(self.lyrics_extras.subscription(self.showing_lyrics()));
        subscriptions.push(self.profile.subscription());
        subscriptions.push(self.skip.subscription());
        // Frames while anything here moves.
        if theme::page_scrollbar() > 0.0
            || self.home.moving()
            || self.downloads.dropping()
            || self.shelves.moving()
            || self.releases_moving()
            || self.panels.moving()
            || self.popovers.moving()
            || self.menu.as_ref().is_some_and(song_menu::Menu::moving)
            || self.view.moving()
            || self.tabs.moving()
            || self.platter_moving()
            || self.heard_moving()
            || self.feeds.ringing()
            || self.profile.moving()
            || self.board.moving()
            || self.crate_dig.moving()
            || self.offline_title.moving()
            || self.colors.moving()
            || self.wash.moving()
            // The pup is never still.
            || self.welcome.is_some()
            || self.speed_dial.is_some_and(|dial| dial.moving())
        {
            subscriptions.push(window::frames().map(Message::LooksFrame));
        }
        subscriptions.push(self.looks.subscription(self.sleep_left(Instant::now())));
        if let Some(studio) = &self.studio {
            subscriptions.push(studio.subscription());
        }
        subscriptions.push(self.together.subscription());
        subscriptions.push(self.sync.subscription());
        subscriptions.push(self.devices_subscription());
        subscriptions.push(self.home_subscription());
        subscriptions.push(self.crate_dig_subscription());
        Subscription::batch(subscriptions)
    }

    fn profile_cx(&self) -> profile::Cx {
        profile::Cx {
            services: self.services.clone(),
            signed_in: matches!(self.session, Session::SignedIn(_)),
            time_bent: self.settings.prefs.time_bender,
        }
    }

    /// Something that covers the page and takes its clicks is open.
    fn popup_open(&self) -> bool {
        self.studio.is_some()
            || self.profile.is_open()
            || self.playlist_edit.crop.is_some()
            || self.popovers.open.is_some()
            || self.menu.is_some()
            || self.lyrics_extras.overlay().is_some()
            || collections::overlay(&self.collections, self.window).is_some()
    }

    fn showing_lyrics(&self) -> bool {
        let in_player = self.view.card == player::Card::Lyrics
            && (self.now_playing || self.panels.open == Some(Panel::Song) && self.view.top_open());
        let on_board =
            self.panels.open == Some(Panel::Board) && self.board.shows(board::Tile::Lyrics);
        self.player.song().is_some() && (in_player || on_board)
    }

    /// The artwork of the playing song, once it has loaded.
    pub(crate) fn current_artwork(&self) -> Option<&Artwork> {
        let song = self.player.song()?;
        self.artwork
            .as_ref()
            .filter(|(id, _)| *id == song.video_id)
            .map(|(_, artwork)| artwork)
    }

    /// The full-screen cover, while it's open over the player.
    fn cover_layer(&self) -> Option<Element<'_, Message>> {
        let (Some(cover), Some(song), true) =
            (&self.looks.cover, self.player.song(), self.player_covers())
        else {
            return None;
        };
        let now = glide::frame();
        Some(looks::fullscreen_cover(
            cover,
            now,
            looks::CoverScene {
                artwork: self.current_artwork(),
                song,
                background: self.player_paint(0.0, cover.backdrop(now)),
                covers: &self.covers,
                playing: self.player.state == PlayState::Playing,
                window: self.window,
                from: self.window_face().cover,
                video: self.video(1.0),
            },
        ))
    }

    fn view(&self) -> Element<'_, Message> {
        // How much of the window the player fills. It covers the page once
        // it's all of it.
        let grown = if self.player.song().is_some() {
            self.view.grown()
        } else {
            0.0
        };
        let covered = self.player_covers();
        // Bottom to top: the page, its bar, the panels, the player, the
        // dock, the window's buttons.
        let mut layers = stack![Space::new().width(Length::Fill).height(Length::Fill)];
        if !covered {
            layers = layers.push(fade::under(self.wash_look()));
            layers = layers.push(self.page_or_slide());
            // The page scrolls up under the bar: gone by the title's
            // middle, back in just past the filters.
            let scrolled = self.stack.last().is_some_and(|entry| entry.offset > 0.0);
            layers = layers.push(frame::kept(scrolled.then(|| {
                fade::layer(
                    title_bar::HEIGHT + FADE_PAST,
                    title_bar::HEIGHT / 2.0,
                    self.wash_look(),
                )
            })));
            layers = layers.push(self.top_bar());
        }
        let dock = self.dock();
        // One layer each, empty when unused: a layer coming or going below
        // the dock would move it in the stack, and iced would forget the
        // search field's focus.
        let panels = (!self.player_alone()).then(|| self.panel_layers());
        layers = layers.push(
            iced::widget::Stack::with_children(panels.unwrap_or_default())
                .width(Length::Fill)
                .height(Length::Fill),
        );
        layers = layers.push(frame::kept(self.unfolded()));
        let below = self.window.height - dock.bar.y;
        if !covered {
            layers = layers.push(self.dock_view(grown * below));
        }
        if let Some((_, notice)) = &self.notice {
            layers = layers.push(notice_view(notice, below + NOTICE_GAP));
        }
        layers = layers.push(self.welcome_layer());
        // Over the player the bar is dark, as the player is.
        layers = layers.push(if grown > 0.5 {
            theme::dark(|| self.window_bar())
        } else {
            self.window_bar()
        });
        if covered
            && let Some(sky) = self.looks.overlay(
                Instant::now(),
                &looks::Scene {
                    window: self.window,
                    cover: self.window_face().cover,
                    covers: &self.covers,
                    sleep_left: self.sleep_left(Instant::now()),
                },
            )
        {
            layers = layers.push(sky);
        }
        if let Some(cover) = self.cover_layer() {
            layers = layers.push(cover);
        }
        if let Some(menu) = &self.menu {
            let playing = self
                .player
                .song()
                .is_some_and(|song| song.video_id == menu.song.video_id);
            let context = song_menu::Context {
                liked: self.liked.contains(&menu.song.video_id),
                downloaded: self.downloads.saved.contains(&menu.song.video_id),
                downloading: self.downloads.downloading(&menu.song.video_id),
                account: matches!(self.session, Session::SignedIn(_)),
                playing,
                covers: &self.covers,
                video: self.video_choice(),
                sleep: &self.sleep,
                sleep_minutes: self.defaults.sleep_minutes,
                together: &self.together,
                prefs: &self.settings.prefs,
                profile: self.account_info(),
                lyrics: matches!(&self.lyrics, Some((id, Load::Loaded(_))) if *id == menu.song.video_id),
                pinned: self
                    .home
                    .pins
                    .iter()
                    .any(|song| song.video_id == menu.song.video_id),
                window: self.window,
            };
            layers = layers.push(song_menu::view(menu, context));
        }
        if let Some(card) = collections::overlay(&self.collections, self.window) {
            layers = layers.push(card);
        }
        if let Some(composer) = self
            .lyrics_extras
            .overlay()
            .filter(|_| self.studio.is_none())
        {
            layers = layers.push(composer);
        }
        layers = layers.extend(self.popover_layers());
        if let Some(crop) = &self.playlist_edit.crop {
            layers = layers.push(crop.view());
        }
        if let Some(profile) = self.profile.overlay(&self.covers, self.window) {
            layers = layers.push(profile);
        }
        if let Some(studio) = &self.studio {
            layers = layers.push(opaque(
                container(opaque(studio.view()))
                    .center(Length::Fill)
                    .style(|_| container::Style {
                        background: Some(Background::Color(Color {
                            a: 0.6,
                            ..Color::BLACK
                        })),
                        ..container::Style::default()
                    }),
            ));
        }
        if !self.maximized {
            layers = layers.push(title_bar::resize_edges().map(Message::TitleBar));
            if cfg!(target_os = "linux") && backdrop::transparent() {
                layers = layers.push(corners::layer());
            }
        }
        kinetic::kinetic(song_menu::root(layers))
    }

    /// The title of the page Back returns to. Detail pages have none.
    fn back_label(&self) -> Option<&'static str> {
        // A genre's chip in the top bar goes back to Explore.
        if matches!(self.route(), Route::Mood(_)) {
            return None;
        }
        let below = self.stack.iter().rev().nth(1)?;
        Some(below.route.title().unwrap_or("Back"))
    }

    /// What the full player shrinks back to.
    fn player_back_label(&self) -> &'static str {
        match self.panels.open {
            Some(Panel::Song) => "Now Playing",
            Some(Panel::Board) => "Board",
            Some(Panel::Search) => "Search",
            Some(Panel::Recent) => "Recently Played",
            None => self.route().title().unwrap_or("Back"),
        }
    }

    fn explore_page(&self) -> Element<'_, Message> {
        let playing = self.player.song().map(|song| song.video_id.as_str());
        match &self.explore {
            Some(Load::Loaded(sections)) => pages::explore(
                &self.covers,
                sections,
                playing,
                self.likes(),
                self.explore_family.as_deref(),
                None,
                self.settings.prefs.hide_videos,
                self.new_releases()
                    .map(|section| (section.id, releases::section(self, section))),
            ),
            Some(Load::Failed(error)) => ui::status(Some(error), Message::Retry),
            _ => ui::status(None, Message::Retry),
        }
    }

    /// The page on screen; the tabs' pages side by side while the platter
    /// slides from one to another, each moved by its distance from it.
    fn page_or_slide(&self) -> Element<'_, Message> {
        let sliding = self.pages_slide && self.tabs.moving() && self.stack.len() == 1;
        let Some(at) = self.tab_at().filter(|_| sliding || dev_slide().is_some()) else {
            return self.page();
        };
        let window = iced::Rectangle::new(Point::ORIGIN, self.window);
        let mut pages = stack![Space::new().width(Length::Fill).height(Length::Fill)];
        for (index, (route, ..)) in dock::TABS.iter().enumerate() {
            let away = index as f32 - at;
            if away.abs() >= 1.0 {
                continue;
            }
            let page = match route {
                Route::Library => self.library_page(),
                Route::Explore => self.explore_page(),
                _ => home::view(self),
            };
            let place = iced::Rectangle {
                x: away * self.window.width,
                ..window
            };
            pages = pages.push(frame::frame(window, place, page));
        }
        pages.into()
    }

    fn page(&self) -> Element<'_, Message> {
        let covers = &self.covers;
        let playing = self.player.song().map(|song| song.video_id.as_str());
        let account = matches!(self.session, Session::SignedIn(_));
        let cx = |saved| collections::Ctx {
            state: &self.collections,
            saved,
            account,
            likes: self.likes(),
        };
        match self.route() {
            Route::Home => home::view(self),
            Route::Library => self.library_page(),
            Route::SettingsTab(_) => self.settings.view(self),
            Route::Equalizer => equalizer::view(&self.defaults),
            Route::History => self.history_page(),
            Route::Search => self.search_page(),
            Route::Profile => ui::scroll_page(vec![
                container(
                    container(self.profile.view(
                        covers,
                        &self.session,
                        self.settings.prefs.track_play_history,
                        &self.profiles,
                        self.changing_account(),
                        &self.sync,
                    ))
                    .max_width(560),
                )
                .center_x(Length::Fill)
                .into(),
            ]),
            Route::Explore => self.explore_page(),
            route => match route.key().and_then(|key| self.details.get(&key)) {
                Some(Load::Loaded(detail)) => match detail.as_ref() {
                    Detail::Album { info, songs } => {
                        pages::album(covers, info, songs, playing, cx(self.saved(route)))
                    }
                    Detail::Artist {
                        info,
                        songs,
                        shelves,
                    } => pages::artist(
                        covers,
                        info,
                        songs,
                        shelves,
                        playing,
                        cx(self.saved(route)),
                        self.settings.prefs.hide_videos,
                    ),
                    Detail::Playlist { info, songs } => {
                        let in_library = matches!(&self.library, Some(Load::Loaded(library))
                            if library.playlists.iter().any(|(item, _)| item.id() == info.playlist_id));
                        let owned = self.owns(info);
                        pages::playlist(
                            covers,
                            info,
                            songs,
                            playing,
                            &self.playlist_edit,
                            (owned || in_library).then_some(owned),
                            cx(None),
                        )
                    }
                    Detail::Podcast { info, songs } => pages::podcast(
                        covers,
                        info,
                        songs,
                        playing,
                        cx(self.saved(route)),
                        &self.episodes,
                        home::episode_card(self, info, songs),
                    ),
                    Detail::Mood(sections) => pages::explore(
                        covers,
                        sections,
                        playing,
                        self.likes(),
                        None,
                        match route {
                            Route::Mood(mood) => pages::mood_path(mood),
                            _ => None,
                        },
                        self.settings.prefs.hide_videos,
                        None,
                    ),
                    Detail::Songs(songs) if *route == Route::Downloads => {
                        downloads::page(covers, songs, &self.downloads, playing)
                    }
                    Detail::Songs(songs) => {
                        let order = self.services.song_order();
                        pages::songs(covers, route, songs, playing, order, cx(None))
                    }
                },
                Some(Load::Failed(error)) => ui::status(Some(error), Message::Retry),
                _ => ui::status(None, Message::Retry),
            },
        }
    }

    /// The page reported where it's scrolled. It also reports when only its
    /// content changed size, so the scrollbar shows only when it really moved.
    pub(crate) fn page_moved(&mut self, offset: f32) {
        if let Some(entry) = self.stack.last_mut()
            && entry.offset != offset
        {
            entry.offset = offset;
            theme::page_scrolled();
        }
    }

    /// Width of a page's content, inside its padding.
    pub(crate) fn page_width(&self) -> f32 {
        self.window.width - ui::CONTENT_PADDING.left - ui::CONTENT_PADDING.right
    }
}

/// Space between the dock and a notice.
const NOTICE_GAP: f32 = 14.0;

/// The keys that change the board while it's edited.
fn board_key(event: keyboard::Event) -> Option<Message> {
    use keyboard::key::Named;
    match event {
        keyboard::Event::KeyPressed {
            key:
                keyboard::Key::Named(
                    key @ (Named::ArrowLeft
                    | Named::ArrowRight
                    | Named::ArrowUp
                    | Named::ArrowDown
                    | Named::Tab
                    | Named::Delete
                    | Named::Backspace),
                ),
            modifiers,
            ..
        } if !modifiers.alt() && !modifiers.command() => {
            Some(Message::Board(board::Msg::Key(key, modifiers.shift())))
        }
        _ => None,
    }
}

/// Keys that act anywhere, unless a text field took them: Space plays or
/// pauses, Escape closes what's on top, Alt+Left goes back, Ctrl+K, Ctrl+F
/// or / opens Search, and F5 or Ctrl+R refreshes the page.
fn shortcut(event: keyboard::Event) -> Option<Message> {
    use keyboard::key::Named;
    // A held key repeats: Space would flip play and pause on and off.
    let keyboard::Event::KeyPressed {
        key,
        modifiers,
        repeat: false,
        ..
    } = event
    else {
        return None;
    };
    match key.as_ref() {
        keyboard::Key::Named(Named::Space) => Some(Message::TogglePlay),
        keyboard::Key::Named(Named::Escape) => Some(Message::Dismiss),
        keyboard::Key::Named(Named::ArrowLeft) if modifiers.alt() => Some(Message::Back),
        keyboard::Key::Named(Named::F5) => Some(Message::Refresh),
        keyboard::Key::Named(Named::F11) => Some(Message::FullscreenCover(true)),
        keyboard::Key::Character("r") if modifiers.command() => Some(Message::Refresh),
        keyboard::Key::Character("k" | "f") if modifiers.command() => Some(Message::FocusSearch),
        keyboard::Key::Character("/") if !modifiers.command() && !modifiers.alt() => {
            Some(Message::FocusSearch)
        }
        _ => None,
    }
}

/// Thin rail, filled part solid; the knob shows on hover and drag.
fn seek_style(_: &iced::Theme, status: slider::Status) -> slider::Style {
    let knob = match status {
        slider::Status::Active => 0.0,
        slider::Status::Hovered | slider::Status::Dragged => 6.0,
    };
    slider::Style {
        rail: slider::Rail {
            backgrounds: (
                Background::Color(theme::text()),
                Background::Color(Color {
                    a: 0.2,
                    ..theme::text()
                }),
            ),
            width: 4.0,
            border: Border::default().rounded(2),
        },
        handle: slider::Handle {
            shape: slider::HandleShape::Circle { radius: knob },
            background: Background::Color(theme::text()),
            border_width: 0.0,
            border_color: Color::TRANSPARENT,
        },
    }
}

/// Watches the connection: a message each time it's lost or back.
/// Dev aid: WOOF_OFFLINE=1 makes the app think it's offline.
fn connection_changes() -> impl iced::futures::Stream<Item = Message> {
    /// The checks stop while the computer sleeps. Nothing else holds one up
    /// for this long.
    const SLEPT: Duration = Duration::from_secs(10);
    struct Before {
        online: bool,
        route: Addresses,
        at: SystemTime,
    }
    type Addresses = [Option<std::net::IpAddr>; 2];

    let before = Before {
        online: true,
        route: Connectivity::route(),
        at: SystemTime::now(),
    };
    iced::futures::stream::unfold(before, |mut before| async move {
        loop {
            let route = match std::env::var("WOOF_OFFLINE") {
                Ok(_) => Addresses::default(),
                Err(_) => Connectivity::route(),
            };
            let online = route.iter().any(Option::is_some);
            let changed = Connectivity::update(before.online, online);
            let at = SystemTime::now();
            let slept = at.duration_since(before.at).is_ok_and(|it| it >= SLEPT);
            let returned = online && (!before.online || slept || route != before.route);
            before = Before {
                online,
                route: if online { route } else { before.route },
                at,
            };
            if changed {
                return Some((Message::ConnectionChanged, before));
            } else if returned {
                return Some((Message::Devices(devices::Msg::Returned), before));
            }
            tokio::time::sleep(Connectivity::CHECK_EVERY).await;
        }
    })
}

fn load_home(services: &Arc<Services>) -> Task<Message> {
    home::load(services)
}

fn loaded<T>(result: Result<T, String>) -> Load<T> {
    match result {
        Ok(value) => Load::Loaded(value),
        Err(error) => Load::Failed(error),
    }
}

fn scroll_page_to(offset: f32) -> Task<Message> {
    scroll_to(
        ui::PAGE_SCROLL,
        scrollable::AbsoluteOffset { x: 0.0, y: offset },
    )
}

fn scroll_queue_to(row: usize) -> Task<Message> {
    scroll_to(
        now_playing::QUEUE_SCROLL,
        scrollable::AbsoluteOffset {
            x: 0.0,
            y: row as f32 * ui::TRACK_ROW,
        },
    )
}

fn explore_covers(sections: &[ExploreSection]) -> Vec<String> {
    sections
        .iter()
        .flat_map(|section| {
            let are_videos = YTItem::are_all_videos(&section.items);
            ui::cover_urls(&section.items, usize::MAX, are_videos)
        })
        .collect()
}

/// Dev aid: WOOF_PAGE opens a page at start: `library`, `explore`,
/// `search` (its panel over Home), `liked`, `top100`, `downloads`, `album:ID`, `artist:ID`,
/// `playlist:ID`, `podcast:ID` or `settings:TAB` (`settings:lyrics`).
fn dev_route() -> Option<Route> {
    named_route(&std::env::var("WOOF_PAGE").ok()?)
}

fn named_route(page: &str) -> Option<Route> {
    match page.split_once(':') {
        Some(("album", id)) => Some(Route::Album(id.to_owned())),
        Some(("artist", id)) => Some(Route::Artist(id.to_owned())),
        Some(("playlist", id)) => Some(Route::Playlist(id.to_owned())),
        Some(("podcast", id)) => Some(Route::Podcast(id.to_owned())),
        Some(("settings", tab)) => settings::Tab::named(tab).map(Route::SettingsTab),
        _ => match page {
            "liked" => Some(Route::LikedSongs),
            "top100" => Some(Route::TopSongs),
            "downloads" => Some(Route::Downloads),
            "explore" => Some(Route::Explore),
            "library" => Some(Route::Library),
            "search" => Some(Route::Home),
            "equalizer" => Some(Route::Equalizer),
            "history" => Some(Route::History),
            "profile" => Some(Route::Profile),
            _ => None,
        },
    }
}

/// The saved Playback settings. Dev aids: WOOF_CROSSFADE=6 turns Smart
/// Crossfade on for 6 s and WOOF_AUTOMIX=1 turns AutoMix on, for this run only.
fn transition_settings() -> TransitionSettings {
    let mut settings = TransitionSettings::default_path()
        .map(|path| TransitionSettings::load(&path))
        .unwrap_or_default();
    if let Some(seconds) = std::env::var("WOOF_CROSSFADE")
        .ok()
        .and_then(|seconds| seconds.parse::<f64>().ok())
    {
        settings.crossfade_enabled = true;
        settings.crossfade_seconds = seconds.clamp(1.0, 12.0);
    }
    if std::env::var("WOOF_AUTOMIX").is_ok() {
        settings.auto_mix_enabled = true;
    }
    settings
}

/// Dev aid: WOOF_SEEK_END=45 jumps to 45 s before the end of the first song,
/// to hear a crossfade without waiting for it.
fn dev_seek_end(services: &Services, player: &Player) {
    static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let Some(lead) = std::env::var("WOOF_SEEK_END")
        .ok()
        .and_then(|lead| lead.parse::<f64>().ok())
    else {
        return;
    };
    if player.duration > lead
        && !DONE.swap(true, std::sync::atomic::Ordering::Relaxed)
        && let Some(mpv) = &services.player
    {
        mpv.seek(player.duration - lead);
    }
}

/// Starts the app again, on the profile `profiles.json` now names, and
/// closes this one. Ponytail: a restart instead of Swift's reopening of every
/// service; reopen in place if the flash of the window matters.
fn restart() -> Task<Message> {
    // Inside an AppImage the binary vanishes once this process exits.
    let exe = std::env::var_os("APPIMAGE")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::current_exe().ok());
    match exe.map(|exe| std::process::Command::new(exe).spawn()) {
        Some(Ok(_)) => iced::exit(),
        _ => Task::done(Message::Notify(
            "Couldn't restart. Quit and open WoofMusic to use the account.".into(),
        )),
    }
}

/// Swift `SearchViewModel.submit`: a link opens instead of being searched.
fn is_music_link(text: &str) -> bool {
    trop::utilities::music_link::MusicLink::parse(text).is_some()
        || trop::odesli::odesli::Odesli::is_convertible(text)
}

/// Dev aid: WOOF_MENU=1 opens the playing song's menu;
/// =radio, =new-playlist, =details and =artists open those pages of it; =share-card its studio;
/// =more, =go-to, =remove and =sleep its submenus; =speed the speed dial.
/// Runs once a song starts, or at launch on a restored queue.
fn dev_menu() -> Task<Message> {
    let page = |page| {
        Task::done(Message::MoreMenu).chain(Task::done(Message::MenuAction(
            song_menu::Action::Open(page),
        )))
    };
    match std::env::var("WOOF_MENU").as_deref() {
        Ok("more") => page(song_menu::Page::More),
        Ok("together") => page(song_menu::Page::Together(together::MenuPage::Main)),
        Ok("go-to") => page(song_menu::Page::GoTo),
        Ok("remove") => page(song_menu::Page::Remove),
        Ok("sleep") => page(song_menu::Page::Sleep("20".into())),
        Ok("speed") => Task::done(Message::ShowPanel(Some(Panel::Song)))
            .chain(Task::done(Message::SpeedDial(true))),
        Ok("radio") => Task::done(Message::MoreMenu).chain(Task::done(Message::MenuAction(
            song_menu::Action::StartRadio,
        ))),
        Ok("new-playlist") => Task::done(Message::MoreMenu).chain(Task::done(Message::MenuAction(
            song_menu::Action::NewPlaylist,
        ))),
        Ok("share-card") => Task::done(Message::MoreMenu).chain(Task::done(Message::MenuAction(
            song_menu::Action::ShareCard,
        ))),
        Ok("details") => Task::done(Message::MoreMenu).chain(Task::done(Message::MenuAction(
            song_menu::Action::ShowDetails,
        ))),
        Ok("artists") => Task::done(Message::MoreMenu).chain(Task::done(Message::MenuAction(
            song_menu::Action::ShowArtists,
        ))),
        Ok(_) => Task::done(Message::MoreMenu),
        Err(_) => Task::none(),
    }
}

/// WOOF_PLAY=1 plays from Home, or from the results when WOOF_SEARCH is set.
fn dev_autoplay(search: bool) -> bool {
    std::env::var("WOOF_PLAY").is_ok() && std::env::var("WOOF_SEARCH").is_ok() == search
}

/// Dev aid: WOOF_SLIDE=0.4 holds the tabs that far slid (0 Home, 1 Library, 2 Explore).
fn dev_slide() -> Option<f32> {
    std::env::var("WOOF_SLIDE").ok()?.parse().ok()
}

/// The title bar and taskbar icon on Windows and X11.
fn window_icon() -> Option<window::Icon> {
    const SIDE: u32 = 256;
    let icon = include_str!("../assets/woofmusic.svg");
    let picture = stickers::pixels([0.0, 0.0, 1024.0, 1024.0], icon, SIDE)?;
    window::icon::from_rgba(picture.into_raw(), SIDE, SIDE).ok()
}

/// How much bigger everything is in a window `full` big: a maximized one
/// shows as much as a new one, or a little more.
fn zoom_for(full: Size, maximized: bool) -> f32 {
    // Text stays the same size when a panel takes a few pixels.
    const STEPS: f32 = 20.0;
    // On a big screen without scaling, the rest of the room shows more.
    const MOST: f32 = 1.5;
    // Dev aid: WOOF_ZOOM=1.2 tries a zoom in any window.
    if let Some(zoom) = std::env::var("WOOF_ZOOM").ok().and_then(|z| z.parse().ok()) {
        return zoom;
    }
    if !maximized {
        return 1.0;
    }
    let fit = (full.width / WINDOW_SIZE.width).min(full.height / WINDOW_SIZE.height);
    ((fit * STEPS).floor() / STEPS).clamp(1.0, MOST)
}

/// Dev aid: WOOF_SIZE=880x560 sets the window size.
fn dev_size() -> Option<Size> {
    let size = std::env::var("WOOF_SIZE").ok()?;
    let (width, height) = size.split_once('x')?;
    Some(Size::new(width.parse().ok()?, height.parse().ok()?))
}

/// Swift `predictedSongEnd`: when the playing song ends, `left` seconds from
/// `now`. The position arrives in steps, so the end only moves when the song
/// really jumped: the sleep animation's clock then runs smoothly.
fn predicted_end(last: Option<Instant>, now: Instant, playing: bool, left: f64) -> Option<Instant> {
    const JUMP: f64 = 0.75;
    if !playing || left <= 0.0 {
        return None;
    }
    match last {
        Some(end) if (end.saturating_duration_since(now).as_secs_f64() - left).abs() < JUMP => {
            Some(end)
        }
        _ => Some(now + Duration::from_secs_f64(left)),
    }
}

/// Dev aid: WOOF_SNAPSHOT=/path.png saves the window contents after
/// WOOF_SNAPSHOT_DELAY ms (default 1500) and quits.
fn snapshot_task() -> Task<Message> {
    if std::env::var("WOOF_SNAPSHOT").is_err() {
        return Task::none();
    }
    let delay = std::env::var("WOOF_SNAPSHOT_DELAY")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1500);
    Task::future(tokio::time::sleep(Duration::from_millis(delay)))
        .then(|_| window::latest())
        .and_then(window::screenshot)
        .map(Message::Snapshot)
}

/// A short message centred in the window, `bottom` px above its edge.
fn notice_view(notice: &str, bottom: f32) -> Element<'_, Message> {
    container(
        container(text(notice).size(14).font(theme::weight(Weight::Medium)))
            .padding([8, 16])
            .style(|_| container::Style {
                background: Some(Background::Color(Color::from_rgba(0.11, 0.11, 0.12, 0.94))),
                border: Border::default().rounded(18),
                text_color: Some(Color::WHITE),
                ..container::Style::default()
            }),
    )
    .center_x(Length::Fill)
    .align_bottom(Length::Fill)
    .padding(Padding {
        bottom,
        ..Padding::ZERO
    })
    .into()
}

/// Round icon button; dimmed when there is nothing to do.
/// Around a transport button's glyph.
const TRANSPORT_PAD: f32 = 6.0;

fn transport_button<'a>(
    glyph: &'static [u8],
    size: f32,
    message: Option<Message>,
) -> button::Button<'a, Message> {
    // The SVG tint ignores alpha, so a disabled glyph fades with `opacity`.
    let opacity = if message.is_some() { 1.0_f32 } else { 0.3 };
    transport_content(ui::icon(glyph, size).opacity(opacity).into(), message)
}

/// `transport_button` around any glyph.
fn transport_content<'a>(
    glyph: Element<'a, Message>,
    message: Option<Message>,
) -> button::Button<'a, Message> {
    button(glyph)
        .padding(TRANSPORT_PAD)
        .on_press_maybe(message)
        .style(|_, status| button::Style {
            background: (status == button::Status::Hovered)
                .then_some(Background::Color(theme::hover())),
            border: Border::default().rounded(crate::theme::PILL),
            ..button::Style::default()
        })
}

fn save_png(path: &str, shot: &window::Screenshot) -> Result<(), Box<dyn std::error::Error>> {
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut encoder = png::Encoder::new(file, shot.size.width, shot.size.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&shot.rgba)?;
    Ok(())
}

/// Glyphs, filled white; `ui::icon` tints them.
mod icons {
    pub const PLAY: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M7 4.8v14.4a1 1 0 0 0 1.5.86l11.6-7.2a1 1 0 0 0 0-1.72L8.5 3.94A1 1 0 0 0 7 4.8z" fill="#fff"/></svg>"##;
    pub const PAUSE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="6" y="4.5" width="4" height="15" rx="1.2" fill="#fff"/><rect x="14" y="4.5" width="4" height="15" rx="1.2" fill="#fff"/></svg>"##;
    /// `list.bullet`.
    pub const QUEUE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="#fff"><circle cx="5" cy="6.5" r="1.6"/><circle cx="5" cy="12" r="1.6"/><circle cx="5" cy="17.5" r="1.6"/></g><path d="M9.5 6.5H20M9.5 12H20M9.5 17.5H20" stroke="#fff" stroke-width="2" stroke-linecap="round"/></svg>"##;
    /// `repeat`.
    pub const REPEAT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 11.5V10a3.5 3.5 0 0 1 3.5-3.5H20M17 3.5l3 3-3 3M20 12.5V14a3.5 3.5 0 0 1-3.5 3.5H4M7 20.5l-3-3 3-3"/></g></svg>"##;
    pub const QUIET: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" d="M4 9.2h3.2L11.4 5a.8.8 0 0 1 1.4.6v12.8a.8.8 0 0 1-1.4.6l-4.2-4.2H4a1 1 0 0 1-1-1v-3.6a1 1 0 0 1 1-1z"/><path d="M15.6 9.4a4 4 0 0 1 0 5.2" fill="none" stroke="#fff" stroke-width="1.9" stroke-linecap="round"/></svg>"##;
    pub const LOUD: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" d="M3 9.2h3.2L10.4 5a.8.8 0 0 1 1.4.6v12.8a.8.8 0 0 1-1.4.6l-4.2-4.2H3a1 1 0 0 1-1-1v-3.6a1 1 0 0 1 1-1z"/><path d="M14.6 9.4a4 4 0 0 1 0 5.2M17.4 6.8a7.6 7.6 0 0 1 0 10.4M20.2 4.4a11 11 0 0 1 0 15.2" fill="none" stroke="#fff" stroke-width="1.9" stroke-linecap="round"/></svg>"##;
    pub const BACK: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M15 5l-7 7 7 7" fill="none" stroke="#fff" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;
}

/// Swift `isPodcastEpisode`: its speed and position are kept apart from songs.
fn is_episode(song: &SongItem) -> bool {
    song.music_video_type.as_deref() == Some("MUSIC_VIDEO_TYPE_PODCAST_EPISODE")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::PlayError;
    use trop::audio::sleep_timer::SleepTimer;
    use trop::networking::models::yt_item::YTArtist;
    use trop::playback::playback_state_service::{PlayRecord, save};

    fn app() -> App {
        let services = Services::for_test();
        App {
            profiles: Registry::default(),
            switching: false,
            panels: dock::Panels::default(),
            popovers: popover::Popovers::default(),
            view: player::View::default(),
            board: board::Board::default(),
            tabs: Glide::at(0.0),
            pages_slide: false,
            heard_first: None,
            heard_moved: None,
            speed_dial: None,
            settings: settings::State::new(&services),
            sync: sync::State::default(),
            devices: devices::Devices::new(None),
            lyrics_extras: lyrics::State::new(&services),
            stream_volume: None,
            services,
            maximized: false,
            zoom: 1.0,
            stack: vec![Entry {
                route: Route::Home,
                offset: 0.0,
            }],
            home: home::Home::default(),
            crate_dig: crate_dig::Game::default(),
            videos: videos::Videos::default(),
            welcome: None,
            offline_title: Glide::at(0.0),
            explore: None,
            releases: releases::State::default(),
            explore_family: None,
            details: HashMap::new(),
            search: search::State::default(),
            covers: HashMap::new(),
            missing_covers: HashSet::new(),
            loading_covers: HashSet::new(),
            library: None,
            library_filter: None,
            shelves: library::State::default(),
            syncing: false,
            player: Player::default(),
            now_playing: false,
            lyrics: None,
            queue_list: virtual_list::State::default(),
            queue_drag: None,
            artwork: None,
            colors: now_playing::Colors::default(),
            wash: wash::Wash::default(),
            platter: None,
            plays: PlaybackStateService::default(),
            transitions: None,
            sessions: 0,
            session: Session::Guest,
            sign_in_error: None,
            cookie_header: String::new(),
            downloads: downloads::Downloads::default(),
            menu: None,
            right_click: Point::ORIGIN,
            press: Point::ORIGIN,
            window: WINDOW_SIZE,
            liked: HashSet::new(),
            notice: None,
            defaults: PlayerDefaults::default(),
            speed: PlaybackSpeed::default(),
            sleep: SleepTimer::default(),
            song_end: None,
            skip: skip_glyph::Skip::default(),
            looks: looks::Looks::default(),
            sponsor: SponsorBlock::default(),
            episodes: EpisodePlaybackStore::default(),
            saved_queue: SavedQueue::default(),
            report: None,
            feeds: feeds::Feeds::default(),
            profile: profile::Profile::default(),
            studio: None,
            together: together::Room::default(),
            comments: comments::Comments::default(),
            playlist_edit: playlist_edit::State::default(),
            collections: collections::State::default(),
            link_request: 0,
        }
    }

    /// Library with two playlists and an album, signed in.
    fn library_app() -> App {
        let playlist = |id: &str| {
            YTItem::Playlist(trop::networking::models::yt_item::PlaylistItem {
                id: id.to_owned(),
                title: id.to_owned(),
                author: None,
                thumbnail_url: None,
                song_count: None,
            })
        };
        let mut app = app();
        app.session = Session::SignedIn(None);
        app.stack[0].route = Route::Library;
        app.library = Some(Load::Loaded(Library {
            playlists: ["one", "two"]
                .map(|id| (playlist(id), String::new()))
                .into(),
            ..Library::default()
        }));
        app
    }

    #[test]
    fn a_click_in_library_opens_the_page() {
        let mut app = library_app();
        let one = Route::Playlist("one".into());
        let _ = app.update(Message::Navigate(one.clone()));
        assert_eq!(*app.route(), one);
    }

    #[test]
    fn library_draws_in_every_state() {
        use trop::settings::settings_store::LibraryLayout;
        let mut app = library_app();
        for window in [WINDOW_SIZE, iced::Size::new(880.0, 560.0)] {
            app.window = window;
            for layout in LibraryLayout::ALL {
                app.settings.prefs.library_layout = layout;
                for _ in 0..2 {
                    let open = library::Msg::Open(LibraryFilter::Playlists);
                    let _ = app.update(Message::Library(open));
                    let _ = app.view();
                }
                let picked = Message::LibraryFilter(LibraryFilter::Playlists);
                let _ = app.update(picked.clone());
                let _ = app.view();
                let _ = app.update(picked);
            }
        }
        // The kind picked has nothing left: every shelf is back.
        app.library_filter = Some(LibraryFilter::Albums);
        let _ = app.view();
        app.library = Some(Load::Loaded(Library::default()));
        let _ = app.view();
        app.session = Session::Guest;
        let _ = app.view();
    }

    fn song(id: &str) -> SongItem {
        SongItem {
            video_id: id.to_owned(),
            title: format!("Title {id}"),
            thumbnail_url: Some(format!("https://example.invalid/{id}.jpg")),
            ..SongItem::default()
        }
    }

    fn play(app: &mut App, id: &str) {
        let _ = app.update(Message::PlayQueue(Arc::new(vec![song(id)]), 0));
    }

    fn key(named: keyboard::key::Named, repeat: bool) -> keyboard::Event {
        keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(named),
            modified_key: keyboard::Key::Named(named),
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::default(),
            text: None,
            repeat,
        }
    }

    fn artist(name: &str, id: Option<&str>) -> YTArtist {
        YTArtist {
            name: name.to_owned(),
            id: id.map(str::to_owned),
        }
    }

    fn open_menu(app: &mut App, song: SongItem) {
        let _ = app.update(Message::SongMenu(Box::new(song), None));
    }

    /// Every view still draws once nothing is left to play, and a stream
    /// that was on its way starts nothing.
    #[test]
    fn stop_and_clear_leaves_nothing_playing() {
        for full in [false, true] {
            let mut app = app();
            play(&mut app, "a");
            app.player.queue.is_repeat_on = true;
            let request = app.player.request;
            if full {
                let _ = app.update(Message::ToggleNowPlaying);
            } else {
                let _ = app.show_panel(Some(Panel::Song));
            }
            let _ = app.view();

            let _ = app.stop_and_clear();
            assert!(app.player.song().is_none());
            assert!(app.player.queue.is_repeat_on, "Repeat stays on");
            assert!(app.player.request > request);
            assert!(!app.now_playing);
            assert_ne!(app.panels.open, Some(Panel::Song));
            let _ = app.view();
        }
    }

    #[test]
    fn menu_artists_skip_empty_and_repeated_names() {
        let mut song = song("a");
        song.artists = vec![
            artist("Björk", None),
            artist("", None),
            artist("  ", None),
            artist("björk ", Some("UC1")),
            artist("坂本龍一", None),
        ];
        let names: Vec<_> = song_menu::named_artists(&song)
            .iter()
            .map(|a| a.name.as_str())
            .collect();
        assert_eq!(names, ["Björk", "坂本龍一"]);
    }

    #[test]
    fn late_song_details_for_another_song_leave_the_open_menu_alone() {
        let mut app = app();
        open_menu(&mut app, song("a"));
        let _ = app.update(Message::MenuAction(song_menu::Action::ShowDetails));
        open_menu(&mut app, song("b"));
        let _ = app.update(Message::MenuDetails("a".into(), Box::default()));
        assert!(matches!(
            app.menu.as_ref().unwrap().page,
            song_menu::Page::Actions
        ));
        let _ = app.update(Message::MenuAction(song_menu::Action::ShowDetails));
        let _ = app.update(Message::MenuDetails("a".into(), Box::default()));
        assert!(matches!(
            app.menu.as_ref().unwrap().page,
            song_menu::Page::Details(None)
        ));
        let _ = app.update(Message::MenuDetails("b".into(), Box::default()));
        assert!(matches!(
            app.menu.as_ref().unwrap().page,
            song_menu::Page::Details(Some(_))
        ));
    }

    #[test]
    fn song_details_reply_after_the_menu_closed_or_left_the_page_is_ignored() {
        let mut app = app();
        open_menu(&mut app, song("a"));
        let _ = app.update(Message::MenuAction(song_menu::Action::ShowDetails));
        let _ = app.update(Message::MenuAction(song_menu::Action::Open(
            song_menu::Page::Actions,
        )));
        let _ = app.update(Message::MenuDetails("a".into(), Box::default()));
        assert!(matches!(
            app.menu.as_ref().unwrap().page,
            song_menu::Page::Actions
        ));
        let _ = app.update(Message::CloseMenu);
        let _ = app.update(Message::MenuDetails("a".into(), Box::default()));
        assert!(app.menu.is_none());
    }

    #[test]
    fn rapid_menu_clicks_after_the_menu_closed_do_nothing() {
        let mut app = app();
        open_menu(&mut app, song("a"));
        let _ = app.update(Message::MenuAction(song_menu::Action::RemoveDownload));
        assert!(app.menu.is_none());
        for action in [
            song_menu::Action::RemoveDownload,
            song_menu::Action::ShowDetails,
            song_menu::Action::ShowArtists,
            song_menu::Action::OpenArtist(artist("x", None)),
        ] {
            let _ = app.update(Message::MenuAction(action));
        }
        assert!(app.menu.is_none());
    }

    #[test]
    fn typing_in_the_dock_opens_search_over_the_page() {
        // Typing waits on a tokio timer before asking for suggestions.
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let _guard = runtime.enter();
        let mut app = app();
        let _ = app.update(Message::SearchFor("d".into()));
        let _ = app.update(Message::SearchFor("da".into()));
        assert_eq!(app.panels.open, Some(Panel::Search));
        assert_eq!(app.stack.len(), 1);
        assert_eq!(app.search.query, "da");
    }

    #[test]
    fn escape_on_the_profile_returns_to_the_page_before() {
        let mut app = app();
        let _ = app.update(Message::Tab(Route::Explore));
        let _ = app.update(Message::Navigate(Route::Profile));
        assert_eq!(*app.route(), Route::Profile);
        let _ = app.update(Message::Dismiss);
        assert_eq!(*app.route(), Route::Explore);
        // On a page of its own, Escape stays.
        let _ = app.update(Message::Dismiss);
        assert_eq!(*app.route(), Route::Explore);
    }

    #[test]
    fn a_card_from_the_top_bar_closes_before_the_page_under_it() {
        let mut app = app();
        let tab = || Route::SettingsTab(settings::Tab::named("appearance").expect("a tab"));
        let _ = app.update(Message::Tab(Route::Explore));
        let _ = app.update(Message::Popover(Some(Popover::Account)));
        let _ = app.update(Message::Navigate(tab()));
        assert!(app.popovers.open.is_none(), "its page took its place");
        let _ = app.update(Message::Popover(Some(Popover::Notifications)));
        let _ = app.update(Message::Dismiss);
        assert!(app.popovers.open.is_none());
        assert_eq!(*app.route(), tab());
        let _ = app.update(Message::Dismiss);
        assert_eq!(*app.route(), Route::Explore);
    }

    /// A menu, then the full player, the board's editing and its panel.
    #[test]
    fn escape_closes_one_thing_at_a_time() {
        let mut app = app();
        play(&mut app, "a");
        let _ = app.update(Message::ShowPanel(Some(Panel::Board)));
        let _ = app.update(Message::Board(board::Msg::Edit));
        let _ = app.update(Message::ToggleNowPlaying);
        open_menu(&mut app, song("a"));
        let open = |app: &App| {
            [
                app.menu.is_some(),
                app.now_playing,
                app.board.editing(),
                app.panels.open.is_some(),
            ]
        };
        for closed in 0..=4 {
            assert_eq!(open(&app), [0, 1, 2, 3].map(|place| place >= closed));
            let _ = app.update(Message::Dismiss);
        }
    }

    #[test]
    fn a_card_folds_when_pressed_again_but_not_in_the_full_player() {
        use player::Card;
        let mut app = app();
        play(&mut app, "a");
        let _ = app.update(Message::ShowPanel(Some(Panel::Song)));
        assert!(!app.view.top_open(), "Up Next comes first");
        let _ = app.update(Message::ShowCard(Card::Lyrics));
        assert!(app.view.top_open());
        let _ = app.update(Message::ShowCard(Card::Comments));
        assert!(app.view.top_open() && app.view.card == Card::Comments);
        let _ = app.update(Message::ShowCard(Card::Comments));
        assert!(!app.view.top_open());

        let _ = app.update(Message::ToggleNowPlaying);
        let _ = app.update(Message::ShowCard(Card::Lyrics));
        assert!(!app.view.top_open() && app.view.card == Card::Lyrics);
        // Back in the panel, Up Next is open as it was.
        let _ = app.update(Message::ToggleNowPlaying);
        assert!(!app.now_playing && app.panels.open == Some(Panel::Song));
    }

    /// Rows are counted from the first song shown, not the queue's.
    #[test]
    fn up_next_starts_after_the_song_and_drags_the_right_one() {
        let mut app = app();
        let songs = ["a", "b", "c", "d", "e"].map(song).to_vec();
        let _ = app.update(Message::PlayQueue(Arc::new(songs), 1));
        assert_eq!(app.queue_first(), 2);
        let _ = app.update(Message::QueueDrag(2));
        let _ = app.update(Message::QueueDragMove(ui::TRACK_ROW * 1.5));
        let _ = app.update(Message::QueueDrop);
        let order = |app: &App| -> String {
            let songs = &app.player.queue.songs;
            songs.iter().map(|song| song.video_id.as_str()).collect()
        };
        assert_eq!(order(&app), "abdce");
        let _ = app.update(Message::WholeQueue);
        assert_eq!(app.queue_first(), 0);
        let _ = app.update(Message::QueueDrag(4));
        let _ = app.update(Message::QueueDragMove(ui::TRACK_ROW * 2.5));
        let _ = app.update(Message::QueueDrop);
        assert_eq!(order(&app), "abedc");
    }

    #[test]
    fn another_genre_takes_the_open_ones_place() {
        let mut app = app();
        let _ = app.update(Message::Tab(Route::Explore));
        for title in ["Pop", "Rock"] {
            let mood = MoodItem::new(title, Some(title.into()), None);
            let _ = app.update(Message::OpenMood(mood));
            assert_eq!(app.stack.len(), 2, "{title}");
        }
        assert!(matches!(app.route(), Route::Mood(mood) if mood.title == "Rock"));
        let _ = app.update(Message::Back);
        assert_eq!(*app.route(), Route::Explore);
    }

    #[test]
    fn a_reset_board_comes_back_with_undo() {
        use board::{Msg, Tile};
        let mut app = app();
        let _ = app.update(Message::ShowPanel(Some(Panel::Board)));
        let _ = app.update(Message::Board(Msg::Edit));
        let _ = app.update(Message::Board(Msg::Remove(Tile::Queue)));
        let _ = app.update(Message::Board(Msg::Add(Tile::Saved)));
        let mine = app.defaults.board.clone();
        assert!(mine.is_some());
        let _ = app.update(Message::Board(Msg::Reset));
        assert_eq!(app.defaults.board, None);
        let _ = app.update(Message::Board(Msg::Undo));
        assert_eq!(app.defaults.board, mine);
        // A change after Reset is the one that stays.
        let _ = app.update(Message::Board(Msg::Reset));
        let _ = app.update(Message::Board(Msg::Remove(Tile::Playing)));
        let changed = app.defaults.board.clone();
        let _ = app.update(Message::Board(Msg::Undo));
        assert_eq!(app.defaults.board, changed);
    }

    #[test]
    fn top_level_pages_have_titles_and_detail_pages_none() {
        assert_eq!(Route::Home.title(), Some("Home"));
        assert_eq!(Route::Profile.title(), Some("Profile"));
        assert_eq!(Route::Album("x".into()).title(), None);
    }

    #[test]
    fn a_late_artist_lookup_stays_off_a_page_opened_meanwhile() {
        let mut app = app();
        let from = app.route().clone();
        let _ = app.update(Message::Tab(Route::Explore));
        let _ = app.update(Message::ArtistFound(from, "UCx".into()));
        assert_eq!(*app.route(), Route::Explore);
        let _ = app.update(Message::ArtistFound(Route::Explore, "UCx".into()));
        assert_eq!(*app.route(), Route::Artist("UCx".into()));
    }

    #[test]
    fn the_song_end_holds_still_between_position_steps() {
        let now = Instant::now();
        let end = predicted_end(None, now, true, 10.0).unwrap();
        // A report 0.3 s late keeps the end; a seek moves it; a pause drops it.
        let later = now + Duration::from_secs(1);
        assert_eq!(predicted_end(Some(end), later, true, 9.3), Some(end));
        assert_ne!(predicted_end(Some(end), later, true, 4.0), Some(end));
        assert_eq!(predicted_end(Some(end), later, false, 9.0), None);
    }

    #[test]
    fn menu_views_build_for_odd_songs_in_the_smallest_window() {
        let timer = SleepTimer::default();
        let shown = app();
        let mut odd = song("a");
        odd.title = "العنوان ".repeat(40);
        odd.album = None;
        odd.artists = vec![artist(&"坂".repeat(200), None), artist("", None)];
        for page in [
            song_menu::Page::Actions,
            song_menu::Page::Artists,
            song_menu::Page::Details(None),
            song_menu::Page::Details(Some(Box::default())),
            song_menu::Page::ConfirmRemove,
            song_menu::Page::Sleep("20".into()),
            song_menu::Page::Together(together::MenuPage::Main),
            song_menu::Page::Together(together::MenuPage::People),
            song_menu::Page::Together(together::MenuPage::Name),
            song_menu::Page::Together(together::MenuPage::Server),
        ] {
            for downloaded in [false, true] {
                let menu = song_menu::Menu {
                    queue_index: Some(0),
                    page: page.clone(),
                    ..song_menu::Menu::new(odd.clone(), Point::new(870.0, 550.0))
                };
                let _ = song_menu::view(
                    &menu,
                    song_menu::Context {
                        liked: false,
                        downloaded,
                        downloading: false,
                        account: false,
                        playing: false,
                        covers: &shown.covers,
                        video: None,
                        sleep: &timer,
                        sleep_minutes: 15,
                        together: &shown.together,
                        prefs: &shown.settings.prefs,
                        profile: None,
                        pinned: false,
                        lyrics: true,
                        window: Size::new(880.0, 560.0),
                    },
                );
            }
        }
    }

    /// A maximized window shows at least what a new one does, only bigger. A
    /// size measured before the zoom changed is measured again.
    #[test]
    fn a_maximized_window_shows_everything_bigger() {
        for (full, zoom) in [
            (Size::new(2304.0, 1252.0), 1.45),
            (Size::new(1920.0, 1036.0), 1.2),
            (Size::new(3840.0, 2116.0), 1.5),
            (Size::new(1366.0, 724.0), 1.0),
            (Size::new(1080.0, 1880.0), 1.0),
        ] {
            assert!((zoom_for(full, true) - zoom).abs() < 0.001, "{full:?}");
            assert_eq!(zoom_for(full, false), 1.0);
        }
        let mut app = app();
        let full = Size::new(2304.0, 1252.0);
        let measured = |size, maximized, zoom| Message::Measured {
            size,
            maximized,
            zoom,
        };
        let _ = app.handle(measured(full, true, 1.0));
        let zoom = app.zoom;
        assert!(app.maximized && zoom > 1.4);
        assert_eq!(app.window, full / zoom);
        // From before: the window is still maximized.
        let _ = app.handle(measured(WINDOW_SIZE, false, 1.0));
        assert!(app.maximized && app.zoom == zoom);
        let _ = app.handle(measured(WINDOW_SIZE / zoom, false, zoom));
        assert!(!app.maximized && app.zoom == 1.0);
        assert!((app.window.width - WINDOW_SIZE.width).abs() < 0.01);
    }

    #[test]
    fn late_playlist_edit_reply_keeps_the_open_playlist_page() {
        use playlist_edit::Msg;
        let mut app = app();
        app.playlist_edit.open_rename("B");
        // The change on playlist A finishes after the user opened B.
        let _ = app.update(Message::PlaylistEdit(Msg::Done("A".into(), Ok(()))));
        let _ = app.update(Message::PlaylistEdit(Msg::Deleted("A".into(), Ok(()))));
        assert!(app.playlist_edit.rename_open("B"));
    }

    #[test]
    fn cover_goes_to_the_playlist_the_dialog_was_opened_for() {
        use playlist_edit::Msg;
        let mut app = app();
        app.stack.push(Entry {
            route: Route::Playlist("B".into()),
            offset: 0.0,
        });
        let _ = app.update(Message::PlaylistEdit(Msg::Cropped(
            Some("A".into()),
            Some(vec![1, 2, 3]),
        )));
        assert!(app.playlist_edit.busy("A"));
        assert!(!app.playlist_edit.busy("B"));
    }

    #[test]
    fn an_older_link_answer_does_not_replace_the_newest_link() {
        // notify() sleeps on a tokio timer, so the update needs a runtime.
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let _guard = runtime.enter();
        let mut app = app();
        let _ = app.update(Message::OpenLink("https://youtu.be/AAAAAAAAAAA".into()));
        let first = app.link_request;
        let _ = app.update(Message::OpenLink("https://youtu.be/BBBBBBBBBBB".into()));
        let songs = |id: &str| services::LinkTarget::Play(Arc::new(vec![song(id)]), 0);
        // The first link's answer arrives after the second was submitted.
        let _ = app.update(Message::LinkOpened(first, Ok(songs("A"))));
        assert!(!app.now_playing && app.player.song().is_none());
        let _ = app.update(Message::LinkOpened(app.link_request, Ok(songs("B"))));
        assert_eq!(
            app.player.song().map(|s| s.video_id.clone()).as_deref(),
            Some("B")
        );
        // A late failure of the first link shows nothing either.
        app.notice = None;
        let _ = app.update(Message::LinkOpened(first, Err("old".into())));
        assert!(app.notice.is_none());
    }

    #[test]
    fn history_selection_is_cleared_when_the_list_changes() {
        let mut app = app();
        let _ = app.update(Message::Navigate(Route::History));
        let rows = |ids: &[&str]| vec![("Today".to_owned(), ids.iter().map(|i| song(i)).collect())];
        app.feeds.history.set_remote(rows(&["a", "b", "c"]));
        // Row 2 is "c"; typing in the search box shifts the rows under it.
        let _ = app.update(Message::Pages(collections::Msg::Select(true)));
        let _ = app.update(Message::Pages(collections::Msg::Pick(2)));
        let _ = app.update(Message::Feeds(feeds::Msg::Query("Title c".into())));
        assert!(app.collections.picked.is_empty());
        // A late answer from YouTube Music replaces the rows too.
        let _ = app.update(Message::Pages(collections::Msg::Pick(0)));
        let _ = app.update(Message::Feeds(feeds::Msg::RemoteLoaded(
            0,
            Ok(rows(&["x", "y"])),
        )));
        assert!(app.collections.picked.is_empty());
    }

    #[test]
    fn a_second_save_click_waits_for_the_first_answer() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let _guard = runtime.enter();
        let mut app = app();
        app.session = Session::SignedIn(None);
        let route = Route::Podcast("P".into());
        app.stack.push(Entry {
            route: route.clone(),
            offset: 0.0,
        });
        let info = PodcastDetailInfo {
            browse_id: "P".into(),
            ..PodcastDetailInfo::default()
        };
        let detail = Detail::Podcast {
            info,
            songs: Arc::new(Vec::new()),
        };
        app.details
            .insert("podcast:P".into(), Load::Loaded(Arc::new(detail)));
        let _ = app.update(Message::Pages(collections::Msg::ToggleSaved));
        let _ = app.update(Message::Pages(collections::Msg::ToggleSaved));
        // The second click did not undo the first while its answer is out.
        assert_eq!(app.saved(&route), Some(true));
        // The first request fails: back to what the server has.
        let _ = app.update(Message::Pages(collections::Msg::Saved(
            "podcast:P".into(),
            true,
            Err("offline".into()),
        )));
        assert_eq!(app.saved(&route), Some(false));
    }

    #[test]
    fn held_space_toggles_play_once() {
        assert!(shortcut(key(keyboard::key::Named::Space, false)).is_some());
        assert!(shortcut(key(keyboard::key::Named::Space, true)).is_none());
    }

    #[test]
    fn late_artwork_of_a_skipped_song_keeps_the_current_cover() {
        let mut app = app();
        play(&mut app, "A");
        play(&mut app, "B");
        let artwork = || services::Artwork {
            image: iced::widget::image::Handle::from_rgba(1, 1, vec![0; 4]),
            colors: [[0.0; 3]; 2],
        };
        let _ = app.update(Message::Artwork("B".into(), Some(artwork())));
        let _ = app.update(Message::Artwork("A".into(), Some(artwork())));
        assert!(app.current_artwork().is_some());
    }

    #[test]
    fn only_a_saved_song_follows_a_lost_connection_or_three_failures() {
        let any = |_: &SongItem| true;
        let saved = |id: &str| id == "d";
        let new = || {
            let mut player = Player::default();
            player.queue.set(&["a", "b", "c", "d"].map(song), 0);
            player
        };
        assert_eq!(new().after_failure(true, any, saved), Some(3));
        let mut player = new();
        assert_eq!(player.after_failure(false, any, saved), Some(1));
        assert_eq!(player.after_failure(false, any, saved), Some(1));
        assert_eq!(player.after_failure(false, any, saved), Some(3), "third");
        assert_eq!(new().after_failure(true, any, |_| false), None);
        assert_eq!(new().after_failure(false, |_| false, saved), None);
    }

    #[test]
    fn a_failed_song_is_skipped_only_when_the_app_chose_it() {
        let mut app = app();
        let songs = Arc::new(["a", "b", "c"].map(song).to_vec());
        let failed = |app: &mut App, is_network| {
            let error = PlayError {
                message: "gone".into(),
                is_network,
            };
            let _ = app.update(Message::Resolved(app.player.request, Err(error)));
        };
        let _ = app.update(Message::PlayQueue(songs.clone(), 0));
        failed(&mut app, false);
        assert_eq!(app.player.queue.index, 0, "the user picked it");
        assert!(app.player.error.is_some());

        let _ = app.song_ended();
        failed(&mut app, false);
        assert_eq!(app.player.queue.index, 2, "b was skipped");
        // Nothing is saved, so nothing can follow a lost connection.
        let _ = app.update(Message::PlayQueue(songs, 0));
        failed(&mut app, true);
        assert_eq!(app.player.queue.index, 0);
        assert!(app.player.error.is_some());
    }

    #[test]
    fn a_failed_resolve_shows_the_error_and_a_stale_one_is_ignored() {
        let mut app = app();
        play(&mut app, "A");
        let stale = app.player.request;
        play(&mut app, "B");
        let _ = app.update(Message::Resolved(stale, Err(PlayError::song("old"))));
        assert!(app.player.starting && app.player.error.is_none());
        let _ = app.update(Message::Resolved(
            app.player.request,
            Err(PlayError::song("gone")),
        ));
        assert!(!app.player.starting);
        assert_eq!(app.player.error.as_deref(), Some("gone"));
        // Previous and Next at the ends of a one-song queue do nothing harmful.
        let _ = app.update(Message::Previous);
        let _ = app.update(Message::Next);
        assert_eq!(app.player.queue.index, 0);
    }

    /// The music moves here and away again: the device it leaves pauses only
    /// once the song has really started on the other one.
    #[tokio::test]
    async fn the_music_moves_between_devices() {
        use trop::devices::{Body, Event, Outbox, Reason, Song, Songs};

        let mut app = app();
        let code = trop::settings::woof_cloud::SyncCode::parse("7KQ2-M9XD-4FHT-0WCB").unwrap();
        let _ = app.update(Message::Sync(sync::Msg::CodeLoaded(Ok(Some(code.clone())))));
        let event = |event| Message::Devices(devices::Msg::Event(code.clone(), event));
        let (outbox, mut sent) = Outbox::new("me");
        let _ = app.update(event(Event::Connected(outbox)));
        let (phone, mut from_phone) = Outbox::new("phone");
        let mut say = |app: &mut App, body| {
            let id = phone.send(Some("me"), body);
            let message = from_phone.try_recv().unwrap();
            let _ = app.update(event(Event::Received(Box::new(message))));
            id
        };
        assert!(matches!(sent.try_recv().unwrap().body, Body::Hello { .. }));
        let Body::State(state) = sent.try_recv().unwrap().body else {
            panic!("no state was sent");
        };
        assert!(state.song.is_none());

        let songs = ["a", "b", "c"].map(|id| Song::from(&song(id))).to_vec();
        let queue = Songs {
            songs,
            index: 1,
            position: 42.0,
            shuffle: true,
            repeat: false,
        };
        let queue = |re: Option<&str>| Body::Queue {
            re: re.map(str::to_owned),
            songs: queue.clone(),
        };
        // An answer that nobody waits for any more starts nothing.
        say(&mut app, queue(Some("late")));
        assert!(app.player.song().is_none() && sent.try_recv().is_err());
        // If it fails, ends or takes too long, the other device goes on and
        // this one stays quiet. Both say so.
        let said = |sent: &mut tokio::sync::mpsc::UnboundedReceiver<_>| {
            let mut said = Vec::new();
            while let Ok(trop::devices::Message { body, .. }) = sent.try_recv() {
                said.push(body);
            }
            said
        };
        let failed = |re| Body::Failed {
            re,
            reason: Reason::Start,
        };
        let moved = say(&mut app, queue(None));
        let got = Body::Got {
            queue: moved.clone(),
        };
        assert!(said(&mut sent).contains(&got));
        app.player.error = Some("It can't play".into());
        let request = app.player.request;
        let _ = app.skip_failed(false);
        assert_eq!(app.player.song().unwrap().video_id, "b");
        let _ = app.update(Message::Noop);
        assert!(!app.devices.is_arriving() && !app.player.starting);
        assert!(app.player.request > request, "a late stream is dropped");
        assert!(app.notice.take().is_some());
        assert!(said(&mut sent).contains(&failed(moved)));
        app.player.error = None;
        let moved = say(&mut app, queue(None));
        let _ = app.confirm(Instant::now() + Duration::from_secs(24));
        assert!(!app.player.starts_paused && app.notice.is_none());
        let _ = app.confirm(Instant::now() + Duration::from_secs(25));
        assert!(app.player.starts_paused && app.notice.take().is_some());
        let _ = app.skip_failed(false);
        assert_eq!(app.player.song().unwrap().video_id, "b");
        let _ = app.update(Message::Noop);
        assert!(said(&mut sent).contains(&failed(moved)));
        // It ends while this device isn't connected.
        say(&mut app, queue(None));
        let _ = app.update(event(Event::Lost));
        (app.player.starting, app.player.state) = (false, PlayState::Playing);
        app.player.duration = 1.0;
        let _ = app.confirm(Instant::now());
        let _ = app.confirm(Instant::now() + Duration::from_secs(1));
        assert!(app.devices.is_arriving(), "it can still connect in time");
        let _ = app.stop_move();
        assert_eq!(app.player.song().unwrap().video_id, "b");
        assert!(!app.devices.is_arriving() && app.notice.take().is_some());
        let (outbox, mut sent) = Outbox::new("me");
        let _ = app.update(event(Event::Connected(outbox)));
        app.player.state = PlayState::Stopped;

        while sent.try_recv().is_ok() {}
        let moved = say(&mut app, queue(None));
        assert!(matches!(sent.try_recv().unwrap().body, Body::Got { .. }));
        assert_eq!(app.player.song().unwrap().video_id, "b");
        assert_eq!(app.player.resume_at, Some(42.0));
        assert!(app.player.starting && app.player.queue.is_shuffle_on);
        let Body::State(state) = sent.try_recv().unwrap().body else {
            panic!("no state was sent");
        };
        assert!(state.playing && state.position == 42.0);
        assert!(sent.try_recv().is_err(), "it hasn't started yet");
        // A stream that never played keeps its place, and one that did goes
        // on from there.
        let _ = app.recover(0.0);
        assert_eq!(app.player.resume_at, Some(42.0));
        app.player.failures.clear();
        let _ = app.recover(50.0);
        assert_eq!(app.player.resume_at, Some(50.0));
        app.player.starting = false;
        app.player.state = PlayState::Playing;
        (app.player.position, app.player.duration) = (42.0, 100.0);
        let _ = app.update(Message::Noop);
        std::thread::sleep(Duration::from_millis(600));
        let _ = app.update(Message::Noop);
        let mut answers = Vec::new();
        while let Ok(message) = sent.try_recv() {
            answers.push((message.to, message.body));
        }
        let playing = Body::Playing {
            queue: moved.clone(),
        };
        assert!(answers.contains(&(Some("phone".into()), playing.clone())));
        // It's said at once on a new connection, until the phone has paused.
        let (outbox, mut sent) = Outbox::new("me");
        let _ = app.update(event(Event::Connected(outbox)));
        assert!(said(&mut sent).contains(&playing));
        let _ = app.update(Message::Noop);
        assert!(!said(&mut sent).contains(&playing), "not all the time");
        say(&mut app, Body::Paused { queue: moved });
        let (outbox, mut sent) = Outbox::new("me");
        let _ = app.update(event(Event::Connected(outbox)));
        assert!(!said(&mut sent).contains(&playing));

        let take = say(&mut app, Body::Take {});
        let taken = sent.try_recv().unwrap();
        let Body::Queue { re, songs } = &taken.body else {
            panic!("no queue was sent");
        };
        assert_eq!(re.as_ref(), Some(&take));
        assert_eq!((songs.index, songs.songs.len()), (1, 3));
        // It hears of a failure only from the device that it sent it to.
        say(&mut app, failed("another".to_owned()));
        assert!(app.notice.is_none());
        say(&mut app, failed(taken.id.clone()));
        assert!(app.notice.take().is_some());
        // As the song loads again, pausing is remembered for when it's ready.
        // It happens once: someone may have pressed play since.
        app.player.starting = true;
        let queue = "another".to_owned();
        say(&mut app, Body::Playing { queue });
        assert!(!app.player.starts_paused);
        for pauses in [true, false] {
            while sent.try_recv().is_ok() {}
            app.player.starts_paused = false;
            let queue = taken.id.clone();
            say(&mut app, Body::Playing { queue });
            assert_eq!(app.player.starts_paused, pauses);
            let queue = taken.id.clone();
            assert!(said(&mut sent).contains(&Body::Paused { queue }));
        }
        // The next song may have started by itself. Another one was picked.
        for (index, pauses) in [(2, true), (0, false)] {
            app.player.queue.index = 1;
            while sent.try_recv().is_ok() {}
            say(&mut app, Body::Take {});
            let queue = sent.try_recv().unwrap().id;
            app.player.queue.index = index;
            app.player.starts_paused = false;
            say(&mut app, Body::Playing { queue });
            assert_eq!(app.player.starts_paused, pauses);
        }
        app.player.queue.index = 1;

        // Incognito stays here.
        app.settings.prefs.is_incognito = true;
        let re = say(&mut app, Body::Take {});
        let reason = Reason::Empty;
        let said = said(&mut sent);
        assert!(said.contains(&Body::Failed { re, reason }));
        let is_empty = |body: &Body| matches!(body, Body::State(state) if state.song.is_none() && !state.playing);
        assert!(said.iter().any(is_empty));
    }

    /// What plays here is saved once it has really played. Another device's
    /// session is offered while it isn't connected and nothing plays here.
    #[tokio::test]
    async fn the_last_session_goes_on_elsewhere() {
        use trop::devices::{Device, Event, Kind, Outbox, Songs, State};
        use trop::settings::saved_session::SavedSession;

        let mut app = app();
        let code = trop::settings::woof_cloud::SyncCode::parse("7KQ2-M9XD-4FHT-0WCB").unwrap();
        let _ = app.update(Message::Sync(sync::Msg::CodeLoaded(Ok(Some(code.clone())))));
        let synced = |at, session: Option<SavedSession>| {
            let session = Ok(session.map(Box::new));
            Message::Devices(devices::Msg::SessionSynced(code.clone(), at, session))
        };
        let _ = app.update(synced(None, None));
        app.player.queue.set(&[song("a"), song("b")], 0);
        let _ = app.update(Message::Noop);
        assert!(app.devices.unsaved().is_none(), "it hasn't played here");
        let _ = app.start();
        (app.player.starting, app.player.state) = (false, PlayState::Playing);
        (app.player.position, app.player.duration) = (10.0, 100.0);
        let _ = app.update(Message::Noop);
        let playing = app.devices.unsaved().unwrap().clone();
        assert_eq!((playing.queue.index, playing.queue.position), (0, 10.0));
        app.player.position = 20.0;
        let _ = app.update(Message::Noop);
        assert_eq!(app.devices.unsaved(), Some(&playing), "not all the time");
        app.player.state = PlayState::Paused;
        let _ = app.update(Message::Noop);
        let paused = app.devices.unsaved().unwrap().clone();
        assert_eq!(paused.queue.position, 20.0);
        // The older one's answer leaves the newer one to save.
        assert!(paused.at > playing.at);
        let _ = app.update(synced(Some(playing.at), Some(playing)));
        assert_eq!(app.devices.unsaved(), Some(&paused));
        let _ = app.update(synced(Some(paused.at), Some(paused.clone())));
        let _ = app.update(Message::Noop);
        assert!(app.devices.unsaved().is_none(), "nothing changed");

        let phone = Device {
            id: "phone".into(),
            name: "Woof Phone".into(),
            kind: Kind::Phone,
        };
        let songs = Songs {
            position: 42.0,
            ..paused.queue.clone()
        };
        let theirs = SavedSession::new(paused.at + 1, phone.clone(), songs);
        let _ = app.update(synced(None, Some(theirs.clone())));
        let now = Instant::now();
        let later = now + Duration::from_secs(20);
        assert!(app.offer(now).is_none(), "the others may still connect");
        assert_eq!(app.offer(later), Some(&theirs));
        app.player.state = PlayState::Playing;
        assert!(app.offer(later).is_none());
        app.player.state = PlayState::Paused;
        // It isn't offered while its device is connected, even without a song.
        let (phones, mut from_phone) = Outbox::new("phone");
        let event = |event| Message::Devices(devices::Msg::Event(code.clone(), event));
        let (outbox, _sent) = Outbox::new("me");
        let _ = app.update(event(Event::Connected(outbox)));
        for (body, offered) in [
            (
                trop::devices::Body::State(State {
                    device: phone,
                    song: None,
                    playing: false,
                    position: 0.0,
                    duration: 0.0,
                }),
                false,
            ),
            (trop::devices::Body::Bye {}, true),
        ] {
            phones.send(None, body);
            let message = Box::new(from_phone.try_recv().unwrap());
            let _ = app.update(event(Event::Received(message)));
            assert_eq!(app.offer(later).is_some(), offered);
        }
        // Closing it hides only that one.
        app.settings.prefs.hidden_session = theirs.at;
        assert!(app.offer(later).is_none());
        app.settings.prefs.hidden_session = 0;

        let _ = app.play_songs(theirs.queue);
        assert!(app.player.starting && app.offer(later).is_none());
        assert_eq!(app.player.resume_at, Some(42.0));
        (app.player.starting, app.player.state) = (false, PlayState::Playing);
        (app.player.position, app.player.duration) = (42.0, 100.0);
        let _ = app.update(Message::Noop);
        let mine = app.devices.unsaved().expect("it's this device's now");
        assert!(mine.at > theirs.at);
        // Incognito saves nothing.
        app.settings.prefs.is_incognito = true;
        let last = app.devices.unsaved().cloned();
        app.player.state = PlayState::Paused;
        let _ = app.update(Message::Noop);
        assert_eq!(app.devices.unsaved(), last.as_ref());
    }

    fn account_feed() -> services::HomeFeed {
        services::HomeFeed {
            has_page: true,
            has_more: true,
            ..services::HomeFeed::default()
        }
    }

    #[test]
    fn home_answers_from_before_a_sign_out_are_dropped() {
        let mut app = app();
        let old = app.services.home_generation();
        let _ = app.update(Message::SignOut);
        let _ = app.update(Message::SessionReady(false));
        assert!(matches!(app.home.feed, Load::Loading));
        let _ = app.update(Message::Home(home::Msg::Updated(old, account_feed())));
        let _ = app.update(Message::HomeLoaded(old, Ok(account_feed())));
        assert!(matches!(app.home.feed, Load::Loading));
        let _ = app.update(Message::HomeLoaded(
            app.services.home_generation(),
            Ok(account_feed()),
        ));
        assert!(matches!(app.home.feed, Load::Loaded(_)));
    }

    #[tokio::test]
    async fn rapid_pins_and_unpins_end_in_the_last_state() {
        let mut app = app();
        let pinned = song("p");
        for i in 0..20 {
            let _ = app.pin(pinned.clone(), i % 2 == 0);
        }
        // The 20th call unpinned it.
        assert!(app.home.pins.is_empty());
        let _ = app.pin(pinned.clone(), true);
        let _ = app.pin(pinned.clone(), true);
        // Pins are stamped to the millisecond.
        std::thread::sleep(Duration::from_millis(3));
        let _ = app.pin(song("q"), true);
        assert_eq!(
            app.home
                .pins
                .iter()
                .map(|s| &*s.video_id)
                .collect::<Vec<_>>(),
            ["q", "p"]
        );
        let _ = app.pin(pinned, false);
        let _ = app.pin(song("never-pinned"), false);
        assert_eq!(app.home.pins.len(), 1);
    }

    #[tokio::test]
    async fn a_show_without_episodes_says_so_and_plays_nothing() {
        let mut app = app();
        let _ = app.update(Message::Home(home::Msg::ShowLoaded(Ok(Arc::default()))));
        assert!(app.player.queue.songs.is_empty());
        assert!(app.notice.is_some());
    }

    #[test]
    fn sign_out_finishing_late_keeps_a_new_sign_in_open() {
        let mut app = app();
        app.session = Session::SignedIn(None);
        let _ = app.update(Message::SignOut);
        let _ = app.update(Message::SignIn);
        let _ = app.update(Message::SessionReady(false));
        assert!(matches!(app.session, Session::SigningIn));
        assert!(app.sign_in_error.is_none());
        let _ = app.update(Message::SignInDone(Err("No session".into())));
        assert!(matches!(app.session, Session::Guest));
        assert!(app.sign_in_error.is_some());
    }

    /// A song played under 5 s banks its play time only when the next song
    /// starts, after a new list may have replaced the queue.
    #[test]
    fn short_play_before_a_queue_switch_saves_the_song_title() {
        let mut app = app();
        play(&mut app, "A");
        let outgoing = app.player.tracked.clone();
        play(&mut app, "B");
        assert_eq!(app.player.tracked.as_ref().map(|s| &*s.video_id), Some("B"));
        let db = &app.services.db;
        let records = [PlayRecord::PlayTime {
            video_id: "A".into(),
            event: Default::default(),
            ms: 3000,
        }];
        save(db, outgoing.as_ref(), &records).unwrap();
        let top = db.fetch_top_songs(100).unwrap();
        assert_eq!(top[0].title, "Title A");
    }

    fn explore_data() -> Vec<ExploreSection> {
        use trop::networking::models::home_page::ExploreSectionKind;
        let mood = |t: &str| MoodItem::new(t, Some("p".into()), None);
        vec![
            ExploreSection::new(
                "Moods & genres",
                ExploreSectionKind::Moods,
                vec![],
                vec![mood("Pop"), mood("K-Pop"), mood("Chill"), mood("Rock")],
            ),
            ExploreSection::new(
                "New albums & singles",
                ExploreSectionKind::Cards,
                vec![],
                vec![],
            ),
            ExploreSection::new("", ExploreSectionKind::Moods, vec![], vec![mood("")]),
        ]
    }

    #[test]
    fn explore_family_chip_toggles_and_survives_rapid_clicks() {
        let mut app = app();
        app.explore = Some(Load::Loaded(explore_data()));
        app.stack[0].route = Route::Explore;
        for _ in 0..3 {
            let _ = app.update(Message::ExploreFamily(Some("Pop".into())));
        }
        assert_eq!(app.explore_family.as_deref(), Some("Pop"));
        let _ = app.update(Message::ExploreFamily(None));
        assert_eq!(app.explore_family, None);
        let _ = app.update(Message::ExploreFamily(Some("Nope".into())));
        let _ = app.view();
    }

    #[test]
    fn explore_path_returns_to_explore_with_the_family_and_no_way_back() {
        let mut app = app();
        app.explore = Some(Load::Loaded(explore_data()));
        let _ = app.update(Message::ExplorePath("Pop".into()));
        assert_eq!(app.stack.len(), 1);
        assert_eq!(*app.route(), Route::Explore);
        assert_eq!(app.explore_family.as_deref(), Some("Pop"));
        let _ = app.update(Message::Back);
        assert_eq!(*app.route(), Route::Explore);
        let _ = app.view();
    }
}
