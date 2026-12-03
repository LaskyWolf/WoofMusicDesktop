//! The connection between the devices with the same sync code, as
//! `docs/devices.md` in the WoofMusic repository says: they show what each
//! other plays, control it and move it from one to the other. The relay in
//! Woof Cloud can't read what they say.

use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, SystemTime};

use futures_util::{SinkExt, Stream, StreamExt, stream};
use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, mpsc};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::http::header::{AUTHORIZATION, HeaderValue};
use tokio_tungstenite::tungstenite::{Error, Message as Frame};

use crate::audio::now_playing::Queue;
use crate::database::to_millis;
use crate::networking::models::yt_item::{SongItem, YTArtist};
use crate::services::download_covers::LocalSong;
use crate::settings::woof_cloud::SyncCode;

const CHANNEL: &str = "woofmusic";
/// What the frames are encrypted as.
const BOX: &str = "woofmusic.live";
const CONNECT: Duration = Duration::from_secs(15);
const PING: Duration = Duration::from_secs(30);
/// Nothing came for this long: the connection is gone.
const SILENCE: Duration = Duration::from_secs(75);
const FIRST_RETRY: Duration = Duration::from_secs(2);
const LAST_RETRY: Duration = Duration::from_secs(60);
/// The server is older than this feature.
const MISSING_RETRY: Duration = Duration::from_secs(60 * 60);
/// How long an open connection has to answer once something may have broken
/// it.
const ANSWER: Duration = Duration::from_secs(5);
/// Woof Cloud closes a connection with this code when one with the same id
/// opens.
const REPLACED: u16 = 4000;
const ID_HEADER: &str = "woof-device";
/// The longest id that Woof Cloud takes.
const ID_LENGTH: usize = 64;
const NAME_LENGTH: usize = 40;
/// How many songs go to another device, and how many of them come before the
/// current one.
const MOST_SONGS: usize = 300;
const MOST_BEFORE: usize = 50;
/// How long they may be as JSON: Woof Cloud refuses a frame over 256 KB.
const MOST_BYTES: usize = 150_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Phone,
    Computer,
}

impl Device {
    /// This computer. Its id is made once and kept in `path`.
    pub fn this(path: Option<&Path>) -> Self {
        let is_id = |id: &String| {
            (1..=ID_LENGTH).contains(&id.len())
                && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        };
        let saved = path.and_then(|path| std::fs::read_to_string(path).ok());
        let saved = saved.map(|id| id.trim().to_owned()).filter(is_id);
        let id = saved.unwrap_or_else(|| Self::new_id(path));
        // Windows has a variable for it, Linux a file.
        let name = std::env::var("COMPUTERNAME")
            .or_else(|_| std::fs::read_to_string("/proc/sys/kernel/hostname"))
            .unwrap_or_default();
        let name: String = name.trim().chars().take(NAME_LENGTH).collect();
        Self {
            id,
            name: if name.is_empty() {
                "Computer".to_owned()
            } else {
                name
            },
            kind: Kind::Computer,
        }
    }

    /// A new id, kept in `path` in place of the one there.
    pub fn new_id(path: Option<&Path>) -> String {
        let id = random();
        if let Some(path) = path
            && let Err(error) = path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(path, &id))
        {
            log::warn!("Could not save this device's id: {error}");
        }
        id
    }
}

fn random() -> String {
    format!("{:032x}", fastrand::u128(..))
}

/// A song as the devices send it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Song {
    pub id: String,
    pub title: String,
    #[serde(default)]
    artists: Vec<Artist>,
    #[serde(default)]
    album: Option<String>,
    #[serde(default)]
    album_id: Option<String>,
    #[serde(default)]
    pub thumbnail: Option<String>,
    /// In seconds.
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default)]
    explicit: Option<bool>,
    /// YouTube's `musicVideoType`.
    #[serde(default, rename = "type")]
    kind: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Artist {
    name: String,
    #[serde(default)]
    id: Option<String>,
}

impl Song {
    pub fn artists(&self) -> String {
        let names: Vec<&str> = self.artists.iter().map(|it| it.name.as_str()).collect();
        names.join(", ")
    }
}

impl From<&SongItem> for Song {
    fn from(song: &SongItem) -> Self {
        Self {
            id: song.video_id.clone(),
            title: song.title.clone(),
            artists: song
                .artists
                .iter()
                .map(|artist| Artist {
                    name: artist.name.clone(),
                    id: artist.id.clone(),
                })
                .collect(),
            album: song.album.clone(),
            album_id: song.album_id.clone(),
            thumbnail: song.thumbnail_url.clone(),
            duration: Some(song.duration as f64),
            explicit: Some(song.is_explicit),
            kind: song.music_video_type.clone(),
        }
    }
}

impl From<Song> for SongItem {
    fn from(song: Song) -> Self {
        Self {
            video_id: song.id,
            title: song.title,
            artists: song
                .artists
                .into_iter()
                .map(|artist| YTArtist {
                    name: artist.name,
                    id: artist.id,
                })
                .collect(),
            album: song.album,
            album_id: song.album_id,
            duration: song.duration.unwrap_or_default() as i64,
            thumbnail_url: song.thumbnail,
            is_explicit: song.explicit.unwrap_or_default(),
            music_video_type: song.kind,
            ..Self::default()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Play,
    Pause,
    Next,
    Previous,
    Seek,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reason {
    Local,
    Empty,
    Busy,
    Start,
}

/// What a device plays. Times are in seconds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub device: Device,
    pub song: Option<Song>,
    #[serde(default)]
    pub playing: bool,
    #[serde(default)]
    pub position: f64,
    #[serde(default)]
    pub duration: f64,
}

/// What to play on another device.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Songs {
    pub songs: Vec<Song>,
    pub index: usize,
    #[serde(default)]
    pub position: f64,
    #[serde(default)]
    pub shuffle: bool,
    #[serde(default)]
    pub repeat: bool,
}

impl Songs {
    pub fn song(&self) -> Option<&Song> {
        self.songs.get(self.index)
    }

    /// `queue` from its current song at `position`, or why it can't go.
    pub fn of(queue: &Queue, position: f64) -> Result<Self, Reason> {
        let current = queue.song().ok_or(Reason::Empty)?;
        if LocalSong::is_local(&current.video_id) {
            return Err(Reason::Local);
        }
        let shared = |songs: &[SongItem]| -> Vec<Song> {
            songs
                .iter()
                .filter(|song| !LocalSong::is_local(&song.video_id))
                .map(Song::from)
                .collect()
        };
        let (before, rest) = queue.songs.split_at(queue.index);
        let mut songs = shared(before);
        songs.drain(..songs.len().saturating_sub(MOST_BEFORE));
        let mut index = songs.len();
        songs.extend(shared(rest));
        songs.truncate(MOST_SONGS);

        let size = |song: &Song| serde_json::to_string(song).map_or(0, |text| text.len() + 1);
        let mut bytes: usize = songs.iter().map(size).sum();
        while bytes > MOST_BYTES && songs.len() > 1 {
            let dropped = if songs.len() > index + 1 {
                songs.pop()
            } else {
                index -= 1;
                Some(songs.remove(0))
            };
            bytes -= dropped.as_ref().map_or(0, size);
        }
        Ok(Self {
            songs,
            index,
            position,
            shuffle: queue.is_shuffle_on,
            repeat: queue.is_repeat_on,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Body {
    Hello {
        device: Device,
    },
    State(State),
    Bye {},
    Command {
        action: Action,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        position: Option<f64>,
    },
    Take {},
    Queue {
        /// The id of the `Take` it answers. None if someone sent it from the
        /// other device.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        re: Option<String>,
        #[serde(flatten)]
        songs: Songs,
    },
    /// The `Queue` message with this id is accepted, and its song loads.
    Got {
        queue: String,
    },
    /// It started.
    Playing {
        queue: String,
    },
    /// The answer to each `Playing`.
    Paused {
        queue: String,
    },
    Failed {
        /// The id of the `Take`, `Queue` or `Command` it answers.
        re: String,
        reason: Reason,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    /// The sender's id.
    pub from: String,
    pub id: String,
    /// The sender's clock, in milliseconds since 1970.
    at: i64,
    /// Only for this device.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    #[serde(flatten)]
    pub body: Body,
}

impl Message {
    /// Only these three are for every device.
    fn is_for(&self, device: &str) -> bool {
        match &self.to {
            Some(to) => to == device,
            None => matches!(
                self.body,
                Body::Hello { .. } | Body::State(_) | Body::Bye {}
            ),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    Connected(Outbox),
    Received(Box<Message>),
    /// A connection was lost, or couldn't be made. It connects again on its
    /// own.
    Lost,
    /// Another device has the same id. Always last.
    SameId,
    /// Woof Cloud doesn't know the code. Always last.
    UnknownCode,
}

/// Sends on one connection.
#[derive(Clone, Debug)]
pub struct Outbox {
    from: String,
    messages: mpsc::UnboundedSender<Message>,
}

impl Outbox {
    /// From the device with the id `from`, with where its messages come out.
    pub fn new(from: &str) -> (Self, mpsc::UnboundedReceiver<Message>) {
        let (messages, sent) = mpsc::unbounded_channel();
        let from = from.to_owned();
        (Self { from, messages }, sent)
    }

    /// To `to`, or to every device. Returns the message's id.
    pub fn send(&self, to: Option<&str>, body: Body) -> String {
        let id = random();
        let _ = self.messages.send(Message {
            from: self.from.clone(),
            id: id.clone(),
            at: to_millis(SystemTime::now()),
            to: to.map(str::to_owned),
            body,
        });
        id
    }
}

/// Why a connection ended.
#[derive(Debug, PartialEq)]
enum End {
    UnknownCode,
    SameId,
    Missing,
    /// After it was open this long.
    Lost(Duration),
    /// It didn't answer when it was checked.
    Silent,
    /// It must be tried again before the server answered.
    Retried,
}

/// Stays connected to the other devices with `code` until it's dropped.
/// `from` is this device's id. `check` tells it that the network or the
/// computer is back: it tries again at once, or checks its connection.
pub fn listen(
    server: String,
    code: SyncCode,
    from: String,
    check: &'static Notify,
) -> impl Stream<Item = Event> + Send + use<> {
    let (events, incoming) = mpsc::unbounded_channel();
    let run = stream::once(async move {
        let mut retry = FIRST_RETRY;
        loop {
            let end = connection(&server, &code, &from, &events, check).await;
            let wait = match end {
                End::UnknownCode => {
                    let _ = events.send(Event::UnknownCode);
                    return;
                }
                End::SameId => {
                    let _ = events.send(Event::Lost);
                    // The app connects again at once, with another id.
                    tokio::time::sleep(FIRST_RETRY).await;
                    let _ = events.send(Event::SameId);
                    return;
                }
                End::Retried => {
                    retry = FIRST_RETRY;
                    continue;
                }
                End::Silent => {
                    retry = FIRST_RETRY;
                    Duration::ZERO
                }
                End::Missing => MISSING_RETRY,
                End::Lost(lasted) => {
                    if lasted >= LAST_RETRY {
                        retry = FIRST_RETRY;
                    }
                    let wait = retry;
                    retry = (retry * 2).min(LAST_RETRY);
                    wait
                }
            };
            let _ = events.send(Event::Lost);
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                () = check.notified() => retry = FIRST_RETRY,
            }
        }
    })
    .filter_map(|()| async { None });
    let incoming = stream::unfold(incoming, |mut rx| async {
        rx.recv().await.map(|event| (event, rx))
    });
    stream::select(run, incoming)
}

async fn connection(
    server: &str,
    code: &SyncCode,
    from: &str,
    events: &mpsc::UnboundedSender<Event>,
    check: &Notify,
) -> End {
    let socket = match connect(server, code, from, check).await {
        Ok(socket) => socket,
        Err(end) => return end,
    };
    let opened = Instant::now();
    let (mut sink, mut source) = socket.split();
    let (outbox, mut messages) = Outbox::new(from);
    let _ = events.send(Event::Connected(outbox));
    let mut seen = HashSet::new();
    let mut heard = Instant::now();
    let mut ping = tokio::time::interval_at(opened + PING, PING);
    // By when something must come after a check.
    let mut answer = None;
    loop {
        let sent = tokio::select! {
            () = check.notified() => {
                answer.get_or_insert(Instant::now() + ANSWER);
                sink.send(Frame::text("ping")).await
            }
            () = tokio::time::sleep_until(answer.unwrap_or(heard + SILENCE)) => {
                if answer.is_some() {
                    return End::Silent;
                }
                break;
            }
            Some(message) = messages.recv() => {
                let Ok(text) = serde_json::to_vec(&message) else {
                    continue;
                };
                let frame = code.seal(BOX, &text).to_string();
                sink.send(Frame::text(frame)).await
            }
            _ = ping.tick() => sink.send(Frame::text("ping")).await,
            frame = source.next() => {
                heard = Instant::now();
                answer = None;
                match frame {
                    Some(Ok(Frame::Text(text))) => deliver(code, from, &text, &mut seen, events),
                    Some(Ok(Frame::Close(Some(close)))) if u16::from(close.code) == REPLACED => {
                        return End::SameId;
                    }
                    Some(Ok(Frame::Close(_)) | Err(_)) | None => break,
                    Some(Ok(_)) => {}
                }
                Ok(())
            }
        };
        if sent.is_err() {
            break;
        }
    }
    End::Lost(opened.elapsed())
}

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// Opens the relay's socket, or tells how the attempt ended.
async fn connect(server: &str, code: &SyncCode, from: &str, check: &Notify) -> Result<Socket, End> {
    let lost = End::Lost(Duration::ZERO);
    // "https" becomes "wss", "http" becomes "ws".
    let url = format!(
        "{}/api/sync/live/{CHANNEL}",
        server.replacen("http", "ws", 1)
    );
    let (Ok(mut request), Ok(mut token), Ok(id)) = (
        url.into_client_request(),
        HeaderValue::try_from(format!("Bearer {code}")),
        HeaderValue::try_from(from),
    ) else {
        return Err(lost);
    };
    token.set_sensitive(true);
    request.headers_mut().insert(AUTHORIZATION, token);
    request.headers_mut().insert(ID_HEADER, id);
    // It follows no redirect, so the code can't be sent on to another server.
    let connect = tokio::time::timeout(CONNECT, tokio_tungstenite::connect_async(request));
    let connected = tokio::select! {
        connected = connect => connected,
        () = check.notified() => return Err(End::Retried),
    };
    match connected {
        Ok(Ok((socket, _))) => Ok(socket),
        Ok(Err(Error::Http(answer))) => Err(match answer.status() {
            StatusCode::UNAUTHORIZED => End::UnknownCode,
            StatusCode::NOT_FOUND => End::Missing,
            _ => lost,
        }),
        _ => Err(lost),
    }
}

/// Passes on a frame for this device that it hasn't seen yet.
fn deliver(
    code: &SyncCode,
    from: &str,
    text: &str,
    seen: &mut HashSet<String>,
    events: &mpsc::UnboundedSender<Event>,
) {
    if let Some(message) = open(code, text)
        && message.from != from
        && message.is_for(from)
        && seen.insert(message.id.clone())
    {
        let _ = events.send(Event::Received(Box::new(message)));
    }
}

/// `None` when it isn't from a device with this code, or is of a newer kind.
fn open(code: &SyncCode, frame: &str) -> Option<Message> {
    let sealed = serde_json::from_str(frame).ok()?;
    serde_json::from_slice(&code.open(BOX, &sealed).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;
    use tokio::net::TcpListener;

    use super::*;

    fn song(id: &str) -> SongItem {
        SongItem {
            video_id: id.to_owned(),
            title: format!("Song {id}"),
            artists: vec![YTArtist {
                name: "Pup".into(),
                id: None,
            }],
            duration: 200,
            ..SongItem::default()
        }
    }

    fn queue(songs: usize, index: usize) -> Queue {
        let songs: Vec<_> = (0..songs).map(|n| song(&n.to_string())).collect();
        let mut queue = Queue::default();
        queue.set(&songs, index);
        queue.is_shuffle_on = true;
        queue
    }

    #[test]
    fn messages_look_as_the_iphone_sends_them() {
        let device = json!({"id": "a", "name": "Woof Phone", "kind": "phone", "new": 1});
        let read = |extra: serde_json::Value| {
            let mut message = json!({"from": "a", "id": "m", "at": 5, "future": [1]});
            let extra = extra.as_object().unwrap().clone();
            message.as_object_mut().unwrap().extend(extra);
            serde_json::from_value::<Message>(message).map(|message| message.body)
        };
        let state = read(json!({
            "type": "state", "device": device, "song": {"id": "s", "title": "S"},
            "playing": true, "position": 3, "duration": 60.5,
        }));
        let Ok(Body::State(state)) = state else {
            panic!("{state:?}");
        };
        assert_eq!((state.position, state.duration), (3.0, 60.5));
        assert_eq!(state.device.kind, Kind::Phone);
        let item: SongItem = state.song.unwrap().into();
        assert_eq!((item.video_id.as_str(), item.title.as_str()), ("s", "S"));
        let empty = read(json!({"type": "state", "device": device, "song": null}));
        assert!(matches!(empty, Ok(Body::State(State { song: None, .. }))));
        assert_eq!(read(json!({"type": "bye"})).unwrap(), Body::Bye {});
        assert_eq!(
            read(json!({"type": "take", "to": "b"})).unwrap(),
            Body::Take {}
        );
        let seek = json!({"type": "command", "to": "b", "action": "seek", "position": 12});
        let position = Some(12.0);
        let action = Action::Seek;
        assert_eq!(read(seek).unwrap(), Body::Command { action, position });
        let busy = read(json!({"type": "failed", "re": "r", "reason": "busy"}));
        let (re, reason) = ("r".to_owned(), Reason::Busy);
        assert_eq!(busy.unwrap(), Body::Failed { re, reason });
        assert!(read(json!({"type": "failed", "reason": "busy"})).is_err());
        let (queue, playing) = ("q".to_owned(), json!({"type": "playing", "queue": "q"}));
        assert_eq!(read(playing).unwrap(), Body::Playing { queue });
        let queue = json!({"type": "queue", "songs": [{"id": "s", "title": "S"}], "index": 0});
        let Ok(Body::Queue { re: None, songs }) = read(queue) else {
            panic!("not a queue");
        };
        assert_eq!((songs.songs[0].id.as_str(), songs.position), ("s", 0.0));
        let re = Some("take".to_owned());
        let sent = serde_json::to_value(Body::Queue { re, songs }).unwrap();
        assert_eq!(
            (&sent["type"], &sent["re"]),
            (&json!("queue"), &json!("take"))
        );
        assert_eq!(
            (&sent["index"], &sent["shuffle"]),
            (&json!(0), &json!(false))
        );
        assert!(read(json!({"type": "dance"})).is_err());

        let sent = serde_json::to_value(Message {
            from: "b".into(),
            id: "m".into(),
            at: 7,
            to: Some("a".into()),
            body: Body::Command {
                action: Action::Pause,
                position: None,
            },
        });
        let expected = json!({"from": "b", "id": "m", "at": 7, "to": "a", "type": "command", "action": "pause"});
        assert_eq!(sent.unwrap(), expected);
        let sent = serde_json::to_value(Song::from(&song("x"))).unwrap();
        assert_eq!(sent["artists"], json!([{"name": "Pup", "id": null}]));
        assert_eq!(
            (&sent["type"], &sent["albumId"]),
            (&json!(null), &json!(null))
        );
    }

    #[test]
    fn a_queue_keeps_its_song_and_fits_in_a_frame() {
        let sent = Songs::of(&queue(1000, 200), 9.0).unwrap();
        assert_eq!((sent.songs.len(), sent.index), (MOST_SONGS, MOST_BEFORE));
        assert_eq!(
            (sent.songs[sent.index].id.as_str(), sent.position),
            ("200", 9.0)
        );
        assert!(sent.shuffle && !sent.repeat);

        // Songs from files stay here.
        let mut local = queue(5, 3);
        Arc::make_mut(&mut local.songs)[1].video_id = "local-1".into();
        let sent = Songs::of(&local, 0.0).unwrap();
        let ids: Vec<_> = sent.songs.iter().map(|song| song.id.as_str()).collect();
        assert_eq!(
            (ids.as_slice(), sent.index),
            (["0", "2", "3", "4"].as_slice(), 2)
        );
        local.index = 1;
        assert_eq!(Songs::of(&local, 0.0), Err(Reason::Local));
        assert_eq!(Songs::of(&Queue::default(), 0.0), Err(Reason::Empty));

        for title in [2000, 4000] {
            let mut long = queue(300, 50);
            for song in Arc::make_mut(&mut long.songs) {
                song.title = "x".repeat(title);
            }
            let sent = Songs::of(&long, 0.0).unwrap();
            assert_eq!(sent.songs[sent.index].id, "50");
            let text = serde_json::to_string(&sent.songs).unwrap();
            assert!(text.len() <= MOST_BYTES + 1 && text.len() > MOST_BYTES - 2 * title);
        }
    }

    /// What the pretend relay sends: only "6" (once) and "7" are for "me".
    fn relay_frames(code: &SyncCode) -> Vec<String> {
        let message = |from: &str, id: &str, to: Option<&str>, body: Body| {
            let message = Message {
                from: from.into(),
                id: id.into(),
                at: 0,
                to: to.map(Into::into),
                body,
            };
            serde_json::to_vec(&message).unwrap()
        };
        let seal = |message: Vec<u8>| code.seal(BOX, &message).to_string();
        let stranger = SyncCode::parse("0000-0000-0000-0000").unwrap();
        vec![
            "pong".to_owned(),
            "{".to_owned(),
            stranger
                .seal(BOX, &message("a", "0", None, Body::Bye {}))
                .to_string(),
            code.seal("woofmusic.settings", &message("a", "1", None, Body::Bye {}))
                .to_string(),
            seal(br#"{"type":"dance","from":"a","id":"2","at":0}"#.to_vec()),
            seal(message("me", "3", None, Body::Bye {})),
            seal(message("a", "4", Some("other"), Body::Take {})),
            seal(message("a", "5", None, Body::Take {})),
            seal(message("a", "6", Some("me"), Body::Take {})),
            seal(message("a", "6", Some("me"), Body::Take {})),
            seal(message("a", "7", None, Body::Bye {})),
        ]
    }

    /// A pretend relay: what isn't for this device, comes twice or can't be
    /// opened isn't passed on. A lost connection is opened again.
    #[tokio::test(start_paused = true)]
    async fn devices_talk_through_the_relay_and_connect_again() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = format!("http://{}", listener.local_addr().unwrap());
        let code = SyncCode::parse("7KQ2-M9XD-4FHT-0WCB").unwrap();
        let relay = tokio::spawn({
            let code = code.clone();
            async move {
                let (tcp, _) = listener.accept().await.unwrap();
                let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
                let hello = ws.next().await.unwrap().unwrap().into_text().unwrap();
                let hello = open(&code, &hello).unwrap();
                assert!(matches!(hello.body, Body::Hello { .. }) && hello.from == "me");
                for frame in relay_frames(&code) {
                    ws.send(Frame::text(frame)).await.unwrap();
                }
                drop(ws);
                let (tcp, _) = listener.accept().await.unwrap();
                tokio_tungstenite::accept_async(tcp).await.unwrap()
            }
        });
        let check = Box::leak(Box::default());
        let mut events = Box::pin(listen(server, code, "me".into(), check));
        let Some(Event::Connected(outbox)) = events.next().await else {
            panic!("not connected");
        };
        outbox.send(
            None,
            Body::Hello {
                device: Device::this(None),
            },
        );
        for id in ["6", "7"] {
            let event = events.next().await;
            assert!(
                matches!(&event, Some(Event::Received(it)) if it.id == id),
                "{event:?}"
            );
        }
        assert!(matches!(events.next().await, Some(Event::Lost)));
        assert!(matches!(events.next().await, Some(Event::Connected(_))));
        relay.await.unwrap();
    }

    /// A check ends an hour's wait, and a connection that doesn't answer it.
    /// A device with the same id ends it all.
    #[tokio::test(start_paused = true)]
    // The handshake's callback sets the error's type.
    #[expect(clippy::result_large_err)]
    async fn a_check_connects_again_at_once() {
        use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
        use tokio_tungstenite::tungstenite::protocol::CloseFrame;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = format!("http://{}", listener.local_addr().unwrap());
        let code = SyncCode::parse("7KQ2-M9XD-4FHT-0WCB").unwrap();
        let check: &'static Notify = Box::leak(Box::default());
        let mut events = Box::pin(listen(server, code, "me".into(), check));
        let relay = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let missing = |_: &Request, _: Response| {
                let answer = Response::builder().status(StatusCode::NOT_FOUND);
                Err(answer.body(None).unwrap())
            };
            let refused = tokio_tungstenite::accept_hdr_async(tcp, missing).await;
            assert!(refused.is_err());

            let (tcp, _) = listener.accept().await.unwrap();
            let named = |request: &Request, answer: Response| {
                assert_eq!(request.headers()[ID_HEADER], "me");
                Ok(answer)
            };
            let silent = tokio_tungstenite::accept_hdr_async(tcp, named).await;
            let mut silent = silent.unwrap();
            let ping = silent.next().await.unwrap().unwrap();
            assert_eq!(ping.into_text().unwrap(), "ping");

            let (tcp, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
            let close = CloseFrame {
                code: REPLACED.into(),
                reason: "".into(),
            };
            ws.close(Some(close)).await.unwrap();
        });
        let start = Instant::now();
        assert!(matches!(events.next().await, Some(Event::Lost)));
        check.notify_one();
        assert!(matches!(events.next().await, Some(Event::Connected(_))));
        assert!(start.elapsed() < MISSING_RETRY);
        check.notify_one();
        let asked = Instant::now();
        assert!(matches!(events.next().await, Some(Event::Lost)));
        assert_eq!(asked.elapsed().as_secs(), ANSWER.as_secs());
        assert!(matches!(events.next().await, Some(Event::Connected(_))));
        let replaced = Instant::now();
        assert!(matches!(events.next().await, Some(Event::Lost)));
        assert!(matches!(events.next().await, Some(Event::SameId)));
        assert!(replaced.elapsed() >= FIRST_RETRY);
        assert!(events.next().await.is_none());
        relay.await.unwrap();
    }

    #[test]
    fn a_device_keeps_its_id_until_it_needs_another() {
        let path = std::env::temp_dir().join(format!("woofmusic-{}", random()));
        let first = Device::this(Some(&path)).id;
        assert_eq!(Device::this(Some(&path)).id, first);
        let second = Device::new_id(Some(&path));
        assert_ne!(first, second);
        assert_eq!(Device::this(Some(&path)).id, second);
        // Woof Cloud would refuse it.
        std::fs::write(&path, "not an id").unwrap();
        assert_ne!(Device::this(Some(&path)).id, "not an id");
        std::fs::remove_file(path).unwrap();
    }
}
