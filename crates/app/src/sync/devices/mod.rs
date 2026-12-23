//! The other devices with this sync code: what they play, the bar that
//! controls it, the Devices card, and moving the music from one to another.
//! `trop::sync::devices` has the connection and what they say; the rules are in
//! WoofMusic's `docs/devices.md`.

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use crate::design::focus::button;
use iced::font::Weight;
use iced::futures::StreamExt;
use iced::widget::{Column, Space, column, container, row, svg, text};
use iced::{Alignment, Background, Border, Element, Length, Padding, Subscription, Task, window};
use tokio::sync::Notify;
use trop::data::to_millis;
use trop::downloads::download_covers::LocalSong;
use trop::network::models::yt_item::SongItem;
use trop::player::player_controller::State as PlayState;
use trop::sync::devices::{Action, Body, Device, Event, Kind, Outbox, Reason, Song, Songs, State};
use trop::sync::saved_session::{self, SavedSession};
use trop::sync::woof_cloud::{SyncCode, SyncError};

use crate::popover::Popover;
use crate::settings::Tab;
use crate::{App, Message, Player, Route, downloads, settings, song_menu, theme, ui};

/// Wakes the connection up (see `trop::sync::devices::listen`).
static CONNECT_NOW: Notify = Notify::const_new();

/// How often the state is sent, even without a change.
const TELL: Duration = Duration::from_secs(20);
/// A device that says nothing this long is gone.
const GONE: Duration = Duration::from_secs(50);
/// How often to look for both.
const CHECK: Duration = Duration::from_secs(5);
/// The same while another device must hear that its music moved.
const MOVED_CHECK: Duration = Duration::from_secs(1);
/// How long another device has to answer a move.
const ANSWER: Duration = Duration::from_secs(15);
/// How long the music can take to move, from sending a queue that was
/// accepted.
const MOVING: Duration = Duration::from_secs(30);
/// How long a moved song has to start.
const START: Duration = Duration::from_secs(25);
/// How often, and for how long, `playing` is said without an answer.
const MOVED_EVERY: Duration = Duration::from_secs(3);
const MOVED_FOR: Duration = Duration::from_secs(60);
/// How long a message can still be answered. Covers `START` and `MOVED_FOR`
/// together.
const REMEMBER: Duration = Duration::from_secs(90);
/// How long the other devices have to say what they play before the saved
/// session is offered, once connected and before.
const OFFER_WAIT: Duration = Duration::from_secs(3);
const CONNECT_WAIT: Duration = Duration::from_secs(15);
/// How often what plays here is saved.
const SAVE_EVERY: Duration = Duration::from_secs(5 * 60);
/// Skipping several songs saves only the last one.
const SETTLE: Duration = Duration::from_secs(2);
/// A paused song's position can still change this much, in seconds.
const SAME_PLACE: f64 = 1.0;
/// How long the bar stays after the other device pauses.
const LINGER: Duration = Duration::from_secs(5 * 60);
/// A moved song that has played this long really plays.
const STARTED: Duration = Duration::from_millis(500);
/// Further than this, in seconds, from where the others show it is a seek.
const SEEKED: f64 = 2.0;
/// How long `bye` has to leave before the window closes.
const LEAVE: Duration = Duration::from_millis(150);
/// The longest a save keeps it open.
const LAST_SAVE: Duration = Duration::from_secs(2);

#[derive(Clone, Debug)]
pub enum Msg {
    /// From the connection with this code.
    Event(SyncCode, Event),
    Check,
    /// The message with this id should have its answer by now.
    NoAnswer(String),
    /// The network changed, or the computer woke up.
    Returned,
    /// What was recorded a moment ago can be saved.
    SaveSession,
    /// Woof Cloud's answer, with when the saved session was recorded.
    SessionSynced(
        SyncCode,
        Option<i64>,
        Result<Option<Box<SavedSession>>, SyncError>,
    ),
    /// Goes on with the saved session.
    PlaySession,
    HideSession,
    /// For the device in the bar.
    Command(Action),
    /// Moves the music here from the device with this id.
    PlayHere(String),
    /// Moves it from here to that one.
    PlayOn(String),
}

struct Other {
    state: State,
    heard: Instant,
    /// When it last started to play, or paused.
    changed: Option<Instant>,
}

/// A `take` or `queue` that someone sent from here, until the music has moved
/// or can't.
struct Asked {
    id: String,
    /// The other device's.
    device: String,
    /// The music comes here.
    here: bool,
    /// The other device has the queue, and its song loads there.
    accepted: bool,
    when: Instant,
}

/// A queue from another device whose song hasn't started here yet.
struct Incoming {
    id: String,
    from: String,
    song: String,
    when: Instant,
    /// When its song started to play.
    since: Option<Instant>,
}

/// A queue that has started here. The other device hasn't said that it paused.
struct Moved {
    id: String,
    device: String,
    when: Instant,
    /// None when it must hear of it now.
    told: Option<Instant>,
}

/// A message that another device may still answer.
struct Sent {
    id: String,
    device: String,
    when: Instant,
    kind: SentKind,
}

enum SentKind {
    Command,
    Take,
    /// With its song and the one after it, until the first `playing`. This
    /// device pauses then, if it plays one of them: the next song may have
    /// started by itself.
    Queue(Vec<String>),
}

/// What was last played with the sync code (`SessionSync.swift`).
#[derive(Default)]
struct Sessions {
    /// The last one read or saved, from any device.
    last: Option<SavedSession>,
    /// This device's, until Woof Cloud has it.
    unsaved: Option<SavedSession>,
    must_read: bool,
    syncing: bool,
    /// What was last recorded here, and when.
    recorded: Option<(Songs, Instant)>,
    /// The last song that really played here.
    played: Option<String>,
    /// The song before this message, and whether it played.
    before: Option<(String, bool)>,
}

pub struct Devices {
    me: Device,
    /// Where its id is kept.
    id_file: Option<PathBuf>,
    /// Everything below belongs to it.
    code: Option<SyncCode>,
    connection: Option<Outbox>,
    others: Vec<Other>,
    asked: Option<Asked>,
    incoming: Option<Incoming>,
    moved: Vec<Moved>,
    sent: Vec<Sent>,
    /// The last state sent, and when.
    told: Option<(State, Instant)>,
    sessions: Sessions,
    /// From when the saved one can be offered.
    offers_from: Instant,
}

impl Sessions {
    /// Whether `song` really played here; the first time, it's kept.
    fn has_played(&mut self, player: &Player, song: &str) -> bool {
        if self.played.as_deref() != Some(song) {
            let plays = !player.starting && player.state == PlayState::Playing;
            if !plays || player.duration <= 0.0 {
                return false;
            }
            self.played = Some(song.to_owned());
        }
        true
    }

    /// It's time to record the playing song again.
    fn is_due(&self, now: Instant) -> bool {
        let recorded = self.recorded.as_ref();
        recorded.is_none_or(|(_, at)| now.duration_since(*at) >= SAVE_EVERY)
    }

    /// Keeps the song and whether it plays; true if it's new or played again
    /// after a pause.
    fn note(&mut self, song: &str, playing: bool) -> bool {
        let before = self.before.as_ref();
        let is_new = before.is_none_or(|(id, played)| id != song || *played && !playing);
        if is_new || before.is_some_and(|(_, played)| *played != playing) {
            self.before = Some((song.to_owned(), playing));
        }
        is_new
    }
}

/// The same queue, at about the same place in its song.
fn same_place(recorded: &Songs, queue: &Songs) -> bool {
    let place = queue.position;
    (recorded.position - place).abs() < SAME_PLACE
        && *recorded
            == Songs {
                position: recorded.position,
                ..queue.clone()
            }
}

/// The song is still loading, paused or not really playing yet.
fn is_settling(player: &Player, is_idle: bool) -> bool {
    player.starting || player.state != PlayState::Playing || player.duration <= 0.0 || is_idle
}

/// The others already show this state.
fn is_told(
    told: &(State, Instant),
    now: Instant,
    now_state: (Option<&SongItem>, bool, f64, f64),
) -> bool {
    let (song, playing, position, duration) = now_state;
    let (told, at) = told;
    let since = now.duration_since(*at);
    // Where the others show it by now.
    let shown = told.position
        + if told.playing {
            since.as_secs_f64()
        } else {
            0.0
        };
    since < TELL
        && told.song.as_ref().map(|song| &song.id) == song.map(|song| &song.video_id)
        && told.playing == playing
        && (shown - position).abs() < SEEKED
        && (told.duration - duration).abs() < 1.0
}

/// Without a sync code: what it's for, and Set Up Sync.
fn set_up_sync(card: Column<'_, Message>) -> Element<'_, Message> {
    card.push(note(
        "Your devices need the same sync code to show what each other plays, \
         and to move the music between them.",
    ))
    .push(
        container(ui::pill_button(
            "Set Up Sync",
            Message::Navigate(Route::SettingsTab(Tab::Sync)),
        ))
        .padding(Padding::from([0, 8]).bottom(10)),
    )
    .into()
}

/// A line of grey words in the Devices card.
fn note<'a>(words: &'a str) -> iced::widget::Container<'a, Message> {
    container(text(words).size(14).color(theme::secondary()))
        .padding(Padding::from([4, 8]).bottom(10))
}

impl Devices {
    /// `id_file` keeps this device's id.
    pub fn new(id_file: Option<PathBuf>) -> Self {
        Self {
            me: Device::this(id_file.as_deref()),
            id_file,
            code: None,
            connection: None,
            others: Vec::new(),
            asked: None,
            incoming: None,
            moved: Vec::new(),
            sent: Vec::new(),
            told: None,
            sessions: Sessions::default(),
            offers_from: Instant::now() + CONNECT_WAIT,
        }
    }

    /// Forgets what belongs to the code before.
    fn use_code(&mut self, code: Option<SyncCode>) {
        let new = Self {
            me: self.me.clone(),
            code,
            ..Self::new(None)
        };
        let id_file = self.id_file.take();
        *self = Self { id_file, ..new };
    }

    fn other(&self, id: &str) -> Option<&State> {
        let found = self.others.iter().find(|other| other.state.device.id == id);
        found.map(|other| &other.state)
    }

    fn name(&self, id: &str) -> &str {
        self.other(id)
            .map_or("The other device", |state| state.device.name.as_str())
    }

    /// What the bar shows: the device that started to play last, or else the
    /// one that paused last.
    fn active(&self, now: Instant) -> Option<&State> {
        self.connection.as_ref()?;
        let recent = |other: &&Other| {
            let paused = |at| now.duration_since(at) < LINGER;
            other.state.song.is_some() && (other.state.playing || other.changed.is_some_and(paused))
        };
        let shown = self.others.iter().filter(recent);
        let last = shown.max_by_key(|other| (other.state.playing, other.changed));
        last.map(|other| &other.state)
    }

    fn set(&mut self, state: State, now: Instant) {
        let id = &state.device.id;
        let known = (self.others.iter_mut()).find(|other| other.state.device.id == *id);
        let was_playing = known.as_ref().is_some_and(|other| other.state.playing);
        let changed = (state.playing != was_playing).then_some(now);
        match known {
            Some(other) => {
                other.changed = changed.or(other.changed);
                other.state = state;
            }
            None => self.others.push(Other {
                state,
                heard: now,
                changed,
            }),
        }
    }

    /// A device that connects. Its state follows; one that only lost its
    /// connection still has its song.
    fn greet(&mut self, device: Device, now: Instant) {
        let known = (self.others.iter_mut()).find(|other| other.state.device.id == device.id);
        match known {
            Some(other) => other.state.device = device,
            None => self.set(
                State {
                    device,
                    song: None,
                    playing: false,
                    position: 0.0,
                    duration: 0.0,
                },
                now,
            ),
        }
    }

    /// Whether a song is moving here. Its device still plays it, so no other
    /// one may start here until it has.
    pub fn is_arriving(&self) -> bool {
        self.incoming.is_some()
    }

    #[cfg(test)]
    pub fn unsaved(&self) -> Option<&SavedSession> {
        self.sessions.unsaved.as_ref()
    }

    fn is_moving(&self) -> bool {
        self.asked.is_some() || self.is_arriving()
    }

    /// Whether any device was gone.
    fn drop_gone(&mut self, now: Instant) -> bool {
        let before = self.others.len();
        self.others
            .retain(|other| now.duration_since(other.heard) < GONE);
        self.others.len() < before
    }

    /// Returns the message's id. None when it isn't connected.
    fn send(&mut self, device: &str, body: Body) -> Option<String> {
        let kind = match &body {
            Body::Command { .. } => Some(SentKind::Command),
            Body::Take {} => Some(SentKind::Take),
            Body::Queue { songs, .. } => {
                let next = songs.songs.get(songs.index + 1);
                let songs = songs.song().into_iter().chain(next);
                Some(SentKind::Queue(songs.map(|song| song.id.clone()).collect()))
            }
            _ => None,
        };
        let id = self.connection.as_ref()?.send(Some(device), body);
        if let Some(kind) = kind {
            let when = Instant::now();
            self.sent
                .retain(|sent| when.duration_since(sent.when) < REMEMBER);
            self.sent.push(Sent {
                id: id.clone(),
                device: device.to_owned(),
                when,
                kind,
            });
        }
        Some(id)
    }

    /// None if `device` can't answer a message with this id any more.
    fn sent(&mut self, id: &str, device: &str, now: Instant) -> Option<&mut SentKind> {
        let sent = (self.sent.iter_mut()).find(|sent| sent.id == id && sent.device == device)?;
        (now.duration_since(sent.when) < REMEMBER).then_some(&mut sent.kind)
    }

    /// Says `playing` until the other device says that it paused, even if
    /// someone pauses here or picks another song.
    fn confirm_moved(&mut self, now: Instant) {
        self.moved
            .retain(|moved| now.duration_since(moved.when) < MOVED_FOR);
        let Some(outbox) = &self.connection else {
            return;
        };
        for moved in &mut self.moved {
            if (moved.told).is_none_or(|told| now.duration_since(told) >= MOVED_EVERY) {
                moved.told = Some(now);
                let queue = moved.id.clone();
                outbox.send(Some(&moved.device), Body::Playing { queue });
            }
        }
    }

    /// Says goodbye. `false` when there's nobody to say it to.
    fn leave(&mut self) -> bool {
        let connection = self.connection.take();
        if let Some(outbox) = &connection {
            outbox.send(None, Body::Bye {});
        }
        connection.is_some()
    }
}

/// `NoAnswer` for the message `id`, `wait` from now.
fn no_answer(id: String, wait: Duration) -> Task<Message> {
    Task::future(async move {
        tokio::time::sleep(wait).await;
        Message::Devices(Msg::NoAnswer(id))
    })
}

impl App {
    pub(crate) fn devices_subscription(&self) -> Subscription<Message> {
        let Some((server, code)) = self.sync.live() else {
            return Subscription::none();
        };
        let data = (server.to_owned(), code.clone(), self.devices.me.id.clone());
        let connection = Subscription::run_with(data, |(server, code, me)| {
            let (server, me) = (server.clone(), me.clone());
            let events = trop::sync::devices::listen(server, code.clone(), me, &CONNECT_NOW);
            let code = code.clone();
            events.map(move |event| Message::Devices(Msg::Event(code.clone(), event)))
        });
        let every = if self.devices.moved.is_empty() {
            CHECK
        } else {
            MOVED_CHECK
        };
        let check = iced::time::every(every).map(|_| Message::Devices(Msg::Check));
        Subscription::batch([connection, check])
    }

    pub(crate) fn update_devices(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            msg @ (Msg::Event(..) | Msg::Check) => self.update_devices_event(msg),
            msg @ (Msg::NoAnswer(..)
            | Msg::Returned
            | Msg::SaveSession
            | Msg::SessionSynced(..)
            | Msg::PlaySession
            | Msg::HideSession) => self.update_devices_no_answer(msg),
            msg @ (Msg::Command(..) | Msg::PlayHere(..) | Msg::PlayOn(..)) => {
                self.update_devices_command(msg)
            }
        }
    }

    fn update_devices_event(&mut self, msg: Msg) -> Task<Message> {
        let now = Instant::now();
        match msg {
            Msg::Event(code, event) => {
                if self.sync.live().is_none_or(|(_, live)| *live != code) {
                    return Task::none();
                }
                self.on_event(event, now)
            }
            Msg::Check if self.devices.drop_gone(now) => self.read_session(),
            Msg::Check => Task::none(),
            _ => unreachable!("`update_devices` sends only these here"),
        }
    }

    /// What the connection to the other devices says.
    fn on_event(&mut self, event: Event, now: Instant) -> Task<Message> {
        let devices = &mut self.devices;
        match event {
            Event::Connected(outbox) => {
                let device = devices.me.clone();
                outbox.send(None, Body::Hello { device });
                devices.connection = Some(outbox);
                devices.told = None;
                for moved in &mut devices.moved {
                    moved.told = None;
                }
                devices.drop_gone(now);
                devices.offers_from = now + OFFER_WAIT;
                self.read_session()
            }
            Event::Lost => {
                // There's nothing to wait for if it can't connect.
                if devices.connection.take().is_none() {
                    devices.offers_from = devices.offers_from.min(now);
                }
                Task::none()
            }
            // For example after a backup was restored.
            Event::SameId => {
                devices.connection = None;
                devices.me.id = Device::new_id(devices.id_file.as_deref());
                Task::none()
            }
            Event::UnknownCode => {
                self.sync.stop();
                self.sync.save()
            }
            Event::Received(message) => self.hear(*message, now),
        }
    }

    fn update_devices_no_answer(&mut self, msg: Msg) -> Task<Message> {
        let now = Instant::now();
        match msg {
            Msg::NoAnswer(id) => {
                let late = |asked: &mut Asked| {
                    let is_over = now.duration_since(asked.when) >= MOVING;
                    asked.id == id && (is_over || !asked.accepted)
                };
                match self.devices.asked.take_if(late) {
                    Some(asked) if !asked.accepted => {
                        let name = self.devices.name(&asked.device);
                        self.notify(&format!("{name} didn't answer."))
                    }
                    _ => Task::none(),
                }
            }
            Msg::Returned => {
                self.devices.offers_from = now + CONNECT_WAIT;
                self.check_connection()
            }
            Msg::SaveSession => {
                // A later one follows.
                let is_settled = |(_, at): &(_, Instant)| now.duration_since(*at) >= SETTLE;
                let recorded = &self.devices.sessions.recorded;
                if recorded.as_ref().is_some_and(is_settled) {
                    self.sync_session()
                } else {
                    Task::none()
                }
            }
            Msg::SessionSynced(code, at, result) => self.session_synced(code, at, result),
            Msg::PlaySession => {
                let Some(session) = self.offer(now) else {
                    return Task::none();
                };
                if self.together.is_guest() {
                    return self.notify("Leave Listen Together to play something else here.");
                }
                let queue = session.queue.clone();
                self.play_songs(queue)
            }
            Msg::HideSession => {
                let Some(session) = self.offer(now) else {
                    return Task::none();
                };
                let mut prefs = self.settings.prefs.clone();
                prefs.hidden_session = session.at;
                self.update(Message::Settings(settings::Message::Change(prefs)))
            }
            _ => unreachable!("`update_devices` sends only these here"),
        }
    }

    fn update_devices_command(&mut self, msg: Msg) -> Task<Message> {
        let now = Instant::now();
        match msg {
            Msg::Command(action) => {
                if let Some(state) = self.devices.active(now) {
                    let (device, position) = (state.device.id.clone(), None);
                    self.devices
                        .send(&device, Body::Command { action, position });
                }
                Task::none()
            }
            Msg::PlayHere(device) => {
                if self.together.is_guest() {
                    return self.notify("Leave Listen Together to play something else here.");
                }
                self.ask(device, Body::Take {})
            }
            Msg::PlayOn(device) => match self.queue_here() {
                Ok(songs) => self.ask(device, Body::Queue { re: None, songs }),
                Err(Reason::Busy) => self.notify("In Listen Together, the host chooses the music."),
                Err(Reason::Local) => self.notify("This song is a file on this computer."),
                Err(_) if self.settings.prefs.is_incognito => {
                    self.notify("Turn off Incognito to move the music.")
                }
                Err(_) => self.notify("Play a song first."),
            },
            _ => unreachable!("`update_devices` sends only these here"),
        }
    }

    /// Sends a `take` or `queue`, which needs an answer.
    fn ask(&mut self, device: String, body: Body) -> Task<Message> {
        if self.devices.is_moving() {
            return Task::none();
        }
        let here = body == Body::Take {};
        let Some(id) = self.devices.send(&device, body) else {
            return Task::none();
        };
        self.devices.asked = Some(Asked {
            id: id.clone(),
            device,
            here,
            accepted: false,
            when: Instant::now(),
        });
        no_answer(id, ANSWER)
    }

    /// Why this device's music can't go to another one, if it can't.
    fn refusal(&self) -> Option<Reason> {
        let song = (self.player.song()).filter(|_| !self.settings.prefs.is_incognito);
        match song {
            _ if self.together.is_guest() => Some(Reason::Busy),
            None => Some(Reason::Empty),
            Some(song) => LocalSong::is_local(&song.video_id).then_some(Reason::Local),
        }
    }

    /// What another device would play.
    fn queue_here(&self) -> Result<Songs, Reason> {
        match self.refusal() {
            Some(reason) => Err(reason),
            None => Songs::of(&self.player.queue, self.position_here()),
        }
    }

    fn hear(&mut self, message: trop::sync::devices::Message, now: Instant) -> Task<Message> {
        let trop::sync::devices::Message { from, id, body, .. } = message;
        let known = (self.devices.others.iter_mut()).find(|other| other.state.device.id == from);
        if let Some(other) = known {
            other.heard = now;
        }
        match body {
            // A device speaks only for itself.
            Body::Hello { device } if device.id == from => {
                self.devices.greet(device, now);
                // Sends the state again.
                self.devices.told = None;
                Task::none()
            }
            Body::State(state) if state.device.id == from => {
                let cover = state.song.as_ref().and_then(|song| song.thumbnail.clone());
                self.devices.set(state, now);
                self.fetch_covers(cover)
            }
            Body::Hello { .. } | Body::State(_) => Task::none(),
            Body::Bye {} => {
                let others = &mut self.devices.others;
                others.retain(|other| other.state.device.id != from);
                self.read_session()
            }
            Body::Command { action, .. } if self.together.is_guest() && action != Action::Pause => {
                self.refuse(&from, id, Reason::Busy)
            }
            Body::Command { action, position } => self.obey(action, position),
            Body::Take {} => self.hear_take(id, from),
            Body::Queue { re, songs } => self.hear_queue(id, from, re, songs),
            Body::Got { queue } => self.hear_got(&from, queue, now),
            Body::Playing { queue } => self.hear_playing(&from, queue, now),
            Body::Paused { queue } => {
                let moved = &mut self.devices.moved;
                moved.retain(|moved| moved.id != queue || moved.device != from);
                Task::none()
            }
            Body::Failed { re, reason } => self.say_failure(&from, &re, reason, now),
        }
    }

    /// Says no to the message `id` from `device`.
    fn refuse(&mut self, device: &str, id: String, reason: Reason) -> Task<Message> {
        self.devices.send(device, Body::Failed { re: id, reason });
        Task::none()
    }

    /// Another device asks for the queue here.
    fn hear_take(&mut self, id: String, from: String) -> Task<Message> {
        match self.queue_here() {
            Ok(songs) => {
                let re = Some(id);
                self.devices.send(&from, Body::Queue { re, songs });
                Task::none()
            }
            Err(reason) => self.refuse(&from, id, reason),
        }
    }

    /// A queue came, asked for or sent from the other device.
    fn hear_queue(
        &mut self,
        id: String,
        from: String,
        re: Option<String>,
        songs: Songs,
    ) -> Task<Message> {
        // A late answer can't start music that nobody waits for.
        let is_answer =
            |asked: &Asked| asked.here && asked.device == from && Some(&asked.id) == re.as_ref();
        let is_answer = self.devices.asked.as_ref().is_some_and(is_answer);
        if songs.song().is_none() || re.is_some() && !is_answer {
            return Task::none();
        }
        if is_answer {
            self.devices.asked = None;
        }
        if self.together.is_guest() {
            return self.refuse(&from, id, Reason::Busy);
        }
        self.play_moved(id, from, songs)
    }

    /// The queue sent there loads.
    fn hear_got(&mut self, from: &str, queue: String, now: Instant) -> Task<Message> {
        let asked = self.devices.asked.as_mut();
        let is_mine = |asked: &&mut Asked| asked.id == queue && asked.device == from;
        let Some(asked) = asked.filter(is_mine) else {
            return Task::none();
        };
        asked.accepted = true;
        no_answer(queue, MOVING.saturating_sub(now.duration_since(asked.when)))
    }

    /// The queue sent there started: this one pauses if it plays one of its songs.
    fn hear_playing(&mut self, from: &str, queue: String, now: Instant) -> Task<Message> {
        let devices = &mut self.devices;
        let is_mine = |asked: &mut Asked| asked.id == queue && asked.device == from;
        devices.asked.take_if(is_mine);
        // Only the first time: someone may have pressed play since.
        let moved = match devices.sent(&queue, from, now) {
            Some(SentKind::Queue(songs)) => std::mem::take(songs),
            _ => Vec::new(),
        };
        devices.send(from, Body::Paused { queue });
        match self.player.song() {
            Some(song) if moved.contains(&song.video_id) => self.set_playing(false),
            _ => Task::none(),
        }
    }

    /// `device` couldn't do what the message `re` says.
    fn say_failure(
        &mut self,
        device: &str,
        re: &str,
        reason: Reason,
        now: Instant,
    ) -> Task<Message> {
        let devices = &mut self.devices;
        let (is_command, is_queue) = match devices.sent(re, device, now) {
            Some(kind) => (
                matches!(kind, SentKind::Command),
                matches!(kind, SentKind::Queue(_)),
            ),
            None => return Task::none(),
        };
        let asked = devices.asked.take_if(|asked| asked.id == re).is_some();
        let name = devices.name(device);
        let problem = match reason {
            Reason::Busy if asked || is_command => {
                format!("{name} is in Listen Together, which controls its music.")
            }
            Reason::Local if asked => format!("That song is a file on {name}."),
            Reason::Empty if asked => format!("{name} isn't playing anything."),
            Reason::Start if is_queue => {
                format!("The music didn't move. {name} couldn't start the song.")
            }
            _ => return Task::none(),
        };
        self.notify(&problem)
    }

    fn obey(&mut self, action: Action, position: Option<f64>) -> Task<Message> {
        if self.player.song().is_none() {
            return Task::none();
        }
        match action {
            Action::Play => self.set_playing(true),
            Action::Pause => self.set_playing(false),
            Action::Next if self.player.has_next() => self.update(Message::Next),
            Action::Next => Task::none(),
            Action::Previous => self.update(Message::Previous),
            Action::Seek => match position.filter(|position| position.is_finite()) {
                Some(position) if !self.player.starting && self.player.duration > 0.0 => {
                    let position = position.clamp(0.0, self.player.duration);
                    self.update(Message::SeekTo(position))
                }
                _ => Task::none(),
            },
        }
    }

    fn set_playing(&mut self, play: bool) -> Task<Message> {
        if self.player.starting {
            self.player.starts_paused = !play;
            Task::none()
        } else if (self.player.state == PlayState::Playing) != play {
            self.update(Message::TogglePlay)
        } else {
            Task::none()
        }
    }

    /// Plays the queue `id` of another device. That one goes on until its
    /// song plays here.
    fn play_moved(&mut self, id: String, from: String, songs: Songs) -> Task<Message> {
        let Some(song) = songs.song().map(|song| song.id.clone()) else {
            return Task::none();
        };
        let queue = id.clone();
        self.devices.send(&from, Body::Got { queue });
        let start = self.play_songs(songs);
        self.devices.incoming = Some(Incoming {
            id,
            from,
            song,
            when: Instant::now(),
            since: None,
        });
        start
    }

    /// Plays a queue from another device, from where it was there.
    pub(crate) fn play_songs(&mut self, queue: Songs) -> Task<Message> {
        // It's new here, even if this device played the same song before.
        let sessions = &mut self.devices.sessions;
        (sessions.recorded, sessions.played, sessions.before) = (None, None, None);
        let songs: Vec<SongItem> = queue.songs.into_iter().map(Into::into).collect();
        // Persistent Play/Pause would load it paused, as the song before was.
        if self.player.state == PlayState::Paused
            && let Some(player) = &self.services.player
        {
            player.stop();
        }
        self.player.queue.set(&songs, queue.index);
        self.player.queue.is_shuffle_on = queue.shuffle;
        self.player.queue.is_repeat_on = queue.repeat;
        let start = self.start();
        self.player.resume_at = Some(queue.position).filter(|at| at.is_finite() && *at > 0.0);
        start
    }

    /// Where the song is. The player still has the one before as it loads.
    fn position_here(&self) -> f64 {
        if self.player.starting {
            self.player.resume_at.unwrap_or_default()
        } else {
            self.player.position
        }
    }

    /// Whether it plays, or will once it has loaded.
    fn is_playing_here(&self) -> bool {
        let player = &self.player;
        player.song().is_some()
            && if player.starting {
                !player.starts_paused
            } else {
                player.state == PlayState::Playing
            }
    }

    /// After every message: tells the others what changed here, and moves
    /// the bar.
    pub(crate) fn follow_devices(&mut self) -> Task<Message> {
        let now = Instant::now();
        let live = self.sync.live().map(|(_, code)| code);
        let read = if live == self.devices.code.as_ref() {
            Task::none()
        } else {
            let code = live.cloned();
            self.devices.use_code(code);
            self.read_session()
        };
        let late = self.confirm(now);
        self.devices.confirm_moved(now);
        self.tell(now);
        let recorded = self.record(now, false);

        Task::batch([read, late, recorded])
    }

    /// Tells the device a queue came from once its song plays here: only
    /// then does that one pause. It goes on if the song fails here, or takes
    /// too long and pauses. Then only a person can start it again.
    pub(crate) fn confirm(&mut self, now: Instant) -> Task<Message> {
        let Some(incoming) = &mut self.devices.incoming else {
            return Task::none();
        };
        let player = &self.player;
        let is_idle = (self.services.player.as_ref()).is_some_and(|player| player.is_idle());
        let is_song = |song: &SongItem| song.video_id == incoming.song;
        if !player.song().is_some_and(is_song) {
            self.devices.incoming = None;
        } else if player.error.is_some() {
            return self.stop_move();
        } else if now.duration_since(incoming.when) >= START {
            let late = self.end_move("It couldn't start here in time.");
            return Task::batch([self.set_playing(false), late]);
        } else if is_settling(player, is_idle) {
            incoming.since = None;
        } else if now.duration_since(*incoming.since.get_or_insert(now)) >= STARTED
            // A lost connection may be back in time.
            && self.devices.connection.is_some()
            && let Some(Incoming { id, from, .. }) = self.devices.incoming.take()
        {
            self.devices.moved.push(Moved {
                id,
                device: from,
                when: now,
                told: None,
            });
        }
        Task::none()
    }

    /// The song moving here failed or ended. It stops, and a stream still on
    /// its way is dropped.
    pub(crate) fn stop_move(&mut self) -> Task<Message> {
        if let Some(player) = &self.services.player {
            player.stop();
        }
        self.player.request += 1;
        self.player.starting = false;
        self.read_player();
        self.end_move("The song couldn't play here.")
    }

    fn end_move(&mut self, problem: &str) -> Task<Message> {
        let Some(incoming) = self.devices.incoming.take() else {
            return Task::none();
        };
        let (re, reason) = (incoming.id, Reason::Start);
        self.devices
            .send(&incoming.from, Body::Failed { re, reason });
        let name = self.devices.name(&incoming.from);
        self.notify(&format!(
            "The music didn't move. {problem} {name} still has it."
        ))
    }

    /// Records what plays here when the song changes, when it stops, and at
    /// times while it plays. A song that's still paused isn't recorded again.
    /// `leaving` records it anyway if it plays, or if anything changed.
    fn record(&mut self, now: Instant, leaving: bool) -> Task<Message> {
        if !self.can_record() {
            return Task::none();
        }
        let playing = self.is_playing_here();
        let player = &self.player;
        let Some(song) = player.song().map(|song| song.video_id.as_str()) else {
            return Task::none();
        };
        let sessions = &mut self.devices.sessions;
        // A restored song that hasn't played doesn't count.
        if !sessions.has_played(player, song) {
            return Task::none();
        }
        let is_new = sessions.note(song, playing);
        if !is_new && !leaving && !(playing && sessions.is_due(now)) {
            return Task::none();
        }
        let Ok(queue) = self.queue_here() else {
            return Task::none();
        };
        self.save_queue(queue, playing, now)
    }

    /// Synced, not taking music from another device, and nothing refuses it.
    fn can_record(&self) -> bool {
        self.devices.code.is_some() && !self.devices.is_arriving() && self.refusal().is_none()
    }

    /// Keeps `queue` as what plays here, unless it's paused and already kept.
    fn save_queue(&mut self, queue: Songs, playing: bool, now: Instant) -> Task<Message> {
        let sessions = &mut self.devices.sessions;
        let is_recorded =
            (sessions.recorded.as_ref()).is_some_and(|(recorded, _)| same_place(recorded, &queue));
        if !playing && is_recorded {
            return Task::none();
        }
        sessions.recorded = Some((queue.clone(), now));
        // An answer tells them apart by their `at`.
        let known = sessions.last.iter().chain(&sessions.unsaved);
        let at = saved_session::after(known, to_millis(SystemTime::now()));
        sessions.unsaved = Some(SavedSession::new(at, self.devices.me.clone(), queue));
        Task::future(async {
            tokio::time::sleep(SETTLE).await;
            Message::Devices(Msg::SaveSession)
        })
    }

    fn read_session(&mut self) -> Task<Message> {
        self.devices.sessions.must_read = true;
        self.sync_session()
    }

    /// Reads the session if it must, and saves this device's if Woof Cloud
    /// doesn't have it. After a failure, the next call tries again.
    fn sync_session(&mut self) -> Task<Message> {
        let sessions = &mut self.devices.sessions;
        let Some(code) = self.devices.code.clone() else {
            return Task::none();
        };
        if sessions.syncing || !sessions.must_read && sessions.unsaved.is_none() {
            return Task::none();
        }
        sessions.syncing = true;
        sessions.must_read = false;
        let (cloud, mine) = (self.sync.cloud(), sessions.unsaved.clone());
        Task::future(async move {
            let synced = saved_session::sync(&cloud, &code, mine.as_ref()).await;
            let synced = synced.map(|session| session.map(Box::new));
            let at = mine.map(|mine| mine.at);
            Message::Devices(Msg::SessionSynced(code, at, synced))
        })
    }

    fn session_synced(
        &mut self,
        code: SyncCode,
        at: Option<i64>,
        result: Result<Option<Box<SavedSession>>, SyncError>,
    ) -> Task<Message> {
        if self.devices.code.as_ref() != Some(&code) {
            return Task::none();
        }
        let sessions = &mut self.devices.sessions;
        sessions.syncing = false;
        sessions.last = match result {
            Ok(session) => session.map(|session| *session),
            // The next call tries again.
            Err(SyncError::NoAnswer | SyncError::Busy) => return Task::none(),
            Err(SyncError::UnknownCode) => {
                self.sync.stop();
                return self.sync.save();
            }
            Err(error) => {
                // This one can't be saved.
                log::warn!("The saved session didn't sync: {error}");
                None
            }
        };
        // There may be a newer one by now.
        (sessions.unsaved).take_if(|mine| Some(mine.at) == at);
        let song = sessions.last.as_ref().and_then(|last| last.queue.song());
        let cover = song.and_then(|song| song.thumbnail.clone());
        Task::batch([self.fetch_covers(cover), self.sync_session()])
    }

    /// The saved session, while its device isn't connected and nothing plays
    /// here.
    pub(crate) fn offer(&self, now: Instant) -> Option<&SavedSession> {
        let devices = &self.devices;
        let last = devices.sessions.last.as_ref()?;
        let mine = devices.sessions.unsaved.as_ref();
        let time = to_millis(SystemTime::now());
        let fits = now >= devices.offers_from
            && !self.is_playing_here()
            && !devices.is_moving()
            && devices.active(now).is_none()
            && devices.other(&last.device.id).is_none()
            && !mine.is_some_and(|mine| mine.replaces(Some(last), time))
            && last.at != self.settings.prefs.hidden_session
            && last.is_offered(&devices.me.id, time);
        fits.then_some(last)
    }

    /// The app, the network or the computer is back: it connects at once, or
    /// checks its connection, and reads the session.
    pub(crate) fn check_connection(&mut self) -> Task<Message> {
        if self.devices.code.is_some() {
            CONNECT_NOW.notify_one();
        }
        self.read_session()
    }

    fn tell(&mut self, now: Instant) {
        let Some(outbox) = &self.devices.connection else {
            return;
        };
        let player = &self.player;
        // Incognito stays on this device.
        let song = (player.song()).filter(|_| !self.settings.prefs.is_incognito);
        let playing = song.is_some() && self.is_playing_here();
        let position = song.map_or(0.0, |_| self.position_here());
        let duration = song.map_or(0.0, |song| match player.duration {
            duration if duration > 0.0 && !player.starting => duration,
            _ => song.duration as f64,
        });
        let state = (song, playing, position, duration);
        if (self.devices.told.as_ref()).is_some_and(|told| is_told(told, now, state)) {
            return;
        }
        let state = State {
            device: self.devices.me.clone(),
            song: song.map(Song::from),
            playing,
            position,
            duration,
        };
        outbox.send(None, Body::State(state.clone()));
        self.devices.told = Some((state, now));
    }

    /// Saves what plays and says goodbye to the other devices, then closes
    /// the window.
    pub(crate) fn close_window(&mut self, id: window::Id) -> Task<Message> {
        let _ = self.record(Instant::now(), true);
        let unsaved = self.devices.sessions.unsaved.take();
        let last = unsaved.zip(self.devices.code.clone());
        let said = self.devices.leave();
        if last.is_none() && !said {
            return window::close(id);
        }
        // What was saved is where it stops.
        if let Some(player) = &self.services.player {
            player.set_paused(true);
        }
        let cloud = self.sync.cloud();
        let left = async move {
            let save = async {
                if let Some((session, code)) = last {
                    let save = saved_session::sync(&cloud, &code, Some(&session));
                    let _ = tokio::time::timeout(LAST_SAVE, save).await;
                }
            };
            tokio::join!(save, tokio::time::sleep(LEAVE));
        };
        Task::future(left).then(move |()| window::close(id))
    }

    /// The Devices card: this computer and the others, what each plays, and
    /// where to move the music.
    pub(crate) fn devices_card(&self) -> Element<'_, Message> {
        let devices = &self.devices;
        let heading = container(text("Devices").size(18).font(theme::weight(Weight::Bold)))
            .padding(Padding::from([8, 8]).top(10));
        let card = column![heading].padding(song_menu::PAD);
        if self.sync.live().is_none() {
            return set_up_sync(card);
        }
        if devices.connection.is_none() {
            return card.push(note("Connecting to your other devices…")).into();
        }

        let player = &self.player;
        let playing = player.state == PlayState::Playing && player.song().is_some();
        let active = devices.active(Instant::now()).filter(|_| !playing);
        let asked = devices.asked.as_ref();
        let to_here = devices.is_arriving() || asked.is_some_and(|asked| asked.here);
        let here = (player.song()).map(|song| (song.title.as_str(), playing));
        let mut list = card.push(self.device_row(
            &devices.me,
            "This computer",
            here,
            playing,
            to_here,
            active.map(|state| Msg::PlayHere(state.device.id.clone())),
        ));
        for other in &devices.others {
            list = list.push(self.other_row(other, active, asked, here.is_some()));
        }
        if devices.others.is_empty() {
            list = list.push(note(
                "Open WoofMusic on another device with the same sync code to see it here.",
            ));
        }
        // The last music of a device that isn't connected, which can go on here.
        if let Some(offer) = self.offer(Instant::now()) {
            list = self.offer_rows(list, offer);
        }
        list.into()
    }

    /// Another connected device: what it plays, and Play On to move the music there.
    fn other_row<'a>(
        &self,
        other: &'a Other,
        active: Option<&State>,
        asked: Option<&Asked>,
        has_song: bool,
    ) -> Element<'a, Message> {
        let state = &other.state;
        let is_active = active.is_some_and(|active| active.device.id == state.device.id);
        let song = state.song.as_ref();
        self.device_row(
            &state.device,
            "Nothing playing",
            song.map(|song| (song.title.as_str(), state.playing)),
            is_active,
            asked.is_some_and(|asked| !asked.here && asked.device == state.device.id),
            (has_song && !is_active).then(|| Msg::PlayOn(state.device.id.clone())),
        )
    }

    /// The saved music of a device that isn't connected, with Hide.
    fn offer_rows<'a>(
        &self,
        list: Column<'a, Message>,
        offer: &SavedSession,
    ) -> Column<'a, Message> {
        let line = (offer.queue.song()).map(|song| format!("Last played: {}", song.title));
        list.push(self.device_row(
            &offer.device,
            line.unwrap_or_else(|| "Nothing playing".to_owned()),
            None,
            false,
            false,
            Some(Msg::PlaySession),
        ))
        .push(
            row![
                note("Not connected now. Choose it to go on with its music here.")
                    .width(Length::Fill),
                ui::pill_button("Hide", Message::Devices(Msg::HideSession)),
            ]
            .align_y(Alignment::Center)
            .padding(Padding::ZERO.right(8)),
        )
    }

    /// `choose` moves the music to the device. `song` has its title, and
    /// whether it plays.
    fn device_row<'a>(
        &self,
        device: &Device,
        idle: impl Into<String>,
        song: Option<(&str, bool)>,
        active: bool,
        moving: bool,
        choose: Option<Msg>,
    ) -> Element<'a, Message> {
        const MARK: f32 = 18.0;
        let width = Popover::Devices.width() - 2.0 * song_menu::PAD - 24.0 - 24.0 - MARK - 24.0;
        let line = match song {
            _ if moving => "Moving the music here…".to_owned(),
            Some((title, true)) => title.to_owned(),
            Some((title, false)) => format!("Paused: {title}"),
            None => idle.into(),
        };
        let tint = if active || moving {
            theme::accent_text()
        } else {
            theme::text()
        };
        let mark: Element<'a, Message> = if active {
            ui::icon(song_menu::icons::CHECK, MARK)
                .style(move |_, _| svg::Style { color: Some(tint) })
                .into()
        } else {
            Space::new().width(MARK).into()
        };
        let choose = choose.filter(|_| !self.devices.is_moving());
        button(
            row![
                ui::icon(kind_icon(device.kind), 24.0)
                    .style(move |_, _| svg::Style { color: Some(tint) }),
                column![
                    text(ui::fit(&device.name, width, 15.0))
                        .size(15)
                        .font(theme::weight(Weight::Semibold))
                        .color(tint)
                        .wrapping(text::Wrapping::None),
                    text(ui::fit(&line, width, 13.0))
                        .size(13)
                        .color(theme::secondary())
                        .wrapping(text::Wrapping::None),
                ]
                .spacing(2)
                .width(Length::Fill),
                mark,
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding([8, 12])
        .on_press_maybe(choose.map(Message::Devices))
        .style(|_, status| row_style(status, song_menu::RADIUS - song_menu::PAD))
        .into()
    }
}

/// Opens the Devices card.
pub fn devices_button<'a>(size: f32) -> Element<'a, Message> {
    let open = Message::Popover(Some(Popover::Devices));
    let face = crate::transport_button(icons::DEVICES, size, Some(open));
    downloads::downloads::hint(face, "Devices".to_owned())
}

fn kind_icon(kind: Kind) -> &'static [u8] {
    match kind {
        Kind::Phone => icons::PHONE,
        Kind::Computer => icons::COMPUTER,
    }
}

fn row_style(status: button::Status, radius: f32) -> button::Style {
    button::Style {
        background: matches!(status, button::Status::Hovered | button::Status::Pressed)
            .then(|| Background::Color(theme::hover())),
        border: Border::default().rounded(radius),
        text_color: theme::text(),
        ..button::Style::default()
    }
}

/// Own drawings (see `shell::icons`).
pub mod icons {
    /// `macbook.and.iphone`.
    pub const DEVICES: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 16H4.8V7.4A1.9 1.9 0 0 1 6.700 5.500H17a1.900 1.900 0 0 1 1.900 1.900M2.500 19.500H12"/><rect x="15.500" y="10.500" width="6" height="9" rx="1.600"/></g></svg>"##;
    /// `iphone`.
    pub const PHONE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="7" y="3" width="10" height="18" rx="2.500"/><path d="M11 17.800h2"/></g></svg>"##;
    /// `laptopcomputer`.
    pub const COMPUTER: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="4.500" y="5" width="15" height="10.500" rx="1.900"/><path d="M2.500 19h19"/></g></svg>"##;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str) -> Device {
        let id = id.to_owned();
        let (name, kind) = (format!("Woof {id}"), Kind::Phone);
        Device { id, name, kind }
    }

    fn state(id: &str, song: Option<&str>, playing: bool) -> State {
        let song = song.map(|id| {
            Song::from(&SongItem {
                video_id: id.to_owned(),
                ..SongItem::default()
            })
        });
        State {
            device: device(id),
            song,
            playing,
            position: 0.0,
            duration: 100.0,
        }
    }

    #[test]
    fn the_bar_shows_what_plays_then_what_paused_last_for_five_minutes() {
        let code = SyncCode::parse("7KQ2-M9XD-4FHT-0WCB").unwrap();
        let mut devices = Devices::new(None);
        devices.me = device("me");
        devices.code = Some(code);
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let shown = |devices: &Devices, now| {
            let active = devices.active(now);
            active.map(|state| state.device.id.clone())
        };
        devices.set(state("a", Some("1"), true), at(0));
        // Nothing can be controlled without a connection.
        assert_eq!(shown(&devices, at(0)), None);
        devices.connection = Some(Outbox::new("me").0);
        // One that was paused all along isn't shown.
        devices.set(state("b", Some("2"), false), at(1));
        assert_eq!(shown(&devices, at(1)).as_deref(), Some("a"));
        devices.set(state("b", Some("2"), true), at(2));
        // "a" plays on, but "b" started last.
        devices.set(state("a", Some("1"), true), at(3));
        assert_eq!(shown(&devices, at(3)).as_deref(), Some("b"));
        devices.greet(device("b"), at(3));
        assert_eq!(shown(&devices, at(3)).as_deref(), Some("b"));
        devices.set(state("a", Some("1"), false), at(3));
        assert_eq!(shown(&devices, at(3)).as_deref(), Some("b"));
        devices.set(state("b", Some("2"), false), at(4));
        devices.set(state("b", Some("2"), false), at(20));
        assert_eq!(shown(&devices, at(303)).as_deref(), Some("b"));
        assert_eq!(shown(&devices, at(304)), None);
        devices.set(state("b", None, false), at(21));
        assert_eq!(shown(&devices, at(22)).as_deref(), Some("a"));

        devices.others[0].heard = at(10);
        devices.drop_gone(at(50));
        assert_eq!(devices.others.len(), 2);
        devices.drop_gone(at(51));
        assert_eq!(devices.others.len(), 1);
    }
}
