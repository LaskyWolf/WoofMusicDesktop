//! The tab icons' motion as a tab is chosen: Home's roof jumps and lands,
//! Library's album and the records behind it pop in turn, Explore's flame
//! flickers like fire. Each frame redraws the glyph as an svg with its parts
//! moved; at rest it's the glyph in `shell::icons`.

use std::fmt::Write;

use crate::shell::icons;

/// How long the longest motion lasts, seconds.
pub const LONGEST: f32 = FIRE;

/// A frame's svg is drawn this much bigger than the glyph: the parts move
/// past the glyph's 24 × 24 box, by up to 2 on each side.
pub const ROOM: f32 = 28.0 / 24.0;

/// `glyph` `t` seconds after its tab was chosen, while it moves.
pub fn frame(glyph: &[u8], t: f32) -> Option<Vec<u8>> {
    let body = if glyph == icons::HOME {
        parts(&HOME, t)?
    } else if glyph == icons::LIBRARY {
        parts(&LIBRARY, t)?
    } else if glyph == icons::EXPLORE {
        fire(t)?
    } else {
        return None;
    };
    Some(
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-2 -2 28 28">{body}</svg>"#)
            .into_bytes(),
    )
}

/// Where a part is at a moment, about its anchor: moved by `x`, `y`, turned
/// `r` degrees, and stretched `sx`, `sy`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Pose {
    x: f32,
    y: f32,
    r: f32,
    sx: f32,
    sy: f32,
}

const REST: Pose = Pose {
    x: 0.0,
    y: 0.0,
    r: 0.0,
    sx: 1.0,
    sy: 1.0,
};

const fn lift(y: f32, r: f32, sx: f32) -> Pose {
    Pose { y, r, sx, ..REST }
}

const fn grown(s: f32, y: f32) -> Pose {
    Pose {
        y,
        sx: s,
        sy: s,
        ..REST
    }
}

struct Part {
    svg: &'static str,
    anchor: (f32, f32),
    /// Seconds after the tab is chosen that it starts.
    delay: f32,
    keys: &'static [(f32, Pose)],
}

/// The roof jumps, tilting, hangs, and lands with a small bounce; the house
/// squashes as it lands.
const HOME: [Part; 2] = [
    Part {
        svg: r##"<path d="M2.6 11.4L12 3.5l9.4 7.9" fill="none" stroke="#fff" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/><rect x="16" y="3.4" width="2.6" height="4.9" rx=".6" fill="#fff"/>"##,
        anchor: (12.0, 11.0),
        delay: 0.0,
        keys: &[
            (0.0, REST),
            (0.1, lift(-3.2, -6.0, 1.06)),
            (0.22, lift(-3.6, 3.0, 1.0)),
            (0.34, lift(0.5, 0.0, 1.0)),
            (0.42, lift(-0.6, 0.0, 1.0)),
            (0.52, REST),
        ],
    },
    Part {
        svg: r##"<path fill="#fff" fill-rule="evenodd" d="M12 7.2l6 5.05v7.25a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 6 19.5v-7.25zM10.2 14.2h3.6v4.9h-3.6z"/>"##,
        anchor: (12.0, 21.0),
        delay: 0.0,
        keys: &[
            (0.0, REST),
            (0.28, REST),
            (
                0.34,
                Pose {
                    sx: 1.08,
                    sy: 0.88,
                    ..REST
                },
            ),
            (0.46, REST),
        ],
    },
];

/// One record popping: in, past its size and lifted, back.
const POP: &[(f32, Pose)] = &[
    (0.0, REST),
    (0.07, grown(0.82, 0.0)),
    (0.18, grown(1.22, -1.2)),
    (0.32, REST),
];

/// The album pops, then each record behind it.
const LIBRARY: [Part; 3] = [
    Part {
        svg: r##"<path d="M7.5 3.6h9" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"/>"##,
        anchor: (12.0, 3.6),
        delay: 0.18,
        keys: POP,
    },
    Part {
        svg: r##"<path d="M5.5 6.6h13" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"/>"##,
        anchor: (12.0, 6.6),
        delay: 0.09,
        keys: POP,
    },
    Part {
        svg: r##"<path fill="#fff" fill-rule="evenodd" d="M6.6 9.2h10.8A2.6 2.6 0 0 1 20 11.8v6.4a2.6 2.6 0 0 1-2.6 2.6H6.6A2.6 2.6 0 0 1 4 18.2v-6.4a2.6 2.6 0 0 1 2.6-2.6zm7.9 2.3l-4.3 1v3.6a1.5 1.5 0 1 0 1.2 1.5v-3.2l1.9-.5v1.6a1.5 1.5 0 1 0 1.2 1.5z"/>"##,
        anchor: (12.0, 15.0),
        delay: 0.0,
        keys: POP,
    },
];

/// `parts` `t` seconds in, or nothing once they're all still.
fn parts(parts: &[Part], t: f32) -> Option<String> {
    let end = parts
        .iter()
        .map(|part| part.delay + part.keys.last().map_or(0.0, |key| key.0))
        .fold(0.0, f32::max);
    if t >= end {
        return None;
    }
    let mut body = String::new();
    for part in parts {
        let pose = through(part.keys, t - part.delay);
        let (ax, ay) = part.anchor;
        let _ = write!(
            body,
            r#"<g transform="translate({} {}) rotate({}) scale({} {}) translate({} {})">{}</g>"#,
            ax + pose.x,
            ay + pose.y,
            pose.r,
            pose.sx,
            pose.sy,
            -ax,
            -ay,
            part.svg
        );
    }
    Some(body)
}

/// The pose `time` seconds in, easing smoothly from one key to the next
/// (as `glide::through` and Swift `GlyphScript.pose`).
fn through(keys: &[(f32, Pose)], time: f32) -> Pose {
    let Some(pair) = keys.windows(2).find(|pair| time < pair[1].0) else {
        return keys.last().map_or(REST, |key| key.1);
    };
    let ((start, a), (end, b)) = (pair[0], pair[1]);
    let t = ((time - start) / (end - start)).clamp(0.0, 1.0);
    let t = t * t * (3.0 - 2.0 * t);
    let mix = |a: f32, b: f32| a + (b - a) * t;
    Pose {
        x: mix(a.x, b.x),
        y: mix(a.y, b.y),
        r: mix(a.r, b.r),
        sx: mix(a.sx, b.sx),
        sy: mix(a.sy, b.sy),
    }
}

/// How long the flame burns, seconds.
const FIRE: f32 = 1.2;

/// The flame's outline and its core, as `shell::icons::EXPLORE` draws them:
/// a start point, then cubic curves.
const OUTER: [[f32; 6]; 8] = [
    [12.0, 21.0, 0.0, 0.0, 0.0, 0.0],
    [8.1, 21.0, 5.4, 18.3, 5.4, 14.6],
    [5.4, 11.6, 7.3, 9.5, 8.9, 7.7],
    [9.8, 6.7, 10.6, 5.4, 10.7, 3.9],
    [13.3, 5.3, 15.0, 7.8, 15.1, 10.3],
    [15.8, 9.8, 16.3, 8.9, 16.5, 8.0],
    [18.0, 9.5, 19.0, 11.9, 19.0, 14.4],
    [19.0, 18.2, 16.2, 21.0, 12.0, 21.0],
];
const CORE: [[f32; 6]; 5] = [
    [12.0, 19.0, 0.0, 0.0, 0.0, 0.0],
    [10.5, 19.0, 9.4, 17.9, 9.4, 16.5],
    [9.4, 15.0, 10.5, 13.9, 11.5, 12.7],
    [13.0, 13.6, 14.6, 14.9, 14.6, 16.6],
    [14.6, 18.0, 13.5, 19.0, 12.0, 19.0],
];

/// A flame: where it stands, how tall it is, how fast it flickers (per
/// second) and how far its tip swings.
struct Flame {
    base: f32,
    tall: f32,
    speed: f32,
    swing: f32,
}

/// How strongly the fire burns at `t`: up at once, dying down by `FIRE`.
fn burning(t: f32) -> f32 {
    if !(0.0..FIRE).contains(&t) {
        return 0.0;
    }
    let smooth = |t: f32| {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    smooth(t / 0.06) * (1.0 - smooth((t - 0.35) / (FIRE - 0.35)))
}

impl Flame {
    /// A point moved by the fire: a wave climbs the flame, so the higher a
    /// point, the further it swings and the later; the flame licks up and
    /// breathes in at its foot.
    fn burn(&self, (x, y): (f32, f32), t: f32) -> (f32, f32) {
        use std::f32::consts::TAU;
        let e = burning(t);
        let h = ((self.base - y) / self.tall).clamp(0.0, 1.0);
        let w = TAU * self.speed * t;
        // The tip goes left first.
        let sway = -(w - 2.4 * h).sin() - 0.35 * (2.3 * w + 1.1 - 3.0 * h).sin();
        let lick = 0.5 + 0.5 * (1.7 * w - 1.5).sin();
        let breathe = 1.0 - 0.06 * e * (2.9 * w).sin() * (1.0 - h);
        (
            12.0 + (x - 12.0) * breathe + self.swing * e * h.powf(1.6) * sway,
            y - 2.2 * e * h * h * lick,
        )
    }

    fn path(&self, curves: &[[f32; 6]], t: f32, d: &mut String) {
        for (index, curve) in curves.iter().enumerate() {
            let points: &[f32] = if index == 0 { &curve[..2] } else { curve };
            d.push(if index == 0 { 'M' } else { 'C' });
            for point in points.chunks(2) {
                let (x, y) = self.burn((point[0], point[1]), t);
                let _ = write!(d, "{x:.2} {y:.2} ");
            }
        }
        d.push('z');
    }
}

/// The flame `t` seconds in, or nothing once it's out.
fn fire(t: f32) -> Option<String> {
    if t >= FIRE {
        return None;
    }
    let mut d = String::new();
    let outer = Flame {
        base: 21.0,
        tall: 17.0,
        speed: 2.6,
        swing: 3.4,
    };
    let core = Flame {
        base: 19.0,
        tall: 7.0,
        speed: 3.7,
        swing: 2.0,
    };
    outer.path(&OUTER, t, &mut d);
    core.path(&CORE, t, &mut d);
    Some(format!(
        r##"<path fill="#fff" fill-rule="evenodd" d="{d}"/>"##
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every motion lands where the glyph rests, or it would jump at the end.
    #[test]
    fn every_motion_ends_at_rest() {
        for part in HOME.iter().chain(&LIBRARY) {
            assert_eq!(through(part.keys, 10.0), REST);
            assert_eq!(through(part.keys, 0.0), REST);
        }
        assert_eq!(burning(0.0), 0.0);
        assert_eq!(burning(FIRE), 0.0);
        let still = Flame {
            base: 21.0,
            tall: 17.0,
            speed: 2.6,
            swing: 3.4,
        };
        assert_eq!(still.burn((10.7, 3.9), 0.0), (10.7, 3.9));
    }

    /// Each glyph moves while its tab is chosen, and stops for good after.
    #[test]
    fn the_glyphs_move_then_rest() {
        for glyph in [icons::HOME, icons::LIBRARY, icons::EXPLORE] {
            let early = frame(glyph, 0.15).expect("moving");
            assert_ne!(Some(early), frame(glyph, 0.3));
            assert_eq!(frame(glyph, LONGEST), None);
        }
        assert_eq!(frame(icons::HOME, 0.6), None);
        assert_eq!(frame(icons::BELL, 0.1), None);
    }
}
