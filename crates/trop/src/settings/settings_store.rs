//! Trop/Settings/SettingsStore.swift: the settings the desktop app uses, with
//! Swift's defaults and `UserDefaults` keys. Missing keys read as the defaults.
//! The transition settings live in `player::crossfade::TransitionSettings`.
//!
//! Not ported: the left-handed tab bar (the desktop app has no tab bar),
//! artwork swipe, Listen Together, Wi-Fi Only downloads (the desktop cannot tell a metered
//! connection) and translation. The equalizer lives in
//! `player::now_playing::PlayerDefaults`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use swiftytube::streaming::playback_quality::{AudioQuality, DownloadQuality};
use swiftytube::sync::incremental_sync_service::IncrementalSyncService;
use swiftytube::sync::library_sync_models::LibrarySyncOptions;

use crate::home::personalization_service::{RadioOptions, RadioStyle};
use crate::player::lyrics::lyrics_manager::LyricsSettings;
use crate::search::search_view_model::SearchSort;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LyricsAlignment {
    Left,
    #[default]
    Center,
    Right,
}

impl LyricsAlignment {
    pub const ALL: [Self; 3] = [Self::Left, Self::Center, Self::Right];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Center => "Center",
            Self::Right => "Right",
        }
    }
}

/// How an open shelf of Library shows its playlists, albums, artists or podcasts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LibraryLayout {
    #[default]
    Grid,
    List,
}

impl LibraryLayout {
    pub const ALL: [Self; 2] = [Self::Grid, Self::List];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Grid => "Grid",
            Self::List => "List",
        }
    }
}

/// The order of Library's playlists, albums, artists and podcasts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LibrarySort {
    #[default]
    Saved,
    Name,
}

impl LibrarySort {
    pub const ALL: [Self; 2] = [Self::Saved, Self::Name];
}

impl std::fmt::Display for LibrarySort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Saved => "Recently saved",
            Self::Name => "Name",
        })
    }
}

/// Swift `ThemeMode`: follow the desktop, or always light or dark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayerBackgroundStyle {
    #[default]
    Dynamic,
    Solid,
}

impl PlayerBackgroundStyle {
    pub const ALL: [Self; 2] = [Self::Dynamic, Self::Solid];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Dynamic => "Album Art",
            Self::Solid => "Solid",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayerStyle {
    /// The cover spreads behind the controls.
    #[default]
    Immersive,
    /// The cover sits in its own rounded square.
    Card,
}

impl PlayerStyle {
    pub const ALL: [Self; 2] = [Self::Immersive, Self::Card];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Immersive => "Immersive",
            Self::Card => "Card",
        }
    }
}

/// `AudioQuality`'s Swift `displayName`s, in menu order.
pub const AUDIO_QUALITIES: [(AudioQuality, &str); 4] = [
    (AudioQuality::Auto, "Auto"),
    (AudioQuality::High, "High"),
    (AudioQuality::Medium, "Medium"),
    (AudioQuality::Low, "Low"),
];

/// Reads a JSON settings object. A key this version cannot read (wrong type, a
/// newer app's enum case) reads as its default; the other keys stay.
pub fn load_keeping_valid_keys<T: Default + serde::de::DeserializeOwned>(path: &Path) -> T {
    let Some(serde_json::Value::Object(mut map)) = std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
    else {
        return T::default();
    };
    let keys: Vec<String> = map.keys().cloned().collect();
    for key in keys {
        let one = serde_json::Map::from_iter([(key.clone(), map[&key].clone())]);
        if serde_json::from_value::<T>(one.into()).is_err() {
            map.remove(&key);
        }
    }
    serde_json::from_value(map.into()).unwrap_or_default()
}

/// Writes a temporary file and renames it over `path`, so a crash or a
/// second save never leaves half a file. Saves are serialised.
pub fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    static SAVING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = SAVING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// Swift `QuickPicksSize`: how many square cards a page of Quick Picks shows
/// on Home. Six are three rows of two here, where Swift's are two of three.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuickPicksSize {
    #[serde(rename = "3x2")]
    Grid3x2,
    #[default]
    #[serde(rename = "3x3")]
    Grid3x3,
}

impl QuickPicksSize {
    pub const ALL: [Self; 2] = [Self::Grid3x2, Self::Grid3x3];

    pub fn label(self) -> &'static str {
        match self {
            Self::Grid3x2 => "3×2",
            Self::Grid3x3 => "3×3",
        }
    }

    pub fn columns(self) -> usize {
        if self == Self::Grid3x2 { 2 } else { 3 }
    }

    pub fn rows(self) -> usize {
        3
    }

    pub fn per_page(self) -> usize {
        self.columns() * self.rows()
    }
}

/// `DownloadQuality`'s Swift `displayName`s, in menu order.
pub const DOWNLOAD_QUALITIES: [(DownloadQuality, &str); 3] = [
    (DownloadQuality::Auto, "Auto"),
    (DownloadQuality::High, "High (128–192 kbps)"),
    (DownloadQuality::Standard, "Standard (64–96 kbps)"),
];

/// Swift `ContentSettingsView.countries`.
pub const COUNTRIES: [&str; 14] = [
    "US", "GB", "CA", "AU", "FR", "DE", "ES", "IT", "PT", "JP", "KR", "MX", "BR", "IN",
];

/// Swift `AccentPreset.all` by name; the app keeps the colours. `Default` is
/// the desktop's own and Swift's Default Blue is `Blue`.
pub const ACCENT_NAMES: [&str; 60] = [
    "Default",
    "Blue",
    "Red",
    "Orange",
    "Amber",
    "Green",
    "Teal",
    "Cyan",
    "Purple",
    "Pink",
    "Indigo",
    "Lime",
    "Brown",
    "Sky",
    "Turquoise",
    "Cobalt",
    "Navy",
    "Lavender",
    "Violet",
    "Magenta",
    "Sakura",
    "Rose",
    "Crimson",
    "Coral",
    "Peach",
    "Gold",
    "Emerald",
    "Mint",
    "Slate",
    "Seafoam",
    "Lagoon",
    "Aqua",
    "Ice",
    "Ocean",
    "Denim",
    "Periwinkle",
    "Iris",
    "Midnight",
    "Orchid",
    "Plum",
    "Bubblegum",
    "Blush",
    "Cherry",
    "Ruby",
    "Tangerine",
    "Apricot",
    "Rust",
    "Lemon",
    "Honey",
    "Mustard",
    "Forest",
    "Sage",
    "Caramel",
    "Mocha",
    "Sand",
    "Chestnut",
    "Graphite",
    "Silver",
    "Steel",
    "Charcoal",
];

/// Swift `defaultTab`: Home, Library, Explore, Search.
pub const DEFAULT_TABS: [&str; 4] = ["Home", "Library", "Explore", "Search"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SettingsStore {
    // Appearance
    #[serde(rename = "settings.themeMode")]
    pub theme_mode: ThemeMode,
    /// The name of an accent preset; the app keeps the colours.
    #[serde(rename = "settings.accentName")]
    pub accent_name: String,
    /// How frosted the desktop's glass is, from 0 (Clear) to 1 (Tinted).
    /// iOS follows the system's Liquid Glass setting instead, so it isn't synced.
    #[serde(rename = "desktop.glassFrost")]
    pub glass_frost: f64,
    /// The accent follows the playing song's cover. Not synced, like the accent.
    #[serde(rename = "settings.matchArtwork")]
    pub match_artwork: bool,
    /// Pages with a cover take their colours from it, and albums and artists
    /// show it big. Not synced, like the accent.
    #[serde(rename = "settings.coverPages")]
    pub cover_pages: bool,
    /// Those pages' titles get a font that suits their music. Not synced.
    #[serde(rename = "settings.titleFonts")]
    pub title_fonts: bool,
    /// The official animated cover, in the player and on album pages. Not
    /// synced.
    #[serde(rename = "settings.animatedCovers")]
    pub animated_covers: bool,
    #[serde(rename = "settings.libraryLayout")]
    pub library_layout: LibraryLayout,
    #[serde(rename = "settings.librarySort")]
    pub library_sort: LibrarySort,
    #[serde(rename = "settings.playerStyle")]
    pub player_style: PlayerStyle,
    #[serde(rename = "settings.playerBackgroundStyle")]
    pub player_background_style: PlayerBackgroundStyle,
    /// Index into `DEFAULT_TABS`.
    #[serde(rename = "settings.defaultTab")]
    pub default_tab: usize,

    // Lyrics appearance
    #[serde(rename = "settings.lyricsAlignment")]
    pub lyrics_alignment: LyricsAlignment,
    /// Shifts lyric timing by this many seconds (positive = later, negative = earlier).
    #[serde(rename = "settings.lyricsOffsetSeconds")]
    pub lyrics_offset_seconds: f64,
    /// Shows a progress bar during long instrumental gaps in synced lyrics.
    #[serde(rename = "settings.showIntervalIndicator")]
    pub show_interval_indicator: bool,
    #[serde(rename = "settings.romanizeCurrentTrack")]
    pub romanize_current_track: bool,
    /// Shows each lyric line translated, in the place of the romanized line.
    #[serde(rename = "settings.translateLyrics")]
    pub translate_lyrics: bool,
    /// One of `translator::LANGUAGES`; empty means the computer's language.
    #[serde(rename = "settings.translateLanguage")]
    pub translate_language: String,
    /// Karaoke starts so far; every third one brings the wolf.
    #[serde(rename = "karaoke.greetingCount")]
    pub karaoke_greeting_count: u64,

    // Playback
    #[serde(rename = "settings.audioQuality")]
    pub audio_quality: AudioQuality,
    #[serde(rename = "settings.audioNormalization")]
    pub audio_normalization: bool,
    #[serde(rename = "settings.gaplessPlayback")]
    pub gapless_playback: bool,
    /// A song picked while paused stays paused.
    #[serde(rename = "settings.persistentPlayPause")]
    pub persistent_play_pause: bool,
    /// Music videos show their cover, and their picture never loads.
    #[serde(rename = "settings.hideVideos")]
    pub hide_videos: bool,
    /// A radio of the last song plays when the queue runs out.
    #[serde(rename = "settings.autoplaySimilar")]
    pub autoplay_similar: bool,
    /// A radio gets more songs when it is about to run out.
    #[serde(rename = "settings.infiniteRadio")]
    pub infinite_radio: bool,
    /// Picking another song while one plays fades between the two.
    #[serde(rename = "settings.fadeOnSwitch")]
    pub fade_on_switch: bool,
    /// The queue, shuffle and repeat come back at launch.
    #[serde(rename = "settings.persistQueue")]
    pub persist_queue: bool,

    // Downloads
    #[serde(rename = "settings.downloadQuality")]
    pub download_quality: DownloadQuality,
    /// Liking a song also saves it.
    #[serde(rename = "settings.autoDownloadOnLike")]
    pub auto_download_on_like: bool,
    /// Opening a podcast saves its new episodes (at most 10).
    #[serde(rename = "settings.autoDownloadNewEpisodes")]
    pub auto_download_new_episodes: bool,

    // Radio: the options Start Radio last used.
    #[serde(rename = "settings.lastRadioStyle")]
    pub last_radio_style: RadioStyle,
    #[serde(rename = "settings.lastRadioLimit")]
    pub last_radio_limit: usize,
    #[serde(rename = "settings.lastRadioAllowExplicit")]
    pub last_radio_allow_explicit: bool,

    // Content
    #[serde(rename = "settings.hideExplicit")]
    pub hide_explicit: bool,
    #[serde(rename = "settings.showQuickPicks")]
    pub show_quick_picks: bool,
    #[serde(rename = "settings.quickPicksSize")]
    pub quick_picks_size: QuickPicksSize,
    #[serde(rename = "settings.contentCountry")]
    pub content_country: String,
    /// Songs added to a playlist in manual order go to its top.
    #[serde(rename = "settings.addSongsToTop")]
    pub add_songs_to_top: bool,

    // Lyrics providers
    #[serde(rename = "settings.disabledLyricsProviders")]
    pub disabled_lyrics_providers: Vec<String>,
    /// Swift `LyricsSettings.providerOrder`; empty means the default order.
    #[serde(rename = "lyricsProviderOrder")]
    pub lyrics_provider_order: Vec<String>,

    /// A show's speed other than 1× was picked, on any device (the Time
    /// Bender badge). It never turns false again.
    #[serde(rename = "settings.timeBender")]
    pub time_bender: bool,

    // Privacy
    #[serde(rename = "settings.trackPlayHistory")]
    pub track_play_history: bool,
    #[serde(rename = "settings.trackSearchHistory")]
    pub track_search_history: bool,
    /// Searches, plays, scrobbles and Discord stay unrecorded; no suggestions are asked for.
    #[serde(rename = "settings.isIncognito")]
    pub is_incognito: bool,

    // Search (Swift keeps these in `SearchViewModel`'s defaults)
    /// Recent searches, newest first.
    #[serde(rename = "Search.history")]
    pub search_history: Vec<String>,
    #[serde(rename = "Search.sort")]
    pub search_sort: SearchSort,
    /// "2026-9": the month whose Recap card ✕ hid from Home.
    #[serde(rename = "recap.dismissedMonth")]
    pub recap_dismissed_month: String,
    /// When the saved session that ✕ hid was saved.
    #[serde(rename = "devices.hiddenSession")]
    pub hidden_session: i64,

    // Listen Together
    #[serde(rename = "settings.listenTogetherServerURL")]
    pub listen_together_server_url: String,
    /// Empty: the account's name.
    #[serde(rename = "settings.listenTogetherUsername")]
    pub listen_together_username: String,

    // Sync
    #[serde(rename = "settings.syncArtists")]
    pub sync_artists: bool,
    #[serde(rename = "settings.syncPlaylists")]
    pub sync_playlists: bool,
    #[serde(rename = "settings.syncAlbums")]
    pub sync_albums: bool,
    #[serde(rename = "settings.syncPodcasts")]
    pub sync_podcasts: bool,
    #[serde(rename = "settings.syncSongs")]
    pub sync_songs: bool,
}

impl Default for SettingsStore {
    fn default() -> Self {
        Self {
            theme_mode: ThemeMode::System,
            accent_name: "Default".to_owned(),
            glass_frost: 0.5,
            match_artwork: false,
            cover_pages: true,
            title_fonts: true,
            animated_covers: true,
            library_layout: LibraryLayout::Grid,
            library_sort: LibrarySort::Saved,
            player_style: PlayerStyle::Immersive,
            player_background_style: PlayerBackgroundStyle::Dynamic,
            default_tab: 0,
            lyrics_alignment: LyricsAlignment::Center,
            lyrics_offset_seconds: 0.0,
            show_interval_indicator: true,
            romanize_current_track: true,
            translate_lyrics: false,
            translate_language: String::new(),
            karaoke_greeting_count: 0,
            audio_quality: AudioQuality::Auto,
            audio_normalization: false,
            gapless_playback: true,
            persistent_play_pause: false,
            hide_videos: false,
            autoplay_similar: true,
            infinite_radio: true,
            fade_on_switch: true,
            persist_queue: false,
            download_quality: DownloadQuality::Auto,
            auto_download_on_like: false,
            auto_download_new_episodes: false,
            last_radio_style: RadioStyle::Similar,
            last_radio_limit: 25,
            last_radio_allow_explicit: true,
            hide_explicit: false,
            show_quick_picks: true,
            quick_picks_size: QuickPicksSize::Grid3x3,
            content_country: "US".to_owned(),
            add_songs_to_top: false,
            disabled_lyrics_providers: Vec::new(),
            lyrics_provider_order: Vec::new(),
            time_bender: false,
            track_play_history: true,
            track_search_history: true,
            is_incognito: false,
            search_history: Vec::new(),
            search_sort: SearchSort::Relevant,
            recap_dismissed_month: String::new(),
            hidden_session: 0,
            listen_together_server_url: crate::together::DEFAULT_SERVER_URL.to_owned(),
            listen_together_username: String::new(),
            sync_artists: true,
            sync_playlists: true,
            sync_albums: true,
            sync_podcasts: true,
            sync_songs: true,
        }
    }
}

impl SettingsStore {
    /// `settings_defaults.json` next to `IncrementalSyncService::default_defaults_path()`.
    pub fn default_path() -> Option<PathBuf> {
        IncrementalSyncService::default_defaults_path()
            .map(|path| path.with_file_name("settings_defaults.json"))
    }

    /// A missing or unreadable file reads as the defaults. A key whose value
    /// this version cannot read (wrong type, a newer app's enum case) reads as
    /// its default; the other keys stay.
    pub fn load(path: &Path) -> Self {
        load_keeping_valid_keys(path)
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        write_whole(path, &serde_json::to_vec(self)?)
    }

    /// The lyrics providers to ask, in order: the saved order with providers it
    /// does not name appended (Swift `LyricsProviderOrderView.onAppear`).
    pub fn lyrics_settings(&self) -> LyricsSettings {
        LyricsSettings::from_saved(
            self.lyrics_provider_order.clone(),
            self.disabled_lyrics_providers.iter().cloned().collect(),
        )
    }

    /// Swift `RadioOptions.saved`.
    pub fn radio_options(&self) -> RadioOptions {
        RadioOptions {
            style: self.last_radio_style,
            limit: self.last_radio_limit,
            allow_explicit: self.last_radio_allow_explicit,
        }
    }

    /// Swift `RadioOptions.save`.
    pub fn save_radio_options(&mut self, options: RadioOptions) {
        self.last_radio_style = options.style;
        self.last_radio_limit = options.limit;
        self.last_radio_allow_explicit = options.allow_explicit;
    }

    /// Swift `SyncBridge` maps the five sync toggles onto the sync options.
    pub fn sync_options(&self) -> LibrarySyncOptions {
        LibrarySyncOptions {
            sync_artists: self.sync_artists,
            sync_playlists: self.sync_playlists,
            sync_albums: self.sync_albums,
            sync_podcasts: self.sync_podcasts,
            sync_songs: self.sync_songs,
        }
    }

    /// Swift `syncTropLocale`: the region, English text.
    pub fn locale(&self) -> (String, String) {
        let country = if self.content_country.is_empty() {
            "US"
        } else {
            &self.content_country
        };
        (country.to_owned(), "en".to_owned())
    }

    /// "Off", or a signed value like "+1.5s" (Swift `offsetDescription`).
    pub fn offset_description(&self) -> String {
        let value = self.lyrics_offset_seconds;
        if value == 0.0 {
            return "Off".to_owned();
        }
        let digits = format!("{:.2}", value.abs());
        let digits = digits.trim_end_matches('0').trim_end_matches('.');
        format!("{}{digits}s", if value < 0.0 { "-" } else { "+" })
    }

    /// Moves provider `id` one place up (`-1`) or down (`1`) in the full order.
    pub fn move_lyrics_provider(&mut self, id: &str, step: isize) {
        let mut order = self.lyrics_settings().provider_order;
        if let Some(from) = order.iter().position(|p| p == id) {
            let to = from.saturating_add_signed(step).min(order.len() - 1);
            order.swap(from, to);
        }
        self.lyrics_provider_order = order;
    }

    pub fn set_lyrics_provider_enabled(&mut self, id: &str, enabled: bool) {
        self.disabled_lyrics_providers.retain(|p| p != id);
        if !enabled {
            self.disabled_lyrics_providers.push(id.to_owned());
            self.disabled_lyrics_providers.sort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreadable_search_settings_fall_back_and_keep_the_other_keys() {
        let dir = std::env::temp_dir().join(format!("woof-search-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(
            &path,
            r#"{"Search.sort":"bogus","Search.history":"not a list","settings.isIncognito":true,"settings.hideExplicit":true}"#,
        )
        .unwrap();
        let settings: SettingsStore = load_keeping_valid_keys(&path);
        assert_eq!(settings.search_sort, SearchSort::Relevant);
        assert!(settings.search_history.is_empty());
        assert!(settings.is_incognito && settings.hide_explicit);
        std::fs::write(&path, "\u{0}\u{0}{{{").unwrap();
        let settings: SettingsStore = load_keeping_valid_keys(&path);
        assert!(settings.track_search_history && !settings.is_incognito);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_keys_read_as_swift_defaults() {
        let settings: SettingsStore =
            serde_json::from_str(r#"{"settings.hideExplicit": true}"#).unwrap();
        assert!(settings.hide_explicit);
        assert!(settings.show_quick_picks);
        assert_eq!(settings.content_country, "US");
        assert_eq!(settings.lyrics_alignment, LyricsAlignment::Center);
        assert_eq!(settings.theme_mode, ThemeMode::System);
        let dark: SettingsStore =
            serde_json::from_str(r#"{"settings.themeMode": "dark"}"#).unwrap();
        assert_eq!(dark.theme_mode, ThemeMode::Dark);
    }

    #[test]
    fn download_settings_default_to_swift_and_use_its_keys() {
        let settings = SettingsStore::default();
        assert_eq!(settings.download_quality, DownloadQuality::Auto);
        assert!(!settings.auto_download_on_like && !settings.auto_download_new_episodes);
        let raw = serde_json::to_string(&SettingsStore {
            download_quality: DownloadQuality::Standard,
            auto_download_on_like: true,
            ..settings
        })
        .unwrap();
        assert!(raw.contains(r#""settings.downloadQuality":"standard""#));
        assert!(raw.contains(r#""settings.autoDownloadOnLike":true"#));
    }

    #[test]
    fn saves_and_loads_with_swift_keys() {
        let dir = std::env::temp_dir().join(format!("woof-settings-{}", std::process::id()));
        let path = dir.join("settings_defaults.json");
        let settings = SettingsStore {
            audio_quality: AudioQuality::Low,
            lyrics_alignment: LyricsAlignment::Right,
            ..SettingsStore::default()
        };
        settings.save(&path).unwrap();
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(raw.contains(r#""settings.audioQuality":"low""#));
        assert_eq!(SettingsStore::load(&path), settings);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn one_unreadable_key_keeps_the_others() {
        let dir = std::env::temp_dir().join(format!("woof-settings-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings_defaults.json");
        std::fs::write(
            &path,
            r#"{"settings.lyricsAlignment":"justify","settings.hideExplicit":true,"settings.defaultTab":"x","settings.lyricsOffsetSeconds":null}"#,
        )
        .unwrap();
        let loaded = SettingsStore::load(&path);
        assert!(loaded.hide_explicit);
        assert_eq!(loaded.lyrics_alignment, LyricsAlignment::Center);
        assert_eq!(loaded.default_tab, 0);
        std::fs::write(&path, "[1,2").unwrap();
        assert_eq!(SettingsStore::load(&path), SettingsStore::default());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn parallel_saves_leave_one_whole_file() {
        let dir = std::env::temp_dir().join(format!("woof-settings-par-{}", std::process::id()));
        let path = dir.join("settings_defaults.json");
        let handles: Vec<_> = (0..16)
            .map(|i| {
                let path = path.clone();
                std::thread::spawn(move || {
                    let settings = SettingsStore {
                        accent_name: i.to_string().repeat(4000),
                        ..SettingsStore::default()
                    };
                    for _ in 0..20 {
                        settings.save(&path).unwrap();
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }
        let loaded: SettingsStore = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(loaded.accent_name.len() >= 4000);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn moving_a_provider_keeps_every_provider() {
        let mut settings = SettingsStore::default();
        settings.move_lyrics_provider("lrclib", -1);
        assert_eq!(
            settings.lyrics_settings().provider_order,
            [
                "musixmatch",
                "lrclib",
                "youtubemusic",
                "netease",
                "kugou",
                "genius"
            ]
        );
        settings.move_lyrics_provider("lrclib", -1);
        settings.move_lyrics_provider("lrclib", -1);
        assert_eq!(settings.lyrics_provider_order[0], "lrclib");
        settings.move_lyrics_provider("genius", 1);
        assert_eq!(settings.lyrics_provider_order[5], "genius");
    }

    #[test]
    fn quick_picks_size_uses_swift_values() {
        let settings: SettingsStore =
            serde_json::from_str(r#"{"settings.quickPicksSize": "3x2"}"#).unwrap();
        assert_eq!(settings.quick_picks_size.per_page(), 6);
        assert_eq!(SettingsStore::default().quick_picks_size.per_page(), 9);
        let raw = serde_json::to_string(&settings).unwrap();
        assert!(raw.contains(r#""settings.quickPicksSize":"3x2""#));
    }

    #[test]
    fn offset_reads_like_swift() {
        let mut settings = SettingsStore::default();
        assert_eq!(settings.offset_description(), "Off");
        settings.lyrics_offset_seconds = 1.5;
        assert_eq!(settings.offset_description(), "+1.5s");
        settings.lyrics_offset_seconds = -0.25;
        assert_eq!(settings.offset_description(), "-0.25s");
    }

    #[test]
    fn one_unreadable_key_in_a_last_fm_or_discord_file_keeps_the_others() {
        use crate::integrations::discord::discord_defaults::DiscordSettings;
        use crate::integrations::last_fm::last_fm_defaults::LastFMSettings;
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-trop");
        std::fs::create_dir_all(&dir).unwrap();
        let last_fm = dir.join("last_fm.json");
        std::fs::write(
            &last_fm,
            r#"{"lastfmUsername":"wolf","lastfmScrobblingEnable":true,"scrobbleDelayPercent":"half"}"#,
        )
        .unwrap();
        let loaded = LastFMSettings::load(&last_fm);
        assert_eq!(loaded.username.as_deref(), Some("wolf"));
        assert!(loaded.scrobbling_enabled);
        assert_eq!(loaded.scrobble_delay_percent, 0.5);
        let discord = dir.join("discord.json");
        std::fs::write(
            &discord,
            r#"{"discordRPCEnable":false,"discordAdvancedMode":3}"#,
        )
        .unwrap();
        let loaded = DiscordSettings::load(&discord);
        assert!(!loaded.enabled && !loaded.advanced_mode);
    }
}
