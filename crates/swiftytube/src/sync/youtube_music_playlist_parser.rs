// Only `headerSongCount` of `YouTubeMusicPlaylistParser` is ported, with the
// `firstNumber` it takes from `YouTubeMusicAlbumParser`: the app parses the page itself.

use super::browse_lens::BrowseLens;
use crate::networking::inner_tube_decode::{InnerTubeDecode, JsonDict, as_dict, as_string};

/// Reads the header of a playlist browse response (`VL…`)
pub struct YouTubeMusicPlaylistParser;

impl YouTubeMusicPlaylistParser {
    /// Track count the page's header states ("100 songs"), None when it states none
    pub fn header_song_count(json: &JsonDict) -> Option<i64> {
        InnerTubeDecode::array(&["secondSubtitle", "runs"], Self::header(json)?)?
            .into_iter()
            .filter_map(|run| as_string(run.get("text")))
            .filter(|text| {
                ["song", "Song", "track", "Track", "video", "Video"]
                    .iter()
                    .any(|word| text.contains(word))
            })
            .filter_map(Self::first_number)
            .next_back()
            .filter(|count| *count > 0)
    }

    /// The responsive header, the editable header's inner header, else the top-level header
    fn header(json: &JsonDict) -> Option<&JsonDict> {
        fn detail_or_responsive(dict: &JsonDict) -> Option<&JsonDict> {
            as_dict(dict.get("musicDetailHeaderRenderer"))
                .or_else(|| as_dict(dict.get("musicResponsiveHeaderRenderer")))
        }
        let section = BrowseLens::first_section_item(json).map(|item| {
            InnerTubeDecode::array(&["itemSectionRenderer", "contents"], item)
                .and_then(|contents| contents.into_iter().next())
                .unwrap_or(item)
        });
        section
            .and_then(|s| as_dict(s.get("musicResponsiveHeaderRenderer")))
            .or_else(|| {
                let path = ["musicEditablePlaylistDetailHeaderRenderer", "header"];
                detail_or_responsive(InnerTubeDecode::dict(&path, section?)?)
            })
            .or_else(|| detail_or_responsive(as_dict(json.get("header"))?))
    }

    /// First whole number in a header segment, digit groups joined ("12 songs" -> 12, "1,234 songs" -> 1234); None on overflow
    pub fn first_number(text: &str) -> Option<i64> {
        /// Separators YouTube localises digit groups with
        const GROUP_SEPARATORS: [char; 7] =
            [',', '.', ' ', '\u{00A0}', '\u{202F}', '\'', '\u{2019}'];
        let start = text.find(|c: char| c.is_ascii_digit())?;
        let mut digits = String::new();
        let mut chars = text[start..].chars().peekable();
        while let Some(c) = chars.next() {
            if c.is_ascii_digit() {
                digits.push(c);
            } else if !(GROUP_SEPARATORS.contains(&c)
                && chars.peek().is_some_and(char::is_ascii_digit))
            {
                break;
            }
        }
        digits.parse().ok()
    }
}
