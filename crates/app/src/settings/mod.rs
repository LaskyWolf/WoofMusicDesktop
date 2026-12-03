//! The Settings page, one tab per Swift settings screen: Appearance, Player,
//! Content, Lyrics (`LyricsSettingsView`, `LyricsProviderOrderView`), Sync
//! (`crate::sync`), Integrations (`IntegrationsSettingsView`: Discord,
//! Last.fm, ListenBrainz, Odesli) and Diagnostics (`DiagnosticsView`); plus
//! "Copy song link".

pub(crate) mod integrations;
pub(crate) mod login;
pub(crate) mod problems;
pub(crate) mod sync;
mod updater;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use iced::font::Weight;
use iced::widget::{
    Space, button, column, container, pick_list, row, slider, text, text_input, toggler,
};
use iced::{Alignment, Background, Border, Color, Element, Length, Task};
use trop::audio::crossfade::TransitionSettings;
use trop::audio::lyrics::lyrics_manager::LyricsProviderRegistry;
use trop::discord::discord_activity_builder::DiscordActivityBuilder;
use trop::discord::discord_defaults::{DiscordDefaults, DiscordSettings};
use trop::discord::discord_presence::ActivityType;
use trop::last_fm::last_fm_defaults::LastFMSettings;
use trop::networking::models::yt_item::SongItem;
use trop::playback::youtube_history_report::YouTubeHistoryReport;
use trop::settings::settings_store::{
    AUDIO_QUALITIES, COUNTRIES, DEFAULT_TABS, LibraryLayout, LyricsAlignment,
    PlayerBackgroundStyle, PlayerStyle, QuickPicksSize, SettingsStore, ThemeMode,
};

use crate::integrations::{Action, Status};
use crate::services::Services;
use crate::transitions::Transitions;
use crate::{Route, Session, theme, ui};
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
    Task::perform(integrations::request(action), move |result| {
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
                match folder.map(|folder| integrations::open_in_browser(&folder.to_string_lossy()))
                {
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

    fn update_last_fm_connect(&mut self, message: Message) -> Task<crate::Message> {
        match message {
            Message::LastFmConnect => {
                if self.last_fm_waiting {
                    return Task::none();
                }
                self.last_fm_waiting = true;
                self.last_fm_error = None;
                ask(Action::LastFmSignIn, Message::LastFmDone)
            }
            Message::LastFmDone(result) => {
                self.last_fm_waiting = false;
                match result {
                    Ok(status) => self.status = Some(status),
                    Err(error) => self.last_fm_error = Some(error),
                }
                Task::none()
            }
            Message::LastFmDisconnect => ask(Action::LastFmSignOut, Message::Loaded),
            Message::TokenInput(token) => {
                self.token = token;
                Task::none()
            }
            Message::ListenBrainzConnect => {
                let token = self.token.trim().to_owned();
                if token.is_empty() || self.listen_brainz_connecting {
                    return Task::none();
                }
                self.listen_brainz_connecting = true;
                self.listen_brainz_error = None;
                ask(
                    Action::ListenBrainzConnect(token),
                    Message::ListenBrainzDone,
                )
            }
            Message::ListenBrainzDone(result) => {
                self.listen_brainz_connecting = false;
                match result {
                    Ok(status) => {
                        self.status = Some(status);
                        self.token.clear();
                    }
                    Err(error) => self.listen_brainz_error = Some(error),
                }
                Task::none()
            }
            Message::ListenBrainzDisconnect => ask(Action::ListenBrainzDisconnect, Message::Loaded),
            Message::OdesliKeyInput(key) => {
                self.odesli_key = key;
                Task::none()
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }

    fn update_updates(&mut self, message: Message) -> Task<crate::Message> {
        match message {
            Message::CheckUpdate => {
                self.update = Update::Checking;
                check_update(false)
            }
            Message::UpdateChecked(result, at_start) => {
                let (update, notice) = match result {
                    Ok(Some(release)) => (
                        Update::Available(release.clone()),
                        Some(format!(
                            "WoofMusic {} is out: account page → Diagnostics",
                            release.version
                        )),
                    ),
                    Ok(None) => (Update::UpToDate, None),
                    Err(error) => {
                        log::warn!("Update check failed: {error}");
                        (
                            Update::Failed(format!("Couldn't check for updates: {error}")),
                            None,
                        )
                    }
                };
                // The check at start stays quiet unless there is something new.
                if at_start && notice.is_none() {
                    return Task::none();
                }
                self.update = update;
                notice.map_or(Task::none(), |n| Task::done(crate::Message::Notify(n)))
            }
            Message::InstallUpdate => {
                let Update::Available(release) = std::mem::take(&mut self.update) else {
                    return Task::none();
                };
                self.update = Update::Installing(release.clone());
                Task::perform(updater::install_update(release), |result| {
                    crate::Message::Settings(Message::UpdateInstalled(result))
                })
            }
            Message::UpdateInstalled(result) => {
                let Update::Installing(release) = std::mem::take(&mut self.update) else {
                    return Task::none();
                };
                match result {
                    Ok(Installed::Restart) => self.update = Update::Restart(release),
                    // The installer replaces the files once the app is closed.
                    Ok(Installed::Quit) => return iced::exit(),
                    Err(error) => {
                        log::warn!("Update failed: {error}");
                        self.update = Update::Failed(error);
                    }
                }
                Task::none()
            }
            Message::UpdateCheck(on) => match updater::set_check_enabled(on) {
                Ok(()) => {
                    self.update_check = on;
                    Task::none()
                }
                Err(error) => Task::done(crate::Message::Notify(format!(
                    "Couldn't save the setting: {error}"
                ))),
            },
            Message::OpenReleases => match integrations::open_in_browser(updater::RELEASES_PAGE) {
                Err(error) => Task::done(crate::Message::Notify(format!(
                    "Couldn't open the browser: {error}"
                ))),
                Ok(()) => Task::none(),
            },
            _ => unreachable!("`update` sends only these here"),
        }
    }

    fn update_odesli_connect(&mut self, message: Message) -> Task<crate::Message> {
        match message {
            Message::OdesliConnect => {
                let key = self.odesli_key.trim().to_owned();
                if key.is_empty() || self.odesli_connecting {
                    return Task::none();
                }
                self.odesli_connecting = true;
                self.odesli_error = None;
                ask(Action::OdesliConnect(key), Message::OdesliDone)
            }
            Message::OdesliDone(result) => {
                self.odesli_connecting = false;
                match result {
                    Ok(status) => {
                        self.status = Some(status);
                        self.odesli_key.clear();
                    }
                    Err(error) => self.odesli_error = Some(error),
                }
                Task::none()
            }
            Message::OdesliDisconnect => ask(Action::OdesliDisconnect, Message::Loaded),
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

    fn appearance(&self) -> Element<'_, crate::Message> {
        sections(vec![
            (
                "Theme",
                "Choose how the app follows your device appearance.",
                self.theme_group(),
            ),
            (
                "Accent Color",
                if cfg!(target_os = "linux") {
                    "Applies to buttons, highlights and the app icon."
                } else {
                    "Applies to buttons and highlights."
                },
                group(vec![self.accents()]),
            ),
            (
                "Player",
                "Immersive spreads the cover behind the controls. Card shows it as a square on one colour from the cover.",
                self.player_style_group(),
            ),
            ("Library", "", self.library_group()),
            ("Lyrics", "", self.lyrics_group()),
            ("General", "", self.start_page_group()),
        ])
    }

    /// The light, dark or system theme switch.
    fn theme_group(&self) -> Element<'_, crate::Message> {
        let prefs = &self.prefs;
        group(vec![plain(
            "Theme Mode",
            segmented(ThemeMode::ALL.map(|mode| {
                (
                    mode.display_name(),
                    prefs.theme_mode == mode,
                    self.set(|p| p.theme_mode = mode),
                )
            })),
        )])
    }

    /// One round swatch per accent colour, the chosen one ticked.
    fn accents(&self) -> Element<'_, crate::Message> {
        let swatches = theme::ACCENTS.iter().map(|&(name, color)| {
            // An unknown saved name shows the default as chosen, as it is applied.
            let chosen = theme::accent() == color;
            let mark: Element<'_, crate::Message> = if chosen {
                ui::icon(CHECK, 16.0).into()
            } else {
                Space::new().into()
            };
            button(container(mark).center(34))
                .padding(0)
                .on_press(self.set(|p| p.accent_name = name.to_owned()))
                .style(move |_, status| button::Style {
                    background: Some(Background::Color(color)),
                    border: Border::default()
                        .rounded(crate::theme::PILL)
                        .width(2)
                        .color(if status == button::Status::Hovered {
                            theme::text()
                        } else {
                            Color::TRANSPARENT
                        }),
                    ..button::Style::default()
                })
                .into()
        });
        container(
            iced::widget::Row::with_children(swatches)
                .spacing(14)
                .wrap()
                .vertical_spacing(14),
        )
        .padding([16, 18])
        .into()
    }

    /// The player style and player background switches.
    fn player_style_group(&self) -> Element<'_, crate::Message> {
        let prefs = &self.prefs;
        group(vec![
            plain(
                "Player Style",
                segmented(PlayerStyle::ALL.map(|style| {
                    (
                        style.display_name(),
                        prefs.player_style == style,
                        self.set(|p| p.player_style = style),
                    )
                })),
            ),
            plain(
                "Player Background",
                segmented(PlayerBackgroundStyle::ALL.map(|style| {
                    (
                        style.display_name(),
                        prefs.player_background_style == style,
                        self.set(|p| p.player_background_style = style),
                    )
                })),
            ),
        ])
    }

    /// The library layout switch.
    fn library_group(&self) -> Element<'_, crate::Message> {
        let prefs = &self.prefs;
        group(vec![plain(
            "Library Layout",
            segmented(LibraryLayout::ALL.map(|layout| {
                (
                    layout.display_name(),
                    prefs.library_layout == layout,
                    self.set(|p| p.library_layout = layout),
                )
            })),
        )])
    }

    /// The lyrics alignment switch.
    fn lyrics_group(&self) -> Element<'_, crate::Message> {
        let prefs = &self.prefs;
        group(vec![plain(
            "Lyrics Alignment",
            segmented(LyricsAlignment::ALL.map(|alignment| {
                (
                    alignment.display_name(),
                    prefs.lyrics_alignment == alignment,
                    self.set(|p| p.lyrics_alignment = alignment),
                )
            })),
        )])
    }

    /// The page the app opens on.
    fn start_page_group(&self) -> Element<'_, crate::Message> {
        let prefs = &self.prefs;
        group(vec![setting(
            "Start Page",
            caption("The page WoofMusic opens on."),
            Some(segmented(DEFAULT_TABS.iter().enumerate().map(
                |(index, label)| {
                    (
                        *label,
                        prefs.default_tab == index,
                        self.set(|p| p.default_tab = index),
                    )
                },
            ))),
        )])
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
                "Persist Queue restores your queue, shuffle, and repeat state when the app relaunches.",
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
            list.push((
                "Transitions",
                "AutoMix and Smart Crossfade start from the next song.",
                playback(transitions),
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
                "Region",
                "The country YouTube Music answers for: charts, Explore and Home.",
                group(vec![plain("Country", region.into())]),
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
        let providers = LyricsProviderRegistry::all();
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

    fn integrations<'a>(&'a self, song: Option<&SongItem>) -> Element<'a, crate::Message> {
        let Some(status) = &self.status else {
            return ui::status(
                self.error.as_deref(),
                crate::Message::Settings(Message::Load),
            );
        };
        let mut page = column![
            caption("Share what you play with other services."),
            Space::new().height(14),
            group(vec![
                self.discord(status),
                self.last_fm(status),
                self.listen_brainz(status),
                self.odesli_key(status),
            ]),
            Space::new().height(32),
            self.discord_options(status, song),
        ];
        if status.last_fm_user.is_some() {
            page = page
                .push(Space::new().height(32))
                .push(self.last_fm_options(status));
        }
        if let Some(error) = &self.error {
            page = page.push(Space::new().height(10)).push(error_text(error));
        }
        page.into()
    }

    /// Swift `DiagnosticsView` without the iPhone parts (signing, widgets):
    /// the build, the system, the account and the settings file, and a
    /// button that copies them for a bug report.
    fn diagnostics<'a>(&'a self, app: &crate::App) -> Element<'a, crate::Message> {
        let mut report = diagnostics(&self.prefs, &app.services, &app.session);
        report.push(("AutoMix", transitions(app)));
        if let Some(check) = &self.account_check
            && let Some((_, rows)) = report.iter_mut().find(|(title, _)| *title == "Account")
        {
            let check = check.clone().unwrap_or_else(|| "Checking…".to_owned());
            rows.push(("Account Check", check));
        }
        let (mut text_report, list) = report_groups(report);
        text_report.push("## Recent Problems".to_owned());
        text_report.extend(self.problems.iter().cloned());
        let checking = matches!(self.account_check, Some(None));
        let check = quiet_button(
            "Check Account",
            (!checking).then_some(Message::CheckAccount),
        );
        let copy = ui::accent_button(
            if self.report_copied {
                "Copied"
            } else {
                "Copy Report"
            },
            None,
            Some(crate::Message::Settings(Message::CopyReport(
                text_report.join("\n"),
            ))),
        );
        let problems = self.problems_list();
        let actions = row![
            quiet_button("Clear", Some(Message::ClearProblems)),
            quiet_button("Show Log File", Some(Message::ShowLog)),
        ]
        .spacing(8);
        column![
            ui::section_title("Updates"),
            Space::new().height(12),
            self.updates(),
            Space::new().height(32),
            caption("Paste the report into a bug report so the problem can be found."),
            Space::new().height(12),
            row![copy, check].spacing(8).align_y(Alignment::Center),
            Space::new().height(28),
            list,
            Space::new().height(32),
            ui::section_title("Recent Problems"),
            Space::new().height(12),
            problems,
            Space::new().height(12),
            actions,
        ]
        .into()
    }

    /// The lines logged as problems since the app started, newest last.
    fn problems_list<'a>(&'a self) -> Element<'a, crate::Message> {
        if self.problems.is_empty() {
            group(vec![plain("No problems logged", Space::new().into())])
        } else {
            group(
                self.problems
                    .iter()
                    .map(|line| {
                        container(
                            text(line.as_str())
                                .size(12)
                                .font(iced::Font::MONOSPACE)
                                .color(theme::secondary()),
                        )
                        .padding([10, 18])
                        .width(Length::Fill)
                        .into()
                    })
                    .collect(),
            )
        }
    }

    /// The version, the "Check for Updates" switch, and what the last check found.
    fn updates(&self) -> Element<'_, crate::Message> {
        let check_now = |label| Some(quiet_button(label, Some(Message::CheckUpdate)));
        let releases = || {
            Some(quiet_button(
                "Open Releases Page",
                Some(Message::OpenReleases),
            ))
        };
        let (detail, control) = match &self.update {
            Update::Idle => (caption(""), check_now("Check Now")),
            Update::Checking => (caption("Checking…"), Some(quiet_button("Check Now", None))),
            Update::UpToDate => (
                caption("This is the latest version."),
                check_now("Check Now"),
            ),
            Update::Available(release) => match (&self.install, &release.package) {
                (updater::Install::Manual(reason), _) => (
                    caption(format!("Version {} is out. {reason}", release.version)),
                    releases(),
                ),
                (_, None) => (
                    caption(format!(
                        "Version {} is out, without a package for this system.",
                        release.version
                    )),
                    releases(),
                ),
                (_, Some(_)) => (
                    caption(format!("Version {} is out.", release.version)),
                    Some(ui::accent_button(
                        "Update",
                        None,
                        Some(crate::Message::Settings(Message::InstallUpdate)),
                    )),
                ),
            },
            Update::Installing(release) => (
                caption(format!("Downloading version {}…", release.version)),
                None,
            ),
            Update::Restart(release) => (
                caption(format!(
                    "Version {} is installed. Quit and reopen WoofMusic to use it.",
                    release.version
                )),
                None,
            ),
            Update::Failed(error) => (error_text(error), check_now("Check Again")),
        };
        group(vec![
            setting(
                concat!("WoofMusic ", env!("CARGO_PKG_VERSION")),
                detail,
                control,
            ),
            divider(),
            setting(
                "Check for Updates at Start",
                caption(
                    "Only where this copy can install them: the AppImage, or the Windows installer.",
                ),
                Some(toggle(self.update_check, |on| {
                    crate::Message::Settings(Message::UpdateCheck(on))
                })),
            ),
        ])
    }

    /// Swift `LastFMSettingsView`'s Options and Scrobble Configuration.
    fn last_fm_options<'a>(&self, status: &Status) -> Element<'a, crate::Message> {
        let options = status.last_fm_options.clone();
        let flag = |on: bool, change: fn(&mut LastFMSettings, bool)| {
            let options = options.clone();
            toggle(on, move |on| {
                let mut options = options.clone();
                change(&mut options, on);
                crate::Message::Settings(Message::LastFmOptions(Box::new(options)))
            })
        };
        let number =
            |label: String, range, value: f64, step, change: fn(&mut LastFMSettings, f64)| {
                let options = options.clone();
                slider_row(label, range, value, step, move |value| {
                    let mut options = options.clone();
                    change(&mut options, value);
                    crate::Message::Settings(Message::LastFmOptions(Box::new(options)))
                })
            };
        let percent = (options.scrobble_delay_percent * 100.0).round();
        let rows = vec![
            plain(
                "Now Playing",
                flag(options.use_now_playing, |o, on| o.use_now_playing = on),
            ),
            plain(
                "Sync Likes",
                flag(options.use_send_likes, |o, on| o.use_send_likes = on),
            ),
            number(
                format!("Scrobble at {percent} %"),
                30.0..=95.0,
                f64::from(percent),
                1.0,
                |o, v| o.scrobble_delay_percent = (v / 100.0) as f32,
            ),
            number(
                format!("Delay limit {} s", options.scrobble_delay_seconds),
                30.0..=360.0,
                options.scrobble_delay_seconds as f64,
                10.0,
                |o, v| o.scrobble_delay_seconds = v as i64,
            ),
            number(
                format!("Minimum length {} s", options.scrobble_min_duration),
                10.0..=60.0,
                options.scrobble_min_duration as f64,
                1.0,
                |o, v| o.scrobble_min_duration = v as i64,
            ),
        ];
        sections(vec![(
            "Last.fm Options",
            "A song is scrobbled at the percent or the delay limit, whichever comes first.",
            group(rows),
        )])
    }

    /// Swift `DiscordSettingsView`'s Options, Presence, Buttons and Preview.
    /// Every keystroke saves; the Discord worker re-sends the activity.
    fn discord_options<'a>(
        &self,
        status: &Status,
        song: Option<&SongItem>,
    ) -> Element<'a, crate::Message> {
        let options = status.discord_options.clone();
        let advanced = plain(
            "Advanced Mode",
            discord_flag(&options, options.advanced_mode, |o, on| {
                o.advanced_mode = on
            }),
        );
        if !options.advanced_mode {
            return sections(vec![
                (
                    "Discord Options",
                    "Advanced Mode lets you change the activity, its text and its buttons.",
                    group(vec![advanced]),
                ),
                ("Preview", "", discord_preview(&options, song)),
            ]);
        }
        let mut rows = vec![advanced];
        rows.extend(discord_presence_rows(&options));
        sections(vec![
            (
                "Discord Options",
                "Templates can use {song.name}, {artist.name}, {album.name} and {song.id}.",
                group(rows),
            ),
            ("Buttons", "", group(discord_buttons(&options))),
            ("Preview", "", discord_preview(&options, song)),
        ])
    }

    fn discord<'a>(&self, status: &Status) -> Element<'a, crate::Message> {
        let detail = match (status.discord, status.discord_connected) {
            (true, true) => "Showing the song you're playing on your Discord profile.",
            _ => "Show the song you're playing on your Discord profile while the Discord app runs.",
        };
        setting(
            "Discord",
            caption(detail),
            Some(switch(status.discord, Action::SetDiscord)),
        )
    }

    fn last_fm<'a>(&'a self, status: &'a Status) -> Element<'a, crate::Message> {
        if !status.last_fm_available {
            return setting(
                "Last.fm",
                caption("Last.fm isn't available in this build."),
                Some(quiet_button("Connect", None)),
            );
        }
        let Some(user) = &status.last_fm_user else {
            let mut detail = column![caption(if self.last_fm_waiting {
                "Approve WoofMusic on the Last.fm page in your browser."
            } else {
                "Scrobble the songs you play to your Last.fm profile."
            })]
            .spacing(4);
            if let Some(error) = &self.last_fm_error {
                detail = detail.push(error_text(error));
            }
            return setting(
                "Last.fm",
                detail.into(),
                Some(ui::accent_button(
                    if self.last_fm_waiting {
                        "Waiting…"
                    } else {
                        "Connect"
                    },
                    None,
                    (!self.last_fm_waiting)
                        .then_some(crate::Message::Settings(Message::LastFmConnect)),
                )),
            );
        };
        let name = if user.is_empty() { "Connected" } else { user };
        column![
            setting(
                "Last.fm",
                caption(format!("Connected as {name}")),
                Some(quiet_button("Disconnect", Some(Message::LastFmDisconnect))),
            ),
            divider(),
            setting(
                "Scrobble to Last.fm",
                caption("A song counts once half of it, or 3 minutes, has played."),
                Some(switch(status.scrobbling, Action::SetScrobbling)),
            ),
        ]
        .into()
    }

    fn listen_brainz<'a>(&'a self, status: &'a Status) -> Element<'a, crate::Message> {
        if let Some(user) = &status.listen_brainz_user {
            return setting(
                "ListenBrainz",
                caption(format!(
                    "Connected as {user}. Songs count once half of them, or 4 minutes, has played."
                )),
                Some(quiet_button(
                    "Disconnect",
                    Some(Message::ListenBrainzDisconnect),
                )),
            );
        }
        let connecting = self.listen_brainz_connecting;
        let can_connect = !connecting && !self.token.trim().is_empty();
        let mut field = text_input("User token", &self.token)
            .secure(true)
            .size(14)
            .padding([8, 14])
            .style(ui::field_style);
        if !connecting {
            field = field
                .on_input(|token| crate::Message::Settings(Message::TokenInput(token)))
                .on_submit(crate::Message::Settings(Message::ListenBrainzConnect));
        }
        let mut detail = column![
            caption("Copy your user token from listenbrainz.org/settings."),
            row![
                field,
                ui::accent_button(
                    if connecting {
                        "Connecting…"
                    } else {
                        "Connect"
                    },
                    None,
                    can_connect.then_some(crate::Message::Settings(Message::ListenBrainzConnect)),
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(10);
        if let Some(error) = &self.listen_brainz_error {
            detail = detail.push(error_text(error));
        }
        setting("ListenBrainz", detail.into(), None)
    }

    /// Swift `OdesliSettingsView`: the key that opens Spotify and Apple Music links.
    fn odesli_key<'a>(&'a self, status: &'a Status) -> Element<'a, crate::Message> {
        if status.odesli_connected {
            return setting(
                "Odesli API key",
                caption("Connected. Each Spotify or Apple Music link you open is sent to Odesli."),
                Some(quiet_button("Disconnect", Some(Message::OdesliDisconnect))),
            );
        }
        let connecting = self.odesli_connecting;
        let can_connect = !connecting && !self.odesli_key.trim().is_empty();
        let mut field = text_input("API key", &self.odesli_key)
            .secure(true)
            .size(14)
            .padding([8, 14])
            .style(ui::field_style);
        if !connecting {
            field = field
                .on_input(|key| crate::Message::Settings(Message::OdesliKeyInput(key)))
                .on_submit(crate::Message::Settings(Message::OdesliConnect));
        }
        let mut detail = column![
            caption(
                "Opens Spotify and Apple Music links pasted in Search on YouTube Music. Ask for a key at developers@song.link."
            ),
            row![
                field,
                ui::accent_button(
                    if connecting { "Connecting…" } else { "Connect" },
                    None,
                    can_connect.then_some(crate::Message::Settings(Message::OdesliConnect)),
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(10);
        if let Some(error) = &self.odesli_error {
            detail = detail.push(error_text(error));
        }
        setting("Odesli API key", detail.into(), None)
    }
}

/// A label and a slider on one row.
fn slider_row<'a>(
    label: String,
    range: std::ops::RangeInclusive<f64>,
    value: f64,
    step: f64,
    change: impl Fn(f64) -> crate::Message + 'a,
) -> Element<'a, crate::Message> {
    row![
        text(label).size(14).width(Length::Fixed(190.0)),
        slider(range, value, change)
            .step(step)
            .style(crate::seek_style),
    ]
    .spacing(16)
    .padding([14, 18])
    .align_y(Alignment::Center)
    .into()
}

/// The message that saves `options` with one change.
fn discord_change(
    options: &DiscordSettings,
    change: impl FnOnce(&mut DiscordSettings),
) -> crate::Message {
    let mut options = options.clone();
    change(&mut options);
    crate::Message::Settings(Message::DiscordOptions(Box::new(options)))
}

/// A switch that saves one Discord flag.
fn discord_flag<'a>(
    options: &DiscordSettings,
    on: bool,
    change: fn(&mut DiscordSettings, bool),
) -> Element<'a, crate::Message> {
    let options = options.clone();
    toggle(on, move |on| discord_change(&options, |o| change(o, on)))
}

/// A text field that saves one Discord text on every keystroke.
fn discord_field<'a>(
    options: &DiscordSettings,
    hint: &'static str,
    value: &str,
    change: fn(&mut DiscordSettings, String),
) -> Element<'a, crate::Message> {
    let options = options.clone();
    text_input(hint, value)
        .on_input(move |value| discord_change(&options, |o| change(o, value)))
        .size(14)
        .padding([8, 12])
        .width(Length::Fixed(300.0))
        .style(ui::field_style)
        .into()
}

/// The activity type, its name and the two text templates.
fn discord_presence_rows<'a>(options: &DiscordSettings) -> Vec<Element<'a, crate::Message>> {
    let kinds = [
        ("Playing", "0"),
        ("Listening", "2"),
        ("Watching", "3"),
        ("Competing", "5"),
    ];
    vec![
        plain(
            "Activity Type",
            segmented(kinds.map(|(label, value)| {
                (
                    label,
                    options.activity_type == value,
                    discord_change(options, |o| o.activity_type = value.into()),
                )
            })),
        ),
        plain(
            "Activity Name",
            discord_field(options, "Artist name", &options.activity_name, |o, v| {
                o.activity_name = v
            }),
        ),
        plain(
            "State Template",
            discord_field(options, "{artist.name}", &options.state_template, |o, v| {
                o.state_template = v
            }),
        ),
        plain(
            "Details Template",
            discord_field(options, "{song.name}", &options.details_template, |o, v| {
                o.details_template = v
            }),
        ),
    ]
}

/// The two profile buttons, each with its label and URL while it is on.
fn discord_buttons<'a>(options: &DiscordSettings) -> Vec<Element<'a, crate::Message>> {
    let mut buttons = vec![plain(
        "Button 1",
        discord_flag(options, options.button1_enabled, |o, on| {
            o.button1_enabled = on
        }),
    )];
    if options.button1_enabled {
        buttons.push(plain(
            "Label",
            discord_field(options, "Label", &options.button1_label, |o, v| {
                o.button1_label = v
            }),
        ));
        buttons.push(plain(
            "URL",
            discord_field(options, "URL", &options.button1_url, |o, v| {
                o.button1_url = v
            }),
        ));
    }
    buttons.push(plain(
        "Button 2",
        discord_flag(options, options.button2_enabled, |o, on| {
            o.button2_enabled = on
        }),
    ));
    if options.button2_enabled {
        buttons.push(plain(
            "Label",
            discord_field(options, "Label", &options.button2_label, |o, v| {
                o.button2_label = v
            }),
        ));
        buttons.push(plain(
            "URL",
            discord_field(options, "URL", &options.button2_url, |o, v| {
                o.button2_url = v
            }),
        ));
    }
    buttons
}

/// Swift `RichPresencePreview`: what Discord would show for the song playing,
/// or for a sample one.
fn discord_preview<'a>(
    options: &DiscordSettings,
    song: Option<&SongItem>,
) -> Element<'a, crate::Message> {
    let sample = SongItem {
        video_id: "xxxx".to_owned(),
        title: "Song Title".to_owned(),
        album: Some("Album".to_owned()),
        ..SongItem::default()
    };
    let (song, artist) = match song {
        Some(song) => (song, ui::artists(&song.artists)),
        None => (&sample, "Artist Name".to_owned()),
    };
    let artist = match artist.as_str() {
        "" => DiscordDefaults::UNKNOWN_ARTIST,
        name => name,
    };
    let album = song.album.as_deref();
    let shown = DiscordActivityBuilder::build(song, artist, album, None, 0, None, options);
    let verb = match shown.activity_type {
        ActivityType::Playing => "Playing",
        ActivityType::Watching => "Watching",
        ActivityType::Competing => "Competing in",
        _ => "Listening to",
    };
    let mut card = column![
        text(format!("{verb} {}", shown.name.unwrap_or_default()))
            .size(12)
            .color(theme::secondary()),
        text(shown.details.unwrap_or_default())
            .size(15)
            .font(theme::weight(Weight::Medium)),
        text(shown.state).size(13).color(theme::secondary()),
    ]
    .spacing(4);
    let labels: Vec<_> = (shown.button1_label.into_iter())
        .chain(shown.button2_label)
        .collect();
    if !labels.is_empty() {
        let buttons = labels.into_iter().map(|label| {
            container(text(label).size(13))
                .padding([6, 14])
                .style(|_| container::Style {
                    background: Some(Background::Color(theme::hover())),
                    border: Border::default().rounded(8),
                    ..container::Style::default()
                })
                .into()
        });
        card = card
            .push(Space::new().height(6))
            .push(row(buttons).spacing(8));
    }
    container(card)
        .padding(18)
        .width(Length::Fill)
        .style(|_| container::Style {
            background: Some(Background::Color(theme::placeholder())),
            border: Border::default().rounded(16),
            ..container::Style::default()
        })
        .into()
}

/// Swift `PlayerSettingsView`'s transitions: AutoMix, Smart Crossfade and its length.
fn playback(settings: &TransitionSettings) -> Element<'_, crate::Message> {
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
                 swaps the bass on the bar. Songs without a steady beat get a Smart Crossfade.",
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
        slider(0.0..=1.0, effects, change)
            .step(0.05)
            .style(crate::seek_style),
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
        slider(1.0..=12.0, seconds, length)
            .step(1.0)
            .style(crate::seek_style),
    ]
    .spacing(16)
    .padding([14, 18])
    .align_y(Alignment::Center)
    .into()
}

/// Rows on one rounded surface, a hairline between each.
/// A group's corners; a row's wash rounds the same.
pub(crate) const GROUP_RADIUS: f32 = 16.0;

pub(crate) fn group(rows: Vec<Element<'_, crate::Message>>) -> Element<'_, crate::Message> {
    let mut list = column![];
    for (i, row) in rows.into_iter().enumerate() {
        if i > 0 {
            list = list.push(divider());
        }
        list = list.push(row);
    }
    container(list)
        .style(|_| container::Style {
            background: Some(Background::Color(theme::placeholder())),
            border: Border::default().rounded(GROUP_RADIUS),
            ..container::Style::default()
        })
        .into()
}

fn divider<'a>() -> Element<'a, crate::Message> {
    container(Space::new().width(Length::Fill).height(1))
        .padding([0, 18])
        .style(|_| container::Style {
            background: Some(Background::Color(theme::hover())),
            ..container::Style::default()
        })
        .into()
}

/// A setting: its name and details on the left, its control on the right.
pub(crate) fn setting<'a>(
    title: impl text::IntoFragment<'a>,
    detail: Element<'a, crate::Message>,
    control: Option<Element<'a, crate::Message>>,
) -> Element<'a, crate::Message> {
    row![
        column![
            text(title).size(15).font(theme::weight(Weight::Medium)),
            detail,
        ]
        .spacing(4)
        .width(Length::Fill),
    ]
    .push(control)
    .spacing(24)
    .padding([16, 18])
    .align_y(Alignment::Center)
    .into()
}

pub(crate) fn caption<'a>(line: impl text::IntoFragment<'a>) -> Element<'a, crate::Message> {
    text(line).size(13).color(theme::secondary()).into()
}

pub(crate) fn error_text<'a>(error: impl text::IntoFragment<'a>) -> Element<'a, crate::Message> {
    text(error)
        .size(13)
        .color(theme::readable(theme::CLOSE))
        .into()
}

fn switch<'a>(on: bool, action: fn(bool) -> Action) -> Element<'a, crate::Message> {
    toggle(on, move |on| {
        crate::Message::Settings(Message::Set(action(on)))
    })
}

pub(crate) fn toggle<'a>(
    on: bool,
    message: impl Fn(bool) -> crate::Message + 'a,
) -> Element<'a, crate::Message> {
    toggler(on)
        .on_toggle(message)
        .size(22)
        .style(toggle_style)
        .into()
}

/// A switch with the white knob of iOS.
pub(crate) fn toggle_style(theme: &iced::Theme, status: toggler::Status) -> toggler::Style {
    let on = matches!(
        status,
        toggler::Status::Active { is_toggled: true }
            | toggler::Status::Hovered { is_toggled: true }
    );
    toggler::Style {
        background: Background::Color(if on {
            theme::accent()
        } else {
            theme::pressed()
        }),
        foreground: Background::Color(Color::WHITE),
        background_border_width: 0.0,
        foreground_border_width: 0.0,
        ..toggler::default(theme, status)
    }
}

fn quiet_button<'a>(label: &'a str, message: Option<Message>) -> Element<'a, crate::Message> {
    pill(label, message.map(crate::Message::Settings))
}

/// The light pill of `ui::pill_button`, dimmed while it does nothing.
pub(crate) fn pill<'a>(
    label: &'a str,
    message: Option<crate::Message>,
) -> Element<'a, crate::Message> {
    button(text(label).size(14).font(theme::weight(Weight::Medium)))
        .padding([8, 16])
        .on_press_maybe(message)
        .style(|_, status| button::Style {
            background: Some(Background::Color(match status {
                button::Status::Hovered => theme::pressed(),
                _ => theme::hover(),
            })),
            border: Border::default().rounded(crate::theme::PILL),
            text_color: match status {
                button::Status::Disabled => Color {
                    a: 0.4,
                    ..theme::text()
                },
                _ => theme::text(),
            },
            ..button::Style::default()
        })
        .into()
}

const CHECK: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M5 12.5l4.5 4.5L19 7.5" fill="none" stroke="#fff" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;

/// A setting with only a name and its control.
fn plain<'a>(
    title: impl text::IntoFragment<'a>,
    control: Element<'a, crate::Message>,
) -> Element<'a, crate::Message> {
    row![
        text(title)
            .size(15)
            .font(theme::weight(Weight::Medium))
            .width(Length::Fill),
        control,
    ]
    .spacing(24)
    .padding([14, 18])
    .align_y(Alignment::Center)
    .into()
}

/// Titled groups, each with an optional line under its title.
pub(crate) fn sections<'a>(
    list: Vec<(&'a str, &'a str, Element<'a, crate::Message>)>,
) -> Element<'a, crate::Message> {
    let mut page = column![];
    for (index, (title, detail, body)) in list.into_iter().enumerate() {
        if index > 0 {
            page = page.push(Space::new().height(32));
        }
        if !title.is_empty() {
            page = page.push(ui::section_title(title));
        }
        if !detail.is_empty() {
            page = page.push(Space::new().height(4)).push(caption(detail));
        }
        if !title.is_empty() || !detail.is_empty() {
            page = page.push(Space::new().height(12));
        }
        page = page.push(body);
    }
    page.into()
}

/// A pill like the Library filters: white when selected.
pub(crate) fn chip<'a>(
    label: impl text::IntoFragment<'a>,
    selected: bool,
    message: crate::Message,
) -> Element<'a, crate::Message> {
    button(text(label).size(14).font(theme::weight(Weight::Medium)))
        .padding([7, 16])
        .on_press(message)
        .style(move |_, status| button::Style {
            background: Some(Background::Color(match (selected, status) {
                (true, _) => theme::text(),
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

/// One choice of a few, as touching segments on one track.
fn segmented<'a>(
    options: impl IntoIterator<Item = (&'a str, bool, crate::Message)>,
) -> Element<'a, crate::Message> {
    let segments = row(options.into_iter().map(|(label, selected, message)| {
        button(text(label).size(13).font(theme::weight(Weight::Medium)))
            .padding([6, 12])
            .on_press(message)
            .style(move |_, status| button::Style {
                background: match (selected, status) {
                    (true, _) => Some(Background::Color(theme::text())),
                    (false, button::Status::Hovered) => Some(Background::Color(theme::hover())),
                    _ => None,
                },
                border: Border::default().rounded(crate::theme::PILL),
                text_color: if selected {
                    theme::background()
                } else {
                    theme::text()
                },
                ..button::Style::default()
            })
            .into()
    }))
    .spacing(2);
    container(segments)
        .padding(3)
        .style(|_| container::Style {
            background: Some(Background::Color(theme::hover())),
            border: Border::default().rounded(crate::theme::PILL),
            ..container::Style::default()
        })
        .into()
}

/// Moves a lyrics source up or down; dimmed at the end of the list.
fn arrow_button<'a>(
    glyph: &'static [u8],
    message: Option<crate::Message>,
) -> Element<'a, crate::Message> {
    crate::transport_button(glyph, 18.0, message).into()
}

pub(crate) fn pick_style(_: &iced::Theme, status: pick_list::Status) -> pick_list::Style {
    pick_list::Style {
        text_color: theme::text(),
        placeholder_color: theme::secondary(),
        handle_color: theme::secondary(),
        background: Background::Color(match status {
            pick_list::Status::Hovered | pick_list::Status::Opened { .. } => theme::pressed(),
            pick_list::Status::Active => theme::hover(),
        }),
        border: Border::default().rounded(crate::theme::PILL),
    }
}

pub(crate) fn menu_style(_: &iced::Theme) -> iced::overlay::menu::Style {
    iced::overlay::menu::Style {
        background: Background::Color(theme::menu()),
        border: Border::default().rounded(crate::theme::PILL),
        text_color: theme::text(),
        selected_text_color: theme::background(),
        selected_background: Background::Color(theme::text()),
        shadow: iced::Shadow::default(),
    }
}

/// The report as text lines, and as sections of label and value rows, one per title.
fn report_groups<'a>(
    report: Vec<(&'static str, Vec<(&'static str, String)>)>,
) -> (Vec<String>, Element<'a, crate::Message>) {
    let mut text_report = Vec::new();
    let mut list = Vec::new();
    for (title, rows) in report {
        text_report.push(format!("## {title}"));
        let mut cells = Vec::new();
        for (label, value) in rows {
            text_report.push(format!("{label}: {value}"));
            cells.push(diagnostic_row(label, value));
        }
        list.push((title, "", group(cells)));
    }
    (text_report, sections(list))
}

/// One label and its value.
fn diagnostic_row<'a>(label: &'static str, value: String) -> Element<'a, crate::Message> {
    row![
        text(label)
            .size(14)
            .font(theme::weight(Weight::Medium))
            .width(Length::Fixed(180.0)),
        text(value)
            .size(14)
            .color(theme::secondary())
            .width(Length::Fill),
    ]
    .spacing(16)
    .padding([12, 18])
    .into()
}

/// The last AutoMix transitions: what was planned and how each ended.
fn transitions(app: &crate::App) -> Vec<(&'static str, String)> {
    let history = app.transitions.as_ref().map(Transitions::history);
    match history.filter(|history| !history.is_empty()) {
        None => vec![("Transitions", "No transitions yet".to_owned())],
        Some(history) => history
            .into_iter()
            .map(|it| {
                let outcome = it.outcome.as_deref().unwrap_or("running");
                let at = crate::dock::played_at(it.at, false);
                ("Transition", format!("{at} · {}\n{outcome}", it.plan))
            })
            .collect(),
    }
}

/// The Diagnostics groups: title, then label and value rows.
fn diagnostics(
    prefs: &SettingsStore,
    services: &Services,
    session: &Session,
) -> Vec<(&'static str, Vec<(&'static str, String)>)> {
    vec![
        ("App", app_report()),
        ("Playback", playback_report(prefs, services)),
        ("Account", account_report(prefs, session)),
        ("Lyrics", lyrics_report(prefs, services)),
    ]
}

fn on_off(on: bool) -> String {
    if on { "On" } else { "Off" }.to_owned()
}

/// The version, system, language and settings file.
fn app_report() -> Vec<(&'static str, String)> {
    vec![
        ("Version", env!("CARGO_PKG_VERSION").to_owned()),
        (
            "System",
            format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        ),
        (
            "Language",
            std::env::var("LANG").unwrap_or_else(|_| "Unknown".to_owned()),
        ),
        (
            "Settings File",
            prefs_path().map_or("None (no data folder)".to_owned(), |path| {
                path.display().to_string()
            }),
        ),
    ]
}

/// Whether the player started, and the audio quality.
fn playback_report(prefs: &SettingsStore, services: &Services) -> Vec<(&'static str, String)> {
    vec![
        (
            "libmpv",
            if services.player.is_some() {
                "Running"
            } else {
                "Did not start"
            }
            .to_owned(),
        ),
        (
            "Audio Quality",
            AUDIO_QUALITIES
                .iter()
                .find(|(quality, _)| *quality == prefs.audio_quality)
                .map_or("Auto", |(_, label)| label)
                .to_owned(),
        ),
    ]
}

/// Who is signed in and how plays are recorded.
fn account_report(prefs: &SettingsStore, session: &Session) -> Vec<(&'static str, String)> {
    let (signed_in, name) = match session {
        Session::SignedIn(Some(Ok(info))) => ("Yes", info.name.clone()),
        Session::SignedIn(Some(Err(error))) => ("Yes", format!("Not loaded: {error}")),
        Session::SignedIn(None) => ("Yes", "Loading".to_owned()),
        Session::Guest | Session::SigningIn => ("No", "–".to_owned()),
    };
    vec![
        ("Signed In", signed_in.to_owned()),
        ("Name", name),
        ("Play History", on_off(prefs.track_play_history)),
        (
            "YouTube History",
            match YouTubeHistoryReport::last() {
                None => "No play sent yet".to_owned(),
                Some((at, result)) => {
                    let at = crate::dock::played_at(at, false);
                    match result {
                        Ok(()) => format!("{at} · Sent"),
                        Err(problem) => format!("{at} · Not sent: {problem}"),
                    }
                }
            },
        ),
    ]
}

/// The lyrics sources in use, karaoke and the offset.
fn lyrics_report(prefs: &SettingsStore, services: &Services) -> Vec<(&'static str, String)> {
    let lyrics = prefs.lyrics_settings();
    let providers = LyricsProviderRegistry::all();
    let sources: Vec<&str> = lyrics
        .provider_order
        .iter()
        .filter(|id| !lyrics.disabled_providers.contains(*id))
        .filter_map(|id| providers.iter().find(|p| p.id() == id).map(|p| p.name()))
        .collect();
    vec![
        (
            "Sources",
            if sources.is_empty() {
                "None".to_owned()
            } else {
                sources.join(", ")
            },
        ),
        ("Karaoke", on_off(services.karaoke_enabled())),
        ("Offset", prefs.offset_description()),
    ]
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
