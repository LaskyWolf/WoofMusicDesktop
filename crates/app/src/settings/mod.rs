//! The Settings page, one tab per Swift settings screen: Appearance, Player,
//! Content, Lyrics (`LyricsSettingsView`, `LyricsProviderOrderView`), Sync
//! (`crate::sync`), Integrations (`IntegrationsSettingsView`: Discord,
//! Last.fm, ListenBrainz, Odesli) and Diagnostics (`DiagnosticsView`); plus
//! "Copy song link".

mod appearance;
mod diagnostics_page;
mod integrations_page;
pub(crate) mod problems;
mod updater;
mod updates_page;
mod widgets;

pub(crate) use widgets::*;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::design::focus::button;
use iced::font::Weight;
use iced::widget::{Space, column, container, pick_list, row, slider, text, text_input, toggler};
use iced::{Alignment, Background, Border, Color, Element, Length, Task};
use trop::integrations::discord::discord_activity_builder::DiscordActivityBuilder;
use trop::integrations::discord::discord_defaults::{DiscordDefaults, DiscordSettings};
use trop::integrations::discord::discord_presence::ActivityType;
use trop::integrations::last_fm::last_fm_defaults::LastFMSettings;
use trop::network::models::yt_item::SongItem;
use trop::player::block_list::BlockList;
use trop::player::crossfade::TransitionSettings;
use trop::player::lyrics::lyrics_manager::LyricsProviderRegistry;
use trop::player::youtube_history_report::YouTubeHistoryReport;
use trop::settings::settings_store::{
    AUDIO_QUALITIES, COUNTRIES, DEFAULT_TABS, LibraryLayout, LyricsAlignment,
    PlayerBackgroundStyle, PlayerStyle, QuickPicksSize, SettingsStore, ThemeMode,
};

use crate::integrations::integrations::{Action, Status};
use crate::services::Services;
use crate::transitions::Transitions;
use crate::{Route, Session, integrations, theme, ui};
use updater::{Installed, Release};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Appearance,
    Player,
    Content,
    Lyrics,
    Downloads,
    Sync,
    Integrations,
    Diagnostics,
}

impl Tab {
    const ALL: [(Tab, &'static str); 8] = [
        (Tab::Appearance, "Appearance"),
        (Tab::Player, "Player"),
        (Tab::Content, "Content"),
        (Tab::Lyrics, "Lyrics"),
        (Tab::Downloads, "Downloads"),
        (Tab::Sync, "Settings Sync"),
        (Tab::Integrations, "Integrations"),
        (Tab::Diagnostics, "Diagnostics"),
    ];

    /// The tab named `name`, any case: `WOOF_PAGE=settings:lyrics`.
    pub fn named(name: &str) -> Option<Tab> {
        Tab::ALL
            .into_iter()
            .find(|(_, label)| label.eq_ignore_ascii_case(name))
            .map(|(tab, _)| tab)
    }

    /// The tab's name, as its page's title.
    pub fn label(self) -> &'static str {
        Tab::ALL
            .iter()
            .find(|(tab, _)| *tab == self)
            .map_or("Settings", |(_, label)| label)
    }
}

/// Who is signed in, as the badge shows it.
#[derive(Clone, Copy)]
pub struct Account<'a> {
    pub covers: &'a crate::ui::Covers,
    /// The photo's URL.
    pub photo: Option<&'a str>,
    pub name: &'a str,
    pub signed_in: bool,
}

/// The last row of the profile.
pub fn diagnostics_row<'a>() -> Element<'a, crate::Message> {
    let tab = Tab::Diagnostics;
    let open = crate::Message::Navigate(Route::SettingsTab(tab));
    nav_row(icons::PULSE, tab.label(), open)
}

/// A category: its glyph in the accent, its name and a chevron
/// (Swift `SettingsNavigationRow`).
fn nav_row<'a>(
    icon: &'static [u8],
    label: &'static str,
    message: crate::Message,
) -> Element<'a, crate::Message> {
    let content = row![
        ui::icon(icon, 20.0).style(|_, _| iced::widget::svg::Style {
            color: Some(theme::accent_text()),
        }),
        text(label)
            .size(15)
            .font(theme::weight(Weight::Medium))
            .width(Length::Fill),
        chevron(),
    ]
    .spacing(14)
    .padding([14, 18])
    .align_y(Alignment::Center);
    row_button(content, message)
}

pub(crate) fn chevron<'a>() -> Element<'a, crate::Message> {
    ui::icon(crate::song_menu::icons::FORWARD, 14.0)
        .style(|_, _| iced::widget::svg::Style {
            color: Some(theme::secondary()),
        })
        .into()
}

/// A whole row of a group that opens something, washed under the pointer.
fn row_button<'a>(
    content: impl Into<Element<'a, crate::Message>>,
    message: crate::Message,
) -> Element<'a, crate::Message> {
    button(content)
        .width(Length::Fill)
        .padding(0)
        .on_press(message)
        .style(|_, status| button::Style {
            background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                .then_some(Background::Color(theme::hover())),
            border: Border::default().rounded(GROUP_RADIUS),
            text_color: theme::text(),
            ..button::Style::default()
        })
        .into()
}

/// Glyphs drawn for Settings, after SF Symbols' shapes.
pub(crate) mod icons {
    /// `paintpalette`.
    pub const PALETTE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="none" stroke="#fff" stroke-width="2" stroke-linejoin="round" d="M12 3.5c-4.9 0-8.5 3.6-8.5 8.2 0 4.3 3.4 7.8 7.9 7.8 1.4 0 2.1-.8 2.1-1.8 0-1.3-1.1-1.7-1.1-2.9 0-1 .8-1.6 1.8-1.6h2.2c2.4 0 4.1-1.6 4.1-4C20.5 6.3 16.8 3.5 12 3.5z"/><g fill="#fff"><circle cx="7.6" cy="11.5" r="1.4"/><circle cx="10" cy="7.6" r="1.4"/><circle cx="14.6" cy="7.6" r="1.4"/></g></svg>"##;
    /// `play.circle`.
    pub const PLAY_CIRCLE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5" fill="none" stroke="#fff" stroke-width="2"/><path fill="#fff" d="M10 8.4v7.2a.6.6 0 0 0 .9.5l5.7-3.6a.6.6 0 0 0 0-1l-5.7-3.6a.6.6 0 0 0-.9.5z"/></svg>"##;
    /// `keyboard`.
    pub const KEYBOARD: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="2.5" y="6" width="19" height="12" rx="2.5" fill="none" stroke="#fff" stroke-width="2"/><path d="M6.5 10h.01M10.2 10h.01M13.9 10h.01M17.5 10h.01M8 14h8" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"/></svg>"##;
    /// `globe`.
    pub const GLOBE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="1.8"><circle cx="12" cy="12" r="8.5"/><ellipse cx="12" cy="12" rx="3.6" ry="8.5"/><path d="M3.5 12h17M5 7.5h14M5 16.5h14"/></g></svg>"##;
    /// `arrow.triangle.2.circlepath`.
    pub const SYNC: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4.5 10.5a7.7 7.7 0 0 1 13.6-3.2L20 9.5M19.5 13.5a7.7 7.7 0 0 1-13.6 3.2L4 14.5"/><path d="M20 4.8v4.7h-4.7M4 19.2v-4.7h4.7"/></g></svg>"##;
    /// `puzzlepiece.extension`.
    pub const PUZZLE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="none" stroke="#fff" stroke-width="2" stroke-linejoin="round" d="M5 8h3.2a2.3 2.3 0 1 1 4.6 0H16v3.2a2.3 2.3 0 1 1 0 4.6V19H12.8a2.3 2.3 0 1 0-4.6 0H5v-3.2a2.3 2.3 0 1 0 0-4.6z"/></svg>"##;
    /// `waveform.path.ecg`.
    pub const PULSE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" d="M3 12h4l2-5 4 10 2.5-6.5L17 12h4"/></svg>"##;
}

pub struct State {
    /// The saved settings; every change goes through `Message::Change`.
    pub prefs: SettingsStore,
    tab: Tab,
    /// Diagnostics' Copy Report was pressed: its button shows a check.
    report_copied: bool,
    /// What Check Account found; `Some(None)` while it asks.
    account_check: Option<Option<String>>,
    /// `None` until the integrations thread first answers.
    status: Option<Status>,
    /// Why the status could not load, or the last toggle did not save.
    error: Option<String>,
    last_fm_waiting: bool,
    last_fm_error: Option<String>,
    token: String,
    listen_brainz_connecting: bool,
    listen_brainz_error: Option<String>,
    odesli_key: String,
    odesli_connecting: bool,
    odesli_error: Option<String>,
    /// Warnings and errors of the log, read when Diagnostics opens.
    problems: Vec<String>,

    /// Bytes used and saved songs, read when the Downloads tab opens.
    download_stats: Option<(u64, usize)>,
    /// Diagnostics' Updates group.
    update: Update,
    update_check: bool,
    /// How this copy updates, read once: finding out writes a test file.
    install: updater::Install,
}

#[derive(Debug, Clone, Default)]
enum Update {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Installing(Release),
    /// Installed; the next start runs it.
    Restart(Release),
    Failed(String),
}

#[derive(Debug, Clone)]
pub enum Message {
    Tab(Tab),
    DownloadStats((u64, usize)),
    /// A setting changed: saved, and handed to the services that read it.
    Change(SettingsStore),
    CopyReport(String),
    CheckAccount,
    AccountChecked(Result<String, String>),
    Load,
    Loaded(Result<Status, String>),
    /// A switch: `SetDiscord` or `SetScrobbling`.
    Set(Action),
    /// Last.fm and Discord options: shown at once, saved by the integrations thread.
    LastFmOptions(Box<LastFMSettings>),
    DiscordOptions(Box<DiscordSettings>),
    /// Diagnostics: forget the problems logged so far.
    ClearProblems,
    ShowLog,
    Saved(Result<Status, String>),
    LastFmConnect,
    LastFmDone(Result<Status, String>),
    LastFmDisconnect,
    TokenInput(String),
    ListenBrainzConnect,
    ListenBrainzDone(Result<Status, String>),
    ListenBrainzDisconnect,
    OdesliKeyInput(String),
    OdesliConnect,
    OdesliDone(Result<Status, String>),
    OdesliDisconnect,
    CheckUpdate,
    /// The check's answer; `true` for the check at start, which only speaks up
    /// when there is a new version.
    UpdateChecked(Result<Option<Release>, String>, bool),
    InstallUpdate,
    UpdateInstalled(Result<Installed, String>),
    /// The "Check for updates" switch.
    UpdateCheck(bool),
    OpenReleases,
}

/// Looks for a new version; at start only where this copy can install it.
pub fn check_update(at_start: bool) -> Task<crate::Message> {
    if at_start && !updater::check_at_start() {
        return Task::none();
    }
    Task::perform(updater::check(), move |result| {
        crate::Message::Settings(Message::UpdateChecked(result, at_start))
    })
}

/// Reads the integrations' status, at start and when Settings opens.
pub fn load() -> Task<crate::Message> {
    ask(Action::Status, Message::Loaded)
}

fn ask(action: Action, done: fn(Result<Status, String>) -> Message) -> Task<crate::Message> {
    Task::perform(integrations::integrations::request(action), move |result| {
        crate::Message::Settings(done(result))
    })
}

/// The country's English name, for the region menu.
fn country_name(code: &str) -> &'static str {
    match code {
        "US" => "United States",
        "GB" => "United Kingdom",
        "CA" => "Canada",
        "AU" => "Australia",
        "FR" => "France",
        "DE" => "Germany",
        "ES" => "Spain",
        "IT" => "Italy",
        "PT" => "Portugal",
        "JP" => "Japan",
        "KR" => "South Korea",
        "MX" => "Mexico",
        "BR" => "Brazil",
        "IN" => "India",
        _ => "Other",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Country(&'static str);

impl std::fmt::Display for Country {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(country_name(self.0))
    }
}

/// Runs `save` off the UI thread, in the order this was called: the last
/// change wins, and sync's state is never on disk before the settings it
/// describes. Out of order, the next launch would take the older settings for
/// new changes and send them to the other devices.
pub(crate) fn save_in_order<T: Send + 'static>(
    save: impl FnOnce() -> T + Send + 'static,
) -> impl Future<Output = Option<T>> + Send {
    static SAVES: SaveQueue = SaveQueue::new();
    SAVES.add(save)
}

struct SaveQueue {
    waiting: Mutex<VecDeque<Box<dyn FnOnce() + Send>>>,
    saving: Mutex<()>,
}

impl SaveQueue {
    const fn new() -> Self {
        Self {
            waiting: Mutex::new(VecDeque::new()),
            saving: Mutex::new(()),
        }
    }

    fn waiting(&self) -> MutexGuard<'_, VecDeque<Box<dyn FnOnce() + Send>>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn add<T: Send + 'static>(
        &'static self,
        save: impl FnOnce() -> T + Send + 'static,
    ) -> impl Future<Output = Option<T>> + Send {
        let (done, result) = tokio::sync::oneshot::channel();
        self.waiting().push_back(Box::new(move || {
            let _ = done.send(save());
        }));
        async move {
            // Each call runs every save waiting, so one whose task was dropped
            // holds nothing up.
            let _ = tokio::task::spawn_blocking(|| {
                let _turn = self.saving.lock().unwrap_or_else(PoisonError::into_inner);
                loop {
                    // Not locked during the save: the UI thread adds to it.
                    let Some(save) = self.waiting().pop_front() else {
                        break;
                    };
                    save();
                }
            })
            .await;
            result.await.ok()
        }
    }
}

/// The blocked artists and songs, each with its Allow.
fn blocked<'a>() -> Element<'a, crate::Message> {
    let list = BlockList::shared();
    if list.is_empty() {
        return group(vec![setting(
            "Nothing Blocked",
            caption("To block a song or artist, open a song's menu and choose More."),
            None,
        )]);
    }
    let allow = |entry| Some(pill("Allow", Some(crate::Message::Allow(entry))));
    let artists = list.artists.iter().map(|artist| {
        let entry = crate::Blocked::Artist(artist.clone());
        setting(artist.name.clone(), caption("Artist"), allow(entry))
    });
    let songs = list.songs.iter().map(|song| {
        let entry = crate::Blocked::Song(song.id.clone());
        let detail = caption(format!("Song · {}", song.artist));
        setting(song.title.clone(), detail, allow(entry))
    });
    group(artists.chain(songs).collect())
}

/// The settings file, `None` when there is no data folder.
fn prefs_path() -> Option<std::path::PathBuf> {
    SettingsStore::default_path()
}

impl State {
    /// The saved settings, handed to `services`.
    pub fn new(services: &Services) -> Self {
        let prefs =
            prefs_path().map_or_else(SettingsStore::default, |path| SettingsStore::load(&path));
        services.apply_settings(&prefs);
        Self {
            prefs,
            tab: Tab::default(),
            report_copied: false,
            account_check: None,
            status: None,
            error: None,
            last_fm_waiting: false,
            last_fm_error: None,
            token: String::new(),
            listen_brainz_connecting: false,
            listen_brainz_error: None,
            odesli_key: String::new(),
            odesli_connecting: false,
            odesli_error: None,
            problems: Vec::new(),

            download_stats: None,
            update: Update::Idle,
            update_check: updater::check_enabled(),
            install: updater::install(),
        }
    }

    /// The app opens with the Search panel (Swift `defaultTab`).
    pub fn starts_on_search(&self) -> bool {
        self.prefs.default_tab == 3
    }

    /// The page the app opens on (Swift `defaultTab`). On Search, its panel
    /// opens over Home.
    pub fn start_route(&self) -> Route {
        match self.prefs.default_tab {
            1 => Route::Library,
            2 => Route::Explore,
            _ => Route::Home,
        }
    }

    /// Saves `prefs` off the UI thread and hands them to the services; Home
    /// reloads when what it shows changed.
    pub(crate) fn change(
        &mut self,
        prefs: SettingsStore,
        services: &Arc<Services>,
    ) -> Task<crate::Message> {
        let home_changed = prefs.hide_explicit != self.prefs.hide_explicit
            || prefs.show_quick_picks != self.prefs.show_quick_picks
            || prefs.content_country != self.prefs.content_country;
        let country_changed = prefs.content_country != self.prefs.content_country;
        self.prefs = prefs.clone();
        services.apply_settings(&prefs);
        let save = match prefs_path() {
            Some(path) => Task::future(save_in_order(move || {
                if let Err(error) = prefs.save(&path) {
                    eprintln!("Settings were not saved: {error}");
                }
            }))
            .discard(),
            None => Task::none(),
        };
        let home = if home_changed {
            crate::load_home(services)
        } else {
            Task::none()
        };
        let explore = if country_changed {
            let load = services.clone().load_explore();
            Task::perform(load, crate::Message::ExploreLoaded)
        } else {
            Task::none()
        };
        Task::batch([save, home, explore])
    }

    pub fn stats(&self, services: &Arc<Services>) -> Task<crate::Message> {
        Task::perform(services.clone().download_stats(), |stats| {
            crate::Message::Settings(Message::DownloadStats(stats))
        })
    }

    pub fn update(&mut self, message: Message, services: &Arc<Services>) -> Task<crate::Message> {
        match message {
            message @ (Message::Tab(..)
            | Message::DownloadStats(..)
            | Message::Change(..)
            | Message::CopyReport(..)
            | Message::CheckAccount
            | Message::AccountChecked(..)
            | Message::Load
            | Message::Loaded(..)) => self.update_tab(message, services),
            message @ (Message::Set(..)
            | Message::LastFmOptions(..)
            | Message::DiscordOptions(..)
            | Message::ClearProblems
            | Message::ShowLog
            | Message::Saved(..)) => self.update_set(message),
            message @ (Message::LastFmConnect
            | Message::LastFmDone(..)
            | Message::LastFmDisconnect
            | Message::TokenInput(..)
            | Message::ListenBrainzConnect
            | Message::ListenBrainzDone(..)
            | Message::ListenBrainzDisconnect
            | Message::OdesliKeyInput(..)) => self.update_last_fm_connect(message),
            message @ (Message::OdesliConnect
            | Message::OdesliDone(..)
            | Message::OdesliDisconnect) => self.update_odesli_connect(message),
            message @ (Message::CheckUpdate
            | Message::UpdateChecked(..)
            | Message::InstallUpdate
            | Message::UpdateInstalled(..)
            | Message::UpdateCheck(..)
            | Message::OpenReleases) => self.update_updates(message),
        }
    }

    fn update_tab(&mut self, message: Message, services: &Arc<Services>) -> Task<crate::Message> {
        match message {
            Message::Tab(tab) => {
                self.tab = tab;
                if tab == Tab::Diagnostics {
                    self.problems = crate::problems::recent();
                }
                self.report_copied = false;
                self.account_check = None;
                if tab == Tab::Downloads {
                    return self.stats(services);
                }
                Task::none()
            }
            Message::DownloadStats(stats) => {
                self.download_stats = Some(stats);
                Task::none()
            }
            Message::Change(prefs) => self.change(prefs, services),
            Message::CopyReport(report) => {
                self.report_copied = true;
                iced::clipboard::write(report)
            }
            Message::CheckAccount => {
                self.account_check = Some(None);
                Task::perform(services.clone().account_name(), |result| {
                    crate::Message::Settings(Message::AccountChecked(result))
                })
            }
            Message::AccountChecked(result) => {
                self.account_check = Some(Some(match result {
                    Ok(name) if name.is_empty() || name == "Guest" => {
                        "Guest menu (session not recognised)".to_owned()
                    }
                    Ok(name) => format!("OK, {name}"),
                    Err(error) => format!("Failed: {error}"),
                }));
                Task::none()
            }
            Message::Load => Task::batch([load(), self.stats(services)]),
            Message::Loaded(result) => {
                match result {
                    Ok(status) => {
                        self.status = Some(status);
                        self.error = None;
                    }
                    Err(error) => self.error = Some(error),
                }
                Task::none()
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }

    fn update_set(&mut self, message: Message) -> Task<crate::Message> {
        match message {
            Message::Set(action) => {
                // The switch moves at once; the answer confirms it.
                if let Some(status) = &mut self.status {
                    match action {
                        Action::SetDiscord(on) => status.discord = on,
                        Action::SetScrobbling(on) => status.scrobbling = on,
                        _ => {}
                    }
                }
                ask(action, Message::Saved)
            }
            Message::LastFmOptions(options) => {
                if let Some(status) = &mut self.status {
                    status.last_fm_options = (*options).clone();
                }
                ask(Action::SetLastFmOptions(options), Message::Saved)
            }
            Message::DiscordOptions(options) => {
                if let Some(status) = &mut self.status {
                    status.discord_options = (*options).clone();
                }
                ask(Action::SetDiscordOptions(options), Message::Saved)
            }
            Message::ClearProblems => {
                crate::problems::clear();
                self.problems.clear();
                Task::none()
            }
            Message::ShowLog => {
                let folder =
                    crate::problems::log_path().and_then(|p| p.parent().map(ToOwned::to_owned));
                match folder.map(|folder| {
                    integrations::integrations::open_in_browser(&folder.to_string_lossy())
                }) {
                    Some(Err(error)) => Task::done(crate::Message::Notify(format!(
                        "Couldn't open the folder: {error}"
                    ))),
                    _ => Task::none(),
                }
            }
            Message::Saved(Ok(mut status)) => {
                // What was typed since the request went out stays.
                if let Some(old) = &self.status {
                    status.last_fm_options = old.last_fm_options.clone();
                    status.discord_options = old.discord_options.clone();
                }
                self.status = Some(status);
                self.error = None;
                Task::none()
            }
            Message::Saved(Err(error)) => {
                self.error = Some(error);
                // Puts the switches back where the saved settings are.
                load()
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }

    pub fn view<'a>(&'a self, app: &'a crate::App) -> Element<'a, crate::Message> {
        // `None` without libmpv: no transitions group then.
        let transitions = app.transitions.as_ref().map(|it| &it.settings);
        let body = match self.tab {
            Tab::Appearance => self.appearance(),
            Tab::Player => self.player(transitions, app.defaults.skip_non_music),
            Tab::Content => self.content(),
            Tab::Lyrics => self.lyrics(),
            Tab::Downloads => self.downloads(),
            Tab::Sync => app.sync.view(),
            Tab::Integrations => self.integrations(app.player.song()),
            Tab::Diagnostics => self.diagnostics(app),
        };
        let page = column![body].max_width(720);
        ui::scroll_page(vec![container(page).center_x(Length::Fill).into()])
    }

    /// A switch that saves `change` with its new state.
    fn toggle<'a>(
        &'a self,
        on: bool,
        change: fn(&mut SettingsStore, bool),
    ) -> Element<'a, crate::Message> {
        toggle(on, move |on| self.set(|p| change(p, on)))
    }

    /// A copy of the settings with one change, as the message that saves it.
    fn set(&self, change: impl FnOnce(&mut SettingsStore)) -> crate::Message {
        let mut prefs = self.prefs.clone();
        change(&mut prefs);
        crate::Message::Settings(Message::Change(prefs))
    }

    fn player<'a>(
        &'a self,
        transitions: Option<&'a TransitionSettings>,
        skip_non_music: bool,
    ) -> Element<'a, crate::Message> {
        let audio = group(vec![
            setting(
                "Audio Quality",
                caption("Applies from the next song. Downloads keep their own quality."),
                Some(segmented(AUDIO_QUALITIES.map(|(quality, label)| {
                    (
                        label,
                        self.prefs.audio_quality == quality,
                        self.set(|p| p.audio_quality = quality),
                    )
                }))),
            ),
            setting(
                "Equalizer",
                caption("Adjust the sound with presets or a custom curve."),
                Some(ui::pill_button(
                    "Open",
                    crate::Message::Navigate(crate::Route::Equalizer),
                )),
            ),
            setting(
                "Skip non-music parts",
                caption(
                    "Jumps over the talking intros and skits of music videos, marked by SponsorBlock users.",
                ),
                Some(toggle(skip_non_music, crate::Message::SkipNonMusic)),
            ),
            plain(
                "Audio Normalization",
                self.toggle(self.prefs.audio_normalization, |p, on| {
                    p.audio_normalization = on
                }),
            ),
            plain(
                "Gapless Playback",
                self.toggle(self.prefs.gapless_playback, |p, on| p.gapless_playback = on),
            ),
        ]);
        let queue = group(vec![
            plain(
                "Autoplay Similar",
                self.toggle(self.prefs.autoplay_similar, |p, on| p.autoplay_similar = on),
            ),
            plain(
                "Infinite Radio",
                self.toggle(self.prefs.infinite_radio, |p, on| p.infinite_radio = on),
            ),
            plain(
                "Persist Queue",
                self.toggle(self.prefs.persist_queue, |p, on| p.persist_queue = on),
            ),
        ]);
        let play_pause = group(vec![plain(
            "Persistent Play/Pause",
            self.toggle(self.prefs.persistent_play_pause, |p, on| {
                p.persistent_play_pause = on
            }),
        )]);
        let mut list = vec![
            ("Audio", "", audio),
            (
                "Queue",
                "Infinite Radio adds more songs when a radio has 5 left. Persist Queue restores your queue, shuffle, and repeat state when the app relaunches.",
                queue,
            ),
            (
                "Playback",
                "On: if the player is paused, a new song you pick stays paused. Off: the new song starts playing.",
                play_pause,
            ),
        ];
        list.push((
            "Music Videos",
            "Music videos play as songs and show their picture as a cover. Off: Video in the player shows the video.",
            group(vec![plain(
                "Never Show Videos",
                self.toggle(self.prefs.hide_videos, |p, on| p.hide_videos = on),
            )]),
        ));
        if let Some(transitions) = transitions {
            let fade = setting(
                "Fade When Switching Songs",
                caption(
                    "Blends into a song you pick while another one plays. Click twice to switch at once.",
                ),
                Some(self.toggle(self.prefs.fade_on_switch, |p, on| p.fade_on_switch = on)),
            );
            list.push((
                "Transitions",
                "AutoMix and Smart Crossfade start from the next song.",
                playback(transitions, fade),
            ));
        }
        sections(list)
    }

    fn content(&self) -> Element<'_, crate::Message> {
        let prefs = &self.prefs;
        let toggle_row = |title: &'static str, on: bool, change: fn(&mut SettingsStore, bool)| {
            let prefs = prefs.clone();
            plain(
                title,
                toggle(on, move |on| {
                    let mut prefs = prefs.clone();
                    change(&mut prefs, on);
                    crate::Message::Settings(Message::Change(prefs))
                }),
            )
        };
        let countries: Vec<Country> = COUNTRIES.iter().map(|code| Country(code)).collect();
        let selected = COUNTRIES
            .iter()
            .find(|code| **code == prefs.content_country)
            .map(|code| Country(code));
        let region = {
            let prefs = prefs.clone();
            pick_list(countries, selected, move |Country(code)| {
                crate::Message::Settings(Message::Change(SettingsStore {
                    content_country: code.to_owned(),
                    ..prefs.clone()
                }))
            })
            .text_size(14)
            .padding([8, 14])
            .style(pick_style)
            .menu_style(menu_style)
        };
        sections(vec![
            (
                "Home",
                "",
                group(vec![
                    toggle_row("Hide Explicit Content", prefs.hide_explicit, |p, on| {
                        p.hide_explicit = on
                    }),
                    toggle_row("Show Quick Picks", prefs.show_quick_picks, |p, on| {
                        p.show_quick_picks = on
                    }),
                    plain(
                        "Quick Picks Size",
                        segmented(QuickPicksSize::ALL.map(|size| {
                            (
                                size.label(),
                                prefs.quick_picks_size == size,
                                self.set(|p| p.quick_picks_size = size),
                            )
                        })),
                    ),
                ]),
            ),
            (
                "Playlists",
                "Songs you add go above the others, not at the end. Playlists that YouTube Music sorts, such as newest first, keep their order.",
                group(vec![toggle_row(
                    "Add Songs to Top",
                    prefs.add_songs_to_top,
                    |p, on| p.add_songs_to_top = on,
                )]),
            ),
            (
                "Region",
                "The country YouTube Music answers for: charts, Explore and Home.",
                group(vec![plain(
                    "Country",
                    crate::design::focus::picks(region, 10.0),
                )]),
            ),
            (
                "Privacy",
                "When off, searches and playback are not recorded here: no recent searches, no play counts, no My Top 100.",
                group(vec![
                    toggle_row(
                        "Track Search History",
                        prefs.track_search_history,
                        |p, on| p.track_search_history = on,
                    ),
                    toggle_row("Track Play History", prefs.track_play_history, |p, on| {
                        p.track_play_history = on
                    }),
                ]),
            ),
            (
                "Library Sync",
                "Choose which library sections sync from your YouTube Music account.",
                group(vec![
                    toggle_row("Sync Artists", prefs.sync_artists, |p, on| {
                        p.sync_artists = on
                    }),
                    toggle_row("Sync Playlists", prefs.sync_playlists, |p, on| {
                        p.sync_playlists = on
                    }),
                    toggle_row("Sync Albums", prefs.sync_albums, |p, on| p.sync_albums = on),
                    toggle_row("Sync Podcasts", prefs.sync_podcasts, |p, on| {
                        p.sync_podcasts = on
                    }),
                    toggle_row("Sync Liked Songs", prefs.sync_songs, |p, on| {
                        p.sync_songs = on
                    }),
                ]),
            ),
            (
                "Blocked",
                "These stay out of radios, suggestions and Home, and the queue passes over them. A click still plays them.",
                blocked(),
            ),
        ])
    }

    /// Swift `DownloadSettingsView`. Wi-Fi Only is not ported: the desktop
    /// has no metered-connection switch.
    fn downloads(&self) -> Element<'_, crate::Message> {
        let prefs = &self.prefs;
        let storage = match self.download_stats {
            Some((bytes, count)) => format!(
                "{} used · {count} offline track{}",
                ui::format_bytes(bytes),
                if count == 1 { "" } else { "s" }
            ),
            None => "Calculating…".to_owned(),
        };
        sections(vec![
            (
                "Storage",
                "",
                group(vec![plain("Downloads", text(storage).size(14).into())]),
            ),
            (
                "Quality",
                "Auto picks the best the song offers. Standard uses less space.",
                group(vec![plain(
                    "Download Quality",
                    segmented(trop::settings::settings_store::DOWNLOAD_QUALITIES.map(
                        |(quality, name)| {
                            (
                                name,
                                prefs.download_quality == quality,
                                self.set(|p| p.download_quality = quality),
                            )
                        },
                    )),
                )]),
            ),
            (
                "Automatic Downloads",
                "",
                group(vec![
                    plain(
                        "Auto-Download on Like",
                        self.toggle(prefs.auto_download_on_like, |p, on| {
                            p.auto_download_on_like = on
                        }),
                    ),
                    plain(
                        "Auto-Download New Episodes",
                        self.toggle(prefs.auto_download_new_episodes, |p, on| {
                            p.auto_download_new_episodes = on
                        }),
                    ),
                ]),
            ),
        ])
    }

    /// Swift `LyricsSettingsView` and `LyricsProviderOrderView` in one list:
    /// each source with its switch and arrows that move it in the order.
    fn lyrics(&self) -> Element<'_, crate::Message> {
        let lyrics = self.prefs.lyrics_settings();
        let providers = LyricsProviderRegistry::all(None);
        let last = lyrics.provider_order.len().saturating_sub(1);
        let rows = lyrics
            .provider_order
            .iter()
            .enumerate()
            .filter_map(|(index, id)| {
                let provider = providers.iter().find(|p| p.id() == id)?;
                let id = provider.id();
                let on = !lyrics.disabled_providers.contains(id);
                let mover = |glyph, step: isize, enabled: bool| {
                    arrow_button(
                        glyph,
                        enabled.then(|| self.set(|p| p.move_lyrics_provider(id, step))),
                    )
                };
                let prefs = self.prefs.clone();
                let control = row![
                    mover(UP, -1, index > 0),
                    mover(DOWN, 1, index < last),
                    Space::new().width(12),
                    toggle(on, move |on| {
                        let mut prefs = prefs.clone();
                        prefs.set_lyrics_provider_enabled(id, on);
                        crate::Message::Settings(Message::Change(prefs))
                    }),
                ]
                .spacing(2)
                .align_y(Alignment::Center);
                Some(plain(
                    format!("{}. {}", index + 1, provider.name()),
                    control.into(),
                ))
            })
            .collect();
        sections(vec![(
            "Sources",
            "Lyrics are searched in this order; turned-off sources are skipped.",
            group(rows),
        )])
    }
}

/// Swift `PlayerSettingsView`'s transitions: AutoMix, Smart Crossfade and its length.
fn playback<'a>(
    settings: &'a TransitionSettings,
    fade: Element<'a, crate::Message>,
) -> Element<'a, crate::Message> {
    let set = move |change: fn(&mut TransitionSettings, bool)| {
        let settings = settings.clone();
        move |on| {
            let mut settings = settings.clone();
            change(&mut settings, on);
            crate::Message::Transitions(settings)
        }
    };
    let mut rows = vec![
        setting(
            "AutoMix",
            caption(
                "Blends songs like a DJ: matches their tempo, keeps the beats together and \
                 swaps the bass on the bar. When the next song clashes too much, this one plays to \
                 its end, at most twice in a row.",
            ),
            Some(toggle(
                settings.auto_mix_enabled,
                set(TransitionSettings::set_auto_mix),
            )),
        ),
        setting(
            "Smart Crossfade",
            caption("Fades into the next song where the current one winds down."),
            Some(toggle(
                settings.crossfade_enabled,
                set(TransitionSettings::set_crossfade),
            )),
        ),
    ];
    if settings.auto_mix_enabled {
        // Swift lists it right under AutoMix.
        rows.insert(1, transition_effects(settings));
    }
    if settings.crossfade_enabled {
        rows.push(fade_length(settings));
    }
    rows.push(fade);
    group(rows)
}

/// The slider for how much AutoMix's effects colour a transition.
fn transition_effects<'a>(settings: &TransitionSettings) -> Element<'a, crate::Message> {
    let effects = settings.transition_effects;
    let change = {
        let settings = settings.clone();
        move |value| {
            crate::Message::Transitions(TransitionSettings {
                transition_effects: value,
                ..settings.clone()
            })
        }
    };
    row![
        text(format!(
            "Transition Effects {} %",
            (effects * 100.0).round() as i64
        ))
        .size(14)
        .width(Length::Fixed(190.0)),
        crate::design::focus::slides(
            1,
            None,
            slider(0.0..=1.0, effects, change)
                .step(0.05)
                .style(crate::seek_style)
        ),
    ]
    .spacing(16)
    .padding([14, 18])
    .align_y(Alignment::Center)
    .into()
}

/// The slider for how many seconds a Smart Crossfade lasts.
fn fade_length<'a>(settings: &TransitionSettings) -> Element<'a, crate::Message> {
    let seconds = settings.crossfade_seconds;
    let length = {
        let settings = settings.clone();
        move |seconds| {
            crate::Message::Transitions(TransitionSettings {
                crossfade_seconds: seconds,
                ..settings.clone()
            })
        }
    };
    row![
        text(format!("Fade {} s", seconds.round() as i64))
            .size(14)
            .width(Length::Fixed(72.0)),
        crate::design::focus::slides(
            1,
            None,
            slider(1.0..=12.0, seconds, length)
                .step(1.0)
                .style(crate::seek_style)
        ),
    ]
    .spacing(16)
    .padding([14, 18])
    .align_y(Alignment::Center)
    .into()
}

const UP: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M6 15l6-6 6 6" fill="none" stroke="#fff" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;
const DOWN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M6 9l6 6 6-6" fill="none" stroke="#fff" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_run_in_the_order_they_were_asked_for() {
        // Its own queue: the app's may hold another test's saves of the real files.
        static SAVES: SaveQueue = SaveQueue::new();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let done = Arc::new(Mutex::new(Vec::new()));
        let saves: Vec<_> = (0..8)
            .map(|n| {
                let done = done.clone();
                SAVES.add(move || {
                    // The older a save, the slower.
                    std::thread::sleep(std::time::Duration::from_millis(16 - 2 * n));
                    done.lock().unwrap().push(n);
                    n
                })
            })
            .collect();
        // Started newest first, each still gets its own answer.
        let saves: Vec<_> = saves.into_iter().rev().map(|s| runtime.spawn(s)).collect();
        for (n, save) in (0..8).rev().zip(saves) {
            assert_eq!(runtime.block_on(save).unwrap(), Some(n));
        }
        assert_eq!(*done.lock().unwrap(), Vec::from_iter(0..8));

        // One whose task was dropped still runs, before the next one.
        for n in [8, 9] {
            let done = done.clone();
            let save = SAVES.add(move || done.lock().unwrap().push(n));
            if n == 9 {
                assert_eq!(runtime.block_on(save), Some(()));
            }
        }
        assert_eq!(*done.lock().unwrap(), Vec::from_iter(0..10));
    }
}
