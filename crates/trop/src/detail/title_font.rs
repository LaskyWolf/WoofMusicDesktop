//! `Trop/Core/Detail/TitleFont.swift`: the font of a page's title, picked from
//! what's on this computer. The words, the artists and the fonts of each style
//! are in `assets/title_fonts.json`; `fixtures/trop/title_font_cases.json` has
//! pages with the font each must get. Both apps use the same two files.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use crate::detail::page_look::CoverTones;

macro_rules! title_fonts {
    ($($font:ident),* $(,)?) => {
        /// The fonts a page's title can have.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum TitleFont {
            $($font),*
        }

        impl TitleFont {
            pub const ALL: &[Self] = &[$(Self::$font),*];
        }
    };
}

title_fonts![
    AbrilFatface,
    AlfaSlabOne,
    AlumniSans,
    AmaticSC,
    Anton,
    ArchivoBlack,
    Arima,
    Audiowide,
    Bangers,
    BigShouldersDisplay,
    BigShouldersStencil,
    BioRhyme,
    BodoniModa,
    BowlbyOne,
    Bricolage,
    Bungee,
    CabinSketch,
    Caveat,
    CaveatBrush,
    ChakraPetch,
    Chewy,
    Cinzel,
    CinzelDecorative,
    Comfortaa,
    Creepster,
    DancingScript,
    Eczar,
    Epilogue,
    Exo2,
    FasterOne,
    Fraunces,
    Fredoka,
    Genos,
    Gluten,
    Grandstander,
    GreatVibes,
    GrenzeGotisch,
    Handjet,
    Imbue,
    JosefinSans,
    JosefinSlab,
    Jost,
    KaushanScript,
    KodeMono,
    Kreon,
    LeagueSpartan,
    Lemonada,
    Limelight,
    Lobster,
    LondrinaSolid,
    Merienda,
    MetalMania,
    Monoton,
    MontserratAlternates,
    MountainsOfChristmas,
    NewRocker,
    OleoScript,
    Orbitron,
    Oswald,
    Outfit,
    Oxanium,
    Pacifico,
    PassionOne,
    PermanentMarker,
    Philosopher,
    PixelifySans,
    PlayfairDisplaySC,
    Podkova,
    PoiretOne,
    PressStart,
    Quantico,
    Quicksand,
    Righteous,
    RockSalt,
    Rokkitt,
    RubikMonoOne,
    Rye,
    SansitaSwashed,
    SedgwickAve,
    ShadowsIntoLight,
    Shrikhand,
    Silkscreen,
    SmoochSans,
    Sniglet,
    SourGummy,
    SpaceGrotesk,
    SpecialElite,
    StardosStencil,
    Syncopate,
    Syne,
    Teko,
    Tektur,
    Texturina,
    TitanOne,
    Tomorrow,
    Unbounded,
    UnifrakturCook,
    Urbanist,
    Vt323,
    YanoneKaffeesatz,
];

impl TitleFont {
    /// The lightest first; `None` for a font that has only one.
    pub fn weights(self) -> Option<&'static [u16]> {
        TABLES.weights.get(&self).map(Vec::as_slice)
    }

    /// Whether it looks like the apps' own font: no title gets it, lyrics do.
    pub fn is_plain(self) -> bool {
        TABLES.plain.contains(&self)
    }
}

/// A font at one of its weights.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TitleStyle {
    pub font: TitleFont,
    /// 100 to 900; 400 for a font that has only one.
    pub weight: u16,
}

impl TitleStyle {
    /// The font that suits the page best. The same page always gets the same.
    pub fn pick(page: &PageFacts) -> Self {
        let tables = &*TABLES;
        let scores = tables.scores(page);
        let most = scores.iter().copied().fold(0.0, f64::max);
        // How sure the styles are: the title's shape and the cover count for
        // less when they are.
        let sure = (most / SURE).min(1.0);
        let shape = Shape::new(&page.title);
        let of_cover: &[&[TitleFont]] = match page.is_vivid {
            Some(true) => &[&tables.vivid],
            Some(false) => &[&tables.calm],
            None => &[&tables.vivid, &tables.calm],
        };
        let score = |font: TitleFont| {
            let mut fit = 0.0;
            for (style, score) in tables.styles.iter().zip(&scores) {
                if let Some(place) = style.fonts.iter().position(|it| *it == font) {
                    fit += score * (1.0 - PLACE * place as f64);
                }
            }
            let has = |fonts: &[TitleFont]| f64::from(u8::from(fonts.contains(&font)));
            let mut extra = of_cover.iter().map(|fonts| has(fonts)).sum::<f64>();
            if shape.is_loud {
                extra += has(&tables.loud);
            }
            if shape.is_quiet {
                extra += has(&tables.quiet);
            }
            let chance = chance(&format!("{}{font:?}", page.id));
            let fit = if most > 0.0 {
                (fit / most).min(BOTH)
            } else {
                0.0
            };
            sure * fit + (1.0 - 0.6 * sure) * (EXTRA * extra + CHANCE * chance)
                - if shape.is_long {
                    WIDE * has(&tables.wide)
                } else {
                    0.0
                }
        };
        // The first of the best.
        let (mut best, mut most) = (TitleFont::Righteous, f64::MIN);
        for &font in TitleFont::ALL.iter().filter(|font| !font.is_plain()) {
            let score = score(font);
            if score > most {
                (best, most) = (font, score);
            }
        }
        Self {
            font: best,
            weight: tables.weight(best, &scores, sure, &shape, page),
        }
    }

    /// The font for the lyrics of a song whose title has this one: like it,
    /// and easy to read in long lines.
    pub fn lyrics(self) -> Self {
        const BOLD: f64 = 700.0;
        let mut pairs = TABLES.lyrics.iter();
        let font = pairs
            .find(|(_, titles)| titles.contains(&self.font))
            .map_or(self.font, |(font, _)| *font);
        Self {
            font,
            weight: TABLES.nearest_weight(font, BOLD),
        }
    }
}

/// What a style needs for the title's shape and the cover to count least.
const SURE: f64 = 1.5;
/// The most a font gets for suiting several of the page's styles; one style
/// gives 1.
const BOTH: f64 = 1.15;
/// What each place down a style's list of fonts costs.
const PLACE: f64 = 0.01;
/// The title's shape and the cover, each.
const EXTRA: f64 = 0.25;
/// The most that chance adds, so that alike pages differ.
const CHANCE: f64 = 0.6;
/// What a wide font costs on a long title.
const WIDE: f64 = 0.3;
const LONG: usize = 24;

/// Songs looked at, so that a very long list is quick too.
const MOST_SONGS: usize = 200;

/// What a page says about its music.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct PageFacts {
    pub id: String,
    pub title: String,
    pub artists: Vec<ArtistFacts>,
    pub songs: Vec<String>,
    /// Whether the cover has a lively colour; `None` until it's read.
    pub is_vivid: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ArtistFacts {
    pub name: String,
    /// The part of the page's songs that are theirs, 0 to 1.
    pub share: f64,
    /// The most common first; `None` until they're looked up.
    pub genres: Option<Vec<String>>,
}

impl PageFacts {
    /// `artists` has one name a song, or the page's own artists.
    pub fn new<'a>(
        id: &str,
        title: &str,
        artists: impl Iterator<Item = &'a str>,
        songs: impl Iterator<Item = &'a str>,
        tones: Option<&CoverTones>,
    ) -> Self {
        let mut counts: Vec<(&str, usize)> = Vec::new();
        let mut places: HashMap<&str, usize> = HashMap::new();
        for name in artists.take(MOST_SONGS) {
            let place = *places.entry(name).or_insert_with(|| {
                counts.push((name, 0));
                counts.len() - 1
            });
            counts[place].1 += 1;
        }
        let total: usize = counts.iter().map(|(_, count)| count).sum();
        // Stable, so the first of two with as many songs stays first.
        counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        Self {
            id: id.to_owned(),
            title: title.to_owned(),
            artists: counts
                .into_iter()
                .map(|(name, count)| ArtistFacts {
                    name: name.to_owned(),
                    share: count as f64 / total as f64,
                    genres: None,
                })
                .collect(),
            songs: songs.take(MOST_SONGS).map(str::to_owned).collect(),
            is_vivid: tones.map(CoverTones::is_vivid),
        }
    }
}

/// Whether the app knows this artist's style itself.
pub fn is_known(artist: &str) -> bool {
    TABLES.artists.contains_key(&plain(artist))
}

#[derive(Deserialize)]
struct Style {
    /// How much a word of it in the page's title counts.
    title: f64,
    /// The weight that suits it.
    weight: f64,
    words: Vec<String>,
    /// The best first.
    fonts: Vec<TitleFont>,
    artists: Vec<String>,
}

#[derive(Deserialize)]
struct Tables {
    styles: Vec<Style>,
    vivid: Vec<TitleFont>,
    calm: Vec<TitleFont>,
    /// For a title in capitals.
    loud: Vec<TitleFont>,
    /// For a title in small letters.
    quiet: Vec<TitleFont>,
    wide: Vec<TitleFont>,
    /// Those that look like the apps' own font.
    plain: Vec<TitleFont>,
    /// For lyrics, each with the title fonts it goes with.
    lyrics: HashMap<TitleFont, Vec<TitleFont>>,
    /// Of each font that has more than one, the lightest first.
    weights: HashMap<TitleFont, Vec<u16>>,
    /// The styles of each word or phrase, and of each artist.
    #[serde(skip)]
    words: HashMap<String, Vec<usize>>,
    #[serde(skip)]
    artists: HashMap<String, Vec<usize>>,
}

static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    let file = include_str!("../../assets/title_fonts.json");
    let mut tables: Tables = serde_json::from_str(file).expect("a test reads this file");
    for (index, style) in tables.styles.iter().enumerate() {
        for word in &style.words {
            tables.words.entry(plain(word)).or_default().push(index);
        }
        for artist in &style.artists {
            tables.artists.entry(plain(artist)).or_default().push(index);
        }
    }
    tables
});

impl Tables {
    /// How well each style suits the page.
    fn scores(&self, page: &PageFacts) -> Vec<f64> {
        const KNOWN: f64 = 4.0;
        const GENRE: f64 = 3.0;
        /// Each genre counts this much of the one before it.
        const NEXT_GENRE: f64 = 0.7;
        const NAME: f64 = 1.5;
        const SONGS: f64 = 5.0;

        let mut scores = vec![0.0; self.styles.len()];
        for style in self.matches(&page.title) {
            scores[style] += self.styles[style].title;
        }
        for artist in &page.artists {
            for style in self.artists.get(&plain(&artist.name)).into_iter().flatten() {
                scores[*style] += KNOWN * artist.share;
            }
            for style in self.matches(&artist.name) {
                scores[style] += NAME * artist.share;
            }
            let mut part = GENRE * artist.share;
            for genre in artist.genres.iter().flatten() {
                for style in self.matches(genre) {
                    scores[style] += part;
                }
                part *= NEXT_GENRE;
            }
        }
        let mut songs = vec![0; self.styles.len()];
        for song in &page.songs {
            for style in self.matches(song) {
                songs[style] += 1;
            }
        }
        for (score, count) in scores.iter_mut().zip(songs) {
            // One song with "Love" in its title says nothing.
            if count > 1 {
                *score += SONGS * f64::from(count) / page.songs.len() as f64;
            }
        }
        scores
    }

    /// The font's weight nearest to the one that suits the page's styles.
    fn weight(
        &self,
        font: TitleFont,
        scores: &[f64],
        sure: f64,
        shape: &Shape,
        page: &PageFacts,
    ) -> u16 {
        const USUAL: f64 = 650.0;
        const SHAPE: f64 = 150.0;
        /// Chance moves it this far up or down.
        const SPREAD: f64 = 200.0;
        let total: f64 = scores.iter().sum();
        let mut target = USUAL;
        if total > 0.0 {
            let styles = self.styles.iter().zip(scores);
            let mean = styles.map(|(style, score)| style.weight * score / total);
            target += (mean.sum::<f64>() - USUAL) * sure;
        }
        if shape.is_loud {
            target += SHAPE;
        }
        if shape.is_quiet {
            target -= SHAPE;
        }
        target += (chance(&format!("{}weight", page.id)) * 2.0 - 1.0) * SPREAD;
        self.nearest_weight(font, target)
    }

    /// The lighter one of two as near; 400 for a font that has only one.
    fn nearest_weight(&self, font: TitleFont, target: f64) -> u16 {
        let Some(weights) = self.weights.get(&font) else {
            return 400;
        };
        let mut nearest = weights[0];
        for &weight in weights {
            if (f64::from(weight) - target).abs() < (f64::from(nearest) - target).abs() {
                nearest = weight;
            }
        }
        nearest
    }

    /// The styles with a word or a phrase of up to four words in `text`.
    fn matches(&self, text: &str) -> HashSet<usize> {
        let text = plain(text);
        let words: Vec<&str> = text.split(' ').collect();
        let phrases = (1..=4).flat_map(|length| words.windows(length));
        phrases
            .filter_map(|phrase| self.words.get(&phrase.join(" ")))
            .flatten()
            .copied()
            .collect()
    }
}

/// `text`'s words in small letters, with one space between them.
fn plain(text: &str) -> String {
    let text = text.to_lowercase();
    let words = text.split(|c: char| !c.is_alphanumeric());
    let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

/// How a title is written.
struct Shape {
    is_loud: bool,
    is_quiet: bool,
    is_long: bool,
}

impl Shape {
    fn new(title: &str) -> Self {
        let has = |test: fn(char) -> bool| title.chars().any(test);
        let letters = title.chars().filter(|c| c.is_alphabetic()).count();
        Self {
            is_loud: letters > 1 && !has(char::is_lowercase),
            is_quiet: letters > 1 && !has(char::is_uppercase),
            is_long: title.chars().count() > LONG,
        }
    }
}

/// 0 to 1, always the same for the same text. FNV alone gives related numbers
/// for texts that start alike, so its bits are mixed once more.
fn chance(text: &str) -> f64 {
    let hash = stable_hash(text);
    let mixed = (hash ^ (hash >> 32)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    ((mixed ^ (mixed >> 29)) % 1000) as f64 / 1000.0
}

/// FNV-1a, 64 bits. Rust's own hash can change between versions.
fn stable_hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Case {
        page: PageFacts,
        #[serde(flatten)]
        style: TitleStyle,
    }

    #[test]
    fn real_pages_get_the_fonts_of_the_shared_cases() {
        let cases: Vec<Case> = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../fixtures/trop/title_font_cases.json"
        )))
        .unwrap();
        let wrong: Vec<String> = cases
            .iter()
            .map(|case| (case, TitleStyle::pick(&case.page)))
            .filter(|(case, style)| *style != case.style)
            .map(|(case, got)| {
                format!(
                    "{}: {:?} {}, not {:?}",
                    case.page.title, got.font, got.weight, case.style
                )
            })
            .collect();
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    fn page(id: &str, title: &str) -> PageFacts {
        PageFacts::new(id, title, std::iter::empty(), std::iter::empty(), None)
    }

    #[test]
    fn every_font_and_weight_is_picked_for_some_page() {
        assert_eq!(TitleFont::ALL.len(), 100);
        let phrases = TABLES.words.keys().map(|word| word.split(' ').count());
        assert!(phrases.max() <= Some(4), "`matches` stops at four words");

        let mut picked: HashSet<(TitleFont, u16)> = HashSet::new();
        for style in &TABLES.styles {
            for n in 0..500 {
                let mut page = page(&format!("id{n}"), "One");
                page.title = ["One", "ONE", "one"][n % 3].to_owned();
                page.is_vivid = [None, Some(true), Some(false)][n / 3 % 3];
                page.artists = vec![ArtistFacts {
                    share: 1.0,
                    genres: Some(vec![style.words[n % style.words.len()].clone()]),
                    ..ArtistFacts::default()
                }];
                let TitleStyle { font, weight } = TitleStyle::pick(&page);
                picked.insert((font, weight));
            }
        }
        let fonts: HashSet<TitleFont> = picked.iter().map(|(font, _)| *font).collect();
        assert!(!fonts.iter().any(|font| font.is_plain()));
        let never = TitleFont::ALL.iter();
        let never = never.filter(|font| !fonts.contains(font) && !font.is_plain());
        assert_eq!(never.collect::<Vec<_>>(), Vec::<&TitleFont>::new());
        for (font, weights) in TABLES.weights.iter().filter(|(font, _)| !font.is_plain()) {
            let of_font = picked.iter().filter(|(it, _)| it == font).count();
            assert!(
                of_font > 1,
                "{font:?} always has the same weight of {weights:?}"
            );
        }
    }

    #[test]
    fn lyrics_have_a_font_like_the_title_s() {
        let mut used = HashSet::new();
        for &font in TitleFont::ALL.iter().filter(|font| !font.is_plain()) {
            let titles = TABLES.lyrics.values().flatten();
            assert_eq!(titles.filter(|it| **it == font).count(), 1, "{font:?}");
            let lyrics = TitleStyle { font, weight: 400 }.lyrics();
            assert_ne!(lyrics.font, font);
            used.insert(lyrics.font);
        }
        assert!(TABLES.plain.iter().all(|font| used.contains(font)));
    }

    #[test]
    fn a_playlist_counts_all_its_artists() {
        let artists = ["Unknown", "Unknown", "Metallica", "Slayer", "Korn"];
        let page = PageFacts::new("a", "Mix", artists.into_iter(), std::iter::empty(), None);
        assert_eq!(page.artists[0].name, "Unknown");
        let metal = TABLES.words["metal"][0];
        let scores = TABLES.scores(&page);
        assert!(scores[metal] > 2.0);
        assert!(
            TABLES.styles[metal]
                .fonts
                .contains(&TitleStyle::pick(&page).font)
        );
    }

    #[test]
    fn matches_whole_words_only() {
        // "rap" is in "Rapture", and "house" in "Housewife".
        assert!(TABLES.matches("Rapture Housewife").is_empty());
        assert!(!TABLES.matches("R&B, Lo-Fi").is_empty());
    }

    #[test]
    fn pages_that_say_nothing_differ() {
        let fonts: HashSet<_> = (0..60)
            .map(|n| TitleStyle::pick(&page(&format!("id{n}"), "One")).font)
            .collect();
        assert!(fonts.len() > 7, "{fonts:?}");
        // FNV-1a's published value for "a": the iPhone app gets the same one.
        assert_eq!(stable_hash("a"), 0xaf63_dc4c_8601_ec8c);
    }
}
