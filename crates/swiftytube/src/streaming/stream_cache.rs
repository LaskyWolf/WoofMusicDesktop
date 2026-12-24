use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::playback_result::PlaybackResult;
use crate::core::swiftytube_log::SwiftyTubeLog;

/// Stream URLs with TTL expiry.
#[derive(Default)]
pub struct StreamCache {
    cache: Mutex<HashMap<String, Entry>>,
    /// Goes up when the TV sign-in's streams are dropped.
    signed_in_generation: AtomicUsize,
}

struct Entry {
    result: PlaybackResult,
    expires_at: Instant,
    /// Got with the TV sign-in, so it belongs to that account.
    signed_in_tv: bool,
}

impl StreamCache {
    /// TTL when the response reports no usable expiry.
    const DEFAULT_TTL_SECONDS: i64 = 5 * 60;

    pub fn shared() -> &'static StreamCache {
        static SHARED: LazyLock<StreamCache> = LazyLock::new(StreamCache::default);
        &SHARED
    }

    fn cache(&self) -> MutexGuard<'_, HashMap<String, Entry>> {
        self.cache.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn get(&self, video_id: &str) -> Option<PlaybackResult> {
        let mut cache = self.cache();
        match cache.get(video_id) {
            Some(entry) if entry.expires_at > Instant::now() => Some(entry.result.clone()),
            _ => {
                cache.remove(video_id);
                None
            }
        }
    }

    pub fn get_expired(&self, video_id: &str) -> Option<PlaybackResult> {
        self.cache().get(video_id).map(|entry| entry.result.clone())
    }

    pub fn set(&self, video_id: &str, result: PlaybackResult) {
        self.store(video_id, result, false);
    }

    /// Caches a TV sign-in's stream, unless those were dropped since
    /// `generation`.
    pub(crate) fn set_signed_in(&self, video_id: &str, result: PlaybackResult, generation: usize) {
        if generation == self.signed_in_generation() {
            self.store(video_id, result, true);
        }
    }

    pub(crate) fn signed_in_generation(&self) -> usize {
        self.signed_in_generation.load(Ordering::SeqCst)
    }

    pub(crate) fn is_signed_in_tv(&self, video_id: &str) -> bool {
        (self.cache().get(video_id)).is_some_and(|entry| entry.signed_in_tv)
    }

    /// Drops every stream got with the TV sign-in; call when it signs in or out.
    pub fn remove_signed_in_streams(&self) {
        self.signed_in_generation.fetch_add(1, Ordering::SeqCst);
        self.cache().retain(|_, entry| !entry.signed_in_tv);
    }

    fn store(&self, video_id: &str, result: PlaybackResult, signed_in_tv: bool) {
        let reported = result.expires_in_seconds.max(0);
        let ttl = if reported > 60 {
            (reported - 60).max(60)
        } else {
            Self::DEFAULT_TTL_SECONDS
        };
        let now = Instant::now();
        // An absurd `expiresInSeconds` would overflow `Instant`; use the default TTL instead.
        let expires_at = now
            .checked_add(Duration::from_secs(ttl as u64))
            .unwrap_or(now + Duration::from_secs(Self::DEFAULT_TTL_SECONDS as u64));
        self.cache().insert(
            video_id.to_string(),
            Entry {
                result,
                expires_at,
                signed_in_tv,
            },
        );
        SwiftyTubeLog::debug(&format!("Cached videoId={video_id} expires in {ttl}s"));
    }

    pub fn remove(&self, video_id: &str) {
        self.cache().remove(video_id);
    }

    pub fn clear(&self) {
        self.cache().clear();
    }
}
