//! `Trop/Audio/MixPlanner.swift`: decides where a transition between two
//! songs starts and how it runs, from the analysis of the outgoing song's end
//! and the incoming song's start. Pure math.

use std::ops::Range;

use super::track_analyzer::{self, BEATS_PER_BAR, TrackAnalysis};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mix {
    /// Outgoing position where the transition starts, in seconds.
    pub fade_start: f64,
    pub fade_length: f64,
    /// Incoming position the transition starts from.
    pub in_start: f64,
    /// Incoming playback speed during the transition (1 = unchanged).
    pub speed: f64,
    /// Beat-matched mix (AutoMix): its length in beats and the outgoing beat
    /// length in seconds. `None` for a timed crossfade.
    pub beats: Option<usize>,
    pub beat_period: Option<f64>,
    /// Mix progress (0...1) until which the incoming song is held down
    /// because both songs sing over each other. `None` when neither does.
    pub duck_until: Option<f64>,
    /// Whether the two keys mix well; `None` when a key is unknown.
    pub keys_compatible: Option<bool>,
}

impl Mix {
    pub fn is_beat_matched(&self) -> bool {
        self.beats.is_some()
    }
}

/// Largest tempo change a crossfade applies quietly, and the largest an
/// AutoMix applies (about what a DJ pitch fader allows).
pub const MAX_TEMPO_NUDGE: f64 = 0.06;
pub const MAX_TEMPO_MATCH: f64 = 0.08;
pub const MAX_INTRO_SKIP: f64 = 10.0;
/// Intro an AutoMix may skip to land the incoming song's first strong phrase
/// on the end of the mix.
pub const MAX_PHRASE_SKIP: f64 = 30.0;
/// AutoMix lengths to try, longest first. Multiples of 8 so the bass swap
/// halfway lands on a bar line.
pub const MIX_BEATS: [usize; 3] = [32, 16, 8];
/// Bars the mix start may move earlier to begin where nobody sings.
pub const MAX_VOCAL_SHIFT: usize = 4;
/// Incoming level (linear) while both songs sing.
pub const DUCK_LEVEL: f64 = 0.5;

/// Smart Crossfade: a timed equal-power fade that ends where the outgoing
/// song goes quiet and starts on one of its beats. Without analysis it falls
/// back to a plain fade that ends with the song.
pub fn smart(
    duration: f64,
    fade_length: f64,
    tail: Option<&TrackAnalysis>,
    tail_start: f64,
    head: Option<&TrackAnalysis>,
) -> Mix {
    let fade_start = smart_fade_start(duration, fade_length, tail, tail_start);
    let in_start = head.map_or(0.0, smart_in_start);
    let speed = nudged_speed(tail, head);
    // Both singing over each other: the incoming song is held down until
    // the outgoing line ends, as in an AutoMix.
    let in_start = in_start.max(0.0);
    let duck_until = match (tail, head) {
        (Some(tail), Some(head)) => tail
            .last_vocal_end((fade_start - tail_start)..(fade_start - tail_start + fade_length))
            .filter(|_| head.has_vocals(in_start..(in_start + fade_length * speed)))
            .map(|end| ((end + tail_start - fade_start) / fade_length).min(0.85)),
        _ => None,
    };
    Mix {
        fade_start,
        fade_length,
        in_start,
        speed,
        duck_until,
        ..Default::default()
    }
}

/// Where a Smart Crossfade starts: early enough to end where the outgoing
/// song goes quiet, on one of its beats, never before its middle.
fn smart_fade_start(
    duration: f64,
    fade_length: f64,
    tail: Option<&TrackAnalysis>,
    tail_start: f64,
) -> f64 {
    let out_end = duration.min(tail.map_or(duration, |t| tail_start + t.sound_end));
    let earliest = duration * 0.5;
    let fade_start = earliest.max(out_end - fade_length);
    let beat = tail.and_then(|tail| {
        let period = tail.beat_period()?;
        Some(snap(
            fade_start,
            tail_start + tail.first_beat,
            period,
            f64::floor,
        ))
    });
    match beat {
        Some(beat) if beat >= earliest => beat,
        _ => fade_start,
    }
}

/// Where the incoming song starts: its first beat after the leading
/// silence, or its very start when that skips too much intro.
fn smart_in_start(head: &TrackAnalysis) -> f64 {
    let in_start = match head.beat_period() {
        Some(period) => snap(head.sound_start, head.first_beat, period, f64::ceil),
        None => head.sound_start,
    };
    if in_start > MAX_INTRO_SKIP {
        0.0
    } else {
        in_start
    }
}

/// The incoming speed that matches the outgoing tempo when the change is
/// small enough to go unnoticed, else 1.
fn nudged_speed(tail: Option<&TrackAnalysis>, head: Option<&TrackAnalysis>) -> f64 {
    match (tail.and_then(|t| t.bpm), head.and_then(|h| h.bpm)) {
        (Some(out_bpm), Some(in_bpm)) if (out_bpm / in_bpm - 1.0).abs() <= MAX_TEMPO_NUDGE => {
            out_bpm / in_bpm
        }
        _ => 1.0,
    }
}

/// `in_bpm`, halved or doubled when that is closer to `out_bpm`: a beat
/// tracker often hears a song at half or double its tempo, and a 70 BPM song
/// mixes into a 140 BPM one beat for every other beat.
pub fn matching_bpm(out_bpm: f64, in_bpm: f64) -> f64 {
    [in_bpm, in_bpm * 2.0, in_bpm / 2.0]
        .into_iter()
        .min_by(|a, b| {
            (out_bpm / a - 1.0)
                .abs()
                .total_cmp(&(out_bpm / b - 1.0).abs())
        })
        .unwrap_or(in_bpm)
}

/// How far apart two tempos are, 0.08 for 8 %; `None` when a song has no
/// steady beat.
pub fn tempo_gap(tail: &TrackAnalysis, head: &TrackAnalysis) -> Option<f64> {
    let (out_bpm, in_bpm) = (tail.bpm?, head.bpm?);
    Some((out_bpm / matching_bpm(out_bpm, in_bpm) - 1.0).abs())
}

/// Tempo gap no effect hides: both rhythms are heard against each other.
pub const FAR_TEMPO: f64 = 0.2;

/// Why two songs are too hard to mix, so the first one plays to its end:
/// their beats can't be matched and something else clashes too. `None` when
/// the beats match, or when a timed effect covers it. `mix` is the timed
/// fade they would get.
pub fn too_hard(mix: &Mix, tail: &TrackAnalysis, head: &TrackAnalysis) -> Option<String> {
    let gap = tempo_gap(tail, head);
    if gap.is_some_and(|gap| gap <= MAX_TEMPO_MATCH) {
        return None;
    }
    let keys_clash = matches!((tail.key, head.key), (Some(a), Some(b)) if !a.is_compatible(&b));
    let mut clashes = Vec::new();
    if gap.is_some_and(|gap| gap > FAR_TEMPO) {
        clashes.push("tempos far apart");
    }
    if keys_clash {
        clashes.push("keys clash");
    }
    if mix.duck_until.is_some() {
        clashes.push("both sing");
    }
    (!clashes.is_empty()).then(|| clashes.join(", "))
}

/// AutoMix: a beat-matched transition of 8 to 32 beats that starts on an
/// outgoing downbeat, brings the incoming song in on its own downbeat at the
/// outgoing tempo, and ends before the outgoing song goes quiet. It starts
/// where the outgoing song's outro begins when one is heard, avoids starting
/// over a sung bar, and lands the incoming song's first strong phrase on the
/// end of the mix. Clashing keys or vocals on both sides shorten the mix.
/// `None` when either song has no steady beat or the tempos are too far
/// apart; the caller then uses `smart`.
pub fn auto_mix(
    duration: f64,
    tail: Option<&TrackAnalysis>,
    tail_start: f64,
    head: Option<&TrackAnalysis>,
) -> Option<Mix> {
    let plan = AutoMixPlan::new(duration, tail?, tail_start, head?)?;
    let options = if plan.keys_compatible == Some(false) {
        &MIX_BEATS[1..]
    } else {
        &MIX_BEATS[..]
    };
    options
        .iter()
        .find_map(|&beats| plan.try_beats(beats, Some(&beats) == options.last()))
}

/// What `auto_mix` knows about both songs before it tries the mix lengths.
struct AutoMixPlan<'a> {
    tail: &'a TrackAnalysis,
    head: &'a TrackAnalysis,
    tail_start: f64,
    speed: f64,
    period: f64,
    bar: f64,
    out_end: f64,
    first_downbeat: f64,
    earliest: f64,
    outro: Option<f64>,
    first_bar: f64,
    default_in: f64,
    rise: Option<f64>,
    keys_compatible: Option<bool>,
}

impl<'a> AutoMixPlan<'a> {
    /// `None` when either song has no steady beat or the tempos are too far apart.
    fn new(
        duration: f64,
        tail: &'a TrackAnalysis,
        tail_start: f64,
        head: &'a TrackAnalysis,
    ) -> Option<Self> {
        let (out_bpm, in_bpm) = (tail.bpm?, matching_bpm(tail.bpm?, head.bpm?));
        let speed = out_bpm / in_bpm;
        if (speed - 1.0).abs() > MAX_TEMPO_MATCH {
            return None;
        }

        let period = 60.0 / out_bpm;
        let first_downbeat = tail_start + tail.downbeat;
        let in_bar = 60.0 / in_bpm * BEATS_PER_BAR as f64;
        let first_bar = snap(head.sound_start, head.downbeat, in_bar, f64::ceil);
        let keys_compatible = match (tail.key, head.key) {
            (Some(out_key), Some(in_key)) => Some(out_key.is_compatible(&in_key)),
            _ => None,
        };
        Some(Self {
            tail,
            head,
            tail_start,
            speed,
            period,
            bar: period * BEATS_PER_BAR as f64,
            out_end: duration.min(tail_start + tail.sound_end),
            first_downbeat,
            earliest: first_downbeat.max(duration * 0.5),
            outro: track_analyzer::outro_bar(&tail.bar_energy)
                .map(|b| tail_start + tail.bar_time(b)),
            first_bar,
            default_in: if first_bar > MAX_INTRO_SKIP {
                head.downbeat
            } else {
                first_bar
            },
            rise: track_analyzer::first_rise_bar(&head.bar_energy).map(|b| head.bar_time(b)),
            keys_compatible,
        })
    }

    /// The mix of `beats` beats, or `None` when it doesn't fit. Only the last
    /// length tried (`is_last`) may hold the incoming song down under vocals.
    fn try_beats(&self, beats: usize, is_last: bool) -> Option<Mix> {
        let length = beats as f64 * self.period;
        let start = self.step_off_vocals(self.start(length)?);
        let in_start = self.in_start(length);

        // Both singing over each other: a shorter mix, or the last resort of
        // holding the incoming song down until the outgoing line ends.
        let mut duck_until = None;
        let out_vocals = self
            .tail
            .last_vocal_end((start - self.tail_start)..(start - self.tail_start + length));
        if let Some(out_vocals) = out_vocals
            && self
                .head
                .has_vocals(in_start..(in_start + length * self.speed))
        {
            if !is_last {
                return None;
            }
            // Released over 2 beats, so it is back up before the mix ends.
            duck_until = Some(
                (1.0 - 2.0 / beats as f64).min((out_vocals + self.tail_start - start) / length),
            );
        }
        Some(Mix {
            fade_start: start,
            fade_length: length,
            in_start,
            speed: self.speed,
            beats: Some(beats),
            beat_period: Some(self.period),
            duck_until,
            keys_compatible: self.keys_compatible,
        })
    }

    /// Where a mix of `length` seconds starts: on the outro when it fits,
    /// else on the last downbeat that ends it before the song goes quiet.
    fn start(&self, length: f64) -> Option<f64> {
        if let Some(outro) = self.outro
            && outro >= self.earliest
            && outro + length <= self.out_end
        {
            return Some(outro);
        }
        let latest_start = self.out_end - length;
        if latest_start < self.earliest {
            return None;
        }
        let start = snap(latest_start, self.first_downbeat, self.bar, f64::floor);
        if start < self.earliest {
            return None;
        }
        Some(start)
    }

    /// Steps back up to a few bars to start where the outgoing song doesn't sing.
    fn step_off_vocals(&self, start: f64) -> f64 {
        let tail_bar = |start: f64| (start - self.tail_start)..(start - self.tail_start + self.bar);
        if !self.tail.has_vocals(tail_bar(start)) {
            return start;
        }
        for shift in 1..=MAX_VOCAL_SHIFT {
            let candidate = start - shift as f64 * self.bar;
            if candidate < self.earliest {
                break;
            }
            if !self.tail.has_vocals(tail_bar(candidate)) {
                return candidate;
            }
        }
        start
    }

    /// The incoming song's first strong phrase lands on the end of the mix,
    /// or on its halfway bar when its intro is too short. Never inside the
    /// leading silence.
    fn in_start(&self, length: f64) -> f64 {
        let shifted = length * self.speed;
        let fit = self.rise.and_then(|rise| {
            [rise - shifted, rise - shifted / 2.0]
                .into_iter()
                .find(|&s| s >= self.first_bar - 1e-6 && s <= MAX_PHRASE_SKIP)
        });
        fit.unwrap_or(self.default_in).max(0.0)
    }
}

/// How an AutoMix lets the outgoing song go, on top of the bass swap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Style {
    /// Volume fades only: no effect filters.
    Blend,
    /// The outgoing song thins out through a rising high-pass while the
    /// incoming song's low-pass opens.
    Sweep,
    /// The outgoing song's last bar feeds an echo on the beat, which keeps
    /// repeating after the song is cut.
    Echo,
    /// The outgoing song dissolves into a reverb-like tail.
    Wash,
    /// The outgoing song repeats a bar near its end instead of playing on.
    Loop,
    /// The three bands change hands one after another, as on a DJ mixer:
    /// the incoming highs first, then its mids, the bass last on the
    /// halfway bar while the outgoing song closes down to its bass.
    Swap,
    /// The outgoing song builds up (its low end thins, a reverb swells),
    /// then drops out and the incoming song lands at full on the halfway bar.
    Riser,
    /// The outgoing song slows to a stop like a switched-off turntable, and
    /// the incoming song starts on the halfway bar.
    TapeStop,
}

impl Style {
    /// Swift `rawValue`.
    pub fn as_str(self) -> &'static str {
        match self {
            Style::Blend => "blend",
            Style::Sweep => "sweep",
            Style::Echo => "echo",
            Style::Wash => "wash",
            Style::Loop => "loop",
            Style::Swap => "swap",
            Style::Riser => "riser",
            Style::TapeStop => "tape stop",
        }
    }
}

/// Echo repeats, and how far off the outgoing beat the echo built for the
/// song may be.
pub const ECHO_REPEATS: usize = 4;
pub const MAX_ECHO_DRIFT: f64 = 0.02;
/// Tempo change above which stretched beats smear and a wash hides them.
pub const WASH_TEMPO_CHANGE: f64 = 0.04;
/// Seconds the reverb rings after the outgoing song is cut.
pub const WASH_TAIL: f64 = 1.0;

/// What the music does around the mix, read from the bar energies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cues {
    /// The outgoing song gets quieter through the mix.
    pub out_falling: bool,
    /// The outgoing song stays near its loudest through the mix.
    pub out_high: bool,
    /// The incoming song gets louder from where it comes in to the mix end.
    pub in_rising: bool,
    /// The outgoing song's outro lasts 8 bars or more.
    pub long_outro: bool,
}

/// Mean of `count` bars from `from`, clipped to the bars there are.
fn mean(energy: &[f32], from: i64, count: i64) -> Option<f32> {
    let lower = from.max(0);
    let upper = (energy.len() as i64).min(lower + count);
    (lower < upper).then(|| {
        energy[lower as usize..upper as usize].iter().sum::<f32>() / (upper - lower) as f32
    })
}

/// The cues for `mix` between `tail` and `head`.
pub fn cues(mix: &Mix, tail: &TrackAnalysis, tail_start: f64, head: &TrackAnalysis) -> Cues {
    let (Some(bar), Some(in_bar)) = (tail.bar_length(), head.bar_length()) else {
        return Cues::default();
    };
    if bar <= 0.0 || in_bar <= 0.0 {
        return Cues::default();
    }
    let mut cues = Cues::default();
    let bars = ((mix.fade_length / bar).round() as i64).max(1);
    let start_bar = ((mix.fade_start - tail_start - tail.downbeat) / bar).round() as i64;
    if let (Some(before), Some(during)) = (
        mean(&tail.bar_energy, start_bar - 4, 4),
        mean(&tail.bar_energy, start_bar, bars),
    ) {
        cues.out_falling = during < before * 0.7;
        cues.out_high = during >= 0.75;
    }
    let in_bars = ((mix.fade_length * mix.speed / in_bar).round() as i64).max(1);
    let in_bar0 = ((mix.in_start - head.downbeat) / in_bar).round() as i64;
    if let (Some(entry), Some(after)) = (
        mean(&head.bar_energy, in_bar0, 4),
        mean(&head.bar_energy, in_bar0 + in_bars, 4),
    ) {
        cues.in_rising = after > entry * 1.3;
    }
    if let Some(outro) = track_analyzer::outro_bar(&tail.bar_energy) {
        cues.long_outro = tail.sound_end - tail.bar_time(outro) >= 8.0 * bar;
    }
    cues
}

/// The style of a mix; `Blend` when it isn't beat-matched. `echo_period` is
/// the beat the outgoing song's echo was built for, `room` the seconds the
/// outgoing song plays on after the mix (a tail needs them). The music
/// picks: a falling outgoing song gets an echo or a wash, a loud one meeting
/// a rising one a sweep, a long outro over a steady beat a loop, clashing
/// keys the tails that hide them. `variety` rotates between the styles left,
/// skipping the ones in `recent` (newest first) while others fit.
pub fn style(
    mix: &Mix,
    echo_period: Option<f64>,
    room: f64,
    cues: Cues,
    variety: i64,
    recent: &[Style],
) -> Style {
    let Some(period) = mix.beat_period else {
        return Style::Blend;
    };
    let can_wash = room >= WASH_TAIL;
    let pick = variety.unsigned_abs() as usize;
    // A big tempo change is heard on overlapping songs: these hide it.
    if (mix.speed - 1.0).abs() > WASH_TEMPO_CHANGE {
        let hiding: &[Style] = if can_wash {
            &[Style::Wash, Style::TapeStop]
        } else {
            &[Style::TapeStop]
        };
        return rotate(hiding, recent, pick);
    }
    let fits = fitting_styles(mix, echo_period, period, room);
    let styles: Vec<Style> = preferred_styles(mix, cues)
        .iter()
        .copied()
        .filter(|s| fits.contains(s))
        .collect();
    // Every other mix follows the music, unless it asks only for styles just
    // heard; the rest rotate through every style that fits, so none goes
    // unheard.
    let follow_music = pick.is_multiple_of(2) && styles.iter().any(|s| !recent.contains(s));
    let choice = if follow_music { styles } else { fits };
    rotate(&choice, recent, pick / 2)
}

/// `options[pick]`, rotating, among the options not in `recent` (newest
/// first). When every option was heard, only the newest ones are skipped.
fn rotate(options: &[Style], recent: &[Style], pick: usize) -> Style {
    (0..=recent.len())
        .rev()
        .find_map(|newest| {
            let fresh: Vec<Style> = options
                .iter()
                .copied()
                .filter(|s| !recent[..newest].contains(s))
                .collect();
            (!fresh.is_empty()).then(|| fresh[pick % fresh.len()])
        })
        .unwrap_or(Style::Blend)
}

/// Every style the mix leaves room for: a loop needs 4 bars, an echo a beat
/// close to the one it was built for and room for its tail, a wash or riser
/// room for the reverb.
fn fitting_styles(mix: &Mix, echo_period: Option<f64>, period: f64, room: f64) -> Vec<Style> {
    let mut fits = vec![Style::Sweep, Style::Swap, Style::TapeStop];
    if loop_bar(mix).is_some() {
        fits.push(Style::Loop);
    }
    if let Some(echo_period) = echo_period
        && (echo_period / period - 1.0).abs() <= MAX_ECHO_DRIFT
        && room >= echo_tail(period)
    {
        fits.push(Style::Echo);
    }
    if room >= WASH_TAIL {
        fits.extend([Style::Wash, Style::Riser]);
    }
    fits
}

/// The styles the music asks for: clashing keys the tails that hide them,
/// a falling outgoing song an echo or a wash, a loud one meeting a rising one
/// a sweep, a long outro a loop.
fn preferred_styles(mix: &Mix, cues: Cues) -> &'static [Style] {
    if mix.keys_compatible == Some(false) {
        &[Style::Wash, Style::Echo, Style::TapeStop]
    } else if cues.out_falling {
        &[Style::Echo, Style::Wash]
    } else if cues.out_high && cues.in_rising {
        &[Style::Sweep, Style::Riser]
    } else if cues.long_outro {
        &[Style::Loop]
    } else {
        &[]
    }
}

/// The style of an AutoMix that couldn't match the beats: one that hides
/// two tempos (no long overlap) or rides over them. `echo` when the
/// outgoing song's echo was built for its beat. Skips `recent` as `style`.
pub fn timed_style(echo: bool, variety: i64, recent: &[Style]) -> Style {
    let mut fits = vec![
        Style::Sweep,
        Style::Swap,
        Style::TapeStop,
        Style::Wash,
        Style::Riser,
    ];
    if echo {
        fits.push(Style::Echo);
    }
    rotate(&fits, recent, variety.unsigned_abs() as usize)
}

/// Seconds the echo rings after the outgoing song is cut.
pub fn echo_tail(period: f64) -> f64 {
    ECHO_REPEATS as f64 * period
}

/// The bar the loop style repeats (outgoing seconds) and how many extra
/// times. The repeats replace the mix's last bars, so the mix keeps its
/// length. `None` for mixes shorter than 4 bars.
pub fn loop_bar(mix: &Mix) -> Option<(Range<f64>, usize)> {
    let (beats, period) = (mix.beats?, mix.beat_period?);
    if beats < 4 * BEATS_PER_BAR {
        return None;
    }
    let repeats = if beats >= 8 * BEATS_PER_BAR { 2 } else { 1 };
    let bar = period * BEATS_PER_BAR as f64;
    let start = mix.fade_start + mix.fade_length - bar * (repeats + 1) as f64;
    Some((start..start + bar, repeats))
}

/// `from` at 0 to `to` at 1, evenly in pitch, the way a filter knob sweeps.
pub fn sweep(from: f64, to: f64, progress: f64) -> f64 {
    from * (to / from).powf(progress.clamp(0.0, 1.0))
}

/// The grid point (`grid_start + k * step`) nearest `time` in the direction
/// of `rounding` (`f64::floor` = Swift `.down`, `f64::ceil` = `.up`).
pub fn snap(time: f64, grid_start: f64, step: f64, rounding: fn(f64) -> f64) -> f64 {
    grid_start + rounding((time - grid_start) / step) * step
}
