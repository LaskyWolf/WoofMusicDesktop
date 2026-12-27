//! `Trop/Core/Detail/PageLook.swift`: the colours of an album, playlist or
//! artist page, made from its cover. Both apps use the same numbers, so a
//! page looks the same on each.

use crate::utilities::ui_image_color_extraction::{Rgb, opaque_pixels, saturation, vibrancy};

const WHITE: Rgb = [1.0; 3];
const BLACK: Rgb = [0.0; 3];

fn mixed(color: Rgb, with: Rgb, by: f64) -> Rgb {
    std::array::from_fn(|i| color[i] + (with[i] - color[i]) * by)
}

fn distance(a: Rgb, b: Rgb) -> f64 {
    a.iter().zip(b).map(|(a, b)| (a - b).abs()).sum()
}

/// WCAG relative luminance: 0 for black, 1 for white.
pub fn relative_luminance(color: Rgb) -> f64 {
    let [r, g, b] = color.map(|value| {
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// WCAG contrast: 1 for the same colour, 21 for black on white.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (a, b) = (relative_luminance(a), relative_luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The first mix towards `end`, in steps of 2%, that passes `test`; `end`
/// when none does.
fn moved(color: Rgb, end: Rgb, test: impl Fn(Rgb) -> bool) -> Rgb {
    (0..50)
        .map(|step| mixed(color, end, f64::from(step) / 50.0))
        .find(|color| test(*color))
        .unwrap_or(end)
}

/// The first of the greatest: Swift's `max`. Rust's returns the last.
fn first_max<T: Copy>(items: impl Iterator<Item = T>, value: impl Fn(T) -> f64) -> Option<T> {
    items.reduce(|best, item| {
        if value(item) > value(best) {
            item
        } else {
            best
        }
    })
}

/// What a cover's page is painted from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CoverTones {
    /// The colour that covers most of the picture.
    pub main: Rgb,
    /// The colour that stands out most from `main`, or on the whole cover
    /// when it has only one.
    pub accent: Rgb,
    /// The relative luminance of the brightest pixel.
    pub brightest: f64,
}

impl CoverTones {
    /// `rgba` is the cover scaled to 8×8. `None` when every pixel is
    /// see-through.
    pub fn new(rgba: &[u8]) -> Option<Self> {
        let pixels = opaque_pixels(rgba);
        let most_vibrant = first_max(pixels.iter().copied(), vibrancy)?;
        // The pixel with the most lookalikes, averaged with them.
        let alike = |pixel: Rgb| {
            pixels
                .iter()
                .copied()
                .filter(move |other| distance(*other, pixel) < 0.35)
        };
        let middle = first_max(pixels.iter().copied(), |pixel| alike(pixel).count() as f64)?;
        let count = alike(middle).count() as f64;
        let main: Rgb =
            std::array::from_fn(|i| alike(middle).map(|pixel| pixel[i]).sum::<f64>() / count);
        let others = pixels
            .iter()
            .copied()
            .filter(|pixel| distance(*pixel, main) > 0.4 && saturation(*pixel) > 0.25);
        Some(Self {
            main,
            accent: first_max(others, vibrancy).unwrap_or(most_vibrant),
            brightest: pixels
                .iter()
                .copied()
                .map(relative_luminance)
                .fold(0.0, f64::max),
        })
    }

    /// Whether a page without a genre gets a lively title font.
    pub fn is_vivid(&self) -> bool {
        saturation(self.accent) > 0.5
    }
}

/// Text stays readable on every cover: at least 5.5:1 on `ground`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageLook {
    pub ground: Rgb,
    pub ink: Rgb,
    pub soft_ink: Rgb,
    pub accent: Rgb,
    pub on_accent: Rgb,
    /// `accent` for small text: the desktop has more of it than the iPhone.
    pub accent_text: Rgb,
    /// How the blurred cover behind the header is toned down, so the text on
    /// it stays readable: its brightness, and its opacity.
    pub backdrop_brightness: f64,
    pub backdrop_opacity: f64,
}

impl PageLook {
    pub fn new(tones: &CoverTones, dark: bool) -> Self {
        let far = if dark { WHITE } else { BLACK };
        let mut base = tones.main;
        // A black cover would give a plain black page, so its other colour
        // shows through.
        if relative_luminance(base) < 0.02 {
            base = mixed(base, tones.accent, 0.2);
        }
        let ground = if dark {
            moved(base, BLACK, |color| relative_luminance(color) <= 0.05)
        } else {
            moved(base, WHITE, |color| relative_luminance(color) >= 0.75)
        };
        let reads = |least: f64| move |color: Rgb| contrast(color, ground) >= least;
        let ink = moved(mixed(tones.accent, far, 0.6), far, reads(8.0));
        let accent = moved(tones.accent, far, reads(3.0));
        Self {
            ground,
            ink,
            // From the ground up, so it's the softest one that is still readable.
            soft_ink: moved(ground, ink, reads(5.5)),
            accent,
            on_accent: if contrast(ground, accent) >= 4.5 {
                ground
            } else if contrast(WHITE, accent) >= contrast(BLACK, accent) {
                WHITE
            } else {
                BLACK
            },
            accent_text: moved(accent, far, reads(4.5)),
            // Luminance follows about the 2.2 power of brightness.
            backdrop_brightness: if dark {
                (0.07 / tones.brightest.max(0.001)).powf(1.0 / 2.2).min(1.0)
            } else {
                1.0
            },
            backdrop_opacity: if dark { 0.7 } else { 0.15 },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tones(colors: &[[u8; 3]]) -> CoverTones {
        let rgba: Vec<u8> = colors
            .iter()
            .flat_map(|[r, g, b]| [*r, *g, *b, 255])
            .collect();
        CoverTones::new(&rgba).unwrap()
    }

    /// Every pair of these colours as a cover: mostly the first, with some of
    /// the second.
    #[test]
    fn text_is_readable_on_every_cover() {
        let levels = [0, 128, 255];
        let colors: Vec<[u8; 3]> = levels
            .iter()
            .flat_map(|r| levels.iter().map(move |g| (*r, *g)))
            .flat_map(|(r, g)| levels.iter().map(move |b| [r, g, *b]))
            .collect();
        for main in &colors {
            for other in &colors {
                let cover = tones(&[*main, *main, *main, *other]);
                for dark in [true, false] {
                    let look = PageLook::new(&cover, dark);
                    let least = |color, on, least: f64, what| {
                        let found = contrast(color, on);
                        assert!(
                            found >= least,
                            "{what} {found}: {main:?} {other:?} dark: {dark}"
                        );
                    };
                    least(look.ink, look.ground, 8.0, "ink");
                    least(look.soft_ink, look.ground, 5.5, "soft ink");
                    least(look.accent, look.ground, 3.0, "accent");
                    least(look.accent_text, look.ground, 4.5, "accent text");
                    least(look.on_accent, look.accent, 4.5, "on the accent");
                    // The header's text over the cover's harshest pixel. The
                    // blur only makes it milder.
                    for pixel in [main, other] {
                        let raw = pixel.map(|part| f64::from(part) / 255.0);
                        let toned = mixed(BLACK, raw, look.backdrop_brightness);
                        let shown = mixed(look.ground, toned, look.backdrop_opacity);
                        least(look.ink, shown, 4.5, "ink on the cover");
                        least(look.soft_ink, shown, 3.0, "soft ink on the cover");
                    }
                }
            }
        }
    }

    #[test]
    fn the_page_takes_the_colour_that_fills_the_cover() {
        let cover = tones(&[[20, 40, 120], [20, 40, 120], [22, 42, 118], [255, 0, 0]]);
        assert_eq!(cover.accent, [1.0, 0.0, 0.0]);
        assert!(cover.main[2] > cover.main[0]);
    }

    #[test]
    fn buttons_take_the_other_colour() {
        // The violet is the more saturated of the two, but it already fills
        // the page.
        let violet = [90, 50, 120];
        let cover = tones(&[violet, violet, violet, [242, 150, 120]]);
        assert!(cover.accent[0] > 0.9);
    }

    #[test]
    fn a_see_through_cover_has_no_look() {
        assert_eq!(CoverTones::new(&[255, 0, 0, 0]), None);
    }
}
