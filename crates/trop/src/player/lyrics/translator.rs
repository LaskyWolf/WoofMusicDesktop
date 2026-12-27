//! Translate Lyrics, on this computer: iOS has Apple's Translation framework,
//! here it's the engine and the models of Firefox's translator. A model turns
//! one language into English or English into one, so the others go through
//! English. It's downloaded once, when the user says so.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};

use fxtranslate::cache::verify_and_decompress;
use fxtranslate::engine::Engine;
use serde::Deserialize;
use whatlang::{Detector, Lang};

use crate::data::database_service::DatabaseService;

/// Where the models are. Another server with the same paths works too:
/// `packaging/lyrics_models.py FOLDER` fetches them all.
const HOST: &str = "https://firefox-settings-attachments.cdn.mozilla.net/";

/// Swift `translationLanguages`: the ids the setting holds, by name.
pub const LANGUAGES: [(&str, &str); 20] = [
    ("ar", "Arabic"),
    ("zh-Hans", "Chinese, Simplified"),
    ("zh-Hant", "Chinese, Traditional"),
    ("nl", "Dutch"),
    ("en", "English"),
    ("fr", "French"),
    ("de", "German"),
    ("hi", "Hindi"),
    ("id", "Indonesian"),
    ("it", "Italian"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("pl", "Polish"),
    ("pt-BR", "Portuguese"),
    ("ru", "Russian"),
    ("es", "Spanish"),
    ("th", "Thai"),
    ("tr", "Turkish"),
    ("uk", "Ukrainian"),
    ("vi", "Vietnamese"),
];

const ENGLISH: &str = "en";
/// The language is read from this many lines, as on iOS.
const SAMPLE: usize = 30;
/// Below this the detector guesses: "la la la" gets 0.05, short real lyrics
/// 0.27 or more.
const SURE: f64 = 0.2;
/// Enough to be quick without taking the whole computer.
const MOST_THREADS: usize = 4;

pub fn name(id: &str) -> &'static str {
    let known = LANGUAGES.iter().find(|(it, _)| *it == id);
    known.map_or("Unknown", |(_, name)| name)
}

/// The language to translate to: the one picked, or the computer's for "".
pub fn target(setting: &str) -> &'static str {
    static SYSTEM: LazyLock<&str> =
        LazyLock::new(|| offered(&sys_locale::get_locale().unwrap_or_default()));
    if setting.is_empty() {
        *SYSTEM
    } else {
        offered(setting)
    }
}

/// The offered language of a locale like "pt_PT"; English when there is none.
fn offered(locale: &str) -> &'static str {
    let locale = locale.replace('_', "-");
    let id = match base(&locale) {
        "zh" => {
            let is_traditional = ["Hant", "TW", "HK", "MO"]
                .iter()
                .any(|it| locale.contains(it));
            if is_traditional { "zh-Hant" } else { "zh-Hans" }
        }
        other => other,
    };
    let mut ids = LANGUAGES.iter().map(|(it, _)| *it);
    ids.find(|it| *it == id || (id != "zh" && base(it) == id && base(it) != "zh"))
        .unwrap_or(ENGLISH)
}

fn base(id: &str) -> &str {
    id.split('-').next().unwrap_or(id)
}

/// The language most of a song's first lines are in.
fn source<'a>(lines: impl Iterator<Item = &'a str>) -> Option<&'static str> {
    const LANGS: [(Lang, &str); 19] = [
        (Lang::Ara, "ar"),
        (Lang::Cmn, "zh-Hans"),
        (Lang::Nld, "nl"),
        (Lang::Eng, "en"),
        (Lang::Fra, "fr"),
        (Lang::Deu, "de"),
        (Lang::Hin, "hi"),
        (Lang::Ind, "id"),
        (Lang::Ita, "it"),
        (Lang::Jpn, "ja"),
        (Lang::Kor, "ko"),
        (Lang::Pol, "pl"),
        (Lang::Por, "pt-BR"),
        (Lang::Rus, "ru"),
        (Lang::Spa, "es"),
        (Lang::Tha, "th"),
        (Lang::Tur, "tr"),
        (Lang::Ukr, "uk"),
        (Lang::Vie, "vi"),
    ];
    let text = lines.take(SAMPLE).collect::<Vec<_>>().join("\n");
    // These two alphabets have one language each, and their songs many English
    // lines: a tenth of the letters is enough.
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    let is_in = |of: fn(char) -> bool| {
        let count = text.chars().filter(|c| of(*c)).count();
        count > 0 && count * 10 >= letters
    };
    if is_in(is_kana) {
        return Some("ja");
    }
    if is_in(is_hangul) {
        return Some("ko");
    }
    let found = Detector::with_allowlist(LANGS.map(|(lang, _)| lang).to_vec()).detect(&text)?;
    if found.confidence() < SURE {
        return None;
    }
    let (_, id) = LANGS.iter().find(|(lang, _)| *lang == found.lang())?;
    Some(match *id {
        "zh-Hans" if is_traditional(&text) => "zh-Hant",
        id => id,
    })
}

fn is_kana(c: char) -> bool {
    ('\u{3041}'..='\u{30ff}').contains(&c)
}

fn is_hangul(c: char) -> bool {
    ('\u{ac00}'..='\u{d7a3}').contains(&c)
}

/// Whether a Chinese text has more of the common characters only one of the
/// two ways of writing it has.
fn is_traditional(text: &str) -> bool {
    const TRADITIONAL: &str = "們個這來時說會對愛過還為學沒無夢開關聽見風雲東車門間裡讓誰難淚飛";
    const SIMPLIFIED: &str = "们个这来时说会对爱过还为学没无梦开关听见风云东车门间里让谁难泪飞";
    let count = |of: &str| text.chars().filter(|c| of.contains(*c)).count();
    count(TRADITIONAL) > count(SIMPLIFIED)
}

#[derive(Debug, Deserialize)]
struct Model {
    model: File,
    /// One for both languages, or the source's and the target's.
    vocabs: Vec<File>,
}

#[derive(Debug, Deserialize)]
struct File {
    path: String,
    /// Of the download, which is packed.
    bytes: u64,
    /// Of the unpacked file, which is also its name on disk.
    sha256: String,
}

impl Model {
    fn files(&self) -> impl Iterator<Item = &File> {
        std::iter::once(&self.model).chain(&self.vocabs)
    }
}

/// Every model, by "source-target".
static MODELS: LazyLock<BTreeMap<String, Model>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../assets/lyrics_models.json"))
        .expect("the list is written by packaging/lyrics_models.py")
});

/// From one language to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Route {
    pub from: &'static str,
    pub to: &'static str,
}

impl Route {
    /// `None` when both are the same language.
    fn new(from: &'static str, to: &'static str) -> Option<Self> {
        (base(from) != base(to)).then_some(Self { from, to })
    }

    /// The models it takes, in order.
    fn models(self) -> Vec<&'static Model> {
        let own = |id: &'static str| if id == "pt-BR" { "pt" } else { id };
        let (from, to) = (own(self.from), own(self.to));
        let names = if from == ENGLISH || to == ENGLISH {
            vec![format!("{from}-{to}")]
        } else {
            vec![format!("{from}-{ENGLISH}"), format!("{ENGLISH}-{to}")]
        };
        names.iter().filter_map(|it| MODELS.get(it)).collect()
    }

    fn missing(self, dir: &Path) -> impl Iterator<Item = &'static File> {
        let files = self.models().into_iter().flat_map(Model::files);
        files.filter(move |it| !dir.join(&it.sha256).exists())
    }
}

/// What came of translating a song.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// It's in that language already, or in one that isn't offered.
    Nothing,
    /// The models have to be downloaded first: `bytes` in all.
    Missing { route: Route, bytes: u64 },
    /// Each line's translation; `None` where it says the same.
    Lines(Vec<Option<String>>),
}

fn folder() -> Result<PathBuf, String> {
    let database =
        DatabaseService::default_path().ok_or("There is no folder for the app's data.")?;
    Ok(database.with_file_name("Translations"))
}

/// Swift `LyricsView.translate`. It takes seconds: not for the UI's thread.
pub fn translate(lines: &[String], to: &'static str) -> Result<Outcome, String> {
    let text = lines
        .iter()
        .map(|line| line.trim())
        .filter(|it| !it.is_empty());
    let route = source(text.clone()).and_then(|from| Route::new(from, to));
    let Some(route) = route else {
        return Ok(Outcome::Nothing);
    };
    // The quick kernel is compiled for AVX2 and doesn't look for it.
    #[cfg(target_arch = "x86_64")]
    if fxtranslate::gemm::backend() != "scalar" && !is_x86_feature_detected!("avx2") {
        return Err("This computer's processor is too old to translate.".into());
    }
    let dir = folder()?;
    let bytes = route.missing(&dir).map(|it| it.bytes).sum();
    if bytes > 0 {
        return Ok(Outcome::Missing { route, bytes });
    }
    let engines = load(route, &dir).inspect_err(|_| {
        // They matched when they were saved: the next try downloads them again.
        for file in route.models().into_iter().flat_map(Model::files) {
            let _ = std::fs::remove_file(dir.join(&file.sha256));
        }
    })?;
    // A chorus is translated once.
    let mut unique: Vec<&str> = text.collect();
    unique.sort_unstable();
    unique.dedup();
    let threads = std::thread::available_parallelism().map_or(1, |it| it.get().min(MOST_THREADS));
    let share = unique.len().div_ceil(threads);
    let translated: HashMap<&str, String> = std::thread::scope(|scope| {
        let run = |part: &[&'_ str]| -> Vec<String> {
            let through = |line: &&str| {
                engines
                    .iter()
                    .fold((*line).to_owned(), |text, it| it.translate_long(&text))
            };
            part.iter().map(through).collect()
        };
        let parts: Vec<_> = (unique.chunks(share))
            .map(|part| scope.spawn(move || run(part)))
            .collect();
        let done = parts.into_iter().map(|it| it.join());
        let done: Result<Vec<_>, _> = done.collect();
        done.map(|it| {
            unique
                .iter()
                .copied()
                .zip(it.into_iter().flatten())
                .collect()
        })
    })
    .map_err(|_| "The translator stopped.".to_owned())?;
    let line = |line: &String| {
        let line = line.trim();
        let translation = translated.get(line)?.trim();
        let is_same = translation.to_lowercase() == line.to_lowercase();
        (!translation.is_empty() && !is_same).then(|| translation.to_owned())
    };
    Ok(Outcome::Lines(lines.iter().map(line).collect()))
}

fn load(route: Route, dir: &Path) -> Result<Vec<Engine>, String> {
    let path = |file: &File| dir.join(&file.sha256);
    let models = route.models().into_iter().map(|it| {
        let first = it.vocabs.first().ok_or("The model has no vocabulary.")?;
        let last = it.vocabs.last().unwrap_or(first);
        Engine::load(path(&it.model), path(first), path(last))
    });
    models.collect()
}

/// Downloads what `route` lacks, counting the bytes in `done`.
pub async fn download(
    http: &reqwest::Client,
    route: Route,
    done: &AtomicU64,
) -> Result<(), String> {
    let dir = folder()?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    for file in route.missing(&dir) {
        let packed = fetch(http, file, done).await.map_err(|error| {
            log::warn!("Downloading a translation model failed: {error}");
            "The download failed. Check your connection.".to_owned()
        })?;
        let path = dir.join(&file.sha256);
        let save = move || {
            let unpacked = verify_and_decompress(&packed, Some(&file.sha256))?;
            // Whole or not at all: its name says it was checked.
            let part = path.with_extension("part");
            std::fs::write(&part, unpacked)
                .and_then(|()| std::fs::rename(&part, &path))
                .map_err(|e| e.to_string())
        };
        tokio::task::spawn_blocking(save)
            .await
            .map_err(|e| e.to_string())
            .flatten()
            .inspect_err(|error| log::warn!("Saving a translation model failed: {error}"))?;
    }
    Ok(())
}

async fn fetch(
    http: &reqwest::Client,
    file: &File,
    done: &AtomicU64,
) -> Result<Vec<u8>, reqwest::Error> {
    let url = format!("{HOST}{}", file.path);
    let mut answer = http.get(url).send().await?.error_for_status()?;
    let mut packed = Vec::with_capacity(file.bytes as usize);
    while let Some(chunk) = answer.chunk().await? {
        packed.extend_from_slice(&chunk);
        done.fetch_add(chunk.len() as u64, Ordering::Relaxed);
        // More than the list says: the checksum will refuse it.
        if packed.len() as u64 > file.bytes {
            break;
        }
    }
    Ok(packed)
}

/// How much space the downloaded models take.
pub fn size_on_disk() -> u64 {
    let files = folder().and_then(|dir| std::fs::read_dir(dir).map_err(|e| e.to_string()));
    let files = files.into_iter().flatten().flatten();
    files.filter_map(|it| Some(it.metadata().ok()?.len())).sum()
}

pub fn remove_downloads() {
    if let Ok(dir) = folder()
        && let Err(error) = std::fs::remove_dir_all(&dir)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        log::warn!("Removing the translation models failed: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_songs_language_is_read_from_its_lines() {
        let of = |text: &str| source(text.lines());
        let japanese = "雨の降る夜に君を待っていた\nもう一度だけ会いたい\n窓の外で星が静かに光る";
        assert_eq!(of(japanese), Some("ja"));
        // Mostly kanji.
        assert_eq!(of("東京夜景 永遠\n君想夜\n星空 輝く"), Some("ja"));
        assert_eq!(of("我们在这里等你\n听见风的声音"), Some("zh-Hans"));
        assert_eq!(of("我們在這裡等你\n聽見風的聲音"), Some("zh-Hant"));
        assert_eq!(of("비가 오는 밤에 너를 기다렸어"), Some("ko"));
        let mixed = "비가 오는 밤에\nBaby I love you\n너를 기다렸어\nTonight tonight";
        assert_eq!(of(mixed), Some("ko"));
        assert_eq!(
            of("Te espero\nMi amor\nVen aquí\nBaila conmigo"),
            Some("es")
        );
        let italian = "Ti aspettavo in una notte di pioggia\nNon dirmi addio questa sera\n\
            Le stelle brillano fuori dalla mia finestra\nE io non ho paura di niente";
        assert_eq!(of(italian), Some("it"));
        let english = "I was waiting for you on a rainy night\nDon't say goodbye to me tonight\n\
            The stars are shining outside my window\nAnd there is nothing that I fear";
        assert_eq!(of(english), Some("en"));
        assert_eq!(of("La la la\nOh oh"), None);
        assert_eq!(of(""), None);
    }

    #[test]
    fn the_language_to_translate_to_comes_from_the_setting_or_the_computer() {
        assert_eq!(target("ja"), "ja");
        let cases = [
            ("it_IT", "it"),
            ("pt-PT", "pt-BR"),
            ("zh-CN", "zh-Hans"),
            ("zh_TW", "zh-Hant"),
            ("zh-Hant-HK", "zh-Hant"),
            ("sv-SE", "en"),
            ("", "en"),
        ];
        for (locale, id) in cases {
            assert_eq!(offered(locale), id, "{locale}");
        }
    }

    #[test]
    fn every_language_has_its_models() {
        for (from, _) in LANGUAGES {
            for (to, _) in LANGUAGES {
                let Some(route) = Route::new(from, to) else {
                    continue;
                };
                let steps = if from == ENGLISH || to == ENGLISH {
                    1
                } else {
                    2
                };
                assert_eq!(route.models().len(), steps, "{from} to {to}");
            }
        }
        assert_eq!(Route::new("zh-Hans", "zh-Hant"), None);
        assert!(MODELS.values().all(|it| matches!(it.vocabs.len(), 1 | 2)));
    }
}
