//! Listen Together (`Trop/ListenTogether/ListenTogether.swift`,
//! `ListenTogetherView.swift`): several people hear the same song at the same
//! moment. Each computer streams the music itself; a metroserver relays only
//! what the host does (song, play, pause, seek, queue). Rooms are compatible
//! with Metrolist's, on the same server.
//!
//! - Host: every half second the player is compared with what the room was
//!   last told, and the difference is sent.
//! - Guest: the room's messages drive the player, and the server's drift
//!   reports pull it back when it runs ahead or behind.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::design::focus::button;
use iced::font::Weight;
use iced::widget::{Space, container, row, stack, svg, text, text_input};
use iced::{Alignment, Background, Border, Color, Element, Font, Length, Subscription, Task};
use serde_json::Value;
use swiftytube::networking::inner_tube_client::BrowseArgs;
use trop::downloads::download_covers::LocalSong;
use trop::network::models::yt_item::{SongItem, YTArtist};
use trop::settings::settings_store::SettingsStore;
use trop::together::protocol::{self as p, kind};
use trop::together::{self as lt, Event, Outbox};

use crate::services::Services;
use crate::{Message, theme, ui};

const FEATURES: [&str; 7] = [
    "drift_report",
    "origin_tag",
    "server_restarting",
    "suggestion_ack",
    "replace_queue",
    "host_sequence",
    "track_revision",
];
/// The most queue entries sent to the room; metroserver caps it too.
const MAX_QUEUE: usize = 100;
/// A position jump bigger than this, between two ticks, is a seek.
const SEEK_THRESHOLD: f64 = 2.0;
/// Guests further than this from the room jump back into place.
const MAX_DRIFT_MS: i64 = 400;
/// metroserver users have only a name (at most 50 bytes), so WoofMusic adds
/// its YouTube channel ID to it: "Name \u{2063}UC…". Other WoofMusic apps
/// show that channel's picture; Metrolist shows the name with the code.
const CHANNEL_TAG: &str = " \u{2063}";
const MAX_NAME_BYTES: usize = 50;
/// The longest pause a "server restarting" message can ask for, seconds.
const MAX_RESTART_WAIT: u64 = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Idle,
    Connecting,
    WaitingForApproval,
    InRoom,
    /// The connection dropped; trying to get back into the same room.
    Reconnecting,
}

#[derive(Debug, Clone)]
pub enum Request {
    Create,
    Join(String),
    Reconnect(String),
}

/// What the player is doing, read for each tick (Swift `NowPlaying`).
#[derive(Default)]
pub struct Playback {
    pub song: Option<SongItem>,
    pub playing: bool,
    pub position: f64,
    pub duration: f64,
    pub loading: bool,
    /// The songs after the current one, in play order.
    pub upcoming: Vec<SongItem>,
    /// The song this app's own crossfade is fading into.
    pub mixing_into: Option<String>,
}

impl Playback {
    fn video_id(&self) -> Option<&str> {
        self.song.as_ref().map(|song| song.video_id.as_str())
    }

    /// The upcoming songs a room gets. The others don't have the files of the
    /// songs added from this computer.
    fn shared(&self) -> Vec<&SongItem> {
        let upcoming = self.upcoming.iter().take(MAX_QUEUE);
        upcoming
            .filter(|song| !LocalSong::is_local(&song.video_id))
            .collect()
    }
}

/// What the room asks of the player; the app does it.
#[derive(Debug, Clone)]
pub enum Effect {
    /// Plays the first song (paused until the room says play), then the rest.
    Load(Vec<SongItem>),
    /// The queue from the current song on, without reloading it.
    SetQueue(Vec<SongItem>),
    Seek(f64),
    Paused(bool),
    EnqueueNext(Box<SongItem>),
}

/// What `update` reads from the app, copied so the room can change meanwhile.
pub struct Cx {
    pub services: Arc<Services>,
    pub server_url: String,
    pub username: String,
    /// The signed-in account's name.
    pub account: Option<String>,
    pub np: Playback,
}

impl Cx {
    /// The name the room sees: the one typed, else the account's.
    fn username(&self) -> String {
        let name = self.username.trim();
        if !name.is_empty() {
            return name.to_owned();
        }
        match &self.account {
            Some(name) if !name.is_empty() && name != "Guest" => name.clone(),
            _ => "WoofMusic listener".to_owned(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    Code(String),
    /// Settings the app saves: the name and the server.
    Name(String),
    Server(String),
    UseDefaultServer,
    Create,
    Join,
    /// The account's channel arrived (or not); the request with this number
    /// can start.
    Begin(u32, Option<String>, Request),
    Leave,
    Approve(String),
    Reject(String),
    ApproveSuggestion(String),
    RejectSuggestion(String),
    Kick(String),
    MakeHost(String),
    Suggest(Box<SongItem>),
    CopyCode,
    /// An event of connection number `.0`.
    Event(u64, Event),
    Tick,
    /// Reconnect attempt number `.0` is due.
    Retry(u64),
    /// A member's channel picture.
    Picture(String, Option<String>),
}

pub struct Room {
    pub status: Status,
    code: String,
    room_code: Option<String>,
    my_user_id: Option<String>,
    host_id: Option<String>,
    users: Vec<p::User>,
    /// Host only: people waiting to be let in (ID, name).
    join_requests: Vec<p::Pair>,
    /// Host only: songs guests asked for.
    suggestions: Vec<p::Suggestion>,
    /// The last thing worth telling the user: an error, a refusal, a kick.
    notice: Option<String>,
    copied: bool,

    outbox: Option<Outbox>,
    /// Counts connections, so events of a closed one are dropped.
    connection: u64,
    /// Counts reconnect timers, so a cancelled one does nothing.
    retry: u64,
    pending: Option<Request>,
    session_token: Option<String>,
    reconnect_attempts: u32,
    leaving: bool,

    /// Server clock minus this computer's, in ms, from the pings.
    clock_offset: i64,
    ping_sequence: u64,
    last_ping: Option<Instant>,

    // Host: what the room was last told.
    host_sequence: u64,
    sent_track_id: Option<String>,
    sent_playing: bool,
    sent_queue_ids: Vec<String>,
    last_position: Option<(f64, Instant)>,

    // Guest: the track the room is on, until this computer has loaded it.
    awaiting_buffer: Option<(String, u64)>,
    last_drift_fix: Option<Instant>,
    /// The room's song change, held back while this app's own crossfade
    /// fades into that song: loading it would cut the mix.
    pending_load: Option<(p::Track, Vec<p::Track>, u64)>,

    /// Members' pictures by YouTube channel ID; `None` while asked.
    pictures: HashMap<String, Option<String>>,
    my_channel_id: Option<String>,
    /// Counts rooms started, joined and left, so a late start is dropped.
    requests: u32,
}

impl Default for Room {
    fn default() -> Self {
        let mut room = Self {
            status: Status::Idle,
            code: String::new(),
            room_code: None,
            my_user_id: None,
            host_id: None,
            users: Vec::new(),
            join_requests: Vec::new(),
            suggestions: Vec::new(),
            notice: None,
            copied: false,
            outbox: None,
            connection: 0,
            retry: 0,
            pending: None,
            session_token: None,
            reconnect_attempts: 0,
            leaving: false,
            clock_offset: 0,
            ping_sequence: 0,
            last_ping: None,
            host_sequence: 0,
            sent_track_id: None,
            sent_playing: false,
            sent_queue_ids: Vec::new(),
            last_position: None,
            awaiting_buffer: None,
            last_drift_fix: None,
            pending_load: None,
            pictures: HashMap::new(),
            my_channel_id: None,
            requests: 0,
        };
        room.dev_demo();
        room
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// The name to show, and the YouTube channel a WoofMusic member added to it.
pub fn split(username: &str) -> (&str, Option<&str>) {
    match username.rsplit_once(CHANNEL_TAG) {
        Some((name, id)) if id.len() == 24 && id.starts_with("UC") => (name, Some(id)),
        _ => (username, None),
    }
}

/// `name` with the channel tag, cut so the whole fits metroserver's 50 bytes.
fn tagged(name: &str, channel: Option<&str>) -> String {
    let suffix = channel.map_or(String::new(), |channel| format!("{CHANNEL_TAG}{channel}"));
    let mut name = name.to_owned();
    while !name.is_empty() && name.len() + suffix.len() > MAX_NAME_BYTES {
        name.pop();
    }
    name + &suffix
}

fn track_for(song: &SongItem, duration: f64) -> p::Track {
    let seconds = if duration > 0.0 {
        duration
    } else {
        song.duration as f64
    };
    p::Track {
        id: song.video_id.clone(),
        title: song.title.clone(),
        artist: ui::artists(&song.artists),
        album: song.album.clone().unwrap_or_default(),
        duration: (seconds * 1000.0) as i64,
        thumbnail: song.thumbnail_url.clone().unwrap_or_default(),
        suggested_by: String::new(),
    }
}

fn song_for(track: &p::Track) -> SongItem {
    SongItem {
        video_id: track.id.clone(),
        title: track.title.clone(),
        artists: if track.artist.is_empty() {
            Vec::new()
        } else {
            vec![YTArtist {
                name: track.artist.clone(),
                id: None,
            }]
        },
        album: (!track.album.is_empty()).then(|| track.album.clone()),
        duration: track.duration / 1000,
        thumbnail_url: (!track.thumbnail.is_empty()).then(|| track.thumbnail.clone()),
        ..SongItem::default()
    }
}

/// Every value stored under `key` anywhere in a JSON tree, outermost first.
fn values<'a>(key: &str, json: &'a Value, found: &mut Vec<&'a Value>) {
    match json {
        Value::Object(map) => {
            if let Some(value) = map.get(key) {
                found.push(value);
            }
            for value in map.values() {
                values(key, value, found);
            }
        }
        Value::Array(list) => list.iter().for_each(|value| values(key, value, found)),
        _ => {}
    }
}

/// This account's channel, from the "Your channel" link of the account menu.
async fn channel_id(services: Arc<Services>) -> Option<String> {
    let menu = services.client.account_menu(None, None, None).await.ok()?;
    let menu = Value::Object(menu.into_iter().collect());
    let mut found = Vec::new();
    values("browseId", &menu, &mut found);
    found
        .into_iter()
        .filter_map(Value::as_str)
        .find(|id| id.len() == 24 && id.starts_with("UC"))
        .map(str::to_owned)
}

/// The channel page's avatar (`foregroundThumbnail`), else its header image.
async fn channel_picture(services: Arc<Services>, channel: String) -> Option<String> {
    let page = services
        .client
        .browse(BrowseArgs {
            browse_id: Some(channel),
            ..BrowseArgs::default()
        })
        .await
        .ok()?;
    let header = page.get("header")?;
    let mut found = Vec::new();
    values("foregroundThumbnail", header, &mut found);
    if found.is_empty() {
        values("thumbnail", header, &mut found);
    }
    let mut thumbnails = Vec::new();
    values("thumbnails", found.first()?, &mut thumbnails);
    thumbnails
        .first()?
        .as_array()?
        .last()?
        .get("url")?
        .as_str()
        .map(str::to_owned)
}

impl Room {
    pub fn is_in_room(&self) -> bool {
        self.room_code.is_some()
    }

    pub fn is_host(&self) -> bool {
        self.is_in_room() && self.host_id.is_some() && self.host_id == self.my_user_id
    }

    /// While a guest, the room drives playback and AutoMix stays off.
    pub fn is_guest(&self) -> bool {
        self.is_in_room() && !self.is_host()
    }

    /// A guest plays what the room plays, so its own AutoMix stays off; a mix
    /// already fading still runs to its end (nothing else would end it).
    pub fn blocks_transitions(&self, mixing: bool) -> bool {
        self.is_guest() && !mixing
    }

    pub fn room_code(&self) -> Option<&str> {
        self.room_code.as_deref()
    }

    /// A guest's player loads the room's song paused: the room says when to play.
    pub fn holds(&self, video_id: &str) -> bool {
        self.awaiting_buffer
            .as_ref()
            .is_some_and(|(id, _)| id == video_id)
    }

    fn send(&self, kind: &str, payload: &[u8]) {
        if let Some(outbox) = &self.outbox {
            outbox.send(kind, payload);
        }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        if self.outbox.is_none() {
            return Subscription::none();
        }
        iced::time::every(Duration::from_millis(500)).map(|_| Message::Together(Msg::Tick))
    }

    /// `Name`, `Server` and `UseDefaultServer` are the app's: they change settings.
    pub fn update(&mut self, message: Msg, cx: &Cx) -> (Task<Message>, Vec<Effect>) {
        match message {
            message @ (Msg::Code(..)
            | Msg::Name(..)
            | Msg::Server(..)
            | Msg::UseDefaultServer
            | Msg::Create
            | Msg::Join
            | Msg::Begin(..)
            | Msg::Leave
            | Msg::Approve(..)
            | Msg::Reject(..)
            | Msg::ApproveSuggestion(..)) => self.update_code(message, cx),
            message @ (Msg::RejectSuggestion(..)
            | Msg::Kick(..)
            | Msg::MakeHost(..)
            | Msg::Suggest(..)
            | Msg::CopyCode) => self.update_reject_suggestion(message),
            Msg::Event(connection, event) => self.update_event(connection, event, cx),
            message @ (Msg::Tick | Msg::Retry(..) | Msg::Picture(..)) => {
                self.update_tick(message, cx)
            }
        }
    }

    fn update_code(&mut self, message: Msg, cx: &Cx) -> (Task<Message>, Vec<Effect>) {
        let effects = Vec::new();
        let task = match message {
            Msg::Code(code) => {
                self.code = code;
                Task::none()
            }
            Msg::Name(_) | Msg::Server(_) | Msg::UseDefaultServer => Task::none(),
            Msg::Create => self.begin(Request::Create, cx),
            Msg::Join => {
                let code = self.code.trim().to_uppercase();
                if code.is_empty() {
                    return (Task::none(), effects);
                }
                self.begin(Request::Join(code), cx)
            }
            Msg::Begin(number, ..) if number != self.requests => Task::none(),
            Msg::Begin(_, channel, request) => {
                if channel.is_some() {
                    self.my_channel_id = channel;
                }
                self.start(request, cx)
            }
            Msg::Leave => {
                self.leaving = true;
                self.requests += 1;
                if self.is_in_room() {
                    self.send(kind::LEAVE_ROOM, &[]);
                }
                self.shut_down();
                self.reset_room();
                self.status = Status::Idle;
                Task::none()
            }
            Msg::Approve(id) => {
                self.send(kind::APPROVE_JOIN, &p::two_strings(&id, ""));
                self.join_requests.retain(|r| r.0 != id);
                Task::none()
            }
            Msg::Reject(id) => {
                self.send(kind::REJECT_JOIN, &p::two_strings(&id, ""));
                self.join_requests.retain(|r| r.0 != id);
                Task::none()
            }
            Msg::ApproveSuggestion(id) => {
                self.send(kind::APPROVE_SUGGESTION, &p::two_strings(&id, ""));
                self.suggestions.retain(|s| s.id != id);
                Task::none()
            }
            _ => unreachable!("`update` sends only these here"),
        };
        (task, effects)
    }

    fn update_reject_suggestion(&mut self, message: Msg) -> (Task<Message>, Vec<Effect>) {
        let task = match message {
            Msg::RejectSuggestion(id) => {
                self.send(kind::REJECT_SUGGESTION, &p::two_strings(&id, ""));
                self.suggestions.retain(|s| s.id != id);
                Task::none()
            }
            Msg::Kick(id) => {
                self.send(kind::KICK_USER, &p::two_strings(&id, ""));
                Task::none()
            }
            Msg::MakeHost(id) => {
                self.send(kind::TRANSFER_HOST, &p::two_strings(&id, ""));
                Task::none()
            }
            Msg::Suggest(song) if LocalSong::is_local(&song.video_id) => Task::none(),
            Msg::Suggest(song) => {
                self.send(
                    kind::SUGGEST_TRACK,
                    &p::suggest_track(&track_for(&song, 0.0)),
                );
                Task::none()
            }
            Msg::CopyCode => {
                self.copied = true;
                match &self.room_code {
                    Some(code) => iced::clipboard::write(format!(
                        "Listen with me on WoofMusic or Metrolist. Room code: {code}"
                    )),
                    None => Task::none(),
                }
            }
            _ => unreachable!("`update` sends only these here"),
        };
        (task, Vec::new())
    }

    /// A message from the server, or the connection closing; stale connections are ignored.
    fn update_event(
        &mut self,
        connection: u64,
        event: Event,
        cx: &Cx,
    ) -> (Task<Message>, Vec<Effect>) {
        let mut effects = Vec::new();
        let task = match event {
            _ if connection != self.connection => Task::none(),
            Event::Message(kind, payload) => match self.handle(&kind, &payload, cx, &mut effects) {
                Ok(task) => task,
                Err(error) => {
                    log::warn!("Listen Together: unreadable {kind}: {error}");
                    Task::none()
                }
            },
            Event::Closed(reason) => self.closed(&reason),
        };
        (task, effects)
    }

    /// The connection closed: reconnect while in a room, else go back to idle.
    fn closed(&mut self, reason: &str) -> Task<Message> {
        log::info!("Listen Together: connection closed: {reason}");
        self.outbox = None;
        if self.leaving {
            return Task::none();
        }
        match self.session_token.clone() {
            Some(token) if self.is_in_room() => self.schedule_reconnect(token, None),
            _ => {
                self.notice = Some(if self.status == Status::Connecting {
                    "Couldn't reach the Listen Together server.".to_owned()
                } else {
                    "Disconnected from the room.".to_owned()
                });
                self.reset_room();
                self.status = Status::Idle;
                Task::none()
            }
        }
    }

    fn update_tick(&mut self, message: Msg, cx: &Cx) -> (Task<Message>, Vec<Effect>) {
        let mut effects = Vec::new();
        let task = match message {
            Msg::Tick => {
                self.tick(&cx.np, &mut effects);
                Task::none()
            }
            Msg::Retry(attempt) => match self.session_token.clone() {
                Some(token) if attempt == self.retry && self.status == Status::Reconnecting => {
                    self.start(Request::Reconnect(token), cx)
                }
                _ => Task::none(),
            },
            Msg::Picture(channel, url) => {
                let fetch = url.clone().map_or(Task::none(), |url| {
                    Task::done(Message::FetchCovers(vec![url]))
                });
                self.pictures.insert(channel, url);
                fetch
            }
            _ => unreachable!("`update` sends only these here"),
        };
        (task, effects)
    }

    /// Asks for the account's channel first, so the name carries it.
    fn begin(&mut self, request: Request, cx: &Cx) -> Task<Message> {
        self.requests += 1;
        let number = self.requests;
        if self.my_channel_id.is_some() || cx.account.is_none() {
            return Task::done(Message::Together(Msg::Begin(number, None, request)));
        }
        self.status = Status::Connecting;
        Task::perform(channel_id(cx.services.clone()), move |id| {
            Message::Together(Msg::Begin(number, id, request.clone()))
        })
    }

    fn start(&mut self, request: Request, cx: &Cx) -> Task<Message> {
        self.leaving = false;
        self.notice = None;
        self.shut_down();
        if matches!(request, Request::Reconnect(_)) {
            self.status = Status::Reconnecting;
        } else {
            self.reset_room();
            self.status = Status::Connecting;
        }
        let address = cx.server_url.trim();
        let address = if address.is_empty() {
            lt::DEFAULT_SERVER_URL
        } else {
            address
        };
        if !(address.starts_with("ws://") || address.starts_with("wss://")) {
            self.notice = Some("The server address must start with wss:// or ws://.".to_owned());
            self.status = Status::Idle;
            return Task::none();
        }
        self.pending = Some(request);
        let version = env!("CARGO_PKG_VERSION");
        let (outbox, events) = lt::connect(
            address.to_owned(),
            format!("WoofMusic/{version} ({})", std::env::consts::OS),
        );
        outbox.send(
            kind::CLIENT_CAPABILITIES,
            &p::client_capabilities(&format!("WoofMusic {version}"), &FEATURES),
        );
        self.outbox = Some(outbox);
        let connection = self.connection;
        Task::run(events, move |event| {
            Message::Together(Msg::Event(connection, event))
        })
    }

    /// Drops the socket; its late events are ignored.
    fn shut_down(&mut self) {
        self.outbox = None;
        self.connection += 1;
        self.retry += 1;
    }

    fn reset_room(&mut self) {
        self.room_code = None;
        self.my_user_id = None;
        self.host_id = None;
        self.users.clear();
        self.join_requests.clear();
        self.suggestions.clear();
        self.session_token = None;
        self.reconnect_attempts = 0;
        self.sent_track_id = None;
        self.sent_queue_ids.clear();
        self.last_position = None;
        self.awaiting_buffer = None;
        self.pending_load = None;
    }

    /// Ends the room here, without telling the server (it already knows).
    fn leave_quietly(&mut self) {
        self.leaving = true;
        self.shut_down();
        self.reset_room();
        self.status = Status::Idle;
    }

    /// Tries again with a growing pause, up to about 15 minutes: how long
    /// the server keeps a place in the room.
    fn schedule_reconnect(&mut self, token: String, after: Option<f64>) -> Task<Message> {
        self.status = Status::Reconnecting;
        self.reconnect_attempts += 1;
        if self.reconnect_attempts > 30 {
            self.notice = Some("Lost the connection to the room.".to_owned());
            self.reset_room();
            self.status = Status::Idle;
            return Task::none();
        }
        self.session_token = Some(token);
        let delay = reconnect_delay(self.reconnect_attempts, after);
        self.retry += 1;
        let attempt = self.retry;
        Task::future(tokio::time::sleep(delay))
            .map(move |()| Message::Together(Msg::Retry(attempt)))
    }

    // MARK: - Messages

    fn handle(
        &mut self,
        kind: &str,
        payload: &[u8],
        cx: &Cx,
        effects: &mut Vec<Effect>,
    ) -> Result<Task<Message>, p::Malformed> {
        match kind {
            kind::SERVER_CAPABILITIES
            | kind::ROOM_CREATED
            | kind::JOIN_APPROVED
            | kind::RECONNECTED
            | kind::JOIN_REJECTED
            | kind::KICKED
            | kind::JOIN_REQUEST
            | kind::USER_JOINED
            | kind::USER_LEFT
            | kind::USER_DISCONNECTED
            | kind::USER_RECONNECTED
            | kind::HOST_CHANGED => self.handle_room(kind, payload, cx, effects),
            _ => self.handle_sync(kind, payload, cx, effects),
        }
    }

    fn handle_room(
        &mut self,
        kind: &str,
        payload: &[u8],
        cx: &Cx,
        effects: &mut Vec<Effect>,
    ) -> Result<Task<Message>, p::Malformed> {
        match kind {
            kind::SERVER_CAPABILITIES => self.send_pending(cx),
            kind::ROOM_CREATED | kind::JOIN_APPROVED | kind::RECONNECTED => {
                return Ok(self.enter(p::Joined::decode(kind, payload)?, cx, effects));
            }
            kind::JOIN_REJECTED => {
                let reason = p::Pair::decode(payload)?.0;
                self.notice = Some(if reason.is_empty() {
                    "The host didn't let you in.".to_owned()
                } else {
                    format!("The host didn't let you in: {reason}")
                });
                self.leave_quietly();
            }
            kind::KICKED => {
                let reason = p::Pair::decode(payload)?.0;
                self.notice = Some(if reason.is_empty() {
                    "The host removed you from the room.".to_owned()
                } else {
                    format!("Removed from the room: {reason}")
                });
                self.leave_quietly();
            }
            kind::JOIN_REQUEST => {
                let request = p::Pair::decode(payload)?;
                self.join_requests.retain(|r| r.0 != request.0);
                let picture = self.ask_picture(&request.1, cx);
                self.join_requests.push(request);
                return Ok(picture);
            }
            kind::USER_JOINED => {
                let user = p::Pair::decode(payload)?;
                self.users.retain(|u| u.user_id != user.0);
                self.join_requests.retain(|r| r.0 != user.0);
                let picture = self.ask_picture(&user.1, cx);
                self.users.push(p::User {
                    user_id: user.0,
                    username: user.1,
                    is_host: false,
                    is_connected: true,
                });
                return Ok(picture);
            }
            kind::USER_LEFT => {
                let user = p::Pair::decode(payload)?;
                self.users.retain(|u| u.user_id != user.0);
            }
            kind::USER_DISCONNECTED | kind::USER_RECONNECTED => {
                let user = p::Pair::decode(payload)?;
                if let Some(member) = self.users.iter_mut().find(|u| u.user_id == user.0) {
                    member.is_connected = kind == kind::USER_RECONNECTED;
                }
            }
            kind::HOST_CHANGED => {
                let host = p::Pair::decode(payload)?.0;
                self.set_host(host, &cx.np);
            }
            _ => unreachable!("`handle` sends only these here"),
        }
        Ok(Task::none())
    }

    fn handle_sync(
        &mut self,
        kind: &str,
        payload: &[u8],
        cx: &Cx,
        effects: &mut Vec<Effect>,
    ) -> Result<Task<Message>, p::Malformed> {
        match kind {
            kind::SYNC_PLAYBACK => {
                let playback = p::Playback::decode(payload)?;
                if self.is_host() {
                    // The host's own actions come back too; only a suggestion
                    // the host approved needs doing here: it plays next.
                    if playback.action == "queue_add"
                        && Some(&playback.origin_user_id) != self.my_user_id.as_ref()
                        && let Some(track) = &playback.track
                    {
                        effects.push(Effect::EnqueueNext(Box::new(song_for(track))));
                    }
                } else {
                    self.guest_apply(&playback, &cx.np, effects);
                }
            }
            kind::SYNC_STATE => {
                let state = p::SyncState::decode(payload)?;
                if self.is_guest() {
                    self.guest_load(state.current_track, state.queue, 0, &cx.np, effects);
                }
            }
            kind::SUGGESTION_RECEIVED => {
                let suggestion = p::Suggestion::decode(kind, payload)?;
                let picture = self.ask_picture(&suggestion.from_username, cx);
                self.suggestions.push(suggestion);
                return Ok(picture);
            }
            kind::SUGGESTION_APPROVED => {
                let track = p::Suggestion::decode(kind, payload)?.track;
                if !self.is_host() {
                    self.notice = Some(format!("The host added {}.", track.title));
                }
            }
            kind::SUGGESTION_REJECTED => {
                if !self.is_host() {
                    self.notice = Some("The host passed on your suggestion.".to_owned());
                }
            }
            kind::SUGGESTION_SUBMITTED => {
                self.notice = Some("Suggestion sent to the host.".to_owned());
            }
            kind::PONG => self.handle_pong(&p::Pong::decode(payload)?, &cx.np, effects),
            kind::SERVER_RESTARTING => {
                let eta = p::restart_eta(payload)? as f64 / 1000.0;
                if let Some(token) = self.session_token.clone() {
                    self.leaving = true;
                    self.shut_down();
                    self.leaving = false;
                    let jitter = 2.0 * noise();
                    return Ok(self.schedule_reconnect(token, Some(eta.max(1.0) + jitter)));
                }
            }
            kind::ERROR => self.handle_error(p::Pair::decode(payload)?),
            _ => {}
        }
        Ok(Task::none())
    }

    /// The server is ready: sends the request that opened the connection.
    fn send_pending(&mut self, cx: &Cx) {
        let name = tagged(&cx.username(), self.my_channel_id.as_deref());
        match self.pending.take() {
            Some(Request::Create) => self.send(kind::CREATE_ROOM, &p::one_string(&name)),
            Some(Request::Join(code)) => {
                self.send(kind::JOIN_ROOM, &p::two_strings(&code, &name));
                self.status = Status::WaitingForApproval;
            }
            Some(Request::Reconnect(token)) => {
                self.send(kind::RECONNECT, &p::one_string(&token));
            }
            None => {}
        }
    }

    fn handle_error(&mut self, p::Pair(code, message): p::Pair) {
        log::warn!("Listen Together error {code}: {message}");
        // Races the next message repairs on its own.
        if ["stale_action", "stale_track", "sync_rate_limited"].contains(&code.as_str()) {
            return;
        }
        if self.status == Status::Reconnecting {
            self.notice = Some("The room has closed.".to_owned());
            self.leave_quietly();
            return;
        }
        self.notice = Some(if message.is_empty() { code } else { message });
        if matches!(self.status, Status::WaitingForApproval | Status::Connecting) {
            self.leave_quietly();
        }
    }

    fn enter(&mut self, joined: p::Joined, cx: &Cx, effects: &mut Vec<Effect>) -> Task<Message> {
        self.room_code = Some(joined.room_code);
        self.my_user_id = Some(joined.user_id.clone());
        if !joined.session_token.is_empty() {
            self.session_token = Some(joined.session_token);
        }
        self.reconnect_attempts = 0;
        self.status = Status::InRoom;
        match joined.state {
            Some(state) => {
                self.users = state.users;
                self.set_host(state.host_id, &cx.np);
                if self.is_guest() {
                    self.guest_load(state.current_track, state.queue, 0, &cx.np, effects);
                }
            }
            None => {
                // A new room: just this app, as its host.
                self.users = vec![p::User {
                    user_id: joined.user_id.clone(),
                    username: cx.username(),
                    is_host: true,
                    is_connected: true,
                }];
                self.set_host(joined.user_id, &cx.np);
            }
        }
        let names: Vec<String> = self.users.iter().map(|u| u.username.clone()).collect();
        Task::batch(names.iter().map(|name| self.ask_picture(name, cx)))
    }

    fn set_host(&mut self, id: String, np: &Playback) {
        let was_host = self.is_host();
        for user in &mut self.users {
            user.is_host = user.user_id == id;
        }
        self.host_id = Some(id);
        if !self.is_host() || was_host {
            return;
        }
        // Just became host: the room is already on this song, so only what
        // changes from here on is sent. A new room hears the song from scratch.
        let room_has_song = self.users.len() > 1;
        self.sent_track_id = room_has_song
            .then(|| np.video_id().map(str::to_owned))
            .flatten();
        self.sent_playing = room_has_song && np.playing;
        self.sent_queue_ids = if room_has_song {
            np.shared().iter().map(|s| s.video_id.clone()).collect()
        } else {
            Vec::new()
        };
        self.last_position = None;
        self.awaiting_buffer = None;
    }

    /// A member's channel picture, fetched once.
    fn ask_picture(&mut self, username: &str, cx: &Cx) -> Task<Message> {
        let Some(channel) = split(username).1.map(str::to_owned) else {
            return Task::none();
        };
        if self.pictures.contains_key(&channel) {
            return Task::none();
        }
        self.pictures.insert(channel.clone(), None);
        Task::perform(
            channel_picture(cx.services.clone(), channel.clone()),
            move |url| Message::Together(Msg::Picture(channel.clone(), url)),
        )
    }

    fn picture<'a>(
        &'a self,
        user_id: &str,
        username: &str,
        cx_photo: Option<&'a str>,
    ) -> Option<&'a str> {
        if self.my_user_id.as_deref() == Some(user_id) {
            return cx_photo;
        }
        self.pictures.get(split(username).1?)?.as_deref()
    }

    // MARK: - Clock

    fn server_now(&self) -> i64 {
        now_ms() + self.clock_offset
    }

    fn send_ping(&mut self, np: &Playback) {
        self.last_ping = Some(Instant::now());
        self.ping_sequence += 1;
        // A guest playing a loaded song reports where it is, for the drift check.
        let drift = (self.is_guest()
            && self.awaiting_buffer.is_none()
            && self.pending_load.is_none()
            && np.playing
            && !np.loading)
            .then(|| np.video_id())
            .flatten()
            .map(|id| (id, (np.position * 1000.0) as i64, self.server_now()));
        self.send(kind::PING, &p::ping(now_ms(), self.ping_sequence, drift));
    }

    fn handle_pong(&mut self, pong: &p::Pong, np: &Playback, effects: &mut Vec<Effect>) {
        // Assumes the trip there and back take as long: the usual NTP guess.
        let received = now_ms();
        self.clock_offset = ((pong.server_receive_time - pong.client_time)
            + (pong.server_send_time - received))
            / 2;
        let recent = self
            .last_drift_fix
            .is_some_and(|at| at.elapsed() < Duration::from_secs(4));
        if !self.is_guest() || !pong.drift_valid || pong.drift_ms.abs() <= MAX_DRIFT_MS || recent {
            return;
        }
        if !np.playing || np.loading || np.mixing_into.is_some() {
            return;
        }
        self.last_drift_fix = Some(Instant::now());
        effects.push(Effect::Seek(
            (np.position - pong.drift_ms as f64 / 1000.0).max(0.0),
        ));
    }

    // MARK: - Tick

    fn tick(&mut self, np: &Playback, effects: &mut Vec<Effect>) {
        if self.outbox.is_none() {
            return;
        }
        if self
            .last_ping
            .is_none_or(|at| at.elapsed() >= Duration::from_secs(5))
        {
            self.send_ping(np);
        }
        if self.status != Status::InRoom {
            return;
        }
        if self.is_host() {
            self.host_tick(np);
        } else {
            self.guest_tick(np, effects);
        }
    }

    fn action(&mut self, action: &str) -> p::Playback {
        self.host_sequence += 1;
        p::Playback::new(action, self.host_sequence)
    }

    fn host_tick(&mut self, np: &Playback) {
        let Some(song) = &np.song else {
            return;
        };
        if LocalSong::is_local(&song.video_id) {
            self.pause_for_local();
            return;
        }
        if !self.send_track_and_queue(song, np) || np.loading {
            return;
        }
        self.send_position(&song.video_id, np);
    }

    /// The others don't have this file, so the room waits for the next song.
    fn pause_for_local(&mut self) {
        if self.sent_playing
            && let Some(track) = self.sent_track_id.clone()
        {
            let position = self.last_position.map_or(0.0, |(seconds, _)| seconds);
            self.send_transport("pause", track, position);
        }
        self.sent_playing = false;
    }

    /// Sends a new song with its queue, or the queue alone when it changed.
    /// False when the song changed: the room waits for it to load.
    fn send_track_and_queue(&mut self, song: &SongItem, np: &Playback) -> bool {
        let upcoming = np.shared();
        let queue_ids: Vec<String> = upcoming.iter().map(|s| s.video_id.clone()).collect();
        if self.sent_track_id.as_ref() != Some(&song.video_id) {
            let mut change = self.action("change_track");
            change.track = Some(track_for(song, np.duration));
            change.queue = upcoming.iter().map(|s| track_for(s, 0.0)).collect();
            change.replace_queue = true;
            self.send(kind::PLAYBACK_ACTION, &change.encode());
            self.sent_track_id = Some(song.video_id.clone());
            // change_track leaves the room paused at 0; play follows once loaded.
            self.sent_playing = false;
            self.sent_queue_ids = queue_ids;
            self.last_position = None;
            return false;
        }
        if queue_ids != self.sent_queue_ids {
            let mut sync = self.action("sync_queue");
            sync.queue = upcoming.iter().map(|s| track_for(s, 0.0)).collect();
            self.send(kind::PLAYBACK_ACTION, &sync.encode());
            self.sent_queue_ids = queue_ids;
        }
        true
    }

    /// Sends play or pause when it changed, or a seek when the position jumped.
    fn send_position(&mut self, video_id: &str, np: &Playback) {
        let position = np.position;
        let video_id = video_id.to_owned();
        if np.playing != self.sent_playing {
            self.send_transport(
                if np.playing { "play" } else { "pause" },
                video_id,
                position,
            );
            self.sent_playing = np.playing;
        } else if let Some((seconds, at)) = self.last_position {
            let expected = seconds
                + if np.playing {
                    at.elapsed().as_secs_f64()
                } else {
                    0.0
                };
            if (position - expected).abs() > SEEK_THRESHOLD {
                self.send_transport("seek", video_id, position);
            }
        }
        self.last_position = Some((position, Instant::now()));
    }

    fn send_transport(&mut self, action: &str, track_id: String, position: f64) {
        let mut playback = self.action(action);
        playback.track_id = track_id;
        playback.position = (position.max(0.0) * 1000.0) as i64;
        playback.captured_at = self.server_now();
        self.send(kind::PLAYBACK_ACTION, &playback.encode());
    }

    // MARK: - Guest

    fn guest_apply(&mut self, playback: &p::Playback, np: &Playback, effects: &mut Vec<Effect>) {
        // Where the host is now: the position plus the time since the server sent it.
        let elapsed = (self.server_now() - playback.server_time).max(0) as f64 / 1000.0;
        let position = playback.position as f64 / 1000.0;
        // Never past the end (a missing server time counts the whole epoch
        // as elapsed): mpv would end the song and the guest would skip it.
        let last = if np.duration > 0.0 {
            (np.duration - 1.0).max(0.0)
        } else {
            f64::MAX
        };
        let seek = |target: f64| Effect::Seek(target.clamp(0.0, last));
        let ready = self.awaiting_buffer.is_none()
            && self.pending_load.is_none()
            && np.video_id() == Some(playback.track_id.as_str());
        match playback.action.as_str() {
            "change_track" => self.guest_load(
                playback.track.clone(),
                playback.queue.clone(),
                playback.revision,
                np,
                effects,
            ),
            "play" if ready => {
                let target = position + elapsed;
                if (np.position - target).abs() > 0.5 {
                    effects.push(seek(target));
                }
                effects.push(Effect::Paused(false));
            }
            "pause" if ready => {
                effects.push(Effect::Paused(true));
                effects.push(seek(position));
            }
            "seek" if ready => effects.push(seek(if np.playing {
                position + elapsed
            } else {
                position
            })),
            "queue_add" | "queue_remove" | "queue_clear" | "sync_queue" => {
                self.guest_set_queue(playback.queue.clone(), np, effects);
            }
            _ => {}
        }
    }

    /// Puts the room's song on this computer, paused: once it has loaded,
    /// `buffer_ready` asks the server where the room is, and it answers with
    /// a seek and a play.
    fn guest_load(
        &mut self,
        track: Option<p::Track>,
        queue: Vec<p::Track>,
        revision: u64,
        np: &Playback,
        effects: &mut Vec<Effect>,
    ) {
        let Some(track) = track.filter(|t| !t.id.is_empty()) else {
            self.guest_set_queue(queue, np, effects);
            return;
        };
        if np.mixing_into.as_deref() == Some(track.id.as_str()) {
            // Already mixing into the room's song: the tick loads it once the
            // mix ends, which finds it already playing.
            self.pending_load = Some((track, queue, revision));
            return;
        }
        self.pending_load = None;
        let songs: Vec<SongItem> = std::iter::once(&track)
            .chain(&queue)
            .map(song_for)
            .collect();
        self.awaiting_buffer = Some((track.id.clone(), revision));
        effects.push(if np.video_id() == Some(track.id.as_str()) {
            // Already here, e.g. this app reached the song on its own.
            Effect::SetQueue(songs)
        } else {
            Effect::Load(songs)
        });
    }

    fn guest_set_queue(&mut self, queue: Vec<p::Track>, np: &Playback, effects: &mut Vec<Effect>) {
        if let Some(pending) = &mut self.pending_load {
            pending.1 = queue;
            return;
        }
        let Some(current) = &np.song else {
            return;
        };
        let songs = std::iter::once(current.clone())
            .chain(queue.iter().map(song_for))
            .collect();
        effects.push(Effect::SetQueue(songs));
    }

    fn guest_tick(&mut self, np: &Playback, effects: &mut Vec<Effect>) {
        if let Some((track, queue, revision)) = self.pending_load.clone()
            && np.mixing_into.as_deref() != Some(track.id.as_str())
        {
            self.guest_load(Some(track), queue, revision, np, effects);
        }
        let Some((id, revision)) = self.awaiting_buffer.clone() else {
            return;
        };
        if np.video_id() == Some(id.as_str()) && !np.loading && np.duration > 0.0 {
            self.awaiting_buffer = None;
            self.send(kind::BUFFER_READY, &p::buffer_ready(&id, revision));
        }
    }

    /// Dev aid: WOOF_TOGETHER=room fills the room with a pretend one (no
    /// server) to look at; WOOF_MENU=together opens its menu page.
    fn dev_demo(&mut self) {
        if std::env::var("WOOF_TOGETHER").as_deref() != Ok("room") {
            return;
        }
        let user = |id: &str, name: &str, host: bool, connected: bool| p::User {
            user_id: id.into(),
            username: name.into(),
            is_host: host,
            is_connected: connected,
        };
        self.status = Status::InRoom;
        self.room_code = Some("WOOF42".into());
        self.my_user_id = Some("me".into());
        self.host_id = Some("me".into());
        self.users = vec![
            user("me", "You", true, true),
            user("a", "Marta", false, true),
            user("b", "Kenji (Metrolist)", false, false),
        ];
        // Dev aid: WOOF_TOGETHER_USERS=200 adds that many more guests.
        let extra: usize = std::env::var("WOOF_TOGETHER_USERS")
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(0);
        self.users.extend((0..extra).map(|n| {
            user(
                &format!("g{n}"),
                &format!("Guest number {n} with a rather long name"),
                false,
                n % 3 != 0,
            )
        }));
        self.join_requests = vec![p::Pair("c".into(), "Sam".into())];
        self.suggestions = vec![p::Suggestion {
            id: "s".into(),
            from_username: "Marta".into(),
            track: p::Track {
                title: "Espresso".into(),
                artist: "Sabrina Carpenter".into(),
                ..p::Track::default()
            },
        }];
    }

    // MARK: - View

    /// The pages Listen Together opens in a song's ⋯ menu.
    pub(crate) fn menu_sections<'a>(
        &'a self,
        page: MenuPage,
        prefs: &'a SettingsStore,
        account: Option<(&'a str, Option<&'a str>)>,
        covers: &'a ui::Covers,
    ) -> Vec<Vec<Element<'a, Message>>> {
        match page {
            MenuPage::Main => self.main_menu(prefs, account, covers),
            MenuPage::People => self.people_menu(account, covers),
            MenuPage::Suggestions => self.suggestions_menu(),
            MenuPage::Name | MenuPage::Server => Self::field_menu(page, prefs, account),
        }
    }

    fn main_menu<'a>(
        &'a self,
        prefs: &'a SettingsStore,
        account: Option<(&'a str, Option<&'a str>)>,
        covers: &'a ui::Covers,
    ) -> Vec<Vec<Element<'a, Message>>> {
        use crate::song_menu::{Page, back, icons, note, opens, red_button, row_button};
        let send = |msg| Message::Together(msg);
        let open =
            |icon, label: &str, page| opens(icon, label, Page::Together(page), theme::text());
        let mut top = vec![back(PEOPLE, "Listen Together", Page::Actions)];
        top.extend(
            (self.notice.as_deref()).map(|notice| note(ui::fit(notice, MENU_WIDTH - 44.0, 14.0))),
        );
        match self.status {
            Status::Idle => {
                let joinable = self.code.trim().len() >= 4;
                let join = row![
                    text_input("Room code", &self.code)
                        .on_input(move |s| send(Msg::Code(s.to_uppercase())))
                        .on_submit(send(Msg::Join))
                        .padding([6, 10])
                        .size(14)
                        .font(Font::MONOSPACE)
                        .style(ui::field_style),
                    round(icons::FORWARD, joinable.then_some(send(Msg::Join)), true),
                ]
                .spacing(6)
                .align_y(Alignment::Center);
                let name = prefs.listen_together_username.trim();
                let name = if name.is_empty() {
                    account.map_or("Name", |a| a.0)
                } else {
                    name
                };
                vec![
                    top,
                    vec![
                        row_button(PEOPLE, "Start a Room", send(Msg::Create)),
                        line(join, 4.0),
                    ],
                    vec![
                        open(crate::shell::icons::PERSON, name, MenuPage::Name),
                        open(crate::settings::icons::GLOBE, "Server", MenuPage::Server),
                    ],
                ]
            }
            Status::Connecting | Status::WaitingForApproval => {
                top.push(note(if self.status == Status::Connecting {
                    "Connecting…"
                } else {
                    "Waiting for the host…"
                }));
                vec![top, vec![red_button(CLOSE, "Cancel", send(Msg::Leave))]]
            }
            Status::InRoom | Status::Reconnecting => self.room_menu(top, covers),
        }
    }

    fn room_menu<'a>(
        &'a self,
        mut top: Vec<Element<'a, Message>>,
        covers: &'a ui::Covers,
    ) -> Vec<Vec<Element<'a, Message>>> {
        use crate::song_menu::{Page, icons, note, opens, red_button};
        let send = |msg| Message::Together(msg);
        let open =
            |icon, label: &str, page| opens(icon, label, Page::Together(page), theme::text());
        top.push(line(self.code_row(), crate::song_menu::ROW_INSET));
        top.push(note(match self.status {
            Status::Reconnecting => "Reconnecting…",
            _ if self.is_host() => "You're the host",
            _ => "The host picks the music",
        }));
        let mut more = vec![open(
            PEOPLE,
            &format!("People · {}", self.users.len()),
            MenuPage::People,
        )];
        if self.is_host() {
            more.push(open(
                icons::PLAY_NEXT,
                &format!("Suggestions · {}", self.suggestions.len()),
                MenuPage::Suggestions,
            ));
        }
        vec![
            top,
            self.knocks(covers),
            more,
            vec![red_button(LEAVE, "Leave Room", send(Msg::Leave))],
        ]
    }

    /// The room code with its copy button.
    fn code_row(&self) -> Element<'_, Message> {
        row![
            text(self.room_code.as_deref().unwrap_or_default())
                .size(20)
                .font(Font {
                    weight: Weight::Bold,
                    ..Font::MONOSPACE
                })
                .width(Length::Fill),
            round(
                if self.copied {
                    crate::song_menu::icons::CHECK
                } else {
                    crate::song_menu::icons::COPY
                },
                Some(Message::Together(Msg::CopyCode)),
                self.copied,
            ),
        ]
        .align_y(Alignment::Center)
        .into()
    }

    /// For the host: one row per person asking to join, to let in or turn away.
    fn knocks<'a>(&'a self, covers: &'a ui::Covers) -> Vec<Element<'a, Message>> {
        let send = |msg| Message::Together(msg);
        (self.is_host().then_some(&self.join_requests))
            .into_iter()
            .flatten()
            .map(|p::Pair(id, username)| {
                let name = split(username).0;
                person(
                    member_picture(name, self.picture(id, username, None), false, covers),
                    format!("{name} wants to join"),
                    vec![
                        round(CLOSE, Some(send(Msg::Reject(id.clone()))), false),
                        round(
                            crate::song_menu::icons::CHECK,
                            Some(send(Msg::Approve(id.clone()))),
                            true,
                        ),
                    ],
                )
            })
            .collect()
    }

    fn people_menu<'a>(
        &'a self,
        account: Option<(&'a str, Option<&'a str>)>,
        covers: &'a ui::Covers,
    ) -> Vec<Vec<Element<'a, Message>>> {
        use crate::song_menu::{Page, back};
        let send = |msg| Message::Together(msg);
        let main = Page::Together(MenuPage::Main);
        let me = self.my_user_id.as_deref();
        let people = self.users.iter().map(|user| {
            let name = split(&user.username).0;
            let mine = me == Some(user.user_id.as_str());
            let label = match (mine, user.is_connected) {
                (true, _) => format!("{name} (you)"),
                (false, false) => format!("{name} · Away"),
                (false, true) => name.to_owned(),
            };
            let photo = account.and_then(|a| a.1);
            let buttons = if self.is_host() && !mine {
                vec![
                    round(
                        CROWN,
                        Some(send(Msg::MakeHost(user.user_id.clone()))),
                        false,
                    ),
                    round(CLOSE, Some(send(Msg::Kick(user.user_id.clone()))), false),
                ]
            } else {
                Vec::new()
            };
            let picture = self.picture(&user.user_id, &user.username, photo);
            person(
                member_picture(name, picture, user.is_host, covers),
                label,
                buttons,
            )
        });
        vec![vec![back(PEOPLE, "People", main)], people.collect()]
    }

    fn suggestions_menu<'a>(&'a self) -> Vec<Vec<Element<'a, Message>>> {
        use crate::song_menu::{Page, back, icons, note};
        let send = |msg| Message::Together(msg);
        let main = Page::Together(MenuPage::Main);
        let mut rows: Vec<Element<'a, Message>> = self
            .suggestions
            .iter()
            .map(|s| {
                let from = split(&s.from_username).0;
                person(
                    Space::new().width(0).into(),
                    format!("{} · {from}", s.track.title),
                    vec![
                        round(
                            CLOSE,
                            Some(send(Msg::RejectSuggestion(s.id.clone()))),
                            false,
                        ),
                        round(
                            icons::PLAY_NEXT,
                            Some(send(Msg::ApproveSuggestion(s.id.clone()))),
                            true,
                        ),
                    ],
                )
            })
            .collect();
        if rows.is_empty() {
            rows.push(note("Guests suggest from a song's menu"));
        }
        vec![vec![back(icons::PLAY_NEXT, "Suggestions", main)], rows]
    }

    fn field_menu<'a>(
        page: MenuPage,
        prefs: &'a SettingsStore,
        account: Option<(&'a str, Option<&'a str>)>,
    ) -> Vec<Vec<Element<'a, Message>>> {
        use crate::song_menu::{Page, back, note, row_button};
        let send = |msg| Message::Together(msg);
        let main = Page::Together(MenuPage::Main);
        match page {
            MenuPage::Name => {
                let field = text_input(
                    account.map_or("Your name", |a| a.0),
                    &prefs.listen_together_username,
                )
                .on_input(move |s| send(Msg::Name(s)))
                .on_submit(Message::MenuAction(crate::song_menu::Action::Open(
                    main.clone(),
                )))
                .padding([6, 10])
                .size(14)
                .style(ui::field_style);
                vec![
                    vec![back(crate::shell::icons::PERSON, "Name", main)],
                    vec![line(field, 4.0), note("Everyone in the room sees it")],
                ]
            }
            MenuPage::Server => {
                let field = text_input("wss://…", &prefs.listen_together_server_url)
                    .on_input(move |s| send(Msg::Server(s)))
                    .padding([6, 10])
                    .size(13)
                    .font(Font::MONOSPACE)
                    .style(ui::field_style);
                let mut rows = vec![line(field, 4.0), note("Shared with Metrolist")];
                if prefs.listen_together_server_url != lt::DEFAULT_SERVER_URL {
                    rows.push(row_button(
                        crate::settings::icons::GLOBE,
                        "Use Metrolist's Server",
                        send(Msg::UseDefaultServer),
                    ));
                }
                vec![
                    vec![back(crate::settings::icons::GLOBE, "Server", main)],
                    rows,
                ]
            }
            _ => unreachable!("`menu_sections` sends only these here"),
        }
    }
}

/// Listen Together's pages in a song's ⋯ menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuPage {
    Main,
    People,
    Suggestions,
    Name,
    Server,
}

/// The menu's width on Listen Together's pages: room for a name and two buttons.
pub(crate) const MENU_WIDTH: f32 = 300.0;

/// A menu row holding `content`, `inset` from its sides.
fn line<'a>(content: impl Into<Element<'a, Message>>, inset: f32) -> Element<'a, Message> {
    container(content)
        .center_y(crate::song_menu::ITEM)
        .padding([0.0, inset])
        .width(Length::Fill)
        .into()
}

/// A member's row: their picture, `label`, then `buttons`.
fn person<'a>(
    picture: Element<'a, Message>,
    label: String,
    buttons: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    let room = MENU_WIDTH - 2.0 * crate::song_menu::PAD - 70.0 - 34.0 * buttons.len() as f32;
    let label = text(ui::fit(&label, room, 14.0))
        .size(14)
        .wrapping(text::Wrapping::None)
        .width(Length::Fill);
    let content = row![picture, label]
        .extend(buttons)
        .spacing(6)
        .align_y(Alignment::Center);
    line(content, 10.0)
}

/// A round icon button; `strong` in the accent colour.
fn round<'a>(icon: &'static [u8], message: Option<Message>, strong: bool) -> Element<'a, Message> {
    let strong = strong && message.is_some();
    let tint = if strong {
        theme::on_accent()
    } else {
        theme::text()
    };
    button(
        container(ui::icon(icon, 14.0).style(move |_, _| svg::Style { color: Some(tint) }))
            .center(28),
    )
    .padding(0)
    .on_press_maybe(message)
    .style(move |_, status| button::Style {
        background: Some(Background::Color(match (strong, status) {
            (true, button::Status::Hovered) => theme::accent_hover(),
            (true, _) => theme::accent(),
            (false, button::Status::Hovered | button::Status::Pressed) => theme::pressed(),
            (false, _) => theme::hover(),
        })),
        border: Border::default().rounded(crate::theme::PILL),
        ..button::Style::default()
    })
    .into()
}

/// The pause before reconnect attempt `attempt`: doubling up to 30 s, or what
/// the server asked for, at most `MAX_RESTART_WAIT`.
fn reconnect_delay(attempt: u32, after: Option<f64>) -> Duration {
    let seconds = after.map_or_else(
        || {
            2f64.powi(attempt.saturating_sub(1).min(10) as i32)
                .min(30.0)
        },
        |wait| {
            if wait.is_nan() {
                1.0
            } else {
                wait.clamp(0.0, MAX_RESTART_WAIT as f64)
            }
        },
    );
    Duration::from_secs_f64(seconds)
}

/// Swift's `.random(in: 0...1)` for the restart jitter.
fn noise() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos()) as f64
        / 1e9
}

/// A member's YouTube picture, or their initial on a colour of their own,
/// with a crown for the host.
fn member_picture<'a>(
    name: &str,
    url: Option<&'a str>,
    host: bool,
    covers: &'a ui::Covers,
) -> Element<'a, Message> {
    const SIDE: f32 = 30.0;
    const COLORS: [Color; 7] = [
        Color::from_rgb(1.0, 0.58, 0.0),
        Color::from_rgb(1.0, 0.18, 0.33),
        Color::from_rgb(0.69, 0.32, 0.87),
        Color::from_rgb(0.35, 0.34, 0.84),
        Color::from_rgb(0.19, 0.69, 0.78),
        Color::from_rgb(0.2, 0.78, 0.35),
        Color::from_rgb(0.64, 0.52, 0.37),
    ];
    let picture: Element<'a, Message> = match url.filter(|url| covers.contains_key(*url)) {
        Some(url) => ui::cover(covers, Some(url), SIDE, SIDE / 2.0),
        None => {
            // The same colour for a name on every launch.
            let sum = name.chars().fold(0u32, |sum, c| sum.wrapping_add(c as u32));
            let color = COLORS[sum as usize % COLORS.len()];
            let initial = name
                .split(' ')
                .next()
                .and_then(|word| word.chars().next())
                .map_or("?".to_owned(), |c| c.to_uppercase().collect());
            container(
                text(initial)
                    .size(13)
                    .font(theme::weight(Weight::Semibold))
                    .color(Color::WHITE),
            )
            .center(SIDE)
            .style(move |_| container::Style {
                background: Some(Background::Color(color)),
                border: Border::default().rounded(SIDE / 2.0),
                ..container::Style::default()
            })
            .into()
        }
    };
    // The crown's room, kept on every picture so the names line up.
    let room = iced::Padding {
        right: 6.0,
        bottom: 5.0,
        ..iced::Padding::ZERO
    };
    if !host {
        return container(picture).padding(room).into();
    }
    let crown = container(ui::icon(CROWN, 11.0).style(|_, _| svg::Style {
        color: Some(Color::from_rgb(1.0, 0.8, 0.0)),
    }))
    .center(17)
    .style(|_| container::Style {
        background: Some(Background::Color(Color::from_rgb8(0x2C, 0x2C, 0x2E))),
        border: Border::default().rounded(8.5),
        ..container::Style::default()
    });
    stack![
        container(picture).padding(room),
        container(crown)
            .align_right(SIDE + 6.0)
            .align_bottom(SIDE + 5.0),
    ]
    .into()
}

/// `person.2.wave.2`.
pub const PEOPLE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="1.8" stroke-linecap="round"><circle cx="9" cy="10.5" r="2.4"/><circle cx="15.2" cy="9.5" r="2.1"/><path d="M4.8 20c.3-2.7 1.9-4.2 4.2-4.2s3.9 1.5 4.2 4.2M13.4 14.4c.6-.3 1.2-.4 1.8-.4 2.2 0 3.7 1.4 4 4M5 5.5a5.5 5.5 0 0 0 0 7M3 3.5a8.5 8.5 0 0 0 0 11M19 5.5a5.5 5.5 0 0 1 0 7M21 3.5a8.5 8.5 0 0 1 0 11"/></g></svg>"##;
/// The menu's ✕.
const CLOSE: &[u8] = crate::downloads::downloads::icons::CLOSE;
/// Out through a door.
const LEAVE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 4H6a1 1 0 0 0-1 1v14a1 1 0 0 0 1 1h4M20 12H9M16 8l4 4-4 4"/></g></svg>"##;
/// `crown.fill`.
const CROWN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M3 7l4.5 4L12 4l4.5 7L21 7l-2 12H5z" fill="#fff"/></svg>"##;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_carries_its_channel_within_fifty_bytes() {
        let channel = "UCabcdefghijklmnopqrstuv";
        let long = "A very long display name that does not fit at all";
        let name = tagged(long, Some(channel));
        assert!(name.len() <= MAX_NAME_BYTES);
        assert_eq!(split(&name).1, Some(channel));
        assert!(long.starts_with(split(&name).0));
        assert_eq!(split("Marta"), ("Marta", None));
        assert_eq!(tagged("Marta", None), "Marta");
    }

    #[test]
    fn a_long_name_without_a_channel_still_fits_fifty_bytes() {
        let name = tagged(&"é".repeat(60), None);
        assert!(name.len() <= MAX_NAME_BYTES);
        assert!(!name.is_empty());
    }

    #[test]
    fn the_restart_pause_and_the_backoff_stay_bounded() {
        assert_eq!(reconnect_delay(1, None), Duration::from_secs(1));
        assert_eq!(reconnect_delay(30, None), Duration::from_secs(30));
        // A server asking to wait for days is not obeyed.
        assert!(reconnect_delay(1, Some(1e15)) <= Duration::from_secs(MAX_RESTART_WAIT));
        assert!(reconnect_delay(1, Some(f64::NAN)) <= Duration::from_secs(MAX_RESTART_WAIT));
    }

    #[test]
    fn a_guest_lets_its_own_crossfade_finish() {
        let guest = Room {
            room_code: Some("AB".into()),
            my_user_id: Some("me".into()),
            host_id: Some("host".into()),
            ..Room::default()
        };
        assert!(guest.blocks_transitions(false));
        assert!(!guest.blocks_transitions(true));
        assert!(!Room::default().blocks_transitions(false));
    }

    #[test]
    fn a_guest_never_seeks_past_the_end_of_its_song() {
        let mut room = Room {
            room_code: Some("AB".into()),
            my_user_id: Some("me".into()),
            host_id: Some("host".into()),
            ..Room::default()
        };
        // No server time at all: the whole epoch would count as elapsed.
        let mut play = p::Playback::new("play", 1);
        play.track_id = "song".into();
        play.position = 5_000;
        let mut effects = Vec::new();
        room.guest_apply(&play, &playback("song", false, 0.0), &mut effects);
        let Some(Effect::Seek(target)) = effects.first() else {
            panic!("no seek: {effects:?}");
        };
        assert!(*target < 200.0, "seeked to {target}");
        // A negative position from the host does not go before the start.
        play.position = -9_000;
        play.server_time = room.server_now();
        effects.clear();
        room.guest_apply(&play, &playback("song", true, 30.0), &mut effects);
        assert!(
            effects
                .iter()
                .all(|e| !matches!(e, Effect::Seek(t) if *t < 0.0))
        );
    }

    fn playback(id: &str, playing: bool, position: f64) -> Playback {
        Playback {
            song: Some(SongItem {
                video_id: id.into(),
                ..SongItem::default()
            }),
            playing,
            position,
            duration: 200.0,
            ..Playback::default()
        }
    }

    #[test]
    fn a_guest_loads_the_room_song_then_follows_play() {
        let mut room = Room {
            room_code: Some("AB".into()),
            my_user_id: Some("me".into()),
            host_id: Some("host".into()),
            ..Room::default()
        };
        let mut effects = Vec::new();
        let track = p::Track {
            id: "song".into(),
            ..p::Track::default()
        };
        let mut change = p::Playback::new("change_track", 1);
        change.track = Some(track);
        room.guest_apply(&change, &playback("other", true, 3.0), &mut effects);
        assert!(matches!(&effects[..], [Effect::Load(songs)] if songs[0].video_id == "song"));
        assert!(room.holds("song"));

        // Play before the song has loaded is ignored; buffer_ready asks again.
        let mut play = p::Playback::new("play", 2);
        play.track_id = "song".into();
        effects.clear();
        room.guest_apply(&play, &playback("song", false, 0.0), &mut effects);
        assert!(effects.is_empty());

        room.status = Status::InRoom;
        room.guest_tick(&playback("song", false, 0.0), &mut effects);
        assert!(!room.holds("song"));
        play.position = 40_000;
        play.server_time = room.server_now();
        room.guest_apply(&play, &playback("song", false, 0.0), &mut effects);
        assert!(
            matches!(&effects[..], [Effect::Seek(t), Effect::Paused(false)] if (*t - 40.0).abs() < 0.5)
        );
    }
}
