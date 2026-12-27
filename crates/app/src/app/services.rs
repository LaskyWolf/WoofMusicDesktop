//! The app's link to YouTube Music and libmpv: loads pages, covers and streams.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::SystemTime;

use iced::widget::image;
use swiftytube::auth::account_info::AccountInfo;
use swiftytube::auth::auth_state::AuthState;
use swiftytube::auth::profile_storage::{self, Registry, SavedProfile};
use swiftytube::auth::secure_store::{SecureAuthStore, SecureStore};
use swiftytube::auth::session_importer::SessionImporter;
use swiftytube::core::swiftytube_config::SwiftyTubeConfig;
use swiftytube::core::youtube_client::YouTubeClient;
use swiftytube::core::youtube_locale::YouTubeLocale;
use swiftytube::networking::artwork_urls::ArtworkURLs;
use swiftytube::networking::http_client::Session;
use swiftytube::networking::inner_tube_client::InnerTubeClient;
use swiftytube::networking::inner_tube_error::InnerTubeError;
use swiftytube::streaming::client_fallback_chain::ClientFallbackChain;
use swiftytube::streaming::client_health::UnplayableKind;
use swiftytube::streaming::stream_cache::StreamCache;
use swiftytube::streaming::stream_error::StreamError;
use swiftytube::streaming::stream_fallback::{StreamFallback, StreamResolveRequest};
use swiftytube::streaming::stream_resolver::{StreamResolveOptions, StreamResolveProviders};
use swiftytube::sync::incremental_sync_service::IncrementalSyncService;
use swiftytube::sync::library_sync_store::LibrarySyncStore;
use swiftytube::sync::playlist_detail_service::PlaylistDetailService;
use trop::covers::animated_cover_match::{AnimatedCoverQuery, AnimatedCoverShape};
use trop::covers::animated_covers::AnimatedCovers;
use trop::data::database_service::{DatabaseService, LibrarySongSort, TopPeriod};
use trop::data::entities::format_entity::FormatEntity;
use trop::data::entities::playlist_entity::PlaylistEntity;
use trop::data::entities::song_entity::SongEntity;
use trop::detail::album_detail_parser::AlbumDetailParser;
use trop::detail::artist_detail_parser::ArtistDetailParser;
use trop::detail::playlist_detail_parser::PlaylistDetailParser;
use trop::detail::podcast_detail_parser::PodcastDetailParser;
use trop::detail::saved_playlist;
use trop::explore::explore_view_model::{ExploreViewModel, NewReleases};
use trop::explore::for_you::ForYou;
use trop::home::home_view_model::{HomeViewModel, SavedHome};
use trop::integrations::sponsor_block::sponsor_block::{self, Segment};
use trop::network::models::home_page::{ExploreSection, HomePageChip, HomeSection};
use trop::network::models::yt_item::{
    AlbumItem, ArtistItem, PlaylistItem, PodcastItem, SongItem, YTItem,
};
use trop::player::block_list::BlockList;
use trop::player::lyrics::lyrics_manager::{LyricSearchResult, LyricsManager};
use trop::player::lyrics::lyrics_service::{LyricLine, LyricsService, LyricsSong};
use trop::player::lyrics::lyrics_view::{self, InstrumentalGap};
use trop::player::lyrics::providers::lyrics_provider::LyricsQuery;
use trop::player::lyrics::romanizer::lyrics_romanizer::LyricsRomanizer;
use trop::player::lyrics::translator::{self, Outcome};
use trop::player::music_videos::VIDEO_FILTER;
use trop::player::now_playing::Queue;
use trop::player::playback_state_service::{PlayRecord, save};
use trop::player::player_controller::PlayerController;
use trop::player::youtube_history_report::YouTubeHistoryReport;
use trop::search::search_parser::{SearchParser, SearchSection};
use trop::search::search_service::{SearchService, Suggestions};
use trop::search::search_view_model;

use trop::comments::comments_service::CommentsService;
use trop::data::cover_cache::CoverCache;
use trop::detail::artist_kind_service;
use trop::detail::page_fonts;
use trop::detail::title_font::PageFacts;
use trop::downloads::download_covers::LocalSong;
use trop::downloads::download_manager::{DownloadManager, Resolved};
use trop::downloads::downloaded_collections::{DownloadedCollections, SavedPlaylist};
pub(crate) use trop::home::personalization_service::song_item;
use trop::home::personalization_service::{self, RadioOptions};
use trop::library::playlist_song_edits::PlaylistSongEdits;
use trop::library::sync_bridge::SyncBridge;
use trop::library::upload_library::{Sent, UploadLibrary};
use trop::network::connectivity::Connectivity;
use trop::settings::settings_store::{LibrarySort, SettingsStore};
use trop::utilities::ui_image_color_extraction::{self as colors, Rgb};

use crate::account::tv;
use crate::crate_dig::Record;
use crate::wash::Picture;
use crate::{Detail, PlaylistChoices, Route, ui};
use trop::detail::page_look::CoverTones;
use trop::integrations::odesli::odesli::Odesli;
use trop::utilities::music_link::{self, MusicLink};

/// How long a session that can't be renewed waits for the next try.
const RENEW_EVERY: std::time::Duration = std::time::Duration::from_secs(60 * 60);
const NO_SESSION: &str =
    "Sign-in did not finish. Try again, or paste a Cookie header that has SAPISID.";

/// Swift `MusicLinkOpener.open(nil)`: what the app can open.
pub const LINK_HELP: &str = "Woof Music opens YouTube and YouTube Music links to songs, playlists, albums, artists and podcasts, Shazam links to songs, and Spotify and Apple Music links through Odesli.";

/// Where a music link leads.
#[derive(Debug, Clone)]
pub enum LinkTarget {
    Route(Route),
    /// A radio that starts on the linked song.
    Play(Arc<Vec<SongItem>>, usize),
    /// An album or playlist, from its first song.
    PlayAll(Arc<Vec<SongItem>>),
    /// Nothing to play has this name: Search shows what there is.
    Search(String),
}

/// What the Song Details page adds to the song row.
#[derive(Clone, Debug, Default)]
pub struct SongDetails {
    pub duration: Option<i64>,
    pub stream: Option<swiftytube::streaming::playback_result::PlaybackResult>,
    pub format: Option<FormatEntity>,
    pub views: Option<i64>,
}

pub struct Services {
    pub client: Arc<InnerTubeClient>,
    /// `None` when libmpv could not start; the UI says so instead of playing.
    pub player: Option<Arc<PlayerController>>,
    /// The synced library; in memory when the file cannot open.
    pub db: Arc<DatabaseService>,
    pub downloads: DownloadManager,
    pub(crate) sync: SyncBridge,
    lyrics: Arc<LyricsService>,
    providers: StreamResolveProviders,
    http: reqwest::Client,
    covers: CoverCache,
    animated_covers: AnimatedCovers,
    /// A song's YouTube comments.
    pub comments: Arc<CommentsService>,
    /// The app's copy, for the requests that read a setting.
    settings: std::sync::RwLock<SettingsStore>,
    song_order: std::sync::RwLock<SongOrder>,
    /// Home's pages and sections; one load, chip or next page at a time.
    home: tokio::sync::Mutex<HomeViewModel>,
    /// The account's own files on YouTube Music.
    pub uploads: UploadLibrary,
    /// Counts the Home loads started; an answer from an older one is stale.
    home_loads: std::sync::atomic::AtomicU64,
    /// When a report found the session signed out and renewed it.
    renewed: std::sync::Mutex<Option<std::time::Instant>>,
}

/// How Liked Songs is sorted, and the plays My Top 100 counts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SongOrder {
    pub sort: LibrarySongSort,
    pub period: TopPeriod,
}

fn home_model(client: &Arc<InnerTubeClient>) -> tokio::sync::Mutex<HomeViewModel> {
    let mut home = HomeViewModel::new(client.clone());
    home.saved_home = SavedHome::default_path();
    tokio::sync::Mutex::new(home)
}

/// A song's lyrics as Now Playing lists them.
#[derive(Debug)]
pub struct Lyrics {
    /// Without the instrumental markers. Empty: no provider had lyrics.
    pub lines: Vec<LyricLine>,
    /// Each line's romanization, when its script has one.
    pub romanized: Vec<Option<String>>,
    /// The provider that answered, for the credit under the lines.
    pub provider: Option<String>,
    /// Instrumental breaks, after which line they come.
    pub gaps: Vec<InstrumentalGap>,
}

impl Lyrics {
    /// Lines with start times scroll along with the song; others are a plain text.
    pub fn synced(&self) -> bool {
        self.lines.iter().any(|line| line.start_time.is_some())
    }

    /// Word-timed lines, which karaoke fills word by word.
    pub fn has_words(&self) -> bool {
        self.lines.iter().any(|line| line.words.is_some())
    }
}

impl Services {
    pub fn new() -> Arc<Self> {
        let player = match PlayerController::new() {
            Ok(player) => {
                // Dev aid: WOOF_MUTE=1 starts muted.
                if std::env::var("WOOF_MUTE").is_ok() {
                    let _ = player.active_deck().set("mute", "yes");
                }
                Some(Arc::new(player))
            }
            Err(error) => {
                eprintln!("libmpv did not start: {error}");
                None
            }
        };
        let client = Arc::new(InnerTubeClient::new(
            SwiftyTubeConfig::music(),
            AuthState::guest(),
        ));
        let db = Arc::new(match DatabaseService::default_path() {
            Some(path) => DatabaseService::open(&path),
            None => DatabaseService::open_in_memory(),
        });
        std::thread::spawn(|| tv::Store::shared().load());
        let last_sync = IncrementalSyncService::default_defaults_path()
            .unwrap_or_else(|| std::env::temp_dir().join("woofmusic-sync.json"));
        let downloads_dir = DownloadManager::default_dir()
            .unwrap_or_else(|| std::env::temp_dir().join("WoofMusic").join("Downloads"));
        Arc::new(Self {
            downloads: DownloadManager::new(db.clone(), downloads_dir),
            sync: SyncBridge::new(client.clone(), db.clone(), last_sync),
            lyrics: Arc::new(LyricsService::new(
                LyricsManager::new(client.clone(), Session::shared()),
                LyricsService::default_defaults_path()
                    .unwrap_or_else(|| std::env::temp_dir().join("woofmusic-lyrics.json")),
            )),
            comments: Arc::new(CommentsService::new(client.clone())),
            home: home_model(&client),
            uploads: UploadLibrary::new(client.clone(), db.clone()),
            home_loads: Default::default(),
            renewed: Default::default(),
            client,
            player,
            db,
            providers: StreamResolveProviders {
                tv_access_token: Some(Arc::new(|| Box::pin(tv::Store::shared().access_token()))),
                ..StreamResolveProviders::live()
            },
            http: Session::client(),
            covers: CoverCache(dirs::cache_dir().map(|dir| dir.join("WoofMusic").join("Covers"))),
            animated_covers: AnimatedCovers::new(
                dirs::cache_dir()
                    .unwrap_or_else(std::env::temp_dir)
                    .join("WoofMusic")
                    .join("AnimatedCovers"),
                Session::client(),
            ),
            settings: Default::default(),
            song_order: Default::default(),
        })
    }

    /// Hands the settings to the region, lyrics providers and library sync;
    /// later streams, Home loads and plays read them too.
    pub fn apply_settings(&self, settings: &SettingsStore) {
        let (gl, hl) = settings.locale();
        self.client.update_locale(YouTubeLocale::new(gl, hl));
        *self.lyrics.manager.settings.lock().unwrap() = settings.lyrics_settings();
        self.sync.set_options(settings.sync_options());
        crate::theme::set_accent(&settings.accent_name);
        crate::glass::set_frost(settings.glass_frost as f32);
        crate::theme::set_mode(settings.theme_mode);
        // The taskbar icon in the accent; not from tests, which would write
        // to the real data folder.
        #[cfg(all(target_os = "linux", not(test)))]
        crate::desktop_entry::ensure(crate::theme::accent());
        if let Some(player) = &self.player {
            player.set_normalization(settings.audio_normalization);
            player.set_persistent_play_pause(settings.persistent_play_pause);
            player.set_gapless(settings.gapless_playback);
        }
        *self.settings.write().unwrap() = settings.clone();
    }

    fn settings(&self) -> SettingsStore {
        self.settings.read().unwrap().clone()
    }

    /// Fetches `song`'s lyrics from the Trop providers and romanizes them.
    /// A provider that answered without lyrics is not an error: the lines are empty.
    pub async fn lyrics(self: Arc<Self>, song: SongItem) -> Result<Arc<Lyrics>, String> {
        let query = lyrics_song(&song);
        let (lines, gaps) = match self.lyrics.fetch_lyrics(&query).await {
            Ok(lines) => (
                lyrics_view::display_lines(&lines),
                lyrics_view::detect_gaps(&lines),
            ),
            Err(error) if error.is_answer() => (Vec::new(), Vec::new()),
            Err(error) => return Err(error.to_string()),
        };
        let provider = self
            .lyrics
            .state()
            .provider_names
            .get(&song.video_id)
            .cloned();
        blocking(move || {
            let romanized = lines
                .iter()
                .map(|line| LyricsRomanizer::romanize(&line.text))
                .collect();
            Arc::new(Lyrics {
                lines,
                romanized,
                provider,
                gaps,
            })
        })
        .await
        .ok_or_else(|| "Romanizing the lyrics failed".to_owned())
    }

    /// The lines in the language `to`, translated on this computer.
    pub async fn translate(
        self: Arc<Self>,
        lyrics: Arc<Lyrics>,
        to: &'static str,
    ) -> Result<Outcome, String> {
        let lines: Vec<String> = lyrics.lines.iter().map(|it| it.text.clone()).collect();
        blocking(move || translator::translate(&lines, to))
            .await
            .unwrap_or_else(|| Err("The translator stopped.".to_owned()))
    }

    /// Counts the bytes it gets in `done`.
    pub async fn download_languages(
        self: Arc<Self>,
        route: translator::Route,
        done: Arc<AtomicU64>,
    ) -> Result<(), String> {
        translator::download(&self.http, route, &done).await
    }

    /// Asks the providers again, replacing an edited or picked copy.
    pub async fn refetch_lyrics(self: Arc<Self>, song: SongItem) {
        self.lyrics.refetch(&lyrics_song(&song)).await;
    }

    /// The active lyrics as text with `[mm:ss.xx]` stamps, for Edit Lyrics.
    pub fn editable_lyrics(&self, video_id: &str) -> String {
        self.lyrics.editable_text(video_id)
    }

    /// Keeps `text` as the song's lyrics: edited (`provider` `None`) or picked in a search.
    pub fn save_lyrics(&self, video_id: &str, text: &str, provider: Option<&str>) {
        self.lyrics.save_custom(video_id, text, provider);
    }

    /// Every enabled provider's lyrics for `title` by `artist` (Search Lyrics).
    pub async fn search_lyrics(
        self: Arc<Self>,
        title: String,
        artist: String,
        duration: f64,
    ) -> Vec<LyricSearchResult> {
        let query = LyricsQuery {
            video_id: None,
            title,
            artist,
            album: None,
            duration,
        };
        self.lyrics.manager.search_all(&query).await
    }

    /// The lyrics without timestamps, for the clipboard.
    pub fn lyrics_text(&self, video_id: &str) -> Option<String> {
        self.lyrics.plain_text_for_copy(video_id)
    }

    pub fn karaoke_enabled(&self) -> bool {
        self.lyrics.karaoke_enabled()
    }

    /// Saves the karaoke switch; turning it on looks for word-timed lyrics of `song`.
    pub fn set_karaoke(&self, on: bool, song: Option<&SongItem>) {
        self.lyrics.set_karaoke_enabled(on);
        if let Some(song) = song.filter(|_| on) {
            self.lyrics.request_word_timing(&lyrics_song(song));
        }
    }

    /// Bumped when a song's lyrics changed in the background (word timing found).
    pub fn lyrics_refresh_token(&self) -> u64 {
        self.lyrics.state().refresh_token
    }

    // MARK: - Home (Swift `HomeViewModel.load`)

    /// The newest Home load's number.
    pub fn home_generation(&self) -> u64 {
        self.home_loads.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Starts a Home load: answers numbered lower are stale.
    pub fn start_home_load(&self) -> u64 {
        self.home_loads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            + 1
    }

    /// The sections from the library, and the page saved at the last launch
    /// when there is one (`has_page`).
    pub async fn home_start(self: Arc<Self>) -> HomeFeed {
        let settings = self.settings();
        let mut home = self.home.lock().await;
        home.hide_explicit = settings.hide_explicit;
        home.show_quick_picks = settings.show_quick_picks;
        home.reset();
        home.load_local_sections(&self.db, QUICK_PICKS_COUNT);
        home.show_saved_home();
        HomeFeed::of(&home)
    }

    /// The page as it is, filtered again.
    pub async fn home_again(self: Arc<Self>) -> HomeFeed {
        HomeFeed::of(&*self.home.lock().await)
    }

    /// YouTube's first page, and more pages until Quick Picks shows up.
    /// Offline, the sections from the library still show; the error comes
    /// only when there is nothing at all.
    pub async fn home_fetch(self: Arc<Self>) -> Result<HomeFeed, String> {
        let mut home = self.home.lock().await;
        let result = home.load().await;
        let feed = HomeFeed::of(&home);
        match result {
            Err(error) if feed.sections.is_empty() => Err(error.to_string()),
            _ => Ok(feed),
        }
    }

    /// Daily Discover, community playlists and "Similar to", for an account.
    /// Those of an older `load` may be another account's.
    pub async fn home_phase2(self: Arc<Self>, load: u64) -> HomeFeed {
        let sections = personalization_service::build_phase2_sections(&self.client, &self.db).await;
        let mut home = self.home.lock().await;
        if load == self.home_generation() {
            home.phase2_sections = sections;
        }
        HomeFeed::of(&home)
    }

    /// Opens a mood chip's feed, or closes it (`None` or the open chip).
    pub async fn home_chip(self: Arc<Self>, chip: Option<HomePageChip>) -> HomeFeed {
        let mut home = self.home.lock().await;
        home.toggle_chip(chip).await;
        HomeFeed::of(&home)
    }

    /// The next page of shelves, when YouTube has one.
    pub async fn home_more(self: Arc<Self>) -> HomeFeed {
        let mut home = self.home.lock().await;
        home.load_more_if_needed(0, 0).await;
        HomeFeed::of(&home)
    }

    /// Episode video id → its show's browse id.
    pub fn episode_shows(&self) -> HashMap<String, String> {
        self.db
            .read(|db| {
                db.prepare("SELECT id, podcast_id FROM episode WHERE podcast_id IS NOT NULL")?
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Songs pinned to Quick Picks, newest pin first.
    pub fn pins(&self) -> Vec<SongItem> {
        self.db
            .fetch_speed_dial(None)
            .unwrap_or_default()
            .iter()
            .map(|entry| entry.to_song_item())
            .collect()
    }

    /// Swift `PinState.toggle`.
    pub fn set_pinned(&self, song: &SongItem, pinned: bool) -> Result<(), String> {
        let result = if pinned {
            self.db.pin_to_speed_dial(song)
        } else {
            self.db.remove_from_speed_dial(&song.video_id)
        };
        result.map_err(|error| error.to_string())
    }

    /// Cover at about `px` physical pixels: a saved song's own, or from the
    /// YouTube image CDN.
    pub async fn cover(self: Arc<Self>, url: String, px: i64) -> Option<image::Handle> {
        if let Some(url) = url.strip_suffix(ui::WIDE) {
            let picture = self.picture(url.to_owned(), px).await?;
            return Some(image::Handle::from_bytes(picture));
        }
        if let Some(file) = self.downloads.covers.file_for(&url) {
            let saved = blocking(move || {
                let cover = ::image::open(file).ok()?.into_rgba8();
                Some(small_cover(cover, px as u32))
            });
            if let Some(cover) = saved.await.flatten() {
                return Some(cover);
            }
        }
        // YouTube's video pictures are wide, and can have black bars.
        let is_video =
            reqwest::Url::parse(&url).is_ok_and(|url| url.host_str() == Some("i.ytimg.com"));
        let picture = self.picture(url, px).await?;
        if !is_video {
            return Some(image::Handle::from_bytes(picture));
        }
        blocking(move || {
            let square = square(&picture)?;
            Some(small_cover(square, px as u32))
        })
        .await
        .flatten()
    }

    /// A picture from the web, or saved from it. A song from the user's files
    /// has none there.
    async fn picture(&self, url: String, px: i64) -> Option<Vec<u8>> {
        if url == LIKED_COVER {
            return Some(include_bytes!("../../assets/liked-cover.png").to_vec());
        }
        if LocalSong::is_local(&url) {
            return None;
        }
        let sized = ArtworkURLs::artwork(Some(&url), px).unwrap_or(url);
        let (covers, key) = (self.covers.clone(), sized.clone());
        if let Some(picture) = blocking(move || covers.get(&key)).await.flatten() {
            return Some(picture);
        }
        if Connectivity::is_offline() {
            return None;
        }
        let response = self.http.get(&sized).send().await.ok()?;
        let response = response.error_for_status().ok()?;
        let picture: Vec<u8> = response.bytes().await.ok()?.into();
        let (covers, saved) = (self.covers.clone(), picture.clone());
        blocking(move || covers.put(&sized, &saved)).await;
        Some(picture)
    }

    /// Swift: the image cache's size limit. Runs once, at the start.
    pub async fn trim_covers(self: Arc<Self>) {
        let covers = self.covers.clone();
        blocking(move || covers.trim()).await;
    }

    /// Explore's feed for the country in Content.
    pub async fn load_explore(self: Arc<Self>) -> Result<Explore, String> {
        let country = self.settings().content_country;
        let mut explore = ExploreViewModel::new(self.client.clone(), &country);
        explore.load().await.map_err(|error| error.to_string())?;
        ForYou::lead(&mut explore.sections);
        Ok((explore.sections, explore.new_releases))
    }

    /// YouTube Music's results with the artist hero lifted out, and the
    /// library's matches (empty when the database cannot be read).
    pub async fn search(self: Arc<Self>, query: String) -> Result<crate::search::Results, String> {
        let db = self.db.clone();
        let local_query = query.clone();
        // Starts at once, so the library is read while YouTube answers.
        let library =
            tokio::task::spawn_blocking(move || SearchService::local_search(&db, &local_query));
        let mut sections = self.web_search(&query, None).await?;
        let hero = search_view_model::extract_hero(&mut sections, &query);
        Ok(crate::search::Results {
            sections,
            hero,
            library: library.await.ok().and_then(Result::ok).unwrap_or_default(),
        })
    }

    /// YouTube Music's results for `query`, as the parser reads them.
    async fn web_search(
        &self,
        query: &str,
        filter: Option<&str>,
    ) -> Result<Vec<SearchSection>, String> {
        let filter = filter.map(str::to_owned);
        let json = SearchService::new(self.client.clone())
            .search(query, filter, YouTubeClient::WEB_REMIX)
            .await
            .map_err(|error| error.to_string())?;
        Ok(SearchParser::parse_search_results(&json))
    }

    /// What YouTube's Videos filter finds. The results show without it too.
    pub async fn search_videos(self: Arc<Self>, query: String) -> Vec<SearchSection> {
        let found = self.web_search(&query, Some(VIDEO_FILTER)).await;
        found.unwrap_or_else(|error| {
            log::warn!("The video search failed: {error}");
            Vec::new()
        })
    }

    /// Songs for a sleep session, shuffled: one of YouTube Music's first
    /// sleep playlists, a different one most nights.
    pub async fn sleep_songs(self: Arc<Self>) -> Result<Vec<SongItem>, String> {
        // The search filter for YouTube Music's own playlists.
        const FEATURED: &str = "EgeKAQQoADgBagwQDhAKEAMQBRAJEAQ%3D";
        let sections = self.web_search("sleep", Some(FEATURED)).await?;
        let mut ids: Vec<&str> = (sections.iter().flat_map(|section| &section.items))
            .filter_map(|item| match item {
                YTItem::Playlist(playlist) => Some(playlist.id.as_str()),
                _ => None,
            })
            .take(8)
            .collect();
        fastrand::shuffle(&mut ids);
        for id in ids.into_iter().take(3) {
            let service = PlaylistDetailService::new(&self.client);
            let Ok(info) = PlaylistDetailParser::load(&service, id).await else {
                continue;
            };
            let mut songs = info.songs;
            songs.retain(|song| song.is_available() && !BlockList::shared().blocks(song));
            if !songs.is_empty() {
                fastrand::shuffle(&mut songs);
                return Ok(songs);
            }
        }
        Err("no playlist with songs".to_owned())
    }

    /// YouTube Music's completions for `query` in the content country.
    pub async fn suggestions(self: Arc<Self>, query: String) -> Suggestions {
        let country = self.settings().content_country;
        SearchService::new(self.client.clone())
            .suggestions(&query, &country)
            .await
            .unwrap_or_default()
    }

    /// Latest play per song, for the Recently Played sort.
    pub async fn recency(self: Arc<Self>) -> HashMap<String, std::time::SystemTime> {
        let db = self.db.clone();
        blocking(move || db.fetch_history(Some(200)))
            .await
            .and_then(Result::ok)
            .map(|entries| search_view_model::recency_map(&entries))
            .unwrap_or_default()
    }

    pub fn song_order(&self) -> SongOrder {
        *self.song_order.read().unwrap()
    }

    pub fn set_song_order(&self, order: SongOrder) {
        *self.song_order.write().unwrap() = order;
    }

    /// The data of an album, artist, playlist or mood page.
    pub async fn load_detail(self: Arc<Self>, route: Route) -> Result<Detail, String> {
        let client = &self.client;
        match route {
            Route::Album(id) => AlbumDetailParser::load(client, &id)
                .await
                .map(Detail::album)
                .map_err(|error| error.to_string()),
            Route::Artist(id) => ArtistDetailParser::load(client, &id)
                .await
                .map(Detail::artist)
                .map_err(|error| error.to_string()),
            Route::Playlist(id) => self.load_playlist(id).await,
            Route::Podcast(id) => PodcastDetailParser::load(client, &id)
                .await
                .map(Detail::podcast)
                .map_err(|error| error.to_string()),
            Route::Mood(mood) if ForYou::is(&mood) => {
                let sections = ForYou::sections(client, self.db.clone()).await;
                if sections.is_empty() {
                    Err("Songs show up here once you play or like some.".to_owned())
                } else {
                    Ok(Detail::Mood(sections))
                }
            }
            Route::Mood(mood) => {
                let sections = ExploreViewModel::load_mood_detail(client, &mood).await;
                if sections.is_empty() {
                    Err(format!("{} has nothing to show.", mood.title))
                } else {
                    Ok(Detail::Mood(ExploreViewModel::mood_order(sections)))
                }
            }
            Route::LikedSongs | Route::TopSongs => self.load_library_songs(route).await,
            Route::Uploads => {
                let mut problem = None;
                if self.client.can_manage_uploads() && !Connectivity::is_offline() {
                    problem = self.uploads.refresh().await.err();
                }
                let sort = self.song_order().sort;
                let songs = blocking(move || self.db.fetch_uploaded_songs(sort))
                    .await
                    .ok_or("The library could not be read.")?
                    .map_err(|error| error.to_string())?;
                match problem {
                    Some(problem) if songs.is_empty() => Err(problem),
                    problem => {
                        if let Some(problem) = problem {
                            log::warn!("Loading the uploads failed: {problem}");
                        }
                        let songs = songs.iter().map(song_item).collect();
                        Ok(Detail::Songs(Arc::new(songs)))
                    }
                }
            }
            Route::Similar(id) => {
                let options = RadioOptions::default();
                let (songs, _) = personalization_service::fetch_radio(client, &id, options).await?;
                Ok(Detail::Songs(Arc::new(
                    songs
                        .into_iter()
                        .filter(|song| song.video_id != id)
                        .collect(),
                )))
            }
            Route::Downloads => {
                let this = self.clone();
                let tracks = blocking(move || this.downloads.tracks())
                    .await
                    .ok_or("Downloads could not be read.")?
                    .map_err(|error| error.to_string())?;
                Ok(Detail::Songs(Arc::new(
                    tracks
                        .iter()
                        .map(crate::downloads::downloads::song)
                        .collect(),
                )))
            }
            Route::Home
            | Route::Explore
            | Route::Library
            | Route::SettingsTab(_)
            | Route::Equalizer
            | Route::Profile
            | Route::History
            | Route::Search => Err("Not a detail page.".to_owned()),
        }
    }

    /// A playlist from YouTube, saved for offline; the saved copy when YouTube fails.
    async fn load_playlist(self: Arc<Self>, id: String) -> Result<Detail, String> {
        let client = &self.client;
        let db = self.db.clone();
        match PlaylistDetailParser::load(&PlaylistDetailService::new(client), &id).await {
            Ok(info) => {
                // Not waited for: a long playlist takes a while to save.
                let copy = info.clone();
                tokio::task::spawn_blocking(move || {
                    if let Err(error) = saved_playlist::save(&db, &copy) {
                        log::warn!("Could not save a playlist: {error}");
                    }
                });
                Ok(Detail::playlist(info))
            }
            // The copy from the last visit, offline or when YouTube fails.
            Err(error) => blocking(move || saved_playlist::load(&db, &id))
                .await
                .and_then(Result::ok)
                .flatten()
                .map(Detail::playlist)
                .ok_or_else(|| error.to_string()),
        }
    }

    /// Liked songs, or the most played ones over the chosen period.
    async fn load_library_songs(self: Arc<Self>, route: Route) -> Result<Detail, String> {
        let db = self.db.clone();
        let liked = matches!(route, Route::LikedSongs);
        let order = self.song_order();
        if !liked && !Connectivity::is_offline() {
            self.sync.mutations.repair_orphan_songs().await;
        }
        let songs = blocking(move || match order.period.from() {
            _ if liked => db.fetch_all_liked_songs(Some(order.sort)),
            None => db.fetch_top_songs(100),
            Some(from) => db.fetch_top_songs_between(100, from, std::time::SystemTime::now()),
        })
        .await
        .ok_or("The library could not be read.")?
        .map_err(|error| error.to_string())?;
        Ok(Detail::Songs(Arc::new(
            songs.iter().map(song_item).collect(),
        )))
    }

    /// The Now Playing cover, black borders cropped, and its two background colours.
    /// The web's is sharper than a saved one, which stands in for it.
    pub async fn artwork(self: Arc<Self>, url: String) -> Option<Artwork> {
        const PX: i64 = 1000;
        let saved = self.downloads.covers.file_for(&url);
        let picture = self.picture(url, PX).await;
        // Decoding a 1000 px JPEG takes a few ms: off the async workers.
        blocking(move || {
            picture
                .and_then(|bytes| Artwork::decode(&bytes))
                .or_else(|| Artwork::decode(&std::fs::read(saved?).ok()?))
        })
        .await
        .flatten()
    }

    /// A page's big cover, whole: `artwork` crops the black of a dark one. Its
    /// pixels, as `bleed` needs.
    pub async fn page_artwork(self: Arc<Self>, url: String) -> Option<image::Handle> {
        const PX: i64 = 1000;
        let cover = self.cover(url, PX).await?;
        blocking(move || pixels(cover)).await.flatten()
    }

    /// The video of an album's official animated cover, if it has one.
    pub async fn animated_cover(
        self: Arc<Self>,
        query: AnimatedCoverQuery,
        shape: AnimatedCoverShape,
    ) -> Option<std::path::PathBuf> {
        let (country, _) = self.settings().locale();
        self.animated_covers.video(&query, shape, &country).await
    }

    /// Swift `LibraryView.loadContent`: what the library tab shows, from the database.
    pub async fn load_library(self: Arc<Self>) -> Result<Library, String> {
        let db = self.db.clone();
        let sort = self.settings().library_sort;
        blocking(move || Library::read(&db, sort))
            .await
            .ok_or("The library could not be read.")?
            .map_err(|error| error.to_string())
    }

    /// Syncs the library unless it synced in the last 30 minutes. A sync
    /// already running is shared, not started twice.
    /// `forced`, it doesn't wait for the last one to be old.
    pub async fn sync_library(self: Arc<Self>, forced: bool) {
        if forced {
            self.sync.force_full_sync().await;
        } else {
            self.sync.check_and_sync_if_stale().await;
        }
    }

    pub async fn save_plays(self: Arc<Self>, song: Option<SongItem>, records: Vec<PlayRecord>) {
        // Swift "Track Play History" off, or incognito: playback is not recorded.
        let settings = self.settings();
        if !settings.track_play_history || settings.is_incognito {
            return;
        }
        let db = self.db.clone();
        if let Some(Err(error)) = blocking(move || save(&db, song.as_ref(), &records)).await {
            eprintln!("Could not save play time: {error}");
        }
    }

    /// Opens `report`'s play in YouTube Music's history and reports its first `seconds`.
    pub async fn start_report(self: Arc<Self>, report: Arc<YouTubeHistoryReport>, seconds: f64) {
        let timestamp = match &self.providers.signature_timestamp {
            Some(provider) => provider().await,
            None => None,
        };
        if report.start(&self.client, timestamp, seconds).await {
            return;
        }
        // Google's session tokens change over time; `account` renews them.
        let is_due = {
            let mut renewed = self.renewed.lock().unwrap_or_else(|e| e.into_inner());
            let is_due = renewed.is_none_or(|at| at.elapsed() >= RENEW_EVERY);
            if is_due {
                *renewed = Some(std::time::Instant::now());
            }
            is_due
        };
        if is_due && self.clone().account().await.is_ok() {
            report.start(&self.client, timestamp, seconds).await;
        }
    }

    pub async fn send_report(self: Arc<Self>, url: String) {
        YouTubeHistoryReport::send(&self.client, url).await;
    }

    // MARK: - Session

    /// Signs in with the session saved in the system keyring, if any.
    pub async fn restore(self: Arc<Self>) -> bool {
        match blocking(|| keyring().load()).await {
            Some(Ok(auth)) if auth.sapisid.is_some() => {
                self.client.update_auth(auth);
                true
            }
            _ => false,
        }
    }

    /// Google sign-in in the login window, then `open_session`.
    pub async fn sign_in(self: Arc<Self>) -> Result<bool, String> {
        match webview("--login", None).await {
            Some(auth) => self.open_session(auth).await,
            None => Err(NO_SESSION.to_owned()),
        }
    }

    /// The cookie-paste fallback: a `Cookie` header copied from a signed-in browser.
    pub async fn import_cookies(self: Arc<Self>, header: String) -> Result<bool, String> {
        match SessionImporter::import_session(header.trim(), None) {
            Ok(auth) if auth.sapisid.is_some() => self.open_session(auth).await,
            _ => Err(NO_SESSION.to_owned()),
        }
    }

    pub async fn sign_out(self: Arc<Self>) {
        self.client.update_auth(AuthState::guest());
        // The account's Home must not show now, or at the next launch.
        let mut home = self.home.lock().await;
        home.phase2_sections.clear();
        if let Some(path) = &home.saved_home {
            SavedHome::clear(path);
        }
        drop(home);
        if let Some(Err(error)) = blocking(|| keyring().clear()).await {
            eprintln!("Could not remove the saved session: {error}");
        }
    }

    /// Uses `auth` now and saves it for the next launch.
    async fn adopt(&self, auth: AuthState) {
        self.client.update_auth(auth.clone());
        if let Some(Err(error)) = blocking(move || keyring().save(&auth)).await {
            eprintln!("Could not save the session; sign in again next time: {error}");
        }
    }

    // MARK: - Profiles (Swift `AccountState`)

    /// Swift `rememberCurrentProfile`: saves the signed-in session under its
    /// account, so it can be switched back to. `true`: the account has its
    /// own data, so the app must restart on it.
    pub async fn remember_profile(self: Arc<Self>, info: AccountInfo) -> bool {
        let auth = self.client.current_auth();
        if auth.sapisid.is_none() {
            return false;
        }
        blocking(move || {
            let _lock = registry_lock();
            let mut registry = Registry::load();
            let id = match registry.current.clone() {
                Some(id) => id,
                None => {
                    // A session from before profiles existed owns the app's
                    // current data, unless another account does.
                    let id = filled(auth.data_sync_id.clone())
                        .or_else(|| filled(info.email.clone()))
                        .or_else(|| filled(Some(info.name.clone())))
                        .unwrap_or_else(|| format!("{:x}", std::process::id()));
                    registry.active = registry.claim(&id);
                    registry.current = Some(id.clone());
                    id
                }
            };
            let moves = registry.active != profile_storage::active();
            save_profile_session(&id, &auth);
            let profile = SavedProfile {
                id: id.clone(),
                name: info.name,
                thumbnail_url: info.thumbnail_url,
            };
            match registry.profiles.iter_mut().find(|p| p.id == id) {
                Some(saved) => *saved = profile,
                None => registry.profiles.push(profile),
            }
            match registry.save() {
                Ok(()) => moves,
                Err(error) => {
                    log::error!("Could not save the profiles: {error}");
                    false
                }
            }
        })
        .await
        .unwrap_or(false)
    }

    /// Swift `beginAddingAccount`: signs in to another account, then
    /// `open_session`.
    pub async fn add_account(self: Arc<Self>) -> Result<bool, String> {
        let current = self.client.current_auth();
        blocking(move || save_current_session(&current)).await;
        self.sign_in().await
    }

    /// Swift `openProfileOfNewSession`: uses the new session `auth`.
    /// `Ok(true)`: its account has its own data, so the app must restart on
    /// it. After an error the session from before is back.
    async fn open_session(self: Arc<Self>, auth: AuthState) -> Result<bool, String> {
        let before = self.client.current_auth();
        self.adopt(auth).await;
        let info = self.clone().account().await.ok();
        // `account` may have renewed it.
        let auth = self.client.current_auth();
        let opened = blocking(move || {
            let _lock = registry_lock();
            let mut registry = Registry::load();
            let data_sync_id = filled(auth.data_sync_id.clone());
            let email = filled(info.as_ref().and_then(|info| info.email.clone()));
            let name =
                filled(info.as_ref().map(|info| info.name.clone())).filter(|name| name != "Guest");
            let seen = registry
                .claimed(data_sync_id.iter().chain(&email).map(String::as_str))
                .map(str::to_owned);
            let id = seen
                .or_else(|| data_sync_id.clone())
                .or(email)
                .or_else(|| name.clone());
            let id = match id {
                Some(id) => id,
                // Nobody's data yet: `remember_profile` claims it later.
                None if registry.is_free() => return Ok(false),
                // ponytail: without a sync id or a menu this login gets a new
                // profile; it can't be matched to an old one.
                None => format!("{:x}", std::process::id()),
            };
            let storage = registry.claim(&id);
            registry.current = Some(id.clone());
            save_profile_session(&id, &auth);
            if !registry.profiles.iter().any(|p| p.id == id) {
                registry.profiles.push(SavedProfile {
                    id,
                    name: name.unwrap_or_default(),
                    thumbnail_url: info.and_then(|info| info.thumbnail_url),
                });
            }
            let moves = storage != profile_storage::active();
            registry.active = storage;
            registry.save().map_err(|error| error.to_string())?;
            Ok(moves)
        })
        .await
        .unwrap_or_else(|| Err("Could not save the account.".into()));
        if opened.is_err() {
            if before.sapisid.is_some() {
                self.adopt(before).await;
            } else {
                self.sign_out().await;
            }
        }
        opened
    }

    /// Swift `switchTo`: the next launch opens `id` with its session and data.
    pub async fn switch_profile(self: Arc<Self>, id: String) -> Result<(), String> {
        let current = self.client.current_auth();
        blocking(move || {
            save_current_session(&current);
            let auth = load_profile_session(&id)
                .ok_or("This account's session is missing. Sign in again.")?;
            keyring().save(&auth).map_err(|error| error.to_string())?;
            let _lock = registry_lock();
            let mut registry = Registry::load();
            registry.active = registry.claim(&id);
            registry.current = Some(id);
            registry.save().map_err(|error| error.to_string())
        })
        .await
        .unwrap_or_else(|| Err("Could not switch accounts.".into()))
    }

    /// Swift `signOut`: removes this account from the list and opens the
    /// first saved account whose session is still there. `true`: the app must
    /// restart on it; `false`: now a guest.
    pub async fn sign_out_profile(self: Arc<Self>) -> bool {
        let switched = blocking(|| {
            let _lock = registry_lock();
            let mut registry = Registry::load();
            if let Some(leaving) = registry.current.take() {
                registry.profiles.retain(|p| p.id != leaving);
                let _ = SecureStore::new(crate::APP_ID).delete(&profile_key(&leaving));
            }
            let next = registry
                .profiles
                .iter()
                .find_map(|p| Some((p.id.clone(), load_profile_session(&p.id)?)));
            // The next account's session replaces the signed-out one before
            // the restart, so a failed switch never signs the old one back in.
            let switched = match next {
                Some((id, auth)) if keyring().save(&auth).is_ok() => {
                    registry.active = registry.claim(&id);
                    registry.current = Some(id);
                    true
                }
                _ => false,
            };
            if let Err(error) = registry.save() {
                log::error!("Could not save the profiles: {error}");
            }
            switched
        })
        .await
        .unwrap_or(false);
        if !switched {
            self.sign_out().await;
        }
        switched
    }

    /// The name YouTube Music gives the account, asked once and as it is.
    pub async fn account_name(self: Arc<Self>) -> Result<String, String> {
        match self.client.account_info(None, None).await {
            Ok(info) => Ok(info.name),
            Err(error) => Err(error.to_string()),
        }
    }

    /// The signed-in account. A guest-shaped answer means stale rotating
    /// tokens (Swift `AccountState.fetchAccountInfo`): ask three times, then
    /// renew the session once through Google and ask again.
    pub async fn account(self: Arc<Self>) -> Result<AccountInfo, String> {
        let signed_in = |info: &AccountInfo| !info.name.is_empty() && info.name != "Guest";
        for attempt in 1..=3 {
            let info = self
                .client
                .account_info(None, None)
                .await
                .map_err(|error| error.to_string())?;
            if signed_in(&info) {
                return Ok(info);
            }
            if attempt < 3 {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            }
        }
        let current = self.client.current_auth();
        let renewed = webview("--refresh", Some(current))
            .await
            .ok_or("Google no longer accepts this session. Sign in again.")?;
        self.adopt(renewed).await;
        let info = self
            .client
            .account_info(None, None)
            .await
            .map_err(|error| error.to_string())?;
        if signed_in(&info) {
            Ok(info)
        } else {
            Err("Google no longer accepts this session. Sign in again.".to_owned())
        }
    }

    /// A playable stream URL: VISIONOS first, cipher clients after.
    /// A downloaded song plays its saved file instead.
    /// The stream URL and its loudness (dB) for Audio Normalization.
    pub async fn resolve(
        self: Arc<Self>,
        video_id: String,
    ) -> Result<(String, Option<f64>), PlayError> {
        let this = self.clone();
        let id = video_id.clone();
        if let Some(Some(path)) = blocking(move || this.downloads.local_path(&id)).await {
            return Ok((path.to_string_lossy().into_owned(), None));
        }
        if LocalSong::is_local(&video_id) {
            return Err(PlayError::song("This song's file is missing."));
        }
        if Connectivity::is_offline() {
            return Err(PlayError {
                message: "You're offline, and this song isn't downloaded.".to_owned(),
                is_network: true,
            });
        }
        let options = StreamResolveOptions {
            audio_quality: self.settings().audio_quality,
            ..StreamResolveOptions::default()
        };
        let mut request = StreamResolveRequest::playback(&video_id, options);
        if self.clone().is_upload(&video_id).await {
            request.chain = ClientFallbackChain::uploads();
        }
        StreamFallback::resolve_first_valid(
            &request,
            &self.client,
            StreamCache::shared(),
            &self.providers,
        )
        .await
        .map(|result| (result.stream_url, result.loudness_db))
        .map_err(play_error)
    }

    /// Only the account that uploaded a file can play it, through the web client.
    async fn is_upload(self: Arc<Self>, video_id: &str) -> bool {
        let id = video_id.to_owned();
        blocking(move || self.db.fetch_one::<SongEntity>(id))
            .await
            .and_then(Result::ok)
            .flatten()
            .is_some_and(|song| song.is_uploaded)
    }

    pub async fn upload(self: Arc<Self>, files: Vec<std::path::PathBuf>) -> Sent {
        self.uploads.upload(files).await
    }

    pub async fn uploads_listed(self: Arc<Self>, sent: Sent) {
        self.uploads.wait_until_listed(&sent).await;
    }

    pub async fn delete_upload(self: Arc<Self>, video_id: String) -> Result<(), String> {
        self.uploads.delete(&video_id).await
    }

    /// Saves `song` for offline play: `Ok(true)` once saved, `Ok(false)` if cancelled.
    pub async fn download(self: Arc<Self>, song: SongItem) -> Result<bool, String> {
        let options = StreamResolveOptions {
            download_quality: self.settings().download_quality,
            ..StreamResolveOptions::default()
        };
        let mut request = StreamResolveRequest::download(&song.video_id, options);
        if self.clone().is_upload(&song.video_id).await {
            request.chain = ClientFallbackChain::uploads();
        }
        let resolve = async {
            StreamFallback::resolve_first_valid(
                &request,
                &self.client,
                StreamCache::shared(),
                &self.providers,
            )
            .await
            .map(|result| Resolved {
                url: result.stream_url,
                mime_type: result.mime_type,
                duration: result.duration,
            })
            .map_err(|error| error.to_string())
        };
        self.downloads.download(song, resolve).await
    }

    /// The ids of the liked songs (Swift `LikeStore.refresh`).
    pub async fn liked_ids(self: Arc<Self>) -> HashSet<String> {
        blocking(move || self.db.fetch_liked_song_ids())
            .await
            .and_then(Result::ok)
            .map(|ids| ids.into_iter().collect())
            .unwrap_or_default()
    }

    /// Likes or un-likes `song` on the account (Swift `LikeStore.toggle`).
    /// A song from the user's files is liked only here.
    pub async fn set_liked(self: Arc<Self>, song: SongItem, liked: bool) -> Result<(), String> {
        let mutations = &self.sync.mutations;
        if LocalSong::is_local(&song.video_id) {
            let (db, id) = (self.db.clone(), song.video_id.clone());
            blocking(move || db.set_liked(&id, liked))
                .await
                .ok_or("The library could not be changed.")?
                .map_err(|error| error.to_string())?;
        } else if liked {
            mutations
                .like_song(&song.video_id)
                .await
                .map_err(|error| error.to_string())?;
        } else {
            mutations
                .unlike_song(&song.video_id)
                .await
                .map_err(|error| error.to_string())?;
        }
        crate::integrations::integrations::love(&song, liked);
        Ok(())
    }

    /// Song Details' extras: the duration when the row lacks it, the stream
    /// in use, the saved format and the view count.
    pub async fn song_details(self: Arc<Self>, video_id: String, duration: i64) -> SongDetails {
        if LocalSong::is_local(&video_id) {
            return SongDetails::default();
        }
        let client = self.client.clone();
        let resolved = if duration > 0 {
            None
        } else {
            client.resolve_duration(&video_id).await
        };
        let id = video_id.clone();
        let this = self.clone();
        let format = blocking(move || this.db.fetch_one::<FormatEntity>(id))
            .await
            .and_then(Result::ok)
            .flatten();
        let views = client
            .player_response::<swiftytube::streaming::player_response::PlayerResponse>(
                swiftytube::networking::inner_tube_client::PlayerArgs {
                    video_id: video_id.clone(),
                    ..Default::default()
                },
            )
            .await
            .ok()
            .and_then(|response| response.video_details?.view_count?.parse().ok());
        SongDetails {
            duration: resolved,
            stream: StreamCache::shared().get(&video_id),
            format,
            views,
        }
    }

    /// The artist page of the first search hit named `name`, the exact name first.
    pub async fn artist_id_by_name(self: Arc<Self>, name: String) -> Option<String> {
        let wanted = name.trim().to_lowercase();
        let sections = self.clone().search(name).await.ok()?;
        let artists: Vec<_> = sections
            .sections
            .iter()
            .flat_map(|section| &section.items)
            .filter_map(|item| match item {
                YTItem::Artist(artist) => Some(artist),
                _ => None,
            })
            .collect();
        artists
            .iter()
            .find(|artist| artist.name.trim().to_lowercase() == wanted)
            .or(artists.first())
            .map(|artist| artist.browse_id.clone())
    }

    /// MusicBrainz's word for the act ("Band", "Rapper"…), cached.
    pub async fn artist_kind(self: Arc<Self>, name: String) -> Option<String> {
        artist_kind_service::kind(&self.http, &name).await
    }

    /// Saves the font picked for a title and looks up its artists' genres.
    pub async fn settle_title_font(self: Arc<Self>, facts: PageFacts) {
        page_fonts::settle(&self.http, facts).await;
    }

    /// A podcast page was read: remembers its episodes and, with Auto-Download
    /// New Episodes on, returns the newest ten never seen before.
    pub async fn new_episodes(
        self: Arc<Self>,
        info: trop::detail::detail_models::PodcastDetailInfo,
        browse_id: String,
    ) -> Vec<SongItem> {
        blocking(move || {
            trop::player::episode_playback_store::sync_known_episodes(
                &self.db,
                &info.episodes,
                &browse_id,
                &info.title,
            )
        })
        .await
        .and_then(Result::ok)
        .unwrap_or_default()
        .iter()
        .take(10)
        .map(crate::ui::episode_song)
        .collect()
    }

    /// A queue of songs like `video_id`, and its index in it.
    pub async fn radio(
        self: Arc<Self>,
        video_id: String,
        options: RadioOptions,
    ) -> Result<(Vec<SongItem>, usize), String> {
        personalization_service::fetch_radio(&self.client, &video_id, options).await
    }

    /// Swift `PlaybackQueue.extendQueue`: songs that go on from `queue`, from
    /// the radio of its last song, else of the current one. Empty when
    /// neither has a new one.
    pub async fn more_songs(self: Arc<Self>, queue: Queue) -> Vec<SongItem> {
        let options = RadioOptions {
            limit: 50,
            ..RadioOptions::default()
        };
        let mut seeds: Vec<&str> = [queue.songs.last(), queue.song()]
            .into_iter()
            .flatten()
            .map(|song| song.video_id.as_str())
            .filter(|id| !LocalSong::is_local(id))
            .collect();
        seeds.dedup();
        for seed in seeds {
            match self.clone().radio(seed.to_owned(), options).await {
                Ok((radio, _)) => {
                    let songs = queue.new_songs(radio);
                    if !songs.is_empty() {
                        return songs;
                    }
                }
                Err(error) => log::warn!("Extending the radio failed: {error}"),
            }
        }
        Vec::new()
    }

    /// Swift `MusicLinkOpener.open(url:)`: what a pasted or launched link
    /// opens. Spotify and Apple Music links go through Odesli first; the
    /// error is a sentence for the user.
    pub async fn open_link(self: Arc<Self>, text: String) -> Result<LinkTarget, String> {
        let text = text.trim().to_owned();
        let link = match MusicLink::parse(&text) {
            Some(link) => link,
            None if Odesli::is_convertible(&text) => Odesli::new(Session::shared())
                .convert(&text)
                .await
                .map_err(|error| error.to_string())?,
            None => return Err(LINK_HELP.to_owned()),
        };
        let video_id = match link {
            MusicLink::Song(id) => id,
            MusicLink::Playlist(id) => return Ok(LinkTarget::Route(Route::Playlist(id))),
            MusicLink::Album(id) => return Ok(LinkTarget::Route(Route::Album(id))),
            MusicLink::Artist(id) => return Ok(LinkTarget::Route(Route::Artist(id))),
            MusicLink::Podcast(id) => return Ok(LinkTarget::Route(Route::Podcast(id))),
            MusicLink::Shazam(url) => self.clone().shazam_song(&url).await?,
        };
        // The radio carries the song's title and artwork, which a bare ID doesn't have.
        let unavailable =
            || "This song couldn't be loaded. It may be unavailable, or you may be offline.";
        let (songs, index) = self
            .radio(video_id.clone(), RadioOptions::default())
            .await
            .map_err(|_| unavailable())?;
        match songs.get(index) {
            Some(song) if song.video_id == video_id && song.is_available() => {
                Ok(LinkTarget::Play(Arc::new(songs), index))
            }
            _ => Err(unavailable().to_owned()),
        }
    }

    /// What a `woofmusic://play` link opens: the album or playlist `text`
    /// names, or Search, which also says what went wrong and can try again.
    pub async fn play_named(self: Arc<Self>, text: String) -> LinkTarget {
        let sections = self.web_search(&text, None).await.unwrap_or_default();
        let route = match search_view_model::named_collection(&sections, &text) {
            Some(YTItem::Album(album)) => Route::Album(album.browse_id.clone()),
            Some(YTItem::Playlist(playlist)) => Route::Playlist(playlist.id.clone()),
            _ => return LinkTarget::Search(text),
        };
        match self.load_detail(route).await {
            Ok(Detail::Album { songs, .. } | Detail::Playlist { songs, .. })
                if songs.iter().any(SongItem::is_available) =>
            {
                LinkTarget::PlayAll(songs)
            }
            _ => LinkTarget::Search(text),
        }
    }

    /// Swift `MusicLinkOpener.playShazam`: the first song result with the
    /// Shazam page's title, else the first song.
    async fn shazam_song(self: Arc<Self>, url: &str) -> Result<String, String> {
        let unreadable = "This Shazam link couldn't be read. Check your connection, or search for the song by name.";
        let page = async {
            self.http
                .get(url)
                .header(reqwest::header::USER_AGENT, music_link::SHAZAM_USER_AGENT)
                .timeout(std::time::Duration::from_secs(15))
                .send()
                .await?
                .text()
                .await
        };
        let track = page
            .await
            .ok()
            .and_then(|html| music_link::shazam_track(&html))
            .ok_or(unreadable)?;
        let sections = self
            .web_search(&format!("{} {}", track.title, track.artist), None)
            .await
            .map_err(|_| {
                format!(
                    "Couldn't search for \"{}\". Check your connection.",
                    track.title
                )
            })?;
        let songs: Vec<SongItem> = sections
            .iter()
            .flat_map(|section| crate::ui::songs_of(&section.items).to_vec())
            .filter(|song| song.is_available())
            .collect();
        let wanted = track.title.to_lowercase();
        songs
            .iter()
            .find(|song| song.title.to_lowercase().contains(&wanted))
            .or(songs.first())
            .map(|song| song.video_id.clone())
            .ok_or_else(|| {
                format!(
                    "\"{}\" by {} wasn't found on YouTube Music.",
                    track.title, track.artist
                )
            })
    }

    /// The saved playlists "Add to Playlist" offers (Swift `fetchPlaylists(limit: 100)`).
    /// The song's non-music parts; empty when SponsorBlock has none.
    pub async fn sponsor_segments(self: Arc<Self>, video_id: String) -> Vec<Segment> {
        sponsor_block::fetch_segments(&self.http, &video_id).await
    }

    /// Playlists to add songs to, with how many songs each has.
    pub async fn playlists(self: Arc<Self>) -> Vec<(PlaylistEntity, i64)> {
        blocking(move || -> rusqlite::Result<_> {
            let counts = song_counts(&self.db)?;
            let playlists = self.db.fetch_playlists(Some(100))?.into_iter();
            let counted = playlists.map(|playlist| {
                let saved = counts.get(&playlist.id).copied();
                let count = saved.or(playlist.remote_song_count).unwrap_or(0);
                (playlist, count)
            });
            Ok(counted.collect())
        })
        .await
        .and_then(Result::ok)
        .unwrap_or_default()
    }

    /// The playlists the songs can join, and those that have them already.
    pub async fn playlist_choices(self: Arc<Self>, songs: Vec<String>) -> PlaylistChoices {
        let playlists = self.clone().playlists().await;
        blocking(move || {
            let store = &self.sync.store;
            let having = store.playlists_containing(&songs).unwrap_or_default();
            let unknown = (playlists.iter().map(|(playlist, _)| playlist))
                .filter(|playlist| playlist.browse_id.is_some())
                .map(|playlist| playlist.id.clone())
                .filter(|id| {
                    let saved = store.liked_playlist_song_ids_ordered(id);
                    saved.is_ok_and(|songs| songs.is_empty())
                })
                .collect();
            PlaylistChoices {
                playlists,
                having,
                unknown,
            }
        })
        .await
        .unwrap_or_default()
    }

    /// Whether the song is in a playlist on YouTube Music.
    pub async fn is_in_playlist(self: Arc<Self>, playlist_id: String, video_id: String) -> bool {
        let rows = PlaylistSongEdits::online_row_ids(&self.sync, &playlist_id).await;
        rows.is_ok_and(|rows| rows.contains_key(&video_id))
    }

    /// Adds the songs to a playlist, or takes them out.
    pub async fn change_playlist(
        self: Arc<Self>,
        playlist_id: String,
        songs: Vec<String>,
        adds: bool,
    ) -> Result<(), String> {
        let result = if adds {
            {
                let on_top = self.settings().add_songs_to_top;
                PlaylistSongEdits::add_all(&self.sync, &songs, &playlist_id, on_top).await
            }
        } else {
            let mut result = Ok(());
            for song in &songs {
                result = PlaylistSongEdits::remove_song(&self.sync, song, &playlist_id).await;
                if result.is_err() {
                    break;
                }
            }
            result
        };
        result.map_err(|error| error.to_string())
    }

    /// Swift `AddSongToPlaylistSheet.createAndAdd`. Once the playlist is made,
    /// returns whether the songs were added.
    pub async fn create_playlist_with(
        self: Arc<Self>,
        title: String,
        songs: Vec<String>,
    ) -> Result<(String, Result<(), String>), String> {
        // Checked before the playlist is made, so no empty one is left.
        if songs.iter().any(|id| LocalSong::is_local(id)) {
            return Err(LocalSong::NOT_ON_YOUTUBE.to_owned());
        }
        let id = self
            .sync
            .mutations
            .create_playlist(&title, None)
            .await
            .map_err(|error| error.to_string())?;
        let added = self.change_playlist(id.clone(), songs, true).await;
        Ok((id, added))
    }

    /// What plays offline; `None` when it can't be read.
    pub async fn saved(self: Arc<Self>) -> Option<Saved> {
        blocking(move || {
            let tracks = self.downloads.tracks()?;
            let playlists = SavedPlaylist::read(&self.db)?;
            rusqlite::Result::Ok(Saved {
                songs: Arc::new(
                    tracks
                        .iter()
                        .map(crate::downloads::downloads::song)
                        .collect(),
                ),
                playlists: playlists
                    .into_iter()
                    .map(|playlist| {
                        let count = format!("{} saved", playlist.song_count);
                        let item = YTItem::Playlist(PlaylistItem {
                            id: playlist.id,
                            title: playlist.name,
                            author: None,
                            thumbnail_url: playlist.cover_url,
                            song_count: None,
                        });
                        (item, count)
                    })
                    .collect(),
            })
        })
        .await?
        .inspect_err(|error: &rusqlite::Error| {
            log::error!("Could not read the downloads: {error}");
        })
        .ok()
    }

    /// Crate Dig's records: the covers saved with `songs`, then drawn ones.
    pub async fn crate_records(self: Arc<Self>, songs: Arc<Vec<SongItem>>) -> Vec<Record> {
        blocking(move || Record::deal(&songs, |url| self.downloads.covers.file_for(url)))
            .await
            .unwrap_or_default()
    }

    /// Saves the covers that downloads don't have yet.
    pub async fn fill_covers(self: Arc<Self>) {
        self.downloads.fill_covers().await;
    }

    /// Copies these music files into Downloads. Returns the names of the
    /// files that couldn't be added.
    pub async fn add_files(self: Arc<Self>, files: Vec<std::path::PathBuf>) -> Vec<String> {
        let mut failed = Vec::new();
        for file in files {
            let this = self.clone();
            let name = file.file_name().unwrap_or(file.as_os_str());
            let name = name.to_string_lossy().into_owned();
            match blocking(move || this.downloads.add(&file)).await {
                Some(Ok(())) => continue,
                Some(Err(error)) => log::warn!("Could not add {name}: {error}"),
                None => log::error!("Adding {name} stopped unexpectedly"),
            }
            failed.push(name);
        }
        failed
    }

    /// Which albums and playlists have their songs saved.
    pub async fn downloaded_collections(self: Arc<Self>) -> DownloadedCollections {
        blocking(move || DownloadedCollections::read(&self.db))
            .await
            .and_then(Result::ok)
            .unwrap_or_default()
    }

    /// Remembers an album's songs for `downloaded_collections` (Swift `saveSongs(_:ofAlbum:)`).
    pub async fn save_album_songs(self: Arc<Self>, browse_id: String, song_ids: Vec<String>) {
        blocking(move || DownloadedCollections::save_album_songs(&self.db, &browse_id, &song_ids))
            .await;
    }

    /// The ids of a playlist's songs, under its bare and VL ids (Swift `removeDownloads(of:)`).
    pub async fn playlist_song_ids(self: Arc<Self>, playlist_id: String) -> Vec<String> {
        blocking(move || {
            let bare = PlaylistSongEdits::bare_id(&playlist_id).to_owned();
            self.db.read(|conn| {
                conn.prepare("SELECT song_id FROM playlist_song_map WHERE playlist_id IN (?, ?)")?
                    .query_map([&playlist_id, &bare], |row| row.get(0))?
                    .collect()
            })
        })
        .await
        .and_then(Result::ok)
        .unwrap_or_default()
    }

    /// Removes the saved songs `ids`, or every one when `ids` is `None` (Swift `deleteAll`).
    pub async fn delete_downloads(self: Arc<Self>, ids: Option<Vec<String>>) -> Result<(), String> {
        blocking(move || match ids {
            Some(ids) => ids.iter().try_for_each(|id| self.downloads.delete(id)),
            None => self.downloads.delete_all(),
        })
        .await
        .ok_or("Deleting failed.")?
        .map_err(|error| error.to_string())
    }

    /// Settings' storage card: bytes used and how many songs are saved.
    pub async fn download_stats(self: Arc<Self>) -> (u64, usize) {
        blocking(move || {
            let count = self.downloads.tracks().map_or(0, |tracks| tracks.len());
            (self.downloads.total_storage_bytes(), count)
        })
        .await
        .unwrap_or_default()
    }

    pub async fn delete_download(self: Arc<Self>, video_id: String) -> Result<(), String> {
        blocking(move || self.downloads.delete(&video_id))
            .await
            .ok_or("Deleting failed.")?
            .map_err(|error| error.to_string())
    }
}

/// The saved songs, in the Downloads page's order, and the library playlists
/// with some of them, each with the subtitle its tile shows.
#[derive(Debug, Clone, Default)]
pub struct Saved {
    pub songs: Arc<Vec<SongItem>>,
    pub playlists: Vec<(YTItem, String)>,
}

/// Explore's sections, and which one is the new releases.
pub type Explore = (Vec<ExploreSection>, Option<NewReleases>);

/// Why a song didn't start.
#[derive(Debug, Clone)]
pub struct PlayError {
    pub message: String,
    /// The connection failed or YouTube blocks it, so other songs that aren't
    /// saved would fail too.
    pub is_network: bool,
}

/// What the app says and does about a stream that can't be resolved.
fn play_error(error: StreamError) -> PlayError {
    if UnplayableKind::from_error(&error) == UnplayableKind::BotCheck {
        return PlayError {
            message: "YouTube is blocking playback on this connection for now. \
                      Try again later, or play a downloaded song."
                .to_owned(),
            is_network: true,
        };
    }
    PlayError {
        is_network: matches!(error, StreamError::InnerTube(InnerTubeError::Transport(_))),
        message: error.to_string(),
    }
}

impl PlayError {
    pub fn song(message: &str) -> Self {
        Self {
            message: message.to_owned(),
            is_network: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Artwork {
    pub image: image::Handle,
    /// Primary and secondary colours of the cover.
    pub colors: [Rgb; 2],
}

impl Artwork {
    fn decode(bytes: &[u8]) -> Option<Self> {
        let square = square(bytes)?;
        let side = square.width();
        Some(Self {
            colors: colors_of(&square),
            image: image::Handle::from_rgba(side, side, square.into_raw()),
        })
    }
}

fn keyring() -> SecureAuthStore {
    SecureAuthStore::new(SecureStore::new(crate::APP_ID))
}

/// `value` unless it is empty: an empty email or name would become an
/// empty profile id.
fn filled(value: Option<String>) -> Option<String> {
    value.filter(|value| !value.trim().is_empty())
}

/// The keyring entry of a saved account's session.
/// `profiles.json` is loaded, changed and saved whole: one change at a time.
// ponytail: one lock per process; two app windows can still race (the
// rename keeps the file whole, the last save wins). Add a file lock if needed.
fn registry_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn profile_key(id: &str) -> String {
    format!("profile.{id}")
}

fn save_profile_session(id: &str, auth: &AuthState) {
    let json = serde_json::to_vec(auth).expect("AuthState always serializes");
    if let Err(error) = SecureStore::new(crate::APP_ID).save(&json, &profile_key(id)) {
        log::error!("Could not save the account's session: {error}");
    }
}

fn load_profile_session(id: &str) -> Option<AuthState> {
    let json = SecureStore::new(crate::APP_ID)
        .load(&profile_key(id))
        .ok()?;
    serde_json::from_slice(&json).ok()
}

/// Swift `saveCurrentSession`: Google rotates its tokens, so the saved copy goes out of date.
fn save_current_session(auth: &AuthState) {
    if auth.sapisid.is_none() {
        return;
    }
    if let Some(id) = Registry::load().current {
        save_profile_session(&id, auth);
    }
}

/// Keyring and child-process calls block: off the async workers. `None` if the task panicked.
fn lyrics_song(song: &SongItem) -> LyricsSong {
    LyricsSong {
        video_id: song.video_id.clone(),
        title: song.title.clone(),
        artist: crate::ui::artists(&song.artists),
        album: song.album.clone().filter(|album| !album.is_empty()),
        duration: song.duration as f64,
    }
}

/// The address of the app's own cover of Liked Songs, a heart sticker on pink.
pub const LIKED_COVER: &str = "woofmusic:liked-cover";

/// A picture decoded, all of it.
fn pixels(cover: image::Handle) -> Option<image::Handle> {
    let image::Handle::Bytes(_, bytes) = &cover else {
        return Some(cover);
    };
    let picture = ::image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = picture.dimensions();
    Some(image::Handle::from_rgba(width, height, picture.into_raw()))
}

/// The middle of a picture, without its black bars.
fn square(bytes: &[u8]) -> Option<::image::RgbaImage> {
    let picture = ::image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = picture.dimensions();
    let (x, y, side, _) = colors::center_cropped_square(width, height, &picture);
    Some(::image::imageops::crop_imm(&picture, x, y, side, side).to_image())
}

/// Primary and secondary colours of a cover.
fn colors_of(cover: &::image::RgbaImage) -> [Rgb; 2] {
    colors::extract_dominant_colors(&tiny(cover))
}

/// `cover` scaled down to its few colours.
fn tiny(cover: &::image::RgbaImage) -> ::image::RgbaImage {
    ::image::imageops::resize(cover, 8, 8, ::image::imageops::FilterType::Triangle)
}

/// The colours of a cover that's on a list.
pub async fn cover_colors(cover: image::Handle) -> Option<[Rgb; 2]> {
    let found = blocking(move || Some(colors_of(&square_of(cover)?)));
    found.await.flatten()
}

fn square_of(cover: image::Handle) -> Option<::image::RgbaImage> {
    match cover {
        image::Handle::Bytes(_, bytes) => square(&bytes),
        image::Handle::Rgba {
            width,
            height,
            pixels,
            ..
        } => ::image::RgbaImage::from_raw(width, height, pixels.into()),
        image::Handle::Path(..) => None,
    }
}

/// `cover` blurred, for behind its page.
pub async fn wash_picture(cover: image::Handle) -> Option<Arc<Picture>> {
    let found = blocking(move || {
        use ::image::imageops;
        let cover = square_of(cover)?;
        let small = imageops::resize(
            &cover,
            Picture::SIDE,
            Picture::SIDE,
            imageops::FilterType::Triangle,
        );
        Some(Arc::new(Picture {
            pixels: imageops::blur(&small, Picture::BLUR).into_raw(),
            colors: colors_of(&cover).map(crate::theme::from_rgb),
            tones: CoverTones::new(&tiny(&cover)),
        }))
    });
    found.await.flatten()
}

/// A list shows covers smaller than they come.
fn small_cover(cover: ::image::RgbaImage, px: u32) -> image::Handle {
    let cover = ::image::DynamicImage::from(cover)
        .thumbnail(px, px)
        .into_rgba8();
    let (width, height) = cover.dimensions();
    image::Handle::from_rgba(width, height, cover.into_raw())
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    tokio::task::spawn_blocking(work).await.ok()
}

/// Runs this binary in its webview mode (`login.rs`) and reads the session it prints.
/// Waits on its own thread, not tokio's blocking pool: quitting waits for
/// that pool, and a sign-in window can stay open for as long as it likes.
async fn webview(mode: &'static str, input: Option<AuthState>) -> Option<AuthState> {
    let (done, result) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let _ = done.send(run_webview(mode, input.as_ref()));
    });
    result.await.ok().flatten()
}

fn run_webview(mode: &str, input: Option<&AuthState>) -> Option<AuthState> {
    use std::process::{Command, Stdio};
    let mut child = Command::new(std::env::current_exe().ok()?)
        .arg(mode)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    if let Some(auth) = input {
        // Dropping stdin after the write closes it: the child reads to the end.
        serde_json::to_writer(child.stdin.take()?, auth).ok()?;
    }
    let output = child.wait_with_output().ok()?;
    if !output.status.success() {
        return None;
    }
    serde_json::from_slice(&output.stdout).ok()
}

/// How many songs Quick Picks holds: three full rows on a 2500 px wide page.
/// Swift `QuickPicksSize.count`.
pub const QUICK_PICKS_COUNT: usize = 18;

/// What Home shows: the sections in order and the mood chips.
#[derive(Debug, Clone, Default)]
pub struct HomeFeed {
    pub sections: Vec<HomeSection>,
    pub mixes: Vec<trop::home::mixes::Mix>,
    pub chips: Vec<HomePageChip>,
    /// The open mood chip's title.
    pub chip: Option<String>,
    /// A YouTube page (fetched or saved) is in, not only the library's sections.
    pub has_page: bool,
    /// YouTube has another page of shelves.
    pub has_more: bool,
    /// The app's own flags: a chip's feed or the next page is on its way.
    pub chip_loading: bool,
    pub loading_more: bool,
}

impl HomeFeed {
    fn of(home: &HomeViewModel) -> Self {
        let page = home.home_page.as_ref();
        Self {
            sections: home.home_sections(),
            mixes: home.mixes.clone(),
            chips: page.map(|p| p.chips.clone()).unwrap_or_default(),
            chip: home.selected_chip.as_ref().map(|c| c.title.clone()),
            has_page: page.is_some(),
            has_more: page.is_some_and(|p| p.continuation.is_some()),
            chip_loading: false,
            loading_more: false,
        }
    }
}

/// The library tab's content, as page items.
#[derive(Debug, Default, Clone)]
pub struct Library {
    pub liked_count: i64,
    /// First covers of Liked Songs, all different, and of My Top 100, in the
    /// order their pages open with.
    pub liked_covers: Vec<String>,
    pub top_covers: Vec<String>,
    pub downloaded_count: i64,
    pub downloaded_covers: Vec<String>,
    /// Each item with the subtitle its tile shows.
    pub playlists: Vec<(YTItem, String)>,
    /// The playlists that are yours to delete.
    pub own_playlists: HashSet<String>,
    pub albums: Vec<(YTItem, String)>,
    pub artists: Vec<(YTItem, String)>,
    pub podcasts: Vec<(YTItem, String)>,
}

/// `items`, which are in the order of their names, in the one Library shows.
fn sorted<T>(
    mut items: Vec<T>,
    sort: LibrarySort,
    saved: impl Fn(&T) -> Option<SystemTime>,
) -> Vec<T> {
    match sort {
        // Those saved together stay in the order of their names.
        LibrarySort::Saved => items.sort_by_key(|item| std::cmp::Reverse(saved(item))),
        LibrarySort::Name => {}
    }
    items
}

/// How many songs each playlist has here.
fn song_counts(db: &DatabaseService) -> rusqlite::Result<HashMap<String, i64>> {
    db.read(|conn| {
        conn.prepare(
            "SELECT playlist_id, COUNT(*) FROM playlist_song_map \
             WHERE EXISTS (SELECT 1 FROM song WHERE id = song_id) GROUP BY playlist_id",
        )?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect()
    })
}

impl Library {
    pub fn cover_urls(&self) -> Vec<String> {
        let tiles = [&self.playlists, &self.albums, &self.artists, &self.podcasts]
            .into_iter()
            .flatten()
            .filter_map(|(item, _)| item.thumbnail_url().map(str::to_owned));
        self.liked_covers
            .iter()
            .chain(&self.top_covers)
            .chain(&self.downloaded_covers)
            .cloned()
            .chain(tiles)
            .collect()
    }

    fn read(db: &DatabaseService, sort: LibrarySort) -> rusqlite::Result<Self> {
        let (playlists, own_playlists) = library_playlists(db, sort)?;
        Ok(Self {
            liked_count: db.fetch_all_liked_song_count()?,
            liked_covers: strings(
                db,
                "SELECT thumbnail_url FROM song WHERE liked = 1 AND thumbnail_url <> '' \
                 GROUP BY thumbnail_url ORDER BY MAX(create_date) DESC LIMIT 4",
            )?,
            top_covers: strings(
                db,
                "SELECT thumbnail_url FROM song WHERE total_play_time > 0 AND thumbnail_url <> '' \
                 ORDER BY total_play_time DESC LIMIT 2",
            )?,
            downloaded_count: db.read(|conn| {
                conn.query_row("SELECT COUNT(*) FROM downloaded_track", [], |row| {
                    row.get(0)
                })
            })?,
            downloaded_covers: strings(
                db,
                "SELECT thumbnail_url FROM downloaded_track WHERE thumbnail_url <> '' \
                 ORDER BY downloaded_at DESC LIMIT 2",
            )?,
            playlists,
            own_playlists,
            albums: library_albums(db, sort)?,
            artists: library_artists(db, sort)?,
            podcasts: library_podcasts(db, sort)?,
        })
    }
}

/// The first column of every row `sql` returns.
fn strings(db: &DatabaseService, sql: &str) -> rusqlite::Result<Vec<String>> {
    db.read(|conn| {
        conn.prepare(sql)?
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()
    })
}

fn hidden(id: &str) -> bool {
    PlaylistEntity::HIDDEN_IDS.contains(&id)
}

/// Library items, each with the subtitle its tile shows.
type Tiles = Vec<(YTItem, String)>;

/// The saved playlists with their song counts, and which of them are yours.
fn library_playlists(
    db: &DatabaseService,
    sort: LibrarySort,
) -> rusqlite::Result<(Tiles, HashSet<String>)> {
    let counts = song_counts(db)?;
    let mut own_playlists = HashSet::new();
    let playlists = db.fetch_all_sql::<PlaylistEntity>(
        "SELECT * FROM playlist WHERE bookmarked_at IS NOT NULL ORDER BY name",
        [],
    )?;
    let playlists = sorted(playlists, sort, |playlist| playlist.bookmarked_at)
        .into_iter()
        .filter(|playlist| !hidden(&playlist.id))
        .map(|playlist| {
            let subtitle = counts
                .get(&playlist.id)
                .map_or_else(String::new, |n| songs_label(*n));
            if playlist.is_editable {
                own_playlists.insert(playlist.id.clone());
            }
            let item = YTItem::Playlist(PlaylistItem {
                id: playlist.id,
                title: playlist.name,
                author: None,
                thumbnail_url: playlist.thumbnail_url,
                song_count: None,
            });
            (item, subtitle)
        })
        .collect();
    Ok((playlists, own_playlists))
}

/// The saved albums with their song counts.
fn library_albums(db: &DatabaseService, sort: LibrarySort) -> rusqlite::Result<Tiles> {
    Ok(
        sorted(db.fetch_all_albums()?, sort, |album| album.bookmarked_at)
            .into_iter()
            .map(|album| {
                let subtitle = songs_label(album.song_count);
                let item = YTItem::Album(AlbumItem {
                    browse_id: album.id,
                    title: album.title,
                    artists: Vec::new(),
                    year: None,
                    thumbnail_url: album.thumbnail_url,
                    playlist_id: album.playlist_id,
                    is_explicit: false,
                });
                (item, subtitle)
            })
            .collect(),
    )
}

/// The followed artists and podcast channels.
fn library_artists(db: &DatabaseService, sort: LibrarySort) -> rusqlite::Result<Tiles> {
    let artists = db.fetch_all_sql::<trop::data::entities::artist_entity::ArtistEntity>(
        "SELECT * FROM artist WHERE bookmarked_at IS NOT NULL ORDER BY name",
        [],
    )?;
    Ok(sorted(artists, sort, |artist| artist.bookmarked_at)
        .into_iter()
        .map(|artist| {
            let subtitle = if artist.is_podcast_channel {
                "Podcast Channel"
            } else {
                "Artist"
            };
            let item = YTItem::Artist(ArtistItem {
                browse_id: artist.id,
                name: artist.name,
                thumbnail_url: artist.thumbnail_url,
                is_subscribed: true,
            });
            (item, subtitle.to_owned())
        })
        .collect())
}

/// The subscribed podcasts.
fn library_podcasts(db: &DatabaseService, sort: LibrarySort) -> rusqlite::Result<Tiles> {
    Ok(
        sorted(db.fetch_all_podcasts()?, sort, |show| show.subscribed_at)
            .into_iter()
            .filter(|podcast| !hidden(&podcast.id))
            .map(|podcast| {
                let item = YTItem::Podcast(PodcastItem {
                    browse_id: podcast.id,
                    title: podcast.name,
                    author: None,
                    thumbnail_url: podcast.thumbnail_url,
                });
                // The library stores no author.
                (item, "Podcast".to_owned())
            })
            .collect(),
    )
}

pub fn songs_label(count: i64) -> String {
    match count {
        0 => String::new(),
        1 => "1 song".to_owned(),
        n => format!("{n} songs"),
    }
}

#[cfg(test)]
impl Services {
    /// No libmpv and an in-memory database; nothing reaches the network until a task runs.
    pub fn for_test() -> Arc<Self> {
        let dir = std::env::temp_dir().join(format!("woofmusic-test-{}", std::process::id()));
        swiftytube::auth::profile_storage::use_test_dir(dir.join("data"));
        let client = Arc::new(InnerTubeClient::new(
            SwiftyTubeConfig::music(),
            AuthState::guest(),
        ));
        let db = Arc::new(DatabaseService::open_in_memory());
        Arc::new(Self {
            downloads: DownloadManager::new(db.clone(), dir.join("downloads")),
            sync: SyncBridge::new(client.clone(), db.clone(), dir.join("sync.json")),
            lyrics: Arc::new(LyricsService::new(
                LyricsManager::new(client.clone(), Session::shared()),
                dir.join("lyrics.json"),
            )),
            comments: Arc::new(CommentsService::new(client.clone())),
            home: tokio::sync::Mutex::new(HomeViewModel::new(client.clone())),
            uploads: UploadLibrary::new(client.clone(), db.clone()),
            home_loads: Default::default(),
            renewed: Default::default(),
            client,
            player: None,
            db,
            providers: StreamResolveProviders::none(),
            http: Session::client(),
            covers: CoverCache(None),
            animated_covers: AnimatedCovers::new(dir.join("AnimatedCovers"), Session::client()),
            settings: Default::default(),
            song_order: Default::default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_bot_check_stops_the_queue_and_other_refusals_only_the_song() {
        let refused = |reason: &str| {
            play_error(StreamError::Unplayable {
                reason: reason.into(),
            })
        };
        let bot = refused("Sign in to confirm you\u{2019}re not a bot");
        assert!(bot.is_network && bot.message.starts_with("YouTube is blocking"));
        assert!(!refused("Video unavailable").is_network);
    }

    #[test]
    fn a_dark_covers_black_stays_on_its_page() {
        let mut cover = ::image::RgbaImage::from_pixel(40, 40, ::image::Rgba([0, 0, 0, 255]));
        for (x, y) in (15..25).flat_map(|x| (15..25).map(move |y| (x, y))) {
            cover.put_pixel(x, y, ::image::Rgba([255; 4]));
        }
        let mut png = std::io::Cursor::new(Vec::new());
        cover
            .write_to(&mut png, ::image::ImageFormat::Png)
            .expect("a PNG");
        let shown = pixels(image::Handle::from_bytes(png.into_inner()));
        let Some(image::Handle::Rgba { width, height, .. }) = shown else {
            panic!("not pixels");
        };
        assert_eq!((width, height), (40, 40));
    }

    #[test]
    fn an_empty_email_or_name_is_no_profile_id() {
        assert_eq!(
            filled(Some("ada@example.com".into())).as_deref(),
            Some("ada@example.com")
        );
        assert_eq!(filled(Some(String::new())), None);
        assert_eq!(filled(Some("  ".into())), None);
        assert_eq!(filled(None), None);
    }

    #[test]
    fn library_puts_the_last_saved_first() {
        let at = |seconds| Some(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds));
        let items = vec![("a", at(1)), ("b", at(2)), ("c", at(2)), ("d", None)];
        let names = |sort| {
            sorted(items.clone(), sort, |item| item.1)
                .into_iter()
                .map(|item| item.0)
        };
        assert_eq!(names(LibrarySort::Saved).collect::<String>(), "bcad");
        assert_eq!(names(LibrarySort::Name).collect::<String>(), "abcd");
    }
}
