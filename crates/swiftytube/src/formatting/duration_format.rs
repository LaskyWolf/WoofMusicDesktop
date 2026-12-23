use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::networking::inner_tube_decode::{JsonDict, as_dict, as_dict_list, as_string};

static CLOCK_PATTERN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\d{1,3})[:.,](\d{2})(?:[:.,](\d{2}))?$").unwrap());
static SPOKEN_PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"([0-9]+)\s*(hours?|hrs?|\bh\b|minutes?|mins?|\bm\b|seconds?|secs?|\bs\b)").unwrap()
});

/// Duration parsing and formatting shared by parsers and apps.
pub struct DurationFormat;

impl DurationFormat {
    /// Parses "m:ss" / "h:mm:ss" clock strings ("." and "," tolerated as
    /// separators); None when unparseable. Anchored to the full string so
    /// counts ("1,234") and years can never read as durations.
    pub fn parse_clock(text: &str) -> Option<i64> {
        let captures = CLOCK_PATTERN.captures(text)?;
        let group = |i: usize| {
            captures
                .get(i)
                .and_then(|m| m.as_str().parse::<i64>().ok())
                .unwrap_or(0)
        };
        if captures.get(3).is_some() {
            return Some(group(1) * 3600 + group(2) * 60 + group(3));
        }
        Some(group(1) * 60 + group(2))
    }

    /// "m:ss" for playback positions. Never empty; clamps negatives and
    /// non-finite values to "0:00".
    pub fn playback_time(t: f64) -> String {
        if !t.is_finite() {
            return "0:00".to_string();
        }
        let total = (t as i64).max(0);
        let hours = total / 3600;
        let minutes = (total % 3600) / 60;
        let seconds = total % 60;
        if hours > 0 {
            return format!("{hours}:{minutes:02}:{seconds:02}");
        }
        format!("{minutes}:{seconds:02}")
    }

    /// Parses spoken durations like "1 hr 23 mins", "45 mins" or "2 hours";
    /// None when absent or on overflow.
    pub fn parse_spoken(text: &str) -> Option<i64> {
        let lower = text.to_lowercase();
        let mut total: Option<i64> = None;
        // Matches "<number> <unit>" pairs; units cover hr/hour/h, min/m, sec/s.
        for captures in SPOKEN_PATTERN.captures_iter(&lower) {
            // Only overflow stops ASCII digits from parsing.
            let number: i64 = captures[1].parse().ok()?;
            let unit_seconds = match captures[2].as_bytes()[0] {
                b'h' => 3600,
                b'm' => 60,
                _ => 1,
            };
            let seconds = number.checked_mul(unit_seconds)?;
            total = Some(total.unwrap_or(0).checked_add(seconds)?);
        }
        total
    }

    pub fn short_duration(seconds: i64) -> String {
        if seconds < 60 {
            return format!("{seconds}s");
        }
        let m = seconds / 60;
        let s = seconds % 60;
        if s == 0 {
            format!("{m}m")
        } else {
            format!("{m}m {s}s")
        }
    }

    /// Duration seconds from any known renderer shape. Checks fixed columns,
    /// `lengthSeconds`, `lengthText`, thumbnail badges, subtitle runs and
    /// flex-column subtitles, in that order; 0 when unparseable.
    pub fn parse_renderer_duration(renderer: &JsonDict) -> i64 {
        Self::fixed_column_duration(renderer)
            .or_else(|| Self::length_seconds(renderer))
            // lengthText — used by PlaylistPanelVideoRenderer (up next / queue)
            .or_else(|| first_run_text(renderer.get("lengthText")).and_then(Self::parse_clock))
            .or_else(|| Self::badge_duration(renderer))
            .or_else(|| Self::subtitle_duration(renderer))
            .or_else(|| Self::flex_subtitle_duration(renderer))
            .unwrap_or(0)
    }

    /// fixedColumns[] — primary source for MusicResponsiveListItemRenderer.
    fn fixed_column_duration(renderer: &JsonDict) -> Option<i64> {
        as_dict_list(renderer.get("fixedColumns"))?
            .into_iter()
            .find_map(|col| {
                let fixed = as_dict(col.get("musicResponsiveListItemFixedColumnRenderer"));
                first_run_text(fixed.and_then(|f| f.get("text"))).and_then(Self::parse_clock)
            })
    }

    /// lengthSeconds — raw seconds (string or number) from the player response;
    /// negative or oversized values are skipped.
    fn length_seconds(renderer: &JsonDict) -> Option<i64> {
        match renderer.get("lengthSeconds") {
            Some(Value::String(length_seconds)) => length_seconds.parse().ok(),
            Some(Value::Number(length_seconds)) => length_seconds.as_i64(),
            _ => None,
        }
        .filter(|seconds| *seconds >= 0)
    }

    /// Thumbnail badges carrying the duration.
    fn badge_duration(renderer: &JsonDict) -> Option<i64> {
        as_dict_list(renderer.get("badges"))?
            .into_iter()
            .find_map(|badge_dict| {
                let badge = as_dict(badge_dict.get("musicInlineBadgeRenderer"));
                first_run_text(badge.and_then(|b| b.get("text"))).and_then(Self::parse_clock)
            })
    }

    /// Subtitle runs — first clock-shaped run wins (durations trail, but
    /// scanning beats assuming the last segment holds it).
    fn subtitle_duration(renderer: &JsonDict) -> Option<i64> {
        let runs = as_dict_list(as_dict(renderer.get("subtitle")).and_then(|s| s.get("runs")))?;
        Self::first_clock(&runs)
    }

    /// flexColumns[1] subtitle text (for MusicResponsiveListItemRenderer).
    fn flex_subtitle_duration(renderer: &JsonDict) -> Option<i64> {
        let flex_columns = as_dict_list(renderer.get("flexColumns"))?;
        let col = flex_columns.get(1)?;
        let flex_renderer = as_dict(col.get("musicResponsiveListItemFlexColumnRenderer"))
            .or_else(|| as_dict(col.get("musicResponsiveListItemColumnRenderer")));
        let runs = as_dict_list(
            as_dict(flex_renderer.and_then(|f| f.get("text"))).and_then(|t| t.get("runs")),
        )?;
        Self::first_clock(&runs)
    }

    fn first_clock(runs: &[&JsonDict]) -> Option<i64> {
        runs.iter()
            .filter_map(|run| as_string(run.get("text")))
            .find_map(|text| Self::parse_clock(text.trim()))
    }
}

fn first_run_text(text_dict: Option<&Value>) -> Option<&str> {
    let runs = as_dict_list(as_dict(text_dict)?.get("runs"))?;
    as_string(runs.into_iter().next()?.get("text"))
}

/// Swift `extension Int { formattedDuration, wordsDuration }`.
pub trait DurationFormatInt {
    /// "m:ss" / "h:mm:ss"; empty string when not positive.
    fn formatted_duration(self) -> String;
    fn words_duration(self) -> String;
}

impl DurationFormatInt for i64 {
    fn formatted_duration(self) -> String {
        if self <= 0 {
            return String::new();
        }
        let hours = self / 3600;
        let minutes = (self % 3600) / 60;
        let secs = self % 60;
        if hours > 0 {
            return format!("{hours}:{minutes:02}:{secs:02}");
        }
        format!("{minutes}:{secs:02}")
    }

    fn words_duration(self) -> String {
        if self <= 0 {
            return String::new();
        }
        let hours = self / 3600;
        let minutes = (self % 3600) / 60;
        match (hours, minutes) {
            (0, 0) => format!("{} sec", self % 60),
            (0, _) => format!("{minutes} min"),
            (_, 0) => format!("{hours} h"),
            _ => format!("{hours} h {minutes} min"),
        }
    }
}
