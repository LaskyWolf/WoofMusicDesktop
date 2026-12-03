//! The platter that marks what's selected in the dock, moving as iOS 26's tab
//! bar does: it lifts off as a lens, stays a capsule that reaches a little
//! toward where it goes, and lands with a small squash.
//!
//! Apple doesn't publish the motion. These numbers are from a frame by frame
//! trace of its `_UILiquidLensView`:
//! <https://github.com/sdegenaar/liquid_glass_widgets/pull/523>. `LEAD`,
//! `LIFT` and `LANDS` aren't in it and are by eye.

use std::f32::consts::TAU;
use std::time::{Duration, Instant};

use crate::glide;

/// A spring as Swift describes it: seconds and bounce.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Motion(f32, f32);

/// The platter's place.
const LEAD: Motion = Motion(0.35, 0.0);
/// The edge behind. It arrives later and goes a little too far, which
/// squashes the platter: more the longer the way is.
const TRAIL: Motion = Motion(0.66, 0.31);
/// The most of its width the platter is squashed by.
const SQUASH: f32 = 0.4;
/// How much of a squash is at the edge behind.
const BEHIND: f32 = 0.95;
/// How much taller a squash makes it, and how much flatter a stretch.
const TALLER: f32 = 1.15;
const FLATTER: f32 = 0.55;

/// The stretch toward where it goes, as a part of its width: the same for
/// every distance. It heads for `STRETCH` until `LETS_GO`, then back.
const STRETCH: f32 = 0.19;
const REACHES: Motion = Motion(0.41, 0.15);
const LETS_GO: f32 = 0.12;
const RELAXES: Motion = Motion(0.325, 0.0);

/// The platter lifting off, when it starts to land, and landing.
const LIFT: Motion = Motion(0.3, 0.0);
const LANDS: f32 = 0.4;

/// Long enough for everything to settle.
const REST: Duration = Duration::from_millis(900);

/// A damped spring which can be sent elsewhere while it moves: it keeps its
/// place and its speed.
#[derive(Debug, Clone, Copy)]
struct Spring {
    from: f32,
    speed: f32,
    to: f32,
    motion: Motion,
}

impl Spring {
    const fn at(value: f32, motion: Motion) -> Self {
        Self {
            from: value,
            speed: 0.0,
            to: value,
            motion,
        }
    }

    /// Its place and speed, `t` seconds in.
    fn after(&self, t: f32) -> (f32, f32) {
        let Motion(time, bounce) = self.motion;
        let stiffness = TAU / time;
        let damping = 1.0 - bounce;
        let decay = damping * stiffness;
        let a = self.from - self.to;
        let fall = (-decay * t).exp();
        let (place, speed) = if bounce > 0.0 {
            let turn = stiffness * (1.0 - damping * damping).sqrt();
            let b = (self.speed + decay * a) / turn;
            let (sin, cos) = (turn * t).sin_cos();
            let place = fall * (a * cos + b * sin);
            (place, fall * turn * (b * cos - a * sin) - decay * place)
        } else {
            let b = self.speed + decay * a;
            let place = fall * (a + b * t);
            (place, fall * b - decay * place)
        };
        (self.to + place, speed)
    }

    /// Sent to `to`, `t` seconds in.
    fn sent(&self, to: f32, t: f32) -> Self {
        let (from, speed) = self.after(t);
        Self {
            from,
            speed,
            to,
            motion: self.motion,
        }
    }
}

/// Goes up, and from `until` on back down to 0.
#[derive(Debug, Clone, Copy)]
struct Pulse {
    up: Spring,
    until: f32,
    down: Motion,
}

impl Pulse {
    fn after(&self, t: f32) -> (f32, f32) {
        if t < self.until {
            return self.up.after(t);
        }
        let down = Spring {
            motion: self.down,
            ..self.up.sent(0.0, self.until)
        };
        down.after(t - self.until)
    }

    /// Up to `to` from where it is, `t` seconds in.
    fn again(&self, to: f32, t: f32) -> Self {
        let (from, speed) = self.after(t);
        Self {
            up: Spring {
                from,
                speed,
                to,
                motion: self.up.motion,
            },
            ..*self
        }
    }
}

/// The platter.
#[derive(Debug, Clone, Copy)]
pub struct Blob {
    left: Spring,
    right: Spring,
    /// Where the edge behind would have the middle.
    trail: Spring,
    /// To the right above 0, else to the left.
    stretch: Pulse,
    lift: Pulse,
    /// 1 on the way to the right, -1 to the left.
    way: f32,
    moved: Option<Instant>,
}

/// Where the platter is, how tall compared to its usual height, and how far
/// it has lifted off, 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub left: f32,
    pub right: f32,
    pub tall: f32,
    pub lift: f32,
}

impl Blob {
    pub const fn at(left: f32, right: f32) -> Self {
        Self {
            left: Spring::at(left, LEAD),
            right: Spring::at(right, LEAD),
            trail: Spring::at((left + right) / 2.0, TRAIL),
            stretch: Pulse {
                up: Spring::at(0.0, REACHES),
                until: LETS_GO,
                down: RELAXES,
            },
            lift: Pulse {
                up: Spring::at(0.0, LIFT),
                until: LANDS,
                down: LIFT,
            },
            way: 1.0,
            moved: None,
        }
    }

    pub fn is_at(&self, left: f32, right: f32) -> bool {
        (self.left.to, self.right.to) == (left, right)
    }

    pub fn go(&mut self, left: f32, right: f32) {
        self.go_at(left, right, Instant::now());
    }

    fn go_at(&mut self, left: f32, right: f32, now: Instant) {
        let t = self.time(now);
        let middle = (left + right) / 2.0;
        let (edges, trail) = (
            [self.left.after(t), self.right.after(t)],
            self.trail.after(t),
        );
        let here = (edges[0].0 + edges[1].0) / 2.0;
        let way = (middle - here).signum();
        let mut behind = self.trail.sent(middle, t);
        if way != self.way && (trail.0 - here) * way > 0.0 {
            // It turned round: what was behind would be in front.
            behind.from = here;
            behind.speed = (edges[0].1 + edges[1].1) / 2.0;
        }
        *self = Self {
            left: self.left.sent(left, t),
            right: self.right.sent(right, t),
            trail: behind,
            stretch: self.stretch.again(STRETCH * way, t),
            lift: self.lift.again(1.0, t),
            way,
            moved: Some(now),
        };
    }

    pub fn moving(&self) -> bool {
        self.moved.is_some_and(|at| at.elapsed() < REST)
    }

    /// In the frame being built.
    pub fn pose(&self) -> Pose {
        self.pose_at(if self.moving() {
            self.time(glide::frame())
        } else {
            REST.as_secs_f32()
        })
    }

    fn pose_at(&self, t: f32) -> Pose {
        if t >= REST.as_secs_f32() {
            return Pose {
                left: self.left.to,
                right: self.right.to,
                tall: 1.0,
                lift: 0.0,
            };
        }
        let (mut left, mut right) = (self.left.after(t).0, self.right.after(t).0);
        let width = right - left;
        let past = (self.trail.after(t).0 - (left + right) / 2.0) * self.way;
        let squash = past.clamp(0.0, SQUASH * width);
        let (front, back) = ((1.0 - BEHIND) * squash, BEHIND * squash);
        let (from_left, from_right) = if self.way > 0.0 {
            (back, front)
        } else {
            (front, back)
        };
        let stretch = self.stretch.after(t).0;
        left += from_left + stretch.min(0.0) * width;
        right += stretch.max(0.0) * width - from_right;
        let lift = self.lift.after(t).0.clamp(0.0, 1.0);
        Pose {
            left,
            right,
            tall: (1.0 - FLATTER * stretch.abs()) * (1.0 + TALLER * squash / width.max(1.0)),
            // Lower than 1%, nobody would see it.
            lift: if lift < 0.01 { 0.0 } else { lift },
        }
    }

    /// The pose `t` seconds into a move, for a look at the middle of one.
    pub fn held(from: (f32, f32), to: (f32, f32), t: f32) -> Pose {
        let mut blob = Self::at(from.0, from.1);
        blob.go(to.0, to.1);
        blob.pose_at(t)
    }

    fn time(&self, now: Instant) -> f32 {
        self.moved
            .map_or(REST.as_secs_f32(), |at| {
                now.duration_since(at).as_secs_f32()
            })
            .min(REST.as_secs_f32())
    }
}

/// A dock button's press as iOS 26 springs it, measured off WWDC25 session
/// 219 at 30 fps: let go, it dips 31% of the way past rest 0.12 s later and
/// settles by about 0.4 s. That's a damping of 0.35 at 28 rad/s.
const PRESS: Motion = Motion(TAU / 28.0, 0.65);
/// Long enough for a press to settle.
const PRESS_REST: Duration = Duration::from_millis(700);

/// 0 at rest, 1 pressed, springing past both on the way.
#[derive(Debug, Clone, Copy)]
pub struct Bounce {
    spring: Spring,
    since: Option<Instant>,
}

impl Bounce {
    pub const REST: Self = Self {
        spring: Spring::at(0.0, PRESS),
        since: None,
    };

    /// A chip's press, as Swift `ZoomPressStyle`: `.spring(duration: 0.2,
    /// bounce: 0.3)`.
    pub const ZOOM: Self = Self {
        spring: Spring::at(0.0, Motion(0.2, 0.3)),
        since: None,
    };

    /// At `now`, for what keeps its own clock.
    pub fn value_at(&self, now: Instant) -> f32 {
        if self
            .since
            .is_some_and(|at| now.saturating_duration_since(at) < PRESS_REST)
        {
            self.spring.after(self.time(now)).0
        } else {
            self.spring.to
        }
    }

    pub fn go(&mut self, to: f32) {
        let now = Instant::now();
        if self.spring.to != to {
            self.spring = self.spring.sent(to, self.time(now));
            self.since = Some(now);
        }
    }

    /// In the frame being built.
    pub fn value(&self) -> f32 {
        if self.moving() {
            self.spring.after(self.time(glide::frame())).0
        } else {
            self.spring.to
        }
    }

    pub fn moving(&self) -> bool {
        self.since.is_some_and(|at| at.elapsed() < PRESS_REST)
    }

    fn time(&self, now: Instant) -> f32 {
        self.since
            .map_or(PRESS_REST.as_secs_f32(), |at| {
                now.saturating_duration_since(at).as_secs_f32()
            })
            .min(PRESS_REST.as_secs_f32())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Let go, a press dips about 31% past rest after 0.12 s, as on iOS.
    #[test]
    fn press_dips_past_rest() {
        let spring = Spring::at(1.0, PRESS).sent(0.0, 0.0);
        let dip = (1..60)
            .map(|i| spring.after(i as f32 * 0.005))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap()
            .0;
        assert!((-0.34..-0.28).contains(&dip), "{dip}");
        assert!(spring.after(0.4).0.abs() < 0.03);
    }

    /// `t` seconds into going `tabs` tabs of 100 px to the right.
    fn pose(tabs: f32, t: f32) -> Pose {
        Blob::held((0.0, 100.0), (tabs * 100.0, (tabs + 1.0) * 100.0), t)
    }

    #[test]
    fn it_moves_as_measured() {
        let first = pose(1.0, 0.0);
        assert_eq!(
            first,
            Pose {
                left: 0.0,
                right: 100.0,
                tall: 1.0,
                lift: 0.0
            }
        );
        for tabs in [1.0, 2.0] {
            // It stretches by about 12%, however far it goes, and never more.
            let widths = (0..90).map(|t| {
                let pose = pose(tabs, t as f32 / 100.0);
                pose.right - pose.left
            });
            let most = widths.fold(0.0, f32::max);
            assert!((108.0..116.0).contains(&most), "{tabs}: {most}");
        }
        // It lands squashed: to about 0.95 after one tab, and 0.9 after two.
        for (tabs, width) in [(1.0, 95.0), (2.0, 90.0)] {
            let pose = pose(tabs, 0.46);
            let wide = pose.right - pose.left;
            assert!((wide - width).abs() < 2.0, "{tabs}: {pose:?}");
            assert!(pose.tall > 1.0 && pose.lift > 0.5, "{pose:?}");
        }
        // Hardly anything is left of the move when it's called over.
        let end = pose(2.0, REST.as_secs_f32() - 0.001);
        assert!((end.left - 200.0).abs() < 1.0 && end.lift < 0.01, "{end:?}");
        // To the left it's the same, the other way round.
        for t in [0.1, 0.2, 0.46] {
            let (there, back) = (pose(1.0, t), Blob::held((100.0, 200.0), (0.0, 100.0), t));
            assert!((there.left - (200.0 - back.right)).abs() < 0.01, "{t}");
            assert!((there.right - (200.0 - back.left)).abs() < 0.01, "{t}");
        }
    }

    #[test]
    fn turns_round_without_a_jump() {
        let start = Instant::now();
        for turn in [60, 120, 250] {
            let mut blob = Blob::at(0.0, 100.0);
            blob.go_at(200.0, 300.0, start);
            let turn = Duration::from_millis(turn);
            let before = blob.pose_at(turn.as_secs_f32());
            blob.go_at(0.0, 100.0, start + turn);
            let after = blob.pose_at(0.0);
            let moved = (after.left - before.left).abs() + (after.right - before.right).abs();
            assert!(moved < 0.1, "{before:?} {after:?}");
            assert!((after.lift - before.lift).abs() < 0.01);
        }
    }
}
