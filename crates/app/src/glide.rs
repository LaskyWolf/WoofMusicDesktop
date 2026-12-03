//! A number on its way to another, which can turn round partway.

use std::cell::Cell;
use std::time::{Duration, Instant};

thread_local! {
    /// The frame being built. iced can build one several times: read off the
    /// clock, a page would have moved each time, and its scroll area would
    /// ask for another build.
    static FRAME: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Starts the frame of `now`, for everything that moves in `view`.
pub fn start_frame(now: Instant) {
    FRAME.set(Some(now));
}

/// The moment the frame being built shows.
pub fn frame() -> Instant {
    FRAME.get().unwrap_or_else(Instant::now)
}

/// `cubic-bezier(.16, 1, .3, 1)`, near enough: fast at first, settling slowly.
pub fn ease(t: f32) -> f32 {
    if t >= 1.0 {
        1.0
    } else {
        1.0 - 2f32.powf(-10.0 * t.max(0.0))
    }
}

/// How far into `time` the moment `at` is, eased: 1 once it's over.
pub fn since(at: Instant, time: Duration) -> f32 {
    if at.elapsed() >= time {
        return 1.0;
    }
    ease(frame().duration_since(at).as_secs_f32() / time.as_secs_f32())
}

/// The value `time` seconds in, going smoothly from one of the `(seconds,
/// value)` keys to the next (Swift `GlyphScript.pose`).
pub fn through(keys: &[(f32, f32)], time: f32) -> f32 {
    let Some(pair) = keys.windows(2).find(|pair| time < pair[1].0) else {
        return keys.last().map_or(0.0, |key| key.1);
    };
    let ((start, from), (end, to)) = (pair[0], pair[1]);
    let t = ((time - start) / (end - start)).clamp(0.0, 1.0);
    from + (to - from) * t * t * (3.0 - 2.0 * t)
}

#[derive(Debug, Clone, Copy)]
pub struct Glide {
    from: f32,
    to: f32,
    /// When it set off, and how long it takes. `None` at rest.
    going: Option<(Instant, Duration)>,
}

impl Glide {
    pub const fn at(value: f32) -> Self {
        Self {
            from: value,
            to: value,
            going: None,
        }
    }

    /// Sets off for `to` from wherever it is now.
    pub fn go(&mut self, to: f32, time: Duration) {
        self.go_at(to, time, Instant::now());
    }

    fn go_at(&mut self, to: f32, time: Duration, now: Instant) {
        if self.to != to {
            *self = Self {
                from: self.value_at(now),
                to,
                going: Some((now, time)),
            };
        }
    }

    /// Where it's heading, or is.
    pub fn target(&self) -> f32 {
        self.to
    }

    /// Where it is in the frame being built.
    pub fn value(&self) -> f32 {
        // The last frame can come just before the end.
        if self.moving() {
            self.value_at(frame())
        } else {
            self.to
        }
    }

    /// Where it is right now, for what's drawn again without being built.
    pub fn live(&self) -> f32 {
        self.value_at(Instant::now())
    }

    fn value_at(&self, now: Instant) -> f32 {
        let Some((start, time)) = self.going else {
            return self.to;
        };
        let t = now.duration_since(start).as_secs_f32() / time.as_secs_f32();
        self.from + (self.to - self.from) * ease(t)
    }

    pub fn moving(&self) -> bool {
        self.going
            .is_some_and(|(start, time)| start.elapsed() < time)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIME: Duration = Duration::from_millis(400);

    #[test]
    fn turns_round_from_where_it_is() {
        let start = Instant::now();
        let mut glide = Glide::at(0.0);
        glide.go_at(1.0, TIME, start);
        assert_eq!(glide.value_at(start), 0.0);
        let half = start + TIME / 4;
        let there = glide.value_at(half);
        assert!((0.1..0.99).contains(&there));
        glide.go_at(0.0, TIME, half);
        assert!((glide.value_at(half) - there).abs() < 1e-6);
        assert_eq!(glide.value_at(half + TIME), 0.0);
    }

    /// Builds of the same frame show the same place, and the end is reached
    /// without another frame.
    #[test]
    fn holds_still_within_a_frame() {
        let start = Instant::now() - TIME / 2;
        let mut glide = Glide::at(0.0);
        glide.go_at(1.0, TIME, start);
        start_frame(start + TIME / 4);
        let shown = glide.value();
        assert_eq!(shown, glide.value_at(start + TIME / 4));
        assert_eq!(glide.value(), shown);
        assert!(glide.live() > shown);
        glide.going = Some((start - TIME, TIME));
        assert_eq!(glide.value(), 1.0);
    }

    #[test]
    fn going_where_it_already_heads_does_not_restart_it() {
        let start = Instant::now();
        let mut glide = Glide::at(0.0);
        glide.go_at(1.0, TIME, start);
        glide.go_at(1.0, TIME, start + TIME / 2);
        assert_eq!(glide.value_at(start + TIME), 1.0);
    }
}
