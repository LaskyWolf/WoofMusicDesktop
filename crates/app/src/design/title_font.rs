//! The fonts of `TitleFont`: their files, and how large each is drawn.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};

use iced::Font;
use iced::advanced::graphics::text::cosmic_text::fontdb;
use iced::advanced::graphics::text::font_system;
use iced::font::{Family, Weight};
use trop::detail::title_font::{TitleFont, TitleStyle};

use crate::theme;
use crate::woof_look::width_of;

/// A font's file for each weight, or one for `ANY` weight.
type Files = &'static [(u16, &'static [u8])];
const ANY: u16 = 0;

/// The font's family and its files.
fn files(font: TitleFont) -> (&'static str, Files) {
    match font {
        TitleFont::AbrilFatface => (
            "Abril Fatface",
            &[(
                400,
                include_bytes!("../../assets/fonts/AbrilFatface-Regular.ttf"),
            )],
        ),
        TitleFont::AlfaSlabOne => (
            "Alfa Slab One",
            &[(
                400,
                include_bytes!("../../assets/fonts/AlfaSlabOne-Regular.ttf"),
            )],
        ),
        TitleFont::AlumniSans => (
            "Alumni Sans",
            &[(
                0,
                include_bytes!("../../assets/fonts/AlumniSans-Variable.ttf"),
            )],
        ),
        TitleFont::AmaticSC => (
            "Amatic SC",
            &[
                (
                    400,
                    include_bytes!("../../assets/fonts/AmaticSC-Regular.ttf"),
                ),
                (700, include_bytes!("../../assets/fonts/AmaticSC-Bold.ttf")),
            ],
        ),
        TitleFont::Anton => (
            "Anton",
            &[(400, include_bytes!("../../assets/fonts/Anton-Regular.ttf"))],
        ),
        TitleFont::ArchivoBlack => (
            "Archivo Black",
            &[(
                400,
                include_bytes!("../../assets/fonts/ArchivoBlack-Regular.ttf"),
            )],
        ),
        TitleFont::Arima => (
            "Arima",
            &[(0, include_bytes!("../../assets/fonts/Arima-Variable.ttf"))],
        ),
        TitleFont::Audiowide => (
            "Audiowide",
            &[(
                400,
                include_bytes!("../../assets/fonts/Audiowide-Regular.ttf"),
            )],
        ),
        TitleFont::Bangers => (
            "Bangers",
            &[(
                400,
                include_bytes!("../../assets/fonts/Bangers-Regular.ttf"),
            )],
        ),
        TitleFont::BigShouldersDisplay => (
            "Big Shoulders Display",
            &[(
                0,
                include_bytes!("../../assets/fonts/BigShouldersDisplay-Variable.ttf"),
            )],
        ),
        TitleFont::BigShouldersStencil => (
            "Big Shoulders Stencil Display",
            &[(
                0,
                include_bytes!("../../assets/fonts/BigShouldersStencilDisplay-Variable.ttf"),
            )],
        ),
        TitleFont::BioRhyme => (
            "BioRhyme",
            &[(
                0,
                include_bytes!("../../assets/fonts/BioRhyme-Variable.ttf"),
            )],
        ),
        TitleFont::BodoniModa => (
            "Bodoni Moda",
            &[(
                0,
                include_bytes!("../../assets/fonts/BodoniModa-Variable.ttf"),
            )],
        ),
        TitleFont::BowlbyOne => (
            "Bowlby One",
            &[(
                400,
                include_bytes!("../../assets/fonts/BowlbyOne-Regular.ttf"),
            )],
        ),
        TitleFont::Bricolage => (
            "Bricolage Grotesque 96pt ExtraBold",
            &[(800, include_bytes!("../../assets/Bricolage.ttf"))],
        ),
        TitleFont::Bungee => (
            "Bungee",
            &[(400, include_bytes!("../../assets/fonts/Bungee-Regular.ttf"))],
        ),
        TitleFont::CabinSketch => (
            "Cabin Sketch",
            &[
                (
                    400,
                    include_bytes!("../../assets/fonts/CabinSketch-Regular.ttf"),
                ),
                (
                    700,
                    include_bytes!("../../assets/fonts/CabinSketch-Bold.ttf"),
                ),
            ],
        ),
        TitleFont::Caveat => (
            "Caveat",
            &[(0, include_bytes!("../../assets/fonts/Caveat-Variable.ttf"))],
        ),
        TitleFont::CaveatBrush => (
            "Caveat Brush",
            &[(
                400,
                include_bytes!("../../assets/fonts/CaveatBrush-Regular.ttf"),
            )],
        ),
        TitleFont::ChakraPetch => (
            "Chakra Petch",
            &[
                (
                    300,
                    include_bytes!("../../assets/fonts/ChakraPetch-Light.ttf"),
                ),
                (
                    400,
                    include_bytes!("../../assets/fonts/ChakraPetch-Regular.ttf"),
                ),
                (
                    700,
                    include_bytes!("../../assets/fonts/ChakraPetch-Bold.ttf"),
                ),
            ],
        ),
        TitleFont::Chewy => (
            "Chewy",
            &[(400, include_bytes!("../../assets/fonts/Chewy-Regular.ttf"))],
        ),
        TitleFont::Cinzel => (
            "Cinzel",
            &[(0, include_bytes!("../../assets/fonts/Cinzel-Variable.ttf"))],
        ),
        TitleFont::CinzelDecorative => (
            "Cinzel Decorative",
            &[
                (
                    400,
                    include_bytes!("../../assets/fonts/CinzelDecorative-Regular.ttf"),
                ),
                (
                    700,
                    include_bytes!("../../assets/fonts/CinzelDecorative-Bold.ttf"),
                ),
                (
                    900,
                    include_bytes!("../../assets/fonts/CinzelDecorative-Black.ttf"),
                ),
            ],
        ),
        TitleFont::Comfortaa => (
            "Comfortaa",
            &[(
                0,
                include_bytes!("../../assets/fonts/Comfortaa-Variable.ttf"),
            )],
        ),
        TitleFont::Creepster => (
            "Creepster",
            &[(
                400,
                include_bytes!("../../assets/fonts/Creepster-Regular.ttf"),
            )],
        ),
        TitleFont::DancingScript => (
            "Dancing Script",
            &[(
                0,
                include_bytes!("../../assets/fonts/DancingScript-Variable.ttf"),
            )],
        ),
        TitleFont::Eczar => (
            "Eczar",
            &[(0, include_bytes!("../../assets/fonts/Eczar-Variable.ttf"))],
        ),
        TitleFont::Epilogue => (
            "Epilogue",
            &[(
                0,
                include_bytes!("../../assets/fonts/Epilogue-Variable.ttf"),
            )],
        ),
        TitleFont::Exo2 => (
            "Exo 2",
            &[(0, include_bytes!("../../assets/fonts/Exo2-Variable.ttf"))],
        ),
        TitleFont::FasterOne => (
            "Faster One",
            &[(
                400,
                include_bytes!("../../assets/fonts/FasterOne-Regular.ttf"),
            )],
        ),
        TitleFont::Fraunces => (
            "Fraunces",
            &[(
                0,
                include_bytes!("../../assets/fonts/Fraunces-Variable.ttf"),
            )],
        ),
        TitleFont::Fredoka => (
            "Fredoka",
            &[(0, include_bytes!("../../assets/fonts/Fredoka-Variable.ttf"))],
        ),
        TitleFont::Genos => (
            "Genos",
            &[(0, include_bytes!("../../assets/fonts/Genos-Variable.ttf"))],
        ),
        TitleFont::Gluten => (
            "Gluten",
            &[(0, include_bytes!("../../assets/fonts/Gluten-Variable.ttf"))],
        ),
        TitleFont::Grandstander => (
            "Grandstander",
            &[(
                0,
                include_bytes!("../../assets/fonts/Grandstander-Variable.ttf"),
            )],
        ),
        TitleFont::GreatVibes => (
            "Great Vibes",
            &[(400, include_bytes!("../../assets/GreatVibes.ttf"))],
        ),
        TitleFont::GrenzeGotisch => (
            "Grenze Gotisch",
            &[(
                0,
                include_bytes!("../../assets/fonts/GrenzeGotisch-Variable.ttf"),
            )],
        ),
        TitleFont::Handjet => (
            "Handjet",
            &[(0, include_bytes!("../../assets/fonts/Handjet-Variable.ttf"))],
        ),
        TitleFont::Imbue => (
            "Imbue",
            &[(0, include_bytes!("../../assets/fonts/Imbue-Variable.ttf"))],
        ),
        TitleFont::JosefinSans => (
            "Josefin Sans",
            &[(
                0,
                include_bytes!("../../assets/fonts/JosefinSans-Variable.ttf"),
            )],
        ),
        TitleFont::JosefinSlab => (
            "Josefin Slab",
            &[(
                0,
                include_bytes!("../../assets/fonts/JosefinSlab-Variable.ttf"),
            )],
        ),
        TitleFont::Jost => (
            "Jost",
            &[(0, include_bytes!("../../assets/fonts/Jost-Variable.ttf"))],
        ),
        TitleFont::KaushanScript => (
            "Kaushan Script",
            &[(
                400,
                include_bytes!("../../assets/fonts/KaushanScript-Regular.ttf"),
            )],
        ),
        TitleFont::KodeMono => (
            "Kode Mono",
            &[(
                0,
                include_bytes!("../../assets/fonts/KodeMono-Variable.ttf"),
            )],
        ),
        TitleFont::Kreon => (
            "Kreon",
            &[(0, include_bytes!("../../assets/fonts/Kreon-Variable.ttf"))],
        ),
        TitleFont::LeagueSpartan => (
            "League Spartan",
            &[(
                0,
                include_bytes!("../../assets/fonts/LeagueSpartan-Variable.ttf"),
            )],
        ),
        TitleFont::Lemonada => (
            "Lemonada",
            &[(
                0,
                include_bytes!("../../assets/fonts/Lemonada-Variable.ttf"),
            )],
        ),
        TitleFont::Limelight => (
            "Limelight",
            &[(
                400,
                include_bytes!("../../assets/fonts/Limelight-Regular.ttf"),
            )],
        ),
        TitleFont::Lobster => (
            "Lobster",
            &[(
                400,
                include_bytes!("../../assets/fonts/Lobster-Regular.ttf"),
            )],
        ),
        TitleFont::LondrinaSolid => (
            "Londrina Solid",
            &[
                (
                    300,
                    include_bytes!("../../assets/fonts/LondrinaSolid-Light.ttf"),
                ),
                (
                    400,
                    include_bytes!("../../assets/fonts/LondrinaSolid-Regular.ttf"),
                ),
                (
                    900,
                    include_bytes!("../../assets/fonts/LondrinaSolid-Black.ttf"),
                ),
            ],
        ),
        TitleFont::Merienda => (
            "Merienda",
            &[(
                0,
                include_bytes!("../../assets/fonts/Merienda-Variable.ttf"),
            )],
        ),
        TitleFont::MetalMania => (
            "Metal Mania",
            &[(
                400,
                include_bytes!("../../assets/fonts/MetalMania-Regular.ttf"),
            )],
        ),
        TitleFont::Monoton => (
            "Monoton",
            &[(
                400,
                include_bytes!("../../assets/fonts/Monoton-Regular.ttf"),
            )],
        ),
        TitleFont::MontserratAlternates => (
            "Montserrat Alternates",
            &[
                (
                    300,
                    include_bytes!("../../assets/fonts/MontserratAlternates-Light.ttf"),
                ),
                (
                    700,
                    include_bytes!("../../assets/fonts/MontserratAlternates-Bold.ttf"),
                ),
                (
                    900,
                    include_bytes!("../../assets/fonts/MontserratAlternates-Black.ttf"),
                ),
            ],
        ),
        TitleFont::MountainsOfChristmas => (
            "Mountains of Christmas",
            &[
                (
                    400,
                    include_bytes!("../../assets/fonts/MountainsofChristmas-Regular.ttf"),
                ),
                (
                    700,
                    include_bytes!("../../assets/fonts/MountainsofChristmas-Bold.ttf"),
                ),
            ],
        ),
        TitleFont::NewRocker => (
            "New Rocker",
            &[(
                400,
                include_bytes!("../../assets/fonts/NewRocker-Regular.ttf"),
            )],
        ),
        TitleFont::OleoScript => (
            "Oleo Script",
            &[
                (
                    400,
                    include_bytes!("../../assets/fonts/OleoScript-Regular.ttf"),
                ),
                (
                    700,
                    include_bytes!("../../assets/fonts/OleoScript-Bold.ttf"),
                ),
            ],
        ),
        TitleFont::Orbitron => (
            "Orbitron",
            &[(
                0,
                include_bytes!("../../assets/fonts/Orbitron-Variable.ttf"),
            )],
        ),
        TitleFont::Oswald => (
            "Oswald",
            &[(0, include_bytes!("../../assets/fonts/Oswald-Variable.ttf"))],
        ),
        TitleFont::Outfit => (
            "Outfit",
            &[(0, include_bytes!("../../assets/fonts/Outfit-Variable.ttf"))],
        ),
        TitleFont::Oxanium => (
            "Oxanium",
            &[(0, include_bytes!("../../assets/fonts/Oxanium-Variable.ttf"))],
        ),
        TitleFont::Pacifico => (
            "Pacifico",
            &[(
                400,
                include_bytes!("../../assets/fonts/Pacifico-Regular.ttf"),
            )],
        ),
        TitleFont::PassionOne => (
            "Passion One",
            &[
                (
                    400,
                    include_bytes!("../../assets/fonts/PassionOne-Regular.ttf"),
                ),
                (
                    700,
                    include_bytes!("../../assets/fonts/PassionOne-Bold.ttf"),
                ),
                (
                    900,
                    include_bytes!("../../assets/fonts/PassionOne-Black.ttf"),
                ),
            ],
        ),
        TitleFont::PermanentMarker => (
            "Permanent Marker",
            &[(
                400,
                include_bytes!("../../assets/fonts/PermanentMarker-Regular.ttf"),
            )],
        ),
        TitleFont::Philosopher => (
            "Philosopher",
            &[
                (
                    400,
                    include_bytes!("../../assets/fonts/Philosopher-Regular.ttf"),
                ),
                (
                    700,
                    include_bytes!("../../assets/fonts/Philosopher-Bold.ttf"),
                ),
            ],
        ),
        TitleFont::PixelifySans => (
            "Pixelify Sans",
            &[(
                0,
                include_bytes!("../../assets/fonts/PixelifySans-Variable.ttf"),
            )],
        ),
        TitleFont::PlayfairDisplaySC => (
            "Playfair Display SC",
            &[
                (
                    400,
                    include_bytes!("../../assets/fonts/PlayfairDisplaySC-Regular.ttf"),
                ),
                (
                    700,
                    include_bytes!("../../assets/fonts/PlayfairDisplaySC-Bold.ttf"),
                ),
                (
                    900,
                    include_bytes!("../../assets/fonts/PlayfairDisplaySC-Black.ttf"),
                ),
            ],
        ),
        TitleFont::Podkova => (
            "Podkova",
            &[(0, include_bytes!("../../assets/fonts/Podkova-Variable.ttf"))],
        ),
        TitleFont::PoiretOne => (
            "Poiret One",
            &[(
                400,
                include_bytes!("../../assets/fonts/PoiretOne-Regular.ttf"),
            )],
        ),
        TitleFont::PressStart => (
            "Press Start 2P",
            &[(
                400,
                include_bytes!("../../assets/fonts/PressStart2P-Regular.ttf"),
            )],
        ),
        TitleFont::Quantico => (
            "Quantico",
            &[
                (
                    400,
                    include_bytes!("../../assets/fonts/Quantico-Regular.ttf"),
                ),
                (700, include_bytes!("../../assets/fonts/Quantico-Bold.ttf")),
            ],
        ),
        TitleFont::Quicksand => (
            "Quicksand",
            &[(
                0,
                include_bytes!("../../assets/fonts/Quicksand-Variable.ttf"),
            )],
        ),
        TitleFont::Righteous => (
            "Righteous",
            &[(
                400,
                include_bytes!("../../assets/fonts/Righteous-Regular.ttf"),
            )],
        ),
        TitleFont::RockSalt => (
            "Rock Salt",
            &[(
                400,
                include_bytes!("../../assets/fonts/RockSalt-Regular.ttf"),
            )],
        ),
        TitleFont::Rokkitt => (
            "Rokkitt",
            &[(0, include_bytes!("../../assets/fonts/Rokkitt-Variable.ttf"))],
        ),
        TitleFont::RubikMonoOne => (
            "Rubik Mono One",
            &[(
                400,
                include_bytes!("../../assets/fonts/RubikMonoOne-Regular.ttf"),
            )],
        ),
        TitleFont::Rye => (
            "Rye",
            &[(400, include_bytes!("../../assets/fonts/Rye-Regular.ttf"))],
        ),
        TitleFont::SansitaSwashed => (
            "Sansita Swashed",
            &[(
                0,
                include_bytes!("../../assets/fonts/SansitaSwashed-Variable.ttf"),
            )],
        ),
        TitleFont::SedgwickAve => (
            "Sedgwick Ave Display",
            &[(
                400,
                include_bytes!("../../assets/fonts/SedgwickAveDisplay-Regular.ttf"),
            )],
        ),
        TitleFont::ShadowsIntoLight => (
            "Shadows Into Light",
            &[(
                400,
                include_bytes!("../../assets/fonts/ShadowsIntoLight.ttf"),
            )],
        ),
        TitleFont::Shrikhand => (
            "Shrikhand",
            &[(
                400,
                include_bytes!("../../assets/fonts/Shrikhand-Regular.ttf"),
            )],
        ),
        TitleFont::Silkscreen => (
            "Silkscreen",
            &[(
                400,
                include_bytes!("../../assets/fonts/Silkscreen-Regular.ttf"),
            )],
        ),
        TitleFont::SmoochSans => (
            "Smooch Sans",
            &[(
                0,
                include_bytes!("../../assets/fonts/SmoochSans-Variable.ttf"),
            )],
        ),
        TitleFont::Sniglet => (
            "Sniglet",
            &[
                (
                    400,
                    include_bytes!("../../assets/fonts/Sniglet-Regular.ttf"),
                ),
                (
                    800,
                    include_bytes!("../../assets/fonts/Sniglet-ExtraBold.ttf"),
                ),
            ],
        ),
        TitleFont::SourGummy => (
            "Sour Gummy",
            &[(
                0,
                include_bytes!("../../assets/fonts/SourGummy-Variable.ttf"),
            )],
        ),
        TitleFont::SpaceGrotesk => (
            "Space Grotesk",
            &[(
                0,
                include_bytes!("../../assets/fonts/SpaceGrotesk-Variable.ttf"),
            )],
        ),
        TitleFont::SpecialElite => (
            "Special Elite",
            &[(
                400,
                include_bytes!("../../assets/fonts/SpecialElite-Regular.ttf"),
            )],
        ),
        TitleFont::StardosStencil => (
            "Stardos Stencil",
            &[
                (
                    400,
                    include_bytes!("../../assets/fonts/StardosStencil-Regular.ttf"),
                ),
                (
                    700,
                    include_bytes!("../../assets/fonts/StardosStencil-Bold.ttf"),
                ),
            ],
        ),
        TitleFont::Syncopate => (
            "Syncopate",
            &[
                (
                    400,
                    include_bytes!("../../assets/fonts/Syncopate-Regular.ttf"),
                ),
                (700, include_bytes!("../../assets/fonts/Syncopate-Bold.ttf")),
            ],
        ),
        TitleFont::Syne => (
            "Syne",
            &[(0, include_bytes!("../../assets/fonts/Syne-Variable.ttf"))],
        ),
        TitleFont::Teko => (
            "Teko",
            &[(0, include_bytes!("../../assets/fonts/Teko-Variable.ttf"))],
        ),
        TitleFont::Tektur => (
            "Tektur",
            &[(0, include_bytes!("../../assets/fonts/Tektur-Variable.ttf"))],
        ),
        TitleFont::Texturina => (
            "Texturina",
            &[(
                0,
                include_bytes!("../../assets/fonts/Texturina-Variable.ttf"),
            )],
        ),
        TitleFont::TitanOne => (
            "Titan One",
            &[(
                400,
                include_bytes!("../../assets/fonts/TitanOne-Regular.ttf"),
            )],
        ),
        TitleFont::Tomorrow => (
            "Tomorrow",
            &[
                (300, include_bytes!("../../assets/fonts/Tomorrow-Light.ttf")),
                (700, include_bytes!("../../assets/fonts/Tomorrow-Bold.ttf")),
                (900, include_bytes!("../../assets/fonts/Tomorrow-Black.ttf")),
            ],
        ),
        TitleFont::Unbounded => (
            "Unbounded",
            &[(
                0,
                include_bytes!("../../assets/fonts/Unbounded-Variable.ttf"),
            )],
        ),
        TitleFont::UnifrakturCook => (
            "UnifrakturCook",
            &[(
                700,
                include_bytes!("../../assets/fonts/UnifrakturCook-Bold.ttf"),
            )],
        ),
        TitleFont::Urbanist => (
            "Urbanist",
            &[(
                0,
                include_bytes!("../../assets/fonts/Urbanist-Variable.ttf"),
            )],
        ),
        TitleFont::Vt323 => (
            "VT323",
            &[(400, include_bytes!("../../assets/fonts/VT323-Regular.ttf"))],
        ),
        TitleFont::YanoneKaffeesatz => (
            "Yanone Kaffeesatz",
            &[(
                0,
                include_bytes!("../../assets/fonts/YanoneKaffeesatz-Variable.ttf"),
            )],
        ),
    }
}

/// The font, loaded the first time it's needed: all of them would take 20 MB.
fn load(TitleStyle { font, weight }: TitleStyle) -> Font {
    static LOADED: LazyLock<Mutex<HashSet<(TitleFont, u16)>>> = LazyLock::new(Mutex::default);
    let (family, files) = files(font);
    let (own, bytes) = *(files.iter())
        .min_by_key(|(own, _)| own.abs_diff(weight))
        .expect("every font has a file");
    let weight = if own == ANY { weight } else { own };
    let mut loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    if loaded.insert((font, weight)) {
        let bytes = match own {
            ANY => Cow::Owned(theme::at_weight(bytes, weight)),
            _ => Cow::Borrowed(bytes),
        };
        let mut fonts = font_system().write().unwrap_or_else(|e| e.into_inner());
        fonts.load_font(bytes);
    }
    Font {
        family: Family::Name(family),
        weight: match weight {
            ..=300 => Weight::Light,
            301..=400 => Weight::Normal,
            401..=500 => Weight::Medium,
            501..=600 => Weight::Semibold,
            601..=700 => Weight::Bold,
            701..=800 => Weight::ExtraBold,
            _ => Weight::Black,
        },
        ..Font::DEFAULT
    }
}

/// `title`'s font and its size, so its letters are about as wide as Inter's
/// bold ones at `size`. `None` when it lacks one of `text`'s letters.
pub fn styled(title: TitleStyle, text: &str, size: f32) -> Option<(Font, f32)> {
    /// How much wider Inter is.
    static RATIOS: LazyLock<Mutex<HashMap<(TitleFont, u16), f32>>> = LazyLock::new(Mutex::default);
    let font = load(title);
    if !can_write(title.font, text) {
        return None;
    }
    let mut ratios = RATIOS.lock().unwrap_or_else(|e| e.into_inner());
    let ratio = *ratios.entry((title.font, title.weight)).or_insert_with(|| {
        let width = |font| width_of("Hamburgefonstiv", size, font);
        (width(theme::weight(Weight::Bold)) / width(font).max(1.0)).clamp(0.6, 1.5)
    });
    Some((font, size * ratio))
}

/// Whether the font has every letter of `text`. Emoji and symbols come from
/// another font anyway.
fn can_write(title: TitleFont, text: &str) -> bool {
    let mut fonts = font_system().write().unwrap_or_else(|e| e.into_inner());
    let fonts = fonts.raw();
    let id = fonts.db().query(&fontdb::Query {
        families: &[fontdb::Family::Name(files(title).0)],
        ..fontdb::Query::default()
    });
    let Some(font) = id.and_then(|id| fonts.get_font(id, fontdb::Weight::NORMAL)) else {
        return false;
    };
    let letters = font.as_swash().charmap();
    text.chars()
        .filter(|letter| letter.is_alphabetic())
        .all(|letter| letters.map(letter) != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_font_is_in_the_app_and_knows_its_letters() {
        for &font in TitleFont::ALL {
            let style = TitleStyle { font, weight: 700 };
            let (_, size) = styled(style, "Discovery 2 🎧", 34.0)
                .unwrap_or_else(|| panic!("{font:?} isn't loaded as {}", files(font).0));
            assert!((20.0..=51.0).contains(&size), "{font:?}: {size}");
            assert!(styled(style, "夜に駆ける", 34.0).is_none(), "{font:?}");
        }
    }

    #[test]
    fn a_heavier_weight_is_drawn_heavier() {
        let mut same = Vec::new();
        for &font in TitleFont::ALL {
            let Some(weights) = font.weights() else {
                continue;
            };
            let width = |weight| {
                let style = TitleStyle { font, weight };
                width_of("Hamburgefonstiv", 34.0, load(style))
            };
            let widths: Vec<f32> = weights.iter().map(|weight| width(*weight)).collect();
            if widths.windows(2).any(|two| two[0] == two[1]) {
                same.push(font);
            }
        }
        // Every weight of these takes the same room.
        let even = [
            TitleFont::CabinSketch,
            TitleFont::Handjet,
            TitleFont::KodeMono,
            TitleFont::LondrinaSolid,
        ];
        assert_eq!(same, even);
    }
}
