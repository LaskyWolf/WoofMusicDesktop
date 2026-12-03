//! The pup of `Shared/Pup.swift`, HowlStore's as a sticker.

use crate::stickers::Brush;

/// How thick its white edge is, in the pup's own units.
pub const EDGE: f32 = 4.0;

const BODY: u32 = 0x62d946;
const DARK: u32 = 0x3a9c2d;
const CREAM: u32 = 0xf4f1e4;
pub const NOSE: u32 = 0x1e2619;
const RED: u32 = 0xe0453a;
const PINK: u32 = 0xf2a99f;
pub const GOLD: u32 = 0xf5c542;
const MOUTH: u32 = 0x7a1f1f;
const TONGUE: u32 = 0xf2849a;
const WHITE: u32 = 0xffffff;

const NEAR_EAR: &str = "M-7-15L-4.5-35Q-1.5-37.5 1-34.5L8-19Z";
const INNER_EAR: &str = "M-3.5-18L-2.2-31L4-20Z";

const SMILE: &str = "M15-1.5Q18.5 1 22-1.5";
const FAR_EAR: &str = "M15.5-17L11-30Q9-31.5 7.5-28.5L7-14Z";

/// How the pup holds each part when it stands sideways. Turns are in degrees,
/// around HowlStore's joints.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stance {
    pub head_turn: f32,
    pub head_drop: f32,
    pub tail: f32,
    pub far_ear: f32,
    pub near_ear: f32,
    /// From 0, closed, to 1, open.
    pub mouth: f32,
}

impl Stance {
    /// Blends in HowlStore's sad pose, from 0 to 1: the head, ears and tail droop.
    pub fn sadden(&mut self, sadness: f32) {
        self.head_turn += 18.0 * sadness;
        self.head_drop += 2.0 * sadness;
        self.tail += (-72.0 - self.tail) * sadness;
        self.far_ear += (-40.0 - self.far_ear) * sadness;
        self.near_ear += (-50.0 - self.near_ear) * sadness;
    }
}

/// HowlStore's wag: from -16° to 14°, in 0.15 s when it's fast and 0.6 s otherwise.
pub fn wag(time: f32, is_fast: bool) -> f32 {
    let half = if is_fast { 0.15 } else { 0.6 };
    -1.0 - 15.0 * (std::f32::consts::PI * time / half).cos()
}

/// Every 1.8 s the head leans 10° back, then returns.
pub fn tilt(time: f32) -> f32 {
    const KEYS: [(f32, f32); 4] = [(0.0, 0.0), (1.08, 0.0), (1.35, -10.0), (1.8, 0.0)];
    crate::glide::through(&KEYS, time % 1.8)
}

/// On its feet, 71 units down, facing right. It wears no tag: the welcome
/// hangs its own big one there.
pub fn standing(brush: &mut Brush, stance: Stance) {
    bent_leg(brush, 37.0, DARK, DARK);
    side_leg(brush, 77.0, DARK, DARK);
    brush.group(
        &format!("transform=\"rotate({} 24 38)\"", stance.tail),
        |brush| {
            brush.line("M24 38C14 36 9 26 11 15", BODY, 6.5);
        },
    );
    brush.fill(
        "M20 42C20 31 30 28 44 29L70 29C82 29 90 35 90 44C90 53 83 57 72 57L34 57C25 57 20 51 20 42Z",
        BODY,
    );
    brush.oval(83.0, 47.0, 6.5, 8.0, CREAM);
    let head = format!(
        "transform=\"translate(84 {}) rotate({} 0 2.6)\"",
        33.0 + stance.head_drop,
        stance.head_turn
    );
    brush.group(&head, |brush| standing_head(brush, stance));
    bent_leg(brush, 30.0, BODY, CREAM);
    side_leg(brush, 70.0, BODY, CREAM);
}

/// Here (0, 0) is the neck.
fn standing_head(brush: &mut Brush, stance: Stance) {
    let far = format!("transform=\"rotate({} 11.25 -14)\"", stance.far_ear);
    brush.group(&far, |brush| brush.fill(FAR_EAR, DARK));
    brush.oval(4.0, -11.0, 13.0, 12.0, BODY);
    let near = format!("transform=\"rotate({} 0.5 -15)\"", stance.near_ear);
    brush.group(&near, |brush| {
        brush.fill(NEAR_EAR, BODY);
        brush.fill(INNER_EAR, PINK);
    });
    brush.oval(16.0, -6.0, 9.0, 6.5, CREAM);
    if stance.mouth > 0.0 {
        brush.group(&format!("opacity=\"{}\"", stance.mouth), |brush| {
            brush.fill("M14-2Q18.5 6 23-2Z", MOUTH);
            brush.oval(18.5, 1.8, 2.4, 1.6, TONGUE);
        });
    }
    brush.oval(24.0, -8.5, 3.4, 2.6, NOSE);
    brush.line(SMILE, NOSE, 1.6);
    brush.oval(8.5, -14.0, 2.5, 2.5, NOSE);
    brush.oval(9.4, -14.9, 0.9, 0.9, WHITE);
    brush.line("M-9-1Q0 5 9 1", RED, 4.0);
}

fn side_leg(brush: &mut Brush, x: f32, leg: u32, paw: u32) {
    brush.bar([x, 47.0, 8.5, 20.0, 4.25], leg);
    brush.oval(x + 6.5, 67.5, 6.5, 3.6, paw);
}

fn bent_leg(brush: &mut Brush, x: f32, leg: u32, paw: u32) {
    let path = format!("M{} 46L{} 57L{} 66", x + 4.0, x - 2.0, x + 2.0);
    brush.line(&path, leg, 8.5);
    brush.oval(x + 6.0, 67.5, 6.5, 3.6, paw);
}

/// Curled up asleep on the ground, 74 units down.
pub fn asleep(brush: &mut Brush, has_tag: bool) {
    brush.line("M16 62C10 72 30 74 48 72", BODY, 6.5);
    brush.line("M28 62C30 42 92 42 94 60", BODY, 24.0);
    brush.line("M66 58L100 66.5", BODY, 9.0);
    brush.group("transform=\"rotate(-20 44 61.5)\"", |brush| {
        brush.oval(44.0, 61.5, 7.0, 3.6, CREAM);
    });
    brush.oval(104.0, 66.5, 7.0, 4.0, CREAM);
    brush.group("transform=\"translate(86 60) rotate(10)\"", |brush| {
        sleeping_head(brush, has_tag);
    });
}

/// From the side. Here (0, 0) is the neck.
fn sleeping_head(brush: &mut Brush, has_tag: bool) {
    brush.fill(FAR_EAR, DARK);
    brush.oval(4.0, -11.0, 13.0, 12.0, BODY);
    brush.fill(NEAR_EAR, BODY);
    brush.fill(INNER_EAR, PINK);
    brush.oval(16.0, -6.0, 9.0, 6.5, CREAM);
    brush.oval(24.0, -8.5, 3.4, 2.6, NOSE);
    brush.line(SMILE, NOSE, 1.6);
    brush.group("transform=\"translate(8.5 -14)\"", |brush| {
        brush.line("M-3.5 1Q-0.5 3.5 2.5 1", NOSE, 1.6);
    });
    brush.line("M-9-1Q0 5 9 1", RED, 4.0);
    if has_tag {
        brush.oval(1.0, 4.5, 2.6, 2.6, GOLD);
    }
}

/// Standing, from the front, with its collar. `front_face` goes over it.
/// (0, 0) is the neck, and its feet are 38 units down.
pub fn front_body(brush: &mut Brush) {
    brush.line("M-8 21C-12 20-15.5 15-15.5 7", BODY, 6.5);
    halves(brush, |brush| front_leg(brush, -12.5, DARK, DARK));
    brush.fill(
        "M-9-2C-13 5-15 12-14.5 18C-14 24-9 26 0 26C9 26 14 24 14.5 18C15 12 13 5 9-2Z",
        BODY,
    );
    halves(brush, |brush| front_leg(brush, -7.0, BODY, CREAM));
    brush.oval(0.0, 12.0, 7.0, 9.0, CREAM);
    front_collar(brush);
}

/// The neck and the collar, a ring all the way around it. The head hides the back.
pub fn front_collar(brush: &mut Brush) {
    const RING: &str = "M-11.5-2A11.5 5.6 0 1 1 11.5-2A11.5 5.6 0 1 1-11.5-2Z";
    brush.fill(RING, BODY);
    brush.line(RING, RED, 4.0);
    brush.oval(0.0, 7.8, 2.6, 2.6, GOLD);
}

/// The head from the front: smiling, or frowning with its ears folded down. It
/// goes over the collar. (0, 0) is the neck, and the middle of the face is 11
/// units above it.
pub fn front_face(brush: &mut Brush, is_sad: bool) {
    let turn = if is_sad { -73.0 } else { -9.0 };
    halves(brush, |brush| {
        let ear = format!("transform=\"translate(-7.2 1.4) rotate({turn} 0.5 -15)\"");
        brush.group(&ear, |brush| {
            brush.fill(NEAR_EAR, BODY);
            // Rounds the ear's corners, which show when the face is big.
            brush.line(NEAR_EAR, BODY, 1.4);
            brush.fill(INNER_EAR, PINK);
        });
    });
    brush.oval(0.0, -11.0, 15.5, 12.5, BODY);
    let drop = if is_sad { 2.4 } else { 0.0 };
    brush.group(&format!("transform=\"translate(0 {drop})\""), |brush| {
        brush.oval(0.0, -4.4, 9.5, 6.2, CREAM);
        for x in [-8.2, 8.2] {
            brush.oval(x, -14.0, 2.5, 2.5, NOSE);
            brush.oval(x + 0.9, -14.9, 0.9, 0.9, WHITE);
        }
        if is_sad {
            brush.line("M-3.4-1Q0-4.4 3.4-1", NOSE, 1.4);
        } else {
            brush.fill("M-4-2.5Q0 6.5 4-2.5Z", MOUTH);
            brush.oval(0.0, 0.3, 2.2, 1.4, TONGUE);
            // A short line down from the nose, then a curve to each side.
            brush.line(
                "M0-6.5L0-3.2M-5-3.2Q-2.6-0.6 0-3.2Q2.6-0.6 5-3.2",
                NOSE,
                1.4,
            );
        }
        brush.oval(0.0, -8.7, 3.6, 2.6, NOSE);
    });
}

/// Draws the left half, then its mirror image.
fn halves(brush: &mut Brush, draw: impl Fn(&mut Brush)) {
    draw(brush);
    brush.group("transform=\"scale(-1 1)\"", draw);
}

/// `x` is the middle of the leg.
fn front_leg(brush: &mut Brush, x: f32, leg: u32, paw: u32) {
    brush.bar([x - 4.25, 14.0, 8.5, 20.0, 4.25], leg);
    brush.oval(x, 34.5, 5.6, 3.6, paw);
}
