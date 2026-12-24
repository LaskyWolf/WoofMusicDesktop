//! `Trop/Audio/PlaybackSpeed.swift`: the speed of the playing item. A podcast
//! episode starts at the speed last picked for its show; anything else at 1×.
//! Reloading the same item keeps its speed. The pitch goes back to normal
//! with every new item.

use std::collections::HashMap;

pub const LOWEST: f64 = 0.5;
pub const HIGHEST: f64 = 3.0;
pub const STEP: f64 = 0.05;
/// How far the pitch goes down and up, in semitones.
pub const PITCH_RANGE: i32 = 12;
pub const PRESETS: [f64; 5] = [0.75, 1.0, 1.25, 1.5, 2.0];

#[derive(Clone, Debug, PartialEq)]
pub struct PlaybackSpeed {
    pub rate: f64,
    /// Semitones up or down.
    pub pitch: i32,
    video_id: Option<String>,
    /// The episode's show.
    show: Option<String>,
    /// The speed last picked for each show.
    pub show_rates: HashMap<String, f64>,
}

impl Default for PlaybackSpeed {
    fn default() -> Self {
        Self {
            rate: 1.0,
            pitch: 0,
            video_id: None,
            show: None,
            show_rates: HashMap::new(),
        }
    }
}

impl PlaybackSpeed {
    /// Picks the speed for the item about to load and returns it.
    pub fn select(&mut self, video_id: &str, show: Option<String>) -> f64 {
        if self.video_id.as_deref() == Some(video_id) {
            return self.rate;
        }
        self.video_id = Some(video_id.to_owned());
        self.pitch = 0;
        let rate = show.as_ref().and_then(|show| self.show_rates.get(show));
        self.rate = rate
            .filter(|rate| rate.is_finite())
            .map_or(1.0, |rate| rate.clamp(LOWEST, HIGHEST));
        self.show = show;
        self.rate
    }

    /// Sets the speed the user chose, snapped to `STEP`; an episode's speed
    /// is remembered for its show. `None` when nothing changed.
    pub fn set(&mut self, value: f64) -> Option<f64> {
        if value.is_nan() {
            return None;
        }
        // n / 20 rather than n × 0.05, so 1.25 and 1.5 come out exact.
        let steps = (1.0 / STEP).round();
        let snapped = ((value * steps).round() / steps).clamp(LOWEST, HIGHEST);
        if snapped == self.rate {
            return None;
        }
        self.rate = snapped;
        if let Some(show) = self.show.clone() {
            self.show_rates.insert(show, snapped);
        }
        Some(snapped)
    }

    /// Sets the pitch, in semitones. `false` when nothing changed.
    pub fn set_pitch(&mut self, semitones: i32) -> bool {
        let semitones = semitones.clamp(-PITCH_RANGE, PITCH_RANGE);
        std::mem::replace(&mut self.pitch, semitones) != semitones
    }

    /// mpv's factor for `pitch`.
    pub fn pitch_factor(&self) -> f64 {
        2_f64.powf(f64::from(self.pitch) / 12.0)
    }

    /// "+2", "−3", "0".
    pub fn pitch_label(semitones: i32) -> String {
        match semitones {
            0 => "0".into(),
            1.. => format!("+{semitones}"),
            _ => format!("−{}", semitones.unsigned_abs()),
        }
    }

    /// "1×", "1.25×".
    pub fn label(rate: f64) -> String {
        let text = format!("{rate:.2}");
        let text = text.trim_end_matches('0').trim_end_matches('.');
        format!("{text}×")
    }
}
