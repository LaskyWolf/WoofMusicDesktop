//! WoofMusic Desktop: window, navigation, player and queue (see docs/MILESTONES.md).
// No console window behind the app on Windows.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod at_least;
mod backdrop;
mod bleed;
mod collections;
mod comments;
mod corners;
#[cfg(target_os = "linux")]
// Tests never write the real desktop entry, so its code is unused there.
#[cfg_attr(test, allow(dead_code))]
mod desktop_entry;
mod downloads;
mod equalizer;
mod fade;
mod feeds;
mod glass;
mod home;
mod integrations;
mod kinetic;
mod login;
mod looks;
mod lyrics;
mod marquee;
mod media_controls;
mod now_playing;
mod pages;
mod playlist_edit;
mod problems;
mod profile;
mod search;
mod services;
mod settings;
mod share_card;
mod shell;
mod skip_glyph;
mod slide;
mod song_menu;
mod speed_dial;
mod theme;
mod title_bar;
mod together;
mod transitions;
mod ui;
mod virtual_list;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::font::Weight;
use iced::widget::operation::{focus, scroll_to};
use iced::widget::{
    Space, button, column, container, mouse_area, opaque, row, scrollable, slider, stack, svg, text,
};
use iced::{
    Alignment, Background, Border, Color, Element, Length, Padding, Point, Size, Subscription,
    Task, keyboard, window,
};
use swiftytube::streaming::stream_cache::StreamCache;
use trop::audio::crossfade::{NowPlayingState, TransitionSettings};
use trop::audio::now_playing::{PlayerDefaults, Queue, SavedQueue};
use trop::audio::playback_speed::PlaybackSpeed;
use trop::audio::player_controller::player_controller::State as PlayState;
use trop::audio::sleep_timer::SleepTimer;
use trop::audio::sponsor_block::{Segment, SponsorBlock};
use trop::database::entities::playlist_entity::PlaylistEntity;
use trop::detail::detail_models::{
    AlbumDetailInfo, ArtistDetailInfo, PlaylistDetailInfo, PodcastDetailInfo,
};
use trop::networking::models::home_page::{ExploreSection, MoodItem};
use trop::networking::models::yt_item::{SongItem, YTItem};
use trop::playback::episode_playback_store::{self, EpisodePlaybackStore};
use trop::services::personalization_service::RadioOptions;

use pages::LibraryFilter;
use services::{Artwork, Library, Lyrics, Services};
use swiftytube::auth::account_info::AccountInfo;
use swiftytube::auth::profile_storage::Registry;
use transitions::Transitions;
use trop::playback::playback_state_service::{PlayRecord, PlaybackStateService};
use trop::playback::youtube_history_report::YouTubeHistoryReport;

pub(crate) const APP_ID: &str = "com.laskywolf.woofmusic";

/// Rows past this many get no cover download until long lists are virtualized.
pub(crate) const MAX_ROW_COVERS: usize = 300;

/// Previous restarts the song instead once it has played this long, in seconds.
const RESTART_AFTER: f64 = 3.0;

/// Tall enough for Home's Quick Picks to show whole above the player bar.
const WINDOW_SIZE: Size = Size::new(1280.0, 840.0);
/// How far past the title (and Home's chips) the page fades back in.
const FADE_PAST: f32 = 16.0;

pub fn main() -> iced::Result {
    match std::env::args().nth(1).as_deref() {
        Some("--login") => login::run(false),
        Some("--refresh") => login::run(true),
        _ => {}
    }
    // RUST_LOG=info shows the player's and the crossfade's log.
    problems::init();
    iced::application(App::new, App::update, App::view)
        .title("WoofMusic")
        .subscription(App::subscription)
        .font(include_bytes!("../assets/InterVariable.ttf").as_slice())
        .default_font(theme::FONT)
        .style(|_, _| iced::theme::Style {
            background_color: backdrop::color(),
            text_color: theme::text(),
        })
        .window(window::Settings {
            size: dev_size().unwrap_or(WINDOW_SIZE),
            min_size: Some(Size::new(880.0, 560.0)),
            decorations: false,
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

/// A page the app can show. Sidebar tabs start a new stack; the others push.
#[derive(Debug, Clone, PartialEq)]
pub enum Route {
    Home,
    Explore,
    Search,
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
    /// Swift `SettingsView`: the account, then the settings' categories.
    Settings,
    /// One category of the settings.
    SettingsTab(settings::Tab),
    Equalizer,
    /// Plays from this app and YouTube Music's own history.
    History,
    /// New releases from followed artists.
    Activity,
    /// The account, Woof Recap and badges.
    Profile,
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
            | Route::Explore
            | Route::Search
            | Route::Settings
            | Route::SettingsTab(_)
            | Route::Equalizer
            | Route::History
            | Route::Activity
            | Route::Profile => None,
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
                        .iter()
                        .filter_map(|i| i.thumbnail_url().map(str::to_owned)),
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
    /// When the profile popup under the account badge opened; `None` while closed.
    /// When the bar last started growing into the full player, or shrinking back.
    morph: Option<Instant>,
    /// When the sidebar last started folding or unfolding.
    fold: Option<Instant>,
    /// Where the sidebar's tab platter set off from (a tab's index) and when.
    nav_slide: Option<(f32, Instant)>,
    /// The speed dial under the player's timeline, opening or closing.
    speed_dial: Option<speed_dial::Dial>,
    /// When the search button grew into the field; `None` while it is a button.
    search_open: Option<Instant>,
    /// When the search field last started shrinking back into its button.
    search_closed: Option<Instant>,
    maximized: bool,
    /// Never empty: the last entry is the page on screen.
    stack: Vec<Entry>,
    home: home::Home,
    /// `None` until Explore is first opened.
    explore: Option<Load<Vec<ExploreSection>>>,
    /// The family chip chosen on Explore.
    explore_family: Option<String>,
    details: HashMap<String, Load<Arc<Detail>>>,
    search: search::State,
    covers: ui::Covers,
    /// `None` until Library first opens; reloaded each time it opens.
    library: Option<Load<Library>>,
    library_filter: Option<LibraryFilter>,
    /// A library sync is running.
    syncing: bool,
    player: Player,
    /// Now Playing covers the page.
    now_playing: bool,
    queue_open: bool,
    /// The comments panel at the right edge, in the queue's place.
    comments: comments::Comments,
    /// Now Playing splits into the cover and the lyrics.
    lyrics_open: bool,
    /// The current song's lyrics, with its video id; fetched as each song starts.
    lyrics: Option<(String, Load<Arc<Lyrics>>)>,
    queue_list: virtual_list::State,
    queue_drag: Option<now_playing::QueueDrag>,
    /// The current song's large cover and colours, with its video id.
    artwork: Option<(String, Artwork)>,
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
    /// Why the last sign-in did not finish, under the sign-in button.
    sign_in_error: Option<&'static str>,
    /// The cookie-paste fallback's field.
    cookie_header: String,
    downloads: downloads::Downloads,
    settings: settings::State,
    /// The open song menu.
    menu: Option<song_menu::Menu>,
    /// Where the last right-click was, in the window: the song menu opens there.
    right_click: Point,
    /// Where the last left press was, in the window.
    press: Point,
    /// The menu under the account badge is open.
    window: Size,
    /// The account's liked songs (Swift `LikeStore`).
    liked: HashSet<String>,
    /// A short message above the player bar, with its id so a newer one is not cleared early.
    notice: Option<(u64, String)>,
    /// Repeat, volume, equalizer and podcast speed, as saved.
    defaults: PlayerDefaults,
    speed: PlaybackSpeed,
    sleep: SleepTimer,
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
}

pub enum Session {
    Guest,
    /// The login window is open, or pasted cookies are being checked.
    SigningIn,
    /// The account's name and photo, `None` while they load.
    SignedIn(Option<Result<AccountInfo, String>>),
}

/// The queue and what the player bar shows.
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
    /// The song `plays` counts. Its play time is saved after the queue may
    /// already hold other songs, so the row is named from here.
    tracked: Option<SongItem>,
}

impl Player {
    fn song(&self) -> Option<&SongItem> {
        self.queue.song()
    }

    fn has_next(&self) -> bool {
        self.queue.has_next()
    }
}

enum Load<T> {
    Loading,
    Loaded(T),
    Failed(String),
}

#[derive(Debug, Clone)]
pub enum Message {
    TitleBar(title_bar::Message),
    Resized(Size),
    /// The desktop switched between light and dark.
    SystemTheme(iced::theme::Mode),
    Maximized(bool),
    /// Push a page.
    Navigate(Route),
    /// The artist a song menu looked up by name, and the page it was asked from.
    ArtistFound(Route, String),
    /// An artist's page, looked up by name when the song carries no id.
    OpenArtist(trop::networking::models::yt_item::YTArtist),
    /// A sidebar tab: start over from that page.
    Tab(Route),
    /// Show the sidebar's icons only, or all of it.
    FoldSidebar,
    /// Typed in the search field: opens Search.
    SearchFor(String),
    FocusSearch,
    /// The search button grows into the field, or the field shrinks back.
    OpenSearch,
    CloseSearch,
    /// Opens or closes the speed dial, from the player's speed chip.
    SpeedDial(bool),
    /// From the speed dial: clamped to 0.5...3 and snapped to 0.05.
    SetSpeed(f64),
    Back,
    PageScrolled(f32),
    LibraryLoaded(Result<Library, String>),
    Synced,
    /// A filter chip: shows only that section, or everything again.
    LibraryFilter(LibraryFilter),
    /// YouTube's Home page is in, or failed with nothing to show.
    HomeLoaded(u64, Result<services::HomeFeed, String>),
    Home(home::Msg),
    ExploreLoaded(Result<Vec<ExploreSection>, String>),
    DetailLoaded(String, Result<Arc<Detail>, String>),
    Search(search::Msg),
    /// A music link from the search box or the command line.
    OpenLink(String),
    LinkOpened(u64, Result<services::LinkTarget, String>),
    /// Reload the page on screen after a failure.
    Retry,
    Cover(String, Option<iced::widget::image::Handle>),
    /// Play `songs` from `index` on.
    PlayQueue(Arc<Vec<SongItem>>, usize),
    Resolved(u64, Result<(String, Option<f64>), String>),
    TogglePlay,
    Next,
    Previous,
    /// The seek slider moved; the song jumps there on release (`Seek`).
    Seeking(f64),
    Seek,
    Tick,
    Artwork(String, Option<Artwork>),
    ToggleNowPlaying,
    ToggleQueue,
    ToggleLyrics,
    ToggleComments,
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
    CopyLine(String),
    QueueScrolled(scrollable::Viewport),
    /// The grip of this queue song was pressed.
    QueueDrag(usize),
    /// The cursor moved to this height in the queue list during a drag.
    QueueDragMove(f32),
    /// The mouse button came up: the dragged song lands.
    QueueDrop,
    /// Escape: close the queue, then Now Playing.
    Dismiss,
    Snapshot(window::Screenshot),
    SignIn,
    CookieInput(String),
    ImportCookies,
    SignOut,
    /// The session at start, after sign-out, or once a sign-in finished: signed in or not.
    SessionReady(bool),
    /// The account photo's most vibrant colour, for the background wash.
    ProfileTint(Option<[f64; 3]>),
    /// The login window or the pasted cookies answered. Only this ends `SigningIn`.
    SignInDone(bool),
    Account(Result<AccountInfo, String>),
    /// `profiles.json` changed: read it again.
    ProfilesChanged,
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
    /// The Settings page and the player bar's Copy song link.
    Settings(settings::Message),
    /// The lyrics options menu, karaoke and the share card.
    Lyrics(lyrics::Message),
    /// A Playback setting changed: transitions use it from the next song.
    Transitions(TransitionSettings),
    /// Sent by `song_menu::root` before the song under the cursor sends `SongMenu`.
    RightClickAt(Point),
    /// Sent by `song_menu::root` on a left press: a submenu opens over it.
    PressAt(Point),
    /// Opens the song menu; the index is the song's place in the queue panel.
    SongMenu(Box<SongItem>, Option<usize>),
    /// The player bar's More button: the menu of the playing song.
    MoreMenu,
    MenuAction(song_menu::Action),
    CloseMenu,
    MenuPlaylists(Vec<PlaylistEntity>),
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
    AddedToPlaylist(String, Result<(), String>),
    ClearNotice(u64),
    /// Shows a sentence above the player bar.
    Notify(String),
    Shuffle,
    Repeat,
    Equalizer(equalizer::Msg),
    /// SponsorBlock's segments for a song.
    Segments(String, Vec<Segment>),
    SkipNonMusic(bool),
    /// The History and Activity pages.
    Feeds(feeds::Msg),
    Profile(profile::Msg),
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
            morph: None,
            fold: None,
            nav_slide: None,
            speed_dial: None,
            search_open: None,
            search_closed: None,
            services: services.clone(),
            maximized: false,
            stack,
            home: home::Home::default(),
            explore: None,
            // Dev aid: WOOF_FAMILY=Pop opens Explore with that family chosen.
            explore_family: std::env::var("WOOF_FAMILY").ok(),
            details: HashMap::new(),
            search: search::State::default(),
            covers: HashMap::new(),
            library: None,
            library_filter: None,
            syncing: false,
            player: Player::default(),
            // Dev aids: WOOF_NOW_PLAYING=1 and WOOF_QUEUE=1 open them once a song plays.
            now_playing: std::env::var("WOOF_NOW_PLAYING").is_ok(),
            queue_open: std::env::var("WOOF_QUEUE").is_ok(),
            // Dev aid: WOOF_LYRICS=1 opens Now Playing on the lyrics.
            lyrics_open: std::env::var("WOOF_LYRICS").is_ok(),
            lyrics: None,
            queue_list: virtual_list::State::default(),
            queue_drag: None,
            artwork: None,
            plays: PlaybackStateService::default(),
            report: None,
            feeds: feeds::Feeds::default(),
            profile: profile::Profile::default(),
            studio: None,
            together: together::Room::default(),
            // Dev aid: WOOF_COMMENTS=1 opens the comments panel.
            comments: comments::Comments::default(),
            transitions: services
                .player
                .clone()
                .map(|player| Transitions::new(player, transition_settings())),
            // Dev aid: WOOF_SIGNED_IN=1 shows the signed-in pages without a session.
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
            settings,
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
        // Dev aid: WOOF_COMMENTS=1 opens the comments panel.
        app.comments.open = std::env::var("WOOF_COMMENTS").is_ok();
        // Dev aid: WOOF_LOOK=cover|bloom|sleep starts that player look.
        match std::env::var("WOOF_LOOK").as_deref() {
            Ok("cover") => app.looks.open_cover(),
            Ok("bloom") => app.looks.bloom_start(Instant::now()),
            Ok("sleep") => app.looks.slept(Instant::now(), "Sweet dreams"),
            _ => {}
        }
        app.speed.podcast_rate = app.defaults.podcast_speed;
        if let Some(player) = &services.player {
            player.set_volume(app.defaults.volume);
            player.set_equalizer(app.defaults.equalizer());
        }
        // Dev aid: WOOF_SEARCH=query searches at start.
        let search = match std::env::var("WOOF_SEARCH") {
            Ok(query) => {
                app.search.query = query;
                Task::done(Message::Search(search::Msg::Submit))
            }
            Err(_) => {
                launch_link().map_or(Task::none(), |link| Task::done(Message::OpenLink(link)))
            }
        };
        let enter = app.enter();
        let restored = app.song_changed();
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
                Task::perform(services.restore(), Message::SessionReady),
                enter,
                restored,
                search,
                scroll,
                snapshot_task(),
                media_controls::attach(),
                saved,
                settings::load(),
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
        task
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
            Message::TitleBar(message) => title_bar::update(message),
            Message::SystemTheme(mode) => {
                theme::set_system(mode);
                Task::none()
            }
            Message::Resized(size) => {
                self.window = size;
                window::latest()
                    .and_then(window::is_maximized)
                    .map(Message::Maximized)
            }
            Message::RightClickAt(at) => {
                self.right_click = at;
                Task::none()
            }
            Message::PressAt(at) => {
                self.press = at;
                Task::none()
            }
            Message::SongMenu(song, queue_index) => {
                self.menu = Some(song_menu::Menu {
                    song: *song,
                    at: self.right_click,
                    queue_index,
                    page: song_menu::Page::Actions,
                    opened_at: self.right_click,
                });
                Task::none()
            }
            Message::SpeedDial(open) => {
                self.speed_dial = Some(speed_dial::Dial::new(open));
                Task::none()
            }
            Message::SetSpeed(rate) => {
                // A mix sets the speed itself: end it first, like a seek (Swift `setSpeed`).
                let finished = self.finish_transition();
                if let Some(rate) = self.speed.set(rate)
                    && let Some(player) = &self.services.player
                {
                    player.set_speed(rate);
                }
                Task::batch([finished, self.save_defaults()])
            }
            Message::MoreMenu => {
                if let Some(song) = self.player.song() {
                    // Under the player panel's title row.
                    let panel = self.panel_rect();
                    let at = Point::new(
                        self.window.width - theme::INSET,
                        panel.y + panel.height * 0.62,
                    );
                    self.menu = Some(song_menu::Menu {
                        song: song.clone(),
                        at,
                        queue_index: None,
                        page: song_menu::Page::Actions,
                        opened_at: at,
                    });
                }
                Task::none()
            }
            Message::CloseMenu => {
                self.menu = None;
                Task::none()
            }
            Message::MenuAction(action) => self.menu_action(action),
            Message::Noop => Task::none(),
            Message::MenuDetails(id, details) => {
                if let Some(menu) = &mut self.menu
                    && menu.song.video_id == id
                    && matches!(menu.page, song_menu::Page::Details(None))
                {
                    menu.page = song_menu::Page::Details(Some(details));
                }
                Task::none()
            }
            Message::MenuPlaylists(list) => {
                if let Some(menu) = &mut self.menu
                    && matches!(menu.page, song_menu::Page::Playlists(None))
                {
                    menu.page = song_menu::Page::Playlists(Some(list));
                }
                Task::none()
            }
            Message::Likes(liked) => {
                self.liked = liked;
                Task::none()
            }
            Message::Like(song, liked) => self.like(*song, liked),
            Message::Liked(song, liked, result) => match result {
                Ok(()) => {
                    // Liked Songs reads the database: open it fresh.
                    self.details.remove("liked");
                    Task::none()
                }
                Err(error) => {
                    log::warn!("Like failed: {error}");
                    if liked {
                        self.liked.remove(&song.video_id);
                    } else {
                        self.liked.insert(song.video_id.clone());
                    }
                    self.notify(if liked {
                        "Could not like the song."
                    } else {
                        "Could not remove the like."
                    })
                }
            },
            Message::Radio(video_id, result) => self.radio_loaded(video_id, result),
            Message::AutoplayRadio(video_id, result) => {
                let still_here = self
                    .player
                    .song()
                    .is_some_and(|song| song.video_id == video_id)
                    && self.player.state == PlayState::Stopped;
                let Ok((songs, _)) = result else {
                    return Task::none();
                };
                // A radio starts with the song it is built from, which just ended.
                let songs: Vec<SongItem> = songs
                    .into_iter()
                    .filter(|song| song.video_id != video_id)
                    .collect();
                if !still_here || songs.is_empty() {
                    return Task::none();
                }
                self.player.queue.set(&songs, 0);
                self.start()
            }
            Message::AddedToPlaylist(name, result) => match result {
                Ok(()) => {
                    self.details.clear();
                    // The Library lists a new playlist and the new song count.
                    Task::batch([
                        self.notify(&format!("Added to {name}")),
                        Task::perform(self.services.clone().load_library(), Message::LibraryLoaded),
                    ])
                }
                Err(error) => {
                    log::warn!("Add to playlist failed: {error}");
                    self.notify(&format!("Could not add to {name}."))
                }
            },
            Message::ClearNotice(id) => {
                if self.notice.as_ref().is_some_and(|(shown, _)| *shown == id) {
                    self.notice = None;
                }
                Task::none()
            }
            Message::Shuffle => {
                if self.player.queue.is_shuffle_on {
                    self.player.queue.unshuffle();
                } else {
                    self.player.queue.shuffle();
                }
                Task::none()
            }
            Message::Repeat => {
                self.player.queue.is_repeat_on = !self.player.queue.is_repeat_on;
                self.save_defaults()
            }
            Message::Equalizer(msg) => {
                if !equalizer::update(&mut self.defaults, msg) {
                    return Task::none();
                }
                if let Some(player) = &self.services.player {
                    player.set_equalizer(self.defaults.equalizer());
                }
                self.save_defaults()
            }
            Message::Segments(video_id, segments) => {
                self.sponsor.found(&video_id, segments);
                Task::none()
            }
            Message::SkipNonMusic(on) => {
                self.defaults.skip_non_music = on;
                self.save_defaults()
            }
            Message::Maximized(maximized) => {
                self.maximized = maximized;
                backdrop::shape(self.window, maximized);
                Task::none()
            }
            Message::FoldSidebar => {
                self.defaults.sidebar_folded = !self.defaults.sidebar_folded;
                self.fold = Some(Instant::now());
                self.save_defaults()
            }
            Message::SearchFor(query) => {
                let open = if *self.route() == Route::Search {
                    Task::none()
                } else {
                    self.update(Message::Navigate(Route::Search))
                };
                Task::batch([
                    open,
                    self.update(Message::Search(search::Msg::Input(query))),
                ])
            }
            Message::FocusSearch | Message::OpenSearch => {
                self.search_closed = None;
                self.search_open.get_or_insert_with(Instant::now);
                focus(search::INPUT)
            }
            Message::CloseSearch => {
                self.close_search_field();
                if *self.route() == Route::Search {
                    return self.update(Message::Back);
                }
                Task::none()
            }
            Message::Navigate(route) => {
                // A link in Now Playing (artist, album) opens over the page below.
                let closed = self.close_now_playing();
                if *self.route() == route {
                    return closed;
                }
                self.stack.push(Entry { route, offset: 0.0 });
                Task::batch([self.enter(), scroll_page_to(0.0)])
            }
            // A slow lookup doesn't pull the user off a page they opened meanwhile.
            Message::ArtistFound(from, id) if *self.route() == from => {
                self.update(Message::Navigate(Route::Artist(id)))
            }
            Message::ArtistFound(..) => Task::none(),
            Message::OpenArtist(artist) => match artist.id {
                Some(id) => self.update(Message::Navigate(Route::Artist(id))),
                None => {
                    let from = self.route().clone();
                    Task::perform(
                        self.services.clone().artist_id_by_name(artist.name),
                        move |id| id.map_or(Message::Noop, |id| Message::ArtistFound(from, id)),
                    )
                }
            },
            Message::Tab(route) => {
                // The platter slides from wherever it is, mid-slide too.
                self.nav_slide = self.nav_platter().map(|from| (from, Instant::now()));
                self.now_playing = false;
                self.stack = vec![Entry { route, offset: 0.0 }];
                Task::batch([self.enter(), scroll_page_to(0.0)])
            }
            Message::Back => {
                if self.now_playing {
                    return self.close_now_playing();
                }
                if self.stack.len() < 2 {
                    return Task::none();
                }
                self.stack.pop();
                let offset = self.stack.last().map_or(0.0, |entry| entry.offset);
                Task::batch([self.enter(), scroll_page_to(offset)])
            }
            Message::PageScrolled(offset) => {
                self.page_moved(offset);
                Task::none()
            }
            Message::SignIn => {
                self.session = Session::SigningIn;
                self.sign_in_error = None;
                Task::perform(self.services.clone().sign_in(), Message::SignInDone)
            }
            Message::CookieInput(header) => {
                self.cookie_header = header;
                Task::none()
            }
            Message::ImportCookies => {
                if self.cookie_header.trim().is_empty()
                    || matches!(self.session, Session::SigningIn)
                {
                    return Task::none();
                }
                self.session = Session::SigningIn;
                self.sign_in_error = None;
                Task::perform(
                    self.services
                        .clone()
                        .import_cookies(self.cookie_header.clone()),
                    Message::SignInDone,
                )
            }
            Message::SignOut => {
                if self.profiles.profiles.len() > 1 && self.changing_account() {
                    return self.notify("Accounts can't change while songs are downloading.");
                }
                self.session = Session::Guest;
                Task::perform(self.services.clone().sign_out_profile(), Message::SignedOut)
            }
            Message::SignedOut(true) => restart(),
            Message::SignedOut(false) => {
                self.profiles = Registry::load();
                self.update(Message::SessionReady(false))
            }
            Message::Notify(text) => self.notify(&text),
            Message::ProfilesChanged => {
                self.profiles = Registry::load();
                self.fetch_covers(
                    self.profiles
                        .profiles
                        .iter()
                        .filter_map(|p| p.thumbnail_url.clone())
                        .collect::<Vec<_>>(),
                )
            }
            Message::AddAccount => {
                if self.changing_account() {
                    return Task::none();
                }
                self.switching = true;
                Task::perform(self.services.clone().add_account(), Message::AccountAdded)
            }
            Message::AccountAdded(result) => {
                self.switching = false;
                match result {
                    Ok(true) => restart(),
                    Ok(false) => Task::batch([
                        self.update(Message::SessionReady(true)),
                        self.update(Message::ProfilesChanged),
                    ]),
                    Err(problem) => self.notify(&problem),
                }
            }
            Message::SwitchProfile(id) => {
                if self.switching || !self.services.downloads.downloads().is_empty() {
                    return self.notify("Accounts can't change while songs are downloading.");
                }
                self.switching = true;
                Task::perform(
                    self.services.clone().switch_profile(id),
                    Message::ProfileSwitched,
                )
            }
            Message::ProfileSwitched(result) => {
                self.switching = false;
                match result {
                    Ok(()) => restart(),
                    Err(problem) => self.notify(&problem),
                }
            }
            Message::SignInDone(true) => self.update(Message::SessionReady(true)),
            Message::SignInDone(false) => {
                if matches!(self.session, Session::SigningIn) {
                    self.session = Session::Guest;
                    self.sign_in_error = Some(
                        "Sign-in did not finish. Try again, or paste a Cookie header that has SAPISID.",
                    );
                }
                Task::none()
            }
            Message::SessionReady(signed_in) => {
                let account = if signed_in {
                    self.session = Session::SignedIn(None);
                    self.cookie_header.clear();
                    Task::perform(self.services.clone().account(), Message::Account)
                } else {
                    Task::none()
                };
                // Home and private playlists differ per account: load them again.
                self.home.feed = Load::Loading;
                self.details.clear();
                self.library = None;
                self.feeds.reset();
                let sync = if signed_in {
                    Task::batch([
                        self.sync(),
                        Task::perform(self.services.clone().load_library(), Message::LibraryLoaded),
                    ])
                } else if std::env::var("WOOF_SIGNED_IN").is_ok() {
                    // Dev aid: the sidebar shows the saved library without a session.
                    Task::perform(self.services.clone().load_library(), Message::LibraryLoaded)
                } else {
                    Task::none()
                };
                // Loaded at start, so the sidebar can count new releases (Swift `ActivityNotifier`).
                let activity = if signed_in {
                    self.feeds.refresh_activity(&self.services)
                } else {
                    Task::none()
                };
                Task::batch([
                    load_home(&self.services),
                    self.enter(),
                    account,
                    sync,
                    self.load_likes(),
                    activity,
                ])
            }
            Message::Download(message) => self.update_download(message),
            Message::PlaylistEdit(message) => self.update_playlist_edit(message),
            Message::Pages(message) => self.update_collections(message),
            Message::Account(result) => {
                if !matches!(self.session, Session::SignedIn(_)) {
                    return Task::none();
                }
                let photo = result
                    .as_ref()
                    .ok()
                    .and_then(|info| info.thumbnail_url.clone());
                let remember = match &result {
                    Ok(info) => {
                        Task::perform(self.services.clone().remember_profile(info.clone()), |()| {
                            Message::ProfilesChanged
                        })
                    }
                    Err(_) => Task::none(),
                };
                self.session = Session::SignedIn(Some(result));
                let tint = match photo.clone() {
                    Some(url) => Task::perform(self.services.clone().artwork(url), |art| {
                        Message::ProfileTint(art.map(|art| art.colors[0]))
                    }),
                    None => Task::none(),
                };
                Task::batch([self.fetch_covers(photo), remember, tint])
            }
            Message::ProfileTint(rgb) => {
                theme::set_tint(rgb.map(|[r, g, b]| Color::from_rgb(r as f32, g as f32, b as f32)));
                Task::none()
            }
            Message::LibraryLoaded(result) => {
                let covers = match &result {
                    Ok(library) => self.fetch_covers(library.cover_urls()),
                    Err(_) => Task::none(),
                };
                self.library = Some(loaded(result));
                covers
            }
            Message::Synced => {
                self.syncing = false;
                // Liked Songs and My Top 100 read the database: open them fresh.
                self.details.remove("liked");
                self.details.remove("top100");
                // Only the data: `enter` would start another sync. The sidebar lists it.
                let library =
                    Task::perform(self.services.clone().load_library(), Message::LibraryLoaded);
                Task::batch([library, self.load_likes(), self.refresh_collections()])
            }
            Message::LibraryFilter(filter) => {
                self.library_filter = (self.library_filter != Some(filter)).then_some(filter);
                scroll_page_to(0.0)
            }
            Message::HomeLoaded(load, _) if load != self.services.home_generation() => Task::none(),
            Message::HomeLoaded(_, Ok(feed)) => {
                // Dev aid: WOOF_PLAY=1 plays the first Home section with songs
                // (with WOOF_SEARCH, the first songs found instead).
                let autoplay = dev_autoplay(false).then(|| {
                    feed.sections
                        .iter()
                        .map(|section| ui::songs_of(section.items()))
                        .find(|songs| !songs.is_empty())
                });
                let covers = self.show_home(feed);
                match autoplay.flatten() {
                    Some(songs) => Task::batch([covers, self.play(songs, 0)]),
                    None => covers,
                }
            }
            Message::HomeLoaded(_, Err(error)) => {
                // A failed reload keeps the page on screen (the saved one at launch).
                if !matches!(self.home.feed, Load::Loaded(_)) {
                    self.home.feed = Load::Failed(error);
                }
                Task::none()
            }
            Message::Home(msg) => self.update_home(msg),
            Message::ExploreLoaded(result) => {
                let covers = match &result {
                    Ok(sections) => self.fetch_covers(explore_covers(sections)),
                    Err(_) => Task::none(),
                };
                self.explore = Some(loaded(result));
                covers
            }
            Message::DetailLoaded(key, result) => {
                let (covers, album) = match &result {
                    Ok(detail) => (
                        self.fetch_covers(detail.cover_urls()),
                        Task::batch([self.album_seen(detail), self.podcast_seen(detail)]),
                    ),
                    Err(_) => (Task::none(), Task::none()),
                };
                self.details.insert(key, loaded(result));
                Task::batch([covers, album])
            }
            Message::Search(msg) => self.search.update(msg, &self.services, &mut self.settings),
            Message::Retry => {
                match self.route().clone() {
                    Route::Home => self.home.feed = Load::Loading,
                    Route::Explore => self.explore = None,
                    route => {
                        if let Some(key) = route.key() {
                            self.details.remove(&key);
                        }
                    }
                }
                match self.route() {
                    Route::Home => load_home(&self.services),
                    _ => self.enter(),
                }
            }
            Message::Cover(url, handle) => {
                if let Some(handle) = handle {
                    self.covers.insert(url, handle);
                }
                Task::none()
            }
            Message::PlayQueue(songs, index) => self.play(songs, index),
            Message::OpenLink(link) => {
                self.link_request += 1;
                let request = self.link_request;
                Task::batch([
                    self.notify("Opening link…"),
                    Task::perform(self.services.clone().open_link(link), move |result| {
                        Message::LinkOpened(request, result)
                    }),
                ])
            }
            Message::LinkOpened(request, _) if request != self.link_request => Task::none(),
            Message::LinkOpened(_, Ok(services::LinkTarget::Route(route))) => {
                self.queue_open = false;
                self.now_playing = false;
                self.update(Message::Navigate(route))
            }
            Message::LinkOpened(_, Ok(services::LinkTarget::Play(songs, index))) => {
                self.now_playing = true;
                self.play(songs, index)
            }
            Message::LinkOpened(_, Err(problem)) => self.notify(&problem),
            Message::Resolved(request, result) => {
                if request != self.player.request {
                    return Task::none();
                }
                self.player.starting = false;
                let video_id = self.player.song().map(|song| song.video_id.clone());
                self.player.error = match (result, &self.services.player) {
                    (Err(error), player) => {
                        // The previous song would go on playing under the new title.
                        if let Some(player) = player {
                            player.stop();
                        }
                        Some(error)
                    }
                    (Ok(_), None) => Some("The audio player (libmpv) did not start.".to_owned()),
                    (Ok((url, loudness)), Some(player)) => {
                        if let Some(song) = self.player.queue.song() {
                            player.set_speed(self.speed.select(&song.video_id, is_episode(song)));
                        }
                        let error = player
                            .play(
                                &url,
                                video_id.as_deref(),
                                self.player.resume_at.take(),
                                loudness,
                            )
                            .err()
                            .map(|error| error.to_string());
                        // A Listen Together guest waits for the room to say play.
                        if video_id
                            .as_deref()
                            .is_some_and(|id| self.together.holds(id))
                        {
                            player.set_paused(true);
                        }
                        error
                    }
                };
                self.read_player();
                let menu = dev_menu();
                Task::batch([self.dev_download(), menu])
            }
            Message::TogglePlay => {
                // A queue restored at launch has nothing loaded yet.
                if self.player.state == PlayState::Stopped
                    && self.player.song().is_some()
                    && !self.player.starting
                {
                    return self.start();
                }
                // A pause cuts a running crossfade short.
                let finished = self.finish_transition();
                if let Some(player) = &self.services.player {
                    player.toggle_play_pause();
                }
                self.read_player();
                finished
            }
            Message::Next => {
                self.skip.start(false);
                self.next()
            }
            Message::FullscreenCover(open) => {
                if open {
                    self.looks.open_cover();
                } else {
                    self.looks.cover = None;
                }
                Task::none()
            }
            Message::LooksFrame(_) => Task::none(),
            Message::ExploreFamily(family) => {
                self.explore_family = family;
                Task::none()
            }
            Message::ExplorePath(family) => {
                self.explore_family = Some(family);
                self.update(Message::Tab(Route::Explore))
            }
            Message::ChangePicture => {
                // The app cannot change it through an API: Studio does, signed in the browser.
                match integrations::open_in_browser("https://studio.youtube.com/") {
                    Ok(()) => Task::none(),
                    Err(error) => self.notify(&format!("Couldn't open your browser: {error}")),
                }
            }
            Message::SkipFrame(now) => {
                self.skip.frame(now);
                Task::none()
            }
            Message::Seeking(position) => {
                self.player.seeking = Some(position);
                Task::none()
            }
            Message::Seek => {
                let finished = self.finish_transition();
                if let Some(position) = self.player.seeking.take() {
                    if let Some(player) = &self.services.player {
                        player.seek(position);
                    }
                    self.player.position = position;
                }
                finished
            }
            Message::Artwork(video_id, artwork) => {
                // A late answer for a skipped song would hide the current one's cover.
                if let Some(artwork) = artwork
                    && self
                        .player
                        .song()
                        .is_some_and(|song| song.video_id == video_id)
                {
                    self.artwork = Some((video_id, artwork));
                }
                Task::none()
            }
            Message::ToggleNowPlaying => {
                if self.now_playing {
                    self.close_now_playing()
                } else {
                    self.open_now_playing()
                }
            }
            Message::ToggleQueue => {
                self.queue_open = !self.queue_open;
                if !self.queue_open {
                    return Task::none();
                }
                // The queue opens in the full player's right column.
                let open = self.open_now_playing();
                self.comments.open = false;
                // The queue panel would cover the lyrics.
                self.lyrics_open = false;
                // Open on the playing song, a few rows below the top.
                let y = (self.player.queue.index.saturating_sub(2)) as f32 * ui::TRACK_ROW;
                Task::batch([
                    open,
                    scroll_to(
                        now_playing::QUEUE_SCROLL,
                        scrollable::AbsoluteOffset { x: 0.0, y },
                    ),
                ])
            }
            Message::ToggleComments => {
                self.comments.open = !self.comments.open;
                if !self.comments.open {
                    return Task::none();
                }
                // One panel at a time, like Swift's player.
                self.queue_open = false;
                self.lyrics_open = false;
                self.open_now_playing()
            }
            Message::Comments(message) => {
                let task = self.comments.update(message, &self.services.comments);
                let alert = match self.comments.alert.take() {
                    Some(alert) => self.notify(&alert),
                    None => Task::none(),
                };
                let avatars = self.fetch_covers(self.comments.avatar_urls());
                Task::batch([task, alert, avatars])
            }
            Message::ToggleLyrics => {
                if self.lyrics_open && self.now_playing {
                    self.lyrics_open = false;
                } else {
                    self.lyrics_open = true;
                    self.queue_open = false;
                    self.comments.open = false;
                    return self.open_now_playing();
                }
                Task::none()
            }
            Message::LyricsLoaded(video_id, result) => {
                if let Some((id, lyrics)) = &mut self.lyrics
                    && *id == video_id
                {
                    *lyrics = match result {
                        Ok(lines) => Load::Loaded(lines),
                        Err(error) => Load::Failed(error),
                    };
                }
                Task::none()
            }
            Message::RetryLyrics => self.fetch_lyrics(),
            Message::CopyLine(line) => iced::clipboard::write(line),
            Message::SeekTo(position) => {
                self.player.seeking = Some(position);
                self.update(Message::Seek)
            }
            Message::QueueScrolled(viewport) => {
                self.queue_list.update(viewport);
                Task::none()
            }
            Message::QueueDrag(index) => {
                self.queue_drag = Some(now_playing::QueueDrag {
                    from: index,
                    to: index,
                });
                Task::none()
            }
            Message::QueueDragMove(y) => {
                let len = self.player.queue.songs.len();
                if let Some(drag) = &mut self.queue_drag {
                    // ponytail: no auto-scroll at the panel's edges; scroll with the wheel while dragging.
                    drag.to = now_playing::QueueDrag::row_at(y, &self.queue_list, len);
                }
                Task::none()
            }
            Message::QueueDrop => {
                if let Some(drag) = self.queue_drag.take() {
                    self.player.queue.move_song(drag.from, drag.to);
                }
                Task::none()
            }
            Message::Dismiss => {
                if self.looks.cover.take().is_some() {
                    Task::none()
                } else if self.speed_dial.is_some_and(|dial| dial.open) {
                    self.update(Message::SpeedDial(false))
                } else if self.studio.is_some() {
                    self.update(Message::Studio(share_card::Msg::Back))
                } else if self.together.open {
                    self.together.open = false;
                    Task::none()
                } else if self.profile.is_open() {
                    self.update(Message::Profile(profile::Msg::Close))
                } else if self.playlist_edit.new_name.is_some() {
                    self.update(Message::PlaylistEdit(playlist_edit::Msg::Cancel))
                } else if self.lyrics_extras.close_sheet() {
                    Task::none()
                } else if self.menu.is_some() {
                    self.menu = None;
                    Task::none()
                } else if self.comments.open {
                    self.comments.open = false;
                    Task::none()
                } else if self.queue_open {
                    self.queue_open = false;
                    Task::none()
                } else if self.lyrics_open && self.now_playing {
                    self.lyrics_open = false;
                    Task::none()
                } else if !self.now_playing
                    && self.stack.len() > 1
                    && matches!(
                        self.route(),
                        Route::Profile
                            | Route::History
                            | Route::Activity
                            | Route::Settings
                            | Route::SettingsTab(_)
                    )
                {
                    // The account row's pages and Settings open over the page
                    // they came from; Escape returns there, a settings tab to
                    // Settings.
                    self.update(Message::Back)
                } else {
                    self.close_now_playing()
                }
            }
            Message::Previous => {
                self.skip.start(true);
                if self.player.position > RESTART_AFTER || !self.player.queue.has_previous() {
                    // A seek ends a running mix first, like `Message::Seek`.
                    let finished = self.finish_transition();
                    if let Some(player) = &self.services.player {
                        player.seek(0.0);
                    }
                    self.player.position = 0.0;
                    finished
                } else {
                    let index = self.player.queue.index - 1;
                    self.player.queue.move_to(index);
                    self.start()
                }
            }
            Message::Tick => {
                let was = self.player.state;
                self.read_player();
                integrations::tick(&self.player, self.settings.prefs.is_incognito);
                let now = Instant::now();
                self.plays
                    .set_playing(self.player.state == PlayState::Playing, now);
                let banked = self.plays.tick(now);
                let reported = self.report_plays(&banked, self.plays.elapsed(now), false);
                let saved = Task::batch([self.save_plays(banked), reported]);
                dev_seek_end(&self.services, &self.player);
                self.skip_non_music();
                let episode = self.save_episode();
                let slept = if self.sleep.due(now) {
                    self.fall_asleep()
                } else {
                    Task::none()
                };
                let transition = self.tick_transitions();
                // A song that played to its end: on to the next one. A song
                // whose stream failed: retry it (Swift `recoverFromPlaybackFailure`).
                if was == PlayState::Playing
                    && self.player.state == PlayState::Stopped
                    && !self.player.starting
                {
                    let failed = (self.services.player.as_ref()).is_some_and(|p| p.take_failed());
                    let after = if failed {
                        self.recover()
                    } else {
                        let played = self.mark_played();
                        Task::batch([played, self.song_ended()])
                    };
                    Task::batch([saved, transition, episode, after, slept])
                } else {
                    Task::batch([saved, transition, episode, slept])
                }
            }
            Message::Settings(message) => self.settings.update(message, &self.services),
            Message::Profile(message) => {
                let cx = self.profile_cx();
                self.profile.update(message, &cx)
            }
            Message::OpenStudio(content, from_lyrics) => {
                self.studio = Some(share_card::Studio::new(content, from_lyrics));
                Task::none()
            }
            Message::Studio(message) => match (message, &mut self.studio) {
                // Back shows the lyric picker again; Done closes it too.
                (share_card::Msg::Back, _) => {
                    self.studio = None;
                    Task::none()
                }
                (share_card::Msg::Done, studio) => {
                    let close = studio.take().is_some_and(|s| s.from_lyrics);
                    if close {
                        self.update(Message::Lyrics(lyrics::Message::CloseComposer))
                    } else {
                        Task::none()
                    }
                }
                (message, Some(studio)) => studio.update(message),
                (_, None) => Task::none(),
            },
            Message::Together(message) => self.update_together(message),
            Message::FetchCovers(urls) => self.fetch_covers(urls),
            Message::Feeds(message) => {
                // The selection counts rows of the filtered list, so a changed list drops it.
                if matches!(
                    message,
                    feeds::Msg::Query(_)
                        | feeds::Msg::LocalLoaded(Ok(_))
                        | feeds::Msg::RemoteLoaded(_, Ok(_))
                ) {
                    self.collections.picked.clear();
                }
                let task = self.feeds.update(message, &self.services);
                let covers = self.fetch_covers(self.feeds.cover_urls());
                Task::batch([task, covers])
            }
            Message::Lyrics(message) => {
                let lyrics = match &self.lyrics {
                    Some((id, Load::Loaded(lyrics)))
                        if self.player.song().is_some_and(|song| song.video_id == *id) =>
                    {
                        Some(&**lyrics)
                    }
                    _ => None,
                };
                let cx = lyrics::Context {
                    services: &self.services,
                    song: self.player.song(),
                    lyrics,
                    artwork: self
                        .artwork
                        .as_ref()
                        .filter(|(id, _)| self.player.song().is_some_and(|s| s.video_id == *id))
                        .map(|(_, artwork)| artwork),
                    time: self.player.position,
                    prefs: &self.settings.prefs,
                };
                self.lyrics_extras.update(message, cx)
            }
            Message::Transitions(settings) => {
                let Some(transitions) = &mut self.transitions else {
                    return Task::none();
                };
                transitions.settings = settings.clone();
                let Some(path) = TransitionSettings::default_path() else {
                    return Task::none();
                };
                Task::future(tokio::task::spawn_blocking(move || {
                    if let Err(error) = settings.save(&path) {
                        eprintln!("Playback settings were not saved: {error}");
                    }
                }))
                .discard()
            }
            Message::Snapshot(shot) => {
                let path = std::env::var("WOOF_SNAPSHOT").expect("set when the snapshot runs");
                if let Err(error) = save_png(&path, &shot) {
                    eprintln!("WOOF snapshot failed: {error}");
                }
                window::latest().and_then(window::close)
            }
        }
    }

    /// Closes Now Playing and puts the page below back where it was scrolled:
    /// it left the widget tree, and with it its scroll position.
    /// The bar grows into the full player, which loads the song's comments
    /// for its card.
    fn open_now_playing(&mut self) -> Task<Message> {
        if self.now_playing || self.player.song().is_none() {
            return Task::none();
        }
        self.now_playing = true;
        self.morph = Some(Instant::now());
        let video_id = self.player.song().map(|song| song.video_id.clone());
        self.comments
            .follow(&self.services.comments, video_id.as_deref())
    }

    /// The full player shrinks back into the bar; it opens on its cards next time.
    fn close_now_playing(&mut self) -> Task<Message> {
        if !self.now_playing {
            return Task::none();
        }
        self.now_playing = false;
        self.morph = Some(Instant::now());
        self.queue_open = false;
        self.comments.open = false;
        self.lyrics_open = false;
        scroll_page_to(self.stack.last().map_or(0.0, |entry| entry.offset))
    }

    /// How far the bar has grown into the full player (0 the bar, 1 the
    /// player), while it grows or shrinks.
    /// How far the sidebar has slid to its new width, eased; `None` once there.
    fn folding(&self) -> Option<f32> {
        let progress = self.fold?.elapsed().as_secs_f32() / FOLD.as_secs_f32();
        (progress < 1.0).then(|| 1.0 - (1.0 - progress).powi(3))
    }

    /// Where the sidebar's selected-tab platter sits, 0 on Home and 1 on
    /// Explore, sliding between them; `None` on other pages.
    pub(crate) fn nav_platter(&self) -> Option<f32> {
        if let Some(at) = dev_slide() {
            return Some(at);
        }
        let to = match self.stack[0].route {
            Route::Home => 0.0,
            Route::Explore => 1.0,
            _ => return None,
        };
        let Some((from, at)) = self.nav_slide else {
            return Some(to);
        };
        let progress = (at.elapsed().as_secs_f32() / NAV_SLIDE.as_secs_f32()).min(1.0);
        Some(from + (to - from) * (1.0 - (1.0 - progress).powi(3)))
    }

    /// Window x where the area right of the sidebar begins, while it slides too.
    pub(crate) fn sidebar_edge(&self) -> f32 {
        // Dev aid: WOOF_FOLD=0.5 holds the sidebar halfway folded.
        if let Some(fold) = std::env::var("WOOF_FOLD")
            .ok()
            .and_then(|v| v.parse::<f32>().ok())
        {
            let open = theme::sidebar_edge(false);
            return open + (theme::sidebar_edge(true) - open) * fold;
        }
        let folded = self.defaults.sidebar_folded;
        let to = theme::sidebar_edge(folded);
        match self.folding() {
            Some(t) => {
                let from = theme::sidebar_edge(!folded);
                from + (to - from) * t
            }
            None => to,
        }
    }

    fn morph(&self) -> Option<f32> {
        // Dev aid: WOOF_MORPH=0.4 holds the bar that far grown into the player.
        if let Some(t) = std::env::var("WOOF_MORPH")
            .ok()
            .and_then(|v| v.parse::<f32>().ok())
        {
            return Some(t);
        }
        let progress = self.morph?.elapsed().as_secs_f32() / MORPH.as_secs_f32();
        (progress < 1.0).then(|| {
            let eased = 1.0 - (1.0 - progress).powi(3);
            if self.now_playing { eased } else { 1.0 - eased }
        })
    }

    /// Shrinks the search field back into its button, if it is open.
    fn close_search_field(&mut self) {
        if self.search_open.take().is_some() {
            self.search_closed = Some(Instant::now());
        }
    }

    /// Starts loading what the page on screen needs, unless it is loaded or loading.
    fn enter(&mut self) -> Task<Message> {
        self.collections.reset();
        // The field shrinks back to its button away from Search.
        if *self.route() != Route::Search {
            self.close_search_field();
        }
        self.feeds.entered(&self.route().clone());
        match self.route().clone() {
            Route::Home => {
                let cx = self.profile_cx();
                self.profile.enter_home(&cx, &self.settings.prefs)
            }
            Route::History => self
                .feeds
                .enter_history(&self.services, matches!(self.session, Session::SignedIn(_))),
            Route::Activity if matches!(self.session, Session::SignedIn(_)) => {
                self.feeds.enter_activity(&self.services)
            }
            Route::Activity => Task::none(),
            Route::Search => {
                self.search_closed = None;
                self.search_open.get_or_insert_with(Instant::now);
                focus(search::INPUT)
            }
            Route::Settings => settings::load(),
            Route::SettingsTab(tab) => Task::batch([
                settings::load(),
                self.settings
                    .update(settings::Message::Tab(tab), &self.services),
            ]),
            Route::Equalizer => Task::none(),
            Route::Profile => {
                let cx = self.profile_cx();
                self.profile.enter(&cx)
            }
            Route::Explore => {
                if self.explore.is_some() {
                    return Task::none();
                }
                self.explore = Some(Load::Loading);
                Task::perform(self.services.clone().load_explore(), Message::ExploreLoaded)
            }
            route => {
                let Some(key) = route.key() else {
                    return Task::none();
                };
                if self.details.contains_key(&key) {
                    return Task::none();
                }
                self.details.insert(key.clone(), Load::Loading);
                Task::perform(self.services.clone().load_detail(route), move |result| {
                    Message::DetailLoaded(key.clone(), result.map(Arc::new))
                })
            }
        }
    }

    /// Saves play time and history off the UI thread.
    fn save_plays(&self, records: Vec<PlayRecord>) -> Task<Message> {
        let Some(PlayRecord::PlayTime { video_id, .. } | PlayRecord::Playback { video_id, .. }) =
            records.first()
        else {
            return Task::none();
        };
        let song = (self.player.tracked.clone()).filter(|song| song.video_id == *video_id);
        Task::future(self.services.clone().save_plays(song, records)).discard()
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
            if let PlayRecord::Playback { video_id, ms } = record {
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

    /// Swift `SyncBridge.checkAndSyncIfStale`, at sign-in.
    fn sync(&mut self) -> Task<Message> {
        if self.syncing {
            return Task::none();
        }
        self.syncing = true;
        Task::perform(self.services.clone().sync_library(), |()| Message::Synced)
    }

    fn play(&mut self, songs: Arc<Vec<SongItem>>, index: usize) -> Task<Message> {
        // A click in the queue panel moves within the queue, keeping shuffle
        // and Play Next (Swift `moveQueueIndex`).
        if Arc::ptr_eq(&songs, &self.player.queue.songs) {
            self.player.queue.move_to(index);
        } else {
            self.player.queue.set(&songs, index);
        }
        self.start()
    }

    /// Swift `NowPlaying.stopped` at the end of a song: repeat it, play the
    /// next one, or continue with a radio of it (Autoplay Similar).
    fn song_ended(&mut self) -> Task<Message> {
        if self.sleep.stops_at_song_end {
            self.sleep.cancel();
            let message = self.sleep.finish_message();
            return self.notify(message);
        }
        if self.player.queue.is_repeat_on {
            return self.start();
        }
        if self.player.has_next() {
            return self.next();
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
                menu.page = song_menu::Page::Playlists(None);
                self.menu = Some(menu);
                Task::perform(self.services.clone().playlists(), Message::MenuPlaylists)
            }
            Action::AddTo(playlist_id, name) => Task::perform(
                self.services
                    .clone()
                    .add_to_playlist(playlist_id, song.video_id),
                move |result| Message::AddedToPlaylist(name, result),
            ),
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
                        .create_playlist_with(title.clone(), song.video_id),
                    move |result| Message::AddedToPlaylist(title.clone(), result),
                )
            }
            Action::StartRadio => {
                menu.page = song_menu::Page::Radio(self.settings.prefs.radio_options());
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
            Action::GoTo(route) => {
                self.queue_open = false;
                self.now_playing = false;
                self.update(Message::Navigate(route))
            }
            Action::ShareLyrics => self.update(Message::Lyrics(lyrics::Message::ShareCard)),
            Action::Suggest => {
                self.menu = None;
                self.update(Message::Together(together::Msg::Suggest(Box::new(song))))
            }
            Action::ListenTogether => {
                self.menu = None;
                self.update(Message::Together(together::Msg::Open))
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
                menu.page = song_menu::Page::Artists;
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
            Action::Open(page) => {
                menu.page = page;
                menu.opened_at = self.press;
                self.menu = Some(menu);
                Task::none()
            }
            Action::Sleep(Some(minutes)) => {
                self.sleep.start(minutes, Instant::now());
                let summary = self.sleep.summary(Instant::now()).unwrap_or_default();
                self.notify(&format!("Sleep timer: {summary}"))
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
        let like = Task::perform(self.services.clone().set_liked((*song).clone(), liked), {
            let song = song.clone();
            move |result| Message::Liked(song, liked, result)
        });
        if liked && self.settings.prefs.auto_download_on_like {
            Task::batch([
                like,
                Task::done(Message::Download(downloads::Msg::Start(song))),
            ])
        } else {
            like
        }
    }

    fn load_likes(&self) -> Task<Message> {
        Task::perform(self.services.clone().liked_ids(), Message::Likes)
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
        let Some(current) = self
            .player
            .song()
            .filter(|song| song.video_id == video_id)
            .cloned()
        else {
            return Task::none();
        };
        let Ok((mut songs, _)) = result.inspect_err(|error| log::warn!("Radio failed: {error}"))
        else {
            self.looks.bloom_loaded(Instant::now(), &[], 0);
            return self.notify("The radio did not load.");
        };
        // The queue must stay on the song that plays.
        let index = match songs.iter().position(|song| song.video_id == video_id) {
            Some(found) => found,
            None => {
                songs.insert(0, current);
                0
            }
        };
        let added = songs.len().saturating_sub(index + 1);
        self.looks
            .bloom_loaded(Instant::now(), &songs[index + 1..], added);
        self.player.queue.replace_with_radio(&songs, index);
        self.notify(&format!("Radio: {added} songs up next"))
    }

    /// Accounts can't change while one is opening or songs download: a
    /// download would land in the wrong profile.
    fn changing_account(&self) -> bool {
        self.switching || !self.services.downloads.downloads().is_empty()
    }

    /// Shows `message` above the player bar for a few seconds.
    fn notify(&mut self, message: &str) -> Task<Message> {
        let id = self.notice.as_ref().map_or(0, |(id, _)| id + 1);
        self.notice = Some((id, message.to_owned()));
        Task::future(tokio::time::sleep(Duration::from_secs(3)))
            .map(move |_| Message::ClearNotice(id))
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
        Task::batch([finished, self.notify(message)])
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
        let bytes = self.episodes.encoded();
        Task::future(async move {
            let Some(path) = EpisodePlaybackStore::default_path() else {
                return;
            };
            let saved = tokio::task::spawn_blocking(move || {
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(path, bytes)
            })
            .await;
            if let Ok(Err(error)) = saved {
                log::warn!("Could not save the episode positions: {error}");
            }
        })
        .discard()
    }

    fn save_defaults(&mut self) -> Task<Message> {
        self.defaults.repeat = self.player.queue.is_repeat_on;
        self.defaults.podcast_speed = self.speed.podcast_rate;
        if let Some(player) = &self.services.player {
            self.defaults.volume = player.volume();
        }
        let defaults = self.defaults.clone();
        Task::future(async move {
            let Some(path) = PlayerDefaults::default_path() else {
                return;
            };
            let saved = tokio::task::spawn_blocking(move || defaults.save(&path)).await;
            if let Ok(Err(error)) = saved {
                log::warn!("Could not save the player settings: {error}");
            }
        })
        .discard()
    }

    fn next(&mut self) -> Task<Message> {
        if !self.player.has_next() {
            return Task::none();
        }
        let index = self.player.queue.index + 1;
        self.player.queue.move_to(index);
        self.start()
    }

    /// The current song's stream failed mid-play: drop its cached link and
    /// load a fresh one from where it stopped. A second failure within 30 s
    /// stops instead, like Swift.
    fn recover(&mut self) -> Task<Message> {
        let Some(song) = self.player.song() else {
            return Task::none();
        };
        let video_id = song.video_id.clone();
        let now = Instant::now();
        let recent = self.player.failures.get(&video_id);
        if recent.is_some_and(|at| now.duration_since(*at) < Duration::from_secs(30)) {
            self.player.error = Some("This song keeps failing to play.".to_owned());
            return Task::none();
        }
        log::info!("Playback failed for {video_id}; retrying with a fresh stream");
        self.player.failures.insert(video_id.clone(), now);
        self.player.resume_at = Some(self.player.position);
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
        Task::batch([
            Task::perform(self.services.clone().resolve(video_id), move |result| {
                Message::Resolved(request, result)
            }),
            self.song_changed(),
        ])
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
        let saved = Task::batch([self.save_plays(finished), reported]);
        self.player.tracked = self.player.song().cloned();
        self.player.error = None;
        self.player.position = 0.0;
        self.player.duration = 0.0;
        self.player.seeking = None;
        let artwork = match cover.clone() {
            Some(url) if self.artwork.as_ref().map(|(id, _)| id) != Some(&video_id) => {
                let id = video_id.clone();
                Task::perform(self.services.clone().artwork(url), move |artwork| {
                    Message::Artwork(id.clone(), artwork)
                })
            }
            _ => Task::none(),
        };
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
            if self.now_playing {
                self.comments
                    .follow(&self.services.comments, Some(&video_id))
            } else {
                Task::none()
            },
        ])
    }

    /// Drives crossfades and AutoMix; when the decks swapped, the queue moves
    /// on to the song now playing.
    fn tick_transitions(&mut self) -> Task<Message> {
        // A Listen Together guest plays what the room plays: no mixes of its own.
        let mixing = self
            .transitions
            .as_ref()
            .is_some_and(|t| t.mixing_into().is_some());
        if self.together.blocks_transitions(mixing) {
            return Task::none();
        }
        let Some(transitions) = &mut self.transitions else {
            return Task::none();
        };
        let player = &self.player;
        let np = NowPlayingState {
            video_id: player.song().map(|song| song.video_id.as_str()),
            next_video_id: player.queue.next_song().map(|song| song.video_id.as_str()),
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
        let next = self.player.queue.next_song();
        if next.is_none_or(|song| song.video_id != promoted) {
            return Task::none();
        }
        let index = self.player.queue.index + 1;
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
        Task::perform(self.services.clone().lyrics(song), move |result| {
            Message::LyricsLoaded(video_id.clone(), result)
        })
    }

    /// Starts downloading the covers not cached or already requested.
    fn fetch_covers(&mut self, urls: impl IntoIterator<Item = String>) -> Task<Message> {
        let mut tasks = Vec::new();
        for url in urls {
            if self.covers.contains_key(&url) || tasks.iter().any(|(u, _)| u == &url) {
                continue;
            }
            let task = Task::perform(
                self.services
                    .clone()
                    .cover(url.clone(), (ui::TILE * 2.0) as i64),
                {
                    let url = url.clone();
                    move |handle| Message::Cover(url.clone(), handle)
                },
            );
            tasks.push((url, task));
        }
        Task::batch(tasks.into_iter().map(|(_, task)| task))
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
        media_controls::publish(&self.player);
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subscriptions = vec![
            window::resize_events().map(|(_, size)| Message::Resized(size)),
            iced::system::theme_changes().map(Message::SystemTheme),
            keyboard::listen().filter_map(shortcut),
            media_controls::events(),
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
        if self.downloads.running() {
            subscriptions.push(
                iced::time::every(Duration::from_millis(300))
                    .map(|_| Message::Download(downloads::Msg::Tick)),
            );
        }
        subscriptions.push(self.lyrics_extras.subscription(self.showing_lyrics()));
        subscriptions.push(self.profile.subscription());
        subscriptions.push(self.skip.subscription());
        // Frames while the player grows, the sidebar folds, search opens,
        // the page's scrollbar fades or Keep Listening springs.
        if self.morph().is_some()
            || theme::page_scrollbar() > 0.0
            || self.home.spreading()
            || self.folding().is_some()
            || self
                .nav_slide
                .is_some_and(|(_, at)| at.elapsed() < NAV_SLIDE)
            || self.speed_dial.is_some_and(|dial| dial.moving())
            || self
                .search_open
                .or(self.search_closed)
                .is_some_and(|at| at.elapsed() < shell::POP)
        {
            subscriptions.push(window::frames().map(Message::LooksFrame));
        }
        subscriptions.push(self.looks.subscription(self.sleep.left(Instant::now())));
        if let Some(studio) = &self.studio {
            subscriptions.push(studio.subscription());
        }
        subscriptions.push(self.together.subscription());
        subscriptions.push(self.home_subscription());
        Subscription::batch(subscriptions)
    }

    fn profile_cx(&self) -> profile::Cx {
        profile::Cx {
            services: self.services.clone(),
            signed_in: matches!(self.session, Session::SignedIn(_)),
            time_bent: (self.defaults.podcast_speed - 1.0).abs() > 0.001,
        }
    }

    fn showing_lyrics(&self) -> bool {
        self.lyrics_open && self.now_playing && self.player.song().is_some()
    }

    /// The artwork of the playing song, once it has loaded.
    fn current_artwork(&self) -> Option<&Artwork> {
        let song = self.player.song()?;
        self.artwork
            .as_ref()
            .filter(|(id, _)| *id == song.video_id)
            .map(|(_, artwork)| artwork)
    }

    fn view(&self) -> Element<'_, Message> {
        let edge = self.sidebar_edge();
        let morph = self.morph();
        // The full player, once the bar has grown into it.
        let now_playing = self
            .player
            .song()
            .filter(|_| self.now_playing && morph.is_none());
        let (backdrop, page) = match now_playing {
            Some(song) => (
                now_playing::background(self.current_artwork(), &self.settings.prefs, 0.0),
                theme::dark(|| self.full_player(song, edge)),
            ),
            None => (ui::wash(), self.page_or_slide()),
        };
        // Right of the sidebar: the page under the top bar and its title.
        let title = now_playing
            .is_none()
            .then(|| self.route().title())
            .flatten();
        // Home's chips stay under its title.
        let chips = (now_playing.is_none() && *self.route() == Route::Home)
            .then(|| home::chips(self))
            .flatten();
        let chips_height = if chips.is_some() { home::CHIPS } else { 0.0 };
        let page = match (now_playing, title) {
            (Some(_), _) => page,
            (None, title) => {
                // Pages pad their content by a title's height and scroll up
                // under the title, or under the top bar when they have none,
                // fading into the backdrop there.
                let top = title_bar::HEIGHT + title.map_or(0.0, |_| theme::TITLE_HEIGHT)
                    - theme::TITLE_HEIGHT;
                let scrolled = self.stack.last().map_or(0.0, |entry| entry.offset) > 0.0;
                let mut area = stack![page];
                if scrolled {
                    // Gone down to the title's middle, back in just
                    // past the chips.
                    area = area.push(fade::layer(
                        theme::TITLE_HEIGHT + chips_height + FADE_PAST,
                        theme::TITLE_HEIGHT / 2.0,
                    ));
                }
                container(area)
                    .padding(Padding {
                        top,
                        ..Padding::ZERO
                    })
                    .into()
            }
        };
        let mut main = stack![page];
        if let Some(title) = title {
            main = main.push(
                column![
                    Space::new().height(title_bar::HEIGHT),
                    self.page_title(title)
                ]
                .extend(chips),
            );
        }
        if now_playing.is_none() {
            main = main
                .push(column![
                    Space::new().height(title_bar::HEIGHT),
                    self.account_row()
                ])
                .push(self.search_fab());
        }
        if let Some((_, notice)) = &self.notice {
            main = main.push(notice_view(notice));
        }
        // Bottom to top: the page, the bar growing into the player, the top
        // bar, the player bar, the sidebar.
        let mut layers = stack![
            backdrop,
            // Between the sidebar and the player panel; the full player
            // places itself in the window.
            container(main.width(Length::Fill).height(Length::Fill)).padding(
                if now_playing.is_some() {
                    Padding::ZERO
                } else {
                    Padding {
                        left: edge,
                        right: self.panel_width() + theme::INSET,
                        ..Padding::ZERO
                    }
                }
            ),
        ]
        .width(Length::Fill)
        .height(Length::Fill);
        if let Some(t) = morph {
            layers = layers.push(theme::dark(|| self.morph_layer(t, edge)));
        }
        // Over the player the top bar stays dark, as the player does.
        // The player's way back shows while the bar grows into it too.
        let top_bar = || self.top_bar(self.back_label(now_playing.is_some() || morph.is_some()));
        layers = layers
            .push(if now_playing.is_some() {
                theme::dark(top_bar)
            } else {
                top_bar()
            })
            .push(self.player_panel())
            .push(self.sidebar());
        if now_playing.is_some()
            && let Some(sky) = self.looks.overlay(
                Instant::now(),
                &looks::Scene {
                    window: self.window,
                    left: self.sidebar_edge() + theme::GUTTER,
                    covers: &self.covers,
                    sleep_left: self.sleep.left(Instant::now()),
                },
            )
        {
            layers = layers.push(sky);
        }
        if let (Some(angle), Some(song)) = (self.looks.cover, now_playing) {
            layers = layers.push(looks::fullscreen_cover(
                angle,
                self.current_artwork(),
                song,
                &self.settings.prefs,
                &self.covers,
                self.player.state == PlayState::Playing,
                self.window,
            ));
        }
        if let Some(menu) = &self.menu {
            let context = song_menu::Context {
                liked: self.liked.contains(&menu.song.video_id),
                downloaded: self.downloads.saved.contains(&menu.song.video_id),
                downloading: self.downloads.downloading(&menu.song.video_id),
                account: matches!(self.session, Session::SignedIn(_)),
                playing: self
                    .player
                    .song()
                    .is_some_and(|song| song.video_id == menu.song.video_id),
                sleep: &self.sleep,
                room: self.together.room_code(),
                guest: self.together.is_guest(),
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
        if let Some(popup) = playlist_edit::new_playlist(&self.playlist_edit) {
            layers = layers.push(popup);
        }
        if let Some(profile) = self.profile.overlay(&self.covers) {
            layers = layers.push(profile);
        }
        if let Some(panel) =
            self.together
                .overlay(&self.settings.prefs, self.account_info(), &self.covers)
        {
            layers = layers.push(panel);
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
            // Windows rounds its own corners.
            if cfg!(target_os = "linux") && backdrop::transparent() {
                layers = layers.push(corners::layer());
            }
        }
        kinetic::kinetic(song_menu::root(layers))
    }

    /// The full player's right column: the Lyrics, Up Next and Comments
    /// cards, or the one a click opened to the whole column.
    /// The page Back returns to: the page under Now Playing, or the one
    /// under this page. Detail pages have no title of their own.
    fn back_label(&self, now_playing: bool) -> Option<&'static str> {
        let target = if now_playing {
            self.stack.last()
        } else {
            self.stack.iter().rev().nth(1)
        }?;
        Some(target.route.title().unwrap_or("Back"))
    }

    fn player_column<'a>(&'a self, song: &'a SongItem, width: f32) -> Element<'a, Message> {
        let signed_in = matches!(self.session, Session::SignedIn(_));
        let pane = self
            .lyrics
            .as_ref()
            .filter(|(id, _)| *id == song.video_id)
            .map(|(_, lyrics)| now_playing::LyricsPane {
                lyrics,
                time: self.player.seeking.unwrap_or(self.player.position),
                prefs: &self.settings.prefs,
                extras: &self.lyrics_extras,
                video_id: &song.video_id,
            });
        if self.comments.open {
            return now_playing::panel(self.comments.view(&self.covers, signed_in));
        }
        if self.queue_open {
            return now_playing::panel(now_playing::queue(
                &self.covers,
                &self.queue_list,
                &self.player.queue.songs,
                self.player.queue.index,
                self.queue_drag,
                width,
            ));
        }
        if self.lyrics_open
            && let Some(pane) = pane
        {
            return now_playing::panel(
                column![
                    now_playing::panel_header("Lyrics", None, Message::ToggleLyrics),
                    now_playing::lyrics_body(pane),
                ]
                .into(),
            );
        }
        let lyrics = match pane {
            Some(pane) => now_playing::lyrics_preview(pane),
            None => text("Looking for lyrics…")
                .size(14)
                .color(theme::secondary())
                .into(),
        };
        let songs = &self.player.queue.songs;
        column![
            now_playing::card(icons::LYRICS, "Lyrics", None, lyrics, Message::ToggleLyrics),
            now_playing::card(
                icons::QUEUE,
                "Up Next",
                None,
                now_playing::up_next(&self.covers, songs, self.player.queue.index),
                Message::ToggleQueue,
            ),
            now_playing::card(
                comments::icons::COMMENTS,
                "Comments",
                self.comments.count(),
                self.comments.preview(&self.covers),
                Message::ToggleComments,
            ),
        ]
        .spacing(12)
        .height(Length::Fill)
        .into()
    }

    /// The bar growing into the full player (`t` 0 to 1) or shrinking back:
    /// the player's colours fill a rounded panel from the bar's place to the
    /// window, and the cover flies from the bar to its place in the player.
    fn morph_layer(&self, t: f32, edge: f32) -> Element<'_, Message> {
        let lerp = |a: f32, b: f32| a + (b - a) * t;
        let rect = |a: iced::Rectangle, b: iced::Rectangle| {
            iced::Rectangle::new(
                Point::new(lerp(a.x, b.x), lerp(a.y, b.y)),
                Size::new(lerp(a.width, b.width), lerp(a.height, b.height)),
            )
        };
        let panel = self.panel_rect();
        let window = iced::Rectangle::new(Point::ORIGIN, self.window);
        let bg = rect(panel, window);
        let phone = rect(panel, now_playing::Layout::new(self.window, edge).left);
        let background = container(
            container(now_playing::background(
                self.current_artwork(),
                &self.settings.prefs,
                lerp(PANEL_RADIUS, 0.0),
            ))
            .width(bg.width)
            .height(bg.height),
        )
        .padding(Padding {
            top: bg.y,
            left: bg.x,
            ..Padding::ZERO
        });
        // The cover grows out of the panel's into the full player's.
        let full = now_playing::Layout::new(self.window, edge).left;
        let from = iced::Rectangle::new(
            panel.position(),
            Size::new(panel.width, self.cover_height(panel)),
        );
        stack![
            background,
            self.bleed_cover(
                rect(from, self.bleed_rect(full)),
                t,
                lerp(PANEL_RADIUS, 0.0)
            ),
            self.phone(
                phone,
                bg,
                lerp(PANEL_RADIUS, now_playing::COVER_RADIUS),
                false,
                true,
            )
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    /// The full player: the phone layout on the left, the cards (or the one
    /// a click opened) on the right.
    fn full_player<'a>(&'a self, song: &'a SongItem, edge: f32) -> Element<'a, Message> {
        let layout = now_playing::Layout::new(self.window, edge);
        let window = iced::Rectangle::new(Point::ORIGIN, self.window);
        let right = layout.right;
        stack![
            self.bleed_cover(self.bleed_rect(layout.left), 1.0, 0.0),
            self.phone(layout.left, window, now_playing::COVER_RADIUS, false, true),
            container(
                container(self.player_column(song, right.width))
                    .width(right.width)
                    .height(right.height)
            )
            .padding(Padding {
                top: right.y,
                left: right.x,
                ..Padding::ZERO
            }),
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    fn explore_page(&self) -> Element<'_, Message> {
        let playing = self.player.song().map(|song| song.video_id.as_str());
        match &self.explore {
            Some(Load::Loaded(sections)) => pages::explore(
                &self.covers,
                sections,
                playing,
                self.explore_family.as_deref(),
                None,
            ),
            Some(Load::Failed(error)) => ui::status(Some(error), Message::Retry),
            _ => ui::status(None, Message::Retry),
        }
    }

    /// Where the title's platter is while it slides between Home and
    /// Explore; `None` once it has stopped.
    fn tabs_sliding(&self) -> Option<f32> {
        if let Some(at) = dev_slide() {
            return Some(at);
        }
        let (from, at) = self.nav_slide?;
        let to = if self.stack[0].route == Route::Explore {
            1.0
        } else {
            0.0
        };
        (at.elapsed() < NAV_SLIDE && self.stack.len() == 1 && from != to)
            .then(|| self.nav_platter())
            .flatten()
    }

    /// The page on screen; Home and Explore side by side while the title
    /// switches between them, each moved by the platter's place.
    fn page_or_slide(&self) -> Element<'_, Message> {
        let Some(at) = self.tabs_sliding() else {
            return self.page();
        };
        container(stack![
            slide::slide(-at, home::view(self)),
            slide::slide(1.0 - at, self.explore_page()),
        ])
        .clip(true)
        .into()
    }

    fn page(&self) -> Element<'_, Message> {
        let covers = &self.covers;
        let playing = self.player.song().map(|song| song.video_id.as_str());
        let account = matches!(self.session, Session::SignedIn(_));
        let cx = |saved| collections::Ctx {
            state: &self.collections,
            saved,
            account,
        };
        match self.route() {
            Route::Home => home::view(self),
            Route::Search => self.search.view(covers, &self.settings.prefs, playing),
            Route::Settings => settings::home(self.account()),
            Route::SettingsTab(_) => self.settings.view(
                self.transitions.as_ref().map(|t| &t.settings),
                self.defaults.skip_non_music,
                &self.services,
                &self.session,
            ),
            Route::Equalizer => equalizer::view(&self.defaults),
            Route::History => pages::history(covers, &self.feeds, playing, cx(None)),
            Route::Profile => ui::scroll_page(vec![
                container(
                    container(self.profile.view(
                        covers,
                        &self.session,
                        self.settings.prefs.track_play_history,
                        &self.profiles,
                        self.changing_account(),
                    ))
                    .max_width(560),
                )
                .center_x(Length::Fill)
                .into(),
            ]),
            Route::Activity => match &self.session {
                Session::SignedIn(_) => pages::activity(covers, self.feeds.activity.as_deref()),
                session => pages::sign_in(
                    matches!(session, Session::SigningIn),
                    &self.cookie_header,
                    self.sign_in_error,
                ),
            },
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
                    } => {
                        pages::artist(covers, info, songs, shelves, playing, cx(self.saved(route)))
                    }
                    Detail::Playlist { info, songs } => {
                        let in_library = matches!(&self.library, Some(Load::Loaded(library))
                            if library.playlists.iter().any(|(item, _)| item.id() == info.playlist_id));
                        pages::playlist(
                            covers,
                            info,
                            songs,
                            playing,
                            &self.playlist_edit,
                            in_library,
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
                    ),
                    Detail::Mood(sections) => pages::explore(
                        covers,
                        sections,
                        playing,
                        None,
                        match route {
                            Route::Mood(mood) => pages::mood_path(mood),
                            _ => None,
                        },
                    ),
                    Detail::Songs(songs) if *route == Route::Downloads => {
                        downloads::page(covers, songs, &self.downloads, playing)
                    }
                    Detail::Songs(songs) => pages::songs(covers, route, songs, playing),
                },
                Some(Load::Failed(error)) => ui::status(Some(error), Message::Retry),
                _ => ui::status(None, Message::Retry),
            },
        }
    }

    /// Width of a page's content: between the sidebar and the player panel,
    /// inside the page's padding.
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

    pub(crate) fn page_width(&self) -> f32 {
        self.window.width
            - self.sidebar_edge()
            - self.panel_width()
            - theme::INSET
            - ui::CONTENT_PADDING.left
            - ui::CONTENT_PADDING.right
    }

    /// The player panel's width: the phone's shape at the panel's height.
    pub(crate) fn panel_width(&self) -> f32 {
        let height = self.window.height - title_bar::HEIGHT - theme::INSET;
        (height * now_playing::PHONE.width / now_playing::PHONE.height).clamp(280.0, 420.0)
    }

    /// The player panel's place: right of the page, under the top bar.
    fn panel_rect(&self) -> iced::Rectangle {
        let width = self.panel_width();
        iced::Rectangle::new(
            Point::new(self.window.width - theme::INSET - width, title_bar::HEIGHT),
            Size::new(
                width,
                (self.window.height - title_bar::HEIGHT - theme::INSET).max(0.0),
            ),
        )
    }

    /// The phone player right of the page. The cover and the title open
    /// the full player, which grows out of it.
    fn player_panel(&self) -> Element<'_, Message> {
        if self.now_playing || self.morph().is_some() {
            return Space::new().into();
        }
        let rect = self.panel_rect();
        let phone = || self.phone(rect, rect, PANEL_RADIUS, true, false);
        if self.player.song().is_some() {
            let background = container(
                container(now_playing::background(
                    self.current_artwork(),
                    &self.settings.prefs,
                    PANEL_RADIUS,
                ))
                .width(rect.width)
                .height(rect.height),
            )
            .padding(Padding {
                top: rect.y,
                left: rect.x,
                ..Padding::ZERO
            });
            theme::dark(|| stack![background, phone()].into())
        } else {
            let glass = container(ui::glass_panel(
                2,
                PANEL_RADIUS,
                Length::Fixed(rect.width),
                Length::Fixed(rect.height),
                Space::new(),
            ))
            .padding(Padding {
                top: rect.y,
                left: rect.x,
                ..Padding::ZERO
            });
            stack![glass, phone()].into()
        }
    }

    /// Swift `FullPlayerView` in portrait, in `rect` (window coordinates):
    /// the cover across the top fading into the background, then from the
    /// bottom up the volume, the transport, the timeline with the speed,
    /// the line being sung and the title with the downloaded badge, like and
    /// more. The row of buttons under the volume is left out: lyrics, the
    /// queue and the comments are the full player's cards.
    ///
    /// Sizes are Swift's points times `u`, the rect's width over the phone's.
    /// `bg` is the background behind it, for the cover's fade; `radius`
    /// rounds the cover's top corners. `opens`: a click on the cover or the
    /// title opens the full player.
    fn phone<'a>(
        &'a self,
        rect: iced::Rectangle,
        bg: iced::Rectangle,
        radius: f32,
        opens: bool,
        // The full player or the bar growing into it: the Immersive cover
        // leaves the column for `bleed_cover`.
        bleeds: bool,
    ) -> Element<'a, Message> {
        let player = &self.player;
        let song = player.song();
        let has_song = song.is_some();
        let playing = player.state == PlayState::Playing;
        let u = rect.width / now_playing::PHONE.width;
        let artwork = self.current_artwork();
        let prefs = &self.settings.prefs;
        let clickable = |content: Element<'a, Message>| opens_player(content, opens && has_song);

        // The cover: what the rows under it leave, 58% of a phone-shaped
        // rect. Any other shape grows or shrinks the cover, never the gaps.
        // Its last 38% fades.
        // The open speed dial takes its room from the cover (Swift).
        let dial = self.speed_dial.map_or(0.0, |dial| dial.amount());
        let shift = speed_dial::ROOM * dial;
        let cover_height = self.cover_height(rect);
        // Where the rows sit: Swift's distances above the volume's centre,
        // which the desktop dropped (the rows kept their places).
        let bottom = rect.height - 46.0 * u;
        let corners = iced::border::Radius {
            top_left: radius,
            top_right: radius,
            bottom_right: 0.0,
            bottom_left: 0.0,
        };
        let image: Element<'a, Message> =
            match (artwork, song) {
                // Swift's aspect fill. The artwork comes cut to the cover's
                // shape, so the corners rounded on the drawn image stay inside.
                (Some(artwork), _) => {
                    let layer = |handle: &iced::widget::image::Handle| {
                        iced::widget::image(handle.clone())
                            .content_fit(iced::ContentFit::Cover)
                            .width(rect.width)
                            .height(cover_height)
                            // ponytail: iced_wgpu 0.14's image shader reads the
                            // radii turned half a turn (`rounded_box_sdf`), so
                            // the top corners are passed as the bottom ones.
                            // Swap back if iced fixes it.
                            .border_radius(iced::border::Radius {
                                top_left: 0.0,
                                top_right: 0.0,
                                bottom_right: radius,
                                bottom_left: radius,
                            })
                    };
                    // In the full player the cover bleeds from the window's
                    // corner instead (`bleed_cover`).
                    if bleeds {
                        Space::new().into()
                    } else {
                        layer(&artwork.cover).into()
                    }
                }
                (None, Some(song)) => container(ui::cover(
                    &self.covers,
                    song.thumbnail_url.as_deref(),
                    rect.width.max(cover_height),
                    radius,
                ))
                .center_x(rect.width)
                .height(cover_height)
                .clip(true)
                .into(),
                (None, None) => container(ui::icon(song_menu::icons::NOTE, 56.0 * u).style(
                    |_, _| svg::Style {
                        color: Some(theme::secondary()),
                    },
                ))
                .center_x(rect.width)
                .center_y(cover_height)
                .style(move |_| container::Style {
                    // Fades out like a cover, into the glass.
                    background: Some(Background::Gradient(iced::Gradient::Linear(
                        iced::gradient::Linear::new(iced::Radians(std::f32::consts::PI))
                            .add_stop(0.62, theme::pressed())
                            .add_stop(1.0, Color::TRANSPARENT),
                    ))),
                    border: Border::default().rounded(corners),
                    ..container::Style::default()
                })
                .into(),
            };
        let under = if has_song {
            now_playing::color_at(
                artwork,
                prefs,
                ((rect.y + cover_height - bg.y) / bg.height.max(1.0)).clamp(0.0, 1.0),
            )
        } else {
            Color::TRANSPARENT
        };
        let fade = iced::gradient::Linear::new(iced::Radians(std::f32::consts::PI))
            .add_stop(0.0, Color::TRANSPARENT)
            .add_stop(0.97, under);
        // The fade runs 2 px past the image so its last, pixel-snapped row
        // never peeks out. A stack is as big as its first layer.
        let mut cover = stack![
            Space::new().width(rect.width).height(cover_height + 2.0),
            image,
        ];
        // The artwork fades in its own pixels; the thumbnail that stands in
        // for it fades into `under`.
        if artwork.is_none() {
            cover = cover.push(
                container(
                    container(Space::new())
                        .width(rect.width)
                        .height(cover_height * 0.38 + 2.0)
                        .style(move |_| container::Style {
                            background: Some(Background::Gradient(iced::Gradient::Linear(fade))),
                            ..container::Style::default()
                        }),
                )
                .align_bottom(cover_height + 2.0),
            );
        }
        let cover = if prefs.player_style == trop::settings::settings_store::PlayerStyle::Card {
            self.card_cover(rect.width, bottom - (243.0 + shift) * u - 26.0 * u, u)
        } else {
            cover.into()
        };
        let cover = clickable(cover);

        // Title and actions, 32 pt in from the sides.
        let side = 32.0 * u;
        let title_size = 22.0 * u;
        let artist_size = 17.0 * u;
        let downloaded = song.is_some_and(|song| self.downloads.saved.contains(&song.video_id));
        let actions_width = (if downloaded { 34.0 } else { 0.0 } + 40.0 + 12.0 + 40.0) * u;
        let words = rect.width - 2.0 * side - actions_width - 8.0;
        let (title, artist): (Element<'a, Message>, Element<'a, Message>) = match song {
            Some(song) => (
                marquee::marquee(
                    &song.title,
                    title_size,
                    words,
                    theme::weight(Weight::Bold),
                    theme::text(),
                    false,
                ),
                self.artist_link(song, words, artist_size),
            ),
            None => (
                text("The Den Is Quiet")
                    .size(title_size)
                    .font(theme::weight(Weight::Bold))
                    .into(),
                text("Pick a song to get some tails wagging")
                    .size(artist_size)
                    .color(theme::secondary())
                    .into(),
            ),
        };
        let words = clickable(
            container(column![title, artist].spacing(1.0 * u))
                .width(Length::Fill)
                .into(),
        );
        let mut actions = row![].spacing(12.0 * u).align_y(Alignment::Center);
        if downloaded {
            // Swift `DownloadedGlyph`: a badge, not a button.
            actions = actions.push(
                container(ui::icon(downloads::icons::DOWNLOAD, 14.0 * u))
                    .center(22.0 * u)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(theme::accent())),
                        border: Border::default().rounded(7.0 * u),
                        ..container::Style::default()
                    }),
            );
        }
        if let Some(song) = song {
            actions = actions
                .push(self.phone_like(song, u))
                .push(transport_button(
                    song_menu::icons::MORE,
                    24.0 * u,
                    Some(Message::MoreMenu),
                ));
        }
        let title_row = row![words, actions].spacing(8).align_y(Alignment::Center);

        // The line being sung (Swift `PlayerLyricPreview`).
        let time = player.seeking.unwrap_or(player.position);
        let line = song
            .and_then(|song| self.lyrics.as_ref().filter(|(id, _)| *id == song.video_id))
            .and_then(|(_, lyrics)| match lyrics {
                Load::Loaded(lyrics) => now_playing::current_line(
                    lyrics,
                    time + self.settings.prefs.lyrics_offset_seconds,
                ),
                _ => None,
            });
        let lyric: Element<'a, Message> = match line {
            Some(line) => {
                let size = 15.0 * u;
                let alignment = match self.settings.prefs.lyrics_alignment {
                    trop::settings::settings_store::LyricsAlignment::Left => Alignment::Start,
                    trop::settings::settings_store::LyricsAlignment::Center => Alignment::Center,
                    trop::settings::settings_store::LyricsAlignment::Right => Alignment::End,
                };
                container(
                    text(ui::fit(line, rect.width - 2.0 * side, size))
                        .size(size)
                        .font(theme::weight(Weight::Medium))
                        .color(Color {
                            a: 0.82,
                            ..theme::text()
                        })
                        .wrapping(text::Wrapping::None),
                )
                .align_x(alignment)
                .width(Length::Fill)
                .into()
            }
            None => Space::new().into(),
        };

        // The timeline, the times and the speed chip.
        let duration = player.duration.max(0.0);
        let seek = slider(
            0.0..=duration.max(0.001),
            time.min(duration),
            Message::Seeking,
        )
        .on_release(Message::Seek)
        .step(0.5)
        .height(SLIDER)
        .style(panel_slider_style);
        let time_size = (12.0 * u).max(10.0);
        let clock = |seconds: f64| {
            text(ui::clock(seconds))
                .size(time_size)
                .color(theme::secondary())
        };
        // Swift's chip: accent-filled away from 1×; the open dial stands in for it.
        let rate = self.speed.rate;
        let changed = (rate - 1.0).abs() > 0.001;
        let shown = 1.0 - dial.clamp(0.0, 1.0);
        let speed = button(
            text(PlaybackSpeed::label(rate))
                .size(time_size)
                .font(theme::weight(Weight::Bold)),
        )
        .padding([3.0 * u, 9.0 * u])
        .on_press_maybe((has_song && shown == 1.0).then_some(Message::SpeedDial(true)))
        .style(move |_, status| {
            let (fill, edge) = if changed {
                (
                    Color {
                        a: 0.55,
                        ..theme::accent()
                    },
                    theme::accent(),
                )
            } else if status == button::Status::Hovered {
                (
                    Color::from_rgba(1.0, 1.0, 1.0, 0.22),
                    Color::from_rgba(1.0, 1.0, 1.0, 0.2),
                )
            } else {
                (
                    Color::from_rgba(1.0, 1.0, 1.0, 0.14),
                    Color::from_rgba(1.0, 1.0, 1.0, 0.2),
                )
            };
            let fade = |color: Color| Color {
                a: color.a * shown,
                ..color
            };
            button::Style {
                background: Some(Background::Color(fade(fill))),
                border: Border::default()
                    .rounded(crate::theme::PILL)
                    .width(1)
                    .color(fade(edge)),
                text_color: fade(theme::text()),
                ..button::Style::default()
            }
        });
        // Away from 1×: the time left at that speed.
        let end = if changed {
            text(format!("−{}", ui::clock((duration - time).max(0.0) / rate)))
                .size(time_size)
                .color(theme::secondary())
        } else {
            clock(duration)
        };
        let times = row![
            clock(time),
            Space::new().width(Length::Fill),
            speed,
            Space::new().width(Length::Fill),
            end,
        ]
        .align_y(Alignment::Center);

        // The transport: play 34 pt tall (its path is 0.6 of the icon), the
        // skips 28 pt wide, their centres 96 pt apart.
        let play_size = 34.0 * u / 0.6;
        let skip_size = 37.0 * u;
        let slot = |content: Element<'a, Message>| container(content).center_x(96.0 * u);
        let transport = row![
            slot(
                transport_content(
                    self.skip.glyph(true, skip_size, has_song),
                    has_song.then_some(Message::Previous)
                )
                .into()
            ),
            slot(
                transport_content(
                    ui::icon(if playing { icons::PAUSE } else { icons::PLAY }, play_size)
                        .opacity(if has_song { 1.0_f32 } else { 0.3 })
                        .into(),
                    has_song.then_some(Message::TogglePlay),
                )
                .into()
            ),
            slot(
                transport_content(
                    self.skip.glyph(false, skip_size, player.has_next()),
                    player.has_next().then_some(Message::Next)
                )
                .into()
            ),
        ]
        .align_y(Alignment::Center);

        let at = |above: f32, height: f32, inset: f32, content: Element<'a, Message>| {
            container(container(content).center_y(height).width(Length::Fill))
                .padding(Padding {
                    top: (bottom - above * u - height / 2.0).max(0.0),
                    left: inset,
                    right: inset,
                    bottom: 0.0,
                })
                .width(Length::Fill)
        };
        // A stack's first layer gets the stack's size as its minimum: the
        // container lets the cover keep its own height.
        let mut layout = stack![
            container(cover),
            at(243.0 + shift, 52.0 * u, side, title_row.into()),
            at(186.0 + shift, 24.0 * u, side, lyric),
            at(164.0 + shift, SLIDER, 40.0 * u, seek.into()),
            at(137.0 + shift, 24.0 * u, side, times.into()),
            at(
                63.0,
                play_size + 12.0,
                0.0,
                container(transport).center_x(Length::Fill).into()
            ),
        ]
        .width(rect.width)
        .height(rect.height);
        // The dial unfolds downward from 16 pt under the times; its content
        // keeps its size, cut by a hidden scroll area while it unfolds.
        if dial > 0.0 {
            let full = speed_dial::HEIGHT * u;
            let card = speed_dial::view(rate, (duration > 0.0).then_some(duration - time), u);
            let card = iced::widget::scrollable(container(card).height(full))
                .direction(iced::widget::scrollable::Direction::Vertical(
                    iced::widget::scrollable::Scrollbar::hidden(),
                ))
                .height(full * dial.min(1.0));
            layout = layout.push(container(card).padding(Padding {
                top: (bottom - (109.0 + shift) * u).max(0.0),
                left: 22.0 * u,
                right: 22.0 * u,
                bottom: 0.0,
            }));
        }
        container(layout)
            .padding(Padding {
                top: rect.y,
                left: rect.x,
                ..Padding::ZERO
            })
            .into()
    }

    /// The phone cover's height in `rect`: what the rows under it leave, 58%
    /// of a phone-shaped rect; the open speed dial takes its room from it.
    fn cover_height(&self, rect: iced::Rectangle) -> f32 {
        let u = rect.width / now_playing::PHONE.width;
        let shift = speed_dial::ROOM * self.speed_dial.map_or(0.0, |dial| dial.amount());
        let below = now_playing::PHONE.height * (1.0 - now_playing::COVER_SHARE) * u;
        (rect.height - below - shift * u).max(rect.height * 0.3)
    }

    /// Where the full player's Immersive cover lies, Swift's landscape one:
    /// from the window's top left corner, under the sidebar and the top bar,
    /// to the cards' start plus a gap, and 15% past where the column's cover
    /// ends, so the title sits on its last, faint part. `left` is the full
    /// player's column.
    fn bleed_rect(&self, left: iced::Rectangle) -> iced::Rectangle {
        iced::Rectangle::new(
            Point::ORIGIN,
            Size::new(
                left.x + left.width + 2.0 * now_playing::GAP,
                left.y + self.cover_height(left) * 1.15,
            ),
        )
    }

    /// The Immersive cover over `rect`, its right edge fading by `side`
    /// (0 to 1), its top corners rounded by `radius`.
    fn bleed_cover(&self, rect: iced::Rectangle, side: f32, radius: f32) -> Element<'_, Message> {
        match self.current_artwork() {
            Some(artwork)
                if self.settings.prefs.player_style
                    == trop::settings::settings_store::PlayerStyle::Immersive =>
            {
                bleed::cover(&artwork.image, rect, side, radius)
            }
            _ => Space::new().into(),
        }
    }

    /// Swift's Card cover: a square 32 pt in from the sides, rounded 16 pt,
    /// with a shadow, centred in the `height` above the title, 12 pt in from
    /// its top and bottom.
    fn card_cover<'a>(&'a self, width: f32, height: f32, u: f32) -> Element<'a, Message> {
        let side = (width - 64.0 * u).min(height - 24.0 * u).max(0.0);
        let radius = 16.0 * u;
        let cover: Element<'a, Message> =
            match (self.current_artwork(), self.player.song()) {
                (Some(artwork), _) => iced::widget::image(artwork.image.clone())
                    .width(side)
                    .height(side)
                    .border_radius(radius)
                    .into(),
                (None, Some(song)) => {
                    ui::cover(&self.covers, song.thumbnail_url.as_deref(), side, radius)
                }
                (None, None) => container(ui::icon(song_menu::icons::NOTE, 56.0 * u).style(
                    |_, _| svg::Style {
                        color: Some(theme::secondary()),
                    },
                ))
                .center(side)
                .into(),
            };
        let square = container(cover).style(move |_| container::Style {
            background: Some(Background::Color(theme::pressed())),
            border: Border::default().rounded(radius),
            shadow: iced::Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.35),
                offset: iced::Vector::new(0.0, 12.0 * u),
                blur_radius: 24.0 * u,
            },
            ..container::Style::default()
        });
        container(square)
            .center_x(width)
            .center_y(height.max(0.0))
            .into()
    }

    /// Swift `PlayerLikeButton`: a 26 pt heart, red when liked.
    fn phone_like<'a>(&'a self, song: &'a SongItem, u: f32) -> Element<'a, Message> {
        if !matches!(self.session, Session::SignedIn(_)) {
            return Space::new().into();
        }
        let liked = self.liked.contains(&song.video_id);
        let (glyph, tint) = if liked {
            (
                song_menu::icons::HEART_FILL,
                Color::from_rgb8(0xFF, 0x3B, 0x30),
            )
        } else {
            (song_menu::icons::HEART, theme::text())
        };
        button(
            container(
                ui::icon(glyph, 30.0 * u).style(move |_, _| svg::Style { color: Some(tint) }),
            )
            .center(40.0 * u),
        )
        .padding(0)
        .on_press(Message::Like(Box::new(song.clone()), !liked))
        .style(|_, status| button::Style {
            background: (status == button::Status::Hovered)
                .then_some(Background::Color(theme::hover())),
            border: Border::default().rounded(crate::theme::PILL),
            ..button::Style::default()
        })
        .into()
    }

    /// The artist under the title, opening their page; an error or
    /// "Loading…" in its place while the song starts.
    fn artist_link<'a>(
        &'a self,
        song: &'a SongItem,
        width: f32,
        size: f32,
    ) -> Element<'a, Message> {
        let player = &self.player;
        match (&player.error, player.starting) {
            (Some(error), _) => text(ui::fit(error, width, size))
                .size(size)
                .color(theme::secondary())
                .into(),
            (None, true) => text("Loading…").size(size).color(theme::secondary()).into(),
            // ponytail: several artists open the first; the song menu asks which.
            (None, false) => button(
                text(ui::fit(&ui::artists(&song.artists), width, size))
                    .size(size)
                    .wrapping(text::Wrapping::None),
            )
            .padding(0)
            .on_press_maybe(
                song_menu::named_artists(song)
                    .first()
                    .map(|artist| Message::OpenArtist((*artist).clone())),
            )
            .style(|_, status| button::Style {
                text_color: if status == button::Status::Hovered {
                    theme::text()
                } else {
                    theme::secondary()
                },
                ..button::Style::default()
            })
            .into(),
        }
    }
}

/// Height of the phone player's sliders, their touch area.
const SLIDER: f32 = 16.0;
const PANEL_RADIUS: f32 = 26.0;
/// How long the bar takes to grow into the full player, and back.
const MORPH: Duration = Duration::from_millis(420);
/// How long the sidebar takes to fold or unfold.
const FOLD: Duration = Duration::from_millis(220);
/// The sidebar's tab platter sliding to the tab clicked.
const NAV_SLIDE: Duration = Duration::from_millis(320);

/// Keys that act anywhere, unless a text field took them: Space plays or
/// pauses, Escape closes the queue or Now Playing, Alt+Left goes back.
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
        keyboard::Key::Character("k" | "f") if modifiers.command() => Some(Message::FocusSearch),
        _ => None,
    }
}

/// Thin white rail, filled part solid; the knob shows on hover and drag.
/// The phone player's sliders: a thick rounded track, the knob on hover.
fn panel_slider_style(theme: &iced::Theme, status: slider::Status) -> slider::Style {
    let mut style = seek_style(theme, status);
    style.rail.width = 6.0;
    style.rail.border = Border::default().rounded(3);
    style.rail.backgrounds.1 = Background::Color(Color {
        a: 0.25,
        ..theme::text()
    });
    style
}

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

fn explore_covers(sections: &[ExploreSection]) -> Vec<String> {
    sections
        .iter()
        .flat_map(|section| section.items.iter().take(12))
        .filter_map(|item| item.thumbnail_url().map(str::to_owned))
        .collect()
}

/// Dev aid: WOOF_PAGE opens a page over Home at start: `explore`,
/// `search`, `settings`, `liked`, `top100`, `downloads`, `album:ID`, `artist:ID`,
/// `playlist:ID`, `podcast:ID` or `settings:TAB` (`settings:lyrics`).
fn dev_route() -> Option<Route> {
    let page = std::env::var("WOOF_PAGE").ok()?;
    match page.split_once(':') {
        Some(("album", id)) => Some(Route::Album(id.to_owned())),
        Some(("artist", id)) => Some(Route::Artist(id.to_owned())),
        Some(("playlist", id)) => Some(Route::Playlist(id.to_owned())),
        Some(("podcast", id)) => Some(Route::Podcast(id.to_owned())),
        Some(("settings", tab)) => settings::Tab::named(tab).map(Route::SettingsTab),
        _ => match page.as_str() {
            "liked" => Some(Route::LikedSongs),
            "top100" => Some(Route::TopSongs),
            "downloads" => Some(Route::Downloads),
            "explore" => Some(Route::Explore),
            "search" => Some(Route::Search),
            "settings" => Some(Route::Settings),
            "equalizer" => Some(Route::Equalizer),
            "history" => Some(Route::History),
            "profile" => Some(Route::Profile),
            "activity" => Some(Route::Activity),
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

/// A link the app was started with: `woofmusic <link>`, or the
/// `woofmusic://open?url=<link>` the desktop file hands over.
fn launch_link() -> Option<String> {
    let arg = std::env::args().nth(1)?;
    if arg.starts_with("woofmusic:") {
        trop::utilities::music_link::MusicLink::wrapped_link(&arg)
    } else {
        is_music_link(&arg).then_some(arg)
    }
}

/// Swift `SearchViewModel.submit`: a link opens instead of being searched.
fn is_music_link(text: &str) -> bool {
    trop::utilities::music_link::MusicLink::parse(text).is_some()
        || trop::odesli::odesli::Odesli::is_convertible(text)
}

/// Dev aid: WOOF_MENU=1 opens the playing song's menu;
/// =radio, =new-playlist, =details and =artists open those pages of it; =share-card its studio;
/// =more, =go-to and =remove its submenus; =speed the speed dial.
/// Runs once a song starts, or at launch on a restored queue.
fn dev_menu() -> Task<Message> {
    let page = |page| {
        Task::done(Message::MoreMenu).chain(Task::done(Message::MenuAction(
            song_menu::Action::Open(page),
        )))
    };
    match std::env::var("WOOF_MENU").as_deref() {
        Ok("more") => page(song_menu::Page::More),
        Ok("go-to") => page(song_menu::Page::GoTo),
        Ok("remove") => page(song_menu::Page::Remove),
        Ok("speed") => Task::done(Message::SpeedDial(true)),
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

/// Dev aid: WOOF_SLIDE=0.4 holds Home and Explore that far slid (0 Home, 1 Explore).
fn dev_slide() -> Option<f32> {
    std::env::var("WOOF_SLIDE").ok()?.parse().ok()
}

/// Dev aid: WOOF_SIZE=880x560 sets the window size.
fn dev_size() -> Option<Size> {
    let size = std::env::var("WOOF_SIZE").ok()?;
    let (width, height) = size.split_once('x')?;
    Some(Size::new(width.parse().ok()?, height.parse().ok()?))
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

/// Round icon button of the player bar; dimmed when there is nothing to do.
/// A short message centred above the player bar.
fn notice_view(notice: &str) -> Element<'_, Message> {
    container(
        container(text(notice).size(14).font(theme::weight(Weight::Medium)))
            .padding([8, 16])
            .style(|_| container::Style {
                background: Some(Background::Color(Color::from_rgba(0.11, 0.11, 0.12, 0.94))),
                border: Border::default().rounded(18),
                text_color: Some(theme::text()),
                ..container::Style::default()
            }),
    )
    .center_x(Length::Fill)
    .align_bottom(Length::Fill)
    .padding(Padding {
        bottom: theme::FAB + 2.0 * theme::INSET + 8.0,
        ..Padding::ZERO
    })
    .into()
}

/// `content`, opening the full player on a click while a song is loaded.
fn opens_player(content: Element<'_, Message>, has_song: bool) -> Element<'_, Message> {
    if has_song {
        mouse_area(content)
            .on_press(Message::ToggleNowPlaying)
            .interaction(iced::mouse::Interaction::Pointer)
            .into()
    } else {
        content
    }
}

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
        .padding(6)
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
    /// `quote.bubble`.
    pub const LYRICS: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 4.5c-4.7 0-8.3 2.9-8.3 6.6 0 2 1 3.8 2.7 5l-.7 3.4 3.9-2c.8.2 1.6.3 2.4.3 4.7 0 8.3-2.9 8.3-6.7S16.7 4.5 12 4.5z" fill="none" stroke="#fff" stroke-width="2" stroke-linejoin="round"/><g fill="#fff"><circle cx="9.6" cy="10.4" r="1.4"/><circle cx="14.2" cy="10.4" r="1.4"/></g><path d="M11 10.4c0 1.3-.6 2.3-1.7 2.9M15.6 10.4c0 1.3-.6 2.3-1.7 2.9" fill="none" stroke="#fff" stroke-width="1.4" stroke-linecap="round"/></svg>"##;
    /// `list.bullet`.
    pub const QUEUE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="#fff"><circle cx="5" cy="6.5" r="1.6"/><circle cx="5" cy="12" r="1.6"/><circle cx="5" cy="17.5" r="1.6"/></g><path d="M9.5 6.5H20M9.5 12H20M9.5 17.5H20" stroke="#fff" stroke-width="2" stroke-linecap="round"/></svg>"##;
    pub const HEART: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 20.5s-7.5-4.6-9.3-9.2C1.4 8 3.4 4.5 7 4.5c2.1 0 3.6 1.1 5 3 1.4-1.9 2.9-3 5-3 3.6 0 5.6 3.5 4.3 6.8-1.8 4.6-9.3 9.2-9.3 9.2z" fill="#fff"/></svg>"##;
    pub const TROPHY: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M7 3h10v2h3.2a.8.8 0 0 1 .8.8V8a4 4 0 0 1-4.3 4A5 5 0 0 1 13 14.9V18h3a1 1 0 0 1 1 1v2H7v-2a1 1 0 0 1 1-1h3v-3.1A5 5 0 0 1 7.3 12 4 4 0 0 1 3 8V5.8a.8.8 0 0 1 .8-.8H7zm0 4H5v1a2 2 0 0 0 2 2zm10 0v3a2 2 0 0 0 2-2V7z" fill="#fff"/></svg>"##;
    pub const BACK: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M15 5l-7 7 7 7" fill="none" stroke="#fff" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;
}

/// Swift `isPodcastEpisode`: its speed and position are kept apart from songs.
fn is_episode(song: &SongItem) -> bool {
    song.music_video_type.as_deref() == Some("MUSIC_VIDEO_TYPE_PODCAST_EPISODE")
}

#[cfg(test)]
mod tests {
    use super::*;
    use trop::audio::sleep_timer::SleepTimer;
    use trop::networking::models::yt_item::YTArtist;
    use trop::playback::playback_state_service::{PlayRecord, save};

    fn app() -> App {
        let services = Services::for_test();
        App {
            profiles: Registry::default(),
            switching: false,
            morph: None,
            fold: None,
            nav_slide: None,
            speed_dial: None,
            search_open: None,
            search_closed: None,
            settings: settings::State::new(&services),
            lyrics_extras: lyrics::State::new(&services),
            services,
            maximized: false,
            stack: vec![Entry {
                route: Route::Home,
                offset: 0.0,
            }],
            home: home::Home::default(),
            explore: None,
            explore_family: None,
            details: HashMap::new(),
            search: search::State::default(),
            covers: HashMap::new(),
            library: None,
            library_filter: None,
            syncing: false,
            player: Player::default(),
            now_playing: false,
            queue_open: false,
            lyrics_open: false,
            lyrics: None,
            queue_list: virtual_list::State::default(),
            queue_drag: None,
            artwork: None,
            plays: PlaybackStateService::default(),
            transitions: None,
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
    fn typing_in_the_top_bar_opens_search_once() {
        // Typing waits on a tokio timer before asking for suggestions.
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let _guard = runtime.enter();
        let mut app = app();
        let _ = app.update(Message::SearchFor("d".into()));
        let _ = app.update(Message::SearchFor("da".into()));
        assert_eq!(*app.route(), Route::Search);
        assert_eq!(app.stack.len(), 2);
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
    fn escape_in_settings_steps_back_a_page_at_a_time() {
        let mut app = app();
        let _ = app.update(Message::Tab(Route::Explore));
        let _ = app.update(Message::Navigate(Route::Settings));
        let _ = app.update(Message::Navigate(Route::SettingsTab(
            settings::Tab::named("appearance").expect("a tab"),
        )));
        let _ = app.update(Message::Dismiss);
        assert_eq!(*app.route(), Route::Settings);
        let _ = app.update(Message::Dismiss);
        assert_eq!(*app.route(), Route::Explore);
    }

    #[test]
    fn top_level_pages_have_titles_and_detail_pages_none() {
        assert_eq!(Route::Home.title(), Some("Home"));
        assert_eq!(Route::Activity.title(), Some("New Releases"));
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
    fn menu_views_build_for_odd_songs_in_the_smallest_window() {
        let timer = SleepTimer::default();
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
        ] {
            for downloaded in [false, true] {
                let menu = song_menu::Menu {
                    song: odd.clone(),
                    at: Point::new(870.0, 550.0),
                    queue_index: Some(0),
                    page: page.clone(),
                    opened_at: Point::new(880.0, 600.0),
                };
                let _ = song_menu::view(
                    &menu,
                    song_menu::Context {
                        liked: false,
                        downloaded,
                        downloading: false,
                        account: false,
                        playing: false,
                        sleep: &timer,
                        room: None,
                        guest: false,
                        pinned: false,
                        lyrics: true,
                        window: Size::new(880.0, 560.0),
                    },
                );
            }
        }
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
        let _ = app.update(Message::PlaylistEdit(Msg::CoverPicked(
            "A".into(),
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
        app.stack.push(Entry {
            route: Route::History,
            offset: 0.0,
        });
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
            cover: iced::widget::image::Handle::from_rgba(1, 1, vec![0; 4]),
            colors: [[0.0; 3]; 2],
        };
        let _ = app.update(Message::Artwork("B".into(), Some(artwork())));
        let _ = app.update(Message::Artwork("A".into(), Some(artwork())));
        assert!(app.current_artwork().is_some());
    }

    #[test]
    fn a_failed_resolve_shows_the_error_and_a_stale_one_is_ignored() {
        let mut app = app();
        play(&mut app, "A");
        let stale = app.player.request;
        play(&mut app, "B");
        let _ = app.update(Message::Resolved(stale, Err("old".into())));
        assert!(app.player.starting && app.player.error.is_none());
        let _ = app.update(Message::Resolved(app.player.request, Err("gone".into())));
        assert!(!app.player.starting);
        assert_eq!(app.player.error.as_deref(), Some("gone"));
        // Previous and Next at the ends of a one-song queue do nothing harmful.
        let _ = app.update(Message::Previous);
        let _ = app.update(Message::Next);
        assert_eq!(app.player.queue.index, 0);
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
        let _ = app.update(Message::SignInDone(false));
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
