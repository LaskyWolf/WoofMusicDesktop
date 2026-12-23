//! Settings and play sync with WoofMusic on iPhone through Woof Cloud: when
//! they run, the sync code, its card on the account page, and the Settings
//! Sync page (Swift `SyncSettingsView`).
//! `trop::sync::{settings_sync, play_sync, woof_cloud}` do the work.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::design::focus::button;
use iced::font::Weight;
use iced::widget::{Row, Space, column, row, svg, text, text_input};
use iced::{Alignment, Background, Border, Color, Element, Font, Length, Subscription, Task};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use trop::data::database_service::DatabaseService;
use trop::player::crossfade::TransitionSettings;
use trop::settings::settings_store::SettingsStore;
use trop::sync::play_sync;
use trop::sync::settings_sync::{Entries, SyncState, SyncedSettings};
use trop::sync::woof_cloud::{CodeStore, SERVER, SyncCode, SyncError, WoofCloud};

use crate::settings::{
    GROUP_RADIUS, Tab, caption, error_text, group, icons, pill, save_in_order, sections,
};
use crate::woof_look::hex;
use crate::{Message, Route, playlist_edit, pup, theme, ui};

/// The field for a code.
pub const ENTRY: &str = "sync-code";
/// Why a new code is asked about.
pub const OTHER_APP: &str = "One code works in every Woof app. In WoofPlay, it's in Settings > Sync. \
     A new code would be separate from that one.";
const EVERY: Duration = Duration::from_secs(15 * 60);
/// How long a changed setting waits for the next change before it syncs.
const SETTLE: Duration = Duration::from_secs(3);
/// How long plays wait after a sync for the next one.
const PLAYS_EVERY: Duration = Duration::from_secs(60);

/// How the person gets a code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    Make,
    /// Use the typed one.
    Use,
}

#[derive(Clone, Debug)]
pub enum Msg {
    /// A Settings page opened.
    Opened,
    LoadCode,
    CodeLoaded(Result<Option<SyncCode>, SyncError>),
    Copy,
    /// Saves the code to a text file the person picks.
    SaveFile,
    /// `None` when they picked no file.
    FileSaved(Option<bool>),
    Input(String),
    /// Make a Code or Use This Code. A new code is always asked about, and a
    /// typed one when there's a code to replace.
    Ask(Work),
    Confirm,
    Cancel,
    /// The code of another Woof app: goes to the field for it.
    UseOther,
    /// The new account's code, or the typed one once Woof Cloud knows it.
    Ready(Result<SyncCode, SyncError>),
    CodeSaved(SyncCode, Result<(), SyncError>),
    SyncNow,
    Timer,
    /// Nothing changed since the change with this number.
    Settled(u64),
    /// What a sync with this code returned.
    Synced(SyncCode, Result<Entries, SyncError>),
    /// A song's plays are saved.
    SongEnded,
    /// The wait since the last play sync is over.
    PlaysDue,
    /// Whether the play sync with this code changed this computer's plays.
    PlaysSynced(SyncCode, bool, Result<(), SyncError>),
}

impl Msg {
    /// The plays sync after this message.
    pub fn syncs_plays(&self) -> bool {
        matches!(
            self,
            Self::CodeLoaded(Ok(Some(_)))
                | Self::CodeSaved(_, Ok(()))
                | Self::SyncNow
                | Self::Timer
                | Self::SongEnded
                | Self::PlaysDue
        )
    }
}

/// The play syncs: one at a time.
#[derive(Default)]
struct Plays {
    started: Option<Instant>,
    running: bool,
    /// Another one was asked for while one runs.
    again: bool,
    /// Another one was asked for too early.
    waiting: bool,
    /// Why the last one failed.
    error: Option<SyncError>,
}

pub struct State {
    cloud: WoofCloud,
    /// `None` until the password store answers. No code is made or replaced
    /// while it can't be read.
    code: Option<Result<Option<SyncCode>, SyncError>>,
    saved: SyncState,
    /// What `settings_sync.json` holds.
    written: Option<SyncState>,
    /// The transition settings as saved, without the dev aids.
    pub transitions: TransitionSettings,
    /// The settings at the last capture.
    captured: Option<SyncedSettings>,
    /// Counts the changes that sync on their own.
    changes: u64,
    syncing: bool,
    /// Another sync was asked for while one runs.
    again: bool,
    /// Why the last sync failed.
    error: Option<SyncError>,
    plays: Plays,

    /// The request for a code runs: no second one starts.
    work: Option<Work>,
    /// The new code is being saved. `saved` belongs to the old one, so
    /// nothing is captured.
    replacing: bool,
    confirming: Option<Work>,
    failed: Option<(Work, SyncError)>,
    /// A new code the password store refused. Trying again saves this one
    /// instead of making another account.
    unsaved: Option<SyncCode>,
    typed: String,
    pub copied: bool,
    pub saved_file: bool,
    /// The last try to save the code to a file failed.
    file_failed: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            // Dev aid: WOOF_CLOUD=http://localhost:8787 syncs with that server.
            cloud: WoofCloud::new(std::env::var("WOOF_CLOUD").unwrap_or_else(|_| SERVER.into())),
            code: None,
            saved: SyncState::default(),
            written: None,
            transitions: TransitionSettings::default(),
            captured: None,
            changes: 0,
            syncing: false,
            again: false,
            error: None,
            plays: Plays::default(),
            work: None,
            replacing: false,
            confirming: None,
            failed: None,
            unsaved: None,
            typed: String::new(),
            copied: false,
            saved_file: false,
            file_failed: false,
        }
    }
}

fn now() -> i64 {
    Timestamp::now().as_millisecond()
}

fn send(msg: Msg) -> Message {
    Message::Sync(msg)
}

/// Runs `work` where it may block: the password store can wait for the
/// person to unlock it.
async fn with_store<T: Send + 'static>(
    work: impl FnOnce(CodeStore) -> Result<T, SyncError> + Send + 'static,
) -> Result<T, SyncError> {
    tokio::task::spawn_blocking(|| work(CodeStore::active()))
        .await
        .unwrap_or(Err(SyncError::SecretStore))
}

/// Saves the code where the person picks (Swift `SaveCodeSheet`).
async fn save(code: SyncCode) -> Option<bool> {
    let file = rfd::AsyncFileDialog::new()
        .set_title("Save Your Sync Code")
        .set_file_name("Woof Sync Code.txt")
        .save_file()
        .await?;
    let text = format!(
        "Woof sync code: {code}\n\nKeep it private. Anyone who has it can open your synced data.\n"
    );
    let saved = file.write(text.as_bytes()).await;
    if let Err(error) = &saved {
        log::warn!("Could not save the sync code: {error}");
    }
    Some(saved.is_ok())
}

/// Reads the saved code; the answer starts the first sync.
pub fn load_code() -> Task<Message> {
    // Dev aid: WOOF_SYNC_CODE=XXXX-XXXX-XXXX-XXXX is used instead of the
    // password store. Anything else means there's no code.
    if let Ok(code) = std::env::var("WOOF_SYNC_CODE") {
        return Task::done(send(Msg::CodeLoaded(Ok(SyncCode::parse(&code).ok()))));
    }
    Task::future(async { send(Msg::CodeLoaded(with_store(|store| store.load()).await)) })
}

impl State {
    /// The saved state, without the code: `load_code` reads that.
    pub fn load() -> Self {
        let saved = SyncState::default_path().map(|path| SyncState::load(&path));
        Self {
            written: saved.clone(),
            saved: saved.unwrap_or_default(),
            transitions: TransitionSettings::default_path()
                .map(|path| TransitionSettings::load(&path))
                .unwrap_or_default(),
            ..Self::default()
        }
    }

    fn code(&self) -> Option<&SyncCode> {
        self.code.as_ref()?.as_ref().ok()?.as_ref()
    }

    /// Woof Cloud's address and the code, while it works.
    pub fn live(&self) -> Option<(&str, &SyncCode)> {
        let code = self.code().filter(|_| !self.saved.stopped)?;
        Some((self.cloud.server(), code))
    }

    pub fn cloud(&self) -> WoofCloud {
        self.cloud.clone()
    }

    /// Woof Cloud doesn't know the code any more: nothing syncs with it.
    pub fn stop(&mut self) {
        self.saved.stopped = true;
        self.error = None;
        self.plays.error = None;
    }

    // For the welcome screen.

    pub fn shown_code(&self) -> Option<&SyncCode> {
        self.code()
    }

    /// The password store answered, and nothing runs yet.
    pub fn can_make(&self) -> bool {
        matches!(self.code, Some(Ok(_))) && self.work.is_none()
    }

    pub fn is_making(&self) -> bool {
        self.work == Some(Work::Make)
    }

    pub fn making_problem(&self) -> Option<SyncError> {
        match (&self.code, &self.failed) {
            (Some(Err(error)), _) | (_, Some((Work::Make, error))) => Some(*error),
            _ => None,
        }
    }

    /// Whether to make a new code.
    pub fn is_asking(&self) -> bool {
        self.confirming == Some(Work::Make)
    }

    pub fn is_kept(&self) -> bool {
        self.copied || self.saved_file
    }

    pub fn typed(&self) -> &str {
        &self.typed
    }

    pub fn typed_is_saved(&self) -> bool {
        SyncCode::parse(&self.typed).is_ok_and(|typed| self.code() == Some(&typed))
    }

    pub fn is_checking(&self) -> bool {
        self.work == Some(Work::Use)
    }

    pub fn entry_problem(&self) -> Option<SyncError> {
        match self.failed {
            Some((Work::Use, error)) => Some(error),
            _ => None,
        }
    }

    /// The settings that sync, with the app's other ones.
    pub fn settings(&self, prefs: &SettingsStore, skip_non_music: bool) -> SyncedSettings {
        SyncedSettings {
            prefs: prefs.clone(),
            transitions: self.transitions.clone(),
            skip_non_music,
        }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        if self.code().is_none() || self.saved.stopped {
            return Subscription::none();
        }
        iced::time::every(EVERY).map(|_| send(Msg::Timer))
    }

    /// After every message: records a changed setting at once, so its time
    /// is right even offline, and syncs it once the changes settle.
    pub fn watch(&mut self, prefs: &SettingsStore, skip_non_music: bool) -> Task<Message> {
        let same = self.captured.as_ref().is_some_and(|captured| {
            captured.prefs == *prefs
                && captured.transitions == self.transitions
                && captured.skip_non_music == skip_non_music
        });
        if same || self.replacing || self.code().is_none() {
            return Task::none();
        }
        let before = self.saved.entries.clone();
        self.capture(self.settings(prefs, skip_non_music));
        let save = self.save();
        if self.saved.entries == before || self.saved.stopped {
            return save;
        }
        self.changes += 1;
        let change = self.changes;
        let settled = Task::future(async move {
            tokio::time::sleep(SETTLE).await;
            send(Msg::Settled(change))
        });
        Task::batch([save, settled])
    }

    fn capture(&mut self, settings: SyncedSettings) -> Entries {
        let entries = self.saved.capture(&settings, now()).clone();
        self.captured = Some(settings);
        entries
    }

    /// Saves the state if it changed. Call it after the settings' own saves.
    pub fn save(&mut self) -> Task<Message> {
        if self.replacing || self.code().is_none() || self.written.as_ref() == Some(&self.saved) {
            return Task::none();
        }
        let Some(path) = SyncState::default_path() else {
            return Task::none();
        };
        let state = self.saved.clone();
        self.written = Some(state.clone());
        Task::future(save_in_order(move || {
            if let Err(error) = state.save(&path) {
                log::warn!("Could not save the sync state: {error}");
            }
        }))
        .discard()
    }

    /// `settings` are the app's own; what is newer on the account changes them.
    pub fn update(&mut self, msg: Msg, settings: &mut SyncedSettings) -> Task<Message> {
        match msg {
            msg @ (Msg::Opened
            | Msg::LoadCode
            | Msg::CodeLoaded(..)
            | Msg::Copy
            | Msg::SaveFile
            | Msg::FileSaved(..)
            | Msg::Input(..)) => self.update_opened(msg, settings),
            msg @ (Msg::Ask(..) | Msg::Confirm | Msg::Cancel | Msg::UseOther | Msg::Ready(..)) => {
                self.update_ask(msg, settings)
            }
            msg @ (Msg::CodeSaved(..)
            | Msg::SyncNow
            | Msg::SongEnded
            | Msg::PlaysDue
            | Msg::PlaysSynced(..)
            | Msg::Timer
            | Msg::Settled(..)) => self.update_code_saved(msg, settings),
            msg @ Msg::Synced(..) => self.update_synced(msg, settings),
        }
    }

    fn update_opened(&mut self, msg: Msg, settings: &mut SyncedSettings) -> Task<Message> {
        match msg {
            Msg::Opened => {
                self.copied = false;
                self.saved_file = false;
                self.file_failed = false;
                self.confirming = None;
                if self.work.is_none() {
                    self.failed = None;
                }
                Task::none()
            }
            Msg::LoadCode => {
                self.code = None;
                load_code()
            }
            Msg::CodeLoaded(code) => {
                self.code = Some(code);
                self.sync_unless_stopped(settings)
            }
            Msg::Copy => {
                let Some(code) = self.code().map(ToString::to_string) else {
                    return Task::none();
                };
                self.copied = true;
                iced::clipboard::write(code)
            }
            Msg::SaveFile => match self.code().cloned() {
                Some(code) => Task::future(async move { send(Msg::FileSaved(save(code).await)) }),
                None => Task::none(),
            },
            Msg::FileSaved(saved) => {
                if let Some(saved) = saved {
                    self.saved_file = saved;
                    self.file_failed = !saved;
                }
                Task::none()
            }
            Msg::Input(typed) => {
                self.typed = typed;
                self.confirming = None;
                Task::none()
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }

    fn update_ask(&mut self, msg: Msg, settings: &mut SyncedSettings) -> Task<Message> {
        match msg {
            Msg::Ask(work) => {
                if self.work.is_some() {
                    return Task::none();
                }
                self.failed = None;
                let typed = SyncCode::parse(&self.typed);
                match (work, typed) {
                    (Work::Use, Err(error)) => {
                        self.failed = Some((work, error));
                        Task::none()
                    }
                    (Work::Use, Ok(typed)) if self.code() == Some(&typed) => {
                        self.typed.clear();
                        self.sync(settings)
                    }
                    // Two apps with a code each don't sync together.
                    _ if work == Work::Make || self.code().is_some() => {
                        self.confirming = Some(work);
                        Task::none()
                    }
                    _ => self.begin(work),
                }
            }
            Msg::Confirm => match self.confirming.take() {
                Some(work) => self.begin(work),
                None => Task::none(),
            },
            Msg::Cancel => {
                self.confirming = None;
                Task::none()
            }
            Msg::UseOther => {
                self.confirming = None;
                iced::widget::operation::focus(ENTRY)
            }
            Msg::Ready(Ok(new)) => {
                if self.work == Some(Work::Make) {
                    self.unsaved = Some(new.clone());
                }
                self.replace_code(new)
            }
            Msg::Ready(Err(error)) => self.fail(error),
            _ => unreachable!("`update` sends only these here"),
        }
    }

    fn update_code_saved(&mut self, msg: Msg, settings: &mut SyncedSettings) -> Task<Message> {
        match msg {
            Msg::CodeSaved(new, Ok(())) => {
                if self.unsaved.as_ref() == Some(&new) {
                    self.unsaved = None;
                }
                *self = Self {
                    cloud: self.cloud.clone(),
                    code: Some(Ok(Some(new))),
                    transitions: self.transitions.clone(),
                    // A sync with the old code may still answer; `Synced` drops it.
                    changes: self.changes + 1,
                    unsaved: self.unsaved.take(),
                    ..Self::default()
                };
                self.sync(settings)
            }
            Msg::CodeSaved(_, Err(error)) => {
                self.replacing = false;
                // The old code stays, but its state may be gone from the disk.
                self.written = None;
                let failed = self.fail(error);
                Task::batch([failed, self.sync_unless_stopped(settings)])
            }
            Msg::SyncNow => {
                self.plays.started = None;
                self.sync(settings)
            }
            Msg::SongEnded => Task::none(),
            Msg::PlaysDue => {
                self.plays.waiting = false;
                Task::none()
            }
            Msg::PlaysSynced(code, _, result) => {
                if self.code() != Some(&code) {
                    return Task::none();
                }
                self.plays.running = false;
                self.plays.error = result.err();
                if self.plays.error == Some(SyncError::UnknownCode) {
                    self.stop();
                }
                Task::none()
            }
            Msg::Timer => self.sync_unless_stopped(settings),
            Msg::Settled(change) if change == self.changes => self.sync_unless_stopped(settings),
            Msg::Settled(_) => Task::none(),
            _ => unreachable!("`update` sends only these here"),
        }
    }

    fn update_synced(&mut self, msg: Msg, settings: &mut SyncedSettings) -> Task<Message> {
        match msg {
            Msg::Synced(code, result) => {
                if self.code() != Some(&code) {
                    return Task::none();
                }
                self.syncing = false;
                if self.replacing {
                    // `CodeSaved` syncs.
                    return Task::none();
                }
                match result {
                    Ok(merged) => {
                        let behind = self.saved.finish(settings, &merged, now());
                        self.captured = Some(settings.clone());
                        self.saved.last_sync = Some(now());
                        self.saved.stopped = false;
                        self.error = None;
                        if behind || self.again {
                            return self.sync(settings);
                        }
                    }
                    Err(SyncError::UnknownCode) => self.stop(),
                    Err(error) => self.error = Some(error),
                }
                Task::none()
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }

    /// Syncs the plays in `db`, which are those of the Google account `id`,
    /// at most once every `PLAYS_EVERY`.
    pub fn sync_plays(&mut self, id: String, db: &Arc<DatabaseService>) -> Task<Message> {
        let (Some(code), Some(saved)) = (self.code().cloned(), play_sync::default_path()) else {
            return Task::none();
        };
        if self.saved.stopped || self.replacing || self.plays.waiting {
            return Task::none();
        }
        self.plays.again = self.plays.running;
        if self.plays.running {
            return Task::none();
        }
        let since = self.plays.started.map_or(PLAYS_EVERY, |at| at.elapsed());
        if let Some(wait) = PLAYS_EVERY
            .checked_sub(since)
            .filter(|wait| !wait.is_zero())
        {
            self.plays.waiting = true;
            return Task::future(async move {
                tokio::time::sleep(wait).await;
                send(Msg::PlaysDue)
            });
        }
        self.plays.started = Some(Instant::now());
        self.plays.running = true;
        let (cloud, db) = (self.cloud.clone(), db.clone());
        Task::future(async move {
            let (changed, result) = play_sync::sync(&cloud, &code, &id, db, &saved).await;
            send(Msg::PlaysSynced(code, changed, result))
        })
    }

    /// A play sync that was asked for can start now.
    pub fn plays_again(&self) -> bool {
        self.plays.again && !self.plays.running
    }

    /// Why the last syncs failed.
    fn problem(&self) -> Option<SyncError> {
        self.error.or(self.plays.error)
    }

    fn sync_unless_stopped(&mut self, settings: &SyncedSettings) -> Task<Message> {
        if self.saved.stopped {
            return Task::none();
        }
        self.sync(settings)
    }

    fn sync(&mut self, settings: &SyncedSettings) -> Task<Message> {
        self.again = self.syncing;
        let Some(code) = self.code().cloned() else {
            return Task::none();
        };
        if self.syncing || self.replacing {
            return Task::none();
        }
        self.syncing = true;
        let entries = self.capture(settings.clone());
        let cloud = self.cloud.clone();
        Task::future(async move {
            let result = cloud.sync(&code, &entries).await;
            send(Msg::Synced(code, result))
        })
    }

    /// Asks Woof Cloud for a new code, or whether it knows the typed one.
    fn begin(&mut self, work: Work) -> Task<Message> {
        let Some(Ok(old)) = self.code.clone() else {
            return Task::none();
        };
        self.work = Some(work);
        let cloud = self.cloud.clone();
        match (work, self.unsaved.clone()) {
            (Work::Make, Some(new)) => self.replace_code(new),
            (Work::Make, None) => Task::future(async move {
                // Every request makes an account: first be sure its code can be saved.
                let new = match with_store(move |store| store.expect(old.as_ref())).await {
                    Ok(()) => cloud.make_code().await,
                    Err(error) => Err(error),
                };
                send(Msg::Ready(new))
            }),
            (Work::Use, _) => {
                let typed = SyncCode::parse(&self.typed);
                Task::future(async move {
                    let checked = match typed {
                        Ok(new) => cloud.check(&new).await.map(|()| new),
                        Err(error) => Err(error),
                    };
                    send(Msg::Ready(checked))
                })
            }
        }
    }

    fn replace_code(&mut self, new: SyncCode) -> Task<Message> {
        let old = self.code().cloned();
        self.replacing = true;
        let saved = save_in_order({
            let new = new.clone();
            let state = SyncState::default_path();
            move || CodeStore::active().replace(old.as_ref(), &new, state.as_deref())
        });
        Task::future(async move {
            let saved = saved.await.unwrap_or(Err(SyncError::SecretStore));
            send(Msg::CodeSaved(new, saved))
        })
    }

    fn fail(&mut self, error: SyncError) -> Task<Message> {
        if let Some(work) = self.work.take() {
            self.failed = Some((work, error));
        }
        if error == SyncError::OtherCode {
            load_code()
        } else {
            Task::none()
        }
    }

    /// The account page's way to Settings Sync: it shows the code, in the
    /// gold of the pup's name tag (Swift `SyncCodeCard`).
    pub fn card(&self) -> Element<'_, Message> {
        let code = self.code();
        let (status, is_problem) = self.card_status();
        let ink = |_: &iced::Theme, _| svg::Style {
            color: Some(hex(pup::NOSE)),
        };
        let semibold = theme::weight(Weight::Semibold);
        let top = row![
            ui::icon(icons::SYNC, 18.0).style(ink),
            text("Settings Sync")
                .size(15)
                .font(semibold)
                .width(Length::Fill),
            ui::icon(crate::song_menu::icons::FORWARD, 14.0).style(ink),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        let code = code.map_or("No code yet".to_owned(), SyncCode::on_two_lines);
        let warning = is_problem
            .then(|| ui::icon(crate::downloads::downloads::icons::WARNING, 15.0).style(ink));
        let status = row![]
            .push(warning)
            .push(text(status).size(14))
            .spacing(6)
            .align_y(Alignment::Center);
        let content = column![
            top,
            text(code).size(34).line_height(1.1).font(theme::BRICOLAGE),
            status,
        ]
        .spacing(10);
        button(content)
            .width(Length::Fill)
            .padding([16, 18])
            .on_press(Message::Navigate(Route::SettingsTab(Tab::Sync)))
            .style(gold_card_style)
            .into()
    }

    /// The code card's status line, and whether it reports a problem.
    fn card_status(&self) -> (String, bool) {
        match &self.code {
            None => ("Opening the password store…".to_owned(), false),
            Some(Err(_)) => ("The code can't be read.".to_owned(), true),
            Some(Ok(None)) => (
                "Make a code, or use the one from another Woof app.".to_owned(),
                false,
            ),
            _ if self.saved.stopped => (
                "This code no longer works. Click to replace it.".to_owned(),
                true,
            ),
            _ if self.syncing || self.plays.running => ("Syncing…".to_owned(), false),
            _ if self.problem().is_some() => ("Not synced".to_owned(), true),
            _ => match self.saved.last_sync.and_then(date) {
                Some(date) => (format!("Synced on {date}"), false),
                None => ("Not synced yet".to_owned(), false),
            },
        }
    }

    // MARK: - The Settings Sync page

    pub fn view(&self) -> Element<'_, Message> {
        const ABOUT: &str = "Your WoofMusic settings and plays stay the same on your iPhone and your \
             computers, and so do History, Recap and badges. They're encrypted before they leave this \
             computer. Each Google account's plays stay apart, and sync while you're signed in to it. \
             Sign-ins, Appearance, downloads, the equalizer, Incognito, Listen Together and Library Sync \
             stay on each device.";
        const KEEP: &str = "One code works in every Woof app. Anyone who has it can open your synced data. \
             If you lose it, nobody can get it back for you. Woof Cloud deletes a code that no Woof app has \
             used for 6 months.";
        const ENTER: &str = "If another Woof app has a different code, use one of them in both. In WoofPlay, \
             it's in Settings > Sync. This computer takes the settings already synced with the code you enter, \
             and adds the plays. Each Google account here has its own settings, so each one needs the code.";
        let code = match &self.code {
            None => caption("Opening the password store…"),
            Some(Err(error)) => card(
                title("The Code Can't Be Read"),
                error_text(error.to_string()),
                pill("Try Again", Some(send(Msg::LoadCode))),
            ),
            Some(Ok(None)) => {
                return sections(vec![
                    ("Settings Sync", ABOUT, self.start()),
                    ("Keep Your Code Safe", KEEP, Space::new().into()),
                    ("Already Have a Code?", ENTER, self.entry()),
                ]);
            }
            Some(Ok(Some(code))) => {
                return sections(vec![
                    ("Settings Sync", ABOUT, self.status()),
                    ("Your Sync Code", KEEP, self.saved_code(code)),
                    ("Use Another Code", ENTER, self.entry()),
                ]);
            }
        };
        sections(vec![("Settings Sync", ABOUT, code)])
    }

    fn start(&self) -> Element<'_, Message> {
        if self.confirming == Some(Work::Make) {
            return card(
                title("Does another Woof app have a code?"),
                caption(OTHER_APP),
                row![
                    ui::accent_button("Use That Code", None, Some(send(Msg::UseOther))),
                    pill("Make a New Code", Some(send(Msg::Confirm))),
                    pill("Cancel", Some(send(Msg::Cancel))),
                ]
                .spacing(8)
                .wrap(),
            );
        }
        let making = self.work == Some(Work::Make);
        card(
            title("Start Syncing"),
            self.or_error(
                Work::Make,
                "A code connects your devices, with no email or password.",
            ),
            ui::accent_button(
                if making { "Making…" } else { "Make a Code" },
                None,
                self.work.is_none().then_some(send(Msg::Ask(Work::Make))),
            ),
        )
    }

    fn saved_code(&self, code: &SyncCode) -> Element<'_, Message> {
        card(
            text(code.to_string())
                .size(18)
                .font(Font::MONOSPACE)
                .wrapping(text::Wrapping::WordOrGlyph),
            self.file_failed
                .then(|| error_text("The file couldn't be saved. Pick another folder.".to_owned())),
            row![
                pill(
                    if self.saved_file {
                        "Saved"
                    } else {
                        "Save Code"
                    },
                    Some(send(Msg::SaveFile)),
                ),
                pill(
                    if self.copied { "Copied" } else { "Copy" },
                    Some(send(Msg::Copy)),
                ),
            ]
            .spacing(8),
        )
    }

    /// When the last sync was, or what went wrong.
    fn status(&self) -> Element<'_, Message> {
        if self.confirming == Some(Work::Make) {
            return confirm(
                "Replace your lost code?",
                "WoofMusic won't keep the old one. If another Woof app has a newer code, use that one instead.",
                "Make a New Code",
            );
        }
        let syncing = self.syncing || self.plays.running;
        let idle = self.work.is_none() && !syncing;
        card(
            title("Settings and Plays"),
            self.status_detail(syncing),
            self.status_buttons(idle).wrap(),
        )
    }

    /// The status card's text: syncing, stopped, the problem, or the last sync.
    fn status_detail(&self, syncing: bool) -> Element<'_, Message> {
        if syncing {
            caption("Syncing…")
        } else if self.saved.stopped {
            self.or_error(
                Work::Make,
                "Woof Cloud no longer has this code, so syncing stopped. Your settings here are safe. \
                 Make a new code and enter it on your other devices.",
            )
        } else if let Some(error) = self.problem() {
            error_text(error.to_string())
        } else {
            caption(match self.saved.last_sync.and_then(date) {
                Some(date) => format!("Last synced on {date}."),
                None => "Not synced yet.".to_owned(),
            })
        }
    }

    /// Sync Now, or Try Again and Make a New Code once the code stopped working.
    fn status_buttons(&self, idle: bool) -> Row<'_, Message> {
        let mut buttons = row![pill(
            if self.saved.stopped {
                "Try Again"
            } else {
                "Sync Now"
            },
            idle.then_some(send(Msg::SyncNow)),
        )]
        .spacing(8);
        if self.saved.stopped {
            let making = self.work == Some(Work::Make);
            buttons = buttons.push(pill(
                if making {
                    "Making…"
                } else {
                    "Make a New Code"
                },
                idle.then_some(send(Msg::Ask(Work::Make))),
            ));
        }
        buttons
    }

    fn entry(&self) -> Element<'_, Message> {
        if self.confirming == Some(Work::Use) {
            return confirm(
                "Replace your sync code?",
                "Save your current code first. WoofMusic won't keep it, and nobody can get it back for you. \
                 This computer then takes the other code's settings, and its plays are added there.",
                "Replace Code",
            );
        }
        let checking = self.is_checking();
        let ready = self.work.is_none() && !self.typed.trim().is_empty();
        let ask = || send(Msg::Ask(Work::Use));
        let mut field = text_input("XXXX-XXXX-XXXX-XXXX", &self.typed)
            .id(ENTRY)
            .size(14)
            .font(Font::MONOSPACE)
            .padding([9, 14])
            .style(ui::field_style);
        if self.work.is_none() {
            field = field
                .on_input(|typed| send(Msg::Input(typed)))
                .on_submit_maybe(ready.then(ask));
        }
        let error = self.entry_problem().map(|e| error_text(e.to_string()));
        card(
            field,
            error,
            ui::accent_button(
                if checking {
                    "Checking…"
                } else {
                    "Use This Code"
                },
                None,
                ready.then(ask),
            ),
        )
    }

    /// Why `work` failed, or else `text`.
    fn or_error<'a>(&self, work: Work, text: &'a str) -> Element<'a, Message> {
        match self.failed {
            Some((failed, error)) if failed == work => error_text(error.to_string()),
            _ => caption(text),
        }
    }
}

/// "29 November, 14:05".
fn date(milliseconds: i64) -> Option<String> {
    let date = Timestamp::from_millisecond(milliseconds).ok()?;
    let local = date.to_zoned(TimeZone::system());
    Some(local.strftime("%-d %B, %H:%M").to_string())
}

fn confirm<'a>(question: &'a str, detail: &'a str, answer: &'static str) -> Element<'a, Message> {
    let buttons = row![
        playlist_edit::danger_button(answer, send(Msg::Confirm)),
        ui::pill_button("Cancel", send(Msg::Cancel)),
    ]
    .spacing(8);
    card(title(question), caption(detail), buttons.wrap())
}

fn title(text: &str) -> Element<'_, Message> {
    iced::widget::text(text)
        .size(15)
        .font(theme::weight(Weight::Medium))
        .into()
}

/// A group with its buttons below the text, so long lines fit a small window.
fn card<'a>(
    title: impl Into<Element<'a, Message>>,
    detail: impl Into<Option<Element<'a, Message>>>,
    buttons: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let text = column![title.into()].push(detail.into()).spacing(4);
    group(vec![
        column![text, buttons.into()]
            .spacing(12)
            .padding([16, 18])
            .width(Length::Fill)
            .into(),
    ])
}

/// The code card's gold, a little darker under the pointer.
fn gold_card_style(_: &iced::Theme, state: button::Status) -> button::Style {
    let gold = hex(pup::GOLD);
    let lit = matches!(state, button::Status::Hovered | button::Status::Pressed);
    let shade = if lit { 0.94 } else { 1.0 };
    button::Style {
        background: Some(Background::Color(Color {
            r: gold.r * shade,
            g: gold.g * shade,
            b: gold.b * shade,
            a: 1.0,
        })),
        border: Border::default().rounded(GROUP_RADIUS),
        text_color: hex(pup::NOSE),
        ..button::Style::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(text: &str) -> SyncCode {
        SyncCode::parse(text).unwrap()
    }

    fn with_code(code: Option<SyncCode>) -> (State, SyncedSettings) {
        let state = State {
            code: Some(Ok(code)),
            ..State::default()
        };
        let settings = state.settings(&SettingsStore::default(), true);
        (state, settings)
    }

    #[test]
    fn only_one_press_makes_a_code_and_only_when_the_store_can_be_read() {
        for unread in [None, Some(Err(SyncError::SecretStore))] {
            let (mut state, mut settings) = with_code(None);
            state.code = unread;
            let task = state.update(Msg::Ask(Work::Make), &mut settings);
            assert_eq!((task.units(), state.work), (0, None));
        }

        let (mut state, mut settings) = with_code(None);
        let asked = state.update(Msg::Ask(Work::Make), &mut settings);
        assert_eq!((asked.units(), state.work), (0, None), "it asks first");
        let first = state.update(Msg::Confirm, &mut settings);
        assert_eq!((first.units(), state.work), (1, Some(Work::Make)));
        for again in [Work::Make, Work::Use] {
            let task = state.update(Msg::Ask(again), &mut settings);
            assert_eq!((task.units(), state.work), (0, Some(Work::Make)));
        }
    }

    #[test]
    fn a_new_code_the_store_refused_is_saved_again_instead_of_making_another() {
        let (mut state, mut settings) = with_code(None);
        let new = code("7KQ2-M9XD-4FHT-0WCB");
        let _ = state.update(Msg::Ask(Work::Make), &mut settings);
        let _ = state.update(Msg::Confirm, &mut settings);
        let _ = state.update(Msg::Ready(Ok(new.clone())), &mut settings);
        assert!(state.replacing);
        let refused = Err(SyncError::SecretStore);
        let _ = state.update(Msg::CodeSaved(new.clone(), refused), &mut settings);
        assert_eq!(state.code(), None);
        assert_eq!(state.failed, Some((Work::Make, SyncError::SecretStore)));

        let _ = state.update(Msg::Ask(Work::Make), &mut settings);
        let _ = state.update(Msg::Confirm, &mut settings);
        assert!(state.replacing, "it saves the first code again");
        let _ = state.update(Msg::CodeSaved(new.clone(), Ok(())), &mut settings);
        assert_eq!((state.code(), state.unsaved.as_ref()), (Some(&new), None));
        assert!(state.syncing && state.work.is_none() && !state.replacing);
    }

    #[test]
    fn plays_sync_one_at_a_time_and_once_a_minute() {
        let mine = code("0000-0000-0000-0000");
        let (mut state, mut settings) = with_code(Some(mine.clone()));
        let db = Arc::new(DatabaseService::open_in_memory());
        let ask = |state: &mut State| state.sync_plays("pup".into(), &db).units();
        assert_eq!((ask(&mut state), state.plays.running), (1, true));
        assert_eq!((ask(&mut state), state.plays_again()), (0, false));
        let done = |result| Msg::PlaysSynced(mine.clone(), true, result);
        let _ = state.update(done(Err(SyncError::Unreadable)), &mut settings);
        assert_eq!(state.problem(), Some(SyncError::Unreadable));
        assert!(state.plays_again());
        assert_eq!((ask(&mut state), state.plays.waiting), (1, true));
        assert_eq!((ask(&mut state), state.plays.running), (0, false));
        assert!(!state.plays_again());
        let _ = state.update(Msg::PlaysDue, &mut settings);
        state.plays.started = None;
        assert_eq!((ask(&mut state), state.plays.running), (1, true));

        let _ = state.update(done(Err(SyncError::UnknownCode)), &mut settings);
        assert!(state.saved.stopped && state.problem().is_none());
        assert_eq!(ask(&mut state), 0);
    }

    #[test]
    fn replacing_a_code_asks_first_and_starts_a_new_state() {
        let (old, new) = (code("0000-0000-0000-0000"), code("1111-1111-1111-1111"));
        let (mut state, mut settings) = with_code(Some(old.clone()));
        let _ = state.update(Msg::SyncNow, &mut settings);
        assert!(state.saved.entries.is_some() && state.syncing);

        let _ = state.update(Msg::Input(new.to_string()), &mut settings);
        let asked = state.update(Msg::Ask(Work::Use), &mut settings);
        assert_eq!((asked.units(), state.work), (0, None));
        // Editing the field takes the question back.
        let _ = state.update(Msg::Input(new.to_string()), &mut settings);
        assert_eq!(
            state.update(Msg::Confirm, &mut settings).units(),
            0,
            "nothing to confirm"
        );
        let _ = state.update(Msg::Ask(Work::Use), &mut settings);
        let _ = state.update(Msg::Confirm, &mut settings);
        assert_eq!(state.work, Some(Work::Use));

        // While the code changes, nothing of the old one is captured.
        let _ = state.update(Msg::Ready(Ok(new.clone())), &mut settings);
        settings.prefs.hide_explicit = !settings.prefs.hide_explicit;
        let watched = state.watch(&settings.prefs, settings.skip_non_music);
        assert_eq!((watched.units(), state.save().units()), (0, 0));

        state.saved.last_sync = Some(1);
        let _ = state.update(Msg::CodeSaved(new.clone(), Ok(())), &mut settings);
        assert_eq!((state.code(), state.saved.last_sync), (Some(&new), None));
        let entries = state.saved.entries.clone().unwrap();
        assert!(entries.values().all(|entry| entry.t == 0));

        // The old code's sync answers late.
        let before = settings.prefs.clone();
        let remote =
            serde_json::json!({"settings.hideExplicit": {"v": before.hide_explicit, "t": 5}});
        let late = Msg::Synced(old, Ok(serde_json::from_value(remote).unwrap()));
        let _ = state.update(late, &mut settings);
        assert!(state.syncing && settings.prefs == before);
        assert_eq!(state.saved.entries, Some(entries));
    }

    #[test]
    fn a_lost_account_stops_syncing_and_keeps_the_code_and_settings() {
        let lost = code("0000-0000-0000-0000");
        let (mut state, mut settings) = with_code(Some(lost.clone()));
        let before = settings.clone();
        let _ = state.update(Msg::SyncNow, &mut settings);
        let gone = Msg::Synced(lost.clone(), Err(SyncError::UnknownCode));
        let _ = state.update(gone, &mut settings);
        assert!(state.saved.stopped && !state.syncing);
        assert!(settings.prefs == before.prefs && settings.transitions == before.transitions);
        assert_eq!(state.code(), Some(&lost));
        assert_eq!(state.update(Msg::Timer, &mut settings).units(), 0);

        // A change is still recorded with its time, but not sent.
        settings.prefs.hide_explicit = !settings.prefs.hide_explicit;
        let _ = state.watch(&settings.prefs, settings.skip_non_music);
        assert_eq!(state.changes, 0);
        assert!(state.saved.entries.as_ref().unwrap()["settings.hideExplicit"].t > 0);

        let _ = state.update(Msg::SyncNow, &mut settings);
        assert!(state.syncing, "the person can still try");
        let back = Msg::Synced(lost, Ok(state.saved.entries.clone().unwrap()));
        let _ = state.update(back, &mut settings);
        assert!(!state.saved.stopped && state.saved.last_sync.is_some());
    }

    #[test]
    fn a_change_is_recorded_at_once_and_syncs_when_it_settles() {
        let mine = code("0000-0000-0000-0000");
        let (mut state, mut settings) = with_code(Some(mine.clone()));
        let _ = state.update(Msg::SyncNow, &mut settings);
        let offline = Msg::Synced(mine, Err(SyncError::NoAnswer));
        let _ = state.update(offline, &mut settings);
        assert_eq!(state.error, Some(SyncError::NoAnswer));

        for _ in 0..3 {
            settings.prefs.hide_explicit = !settings.prefs.hide_explicit;
            let _ = state.watch(&settings.prefs, settings.skip_non_music);
        }
        assert_eq!(state.changes, 3);
        assert!(state.saved.entries.as_ref().unwrap()["settings.hideExplicit"].t > 0);
        let _ = state.update(Msg::Settled(2), &mut settings);
        assert!(!state.syncing, "a newer change is settling");
        let _ = state.update(Msg::Settled(3), &mut settings);
        assert!(state.syncing);
    }
}
