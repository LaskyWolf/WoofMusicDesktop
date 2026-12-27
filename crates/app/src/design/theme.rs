//! Colours and sizes, taken from the WoofMusic identity (same values as the Flutter build).

use std::borrow::Cow;
use std::cell::Cell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::font::{Family, Weight};
use iced::widget::scrollable;
use iced::{
    Background, Border, Color, Element, Event, Font, Length, Rectangle, Size, Theme, Vector,
};
use trop::detail::page_look::PageLook;
use trop::settings::settings_store::ThemeMode;

/// Light or dark, from the Theme Mode setting (Swift `ThemeMode`) and,
/// on System, the desktop's preference.
static LIGHT: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// Set while a surface that is always dark (the player, over its
    /// darkened artwork) builds or draws: see `always_dark`.
    static FORCED_DARK: Cell<bool> = const { Cell::new(false) };
    /// Set while a page with a style of its own builds or draws: see `page`.
    static PAGE: Cell<PageStyle> = const { Cell::new(PageStyle { colors: None, title: None, cover: None }) };
}

/// What an album, playlist or artist page takes from its cover and genre.
#[derive(Debug, Clone, Copy, Default)]
pub struct PageStyle {
    pub colors: Option<PageColors>,
    /// The title's font and its size.
    pub title: Option<(Font, f32)>,
    /// The height of its big cover, which is behind the page.
    pub cover: Option<f32>,
}

#[derive(Debug, Clone, Copy)]
pub struct PageColors {
    ground: Color,
    ink: Color,
    soft_ink: Color,
    accent: Color,
    on_accent: Color,
    accent_text: Color,
}

impl From<PageLook> for PageColors {
    fn from(look: PageLook) -> Self {
        Self {
            ground: from_rgb(look.ground),
            ink: from_rgb(look.ink),
            soft_ink: from_rgb(look.soft_ink),
            accent: from_rgb(look.accent),
            on_accent: from_rgb(look.on_accent),
            accent_text: from_rgb(look.accent_text),
        }
    }
}

pub fn from_rgb([r, g, b]: [f64; 3]) -> Color {
    Color::from_rgb(r as f32, g as f32, b as f32)
}

/// The page's own colours, except on a surface that is always dark.
fn page_colors() -> Option<PageColors> {
    let forced_dark = FORCED_DARK.with(Cell::get);
    PAGE.with(Cell::get).colors.filter(|_| !forced_dark)
}

/// The height of the big cover behind the page, when it has one.
pub fn page_cover() -> Option<f32> {
    PAGE.with(Cell::get).cover
}

/// The font and size of the page's title, when it has its own.
pub fn page_title() -> Option<(Font, f32)> {
    PAGE.with(Cell::get).title
}

/// The Theme Mode setting, and what the desktop prefers (for System).
static MODE: Mutex<(ThemeMode, bool)> = Mutex::new((ThemeMode::System, false));

/// The Theme Mode setting changed.
pub fn set_mode(mode: ThemeMode) {
    let mut both = MODE.lock().unwrap_or_else(|e| e.into_inner());
    both.0 = mode;
    set_light(resolve(*both));
}

/// The desktop's light or dark preference changed.
pub fn set_system(mode: iced::theme::Mode) {
    let mut both = MODE.lock().unwrap_or_else(|e| e.into_inner());
    both.1 = mode == iced::theme::Mode::Light;
    set_light(resolve(*both));
}

/// Light or not, from the setting and the desktop's preference. A desktop
/// that states none reads as dark, the app's own look.
fn resolve((mode, system_light): (ThemeMode, bool)) -> bool {
    match mode {
        ThemeMode::System => system_light,
        ThemeMode::Light => true,
        ThemeMode::Dark => false,
    }
}

fn set_light(light: bool) {
    LIGHT.store(light, Ordering::Relaxed);
}

/// Whether the light colours apply here.
pub fn light() -> bool {
    LIGHT.load(Ordering::Relaxed) && !FORCED_DARK.with(Cell::get)
}

fn pick(dark: Color, light: Color) -> Color {
    if self::light() { light } else { dark }
}

/// iOS `systemGroupedBackground` in light mode.
pub fn background() -> Color {
    // Dev aid: WOOF_BACKGROUND=r,g,b (0 to 255) paints the page that colour,
    // to see the glass over colour.
    static TEST: std::sync::OnceLock<Option<Color>> = std::sync::OnceLock::new();
    let test = TEST.get_or_init(|| {
        let value = std::env::var("WOOF_BACKGROUND").ok()?;
        let parts: Vec<u8> = value
            .split(',')
            .map(|n| n.parse().ok())
            .collect::<Option<_>>()?;
        let [r, g, b] = parts[..] else { return None };
        Some(rgb(r, g, b))
    });
    if let Some(page) = page_colors() {
        return page.ground;
    }
    test.unwrap_or_else(|| pick(Color::BLACK, rgb(0xF2, 0xF2, 0xF7)))
}
pub fn text() -> Color {
    page_colors().map_or_else(|| pick(Color::WHITE, Color::BLACK), |page| page.ink)
}
/// iOS `secondaryLabel` in light mode, dark enough to read on `background`.
pub fn secondary() -> Color {
    if let Some(page) = page_colors() {
        return page.soft_ink;
    }
    pick(
        Color::from_rgba(1.0, 1.0, 1.0, 0.70),
        Color::from_rgba(0.24, 0.24, 0.26, 0.78),
    )
}
pub fn hover() -> Color {
    pick(
        Color::from_rgba(1.0, 1.0, 1.0, 0.08),
        Color::from_rgba(0.0, 0.0, 0.0, 0.05),
    )
}
pub fn pressed() -> Color {
    pick(
        Color::from_rgba(1.0, 1.0, 1.0, 0.12),
        Color::from_rgba(0.0, 0.0, 0.0, 0.09),
    )
}
/// The capsule under the selected tab (iOS 26's tab bar platter): darker
/// than the glass around it.
pub fn platter() -> Color {
    pick(
        Color::from_rgba(0.0, 0.0, 0.0, 0.35),
        Color::from_rgba(0.0, 0.0, 0.0, 0.08),
    )
}
/// A text field's fill: solid, so what's behind glass doesn't show through
/// the text.
pub fn field() -> Color {
    pick(rgb(0x1E, 0x1E, 0x22), rgb(0xFF, 0xFF, 0xFF))
}
/// A text box in a `menu` panel.
pub fn editor() -> Color {
    pick(rgb(0x2A, 0x2A, 0x2D), rgb(0xF2, 0xF2, 0xF7))
}
/// iOS `systemGray4`: the empty place of a sticker.
pub fn missing() -> Color {
    pick(rgb(0x3A, 0x3A, 0x3C), rgb(0xD1, 0xD1, 0xD6))
}
/// iOS `systemGray5`: the badge behind the Offline title.
pub fn badge() -> Color {
    pick(rgb(0x2C, 0x2C, 0x2E), rgb(0xE5, 0xE5, 0xEA))
}
/// A popup menu's solid fill (iOS `secondarySystemBackground`, dark).
pub fn menu() -> Color {
    pick(rgb(0x1C, 0x1C, 0x1E), rgb(0xFF, 0xFF, 0xFF))
}

/// A surface that stays dark in light mode (Swift forces `.dark` on the
/// full player): built and drawn with the dark colours.
pub fn dark<'a, Message: 'a>(build: impl FnOnce() -> Element<'a, Message>) -> Element<'a, Message> {
    scoped(Scope::Dark, build)
}

/// Runs `view` with the dark colours: those it picks while building.
fn dark_view<T>(view: impl FnOnce() -> T) -> T {
    let before = FORCED_DARK.with(|forced| forced.replace(true));
    let built = view();
    FORCED_DARK.with(|forced| forced.set(before));
    built
}

/// A page in `style`: built and drawn with its colours.
pub fn page<'a, Message: 'a>(
    style: PageStyle,
    build: impl FnOnce() -> Element<'a, Message>,
) -> Element<'a, Message> {
    scoped(Scope::Page(style), build)
}

/// Which colours a surface is built and drawn with.
#[derive(Debug, Clone, Copy)]
enum Scope {
    AsAround,
    Dark,
    Page(PageStyle),
}

impl Scope {
    fn run<T>(self, view: impl FnOnce() -> T) -> T {
        match self {
            Self::AsAround => view(),
            Self::Dark => dark_view(view),
            Self::Page(style) => {
                let before = PAGE.with(|page| page.replace(style));
                let built = view();
                PAGE.with(|page| page.set(before));
                built
            }
        }
    }
}

/// Orange: a download run that finished with failures.
pub const WARNING: Color = rgb(0xFF, 0x95, 0x00);
pub const CLOSE: Color = rgb(0xE5, 0x48, 0x4D);
pub const CLOSE_PRESSED: Color = rgb(0xC4, 0x36, 0x3B);
/// Swift `AccentPreset.all`, with WoofMusic teal as the default in place of
/// Swift's Default Blue (which stays as Blue). The names are `ACCENT_NAMES`.
pub const ACCENTS: [(&str, Color); 60] = [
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
    ("Sky", Color::from_rgb(0.08, 0.62, 0.94)),
    ("Turquoise", Color::from_rgb(0.03, 0.57, 0.70)),
    ("Cobalt", Color::from_rgb(0.12, 0.34, 0.88)),
    ("Navy", Color::from_rgb(0.14, 0.25, 0.62)),
    ("Lavender", Color::from_rgb(0.55, 0.47, 0.94)),
    ("Violet", Color::from_rgb(0.48, 0.22, 0.92)),
    ("Magenta", Color::from_rgb(0.78, 0.18, 0.85)),
    ("Sakura", Color::from_rgb(0.93, 0.29, 0.60)),
    ("Rose", Color::from_rgb(0.98, 0.18, 0.28)),
    ("Crimson", Color::from_rgb(0.73, 0.11, 0.11)),
    ("Coral", Color::from_rgb(0.96, 0.36, 0.30)),
    ("Peach", Color::from_rgb(0.98, 0.56, 0.22)),
    ("Gold", Color::from_rgb(0.85, 0.61, 0.04)),
    ("Emerald", Color::from_rgb(0.03, 0.63, 0.43)),
    ("Mint", Color::from_rgb(0.11, 0.73, 0.66)),
    ("Slate", Color::from_rgb(0.38, 0.45, 0.55)),
    ("Seafoam", rgb(0x8F, 0xDC, 0xCB)),
    ("Lagoon", rgb(0x0E, 0x7C, 0x7B)),
    ("Aqua", rgb(0x5F, 0xD3, 0xF0)),
    ("Ice", rgb(0xA5, 0xE4, 0xF5)),
    ("Ocean", rgb(0x0B, 0x6E, 0x8F)),
    ("Denim", rgb(0x4A, 0x6F, 0xA5)),
    ("Periwinkle", rgb(0xA3, 0xA8, 0xF5)),
    ("Iris", rgb(0x6E, 0x4F, 0xD6)),
    ("Midnight", rgb(0x2E, 0x2A, 0x7A)),
    ("Orchid", rgb(0xD5, 0x8B, 0xE8)),
    ("Plum", rgb(0x6B, 0x2A, 0x7A)),
    ("Bubblegum", rgb(0xFF, 0x8A, 0xC4)),
    ("Blush", rgb(0xF7, 0xB2, 0xC9)),
    ("Cherry", rgb(0xD1, 0x18, 0x3F)),
    ("Ruby", rgb(0x9B, 0x1B, 0x30)),
    ("Tangerine", rgb(0xFF, 0x6A, 0x00)),
    ("Apricot", rgb(0xFF, 0xB2, 0x7A)),
    ("Rust", rgb(0xB5, 0x50, 0x1E)),
    ("Lemon", rgb(0xF5, 0xD9, 0x0A)),
    ("Honey", rgb(0xE8, 0xA3, 0x3D)),
    ("Mustard", rgb(0xB8, 0x90, 0x0F)),
    ("Forest", rgb(0x1E, 0x6B, 0x3A)),
    ("Sage", rgb(0x8F, 0xB3, 0x9A)),
    ("Caramel", rgb(0xC6, 0x8A, 0x4A)),
    ("Mocha", rgb(0x6F, 0x4E, 0x37)),
    ("Sand", rgb(0xC9, 0xAE, 0x87)),
    ("Chestnut", rgb(0x8B, 0x3E, 0x2F)),
    ("Graphite", rgb(0x4A, 0x4A, 0x50)),
    ("Silver", rgb(0xA8, 0xAE, 0xB8)),
    ("Steel", rgb(0x5B, 0x7A, 0x99)),
    ("Charcoal", rgb(0x2F, 0x33, 0x38)),
];

/// The accents by family, for the picker: the first of each is the one it
/// shows before the family opens.
pub const ACCENT_FAMILIES: [[&str; 5]; 12] = [
    ["Default", "Mint", "Teal", "Seafoam", "Lagoon"],
    ["Cyan", "Turquoise", "Aqua", "Ice", "Ocean"],
    ["Blue", "Sky", "Cobalt", "Navy", "Denim"],
    ["Indigo", "Lavender", "Periwinkle", "Iris", "Midnight"],
    ["Purple", "Violet", "Magenta", "Orchid", "Plum"],
    ["Pink", "Sakura", "Rose", "Bubblegum", "Blush"],
    ["Red", "Crimson", "Coral", "Cherry", "Ruby"],
    ["Orange", "Peach", "Tangerine", "Apricot", "Rust"],
    ["Amber", "Gold", "Lemon", "Honey", "Mustard"],
    ["Green", "Lime", "Emerald", "Forest", "Sage"],
    ["Brown", "Caramel", "Mocha", "Sand", "Chestnut"],
    ["Slate", "Graphite", "Silver", "Steel", "Charcoal"],
];

/// The colour of the accent named `name`; an unknown name is the default.
pub fn accent_named(name: &str) -> Color {
    ACCENTS
        .iter()
        .find(|(n, _)| *n == name)
        .map_or(ACCENTS[0].1, |(_, color)| *color)
}

/// Index into `ACCENTS` of the chosen accent.
static ACCENT_INDEX: AtomicUsize = AtomicUsize::new(0);

/// Match Artwork's accent as 0xRRGGBB, or `NO_ARTWORK`.
static ARTWORK_ACCENT: AtomicU32 = AtomicU32::new(NO_ARTWORK);
const NO_ARTWORK: u32 = u32::MAX;

/// The accent: the playing song, focus rings, the Play button. It's the one
/// picked in Settings, or the cover's with Match Artwork.
pub fn accent() -> Color {
    if let Some(page) = page_colors() {
        return page.accent;
    }
    let artwork = ARTWORK_ACCENT.load(Ordering::Relaxed);
    if artwork != NO_ARTWORK {
        let [_, r, g, b] = artwork.to_be_bytes();
        return Color::from_rgb8(r, g, b);
    }
    ACCENTS[ACCENT_INDEX.load(Ordering::Relaxed)].1
}

/// Text and icons on the accent: black, or white on the dark ones.
pub fn on_accent() -> Color {
    page_colors().map_or_else(|| on(accent()), |page| page.on_accent)
}

/// Black or white, whichever reads better on `color`.
pub fn on(color: Color) -> Color {
    let contrast = |a: Color| {
        let (a, b) = (
            a.relative_luminance() + 0.05,
            color.relative_luminance() + 0.05,
        );
        a.max(b) / a.min(b)
    };
    if contrast(Color::BLACK) >= contrast(Color::WHITE) {
        Color::BLACK
    } else {
        Color::WHITE
    }
}

/// `color` for text and icons, dark enough to read on the light pages.
pub fn readable(color: Color) -> Color {
    pick(color, crate::tiles::readable_on(color, background()))
}

/// The accent for text and icons.
pub fn accent_text() -> Color {
    page_colors().map_or_else(|| readable(accent()), |page| page.accent_text)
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

/// Takes the accent from a cover's `color`; `None` goes back to the picked one.
pub fn set_artwork_accent(color: Option<[f64; 3]>) {
    let packed = color.map_or(NO_ARTWORK, |color| {
        let [r, g, b, _] = accent_tone(color).into_rgba8();
        u32::from_be_bytes([0, r, g, b])
    });
    ARTWORK_ACCENT.store(packed, Ordering::Relaxed);
}

/// Swift `Color.accentTone`: a cover's colour made strong enough for buttons
/// in light and dark mode. Greys stay grey.
fn accent_tone(rgb: [f64; 3]) -> Color {
    let max = rgb.into_iter().fold(0.0, f64::max);
    let min = rgb.into_iter().fold(1.0, f64::min);
    let brightness = max.clamp(0.6, 0.88);
    if max == min {
        return Color::from_rgb(brightness as f32, brightness as f32, brightness as f32);
    }
    let saturation = (max - min) / max;
    let strong = if saturation < 0.12 {
        saturation
    } else {
        saturation.max(0.45)
    };
    // Each channel keeps its place between the lowest and the highest: the hue.
    let [r, g, b] = rgb.map(|v| {
        let place = (v - min) / (max - min);
        (brightness * (1.0 - strong * (1.0 - place))) as f32
    });
    Color::from_rgb(r, g, b)
}
/// Cover placeholder while the image downloads.
pub fn placeholder() -> Color {
    pick(
        Color::from_rgba(1.0, 1.0, 1.0, 0.06),
        Color::from_rgba(0.0, 0.0, 0.0, 0.05),
    )
}
/// The tint over the glass: a neutral grey like iOS materials, dark enough
/// for white text, or a milky white for black text in light mode.
pub fn glass_tint() -> Color {
    pick(
        Color::from_rgba(0.17, 0.17, 0.17, 0.50),
        Color::from_rgba(0.97, 0.97, 0.97, 0.62),
    )
}

pub const INSET: f32 = 12.0;
/// A radius that rounds a button's ends fully: iced caps a quad's radius at
/// half its shorter side, so any button becomes a pill or a circle.
pub const PILL: f32 = 1000.0;
/// Space beside a page's content.
pub const GUTTER: f32 = 28.0;
/// Space at a page's end, so its last row scrolls clear of the dock.
pub const DOCK_ROOM: f32 = 132.0;

const INTER: &[u8] = include_bytes!("../../assets/InterVariable.ttf");

/// Inter at each weight.
pub fn inter() -> impl Iterator<Item = Cow<'static, [u8]>> {
    let heavier = [500, 600, 700, 800, 900].map(|weight| Cow::Owned(at_weight(INTER, weight)));
    std::iter::once(Cow::Borrowed(INTER)).chain(heavier)
}

/// A variable font that says it has this weight. cosmic-text only takes a font
/// whose own weight is the one it's asked for, or else another family, and
/// draws any weight of a variable one. So each weight needs a copy.
pub fn at_weight(font: &[u8], weight: u16) -> Vec<u8> {
    let mut copy = font.to_vec();
    // The table directory has 16 bytes a table: its name, its checksum,
    // where it is and its length. `usWeightClass` is at 4 in OS/2.
    let table = font[12..]
        .as_chunks::<16>()
        .0
        .iter()
        .find(|it| it.starts_with(b"OS/2"));
    let place = table.expect("every font has OS/2")[8..12].try_into();
    let place = u32::from_be_bytes(place.expect("it's 4 bytes")) as usize;
    copy[place + 4..place + 6].copy_from_slice(&weight.to_be_bytes());
    copy
}

pub const FONT: Font = Font {
    family: Family::Name("Inter Variable"),
    ..Font::DEFAULT
};
pub const fn weight(weight: Weight) -> Font {
    Font { weight, ..FONT }
}

/// Bricolage Grotesque at its heaviest, the Woof website's heading font.
pub const BRICOLAGE: Font = Font {
    family: Family::Name("Bricolage Grotesque 96pt ExtraBold"),
    weight: Weight::ExtraBold,
    ..Font::DEFAULT
};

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

/// No scrollbar: wheel and touchpad still scroll. Only the page shows one.
pub fn no_scrollbar() -> scrollable::Direction {
    scrollable::Direction::Vertical(scrollable::Scrollbar::hidden())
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
            background: Background::Color(Color { a: alpha, ..text() }),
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

/// `build` in `scope`. The styles of iced widgets are read while they draw,
/// so it's set around that too.
fn scoped<'a, Message: 'a>(
    scope: Scope,
    build: impl FnOnce() -> Element<'a, Message>,
) -> Element<'a, Message> {
    Element::new(Scoped {
        content: scope.run(build),
        scope,
    })
}

/// `dark` when `on`, else as built. The wrapper stays either way, so
/// flipping `on` keeps what's inside (a field's focus, a press).
pub fn dark_if<'a, Message: 'a>(
    on: bool,
    build: impl FnOnce() -> Element<'a, Message>,
) -> Element<'a, Message> {
    scoped(if on { Scope::Dark } else { Scope::AsAround }, build)
}

struct Scoped<'a, Message> {
    content: Element<'a, Message>,
    scope: Scope,
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Scoped<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.scope.run(|| {
            let style = match self.scope {
                Scope::AsAround => *style,
                Scope::Dark | Scope::Page(_) => renderer::Style { text_color: text() },
            };
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                &style,
                layout,
                cursor,
                viewport,
            );
        });
    }

    // ponytail: the player's popups (overlays) draw outside this scope and
    // follow the theme; wrap the overlay too if one ever looks wrong there.
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_accent_is_in_one_family() {
        let mut named: Vec<&str> = ACCENT_FAMILIES.concat();
        named.sort_unstable();
        let mut all = ACCENTS.map(|(name, _)| name);
        all.sort_unstable();
        assert_eq!(named, all);
    }

    #[test]
    fn a_covers_accent_is_strong_and_keeps_its_hue() {
        let close = |rgb, want: [f32; 3]| {
            let c = accent_tone(rgb);
            let near = |a: f32, b: f32| (a - b).abs() < 0.005;
            assert!(
                near(c.r, want[0]) && near(c.g, want[1]) && near(c.b, want[2]),
                "{c:?}"
            );
        };
        // A dark, dull red gets brighter and more saturated.
        close([0.2, 0.15, 0.15], [0.6, 0.33, 0.33]);
        // A strong orange stays; white and black become greys.
        close([0.8, 0.4, 0.0], [0.8, 0.4, 0.0]);
        close([1.0, 1.0, 1.0], [0.88, 0.88, 0.88]);
        close([0.0, 0.0, 0.0], [0.6, 0.6, 0.6]);
    }

    #[test]
    fn sync_knows_every_accent() {
        let names = ACCENTS.map(|(name, _)| name);
        assert_eq!(names, trop::settings::settings_store::ACCENT_NAMES);
    }

    #[test]
    fn inter_has_every_weight() {
        let mut fonts = iced::advanced::graphics::text::font_system()
            .write()
            .unwrap();
        inter().for_each(|font| fonts.load_font(font));
        for weight in [400, 500, 600, 700, 800, 900] {
            let found = fonts
                .raw()
                .db()
                .faces()
                .any(|face| face.weight.0 == weight && face.families[0].0 == "Inter Variable");
            assert!(found, "{weight}");
        }
    }

    #[test]
    fn the_accents_are_readable() {
        let contrast = |a: Color, b: Color| {
            let (a, b) = (a.relative_luminance() + 0.05, b.relative_luminance() + 0.05);
            a.max(b) / a.min(b)
        };
        let page = rgb(0xF2, 0xF2, 0xF7);
        for (name, accent) in ACCENTS {
            assert!(contrast(on(accent), accent) >= 4.5, "text on {name}");
            let text = crate::tiles::readable_on(accent, page);
            assert!(contrast(text, page) >= 4.5, "{name} on the page");
        }
    }

    #[test]
    fn system_follows_the_desktop_and_the_others_do_not() {
        assert!(resolve((ThemeMode::System, true)));
        assert!(!resolve((ThemeMode::System, false)));
        assert!(resolve((ThemeMode::Light, false)));
        assert!(!resolve((ThemeMode::Dark, true)));
    }

    #[test]
    fn dark_surfaces_stay_dark_in_light_mode() {
        // Thread-local scope only: the global flag stays as the other tests expect.
        FORCED_DARK.with(|forced| forced.set(false));
        assert!(!dark_view(light));
    }

    #[test]
    fn the_page_scrollbar_stays_then_fades() {
        assert_eq!(shown(Duration::ZERO), 1.0);
        assert_eq!(shown(SCROLLBAR_STAYS), 1.0);
        assert!((shown(SCROLLBAR_STAYS + SCROLLBAR_FADES / 2) - 0.5).abs() < 0.01);
        assert_eq!(shown(SCROLLBAR_STAYS + SCROLLBAR_FADES), 0.0);
    }
}
