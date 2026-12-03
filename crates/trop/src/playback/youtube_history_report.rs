//! Trop/Playback/YouTubeHistoryReport.swift: tells YouTube Music about one
//! play, so it reaches the account's history that the History page and other
//! devices read.
//!
//! The reporting addresses come from a `player` request as the signed-in
//! client: the ones inside a stream's own response belong to the client that
//! resolved it, and are not tied to the account.
//!
//! Swift is an actor. Here the state sits behind a lock: `watch` decides
//! synchronously whether a report is due, and the caller sends it with `send`.

use std::collections::HashSet;
use std::hash::{BuildHasher, RandomState};
use std::sync::Mutex;
use std::time::SystemTime;

use reqwest::Url;
use serde_json::{Map, Value, json};
use swiftytube::networking::inner_tube_client::InnerTubeClient;
use swiftytube::networking::retry_policy::RetryPolicy;

use crate::utilities::connectivity::Connectivity;

/// How YouTube took the last report, for Diagnostics.
static LAST: Mutex<Option<(SystemTime, Result<(), String>)>> = Mutex::new(None);

pub struct YouTubeHistoryReport {
    video_id: String,
    /// YouTube's name for one viewing (`cpn`): 16 random characters, the same on every report.
    session: String,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    watchtime_url: Option<String>,
    /// Seconds of the play already reported.
    reported: f64,
}

impl YouTubeHistoryReport {
    /// Seconds between watch-time reports while a song plays.
    const INTERVAL: f64 = 30.0;

    pub fn new(video_id: &str) -> Self {
        const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let random = RandomState::new();
        let session = (0..16u64)
            .map(|i| CHARS[(random.hash_one(i) % CHARS.len() as u64) as usize] as char)
            .collect();
        Self {
            video_id: video_id.to_owned(),
            session,
            state: Mutex::default(),
        }
    }

    pub fn video_id(&self) -> &str {
        &self.video_id
    }

    /// How YouTube took the last report, and when. `None` before the first.
    pub fn last() -> Option<(SystemTime, Result<(), String>)> {
        LAST.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The play is already in the local history, so a failure is only logged
    /// and shown in Diagnostics.
    fn note(result: Result<(), String>) {
        if let Err(problem) = &result
            && !Connectivity::is_offline()
        {
            log::warn!("YouTube Music's history didn't get a play: {problem}");
        }
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some((SystemTime::now(), result));
    }

    /// Opens the play, then reports the first `seconds`. Silent when signed
    /// out. `false` when YouTube no longer takes the session as signed in:
    /// the play would reach nobody's history.
    pub async fn start(
        &self,
        client: &InnerTubeClient,
        signature_timestamp: Option<i64>,
        seconds: f64,
    ) -> bool {
        let auth = client.current_auth();
        if auth.sapisid.is_none() || auth.cookies.is_empty() {
            return true;
        }
        let Some(tracking) = self
            .fetch_tracking(client, signature_timestamp, auth.account_id())
            .await
        else {
            Self::note(Err("YouTube answered as if signed out".into()));
            return false;
        };
        self.open_play(client, &tracking).await;
        if let Some(url) = self.watch(seconds, true) {
            Self::send(client, url).await;
        }
        true
    }

    /// The play's tracking addresses; `None` when YouTube answers as if signed out.
    async fn fetch_tracking(
        &self,
        client: &InnerTubeClient,
        signature_timestamp: Option<i64>,
        account_id: Option<&str>,
    ) -> Option<Result<Value, String>> {
        // As Swift sends it. YouTube refuses some requests that name the
        // account, so without an answer it's asked again without the name.
        let mut tracking = Err(String::new());
        for account in account_id.map(Some).into_iter().chain([None]) {
            tracking = match self.player(client, signature_timestamp, account).await {
                Ok(answer) if is_signed_out(&answer) => return None,
                Ok(mut answer) => match answer.remove("playbackTracking") {
                    Some(tracking) => Ok(tracking),
                    None => Err(format!(
                        "no tracking addresses ({})",
                        answer["playabilityStatus"]["status"]
                    )),
                },
                Err(problem) => Err(problem),
            };
            if tracking.is_ok() {
                break;
            }
        }
        Some(tracking)
    }

    /// Keeps the watch-time address and reports the play's start.
    async fn open_play(&self, client: &InnerTubeClient, tracking: &Result<Value, String>) {
        let address = |key: &str| match tracking {
            Ok(tracking) => tracking[key]["baseUrl"].as_str(),
            Err(_) => None,
        };
        self.lock().watchtime_url = address("videostatsWatchtimeUrl").map(str::to_owned);
        let playback = address("videostatsPlaybackUrl")
            .and_then(|playback| self.address(playback, &[("cmt", text(0.0))]));
        match (playback, tracking) {
            (Some(url), _) => Self::send(client, url).await,
            (None, Err(problem)) => Self::note(Err(problem.clone())),
            (None, Ok(_)) => Self::note(Err("no usable tracking address".into())),
        }
    }

    /// Swift `SignedInnerTube.post("player", …)`.
    async fn player(
        &self,
        client: &InnerTubeClient,
        signature_timestamp: Option<i64>,
        account: Option<&str>,
    ) -> Result<Map<String, Value>, String> {
        let mut body = client.body(None, None);
        if let Some(account) = account {
            body["context"]["user"]["onBehalfOfUser"] = account.into();
        }
        body.insert("videoId".into(), self.video_id.as_str().into());
        body.insert("contentCheckOk".into(), true.into());
        body.insert("racyCheckOk".into(), true.into());
        if let Some(timestamp) = signature_timestamp {
            let playback = json!({
                "signatureTimestamp": timestamp,
                "html5Preference": "HTML5_PREF_WANTS",
            });
            body.insert(
                "playbackContext".into(),
                json!({"contentPlaybackContext": playback}),
            );
        }
        client
            .post("player", body, None, RetryPolicy::INNER_TUBE)
            .await
            .map_err(|error| error.to_string())
    }

    /// The report of the stretch since the last one, once it is long enough
    /// or when the song ends (`last`). `None` when nothing is due.
    pub fn watch(&self, seconds: f64, last: bool) -> Option<String> {
        let mut state = self.lock();
        let url = state.watchtime_url.clone()?;
        let step = if last { 1.0 } else { Self::INTERVAL };
        if seconds - state.reported < step {
            return None;
        }
        let start = state.reported;
        state.reported = seconds;
        drop(state);
        self.address(
            &url,
            &[
                ("st", text(start)),
                ("et", text(seconds)),
                ("cmt", text(seconds)),
                ("final", if last { "1" } else { "0" }.to_owned()),
            ],
        )
    }

    /// Opens a report address as the signed-in user.
    pub async fn send(client: &InnerTubeClient, url: String) {
        let sent = client.register_playback(&url, None, None).await;
        Self::note(sent.map_err(|error| error.to_string()));
    }

    /// `address` with `values`, the viewing and the page added. Only YouTube's
    /// own https addresses: they receive the sign-in.
    fn address(&self, address: &str, values: &[(&str, String)]) -> Option<String> {
        let mut url = Url::parse(address).ok()?;
        let host = url.host_str()?;
        if url.scheme() != "https" || !(host == "youtube.com" || host.ends_with(".youtube.com")) {
            return None;
        }
        let mut added: Vec<(&str, &str)> = values.iter().map(|(k, v)| (*k, v.as_str())).collect();
        added.push(("cpn", &self.session));
        added.push(("el", "detailpage"));
        let keys: HashSet<&str> = added.iter().map(|(key, _)| *key).collect();
        let kept: Vec<(String, String)> = url
            .query_pairs()
            .filter(|(key, _)| !keys.contains(key.as_ref()))
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect();
        url.query_pairs_mut()
            .clear()
            .extend_pairs(kept)
            .extend_pairs(added);
        Some(url.into())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Each answer says whether YouTube took the request as signed in.
fn is_signed_out(answer: &Map<String, Value>) -> bool {
    let services = answer
        .get("responseContext")
        .and_then(|context| context["serviceTrackingParams"].as_array());
    services
        .into_iter()
        .flatten()
        .filter_map(|service| service["params"].as_array())
        .flatten()
        .any(|param| param["key"] == "logged_in" && param["value"] == "0")
}

fn text(seconds: f64) -> String {
    format!("{seconds:.3}")
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use swiftytube::auth::auth_state::AuthState;
    use swiftytube::core::swiftytube_config::SwiftyTubeConfig;
    use swiftytube::networking::http_client::{HttpResponse, Session};

    use super::*;

    fn query(url: &str) -> Vec<(String, String)> {
        Url::parse(url)
            .unwrap()
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect()
    }

    fn value(url: &str, key: &str) -> Option<String> {
        query(url)
            .into_iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }

    #[test]
    fn watch_reports_every_30_seconds_and_at_the_end() {
        let report = YouTubeHistoryReport::new("v");
        // Nothing before `start` found the address.
        assert_eq!(report.watch(40.0, false), None);
        report.lock().watchtime_url =
            Some("https://s.youtube.com/api/stats/watchtime?ns=yt&el=embedded&docid=v".to_owned());

        let first = report.watch(31.0, false).unwrap();
        assert_eq!(value(&first, "st").as_deref(), Some("0.000"));
        assert_eq!(value(&first, "et").as_deref(), Some("31.000"));
        assert_eq!(value(&first, "final").as_deref(), Some("0"));
        // The page is replaced, not doubled; the address's own values stay.
        assert_eq!(value(&first, "el").as_deref(), Some("detailpage"));
        assert_eq!(query(&first).iter().filter(|(k, _)| k == "el").count(), 1);
        assert_eq!(value(&first, "docid").as_deref(), Some("v"));

        assert_eq!(report.watch(50.0, false), None);
        let last = report.watch(50.0, true).unwrap();
        assert_eq!(value(&last, "st").as_deref(), Some("31.000"));
        assert_eq!(value(&last, "final").as_deref(), Some("1"));
        // One viewing: the same `cpn` on every report.
        assert_eq!(value(&first, "cpn"), value(&last, "cpn"));
        assert_eq!(value(&last, "cpn").unwrap().len(), 16);
    }

    #[test]
    fn only_youtube_addresses_get_the_sign_in() {
        let report = YouTubeHistoryReport::new("v");
        assert!(
            report
                .address("https://evil.example/api?x=1", &[])
                .is_none()
        );
        assert!(report.address("http://s.youtube.com/api", &[]).is_none());
        assert!(report.address("https://notyoutube.com/api", &[]).is_none());
        assert!(report.address("https://youtube.com/api", &[]).is_some());
    }

    /// YouTube refuses the named account, so it's asked again without it. The
    /// report then goes to the play's own address, signed in.
    #[tokio::test]
    async fn a_play_is_opened_and_reported_as_the_account() {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let client = |logged_in: &'static str| {
            let asked = asked.clone();
            let mut auth = AuthState::guest();
            auth.cookies.insert("SID".into(), "pup".into());
            auth.sapisid = Some("sapisid".into());
            auth.data_sync_id = Some("pup||".into());
            let session = Session::mock(move |request| {
                let body = request.body().and_then(|body| body.as_bytes());
                let body: Value =
                    body.map_or(Value::Null, |body| serde_json::from_slice(body).unwrap());
                let refused = body["context"]["user"]["onBehalfOfUser"] == "pup";
                let answer = json!({
                    "responseContext": {"serviceTrackingParams": [
                        {"service": "GFEEDBACK", "params": [{"key": "logged_in", "value": logged_in}]},
                    ]},
                    "playbackTracking": {
                        "videostatsPlaybackUrl": {"baseUrl": "https://s.youtube.com/api/stats/playback?docid=v&ver=1"},
                        "videostatsWatchtimeUrl": {"baseUrl": "https://s.youtube.com/api/stats/watchtime?docid=v"},
                    },
                });
                asked.lock().unwrap().push((request, body));
                HttpResponse {
                    status: if refused { 400 } else { 200 },
                    data: answer.to_string().into_bytes(),
                    ..HttpResponse::default()
                }
            });
            InnerTubeClient::with_session(SwiftyTubeConfig::music(), auth, session)
        };
        let report = YouTubeHistoryReport::new("v");
        assert!(report.start(&client("1"), Some(20779), 31.0).await);
        let sent = std::mem::take(&mut *asked.lock().unwrap());
        assert_eq!(sent.len(), 4);
        let context = &sent[1].1["playbackContext"]["contentPlaybackContext"];
        assert_eq!(context["signatureTimestamp"], 20779);
        for ((request, _), path) in sent[2..].iter().zip(["playback", "watchtime"]) {
            assert!(request.url().path().ends_with(path));
            assert_eq!(
                query(request.url().as_str())
                    .iter()
                    .filter(|(k, _)| k == "ver")
                    .count(),
                1
            );
            assert!(request.headers().contains_key("Authorization"));
            assert!(!request.headers().contains_key("X-Goog-AuthUser"));
        }
        assert!(matches!(YouTubeHistoryReport::last(), Some((_, Ok(())))));

        assert!(!report.start(&client("0"), None, 31.0).await);
        assert_eq!(asked.lock().unwrap().len(), 2, "nothing is reported");
    }
}
