//! `Trop/Audio/SleepTimer.swift`: pauses playback after a countdown or when
//! the current song ends. The app checks `due` on its tick.

use std::time::{Duration, Instant};

/// Shown in turn when the timer ends.
pub const MESSAGES: [&str; 3] = ["Good night", "Sleep well", "Sweet dreams"];

/// How long the music fades before a countdown ends.
const FADE_SECONDS: f64 = 8.0;

/// The countdowns the desktop menu offers beside a typed one.
pub const PRESETS: [u64; 4] = [15, 30, 45, 60];

/// The longest countdown, as Swift's hours and minutes wheels.
pub const LONGEST: u64 = 23 * 60 + 59;

/// What's typed as a countdown's minutes, at most as many digits as `LONGEST`.
pub fn digits(text: &str) -> String {
    let digits = text.chars().filter(char::is_ascii_digit);
    digits.take(LONGEST.to_string().len()).collect()
}

#[derive(Clone, Debug, Default)]
pub struct SleepTimer {
    ends_at: Option<Instant>,
    /// Pause when the current song ends instead of after a countdown.
    pub stops_at_song_end: bool,
    /// The preset the running countdown started with, for the menu's check mark.
    pub minutes: Option<u64>,
    /// How many times the timer ended, to pick the next message.
    ended: usize,
    /// The music is quieter than the player's volume.
    has_faded: bool,
}

impl SleepTimer {
    pub fn is_active(&self) -> bool {
        self.ends_at.is_some() || self.stops_at_song_end
    }

    pub fn start(&mut self, minutes: u64, now: Instant) {
        self.cancel();
        self.ends_at = Some(now + Duration::from_secs(minutes * 60));
        self.minutes = Some(minutes);
    }

    pub fn stop_at_song_end(&mut self) {
        self.cancel();
        self.stops_at_song_end = true;
    }

    pub fn cancel(&mut self) {
        self.ends_at = None;
        self.minutes = None;
        self.stops_at_song_end = false;
    }

    /// Time left of a running countdown.
    pub fn left(&self, now: Instant) -> Option<Duration> {
        self.ends_at.map(|end| end.saturating_duration_since(now))
    }

    /// The countdown reached zero: the timer clears itself, the caller pauses.
    pub fn due(&mut self, now: Instant) -> bool {
        if self.ends_at.is_some_and(|end| now >= end) {
            self.cancel();
            return true;
        }
        false
    }

    /// The share of the player's volume to play at, when it changes: down over
    /// the countdown's last seconds, and back to 1 once it's over or off.
    pub fn volume(&mut self, now: Instant) -> Option<f64> {
        let left = self
            .left(now)
            .map_or(1.0, |left| left.as_secs_f64() / FADE_SECONDS);
        let had_faded = std::mem::replace(&mut self.has_faded, left < 1.0);
        (self.has_faded || had_faded).then_some(left.min(1.0))
    }

    /// The message for the timer that just ended; the next one comes next time.
    pub fn finish_message(&mut self) -> &'static str {
        let message = MESSAGES[self.ended % MESSAGES.len()];
        self.ended += 1;
        message
    }

    /// "12:34" or "1:02:03" left of a running countdown.
    pub fn clock(&self, now: Instant) -> Option<String> {
        let left = self.left(now)?.as_secs();
        let (hours, minutes, seconds) = (left / 3600, left / 60 % 60, left % 60);
        Some(if hours > 0 {
            format!("{hours}:{minutes:02}:{seconds:02}")
        } else {
            format!("{minutes}:{seconds:02}")
        })
    }

    /// "12 min left", "end of song", for the menu label.
    pub fn summary(&self, now: Instant) -> Option<String> {
        if self.stops_at_song_end {
            return Some("end of song".into());
        }
        let left = self.ends_at?.saturating_duration_since(now).as_secs();
        Some(format!("{} min left", left.div_ceil(60).max(1)))
    }
}
