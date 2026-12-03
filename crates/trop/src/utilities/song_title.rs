//! Trop/Utilities/SongTitle.swift: short titles, and a key to compare them by.

use std::sync::LazyLock;

use regex::Regex;

/// Words that mark a bracketed group or dash suffix as removable.
/// "Remix", "Live" and "Acoustic" stay: they name a different version.
const FLUFF: &str = r"feat\.?|ft\.?|featuring|with |prod\.?|official|video|audio|lyrics?|visuali[sz]er|m/?v|remaster(?:ed)?|\bhd\b|\bhq\b|\b4k\b|explicit|clean version";

static PATTERNS: LazyLock<[Regex; 3]> = LazyLock::new(|| {
    [
        // (…) and […] groups containing a fluff word.
        format!(r"(?i)\s*[(\[][^)\]]*(?:{FLUFF})[^)\]]*[)\]]"),
        // Unbracketed credits: "Song feat. A", "Song ft. A".
        r"(?i)\s+(?:feat\.?|ft\.|featuring)\s.*$".to_owned(),
        // Dash suffixes: "Song - Remastered 2011", "Song - Official Video".
        format!(r"(?i)\s+[-–—]\s+[^-–—]*(?:{FLUFF})[^-–—]*$"),
    ]
    .map(|pattern| Regex::new(&pattern).expect("the patterns are constant"))
});

pub struct SongTitle;

impl SongTitle {
    /// "Song (feat. A & B) [Official Video]" → "Song".
    pub fn display(raw: &str) -> String {
        let mut title = raw.to_owned();
        for pattern in PATTERNS.iter() {
            title = pattern.replace_all(&title, "").into_owned();
        }
        let title = title.trim();
        if title.is_empty() { raw } else { title }.to_owned()
    }

    /// Lowercased letters and digits only: "From Zero (Deluxe)" and "from zero deluxe" match.
    pub fn key(title: &str) -> String {
        title
            .to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credits_and_upload_tags_go_but_versions_stay() {
        for (raw, short) in [
            ("Song (feat. A & B) [Official Video]", "Song"),
            ("Song ft. A", "Song"),
            ("Song - Remastered 2011", "Song"),
            ("Song (Remix)", "Song (Remix)"),
            ("Song - Live", "Song - Live"),
            ("(Official Video)", "(Official Video)"),
        ] {
            assert_eq!(SongTitle::display(raw), short);
        }
        assert_eq!(
            SongTitle::key("From Zero (Deluxe)"),
            SongTitle::key("from zero deluxe")
        );
    }
}
