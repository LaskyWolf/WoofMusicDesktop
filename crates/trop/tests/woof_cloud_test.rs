//! The Woof Cloud client and the saved code, against servers on this computer
//! and keyring-core's in-memory mock store.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, Once};

use futures_util::StreamExt;
use keyring_core::{Entry, Error, mock};
use serde_json::{Value, json};
use swiftytube::streaming::playback_quality::AudioQuality;
use trop::audio::crossfade::TransitionSettings;
use trop::audio::now_playing::PlayerDefaults;
use trop::database::database_service::DatabaseService;
use trop::devices::{self, Body, Event, Songs};
use trop::history::history_view_model::HistoryViewModel;
use trop::networking::models::yt_item::SongItem;
use trop::playback::playback_state_service::{self, PlayRecord};
use trop::settings::play_sync;
use trop::settings::saved_session::{self, SavedSession};
use trop::settings::settings_store::SettingsStore;
use trop::settings::settings_sync::{Entries, SyncState, SyncedSettings};
use trop::settings::woof_cloud::{CodeStore, SyncCode, SyncError, WoofCloud};

const BLOB: &str = "woofmusic.settings";

fn code(text: &str) -> SyncCode {
    SyncCode::parse(text).unwrap()
}

fn entries(value: Value) -> Entries {
    serde_json::from_value(value).unwrap()
}

/// A fresh folder for `test`.
fn folder(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("woof-cloud-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn mock_store() {
    static MOCK: Once = Once::new();
    MOCK.call_once(|| keyring_core::set_default_store(mock::Store::new().unwrap()));
}

/// Hands each request, one per connection, to `answer`. Returns its address.
fn serve(answer: impl Fn(String) -> Vec<u8> + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let server = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(&stream);
            let (mut request, mut length) = (String::new(), 0);
            while !request.ends_with("\r\n\r\n") {
                let start = request.len();
                if reader.read_line(&mut request).unwrap() == 0 {
                    break;
                }
                let line = request[start..].to_lowercase();
                if let Some(value) = line.strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            request.push_str(std::str::from_utf8(&body).unwrap());
            stream.write_all(&answer(request)).unwrap();
        }
    });
    server
}

fn response(status: &str, body: Value) -> Vec<u8> {
    let body = body.to_string();
    let length = body.len();
    format!("HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {length}\r\n\r\n{body}")
        .into_bytes()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_conflict_is_merged_and_sent_again_three_times() {
    let mine = entries(json!({"mine": {"v": 1, "t": 5}}));
    let theirs = |n: usize| json!({"format": 1, "values": {"theirs": {"v": n, "t": n}}});
    let account = code("7KQ2-M9XD-4FHT-0WCB");

    for (conflicts, expected_puts) in [(3, 4), (4, 4)] {
        let puts = Arc::new(Mutex::new(Vec::<Value>::new()));
        let server = serve({
            let (puts, account) = (puts.clone(), account.clone());
            move |request| {
                let (head, body) = request.split_once("\r\n\r\n").unwrap();
                assert!(head.contains("uthorization: Bearer 7KQ2-M9XD-4FHT-0WCB"));
                assert_eq!(head.matches("7KQ2").count(), 1);
                if head.starts_with("GET") {
                    return response("404 Not Found", json!({}));
                }
                let mut puts = puts.lock().unwrap();
                puts.push(serde_json::from_str(body).unwrap());
                match puts.len() {
                    n if n > conflicts => response("200 OK", json!({"version": 9})),
                    // Deleted since the last answer.
                    2 => response("409 Conflict", json!({"error": "", "current": null})),
                    n => {
                        let data = account.seal(BLOB, theirs(n).to_string().as_bytes());
                        let current = json!({"data": data, "version": n + 10, "updatedAt": 0});
                        response("409 Conflict", json!({"error": "", "current": current}))
                    }
                }
            }
        });
        let result = WoofCloud::new(server).sync(&account, &mine).await;
        let puts = puts.lock().unwrap();
        assert_eq!(puts.len(), expected_puts);
        let versions: Vec<_> = puts.iter().map(|put| &put["baseVersion"]).collect();
        assert_eq!(versions, [0, 11, 0, 13]);
        if conflicts == 3 {
            let merged = entries(json!({"mine": {"v": 1, "t": 5}, "theirs": {"v": 3, "t": 3}}));
            assert_eq!(result, Ok(merged.clone()));
            let sent = account.open(BLOB, &puts[3]["data"]).unwrap();
            let sent: Value = serde_json::from_slice(&sent).unwrap();
            assert_eq!(sent, json!({"format": 1, "values": merged}));
        } else {
            assert_eq!(result, Err(SyncError::Busy));
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_code_follows_no_redirect_and_unreadable_data_is_never_replaced() {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let elsewhere = serve({
        let asked = asked.clone();
        move |request| {
            asked.lock().unwrap().push(request);
            response("200 OK", json!({}))
        }
    });
    let server = serve(move |_| {
        format!("HTTP/1.1 307 Temporary Redirect\r\nLocation: {elsewhere}/\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
            .into_bytes()
    });
    let (cloud, account) = (WoofCloud::new(server), code("7KQ2-M9XD-4FHT-0WCB"));
    let no_answer = Some(SyncError::NoAnswer);
    assert_eq!(cloud.check(&account).await.err(), no_answer);
    assert_eq!(cloud.make_code().await.err(), no_answer);
    let synced = cloud.sync(&account, &Entries::new()).await;
    assert_eq!(synced.err(), no_answer);
    assert!(asked.lock().unwrap().is_empty());

    let newer = account.seal(BLOB, br#"{"format":2,"values":{}}"#);
    let other = code("0000-0000-0000-0000").seal(BLOB, br#"{"format":1,"values":{}}"#);
    for (data, error) in [
        (newer, SyncError::UpdateNeeded),
        (other, SyncError::Unreadable),
    ] {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let server = serve({
            let asked = asked.clone();
            move |request| {
                asked.lock().unwrap().push(request);
                response(
                    "200 OK",
                    json!({"data": data, "version": 1, "updatedAt": 0}),
                )
            }
        });
        let mine = entries(json!({"mine": {"v": 1, "t": 5}}));
        let result = WoofCloud::new(server).sync(&account, &mine).await;
        assert_eq!(result, Err(error));
        let asked = asked.lock().unwrap();
        assert!(asked.len() == 1 && asked[0].starts_with("GET "));
    }
}

#[test]
fn a_code_is_replaced_only_when_the_store_still_holds_the_known_one() {
    mock_store();
    let (first, second) = (code("1111-1111-1111-1111"), code("2222-2222-2222-2222"));
    let state = folder("replace").join("settings_sync.json");
    std::fs::write(&state, "{}").unwrap();
    let store = CodeStore::new("replace");
    let entry = Entry::new(CodeStore::SERVICE, "replace").unwrap();
    let locked = || {
        let saved: &mock::Cred = entry.as_any().downcast_ref().unwrap();
        saved.set_error(Error::Invalid("store".into(), "locked".into()));
    };

    assert_eq!(store.load(), Ok(None));
    assert_eq!(store.replace(None, &first, None), Ok(()));

    locked();
    assert_eq!(store.load(), Err(SyncError::SecretStore));
    locked();
    let replaced = store.replace(Some(&first), &second, Some(&state));
    assert_eq!(replaced, Err(SyncError::SecretStore));
    for known in [None, Some(&second)] {
        assert_eq!(store.expect(known), Err(SyncError::OtherCode));
        let replaced = store.replace(known, &second, Some(&state));
        assert_eq!(replaced, Err(SyncError::OtherCode));
    }
    // A state that can't be deleted would give the new code the old one's times.
    let stuck = state.parent();
    let replaced = store.replace(Some(&first), &second, stuck);
    assert_eq!(replaced, Err(SyncError::DataFolder));
    assert_eq!(store.load(), Ok(Some(first.clone())));
    assert!(state.exists());

    let replaced = store.replace(Some(&first), &second, Some(&state));
    assert_eq!(replaced, Ok(()));
    assert_eq!(store.load(), Ok(Some(second)));
    assert!(!state.exists());
    std::fs::remove_dir_all(state.parent().unwrap()).unwrap();
}

/// One computer: its own folder and its own code, read again for every step
/// as after a restart.
struct Device {
    dir: PathBuf,
    store: CodeStore,
}

impl Device {
    fn new(name: &str) -> Self {
        Self {
            dir: folder(name),
            store: CodeStore::new(name),
        }
    }

    fn state(&self) -> SyncState {
        SyncState::load(&self.dir.join("sync.json"))
    }

    fn settings(&self) -> SyncedSettings {
        SyncedSettings {
            prefs: SettingsStore::load(&self.dir.join("prefs.json")),
            transitions: TransitionSettings::load(&self.dir.join("transitions.json")),
            skip_non_music: PlayerDefaults::load(&self.dir.join("player.json")).skip_non_music,
        }
    }

    fn save(&self, settings: &SyncedSettings, state: &SyncState) {
        let path = |name| self.dir.join(name);
        settings.prefs.save(&path("prefs.json")).unwrap();
        let transitions = &settings.transitions;
        transitions.save(&path("transitions.json")).unwrap();
        let mut player = PlayerDefaults::load(&path("player.json"));
        player.skip_non_music = settings.skip_non_music;
        player.save(&path("player.json")).unwrap();
        state.save(&path("sync.json")).unwrap();
    }

    /// Changes the settings at `now`, offline.
    fn edit(&self, now: i64, edit: impl FnOnce(&mut SyncedSettings)) {
        let (mut settings, mut state) = (self.settings(), self.state());
        edit(&mut settings);
        if self.store.load().unwrap().is_some() {
            state.capture(&settings, now);
        }
        self.save(&settings, &state);
    }

    async fn sync(&self, cloud: &WoofCloud, now: i64) -> Result<SyncedSettings, SyncError> {
        let code = self.store.load()?.expect("the device has a code");
        loop {
            let (mut settings, mut state) = (self.settings(), self.state());
            let entries = state.capture(&settings, now).clone();
            self.save(&settings, &state);
            let merged = cloud.sync(&code, &entries).await?;
            let again = state.finish(&mut settings, &merged, now);
            self.save(&settings, &state);
            if !again {
                return Ok(settings);
            }
        }
    }
}

/// Runs `seal` or `open` of Woof Cloud's `scripts/sync-crypto.mjs`.
fn reference(function: &str, code: &SyncCode, value: &Value) -> Value {
    const SCRIPT: &str = "
        import { readFileSync } from 'node:fs';
        const crypto = await import(process.env.WOOF_CLOUD_DIR + '/scripts/sync-crypto.mjs');
        const { name, code, blob, value } = JSON.parse(readFileSync(0, 'utf8'));
        console.log(JSON.stringify(await crypto[name](code, blob, value)));";
    let mut node = Command::new("node")
        .args(["--input-type=module", "--eval", SCRIPT])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let input = json!({"name": function, "code": code.to_string(), "blob": BLOB, "value": value});
    let mut stdin = node.stdin.take().unwrap();
    stdin.write_all(input.to_string().as_bytes()).unwrap();
    drop(stdin);
    let output = node.wait_with_output().unwrap();
    assert!(output.status.success());
    serde_json::from_slice(&output.stdout).unwrap()
}

/// Woof Cloud's address, from `WOOF_CLOUD_URL`.
fn local_server() -> (String, std::net::SocketAddr) {
    let server = std::env::var("WOOF_CLOUD_URL").expect("WOOF_CLOUD_URL is set");
    let address = server.strip_prefix("http://").unwrap();
    let socket: std::net::SocketAddr = address.parse().expect("an IP address and a port");
    assert!(socket.ip().is_loopback(), "only a server on this computer");
    (server, socket)
}

/// Two computers and an iPhone (played by `sync-crypto.mjs`) share an account
/// on the real Worker, run on this computer:
///
/// ```sh
/// # In a copy of Woof Cloud's folder:
/// npx wrangler d1 execute woof-cloud --local --file schema.sql
/// npx wrangler dev --local --port 8799
/// # Here:
/// WOOF_CLOUD_URL=http://127.0.0.1:8799 WOOF_CLOUD_DIR=/path/to/the/copy \
///     cargo test -p trop --test woof_cloud_test -- --ignored
/// ```
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Woof Cloud running on this computer"]
async fn devices_share_their_settings_through_the_real_worker() {
    let (server, socket) = local_server();
    mock_store();
    let cloud = WoofCloud::new(&server);
    let (a, b) = (Device::new("a"), Device::new("b"));

    // The first device uploads its settings.
    a.edit(1, |s| {
        s.prefs.audio_quality = AudioQuality::High;
        s.prefs.content_country = "IT".into();
        s.transitions.set_crossfade(true);
        s.skip_non_music = !s.skip_non_music;
    });
    let account = cloud.make_code().await.unwrap();
    let state = a.dir.join("sync.json");
    assert_eq!(a.store.replace(None, &account, Some(&state)), Ok(()));
    let first = a.sync(&cloud, 1000).await.unwrap();

    let live = Live {
        url: format!("{server}/api/sync/blobs/{BLOB}"),
        server,
        socket,
        cloud,
        account,
        http: reqwest::Client::new(),
        a,
        b,
    };
    live.first_upload_opens_with_the_reference().await;
    live.second_device_joins(&first).await;
    live.offline_edits_combine().await;
    live.a_conflict_retries_and_combines().await;
    live.simultaneous_syncs_combine().await;
    live.unknown_iphone_values_survive().await;
    live.plays_reach_both_computers().await;
    live.deleted_account_changes_nothing().await;

    for device in [live.a, live.b] {
        std::fs::remove_dir_all(device.dir).unwrap();
    }
}

/// Two devices on one account of the Worker run on this computer.
struct Live {
    server: String,
    socket: std::net::SocketAddr,
    cloud: WoofCloud,
    account: SyncCode,
    http: reqwest::Client,
    /// The settings blob.
    url: String,
    a: Device,
    b: Device,
}

impl Live {
    /// The settings blob opened with the reference, and its version.
    async fn read(&self) -> (Value, Value) {
        let request = self.http.get(&self.url).bearer_auth(&self.account);
        let blob: Value = request.send().await.unwrap().json().await.unwrap();
        let document = reference("open", &self.account, &blob["data"]);
        assert_eq!(document["format"], 1);
        (document["values"].clone(), blob["version"].clone())
    }

    /// What Rust sealed opens with the reference.
    async fn first_upload_opens_with_the_reference(&self) {
        let (a, cloud) = (&self.a, &self.cloud);
        let (values, version) = self.read().await;
        assert_eq!(version, 1);
        assert_eq!(
            values["settings.audioQuality"],
            json!({"v": "high", "t": 0})
        );
        assert_eq!(
            values["settings.contentCountry"],
            json!({"v": "IT", "t": 0})
        );
        // A sync without changes saves nothing.
        a.sync(cloud, 1001).await.unwrap();
        assert_eq!(self.read().await.1, 1);
    }

    /// The second one joins: it takes them, and adds what only it has.
    async fn second_device_joins(&self, first: &SyncedSettings) {
        let (a, b, cloud, account) = (&self.a, &self.b, &self.cloud, &self.account);
        b.edit(5000, |s| {
            s.prefs.audio_quality = AudioQuality::Low;
            s.prefs.hide_explicit = true;
        });
        let wrong = code("0000-0000-0000-0000");
        assert_eq!(cloud.check(&wrong).await, Err(SyncError::UnknownCode));
        assert_eq!(cloud.check(account).await, Ok(()));
        let state = b.dir.join("sync.json");
        assert_eq!(b.store.replace(None, account, Some(&state)), Ok(()));
        let joined = b.sync(cloud, 6000).await.unwrap();
        assert_eq!(joined.prefs.audio_quality, AudioQuality::High);
        assert_eq!(joined.prefs.content_country, "IT");
        assert!(joined.transitions.crossfade_enabled && joined.prefs.hide_explicit);
        assert_eq!(joined.skip_non_music, first.skip_non_music);
        assert!(a.sync(cloud, 6001).await.unwrap().prefs.hide_explicit);
    }

    /// Offline edits of different settings combine; of two edits of one
    /// setting the newer wins, even when it syncs first.
    async fn offline_edits_combine(&self) {
        let (a, b, cloud) = (&self.a, &self.b, &self.cloud);
        a.edit(7000, |s| s.prefs.lyrics_offset_seconds = 1.5);
        b.edit(7001, |s| s.transitions.set_auto_mix(true));
        a.sync(cloud, 7002).await.unwrap();
        b.sync(cloud, 7003).await.unwrap();
        a.sync(cloud, 7004).await.unwrap();
        for device in [a, b] {
            let settings = device.settings();
            assert_eq!(settings.prefs.lyrics_offset_seconds, 1.5);
            assert!(settings.transitions.auto_mix_enabled);
            assert!(!settings.transitions.crossfade_enabled);
        }

        a.edit(8000, |s| s.prefs.audio_quality = AudioQuality::Auto);
        b.edit(8001, |s| s.prefs.audio_quality = AudioQuality::Low);
        b.sync(cloud, 8002).await.unwrap();
        a.sync(cloud, 8003).await.unwrap();
        b.sync(cloud, 8004).await.unwrap();
        for device in [a, b] {
            assert_eq!(device.settings().prefs.audio_quality, AudioQuality::Low);
        }
    }

    /// `b` saves between `a`'s read and its save: a real 409, then both combine.
    async fn a_conflict_retries_and_combines(&self) {
        let (a, b, cloud) = (&self.a, &self.b, &self.cloud);
        a.edit(9000, |s| s.prefs.content_country = "FR".into());
        b.edit(9001, |s| s.prefs.hide_explicit = false);
        let statuses = Arc::new(Mutex::new(Vec::new()));
        let between = self.syncing_b_before_the_first_put(statuses.clone());
        let raced = a.sync(&WoofCloud::new(between), 9003).await.unwrap();
        assert_eq!(*statuses.lock().unwrap(), ["409", "200"]);
        assert!(!raced.prefs.hide_explicit);
        assert_eq!(
            b.sync(cloud, 9004).await.unwrap().prefs.content_country,
            "FR"
        );
        let (values, _) = self.read().await;
        assert_eq!(values["settings.contentCountry"]["v"], "FR");
    }

    /// A proxy to the Worker that syncs `b` before passing on the first
    /// PUT, and notes each PUT's status.
    fn syncing_b_before_the_first_put(&self, statuses: Arc<Mutex<Vec<String>>>) -> String {
        let runtime = tokio::runtime::Handle::current();
        let (cloud, dir, store) = (self.cloud.clone(), self.b.dir.clone(), self.b.store.clone());
        let b = Device { dir, store };
        let socket = self.socket;
        serve(move |request| {
            let put = request.starts_with("PUT ");
            if put && statuses.lock().unwrap().is_empty() {
                runtime.block_on(b.sync(&cloud, 9002)).unwrap();
            }
            let request = request.replacen("\r\n", "\r\nConnection: close\r\n", 1);
            let mut worker = TcpStream::connect(socket).unwrap();
            worker.write_all(request.as_bytes()).unwrap();
            let mut answer = Vec::new();
            worker.read_to_end(&mut answer).unwrap();
            if put {
                let status = String::from_utf8_lossy(&answer[9..12]).into_owned();
                statuses.lock().unwrap().push(status);
            }
            answer
        })
    }

    /// Both sync at the same moment.
    async fn simultaneous_syncs_combine(&self) {
        let (a, b, cloud) = (&self.a, &self.b, &self.cloud);
        a.edit(9100, |s| {
            s.prefs.show_quick_picks = !s.prefs.show_quick_picks
        });
        b.edit(9101, |s| s.prefs.persist_queue = !s.prefs.persist_queue);
        let (one, two) = tokio::join!(a.sync(cloud, 9102), b.sync(cloud, 9103));
        let (picks, queue) = (
            one.unwrap().prefs.show_quick_picks,
            two.unwrap().prefs.persist_queue,
        );
        a.sync(cloud, 9104).await.unwrap();
        b.sync(cloud, 9105).await.unwrap();
        for device in [a, b] {
            let prefs = device.settings().prefs;
            assert_eq!(
                (prefs.show_quick_picks, prefs.persist_queue),
                (picks, queue)
            );
        }
    }

    /// The iPhone saves values this app doesn't know, doesn't offer or can't
    /// read; they survive this app's next save.
    async fn unknown_iphone_values_survive(&self) {
        let (a, b, cloud, account) = (&self.a, &self.b, &self.cloud, &self.account);
        let before = a.settings();
        let (mut values, version) = self.read().await;
        let odd = json!({
            "settings.leftHandedTabBar": {"v": true, "t": 10000},
            "settings.fromTheFuture": {"v": {"list": [1, 2.5, null, "é"]}, "t": 10001},
            "settings.defaultTab": {"v": 1, "t": 10002},
            "settings.hideExplicit": {"v": "yes", "t": 10003},
            "settings.audioQuality": {"v": "loudest", "t": 10004},
        });
        for (key, entry) in odd.as_object().unwrap() {
            values[key] = entry.clone();
        }
        values["settings.contentCountry"] = json!({"v": "IT", "t": 10005});
        let document = json!({"format": 1, "values": values});
        let body = json!({
            "data": reference("seal", account, &document),
            "baseVersion": version,
        });
        let request = self.http.put(&self.url).bearer_auth(account).json(&body);
        assert!(request.send().await.unwrap().status().is_success());
        for device in [a, b] {
            let prefs = device.sync(cloud, 10006).await.unwrap().prefs;
            assert_eq!(prefs.content_country, "IT");
            assert_eq!(prefs.default_tab, before.prefs.default_tab);
            assert_eq!(prefs.hide_explicit, before.prefs.hide_explicit);
            assert_eq!(prefs.audio_quality, before.prefs.audio_quality);
        }

        a.edit(11000, |s| {
            s.prefs.gapless_playback = !s.prefs.gapless_playback;
        });
        a.sync(cloud, 11001).await.unwrap();
        let (values, _) = self.read().await;
        assert_eq!(values["settings.gaplessPlayback"]["t"], 11000);
        for (key, entry) in odd.as_object().unwrap() {
            assert_eq!(&values[key], entry, "{key}");
        }
    }

    /// The plays of one Google account on `device`, synced through the cloud.
    async fn sync_plays(
        &self,
        device: &Device,
        db: &Arc<DatabaseService>,
    ) -> (bool, Result<(), SyncError>) {
        let saved = device.dir.join("play_sync.json");
        play_sync::sync(&self.cloud, &self.account, PLAYS_ID, db.clone(), &saved).await
    }

    /// Every blob's key and version.
    async fn versions(&self) -> Vec<(String, u64)> {
        let list = self.cloud.list(&self.account).await.unwrap();
        list.into_iter()
            .map(|blob| (blob.key, blob.version))
            .collect()
    }

    /// Both computers' plays end up on both, and a deleted one on neither.
    async fn plays_reach_both_computers(&self) {
        let (a, b) = (&self.a, &self.b);
        let dbs = [(); 2].map(|()| Arc::new(DatabaseService::open_in_memory()));
        for (db, song) in dbs.iter().zip(["a", "b"]) {
            save_two_plays(db, song);
        }
        let [ours, theirs] = &dbs;
        // At the same moment: one of them gets a 409.
        let (one, two) = tokio::join!(self.sync_plays(a, ours), self.sync_plays(b, theirs));
        assert!(one.1.is_ok() && two.1.is_ok());
        self.sync_plays(a, ours).await.1.unwrap();
        self.sync_plays(b, theirs).await.1.unwrap();
        let both =
            [("Song a", 30_000), ("Song b", 30_000)].map(|(title, ms)| (title.to_owned(), ms, ms));
        assert_eq!(played(ours), both);
        assert_eq!(played(theirs), both);
        let before = self.versions().await;
        let prefix = format!("woofmusic.plays.{}.", self.account.account_name(PLAYS_ID));
        assert!(before.iter().any(|(key, _)| key.starts_with(&prefix)));
        assert_eq!(self.sync_plays(a, ours).await, (false, Ok(())));
        assert_eq!(self.versions().await, before, "nothing new is saved");
        self.longer_and_deleted_plays_sync(ours, theirs).await;
    }

    /// A longer play, and one deleted on the other computer; then a new
    /// database and another Google account.
    async fn longer_and_deleted_plays_sync(
        &self,
        ours: &Arc<DatabaseService>,
        theirs: &Arc<DatabaseService>,
    ) {
        let (a, b) = (&self.a, &self.b);
        let of = "SELECT id FROM event WHERE song_id = ?";
        let event = |db: &DatabaseService, song: &str| -> i64 {
            db.read(|db| db.query_row(of, [song], |row| row.get(0)))
                .unwrap()
        };
        ours.add_play_time("a", Some(event(ours, "a")), 12_000)
            .unwrap();
        HistoryViewModel::delete_events(theirs, &[event(theirs, "b")]).unwrap();
        assert_eq!(self.sync_plays(a, ours).await, (false, Ok(())));
        assert_eq!(self.sync_plays(b, theirs).await, (true, Ok(())));
        assert_eq!(self.sync_plays(a, ours).await, (true, Ok(())));
        let left = [("Song a".to_owned(), 42_000, 42_000)];
        assert_eq!(played(ours), left);
        assert_eq!(played(theirs), left);

        // A new database with the old state gets its plays back, not the deleted one.
        let lost = Arc::new(DatabaseService::open_in_memory());
        assert_eq!(self.sync_plays(a, &lost).await, (true, Ok(())));
        assert_eq!(played(&lost), left);
        // Another Google account with the same code has its own plays.
        let other = Arc::new(DatabaseService::open_in_memory());
        let state = a.dir.join("other.json");
        let synced = play_sync::sync(
            &self.cloud,
            &self.account,
            "cat@example.com",
            other.clone(),
            &state,
        );
        assert_eq!(synced.await, (false, Ok(())));
        assert!(played(&other).is_empty());
    }

    /// The account is gone: a 401, and nothing on the device changes.
    async fn deleted_account_changes_nothing(&self) {
        let (a, account) = (&self.a, &self.account);
        let (settings, state) = (a.settings(), a.state());
        let request = self
            .http
            .delete(format!("{}/api/sync/account", self.server));
        let deleted = request.bearer_auth(account).send().await.unwrap();
        assert_eq!(deleted.status(), 204);
        let gone = a.sync(&self.cloud, 12000).await;
        assert_eq!(gone.err(), Some(SyncError::UnknownCode));
        assert!(a.settings().prefs == settings.prefs && a.state() == state);
        assert!(a.settings().transitions == settings.transitions);
        assert_eq!(a.settings().skip_non_music, settings.skip_non_music);
        assert_eq!(a.store.load(), Ok(Some(account.clone())));
    }
}

/// The Google account whose plays sync in the live test.
const PLAYS_ID: &str = "Pup@Example.com";

/// Each play's title, play time and total play time, by title.
fn played(db: &DatabaseService) -> Vec<(String, i64, i64)> {
    let sql = "SELECT title, play_time, total_play_time FROM event
               JOIN song ON song.id = song_id ORDER BY title";
    db.read(|db| {
        db.prepare(sql)?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect()
    })
    .unwrap()
}

/// "Song `song`" played for 30 s, as a play time and a playback.
fn save_two_plays(db: &DatabaseService, song: &str) {
    let song = SongItem {
        video_id: song.into(),
        title: format!("Song {song}"),
        ..SongItem::default()
    };
    let records = [
        PlayRecord::PlayTime {
            video_id: song.video_id.clone(),
            event: Default::default(),
            ms: 30_000,
        },
        PlayRecord::Playback {
            video_id: song.video_id.clone(),
            event: Default::default(),
            ms: 30_000,
        },
    ];
    playback_state_service::save(db, Some(&song), &records).unwrap();
}

/// Music moves from one device to another through the real Worker. Run it as
/// the test above.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Woof Cloud running on this computer"]
async fn devices_move_music_through_the_real_worker() {
    let (server, _) = local_server();
    let account = WoofCloud::new(&server).make_code().await.unwrap();
    // Both run all the time, as in the app.
    let connect = |id: &str| {
        let check = Box::leak(Box::default());
        let (server, account) = (server.clone(), account.clone());
        let mut events = Box::pin(devices::listen(server, account, id.into(), check));
        let (sender, received) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Some(event) = events.next().await {
                let _ = sender.send(event);
            }
        });
        received
    };
    async fn next(events: &mut tokio::sync::mpsc::UnboundedReceiver<Event>) -> Event {
        let wait = std::time::Duration::from_secs(20);
        let event = tokio::time::timeout(wait, events.recv()).await;
        event.expect("an answer").expect("still connected")
    }
    let (mut phone, mut computer) = (connect("phone"), connect("computer"));
    let Event::Connected(from_phone) = next(&mut phone).await else {
        panic!("the phone isn't connected");
    };
    let Event::Connected(from_computer) = next(&mut computer).await else {
        panic!("the computer isn't connected");
    };

    let take = from_computer.send(Some("phone"), Body::Take {});
    let Event::Received(asked) = next(&mut phone).await else {
        panic!("nothing was asked");
    };
    assert_eq!((&asked.id, &asked.body), (&take, &Body::Take {}));
    let mut queue = trop::audio::now_playing::Queue::default();
    let songs = ["a", "b"].map(|id| SongItem {
        video_id: id.into(),
        title: format!("Sòng {id} 🐶"),
        ..SongItem::default()
    });
    queue.set(&songs, 1);
    let songs = Songs::of(&queue, 42.5).unwrap();
    let answer = Body::Queue {
        re: Some(take),
        songs: songs.clone(),
    };
    let queue = from_phone.send(Some(&asked.from), answer.clone());
    let Event::Received(received) = next(&mut computer).await else {
        panic!("no queue came");
    };
    assert_eq!((&received.id, &received.body), (&queue, &answer));
    let playing = Body::Playing { queue };
    from_computer.send(Some("phone"), playing.clone());
    let Event::Received(answer) = next(&mut phone).await else {
        panic!("no answer came");
    };
    assert_eq!(answer.body, playing);

    // The newest session stays, whoever saves last.
    let cloud = WoofCloud::new(&server);
    let session = |at| SavedSession::new(at, devices::Device::this(None), songs.clone());
    let (older, newer) = (session(5), session(6));
    let sync = |mine| saved_session::sync(&cloud, &account, mine);
    assert_eq!(sync(None).await, Ok(None));
    assert_eq!(sync(Some(&older)).await, Ok(Some(older.clone())));
    assert_eq!(sync(Some(&newer)).await, Ok(Some(newer.clone())));
    assert_eq!(sync(Some(&older)).await, Ok(Some(newer.clone())));
    assert_eq!(sync(None).await, Ok(Some(newer)));

    // Without its account, the code is no longer known.
    let request = reqwest::Client::new().delete(format!("{server}/api/sync/account"));
    let deleted = request.bearer_auth(&account).send().await.unwrap();
    assert_eq!(deleted.status(), 204);
    assert!(matches!(next(&mut phone).await, Event::Lost));
    assert!(matches!(next(&mut phone).await, Event::UnknownCode));
}
