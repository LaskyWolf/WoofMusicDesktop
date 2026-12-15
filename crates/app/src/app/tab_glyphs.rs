//! The tab icons' motion as a tab is chosen: Home's house squashes and its
//! chimney puffs, Library's two lines drop onto the album, Explore's flame
//! tips curl like fire. Each frame redraws the glyph as an svg with its parts
//! moved; at rest it's the glyph in `shell::icons`.

use std::fmt::Write;

use crate::shell::icons;

/// How long the longest motion lasts, seconds.
pub const LONGEST: f32 = FIRE;

/// A frame's svg is drawn this much bigger than the glyph: the parts move
/// past the glyph's 24 × 24 box, by up to 4 on each side.
pub const ROOM: f32 = 32.0 / 24.0;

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
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-4 -4 32 32">{body}</svg>"#)
            .into_bytes(),
    )
}

/// Where a part is at a moment, about its anchor: moved by `x`, `y`, turned
/// `r` degrees, stretched `sx`, `sy`, and seen at opacity `o`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Pose {
    x: f32,
    y: f32,
    r: f32,
    sx: f32,
    sy: f32,
    o: f32,
}

const REST: Pose = Pose {
    x: 0.0,
    y: 0.0,
    r: 0.0,
    sx: 1.0,
    sy: 1.0,
    o: 1.0,
};

/// Moved down `y` and stretched `sx`, `sy`.
const fn squash(y: f32, sx: f32, sy: f32) -> Pose {
    Pose { y, sx, sy, ..REST }
}

/// Moved down `y` and seen at opacity `o`.
const fn sink(y: f32, o: f32) -> Pose {
    Pose { y, o, ..REST }
}

/// The chimney's puff, hidden at rest.
const HIDDEN: Pose = Pose { o: 0.0, ..REST };

struct Part {
    svg: &'static str,
    anchor: (f32, f32),
    /// Seconds after the tab is chosen that it starts.
    delay: f32,
    keys: &'static [(f32, Pose)],
}

/// The house squashes down and springs back; a puff rises from the chimney.
const HOME: [Part; 2] = [
    Part {
        svg: r##"<path d="M2.6 11.4L12 3.5l9.4 7.9" fill="none" stroke="#fff" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/><rect x="16" y="3.4" width="2.6" height="4.9" rx=".6" fill="#fff"/><path fill="#fff" fill-rule="evenodd" d="M12 7.2l6 5.05v7.25a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 6 19.5v-7.25zM10.2 14.2h3.6v4.9h-3.6z"/>"##,
        anchor: (12.0, 12.0),
        delay: 0.0,
        keys: &[
            (0.0, REST),
            (0.17, squash(2.0, 1.12, 0.82)),
            (0.35, squash(-2.0, 0.95, 1.08)),
            (0.52, REST),
        ],
    },
    Part {
        svg: r##"<circle cx="17.3" cy="1.5" r="1.1" fill="#fff"/>"##,
        anchor: (17.3, 1.5),
        delay: 0.12,
        keys: &[
            (0.0, HIDDEN),
            (
                0.32,
                Pose {
                    y: -1.0,
                    o: 0.9,
                    ..REST
                },
            ),
            (
                0.65,
                Pose {
                    x: 1.0,
                    y: -5.0,
                    sx: 1.8,
                    sy: 1.8,
                    o: 0.0,
                    ..REST
                },
            ),
            // Gone by now: back where it starts, unseen.
            (0.66, HIDDEN),
        ],
    },
];

/// The two lines drop onto the album one after the other; the album squashes
/// under them and settles.
const LIBRARY: [Part; 3] = [
    Part {
        svg: r##"<path d="M7.5 3.6h9" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"/>"##,
        anchor: (12.0, 3.6),
        delay: 0.0,
        keys: &[(0.0, REST), (0.21, sink(4.0, 0.4)), (0.42, REST)],
    },
    Part {
        svg: r##"<path d="M5.5 6.6h13" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"/>"##,
        anchor: (12.0, 6.6),
        delay: 0.07,
        keys: &[(0.0, REST), (0.21, sink(3.0, 0.5)), (0.42, REST)],
    },
    Part {
        svg: r##"<path fill="#fff" fill-rule="evenodd" d="M6.6 9.2h10.8A2.6 2.6 0 0 1 20 11.8v6.4a2.6 2.6 0 0 1-2.6 2.6H6.6A2.6 2.6 0 0 1 4 18.2v-6.4a2.6 2.6 0 0 1 2.6-2.6zm7.9 2.3l-4.3 1v3.6a1.5 1.5 0 1 0 1.2 1.5v-3.2l1.9-.5v1.6a1.5 1.5 0 1 0 1.2 1.5z"/>"##,
        anchor: (12.0, 15.0),
        delay: 0.14,
        keys: &[
            (0.0, REST),
            (0.15, squash(1.5, 1.06, 0.92)),
            (0.31, squash(-1.0, 0.98, 1.03)),
            (0.46, REST),
        ],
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
            r#"<g opacity="{}" transform="translate({} {}) rotate({}) scale({} {}) translate({} {})">{}</g>"#,
            pose.o,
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
        o: mix(a.o, b.o),
    }
}

/// How long the flame burns, seconds.
const FIRE: f32 = 0.9;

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

/// How much each point of `OUTER` and `CORE` follows the three tips: the
/// main tip, the side tip, the core's tip (sideways), and the reach up.
/// Points by a tip follow it most and the base not at all, so the top curls
/// instead of sliding; the point just before a tip overshoots it (1.15).
type Follow = [f32; 4];
const STILL: Follow = [0.0; 4];
const OUTER_FOLLOW: [[Follow; 3]; 8] = [
    [STILL; 3],
    [STILL; 3],
    [STILL, STILL, [0.3, 0.0, 0.0, 0.0]],
    [
        [0.6, 0.0, 0.0, 0.6],
        [1.15, 0.0, 0.0, 1.15],
        [1.0, 0.0, 0.0, 1.0],
    ],
    [
        [0.8, 0.0, 0.0, 0.8],
        [0.45, 0.0, 0.0, 0.0],
        [0.2, 0.0, 0.0, 0.0],
    ],
    [
        [0.0, 0.6, 0.0, 0.36],
        [0.0, 1.15, 0.0, 0.69],
        [0.0, 1.0, 0.0, 0.6],
    ],
    [[0.0, 0.5, 0.0, 0.0], STILL, STILL],
    [STILL; 3],
];
const CORE_FOLLOW: [[Follow; 3]; 5] = [
    [STILL; 3],
    [STILL; 3],
    [STILL, [0.0, 0.0, 0.6, 0.18], [0.0, 0.0, 1.0, 0.5]],
    [[0.0, 0.0, 0.6, 0.0], STILL, STILL],
    [STILL; 3],
];

/// Where the tips are, evenly through `FIRE`: they lick right, snap left,
/// reach up again and settle, both tips leaning the same way.
const TIPS: [[f32; 4]; 6] = [
    [0.0, 0.0, 0.0, 0.0],
    [2.6, 1.4, 1.2, 1.8],
    [-2.4, -1.0, -1.0, 0.8],
    [1.6, 1.1, 0.8, 1.4],
    [-0.8, -0.4, -0.4, 0.4],
    [0.0, 0.0, 0.0, 0.0],
];

/// The tips `t` seconds in, easing smoothly from one key to the next.
fn tips(t: f32) -> [f32; 4] {
    let step = FIRE / (TIPS.len() - 1) as f32;
    let at = (t / step).clamp(0.0, (TIPS.len() - 1) as f32);
    let index = (at as usize).min(TIPS.len() - 2);
    let k = at - index as f32;
    let k = k * k * (3.0 - 2.0 * k);
    std::array::from_fn(|n| TIPS[index][n] + (TIPS[index + 1][n] - TIPS[index][n]) * k)
}

fn flame_path(curves: &[[f32; 6]], follow: &[[Follow; 3]], tip: [f32; 4], d: &mut String) {
    for (index, (curve, follow)) in curves.iter().zip(follow).enumerate() {
        let points: &[f32] = if index == 0 { &curve[..2] } else { curve };
        d.push(if index == 0 { 'M' } else { 'C' });
        for (point, [m, side, core, up]) in points.chunks(2).zip(follow) {
            let x = point[0] + m * tip[0] + side * tip[1] + core * tip[2];
            let y = point[1] - up * tip[3];
            let _ = write!(d, "{x:.2} {y:.2} ");
        }
    }
    d.push('z');
}

/// The flame `t` seconds in, or nothing once it's out. It also stretches up
/// from its foot and settles, as the tips move.
fn fire(t: f32) -> Option<String> {
    if t >= FIRE {
        return None;
    }
    let tip = tips(t);
    let mut d = String::new();
    flame_path(&OUTER, &OUTER_FOLLOW, tip, &mut d);
    flame_path(&CORE, &CORE_FOLLOW, tip, &mut d);
    let stretch = through(
        &[
            (0.0, REST),
            (0.22, squash(0.0, 0.96, 1.06)),
            (0.54, squash(0.0, 1.02, 0.98)),
            (FIRE, REST),
        ],
        t,
    );
    Some(format!(
        r##"<g transform="translate(12 21) scale({} {}) translate(-12 -21)"><path fill="#fff" fill-rule="evenodd" d="{d}"/></g>"##,
        stretch.sx, stretch.sy
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every motion ends as it starts, at rest or hidden like the puff, or
    /// it would jump at the end.
    #[test]
    fn every_motion_ends_at_rest() {
        for part in HOME.iter().chain(&LIBRARY) {
            let start = through(part.keys, 0.0);
            assert!(start == REST || start == HIDDEN);
            assert_eq!(through(part.keys, 10.0), start);
        }
        assert_eq!(tips(0.0), [0.0; 4]);
        assert_eq!(tips(FIRE), [0.0; 4]);
    }

    /// Each glyph moves while its tab is chosen, and stops for good after.
    #[test]
    fn the_glyphs_move_then_rest() {
        for glyph in [icons::HOME, icons::LIBRARY, icons::EXPLORE] {
            let early = frame(glyph, 0.15).expect("moving");
            assert_ne!(Some(early), frame(glyph, 0.3));
            assert_eq!(frame(glyph, LONGEST), None);
        }
        assert_eq!(frame(icons::HOME, 0.8), None);
        assert_eq!(frame(icons::BELL, 0.1), None);
    }
}
