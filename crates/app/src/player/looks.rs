// Swift's player looks: `FullscreenCoverOverlay`, `RadioBloom`, `SleepEndedAnimation`.
// They draw over the full player and never touch playback.
// ponytail: the radio's antenna is left out. The sleep glow is `sleep_glow.wgsl`.
// The cover's blurred halo and shadow are stacked soft rectangles: iced has no blur.

use std::time::{Duration, Instant};

use crate::design::focus::button;
use iced::alignment::{Horizontal, Vertical};
use iced::widget::canvas::{self, Canvas, Frame, Path, Stroke};
use iced::widget::{container, image, mouse_area, stack, text};
use iced::{
    Background, Border, Color, Degrees, Element, Length, Padding, Pixels, Point, Rectangle, Shadow,
    Size, Subscription, Vector, window,
};
use trop::network::models::yt_item::SongItem;

use crate::services::Artwork;
use crate::{Message, theme, ui};

const TEAL: Color = Color::from_rgb(0.37, 0.70, 0.66);
/// Shortest ripple, so a radio that loads at once still blooms.
const MINIMUM_RIPPLE: f32 = 0.9;
const RIPPLE_LIMIT: f32 = 20.0;
/// Covers burst out (0.35 s), rest, fly to the queue button (from 1.2 s), badge until the end.
const FLIGHT_START: f32 = 1.2;
const FLIGHT_END: f32 = 1.8;
const BLOOM_END: f32 = 3.4;
/// Orb spots around the cover's centre, as fractions of its side.
const ORB_SPOTS: [(f32, f32); 5] = [
    (-0.49, -0.37),
    (0.0, -0.53),
    (0.49, -0.37),
    (-0.54, 0.15),
    (0.54, 0.15),
];
/// Seconds before the end the night sky starts, and how long it lasts after it.
const PRELUDE: f32 = 10.0;
const CELEBRATION: f32 = 15.0;

#[derive(Default)]
pub struct Looks {
    pub cover: Option<FullCover>,
    bloom: Option<Bloom>,
    /// When the sleep timer ended, and what the sky says.
    slept: Option<(Instant, &'static str)>,
}

/// The full-screen cover, from the click that opened it.
#[derive(Clone, Copy, Debug)]
pub struct FullCover {
    opened: Instant,
    closing: Option<Instant>,
    /// The window was asked to go full screen, once the cover landed.
    full: bool,
    /// The window changed size: when, and where the cover was then. It
    /// glides from there to its new place.
    resized: Option<(Instant, Rectangle)>,
}

/// The full-screen cover zooms to the middle of the window, then the window
/// goes full screen and the cover grows with it. Closing waits for the window
/// to leave full screen, then zooms back.
const ZOOM: f32 = 0.45;
const GROW: f32 = 0.3;
const WAIT: f32 = 0.25;
const CLOSING: f32 = 0.35;
/// One breath in and out.
const BREATH: f32 = 10.0;
/// How much bigger the cover gets at the top of a breath: enough to read as
/// motion, and still inside the landing's margin.
const SWELL: f32 = 0.04;

struct Bloom {
    started: Instant,
    loaded: Option<Loaded>,
}

struct Loaded {
    at: Instant,
    covers: Vec<Option<String>>,
    added: usize,
}

/// What `overlay` reads from the app.
pub struct Scene<'a> {
    pub window: Size,
    /// Where the cover sits in the full player.
    pub cover: Rectangle,
    pub covers: &'a ui::Covers,
    pub sleep_left: Option<Duration>,
}

fn ramp(t: f32, from: f32, to: f32) -> f32 {
    ((t - from) / (to - from)).clamp(0.0, 1.0)
}

fn ease(x: f32) -> f32 {
    x * x * (3.0 - 2.0 * x)
}

fn smoother(x: f32) -> f32 {
    x * x * x * (x * (x * 6.0 - 15.0) + 10.0)
}

impl Looks {
    /// Opens the full-screen cover.
    pub fn open_cover(&mut self, now: Instant) {
        self.cover = Some(FullCover {
            opened: now,
            closing: None,
            full: false,
            resized: None,
        });
    }

    /// True once, when the cover has landed: the window goes full screen then.
    pub fn cover_landed(&mut self, now: Instant) -> bool {
        match &mut self.cover {
            Some(cover)
                if !cover.full
                    && cover.closing.is_none()
                    && now.saturating_duration_since(cover.opened).as_secs_f32() >= ZOOM =>
            {
                cover.full = true;
                true
            }
            _ => false,
        }
    }

    /// Sends the cover back; `settle` drops it once it's there. True when the
    /// window should leave full screen: the cover waits for it.
    pub fn close_cover(&mut self, now: Instant) -> bool {
        let Some(cover) = &mut self.cover else {
            return false;
        };
        if cover.closing.is_some() {
            return false;
        }
        let wait = if cover.full { WAIT } else { 0.0 };
        cover.closing = Some(now + Duration::from_secs_f32(wait));
        cover.full
    }

    /// The window is changing from `old`: the cover glides from where it is.
    pub fn window_resized(&mut self, now: Instant, old: Size) {
        if let Some(cover) = &mut self.cover {
            cover.resized = Some((now, cover.target(now, old)));
        }
    }

    /// Whether the full-screen cover is open and not on its way back.
    pub fn cover_open(&self) -> bool {
        self.cover.is_some_and(|cover| cover.closing.is_none())
    }

    /// Drops the cover once its closing flight has landed.
    pub fn settle(&mut self, now: Instant) {
        if self.cover.is_some_and(|cover| {
            (cover.closing)
                .is_some_and(|at| now.saturating_duration_since(at).as_secs_f32() >= CLOSING)
        }) {
            self.cover = None;
        }
    }

    pub fn bloom_start(&mut self, now: Instant) {
        self.bloom = Some(Bloom {
            started: now,
            loaded: None,
        });
    }

    /// The radio's songs arrived (`covers` empty and `added` 0 when it failed).
    pub fn bloom_loaded(&mut self, now: Instant, songs: &[SongItem], added: usize) {
        if let Some(bloom) = &mut self.bloom {
            bloom.loaded = Some(Loaded {
                at: now,
                covers: songs
                    .iter()
                    .take(5)
                    .map(|song| song.thumbnail_url.clone())
                    .collect(),
                added,
            });
        }
    }

    pub fn slept(&mut self, now: Instant, message: &'static str) {
        self.slept = Some((now, message));
    }

    /// Seconds into the night sky: negative before the timer ends.
    fn sky_time(&self, now: Instant, left: Option<Duration>) -> Option<f32> {
        if let Some((end, _)) = self.slept {
            let t = now.saturating_duration_since(end).as_secs_f32();
            return (t < CELEBRATION).then_some(t);
        }
        left.map(|left| -left.as_secs_f32())
            .filter(|t| *t > -PRELUDE)
    }

    fn bloom_time(&self, now: Instant) -> Option<(&Bloom, f32)> {
        let bloom = self.bloom.as_ref()?;
        Some((
            bloom,
            now.saturating_duration_since(bloom.started).as_secs_f32(),
        ))
    }

    /// True while something moves; the app then asks for frames.
    pub fn active(&self, now: Instant, left: Option<Duration>) -> bool {
        // The open cover breathes and its motes drift.
        self.cover.is_some()
            || self.sky_time(now, left).is_some()
            || self
                .bloom_time(now)
                .is_some_and(|(bloom, _)| match &bloom.loaded {
                    Some(loaded) => {
                        now.saturating_duration_since(loaded.at).as_secs_f32() < BLOOM_END
                    }
                    None => true,
                })
    }

    pub fn subscription(&self, left: Option<Duration>) -> Subscription<Message> {
        if self.active(Instant::now(), left) {
            window::frames().map(Message::LooksFrame)
        } else {
            Subscription::none()
        }
    }

    /// The bloom and the night sky over the full player, if either runs.
    pub fn overlay<'a>(&'a self, now: Instant, scene: &Scene<'a>) -> Option<Element<'a, Message>> {
        let mut layers = stack![];
        let mut any = false;
        if let Some(t) = self.sky_time(now, scene.sleep_left) {
            let message = self.slept.map_or("", |(_, message)| message);
            let sky = |under| {
                Canvas::new(Sky {
                    t,
                    message,
                    cover: scene.cover,
                    under,
                })
                .width(Length::Fill)
                .height(Length::Fill)
            };
            layers = layers
                .push(sky(true))
                .push(crate::sleep_glow::layer(sleep_glow(t)))
                .push(sky(false));
            any = true;
        }
        if let Some((bloom, elapsed)) = self.bloom_time(now) {
            let cover = scene.cover;
            let since = bloom
                .loaded
                .as_ref()
                .map(|loaded| now.saturating_duration_since(loaded.at).as_secs_f32());
            let rippling = if since.is_none() {
                elapsed < RIPPLE_LIMIT
            } else {
                elapsed < MINIMUM_RIPPLE
            };
            if rippling {
                layers = layers.push(
                    Canvas::new(Rings { cover, elapsed })
                        .width(Length::Fill)
                        .height(Length::Fill),
                );
                any = true;
            }
            if let (Some(loaded), Some(since)) = (&bloom.loaded, since)
                && since < BLOOM_END
            {
                layers = layers.push(orbs(loaded, since, cover, scene));
                any = true;
            }
        }
        any.then(|| {
            container(layers)
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
        })
    }
}

struct Rings {
    cover: Rectangle,
    elapsed: f32,
}

impl canvas::Program<Message> for Rings {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &iced::Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let center = self.cover.center();
        for ring in 0..3 {
            let time = self.elapsed - ring as f32 * 0.3;
            if time < 0.0 {
                continue;
            }
            let p = time.rem_euclid(1.2) / 1.2;
            let size = self.cover.size() * (1.0 + 0.5 * p);
            let path = Path::rounded_rectangle(
                Point::new(center.x - size.width / 2.0, center.y - size.height / 2.0),
                size,
                (18.0 + 20.0 * p).into(),
            );
            frame.stroke(
                &path,
                Stroke::default()
                    .with_color(Color {
                        a: 0.85 * (1.0 - p),
                        ..TEAL
                    })
                    .with_width(2.0),
            );
        }
        vec![frame.into_geometry()]
    }
}

/// The covers burst around the cover, fly to the queue button, and a badge counts them.
fn orbs<'a>(
    loaded: &'a Loaded,
    since: f32,
    cover: Rectangle,
    scene: &Scene<'a>,
) -> Element<'a, Message> {
    // ponytail: the queue button is where the bar puts it by default, not measured.
    let target = Point::new(scene.window.width - 150.0, scene.window.height - 44.0);
    let center = cover.center();
    let side = cover.width;
    let burst = ease(ramp(since, 0.0, 0.35));
    let flight = ease(ramp(since, FLIGHT_START, FLIGHT_END));
    let mut layers = stack![];
    if flight < 1.0 {
        for (index, url) in loaded.covers.iter().enumerate() {
            let (dx, dy) = ORB_SPOTS[index % ORB_SPOTS.len()];
            let spot = Point::new(center.x + dx * side, center.y + dy * side);
            let from = Point::new(
                center.x + (spot.x - center.x) * burst,
                center.y + (spot.y - center.y) * burst,
            );
            let at = Point::new(
                from.x + (target.x - from.x) * flight,
                from.y + (target.y - from.y) * flight,
            );
            let size = 52.0 * (0.3 + 0.7 * burst) * (1.0 - 0.75 * flight);
            layers = layers.push(
                container(ui::cover(scene.covers, url.as_deref(), size, 10.0)).padding(Padding {
                    top: at.y - size / 2.0,
                    left: at.x - size / 2.0,
                    ..Padding::ZERO
                }),
            );
        }
    }
    if since >= FLIGHT_END && loaded.added > 0 {
        layers = layers.push(
            container(
                container(
                    text(format!("+{}", loaded.added))
                        .size(11)
                        .font(theme::weight(iced::font::Weight::ExtraBold))
                        .color(Color::from_rgb(0.02, 0.13, 0.11)),
                )
                .padding([2, 6])
                .style(|_| container::Style {
                    background: Some(Background::Color(TEAL)),
                    border: Border::default().rounded(10),
                    ..container::Style::default()
                }),
            )
            .padding(Padding {
                top: target.y - 24.0,
                left: target.x + 4.0,
                ..Padding::ZERO
            }),
        );
    }
    layers.into()
}

/// Swift `SleepAnimationFrame`, `t` s from the timer's end: the tint
/// (`under`), then over the glow the sparkles, the comets and the title.
struct Sky {
    t: f32,
    message: &'static str,
    /// Where the cover is, so the comets and the title stay over it.
    cover: Rectangle,
    under: bool,
}

const GLYPH: Color = Color::from_rgb(226.0 / 255.0, 223.0 / 255.0, 1.0);
const SCRIPT: iced::Font = iced::Font::with_name("Great Vibes");

/// One sparkle or star: where (fractions of the screen), when, how big.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Sparkle {
    x: f32,
    y: f32,
    start: f32,
    life: f32,
    size: f32,
    tilt: f32,
    star: bool,
}

/// Swift `SeededRandom` (SplitMix64), so the stars never move.
struct Seeded(u64);

impl Seeded {
    fn next(&mut self, from: f64, to: f64) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        value ^= value >> 31;
        from + (to - from) * ((value >> 11) as f64 / (1u64 << 53) as f64)
    }
}

/// Swift `sparkles`: 8 on each side, 5 along the top, 2 over the cover.
fn sparkles() -> Vec<Sparkle> {
    let mut random = Seeded(11);
    let mut all = Vec::new();
    let groups = [
        (8, (0.04, 0.22), (0.03, 0.64), (13.0, 24.0)),
        (8, (0.78, 0.96), (0.03, 0.64), (13.0, 24.0)),
        (5, (0.2, 0.8), (0.02, 0.13), (12.0, 20.0)),
        (2, (0.35, 0.65), (0.2, 0.4), (11.0, 15.0)),
    ];
    for (count, x, y, size) in groups {
        for _ in 0..count {
            let mut next = |(from, to): (f64, f64)| random.next(from, to) as f32;
            all.push(Sparkle {
                x: next(x),
                y: next(y),
                start: next((2.0, 11.8)),
                life: next((1.5, 2.8)),
                size: next(size),
                tilt: next((-35.0, 35.0)),
                star: next((0.0, 1.0)) > 0.55,
            });
        }
    }
    all
}

/// Swift `comets`: start, length, and from and to as fractions of the cover area.
type Comet = (f32, f32, (f32, f32), (f32, f32));
const COMETS: [Comet; 3] = [
    (3.8, 1.7, (1.25, -0.12), (0.62, 0.34)),
    (7.2, 1.7, (1.15, -0.2), (0.34, 0.5)),
    (10.6, 1.7, (1.3, 0.06), (0.55, 0.28)),
];

/// The glow's values at `t` (Swift `SleepAnimationFrame.body`).
fn sleep_glow(t: f32) -> crate::sleep_glow::Glow {
    let out_glow = 1.0 - ease(ramp(t, 12.0, 15.0));
    let enter = smoother(ramp(t, -10.0, -6.0));
    let pre_glow = 0.15 * enter;
    let main_glow = ease(ramp(t, 0.0, 4.8));
    // ponytail: the waves follow the timeline, not the wall clock, so they
    // stop while a paused song holds the prelude; Swift keeps them moving.
    let wave_time = t + PRELUDE;
    let breath =
        1.0 + 0.18 * (wave_time * 2.4).sin() * (1.0 - main_glow) * smoother(ramp(t, -8.0, -5.0));
    crate::sleep_glow::Glow {
        time: wave_time,
        strength: (pre_glow + (1.0 - pre_glow) * main_glow) * breath * out_glow,
        boost: 1.0 + 2.8 * (1.0 - main_glow) * enter,
        outset: 44.0 * (1.0 - enter),
        opacity: smoother(ramp(t, -10.0, -7.0)),
    }
}

/// Swift `SparkleShape`: four points with concave sides, radius 1 at `(0, 0)`.
fn sparkle_path(radius: f32) -> Path {
    Path::new(|path| {
        let p = |x: f32, y: f32| Point::new(x * radius, y * radius);
        path.move_to(p(0.0, -1.0));
        path.bezier_curve_to(p(0.1, -0.28), p(0.28, -0.1), p(1.0, 0.0));
        path.bezier_curve_to(p(0.28, 0.1), p(0.1, 0.28), p(0.0, 1.0));
        path.bezier_curve_to(p(-0.1, 0.28), p(-0.28, 0.1), p(-1.0, 0.0));
        path.bezier_curve_to(p(-0.28, -0.1), p(-0.1, -0.28), p(0.0, -1.0));
        path.close();
    })
}

/// Swift `StarShape`: five points, the inner ones at 0.45.
fn star_path(radius: f32) -> Path {
    Path::new(|path| {
        for i in 0..10 {
            let r = if i % 2 == 0 { 1.0 } else { 0.45 } * radius;
            let angle = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
            let point = Point::new(angle.cos() * r, angle.sin() * r);
            if i == 0 {
                path.move_to(point);
            } else {
                path.line_to(point);
            }
        }
        path.close();
    })
}

/// Swift `glyph`: a star or a sparkle `size` wide at the frame's origin,
/// with its soft glow (a 4 pt shadow, faked with rings).
fn glyph(frame: &mut Frame, star: bool, size: f32, alpha: f32) {
    for ring in 1..=3 {
        frame.fill(
            &Path::circle(Point::ORIGIN, size * (0.2 + 0.12 * ring as f32)),
            Color {
                a: 0.12 * alpha,
                ..GLYPH
            },
        );
    }
    let color = Color { a: alpha, ..GLYPH };
    if star {
        let path = star_path(size / 2.0);
        frame.fill(&path, color);
        frame.stroke(
            &path,
            Stroke::default()
                .with_color(color)
                .with_width(size * 0.09)
                .with_line_join(canvas::LineJoin::Round),
        );
    } else {
        frame.fill(&sparkle_path(size / 2.0), color);
    }
}

/// `text` with a soft edge `spread` px wide: faint copies on a ring around
/// it (iced's canvas has no blur or shadow). Each copy is a full text draw,
/// so a few.
fn soft_text(frame: &mut Frame, text: &canvas::Text, spread: f32, offset: (f32, f32)) {
    let at = |x: f32, y: f32, a: f32| canvas::Text {
        position: Point::new(
            text.position.x + offset.0 + x,
            text.position.y + offset.1 + y,
        ),
        color: Color { a, ..text.color },
        ..text.clone()
    };
    if spread < 0.5 {
        frame.fill_text(at(0.0, 0.0, text.color.a));
        return;
    }
    for i in 0..8 {
        let angle = i as f32 * std::f32::consts::TAU / 8.0;
        frame.fill_text(at(
            spread * angle.cos(),
            spread * angle.sin(),
            text.color.a / 5.0,
        ));
    }
}

impl canvas::Program<Message> for Sky {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &iced::Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let t = self.t;
        let size = bounds.size();
        let mut frame = Frame::new(renderer, size);
        let out = 1.0 - ease(ramp(t, 12.5, 15.0));
        if self.under {
            self.draw_tint(&mut frame, size, out);
            return vec![frame.into_geometry()];
        }
        let (w, h) = (size.width, size.height);
        // The cover's column: centred on the cover, the whole height (Swift's
        // left half in landscape, the top 58% in portrait).
        let area = if w > h {
            Size::new(2.0 * self.cover.center_x(), h)
        } else {
            Size::new(w, h * 0.58)
        };
        self.draw_sparkles(&mut frame, size, area, out);
        draw_comets(&mut frame, t, area, w.min(h) / 300.0);
        self.draw_title(&mut frame, size, area);
        vec![frame.into_geometry()]
    }
}

impl Sky {
    /// The tint under the player, `out` of the way faded.
    fn draw_tint(&self, frame: &mut Frame, size: Size, out: f32) {
        let t = self.t;
        let pre = 0.4 * ease(ramp(t, -PRELUDE, 0.0));
        let tint = (pre + (1.0 - pre) * ease(ramp(t, 0.0, 3.2))) * out;
        let top = Color::from_rgba(40.0 / 255.0, 36.0 / 255.0, 120.0 / 255.0, 0.4 * tint);
        let bottom = Color::from_rgba(24.0 / 255.0, 30.0 / 255.0, 90.0 / 255.0, 0.28 * tint);
        // Swift's gradient runs 240 pt past the bottom.
        frame.fill_rectangle(
            Point::ORIGIN,
            size,
            canvas::Fill::from(canvas::Gradient::Linear(
                canvas::gradient::Linear::new(Point::ORIGIN, Point::new(0.0, size.height + 240.0))
                    .add_stop(0.0, top)
                    .add_stop(1.0, bottom),
            )),
        );
    }

    /// The sparkles and stars that twinkle over the cover's `area`.
    fn draw_sparkles(&self, frame: &mut Frame, size: Size, area: Size, out: f32) {
        let t = self.t;
        let (w, h) = (size.width, size.height);
        let scale = w.min(h) / 300.0;
        let landscape = w > h;
        let gate = ease(ramp(t, 2.0, 4.2)) * (1.0 - ease(ramp(t, 12.0, 14.5)));
        for sparkle in sparkles() {
            let progress = (t - sparkle.start) / sparkle.life;
            if !(0.0..1.0).contains(&progress) || progress == 0.0 || gate <= 0.0 || out <= 0.0 {
                continue;
            }
            let bell = (progress * std::f32::consts::PI).sin();
            let x = sparkle.x * if landscape { area.width } else { w };
            frame.with_save(|frame| {
                frame.translate(iced::Vector::new(x, sparkle.y * h));
                frame.rotate(Degrees(sparkle.tilt * progress));
                frame.scale(0.5 + 0.75 * bell);
                glyph(frame, sparkle.star, sparkle.size * scale, bell * out * gate);
            });
        }
    }

    /// The message in a soft glow, over the cover's column in landscape,
    /// the middle in portrait.
    fn draw_title(&self, frame: &mut Frame, size: Size, area: Size) {
        let t = self.t;
        let (w, h) = (size.width, size.height);
        let strength = ease(ramp(t, 3.0, 4.6)) * (1.0 - ease(ramp(t, 12.3, 14.5)));
        if strength <= 0.0 {
            return;
        }
        let centre = if w > h {
            Point::new(area.width / 2.0, area.height / 2.0)
        } else {
            Point::new(w / 2.0, h / 2.0)
        };
        // ponytail: Swift centres the letters' ink and shrinks a title too
        // wide for its column; the messages are short, the box centre is close.
        let title = |color: Color| canvas::Text {
            content: self.message.to_owned(),
            position: centre,
            color,
            // One size the whole time: a new size each frame would draw
            // every letter again (Swift also grows it from 94%).
            size: Pixels(w.min(h) * 0.17),
            font: SCRIPT,
            align_x: iced::advanced::text::Alignment::Center,
            align_y: Vertical::Center,
            ..canvas::Text::default()
        };
        let blur = (1.0 - strength) * 12.0;
        let dark = Color::from_rgba(0.04, 0.03, 0.24, 0.6 * strength);
        let lavender = Color::from_rgba(0.67, 0.63, 1.0, 0.5 * strength);
        soft_text(frame, &title(lavender), 8.0 + blur, (0.0, 0.0));
        soft_text(frame, &title(dark), 0.0, (0.0, 2.0));
        soft_text(
            frame,
            &title(Color {
                a: strength,
                ..Color::WHITE
            }),
            blur,
            (0.0, 0.0),
        );
    }
}

/// The comets shooting across the cover's `area`, `scale` big, at `t` seconds.
fn draw_comets(frame: &mut Frame, t: f32, area: Size, scale: f32) {
    for (start, length, from, to) in COMETS {
        let progress = (t - start) / length;
        if progress <= 0.0 || progress >= 1.0 {
            continue;
        }
        let travel = progress.powf(1.3);
        let arrival = 1.0 - ease(((progress - 0.7) / 0.3).clamp(0.0, 1.0));
        let from = Point::new(from.0 * area.width, from.1 * area.height);
        let to = Point::new(to.0 * area.width, to.1 * area.height);
        let angle = (to.y - from.y).atan2(to.x - from.x);
        let tail = 110.0 * scale;
        frame.with_save(|frame| {
            frame.translate(iced::Vector::new(
                from.x + (to.x - from.x) * travel,
                from.y + (to.y - from.y) * travel,
            ));
            frame.rotate(angle);
            frame.scale(0.5 + 0.5 * arrival);
            let color = |a: f32| Color {
                a: a * arrival,
                ..GLYPH
            };
            frame.fill(
                &Path::rounded_rectangle(Point::new(-tail, -1.5), Size::new(tail, 3.0), 1.5.into()),
                canvas::Gradient::Linear(
                    canvas::gradient::Linear::new(Point::new(-tail, 0.0), Point::ORIGIN)
                        .add_stop(0.0, Color::TRANSPARENT)
                        .add_stop(0.5, color(0.35))
                        .add_stop(1.0, color(0.95)),
                ),
            );
            glyph(frame, false, 16.0 * scale, arrival);
        });
    }
}

/// Where the full-screen cover is `now`.
#[derive(Debug, PartialEq)]
struct Motion {
    /// 0 on the player, 1 landed in the middle.
    flight: f32,
    /// The player's colours behind it.
    backdrop: f32,
    /// The button.
    landed: f32,
    /// 0 to 1 and back, once every `BREATH` seconds.
    breath: f32,
}

impl FullCover {
    /// Where it lands in `window`, gliding there after a resize.
    fn target(&self, now: Instant, window: Size) -> Rectangle {
        let place = landing(window);
        match self.resized {
            Some((at, before)) => {
                let t = now.saturating_duration_since(at).as_secs_f32();
                lerp(before, place, smoother(ramp(t, 0.0, GROW)))
            }
            None => place,
        }
    }

    /// How much of the player's colours shows behind it.
    pub fn backdrop(&self, now: Instant) -> f32 {
        self.motion(now).backdrop
    }

    fn motion(&self, now: Instant) -> Motion {
        let t = now.saturating_duration_since(self.opened).as_secs_f32();
        let back = self.closing.map_or(1.0, |at| {
            1.0 - smoother(ramp(
                now.saturating_duration_since(at).as_secs_f32(),
                0.0,
                CLOSING,
            ))
        });
        // Fast, then settling: no bounce.
        let zoom = 1.0 - (1.0 - ramp(t, 0.0, ZOOM)).powi(4);
        let landed = ease(ramp(t, ZOOM * 0.7, ZOOM + 0.2)) * back;
        let since = (t - ZOOM).max(0.0);
        let breath = (1.0 - (since / BREATH * std::f32::consts::TAU).cos()) / 2.0;
        Motion {
            flight: zoom * back,
            backdrop: ease(ramp(t, 0.0, ZOOM * 0.6)) * back,
            landed,
            breath: breath * landed,
        }
    }
}

fn lerp(from: Rectangle, to: Rectangle, t: f32) -> Rectangle {
    let mix = |a: f32, b: f32| a + (b - a) * t;
    Rectangle {
        x: mix(from.x, to.x),
        y: mix(from.y, to.y),
        width: mix(from.width, to.width),
        height: mix(from.height, to.height),
    }
}

/// As large a square as the screen holds, `MARGIN` from its edges, centred.
fn landing(window: Size) -> Rectangle {
    const MARGIN: f32 = 48.0;
    let side = (window.width.min(window.height) - 2.0 * MARGIN).max(0.0);
    Rectangle::new(
        Point::new((window.width - side) / 2.0, (window.height - side) / 2.0),
        Size::new(side, side),
    )
}

/// The cover's corners on the player, and landed.
const CORNER: (f32, f32) = (12.0, 22.0);

/// What `fullscreen_cover` draws from.
pub struct CoverScene<'a> {
    pub artwork: Option<&'a Artwork>,
    pub song: &'a SongItem,
    pub background: Element<'a, Message>,
    pub covers: &'a ui::Covers,
    pub playing: bool,
    pub window: Size,
    /// Where the cover sits in the full player: it flies from and back there.
    pub from: Rectangle,
    /// The music video, shown wide in the cover's place.
    pub video: Option<crate::bleed::Video>,
}

/// A picture drawn where it is, between pixels: iced's `image` rounds to
/// whole ones, so the slow breath would step a pixel at a time.
// ponytail: stretches to its bounds, fine for square artwork.
struct Unsnapped {
    handle: image::Handle,
    radius: f32,
}

impl canvas::Program<Message> for Unsnapped {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let mut picture = canvas::Image::new(&self.handle).snap(false);
        picture.border_radius = self.radius.into();
        frame.draw_image(Rectangle::with_size(bounds.size()), picture);
        vec![frame.into_geometry()]
    }
}

/// The full-screen cover: it zooms from the player to the middle, with a soft
/// shadow, and breathes there over the player's colours. A click anywhere,
/// Escape, F or F11 sends it back.
pub fn fullscreen_cover<'a>(
    cover: &FullCover,
    now: Instant,
    scene: CoverScene<'a>,
) -> Element<'a, Message> {
    let CoverScene {
        artwork,
        song,
        background,
        covers,
        playing,
        window,
        from,
        video,
    } = scene;
    let m = cover.motion(now);
    let rect = lerp(from, cover.target(now, window), m.flight);
    let side = rect.width * (1.0 + SWELL * m.breath);
    let corner = CORNER.0 + (CORNER.1 - CORNER.0) * m.flight;
    let (picture, size) = cover_picture(video, artwork, covers, song, side, corner, window);
    let lift = m.flight.clamp(0.0, 1.0);
    let card = container(picture).style(move |_| container::Style {
        border: Border::default().rounded(corner),
        shadow: Shadow {
            color: Color {
                a: 0.45 * lift,
                ..Color::BLACK
            },
            offset: Vector::new(0.0, 28.0 * lift),
            blur_radius: 70.0 * lift,
        },
        ..container::Style::default()
    });
    let shown = m.landed;
    let middle = rect.center();
    let layers = stack![
        background,
        container(card).padding(Padding {
            top: (middle.y - size.height / 2.0).max(0.0),
            left: (middle.x - size.width / 2.0).max(0.0),
            ..Padding::ZERO
        }),
        container(bedside_clock(window, shown))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Left)
            .align_y(Vertical::Bottom)
            .padding(48),
        container(cover_play(playing, shown))
            .center_x(PLAY_SIDE)
            .center_y(PLAY_SIDE)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Right)
            .align_y(Vertical::Bottom)
            .padding(24),
    ];
    mouse_area(layers)
        .on_press(Message::FullscreenCover(false))
        .into()
}

/// The full-screen cover's picture, `side` big with `corner`s, and its
/// size. A video keeps the cover's height and is as wide as its shape.
fn cover_picture<'a>(
    video: Option<crate::bleed::Video>,
    artwork: Option<&'a Artwork>,
    covers: &'a ui::Covers,
    song: &'a SongItem,
    side: f32,
    corner: f32,
    window: Size,
) -> (Element<'a, Message>, Size) {
    let size = match &video {
        Some(_) => {
            let width = (side * ui::VIDEO_SHAPE).min(window.width * 0.9);
            Size::new(width, width / ui::VIDEO_SHAPE)
        }
        None => Size::new(side, side),
    };
    let picture: Element<'a, Message> = match (video, artwork) {
        (Some(video), artwork) => container(crate::bleed::cover(
            artwork.map(|artwork| &artwork.image),
            Some(video),
            0.0,
            corner,
        ))
        .width(size.width)
        .height(size.height)
        .into(),
        (None, Some(artwork)) => Canvas::new(Unsnapped {
            handle: artwork.image.clone(),
            radius: corner,
        })
        .width(side)
        .height(side)
        .into(),
        (None, None) => ui::cover(covers, song.thumbnail_url.as_deref(), side, corner),
    };
    (picture, size)
}

/// The full-screen cover's round Play button.
const PLAY_SIDE: f32 = 56.0;

/// Play or Pause in the corner, `shown` of the way in; it answers once
/// it's more than half there.
fn cover_play<'a>(playing: bool, shown: f32) -> Element<'a, Message> {
    let glyph = if playing {
        crate::icons::PAUSE
    } else {
        crate::icons::PLAY
    };
    button(
        container(
            ui::icon(glyph, 22.0)
                .opacity(shown)
                .style(|_, _| iced::widget::svg::Style {
                    color: Some(Color::WHITE),
                }),
        )
        .center(PLAY_SIDE),
    )
    .padding(0)
    .on_press_maybe((shown > 0.5).then_some(Message::TogglePlay))
    .style(move |_, status| button::Style {
        background: Some(Background::Color(Color {
            a: shown
                * if status == button::Status::Hovered {
                    0.3
                } else {
                    0.18
                },
            ..Color::WHITE
        })),
        border: Border::default().rounded(PLAY_SIDE / 2.0),
        ..button::Style::default()
    })
    .into()
}

/// A bedside clock: the time big, the day under it, `shown` of the way in.
fn bedside_clock<'a>(window: Size, shown: f32) -> Element<'a, Message> {
    let clock_size = window.width.min(window.height) * 0.11;
    let today = jiff::Zoned::now();
    iced::widget::column![
        text(today.strftime("%H:%M").to_string())
            .size(clock_size)
            .font(theme::weight(iced::font::Weight::Bold))
            .color(Color {
                a: shown,
                ..Color::WHITE
            }),
        text(today.strftime("%A %-d %B").to_string())
            .size((clock_size * 0.22).max(14.0))
            .font(theme::weight(iced::font::Weight::Medium))
            .color(Color {
                a: 0.75 * shown,
                ..Color::WHITE
            }),
    ]
    .spacing(clock_size * 0.04)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sky_runs_from_ten_seconds_before_to_fifteen_after() {
        let mut looks = Looks::default();
        let now = Instant::now();
        assert_eq!(looks.sky_time(now, None), None);
        assert_eq!(looks.sky_time(now, Some(Duration::from_secs(30))), None);
        let t = looks.sky_time(now, Some(Duration::from_secs(4))).unwrap();
        assert!((t + 4.0).abs() < 0.01);
        looks.slept(now, "Sleep well");
        assert!(looks.sky_time(now + Duration::from_secs(5), None).is_some());
        assert_eq!(looks.sky_time(now + Duration::from_secs(16), None), None);
    }

    /// Swift's seeded layout: 23 stars, each inside its group's ranges.
    #[test]
    fn the_stars_always_sit_in_the_same_places() {
        let stars = sparkles();
        assert_eq!(stars.len(), 23);
        assert_eq!(stars, sparkles());
        assert!(stars[..8].iter().all(|s| (0.04..=0.22).contains(&s.x)));
        assert!(stars[8..16].iter().all(|s| (0.78..=0.96).contains(&s.x)));
        assert!(stars.iter().all(|s| (2.0..=11.8).contains(&s.start)));
        assert!(stars.iter().any(|s| s.star) && stars.iter().any(|s| !s.star));
        // The glow is gone before the end and full once the timer ends.
        assert_eq!(sleep_glow(15.0).strength, 0.0);
        assert!((sleep_glow(5.0).strength - 1.0).abs() < 1e-5);
    }

    #[test]
    fn the_cover_zooms_then_goes_full_screen_and_back() {
        let mut looks = Looks::default();
        let now = Instant::now();
        let s = |s: f32| now + Duration::from_secs_f32(s);
        looks.open_cover(now);
        let at = |looks: &Looks, t: f32| looks.cover.unwrap().motion(s(t));
        // Lands without overshooting; the window goes full screen after.
        let mut last = 0.0;
        for step in 0..=40 {
            let flight = at(&looks, step as f32 * ZOOM / 40.0).flight;
            assert!(flight >= last && flight <= 1.0);
            last = flight;
        }
        assert!(!looks.cover_landed(s(ZOOM * 0.9)));
        assert!(looks.cover_landed(s(ZOOM)));
        assert!(!looks.cover_landed(s(ZOOM + 0.1)));
        // The window grows: the cover glides from its old place.
        let small = Size::new(800.0, 600.0);
        let big = Size::new(1600.0, 1000.0);
        looks.window_resized(s(1.0), small);
        let cover = looks.cover.unwrap();
        assert_eq!(cover.target(s(1.0), big), landing(small));
        assert_eq!(cover.target(s(1.0 + GROW), big), landing(big));
        // Closing waits for the window to leave full screen.
        assert!(looks.close_cover(s(2.0)));
        assert!(!looks.cover_open());
        assert!((at(&looks, 2.0 + WAIT).flight - 1.0).abs() < 1e-4);
        assert!(at(&looks, 2.01 + WAIT + CLOSING).flight < 1e-4);
        looks.settle(s(2.01 + WAIT + CLOSING));
        assert!(looks.cover.is_none());
    }

    #[test]
    fn bloom_ends_after_its_flight() {
        let mut looks = Looks::default();
        let now = Instant::now();
        looks.bloom_start(now);
        assert!(looks.active(now, None));
        looks.bloom_loaded(now, &[], 0);
        assert!(!looks.active(now + Duration::from_secs_f32(BLOOM_END + 0.1), None));
    }
}
