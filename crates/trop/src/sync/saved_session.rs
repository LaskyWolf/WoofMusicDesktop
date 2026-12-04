//! What was last played with a sync code, so it can go on here when its
//! device isn't connected. WoofMusic's `docs/devices.md` has the rules, and
//! its `SessionSync.swift` is the iPhone's side.

use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use super::woof_cloud::{FORMAT, SyncCode, SyncError, WoofCloud, read_document};
use crate::data::to_millis;
use crate::sync::devices::{Device, Songs};

const BLOB: &str = "woofmusic.session";
/// How old it may be to go on here.
const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
/// The other device's clock may be ahead.
const MAX_AHEAD: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedSession {
    format: u64,
    /// When the device was last like this, in milliseconds since 1970.
    pub at: i64,
    pub device: Device,
    pub queue: Songs,
}

impl SavedSession {
    pub fn new(at: i64, device: Device, queue: Songs) -> Self {
        Self {
            format: FORMAT,
            at,
            device,
            queue,
        }
    }

    /// One from a clock that's far ahead counts as older, so it can't keep
    /// the others from being saved.
    pub fn replaces(&self, saved: Option<&Self>, now: i64) -> bool {
        saved.is_none_or(|saved| self.at > saved.at || saved.is_ahead(now))
    }

    fn is_ahead(&self, now: i64) -> bool {
        i128::from(self.at) - i128::from(now) > MAX_AHEAD.as_millis().cast_signed()
    }

    /// Whether it can go on on the device `me`, if nothing plays there and its
    /// own device isn't connected.
    pub fn is_offered(&self, me: &str, now: i64) -> bool {
        let age = i128::from(now) - i128::from(self.at);
        self.device.id != me
            && self.queue.song().is_some()
            && age < MAX_AGE.as_millis().cast_signed()
            && !self.is_ahead(now)
    }
}

/// The `at` of what's recorded `now`. It's later than the `known` sessions',
/// even if this device's clock is a little behind.
pub fn after<'a>(known: impl IntoIterator<Item = &'a SavedSession>, now: i64) -> i64 {
    let known = known.into_iter().filter(|session| !session.is_ahead(now));
    known.fold(now, |at, session| at.max(session.at.saturating_add(1)))
}

/// The saved session, with `mine` in its place if that's newer.
pub async fn sync(
    cloud: &WoofCloud,
    code: &SyncCode,
    mine: Option<&SavedSession>,
) -> Result<Option<SavedSession>, SyncError> {
    // ponytail: reads it before each save; keep its version if that's ever
    // too many requests.
    let now = to_millis(SystemTime::now());
    let merged = cloud.update(code, BLOB, true, |text| {
        // One that can't be read is an error, so it's never replaced.
        let saved = read_document::<Option<SavedSession>>(text)?;
        match mine {
            Some(mine) if mine.replaces(saved.as_ref(), now) => {
                let text = serde_json::to_string(mine).expect("its keys are text");
                Ok((Some(mine.clone()), Some(text)))
            }
            _ => Ok((saved, None)),
        }
    });
    Ok(merged.await?.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_is_offered_for_a_day_on_the_other_devices() {
        let text = r#"{"format":1,"at":100000000000,
            "device":{"id":"phone","name":"Woof Phone","kind":"phone"},
            "queue":{"songs":[{"id":"a","title":"A"}],"index":0,"position":42.5}}"#;
        let mut session = read_document::<Option<SavedSession>>(Some(text.as_bytes()))
            .unwrap()
            .unwrap();
        assert_eq!(read_document::<Option<SavedSession>>(None), Ok(None));
        let (at, day, ahead) = (session.at, 24 * 60 * 60 * 1000, 5 * 60 * 1000);
        for (me, now, offered) in [
            ("computer", at, true),
            ("phone", at, false),
            ("computer", at + day - 1, true),
            ("computer", at + day, false),
            ("computer", at - ahead, true),
            ("computer", at - ahead - 1, false),
            ("computer", i64::MIN, false),
        ] {
            assert_eq!(session.is_offered(me, now), offered, "{me} {now}");
        }
        let older = SavedSession::new(at - 1, session.device.clone(), session.queue.clone());
        assert!(session.replaces(None, at) && session.replaces(Some(&older), at));
        assert!(!session.replaces(Some(&session), at) && !older.replaces(Some(&session), at));
        // A clock that's a little ahead still counts. One that's far ahead doesn't.
        assert!(!older.replaces(Some(&session), at - ahead));
        assert!(older.replaces(Some(&session), at - ahead - 1));
        assert_eq!(after([], at), at);
        assert_eq!(after([&older], at - 1), at);
        // Two in a row differ, whichever was saved.
        assert_eq!(after([&older, &session], at - 1), at + 1);
        assert_eq!(after([&session], at - ahead), at + 1);
        assert_eq!(after([&session], at - ahead - 1), at - ahead - 1);
        session.queue.index = 1;
        assert!(!session.is_offered("computer", at));
    }
}
