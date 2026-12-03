//! The covers drawn for Crate Dig (`CrateRecord.drawn` in `CrateDig.swift`).
//! They fill the crate when fewer than 12 different covers are saved.

use crate::stickers::{Art, Part, bar, dot, fill, line, turned};

pub const ALL: [Art; 12] = [
    FERRY, SUNSET, UMBRELLAS, KITE, RADIO, LEMON, BUS, HILLS, WINDOW, STARS, BICYCLE, MOUNTAINS,
];

const fn ground(color: u32) -> Part {
    bar(0.0, 0.0, 100.0, 100.0, 0.0, color)
}

const FERRY: Art = &[
    ground(0x20407a),
    dot(74.0, 26.0, 13.0, 0xf6e7b4),
    bar(0.0, 66.0, 100.0, 34.0, 0.0, 0x14305f),
    fill("M18 60L82 60L72 74L28 74Z", 0xf2efe6),
    bar(36.0, 46.0, 28.0, 14.0, 0.0, 0xe0653a),
    bar(44.0, 34.0, 8.0, 12.0, 0.0, 0xf2efe6),
    line("M10 82L40 82M54 88L92 88M22 94L50 94", 0x6f9be0, 2.5),
];

const SUNSET: Art = &[
    ground(0xf08a3c),
    bar(0.0, 58.0, 100.0, 6.0, 0.0, 0xd9582a),
    bar(0.0, 69.0, 100.0, 6.0, 0.0, 0xb8431f),
    bar(0.0, 80.0, 100.0, 6.0, 0.0, 0x8c2f1c),
    bar(0.0, 91.0, 100.0, 6.0, 0.0, 0x5f1f1a),
    dot(50.0, 44.0, 24.0, 0xffe0a0),
];

const UMBRELLAS: Art = &[
    ground(0x1d6b61),
    fill(
        "M10 24C10 8 34 8 34 24ZM40 54C40 38 64 38 64 54ZM70 84C70 68 94 68 94 84Z",
        0xffd45e,
    ),
    fill(
        "M70 24C70 8 94 8 94 24ZM10 54C10 38 34 38 34 54ZM40 84C40 68 64 68 64 84Z",
        0xf4f1e4,
    ),
    fill(
        "M40 24C40 8 64 8 64 24ZM70 54C70 38 94 38 94 54ZM10 84C10 68 34 68 34 84Z",
        0xff8e6b,
    ),
    line(
        "M22 24L22 32M52 24L52 32M82 24L82 32M22 54L22 62M52 54L52 62M82 54L82 62M22 84L22 92M52 84L52 92M82 84L82 92",
        0x0d3a35,
        2.0,
    ),
];

const KITE: Art = &[
    ground(0xf5dfbe),
    fill("M62 10L86 42L58 66L36 34Z", 0xb5622f),
    fill("M62 10L58 66L36 34Z", 0x8a4b2c),
    line("M58 66Q46 78 54 84Q62 90 40 98", 0x8a4b2c, 2.5),
];

const RADIO: Art = &[
    ground(0xe7b9a8),
    bar(14.0, 32.0, 72.0, 48.0, 8.0, 0xa5313f),
    dot(36.0, 56.0, 15.0, 0xf7e7d6),
    dot(36.0, 56.0, 6.0, 0xa5313f),
    bar(58.0, 42.0, 20.0, 9.0, 2.0, 0xf7e7d6),
    dot(62.0, 64.0, 4.0, 0xf7e7d6),
    dot(74.0, 64.0, 4.0, 0xf7e7d6),
    line("M30 32L60 12", 0x5d1820, 3.0),
];

/// A slice of the lemon.
const SLICE: Part = fill("M50 50L43 25Q50 20 57 25Z", 0xf7d94c);

const LEMON: Art = &[
    ground(0xf6ecae),
    dot(50.0, 50.0, 36.0, 0xf2c81b),
    dot(50.0, 50.0, 30.0, 0xfff6c9),
    turned(SLICE, 0.0),
    turned(SLICE, 45.0),
    turned(SLICE, 90.0),
    turned(SLICE, 135.0),
    turned(SLICE, 180.0),
    turned(SLICE, 225.0),
    turned(SLICE, 270.0),
    turned(SLICE, 315.0),
];

const BUS: Art = &[
    ground(0x1a1745),
    bar(12.0, 30.0, 76.0, 44.0, 8.0, 0xe8556d),
    bar(18.0, 38.0, 14.0, 14.0, 3.0, 0xffe9a8),
    bar(36.0, 38.0, 14.0, 14.0, 3.0, 0xffe9a8),
    bar(54.0, 38.0, 14.0, 14.0, 3.0, 0xffe9a8),
    bar(72.0, 38.0, 12.0, 28.0, 3.0, 0xffe9a8),
    dot(30.0, 76.0, 8.0, 0x0c0a26),
    dot(68.0, 76.0, 8.0, 0x0c0a26),
    dot(20.0, 14.0, 1.6, 0xffffff),
    dot(52.0, 18.0, 1.6, 0xffffff),
    dot(84.0, 12.0, 1.6, 0xffffff),
];

const HILLS: Art = &[
    ground(0x12261a),
    dot(50.0, 108.0, 64.0, 0x2e6a34),
    dot(50.0, 108.0, 48.0, 0x4f9a3f),
    dot(50.0, 108.0, 32.0, 0x8ecb4d),
    line("M14 34L60 34M34 22L86 22M26 46L74 46", 0xff5fa2, 4.0),
];

const WINDOW: Art = &[
    ground(0xdfeaf0),
    bar(18.0, 12.0, 64.0, 76.0, 4.0, 0x3a6f93),
    bar(24.0, 18.0, 24.0, 30.0, 0.0, 0xa9d3e6),
    bar(52.0, 18.0, 24.0, 30.0, 0.0, 0xa9d3e6),
    bar(24.0, 52.0, 24.0, 30.0, 0.0, 0x78b1cd),
    bar(52.0, 52.0, 24.0, 30.0, 0.0, 0x78b1cd),
    line("M24 70Q32 62 40 70Q48 78 56 70Q64 62 76 68", 0xffffff, 3.0),
];

const STARS: Art = &[
    ground(0x5a2f7a),
    bar(34.0, 0.0, 32.0, 100.0, 0.0, 0x3c1c56),
    fill(
        "M50.00 11.00L52.38 16.72L58.56 17.22L53.85 21.25L55.29 27.28L50.00 24.05L44.71 27.28L46.15 21.25L41.44 17.22L47.62 16.72Z",
        0xffd9f0,
    ),
    fill(
        "M50.00 38.00L53.17 45.63L61.41 46.29L55.14 51.67L57.05 59.71L50.00 55.40L42.95 59.71L44.86 51.67L38.59 46.29L46.83 45.63Z",
        0xffd9f0,
    ),
    fill(
        "M50.00 76.00L52.12 81.09L57.61 81.53L53.42 85.11L54.70 90.47L50.00 87.60L45.30 90.47L46.58 85.11L42.39 81.53L47.88 81.09Z",
        0xffd9f0,
    ),
    fill(
        "M16.00 29.00L17.32 32.18L20.76 32.45L18.14 34.70L18.94 38.05L16.00 36.25L13.06 38.05L13.86 34.70L11.24 32.45L14.68 32.18Z",
        0xffd9f0,
    ),
    fill(
        "M84.00 60.00L85.59 63.82L89.71 64.15L86.57 66.83L87.53 70.85L84.00 68.70L80.47 70.85L81.43 66.83L78.29 64.15L82.41 63.82Z",
        0xffd9f0,
    ),
];

const BICYCLE: Art = &[
    ground(0xf2f0e6),
    dot(28.0, 64.0, 19.5, 0x256d8a),
    dot(28.0, 64.0, 14.5, 0xf2f0e6),
    dot(72.0, 64.0, 19.5, 0x256d8a),
    dot(72.0, 64.0, 14.5, 0xf2f0e6),
    line(
        "M28 64L42 38L66 38L72 64M42 38L52 64L66 38M28 64L52 64M38 32L46 32M66 38L64 28L72 28",
        0xe0653a,
        4.0,
    ),
];

const MOUNTAINS: Art = &[
    ground(0xf3c4d6),
    fill("M0 100L0 62L26 34L50 60L70 42L100 70L100 100Z", 0x9b3f74),
    fill("M0 100L0 80L30 62L60 84L100 60L100 100Z", 0x5c2350),
    dot(76.0, 24.0, 10.0, 0xfff3c4),
];
