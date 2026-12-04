//! `LyricsRomanizer+Greek.swift`: modern Greek to Latin, with common digraphs and accented forms.

use super::lyrics_romanizer::{LyricsRomanizer, capitalized};

impl LyricsRomanizer {
    pub(crate) fn romanize_greek(text: &str) -> String {
        let chars: Vec<char> = text.chars().collect();
        let mut out = String::new();
        let mut i = 0;
        let mut at_word_start = true;

        while i < chars.len() {
            let c = chars[i];
            let lower = lowercased(c);
            let upper = c.is_uppercase();

            // Common digraphs first.
            if let Some(digraph) = chars
                .get(i + 1)
                .and_then(|&next| digraph(lower, lowercased(next), upper, at_word_start))
            {
                out.push_str(digraph);
                at_word_start = false;
                i += 2;
                continue;
            }

            let mapped = greek(lower);
            match mapped {
                Some(mapped) if upper => out.push_str(&capitalized(mapped)),
                Some(mapped) => out.push_str(mapped),
                None => out.push(c),
            }
            at_word_start = mapped.is_none();
            i += 1;
        }
        out
    }
}

/// Common digraphs: both lowercase letters, then the lowercase and the
/// capitalized reading.
const DIGRAPHS: [(char, char, &str, &str); 8] = [
    ('ο', 'υ', "ou", "OU"),
    ('α', 'υ', "av", "Av"),
    ('ε', 'υ', "ev", "Ev"),
    ('μ', 'π', "b", "B"),
    ('ν', 'τ', "d", "D"),
    // Double gamma is always the nasal [ŋɡ].
    ('γ', 'γ', "ng", "Ng"),
    ('γ', 'χ', "nch", "Nch"),
    ('γ', 'ξ', "nx", "Nx"),
];

/// The reading of the lowercase pair `first`, `second` when it is a digraph.
fn digraph(first: char, second: char, upper: bool, at_word_start: bool) -> Option<&'static str> {
    // Hard g word-initially, nasal cluster medially.
    if (first, second) == ('γ', 'κ') {
        return Some(match (upper, at_word_start) {
            (true, true) => "G",
            (true, false) => "Ng",
            (false, true) => "g",
            (false, false) => "ng",
        });
    }
    DIGRAPHS
        .iter()
        .find(|&&(a, b, _, _)| (a, b) == (first, second))
        .map(|&(_, _, lower, capital)| if upper { capital } else { lower })
}

fn lowercased(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

#[rustfmt::skip]
fn greek(c: char) -> Option<&'static str> {
    Some(match c {
        'α' => "a", 'β' => "v", 'γ' => "g", 'δ' => "d", 'ε' => "e", 'ζ' => "z",
        'η' => "i", 'θ' => "th", 'ι' => "i", 'κ' => "k", 'λ' => "l", 'μ' => "m",
        'ν' => "n", 'ξ' => "x", 'ο' => "o", 'π' => "p", 'ρ' => "r", 'σ' => "s",
        'ς' => "s", 'τ' => "t", 'υ' => "i", 'φ' => "f", 'χ' => "ch", 'ψ' => "ps",
        'ω' => "o",
        // Accented and diaeresis forms.
        'ά' => "a", 'έ' => "e", 'ή' => "i", 'ί' => "i", 'ό' => "o", 'ύ' => "i",
        'ώ' => "o", 'ϊ' => "i", 'ϋ' => "i", 'ΐ' => "i", 'ΰ' => "i",
        _ => return None,
    })
}
