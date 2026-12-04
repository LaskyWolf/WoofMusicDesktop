//! `LyricsRomanizer+Hebrew.swift`: Hebrew to Latin.
//!
//! Words with niqqud go through the nikud-aware engine. Unpointed modern Hebrew (most lyrics)
//! goes through a common-words dictionary plus ktiv-male letter rules (ו → o/u, י → i,
//! final ה → a, positional ב/כ/פ, ע/א as vowel markers).

use super::lyrics_romanizer::{LyricsRomanizer, Phoneme};

impl LyricsRomanizer {
    pub(crate) fn romanize_hebrew(text: &str) -> String {
        // Split into words and separators; route each word on its own.
        let mut out = String::new();
        let mut word = String::new();
        for c in text.chars() {
            if is_base(c as u32) || is_point(c as u32) {
                word.push(c);
            } else {
                flush_word(&mut out, &mut word);
                out.push(c);
            }
        }
        flush_word(&mut out, &mut word);
        out
    }
}

fn flush_word(out: &mut String, word: &mut String) {
    if word.is_empty() {
        return;
    }
    if word.chars().any(|c| is_point(c as u32)) {
        out.push_str(&romanize_pointed(word));
    } else {
        out.push_str(&romanize_unpointed_word(word));
    }
    word.clear();
}

// MARK: - Unpointed (modern) Hebrew

/// Common lyric words: full-vowel readings the letter rules cannot infer.
#[rustfmt::skip]
fn word_override(word: &str) -> Option<&'static str> {
    Some(match word {
        "אני" => "ani", "את" => "at", "אתה" => "ata", "אנחנו" => "anachnu",
        "הוא" => "hu", "היא" => "hi", "הם" => "hem", "הנה" => "hine",
        "יש" => "yesh", "אין" => "ein", "ישלי" => "yesh li",
        "כן" => "ken", "לא" => "lo", "אולי" => "ulai", "רק" => "rak",
        "אז" => "az", "עכשיו" => "achshav", "עוד" => "od", "כבר" => "kvar",
        "מה" => "ma", "למה" => "lama", "כמה" => "kama", "מי" => "mi",
        "גם" => "gam", "אבל" => "aval", "שלך" => "shelacha", "שלי" => "sheli",
        "שלנו" => "shelanu", "לך" => "lecha", "איתך" => "itach",
        "אותי" => "oti", "אותך" => "otacha", "אותו" => "oto", "אותה" => "ota",
        "לי" => "li", "לנו" => "lanu", "בשבילך" => "bishvilecha",
        "אהבה" => "ahava", "אוהב" => "ohev", "אוהבת" => "ohevet",
        "שלום" => "shalom", "חיים" => "chayim", "החיים" => "hachayim",
        "לב" => "lev", "ליבי" => "libi", "הלב" => "halev",
        "לילה" => "laila", "יום" => "yom", "בוקר" => "boker", "ערב" => "erev",
        "טוב" => "tov", "אמת" => "emet", "שקר" => "sheker",
        "חלום" => "chalom", "חלמתי" => "chalamti", "דמעות" => "dmaot",
        "ודמעת" => "udmaot", "שילמתי" => "shilamti", "מחכתי" => "mechaketi",
        "מחכת" => "mechaka", "מחכות" => "mechakot", "מחכה" => "mechaka",
        "רוצה" => "rotze", "ללכת" => "lalechet", "ביחד" => "beyachad",
        "ושוב" => "veshuv", "שוב" => "shuv", "פשוט" => "pashut",
        "הלך" => "halach", "מזמן" => "mizman", "אמר" => "amar",
        "תן" => "ten", "סליחה" => "slicha", "בבקשה" => "bevakasha",
        "תודה" => "toda", "ולפעמים" => "ulifamim", "לפעמים" => "lifamim",
        "בינינו" => "beineinu", "שנאה" => "sina", "הוספתי" => "hosafati",
        "להודות" => "lehodot", "מנגן" => "menagen", "על" => "al",
        "משוחרר" => "meshucharar", "החרדות" => "hachardot",
        "נשברה" => "nishbera", "חושב" => "choshev", "יודע" => "yodea",
        "בוכה" => "boche", "שיר" => "shir", "לבד" => "levad",
        "בלבד" => "bilvad", "איתי" => "iti", "כאב" => "ke'ev",
        _ => return None,
    })
}

/// `word` holds only base letters: the caller routes words with points to `romanize_pointed`.
fn romanize_unpointed_word(word: &str) -> String {
    if let Some(hit) = word_override(word) {
        return hit.to_string();
    }
    let chars: Vec<char> = word.chars().collect();
    let s: Vec<u32> = chars.iter().map(|&c| c as u32).collect();

    let mut phonemes: Vec<Phoneme> = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let Some((text, vowel, letters)) = unpointed_letter(&s, i) else {
            phonemes.push((chars[i].to_string(), false));
            i += 1;
            continue;
        };
        if !text.is_empty() {
            phonemes.push((text.to_string(), vowel));
        }
        i += letters;
    }

    // Epenthetic "e" between adjacent consonants keeps ktiv-chaser words readable (שמש → shemesh).
    LyricsRomanizer::insert_epenthetic(&phonemes, "e", &[])
        .into_iter()
        .map(|p| p.0)
        .collect()
}

/// The unpointed letter at `i`: its sound (empty when silent), whether that
/// is a vowel, and how many letters it reads. `None` for a letter without a rule.
fn unpointed_letter(s: &[u32], i: usize) -> Option<(&'static str, bool, usize)> {
    let value = s[i];
    let first = i == 0;
    let last = i == s.len() - 1;
    let next = s.get(i + 1).copied().unwrap_or(0);
    let consonant = |text| Some((text, false, 1));
    match value {
        0x05D0 => Some(unpointed_alef(first, next)),
        0x05D4 => Some(unpointed_he(first, last, next)),
        0x05D5 => Some(unpointed_vav(first, last, i > 0 && s[i - 1] == 0x05D5)),
        // י
        0x05D9 if first => consonant("y"),
        0x05D9 => Some(("i", true, 1)),
        // ע: silent glottal, usually a vowel marker. Before a word-initial י, the י carries the vowel.
        0x05E2 if first && next == 0x05D9 => Some(("", true, 1)),
        0x05E2 => Some(("a", true, 1)),
        // ב
        0x05D1 => consonant(if first { "b" } else { "v" }),
        // ך (לך → lech)
        0x05DA => Some(("ech", true, 1)),
        // כ
        0x05DB => consonant(if first { "k" } else { "ch" }),
        // פ / ף
        0x05E4 if first => consonant("p"),
        0x05E4 | 0x05E3 => consonant("f"),
        _ => unpointed_simple(value).map(|mapped| (mapped, false, 1)),
    }
}

/// א: a vowel marker in ktiv male.
fn unpointed_alef(first: bool, next: u32) -> (&'static str, bool, usize) {
    match next {
        0x05D5 if first => ("o", true, 2),
        0x05D9 if first => ("ei", true, 1),
        _ => ("a", true, 1),
    }
}

/// ה: "ha"/"ho"/"hi" opening a word, "a" closing it, "h" inside.
fn unpointed_he(first: bool, last: bool, next: u32) -> (&'static str, bool, usize) {
    match next {
        0x05D5 if first => ("ho", true, 2),
        0x05D9 if first => ("hi", true, 2),
        _ if first => ("ha", true, 1),
        _ if last => ("a", true, 1),
        _ => ("h", false, 1),
    }
}

/// ו: "ve" opening a word, a consonant after another ו, else a vowel.
fn unpointed_vav(first: bool, last: bool, after_vav: bool) -> (&'static str, bool, usize) {
    if first {
        ("ve", true, 1)
    } else if after_vav {
        ("v", false, 1)
    } else if last {
        ("u", true, 1)
    } else {
        ("o", true, 1)
    }
}

/// Context-free sounds; the position-dependent letters (ב כ ך פ ף ו י ע א ה) are handled above.
#[rustfmt::skip]
fn unpointed_simple(v: u32) -> Option<&'static str> {
    Some(match v {
        0x05D2 => "g", 0x05D3 => "d", 0x05D6 => "z", 0x05D7 => "ch", 0x05D8 => "t",
        0x05DC => "l", 0x05DE => "m", 0x05DD => "m", 0x05E0 => "n", 0x05DF => "n",
        0x05E1 => "s", 0x05E6 => "ts", 0x05E5 => "ts", 0x05E7 => "k", 0x05E8 => "r",
        0x05E9 => "sh", 0x05EA => "t",
        _ => return None,
    })
}

// MARK: - Pointed (nikud) Hebrew

fn romanize_pointed(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let s: Vec<u32> = chars.iter().map(|&c| c as u32).collect();
    let mut reader = PointedReader {
        out: String::new(),
        at_word_start: true,
        previous_had_sheva: false,
        previous_nikud: None,
    };
    let mut i = 0;
    while i < s.len() {
        if !is_base(s[i]) {
            reader.out.push(chars[i]);
            reader.at_word_start = true;
            i += 1;
            continue;
        }
        let points = Points::after(&s, i);
        reader.letter(&s, i, &points);
        i = points.end;
    }
    reader.out
}

/// The points attached to one base letter.
struct Points {
    /// Index just past the points.
    end: usize,
    has_dagesh: bool,
    sin_dot: bool,
    nikud: Option<u32>,
}

impl Points {
    /// The points after the base letter at `i`.
    fn after(s: &[u32], i: usize) -> Self {
        let mut points = Points {
            end: i + 1,
            has_dagesh: false,
            sin_dot: false,
            nikud: None,
        };
        while points.end < s.len() && is_point(s[points.end]) {
            match s[points.end] {
                0x05BC => points.has_dagesh = true,
                0x05C2 => points.sin_dot = true,
                point @ 0x05B0..=0x05BB => points.nikud = Some(point),
                _ => {} // cantillation etc.
            }
            points.end += 1;
        }
        points
    }
}

/// Pointed text written so far and what the next letter needs to know.
struct PointedReader {
    out: String,
    at_word_start: bool,
    previous_had_sheva: bool,
    previous_nikud: Option<u32>,
}

impl PointedReader {
    /// Writes the base letter at `i` with its points.
    fn letter(&mut self, s: &[u32], i: usize, points: &Points) {
        let value = s[i];
        let vowel = self.vowel(s, value, points);
        if value == 0x05D5 {
            self.vav(points, vowel);
        } else if value == 0x05D9 && points.nikud == Some(0x05B4) {
            // יִ: hiriq male; word-initially the yod is a consonant ("yi").
            self.out
                .push_str(if self.at_word_start { "yi" } else { "i" });
        } else {
            self.consonant_and_vowel(s, i, points, vowel);
        }
        self.previous_had_sheva = points.nikud == Some(0x05B0);
        self.previous_nikud = points.nikud;
        self.at_word_start = false;
    }

    /// Vowel sound of the niqqud point on `value`.
    fn vowel(&self, s: &[u32], value: u32, points: &Points) -> &'static str {
        match points.nikud {
            // Sheva na (vocal): word-initial, second of two shevas, or under a dagesh'd
            // non-begadkefat letter.
            Some(0x05B0) => {
                let under_dagesh = points.has_dagesh && !is_begadkefat(value);
                if self.at_word_start || self.previous_had_sheva || under_dagesh {
                    "e"
                } else {
                    ""
                }
            }
            // Qamats qatan (short "o") before a sheva-letter; otherwise long "a".
            Some(0x05B8) => {
                if next_base_has_sheva(points.end, s) {
                    "o"
                } else {
                    "a"
                }
            }
            Some(0x05B3) => "o",          // hataf qamats
            Some(0x05B1) => "e",          // hataf segol
            Some(0x05B2) => "a",          // hataf patah
            Some(0x05B4) => "i",          // hiriq
            Some(0x05B5 | 0x05B6) => "e", // tsere, segol
            Some(0x05B7) => "a",          // patah
            Some(0x05B9) => "o",          // holam
            Some(0x05BB) => "u",          // qubuts
            _ => "",
        }
    }

    /// ו: shuruk, holam male, or consonant vav. A bare vav after o/u is a silent mater.
    fn vav(&mut self, points: &Points, vowel: &str) {
        if points.has_dagesh {
            self.out.push('u');
        } else if points.nikud == Some(0x05B9) {
            self.out.push('o');
        } else if !(points.nikud.is_none() && ends_with_any(&self.out, "ou")) {
            self.out.push('v');
            self.out.push_str(vowel);
        }
    }

    /// Any other letter: its consonant, silent where Hebrew drops it, then its vowel.
    fn consonant_and_vowel(&mut self, s: &[u32], i: usize, points: &Points, vowel: &'static str) {
        let value = s[i];
        let mut vowel = vowel;
        let mut consonant = consonant(value, points.has_dagesh, points.sin_dot);

        // Alef and ayin are silent.
        if matches!(value, 0x05D0 | 0x05E2) {
            consonant = "";
            self.glottal_break(points, vowel);
        }
        // Word-final ה is silent.
        if value == 0x05D4 && !s.get(points.end).is_some_and(|&v| is_base(v)) {
            consonant = "";
        }
        if points.nikud.is_none() && value == 0x05D9 {
            (consonant, vowel) = self.bare_yod(consonant, vowel);
        }

        self.out.push_str(consonant);
        self.out.push_str(vowel);
    }

    /// A silent alef or ayin with a hataf vowel right after another vowel
    /// keeps its break audible (הַאֲזִין → ha'azin).
    fn glottal_break(&mut self, points: &Points, vowel: &str) {
        let is_hataf = matches!(points.nikud, Some(0x05B1..=0x05B3));
        if is_hataf && !vowel.is_empty() && ends_with_any(&self.out, "aeiou") {
            self.out.push('\'');
        }
    }
    /// Bare yod: silent after "i", male "i" after tsere/segol.
    fn bare_yod(
        &self,
        consonant: &'static str,
        vowel: &'static str,
    ) -> (&'static str, &'static str) {
        if ends_with_any(&self.out, "i") {
            ("", vowel)
        } else if matches!(self.previous_nikud, Some(0x05B5 | 0x05B6)) {
            ("", "i")
        } else {
            (consonant, vowel)
        }
    }
}

fn ends_with_any(s: &str, set: &str) -> bool {
    s.chars().last().is_some_and(|c| set.contains(c))
}

/// Whether the next base letter from `index` carries a sheva.
fn next_base_has_sheva(index: usize, s: &[u32]) -> bool {
    let Some(base) = (index..s.len()).find(|&k| is_base(s[k])) else {
        return false;
    };
    s[base + 1..]
        .iter()
        .take_while(|&&v| is_point(v))
        .any(|&v| v == 0x05B0)
}

fn is_base(v: u32) -> bool {
    (0x05D0..=0x05EA).contains(&v)
}

/// בגדכפת letters, whose dagesh only changes pronunciation.
fn is_begadkefat(v: u32) -> bool {
    matches!(
        v,
        0x05D1 | 0x05D2 | 0x05D3 | 0x05DB | 0x05DA | 0x05E4 | 0x05E3 | 0x05EA
    )
}

/// Niqqud, dagesh, shin/sin dots and cantillation marks.
fn is_point(v: u32) -> bool {
    (0x0591..=0x05C7).contains(&v) && !matches!(v, 0x05BE | 0x05C0 | 0x05C3 | 0x05C6)
}

#[rustfmt::skip]
fn consonant(v: u32, has_dagesh: bool, sin_dot: bool) -> &'static str {
    match v {
        0x05D0 => "'",                                  // א
        0x05D1 => if has_dagesh { "b" } else { "v" },   // ב
        0x05D2 => "g", 0x05D3 => "d", 0x05D4 => "h", 0x05D5 => "v", 0x05D6 => "z",
        0x05D7 => "ch", 0x05D8 => "t", 0x05D9 => "y", 0x05DA => "ch",
        0x05DB => if has_dagesh { "k" } else { "ch" },  // כ
        0x05DC => "l", 0x05DE => "m", 0x05DD => "m", 0x05E0 => "n", 0x05DF => "n",
        0x05E1 => "s",
        0x05E2 => "'",                                  // ע
        0x05E3 => "f",
        0x05E4 => if has_dagesh { "p" } else { "f" },   // פ
        0x05E6 => "ts", 0x05E5 => "ts", 0x05E7 => "k", 0x05E8 => "r",
        0x05E9 => if sin_dot { "s" } else { "sh" },     // ש
        0x05EA => "t",
        _ => "",
    }
}
