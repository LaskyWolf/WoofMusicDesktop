use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::client_fallback_chain::FallbackClient;
use super::stream_error::StreamError;
use super::stream_resolver::StreamCheck;
use crate::core::swiftytube_log::SwiftyTubeLog;
use crate::core::youtube_client::YouTubeClient;

/// What a client's "not playable" reason means for the clients after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnplayableKind {
    /// The session is rate-limited ("This content isn't available, try
    /// again later", per the yt-dlp wiki). Every direct client gives the same
    /// answer for this video, so asking the rest only adds requests.
    RateLimited,
    /// YouTube no longer serves this client version at all ("YouTube is no
    /// longer supported in this application or device").
    ClientRetired,
    /// "Sign in to confirm you're not a bot": YouTube refuses this session or
    /// connection for now.
    BotCheck,
    Other,
}

impl UnplayableKind {
    /// Swift `init(reason:)`.
    pub fn from_reason(reason: &str) -> Self {
        let text = reason.to_lowercase().replace('\u{2019}', "'");
        if text.contains("content isn't available") && text.contains("try again later") {
            Self::RateLimited
        } else if text.contains("no longer supported in this application") {
            Self::ClientRetired
        } else if text.contains("not a bot") {
            Self::BotCheck
        } else {
            Self::Other
        }
    }

    /// Swift `init(error:)`.
    pub fn from_error(error: &StreamError) -> Self {
        match error {
            StreamError::Unplayable { reason } => Self::from_reason(reason),
            _ => Self::Other,
        }
    }
}

/// Clients YouTube has said it no longer serves. The fallback loops skip
/// them for the rest of the connection instead of asking on every song.
#[derive(Debug, Default)]
pub struct RetiredClients {
    clients: Mutex<HashSet<YouTubeClient>>,
}

impl RetiredClients {
    pub fn contains(&self, client: &YouTubeClient) -> bool {
        self.lock().contains(client)
    }

    pub fn insert(&self, client: YouTubeClient) {
        if self.lock().insert(client) {
            SwiftyTubeLog::notice(&format!(
                "{} v{} is retired; skipping it from now on",
                client.client_name, client.client_version
            ));
        }
    }

    fn lock(&self) -> MutexGuard<'_, HashSet<YouTubeClient>> {
        self.clients.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(Clone, Copy)]
struct Health {
    consecutive_failures: u32,
    last_failure: Instant,
    cooldown_until: Instant,
}

/// Clients that keep failing (errors, URLs that don't open; not YouTube's answers about a video) go last for a while
pub struct FailingClients {
    health: Mutex<HashMap<YouTubeClient, Health>>,
    now: Box<dyn Fn() -> Instant + Send + Sync>,
}

impl Default for FailingClients {
    fn default() -> Self {
        Self::new(Instant::now)
    }
}

impl FailingClients {
    pub const FAILURES_BEFORE_COOLDOWN: u32 = 2;
    pub const COOLDOWN: Duration = Duration::from_secs(120);
    /// A URL that didn't open says more about the client than an error does
    pub const REJECTED_URL_COOLDOWN: Duration = Duration::from_secs(600);
    /// Failures older than this are forgotten, so a client isn't demoted forever
    pub const MEMORY: Duration = Duration::from_secs(600);
    /// Answers that condemn the URL itself (0: not a URL at all); 429 and 5xx are googlevideo's own trouble
    pub const BAD_URL_STATUSES: [u16; 4] = [0, 403, 404, 410];

    /// `now`: Swift default `ContinuousClock.now`.
    pub fn new(now: impl Fn() -> Instant + Send + Sync + 'static) -> Self {
        Self {
            health: Mutex::default(),
            now: Box::new(now),
        }
    }

    pub fn is_cooling_down(&self, client: &YouTubeClient) -> bool {
        let now = (self.now)();
        self.lock()
            .get(client)
            .is_some_and(|h| now < h.cooldown_until)
    }

    /// The chain in its own order, with clients cooling down moved to the end
    pub fn ordered(&self, chain: &[FallbackClient]) -> Vec<FallbackClient> {
        let now = (self.now)();
        let health = self.lock();
        let (cooling, mut ready): (Vec<_>, Vec<_>) = chain.iter().copied().partition(|entry| {
            health
                .get(&entry.client)
                .is_some_and(|h| now < h.cooldown_until)
        });
        if cooling.is_empty() || ready.is_empty() {
            return chain.to_vec();
        }
        let names: Vec<&str> = cooling.iter().map(|e| e.client.client_name).collect();
        SwiftyTubeLog::debug(&format!(
            "Trying {} last after repeated failures",
            names.join(", ")
        ));
        ready.extend(cooling);
        ready
    }

    pub fn succeeded(&self, client: &YouTubeClient) {
        self.lock().remove(client);
    }

    /// Swift default: `url_rejected: false`.
    pub fn failed(&self, client: &YouTubeClient, url_rejected: bool) {
        let now = (self.now)();
        let mut health = self.lock();
        let mut entry = health
            .get(client)
            .copied()
            .filter(|h| now.duration_since(h.last_failure) < Self::MEMORY)
            .unwrap_or(Health {
                consecutive_failures: 0,
                last_failure: now,
                cooldown_until: now,
            });
        entry.consecutive_failures += 1;
        entry.last_failure = now;
        let was_cooling = now < entry.cooldown_until;
        if url_rejected {
            entry.cooldown_until = entry.cooldown_until.max(now + Self::REJECTED_URL_COOLDOWN);
        } else if entry.consecutive_failures >= Self::FAILURES_BEFORE_COOLDOWN {
            entry.cooldown_until = entry.cooldown_until.max(now + Self::COOLDOWN);
        }
        health.insert(*client, entry);
        if !was_cooling && now < entry.cooldown_until {
            SwiftyTubeLog::notice(&format!(
                "{} keeps failing; trying it last for a while",
                client.client_name
            ));
        }
    }

    /// Swift `failed(_:after:)`. A URL that didn't open: a bad URL is the client's doing, a busy or
    /// unreachable server counts once. A cancelled check never gets here: its future is dropped.
    pub fn failed_after(&self, client: &YouTubeClient, check: StreamCheck) {
        match check {
            StreamCheck::Opens => {}
            StreamCheck::Refused { status } => {
                self.failed(client, Self::BAD_URL_STATUSES.contains(&status));
            }
            StreamCheck::Unreachable => self.failed(client, false),
        }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<YouTubeClient, Health>> {
        self.health.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Per-resolve bookkeeping shared by the fallback loops.
pub struct ChainProgress<'a> {
    retired: &'a RetiredClients,
    rate_limited: bool,
    /// The first bot check: why the song can't play, if no client can.
    pub bot_check: Option<String>,
}

impl<'a> ChainProgress<'a> {
    pub fn new(retired: &'a RetiredClients) -> Self {
        Self {
            retired,
            rate_limited: false,
            bot_check: None,
        }
    }

    /// Whether to skip `client` without asking it.
    pub fn should_skip(&self, client: &YouTubeClient) -> bool {
        if self.retired.contains(client) {
            return true;
        }
        // Web clients use PoTokens and still answer while the direct ones
        // are rate-limited, so only direct clients are skipped.
        self.rate_limited && !client.use_web_po_tokens
    }

    /// Records what a failed client's answer says about the rest, and about the
    /// client itself: YouTube's answer about the video isn't the client failing.
    /// Swift default: `failing: None`.
    pub fn note(
        &mut self,
        error: &StreamError,
        client: &YouTubeClient,
        failing: Option<&FailingClients>,
    ) {
        if let Some(failing) = failing
            && !matches!(error, StreamError::Unplayable { .. })
        {
            failing.failed(client, false);
        }
        match UnplayableKind::from_error(error) {
            UnplayableKind::RateLimited => {
                if !self.rate_limited {
                    SwiftyTubeLog::notice(&format!(
                        "{} says this session is rate-limited; skipping the other direct clients",
                        client.client_name
                    ));
                }
                self.rate_limited = true;
            }
            UnplayableKind::ClientRetired => self.retired.insert(*client),
            UnplayableKind::BotCheck => {
                if let StreamError::Unplayable { reason } = error {
                    self.bot_check.get_or_insert_with(|| reason.clone());
                }
            }
            UnplayableKind::Other => {}
        }
    }
}
