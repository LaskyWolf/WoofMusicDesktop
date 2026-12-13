use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};

use super::stream_error::StreamError;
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
/// them for the rest of the process instead of asking on every song.
#[derive(Debug, Default)]
pub struct RetiredClients {
    clients: Mutex<HashSet<YouTubeClient>>,
}

impl RetiredClients {
    /// Swift keeps one per `InnerTubeClient` (`innerTube.retiredClients`);
    /// the Rust `InnerTubeClient` has no such field yet, so the loops share
    /// this one for the process.
    pub fn shared() -> &'static RetiredClients {
        static SHARED: LazyLock<RetiredClients> = LazyLock::new(RetiredClients::default);
        &SHARED
    }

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

    fn lock(&self) -> std::sync::MutexGuard<'_, HashSet<YouTubeClient>> {
        self.clients.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Per-resolve bookkeeping shared by the fallback loops.
pub struct ChainProgress<'a> {
    retired: &'a RetiredClients,
    rate_limited: bool,
}

impl<'a> ChainProgress<'a> {
    pub fn new(retired: &'a RetiredClients) -> Self {
        Self {
            retired,
            rate_limited: false,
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

    /// Records what a failed client's answer says about the rest.
    pub fn note(&mut self, error: &StreamError, client: &YouTubeClient) {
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
            UnplayableKind::Other => {}
        }
    }
}
