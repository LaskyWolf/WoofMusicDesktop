//! Colours and sizes, taken from the WoofMusic identity (same values as the Flutter build).

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use iced::font::{Family, Weight};
use iced::widget::scrollable;
use iced::{Background, Border, Color, Font, Theme};

pub const BACKGROUND: Color = Color::BLACK;
pub const TEXT: Color = Color::WHITE;
pub const SECONDARY: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.70);
pub const HOVER: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.08);
pub const PRESSED: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.12);
/// A text field's fill: solid, so what's behind glass doesn't show through
/// the text.
pub const FIELD: Color = rgb(0x1E, 0x1E, 0x22);
/// Orange: a download run that finished with failures.
pub const WARNING: Color = rgb(0xFF, 0x95, 0x00);
pub const CLOSE: Color = rgb(0xE5, 0x48, 0x4D);
pub const CLOSE_PRESSED: Color = rgb(0xC4, 0x36, 0x3B);
/// Swift `AccentPreset.all`, with WoofMusic teal as the default in place of
/// Swift's Default Blue (which stays as Blue).
pub const ACCENTS: [(&str, Color); 13] = [
    ("Default", rgb(0x45, 0xBF, 0xB3)),
    ("Blue", Color::from_rgb(0.0, 0.48, 1.0)),
    ("Red", Color::from_rgb(0.91, 0.22, 0.22)),
    ("Orange", Color::from_rgb(0.95, 0.45, 0.13)),
    ("Amber", Color::from_rgb(0.98, 0.70, 0.15)),
    ("Green", Color::from_rgb(0.18, 0.72, 0.32)),
    ("Teal", Color::from_rgb(0.12, 0.65, 0.60)),
    ("Cyan", Color::from_rgb(0.15, 0.70, 0.90)),
    ("Purple", Color::from_rgb(0.60, 0.35, 0.90)),
    ("Pink", Color::from_rgb(0.94, 0.35, 0.66)),
    ("Indigo", Color::from_rgb(0.33, 0.40, 0.95)),
    ("Lime", Color::from_rgb(0.55, 0.75, 0.20)),
    ("Brown", Color::from_rgb(0.62, 0.43, 0.30)),
];

/// Index into `ACCENTS` of the chosen accent.
static ACCENT_INDEX: AtomicUsize = AtomicUsize::new(0);

/// The accent picked in Settings: the playing song, focus rings, the Play button.
pub fn accent() -> Color {
    ACCENTS[ACCENT_INDEX.load(Ordering::Relaxed)].1
}

/// The background wash's two colours: the accent deepened, then lightened.
pub fn wash() -> (Color, Color) {
    let c = accent();
    let toward = |target: f32, amount: f32| {
        let mix = |v: f32| v + (target - v) * amount;
        Color::from_rgb(mix(c.r), mix(c.g), mix(c.b))
    };
    (toward(0.0, 0.25), toward(1.0, 0.35))
}

/// The accent a little lighter, under the pointer.
pub fn accent_hover() -> Color {
    let c = accent();
    let lift = |v: f32| v + (1.0 - v) * 0.12;
    Color::from_rgb(lift(c.r), lift(c.g), lift(c.b))
}

/// Picks the accent named `name`; an unknown name picks the default.
pub fn set_accent(name: &str) {
    let index = ACCENTS.iter().position(|(n, _)| *n == name).unwrap_or(0);
    ACCENT_INDEX.store(index, Ordering::Relaxed);
}
/// Cover placeholder while the image downloads.
/// Swift `secondarySystemBackground` in dark mode: Keep Listening's card.
pub const CARD: Color = rgb(0x1C, 0x1C, 0x1E);
pub const PLACEHOLDER: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.06);
/// Dark tint over the glass, so white text on it keeps its contrast.
pub const GLASS_TINT: Color = Color::from_rgba(0.08, 0.08, 0.09, 0.55);

pub const INSET: f32 = 12.0;
/// The sidebar open, and folded down to its icons.
pub const SIDEBAR_WIDTH: f32 = 264.0;
pub const SIDEBAR_FOLDED: f32 = 68.0;
/// Space between the sidebar and a page's content.
pub const GUTTER: f32 = 28.0;
/// Height of a top-level page's title, under the top bar.
pub const TITLE_HEIGHT: f32 = 52.0;
pub const CONTENT_RIGHT: f32 = 32.0;
/// The player panel right of the page.
/// The round search button at the page's bottom right.
pub const FAB: f32 = 48.0;

pub const FONT: Font = Font {
    family: Family::Name("Inter Variable"),
    ..Font::DEFAULT
};
pub const fn weight(weight: Weight) -> Font {
    Font { weight, ..FONT }
}

/// Placeholder cover gradients until real covers load.
pub const PALETTES: [(Color, Color); 7] = [
    (rgb(0x5B, 0x3F, 0xC4), rgb(0xE0, 0x60, 0x9A)),
    (rgb(0xB3, 0x32, 0x4A), rgb(0xF5, 0x8A, 0x5C)),
    (rgb(0x5E, 0x5F, 0x6E), rgb(0xC9, 0xCB, 0xDA)),
    (rgb(0xE2, 0x70, 0x3A), rgb(0xF7, 0xC3, 0x5E)),
    (rgb(0x2F, 0x5F, 0xC9), rgb(0x7F, 0xD3, 0xF2)),
    (rgb(0x1F, 0x7A, 0x6A), rgb(0x7B, 0xE0, 0xA8)),
    (rgb(0x6F, 0xA4, 0x3A), rgb(0xD7, 0xE8, 0x6A)),
];

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgb8(r, g, b)
}

/// Thin overlay scrollbar, away from the window's resize edge.
pub fn scrollbar() -> scrollable::Direction {
    scrollable::Direction::Vertical(
        scrollable::Scrollbar::new()
            .width(6)
            .scroller_width(6)
            .margin(8),
    )
}

pub fn scroll_style(theme: &Theme, status: scrollable::Status) -> scrollable::Style {
    let alpha = match status {
        scrollable::Status::Dragged { .. } => 0.55,
        scrollable::Status::Hovered {
            is_vertical_scrollbar_hovered: true,
            ..
        } => 0.40,
        _ => 0.22,
    };
    let mut style = scrollable::default(theme, status);
    style.vertical_rail = scrollable::Rail {
        background: None,
        border: Border::default(),
        scroller: scrollable::Scroller {
            background: Background::Color(Color::from_rgba(1.0, 1.0, 1.0, alpha)),
            border: Border::default().rounded(3),
        },
    };
    style
}

/// How long the page's scrollbar stays after the page stops scrolling, then
/// how long it takes to fade out.
const SCROLLBAR_STAYS: Duration = Duration::from_millis(900);
const SCROLLBAR_FADES: Duration = Duration::from_millis(350);
// ponytail: one clock for the one page on screen; per-scrollable state if two pages ever scroll side by side.
static PAGE_SCROLLED: Mutex<Option<Instant>> = Mutex::new(None);

/// The page moved: show its scrollbar for a moment.
pub fn page_scrolled() {
    *PAGE_SCROLLED.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
}

/// How visible the page's scrollbar is, 0 to 1, from when the page last scrolled.
pub fn page_scrollbar() -> f32 {
    let at = *PAGE_SCROLLED.lock().unwrap_or_else(|e| e.into_inner());
    at.map_or(0.0, |at| shown(at.elapsed()))
}

/// The scrollbar's visibility this long after the page scrolled.
fn shown(since: Duration) -> f32 {
    let gone = since.saturating_sub(SCROLLBAR_STAYS);
    1.0 - (gone.as_secs_f32() / SCROLLBAR_FADES.as_secs_f32()).min(1.0)
}

/// `scroll_style` for the content page: hidden until the page scrolls or the
/// pointer is on the bar.
pub fn page_scroll_style(theme: &Theme, status: scrollable::Status) -> scrollable::Style {
    let mut style = scroll_style(theme, status);
    let on_bar = matches!(
        status,
        scrollable::Status::Dragged { .. }
            | scrollable::Status::Hovered {
                is_vertical_scrollbar_hovered: true,
                ..
            }
    );
    if !on_bar {
        let shown = page_scrollbar();
        if let Background::Color(color) = &mut style.vertical_rail.scroller.background {
            color.a *= shown;
        }
    }
    style
}

/// Window x where the area right of the sidebar begins.
pub const fn sidebar_edge(folded: bool) -> f32 {
    INSET
        + if folded {
            SIDEBAR_FOLDED
        } else {
            SIDEBAR_WIDTH
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_scrollbar_stays_then_fades() {
        assert_eq!(shown(Duration::ZERO), 1.0);
        assert_eq!(shown(SCROLLBAR_STAYS), 1.0);
        assert!((shown(SCROLLBAR_STAYS + SCROLLBAR_FADES / 2) - 0.5).abs() < 0.01);
        assert_eq!(shown(SCROLLBAR_STAYS + SCROLLBAR_FADES), 0.0);
    }
}
