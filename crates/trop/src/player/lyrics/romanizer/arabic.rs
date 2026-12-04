//! `LyricsRomanizer+Arabic.swift`: Arabic to Latin.
//!
//! Pointed text uses harakat: fatha/damma/kasra, tanwin, shadda doubling, sun/moon letters,
//! ta marbuta word-final "a". Unpointed lyrics get vowels from matres (ا = a, medial و = u,
//! non-initial ي = i) plus an epenthetic "a" between consonants (مرحبا → marahaba).

use super::lyrics_romanizer::{LyricsRomanizer, Phoneme};

impl LyricsRomanizer {
    pub(crate) fn romanize_arabic(text: &str) -> String {
        let s: Vec<u32> = text.chars().map(|c| c as u32).collect();
        let mut reader = ArabicReader {
            phonemes: Vec::new(),
            starts_word: Vec::new(),
            pending_word_start: true,
            has_any_points: false,
            previous_had_tanwin: false,
        };
        let mut i = 0;
        while i < s.len() {
            i = reader.read(&s, i);
        }
        let phonemes = if reader.has_any_points {
            reader.phonemes
        } else {
            Self::insert_epenthetic(&reader.phonemes, "a", &reader.starts_word)
        };
        phonemes.into_iter().map(|p| p.0).collect()
    }
}

/// Phonemes read so far and what the next letter needs to know.
struct ArabicReader {
    phonemes: Vec<Phoneme>,
    starts_word: Vec<bool>,
    pending_word_start: bool,
    has_any_points: bool,
    /// The previous letter carried tanwin: a following bare alif is only its seat (شُكْرًا → shukran).
    previous_had_tanwin: bool,
}

impl ArabicReader {
    /// Reads the letter or mark at `i` and returns where the next one starts.
    fn read(&mut self, s: &[u32], i: usize) -> usize {
        let value = s[i];
        if !is_base(value) {
            self.pending_word_start |= !is_point(value);
            self.previous_had_tanwin = false;
            return i + 1;
        }

        let marks = Marks::after(s, i);
        self.has_any_points |= marks.end > i + 1;
        // Bare alif right after a tanwin only seats the mark.
        let tanwin_seat = value == 0x0627 && marks.haraka.is_none() && self.previous_had_tanwin;
        if tanwin_seat || self.lengthens(value, &marks) {
            self.previous_had_tanwin = false;
            return marks.end;
        }
        if self.is_silent_article_lam(s, i, &marks) {
            return marks.end;
        }
        let (sound, haraka) = sound(s, i, &marks);
        self.push(sound, haraka, marks.shadda);
        marks.end
    }

    /// Bare waw after a "u" phoneme and bare yāʾ after an "i" phoneme only prolong the vowel.
    fn lengthens(&self, value: u32, marks: &Marks) -> bool {
        let after = |suffix: &str| self.phonemes.last().is_some_and(|p| p.0.ends_with(suffix));
        marks.is_bare() && ((value == 0x0648 && after("u")) || (value == 0x064A && after("i")))
    }

    /// Sun-letter assimilation: the article's lām is silent before a sun letter
    /// (الشمس → ash-shams). Pointed text needs a shadda on the sun letter; unpointed
    /// lyrics accept an alif+lām prefix as the article.
    fn is_silent_article_lam(&self, s: &[u32], i: usize, marks: &Marks) -> bool {
        let j = marks.end;
        let before_sun_letter = s.get(j).is_some_and(|&v| is_base(v) && is_sun_letter(v));
        if s[i] != 0x0644 || !marks.is_bare() || !before_sun_letter {
            return false;
        }
        next_has_shadda(s, j) || (!self.has_any_points && follows_article_alif(s, i))
    }

    /// Adds one letter's phoneme, doubled under a shadda.
    fn push(&mut self, sound: &str, haraka: Option<&str>, shadda: bool) {
        let is_vowel = haraka.is_some() || shadda || ends_with_vowel(sound);
        let emitted = format!("{sound}{}", haraka.unwrap_or(""));
        let doubled = if shadda && !sound.is_empty() {
            format!("{sound}{emitted}")
        } else {
            emitted
        };
        self.phonemes.push((doubled, is_vowel));
        self.starts_word.push(self.pending_word_start);
        self.pending_word_start = false;
        self.previous_had_tanwin = matches!(haraka, Some("an" | "un" | "in"));
    }
}

/// The marks on one base letter.
struct Marks {
    /// Index just past the marks.
    end: usize,
    /// The vowel they give; the last one wins.
    haraka: Option<&'static str>,
    shadda: bool,
}

impl Marks {
    /// The marks after the base letter at `i`.
    fn after(s: &[u32], i: usize) -> Self {
        let mut marks = Marks {
            end: i + 1,
            haraka: None,
            shadda: false,
        };
        while marks.end < s.len() && is_point(s[marks.end]) {
            match s[marks.end] {
                0x0651 => marks.shadda = true,
                mark => marks.haraka = haraka_sound(mark).or(marks.haraka),
            }
            marks.end += 1;
        }
        marks
    }

    /// No vowel and no shadda.
    fn is_bare(&self) -> bool {
        self.haraka.is_none() && !self.shadda
    }
}

/// The vowel a haraka or tanwin mark adds; `None` for sukun and the rest.
fn haraka_sound(mark: u32) -> Option<&'static str> {
    match mark {
        0x064B => Some("an"), // fathatan
        0x064C => Some("un"), // dammatan
        0x064D => Some("in"), // kasratan
        0x064E => Some("a"),  // fatha
        0x064F => Some("u"),  // damma
        0x0650 => Some("i"),  // kasra
        0x0670 => Some("a"),  // superscript alef
        _ => None,
    }
}

/// The base letter at `i` as sound and vowel, with the letters whose sound
/// depends on where they stand.
fn sound(s: &[u32], i: usize, marks: &Marks) -> (&'static str, Option<&'static str>) {
    let value = s[i];
    let first = is_first_base(s, i);
    let sound = match value {
        // Word-final ta marbuta sounds "a".
        0x0629 => ta_marbuta_sound(s, marks.end),
        // Unpointed و and ي inflect by position.
        0x0648 if marks.is_bare() => {
            if first {
                "w"
            } else {
                "u"
            }
        }
        0x064A if marks.is_bare() => {
            if first {
                "y"
            } else {
                "i"
            }
        }
        _ => letter_sound(value),
    };
    // آ already reads "aa".
    let haraka = match value {
        0x0622 => marks.haraka.or(Some("")),
        _ => marks.haraka,
    };
    (sound, haraka)
}
/// Ta marbuta: "t" inside a word, "a" at its end. `j` is past its marks.
fn ta_marbuta_sound(s: &[u32], j: usize) -> &'static str {
    let k = j + s[j..].iter().take_while(|&&v| is_point(v)).count();
    let medial = k < s.len() && (is_base(s[k]) || s[k] == 0x0640);
    if medial { "t" } else { "a" }
}

fn ends_with_vowel(s: &str) -> bool {
    s.ends_with(['a', 'e', 'i', 'o', 'u'])
}

/// Whether the base letter at `index` is the first of its word.
fn is_first_base(s: &[u32], index: usize) -> bool {
    let mut k = index;
    while k > 0 && is_point(s[k - 1]) {
        k -= 1;
    }
    k == 0 || !is_base(s[k - 1])
}

/// The letter at `i` comes right after a word-initial alif, as the article's lām does.
fn follows_article_alif(s: &[u32], i: usize) -> bool {
    i > 0 && s[i - 1] == 0x0627 && is_first_base(s, i - 1)
}

fn is_base(v: u32) -> bool {
    (0x0621..=0x064A).contains(&v) || v == 0x0671
}

fn is_point(v: u32) -> bool {
    (0x064B..=0x065F).contains(&v) || v == 0x0670
}

/// Whether the base letter at `base_index` carries a shadda.
fn next_has_shadda(s: &[u32], base_index: usize) -> bool {
    s[base_index + 1..]
        .iter()
        .take_while(|&&v| is_point(v))
        .any(|&v| v == 0x0651)
}

/// The 14 sun letters assimilate the definite article's lām.
fn is_sun_letter(v: u32) -> bool {
    matches!(v, 0x062A | 0x062B | 0x062F..=0x0638 | 0x0644 | 0x0646)
}

/// Letter sounds; matres and hamza carriers map to their vowel strings.
#[rustfmt::skip]
fn letter_sound(v: u32) -> &'static str {
    match v {
        0x0621 => "'",  // ء
        0x0622 => "aa", // آ
        0x0623 => "a",  // أ
        0x0624 => "w",  // ؤ
        0x0625 => "i",  // إ
        0x0626 => "y",  // ئ
        0x0627 => "a",  // ا
        0x0628 => "b", 0x0629 => "h", 0x062A => "t", 0x062B => "th", 0x062C => "j",
        0x062D => "h", 0x062E => "kh", 0x062F => "d", 0x0630 => "dh", 0x0631 => "r",
        0x0632 => "z", 0x0633 => "s", 0x0634 => "sh", 0x0635 => "s", 0x0636 => "d",
        0x0637 => "t", 0x0638 => "z",
        0x0639 => "a",  // ع
        0x063A => "gh", 0x0641 => "f", 0x0642 => "q", 0x0643 => "k", 0x0644 => "l",
        0x0645 => "m", 0x0646 => "n", 0x0647 => "h", 0x0648 => "w",
        0x0649 => "a",  // ى
        0x064A => "y",
        0x0671 => "a",  // ٱ alef wasla
        _ => "",
    }
}
