//! `LyricsRomanizer+Thai.swift`: Thai to Latin, RTGS-style with syllable-aware parsing: implicit
//! vowels, initial vs final consonant forms, clusters (คร ปล …), preposed vowels and compounds
//! (เ-า, เ-ีย, โ-ะ), carrier อ, and the silencing ์.

use std::ops::Range;

use super::lyrics_romanizer::LyricsRomanizer;

impl LyricsRomanizer {
    pub(crate) fn romanize_thai(text: &str) -> String {
        let chars: Vec<char> = text.chars().collect();
        let s: Vec<u32> = chars.iter().map(|&c| c as u32).collect();
        let mut reader = ThaiReader {
            out: String::new(),
            last_consonant: None,
            open_vowel_pending: false,
        };
        let mut i = 0;
        while i < s.len() {
            i = reader.read(&s, &chars, i);
        }
        reader.out
    }
}

/// Romanized text so far and what the next sign needs to know.
struct ThaiReader {
    out: String,
    /// Text of the last consonant syllable, removed again by a following ์.
    last_consonant: Option<Range<usize>>,
    /// The previous syllable ended on an open vowel, so a following vowel-less consonant closes it.
    open_vowel_pending: bool,
}

/// One consonant with what follows it.
struct Syllable {
    index: usize,
    value: u32,
    initial: &'static str,
    /// Its written vowel signs.
    vowel: String,
    /// Index after its vowel signs.
    after_vowel: usize,
    /// Index of the next significant sign.
    next: usize,
    has_next_consonant: bool,
    at_end: bool,
}

impl ThaiReader {
    /// Reads the sign or syllable at `i` and returns where the next one starts.
    fn read(&mut self, s: &[u32], chars: &[char], i: usize) -> usize {
        let value = s[i];
        // Tone marks and diacritics carry no sound; ๏ is skipped.
        if is_skippable(value) || value == 0x0E4F {
            return i + 1;
        }
        // ์ silences the preceding consonant.
        if value == 0x0E4C {
            if let Some(range) = self.last_consonant.take() {
                self.out.replace_range(range, "");
            }
            self.open_vowel_pending = false;
            return i + 1;
        }
        // Standalone following vowel (after a finished syllable).
        if let Some(v) = following_vowel(value) {
            self.emit(v, false);
            self.open_vowel_pending = true;
            return i + 1;
        }
        // Preposed vowels open their syllable: consonant first, then the vowel (ไทย → thai, เขา → khao).
        if (0x0E40..=0x0E44).contains(&value) {
            let (text, tracked, consumed, ends_open) =
                preposed_syllable(s, i + 1, pre_vowel(value));
            self.emit(&text, tracked);
            self.open_vowel_pending = ends_open;
            return consumed;
        }
        let Some(initial) = initial_form(value) else {
            self.out.push(chars[i]);
            self.last_consonant = None;
            self.open_vowel_pending = false;
            return i + 1;
        };
        self.consonant(s, Syllable::at(s, i, initial))
    }

    /// A consonant syllable; returns the index after what it read.
    fn consonant(&mut self, s: &[u32], syllable: Syllable) -> usize {
        // อ carries vowels silently: with its own vowel it is silent, alone it reads "o".
        if syllable.value == 0x0E2D {
            let text = if syllable.vowel.is_empty() {
                "o"
            } else {
                &syllable.vowel
            };
            self.emit(text, true);
            self.open_vowel_pending = true;
            return syllable.after_vowel;
        }
        if !syllable.vowel.is_empty() {
            return self.with_vowel(s, &syllable);
        }
        if syllable.has_next_consonant {
            return self.before_consonant(s, &syllable);
        }
        // Trailing bare consonant takes its final form (ไทย → thai).
        self.emit(final_form(syllable.value).unwrap_or(syllable.initial), true);
        self.open_vowel_pending = false;
        syllable.after_vowel
    }

    /// A consonant with a written vowel, closed by the next consonant when
    /// that one has no vowel of its own.
    fn with_vowel(&mut self, s: &[u32], syllable: &Syllable) -> usize {
        let Syllable {
            initial,
            vowel,
            next,
            ..
        } = syllable;
        if syllable.has_next_consonant && !has_own_vowel(s, next + 1) {
            // Explicit vowel + closing consonant (วัส → wat).
            let closing = final_form(s[*next]).unwrap_or("");
            self.emit(&format!("{initial}{vowel}{closing}"), true);
            self.open_vowel_pending = false;
            return next + 1;
        }
        // Word-final long "i" reads "ee" (ดี → dee).
        let rendered = if syllable.at_end && vowel == "i" {
            "ee"
        } else {
            vowel
        };
        self.emit(&format!("{initial}{rendered}"), true);
        self.open_vowel_pending = true;
        syllable.after_vowel
    }

    /// A consonant with no written vowel, followed by another consonant.
    fn before_consonant(&mut self, s: &[u32], syllable: &Syllable) -> usize {
        let (value, initial, next) = (syllable.value, syllable.initial, syllable.next);
        if self.open_vowel_pending {
            // Closes the previous open syllable (ขอบ → khop).
            self.emit(final_form(value).unwrap_or(""), true);
            self.open_vowel_pending = false;
            return syllable.index + 1;
        }
        if has_own_vowel(s, next + 1) {
            if is_cluster_lead(value, s[next]) {
                // Cluster lead: ครับ → kh-…
                self.emit(initial, true);
                return next;
            }
            // Isolated leading syllable with implicit "a" (สวัสดี → sa-…).
            self.emit(&format!("{initial}a"), true);
            self.open_vowel_pending = false;
            return next;
        }
        // Consonant pair closing a word: implicit "o" between them (ผม → phom, คน → khon).
        // A carrier-อ second letter keeps the syllable open so the next consonant closes it.
        let second_is_carrier = s[next] == 0x0E2D;
        let closing = if second_is_carrier {
            ""
        } else {
            final_form(s[next]).unwrap_or("")
        };
        self.emit(&format!("{initial}o{closing}"), true);
        self.open_vowel_pending = second_is_carrier;
        next + 1
    }

    /// Appends `text`; a tracked emit is the span a following ์ removes.
    fn emit(&mut self, text: &str, tracked: bool) {
        let start = self.out.len();
        self.out.push_str(text);
        self.last_consonant = tracked.then_some(start..self.out.len());
    }
}

impl Syllable {
    /// The consonant at `i`, read as `initial`, with its vowel signs and what comes next.
    fn at(s: &[u32], i: usize, initial: &'static str) -> Self {
        // Collect this consonant's vowel signs, skipping tone marks.
        let (vowel, after_vowel) = collect_vowels(s, i + 1);
        // Next significant token after the vowel.
        let next = after_vowel
            + s[after_vowel..]
                .iter()
                .take_while(|&&v| is_skippable(v))
                .count();
        Syllable {
            index: i,
            value: s[i],
            initial,
            vowel,
            after_vowel,
            next,
            has_next_consonant: next < s.len() && initial_form(s[next]).is_some(),
            at_end: next >= s.len() || !is_letterish(s[next]),
        }
    }
}

/// Following vowel signs from `start`, skipping tone marks, and the index after them.
fn collect_vowels(s: &[u32], start: usize) -> (String, usize) {
    let mut vowel = String::new();
    let mut j = start;
    while j < s.len() {
        if is_skippable(s[j]) {
            j += 1;
        } else if let Some(v) = following_vowel(s[j]) {
            vowel.push_str(v);
            j += 1;
        } else {
            break;
        }
    }
    (vowel, j)
}

/// Consonant + vowel of a preposed-vowel syllable whose consonant is at `i`, folding compounds:
/// เ-า → ao, เ-ีย → ia, เ-C-ย → oe, โ-ะ → o.
/// Returns the text, whether it is tracked for ์, the next index and whether the syllable stays open.
/// ะ is collected with the other following vowels, so the โ-ะ branch never matches, as in Swift.
// ponytail: the เ-C-า branch returns one index too far, as in Swift, so the character after า is
// dropped (เขาไป → khaop). Return `j` there once the Swift file is fixed too.
fn preposed_syllable(s: &[u32], i: usize, base: &str) -> (String, bool, usize, bool) {
    let Some(initial) = s.get(i).and_then(|&v| initial_form(v)) else {
        return (base.to_string(), false, i, true);
    };
    let (extra, j) = collect_vowels(s, i + 1);
    match preposed_compound(base, &extra, s.get(j).copied()) {
        Some(vowel) => (format!("{initial}{vowel}"), true, j + 1, false),
        None => (format!("{initial}{base}{extra}"), true, j, true),
    }
}

/// The vowel a preposed vowel `base` makes with the signs after its
/// consonant (`extra`) and the letter after them (`tail`), when they fold
/// into one: เ-า → ao, เ-ีย → ia, เ-C-ย → oe, โ-ะ → o, ไ/ใ-C-ย → ai.
fn preposed_compound(base: &str, extra: &str, tail: Option<u32>) -> Option<&'static str> {
    let tail_is_yod = tail == Some(0x0E22);
    match base {
        "e" if extra == "aa" => Some("ao"),
        "e" if tail_is_yod && extra.contains('i') => Some("ia"),
        "e" if tail_is_yod => Some("oe"),
        "o" if tail == Some(0x0E30) => Some("o"),
        // ไ/ใ-C-ย: the yod is already inside the diphthong.
        "ai" if tail_is_yod => Some("ai"),
        _ => None,
    }
}

fn is_cluster_lead(lead: u32, follow: u32) -> bool {
    matches!(
        lead,
        0x0E01 | 0x0E02 | 0x0E03 | 0x0E04 | 0x0E15 | 0x0E17 | 0x0E1B | 0x0E1C | 0x0E1E
    ) && matches!(follow, 0x0E23 | 0x0E25 | 0x0E27)
}

fn is_letterish(v: u32) -> bool {
    initial_form(v).is_some() || following_vowel(v).is_some() || is_skippable(v)
}

fn is_skippable(v: u32) -> bool {
    matches!(v, 0x0E47..=0x0E4B | 0x0E4D | 0x0E3A)
}

/// Whether the consonant before `index` carries its own vowel (a sign or a preposed vowel).
fn has_own_vowel(s: &[u32], index: usize) -> bool {
    let mut k = index;
    while k < s.len() && is_skippable(s[k]) {
        k += 1;
    }
    k < s.len() && (following_vowel(s[k]).is_some() || (0x0E40..=0x0E44).contains(&s[k]))
}

// ponytail: same vowel list as Swift; ิ (U+0E34, short i) is missing and passes through unchanged
// (คิด). Add it here and in Swift together.
fn following_vowel(v: u32) -> Option<&'static str> {
    Some(match v {
        0x0E30 | 0x0E31 => "a",
        0x0E32 => "aa",
        0x0E33 => "am",
        0x0E35 => "i",
        0x0E36 | 0x0E37 => "ue",
        0x0E38 => "u",
        0x0E39 => "uu",
        _ => return None,
    })
}

fn pre_vowel(v: u32) -> &'static str {
    match v {
        0x0E40 => "e",
        0x0E41 => "ae",
        0x0E42 => "o",
        0x0E43 | 0x0E44 => "ai",
        _ => "",
    }
}

// ponytail: rows U+0E05–U+0E0C copy the Swift table, which is shifted there: ง (U+0E07) reads
// "ch"/"t" instead of "ng", ฉ reads "s", ฌ reads "t". Fix both tables here and in Swift together.
#[rustfmt::skip]
fn initial_form(v: u32) -> Option<&'static str> {
    Some(match v {
        0x0E01 => "k", 0x0E02 => "kh", 0x0E03 => "kh", 0x0E04 => "kh", 0x0E05 => "ng",
        0x0E06 => "ch", 0x0E07 => "ch", 0x0E08 => "ch", 0x0E09 => "s", 0x0E0A => "ch",
        0x0E0B => "s", 0x0E0C => "t", 0x0E0D => "y", 0x0E0E => "d", 0x0E0F => "t",
        0x0E10 => "th", 0x0E11 => "th", 0x0E12 => "th", 0x0E13 => "n", 0x0E14 => "d",
        0x0E15 => "t", 0x0E16 => "th", 0x0E17 => "th", 0x0E18 => "th", 0x0E19 => "n",
        0x0E1A => "b", 0x0E1B => "p", 0x0E1C => "ph", 0x0E1D => "f", 0x0E1E => "ph",
        0x0E1F => "f", 0x0E20 => "ph", 0x0E21 => "m", 0x0E22 => "y", 0x0E23 => "r",
        0x0E25 => "l", 0x0E26 => "l", 0x0E27 => "w", 0x0E28 => "s", 0x0E29 => "s",
        0x0E2A => "s", 0x0E2B => "h", 0x0E2D => "o", 0x0E2E => "h",
        _ => return None,
    })
}

#[rustfmt::skip]
fn final_form(v: u32) -> Option<&'static str> {
    Some(match v {
        0x0E01 => "k", 0x0E02 => "k", 0x0E03 => "k", 0x0E04 => "k", 0x0E05 => "ng",
        0x0E06 => "t", 0x0E07 => "t", 0x0E08 => "t", 0x0E09 => "t", 0x0E0A => "t",
        0x0E0B => "t", 0x0E0C => "t", 0x0E0D => "i", 0x0E0E => "t", 0x0E0F => "t",
        0x0E10 => "t", 0x0E11 => "t", 0x0E12 => "t", 0x0E13 => "n", 0x0E14 => "t",
        0x0E15 => "t", 0x0E16 => "t", 0x0E17 => "t", 0x0E18 => "t", 0x0E19 => "n",
        0x0E1A => "p", 0x0E1B => "p", 0x0E1C => "t", 0x0E1D => "t", 0x0E1E => "p",
        0x0E1F => "t", 0x0E20 => "p", 0x0E21 => "m", 0x0E22 => "i", 0x0E23 => "n",
        0x0E25 => "n", 0x0E26 => "n", 0x0E27 => "o", 0x0E28 => "t", 0x0E29 => "t",
        0x0E2A => "t", 0x0E2B => "", 0x0E2D => "", 0x0E2E => "",
        _ => return None,
    })
}
