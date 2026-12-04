//! Trop/Audio/Lyrics/Providers/GeniusProvider.swift.
//! https://github.com/spicetify/cli/blob/main/CustomApps/lyrics-plus/ProviderGenius.js

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use swiftytube::networking::http_client::Session;

use super::lrclib_provider::LyricsError;
use super::lyrics_http::{LyricsHTTP, LyricsText};
use super::lyrics_provider::{LyricsFuture, LyricsProvider, LyricsQuery};
use crate::player::lyrics::lyrics_service::LyricLine;
use crate::utilities::string_app::StringApp;

static FEAT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\s*(feat\.?|ft\.?|featuring).*$").unwrap());
static PARENS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(.*?\)").unwrap());
static BRACKETS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[.*?\]").unwrap());
static BR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<br\s*/?>").unwrap());
static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());

const HEADERS: [(&str, &str); 3] = [
    (
        "User-Agent",
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Safari/537.36",
    ),
    ("Accept-Language", "en-US,en;q=0.9"),
    (
        "Accept",
        "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
    ),
];

pub struct GeniusProvider;

impl GeniusProvider {
    const SEARCH_BASE: &str = "https://genius.com/api/search/song";

    async fn fetch_lines(
        query: &LyricsQuery,
        session: &Session,
    ) -> Result<Vec<LyricLine>, LyricsError> {
        // A network error is passed on, so being offline is not taken for "no lyrics".
        let mut network_error = None;
        for title in Self::title_variants(&query.title) {
            match Self::fetch_once(&query.artist, &title, session).await {
                Ok(lines) if !lines.is_empty() => return Ok(lines),
                Ok(_) => {}
                Err(error) if error.is_answer() => {}
                Err(error) => network_error = Some(error),
            }
        }
        Err(network_error.unwrap_or(LyricsError::NotFound))
    }

    // Search + scrape.

    async fn fetch_once(
        artist: &str,
        title: &str,
        session: &Session,
    ) -> Result<Vec<LyricLine>, LyricsError> {
        let q = format!("{artist} {title}");
        let request = LyricsHTTP::request(
            Self::SEARCH_BASE,
            &[("per_page", "20"), ("q", &q)],
            &HEADERS,
        )?;
        let json = LyricsHTTP::get_json(request, session).await?;
        let sections = json
            .get("response")
            .and_then(|r| r.get("sections"))
            .and_then(Value::as_array)
            .ok_or(LyricsError::DecodingFailed)?;
        let url = sections
            .iter()
            .filter_map(|s| s.get("hits").and_then(Value::as_array))
            .flatten()
            .next()
            .ok_or(LyricsError::NotFound)?
            .get("result")
            .and_then(|r| r.get("url"))
            .and_then(Value::as_str)
            .ok_or(LyricsError::DecodingFailed)?;
        Self::fetch_lyrics_page(url, session).await
    }

    async fn fetch_lyrics_page(
        url: &str,
        session: &Session,
    ) -> Result<Vec<LyricLine>, LyricsError> {
        let data = LyricsHTTP::get(LyricsHTTP::request(url, &[], &HEADERS)?, session).await?;
        let html = String::from_utf8(data).map_err(|_| LyricsError::DecodingFailed)?;
        let containers = Self::extract_lyrics_containers(&html);
        if containers.is_empty() {
            return Err(LyricsError::NotFound);
        }
        let lines = LyricsText::plain_lines(&Self::html_to_text(&containers.join("<br>")));
        if lines.is_empty() {
            return Err(LyricsError::NotFound);
        }
        Ok(lines)
    }

    // Title variants.

    fn title_variants(title: &str) -> Vec<String> {
        let mut variants: Vec<String> = Vec::new();
        let candidates = [
            title.to_string(),
            // Strip parenthetical / bracketed extra info: (feat. X), [Remastered], etc.
            // Swift's pattern `\(.*?)` does not compile, so Swift strips only the brackets.
            BRACKETS
                .replace_all(&PARENS.replace_all(title, ""), "")
                .into_owned(),
            // Strip trailing "feat./ft./featuring" clauses.
            FEAT.replace_all(title, "").into_owned(),
        ];
        for value in candidates {
            let v = value.trim().to_string();
            if !v.is_empty() && !variants.contains(&v) {
                variants.push(v);
            }
        }
        variants
    }

    // HTML extraction.

    /// The inner HTML of each `data-lyrics-container="true"` element, matching nested `<div>`s.
    /// Without the page's header in the first one (contributors, title and
    /// description), which can't be selected. Swift keeps it.
    fn extract_lyrics_containers(html: &str) -> Vec<String> {
        const MARKER: &str = "data-lyrics-container=\"true\"";
        let mut results = Vec::new();
        let mut scan = 0;
        while let Some(found) = html[scan..].find(MARKER) {
            let after_marker = scan + found + MARKER.len();
            // Find the closing '>' of the opening tag.
            let Some(tag_close) = html[after_marker..].find('>') else {
                break;
            };
            let (text, end) = ContainerReader::read(html, after_marker + tag_close + 1);
            results.extend(text);
            scan = end;
        }
        results
    }

    /// Converts a fragment of Genius lyrics HTML into plain text.
    fn html_to_text(html: &str) -> String {
        let s = BR.replace_all(html, "\n").replace("</p>", "\n");
        TAG.replace_all(&s, "").decoding_html_entities()
    }
}

/// Reads one lyrics container, matching nested `<div>`s, without the header.
struct ContainerReader<'a> {
    html: &'a str,
    depth: usize,
    text: String,
    /// Where the text to keep starts, and how deep the header is.
    start: usize,
    header: Option<usize>,
}

impl<'a> ContainerReader<'a> {
    const HEADER: &'static str = "data-exclude-from-selection=\"true\"";

    /// The container's text from `inner_start` (`None` when it never closes),
    /// and where reading stopped.
    fn read(html: &'a str, inner_start: usize) -> (Option<String>, usize) {
        let mut reader = Self {
            html,
            depth: 1,
            text: String::new(),
            start: inner_start,
            header: None,
        };
        let mut pos = inner_start;
        while pos < html.len() && reader.depth > 0 {
            let rest = &html[pos..];
            pos = if rest.starts_with("<div") {
                let Some(next) = reader.open_div(pos) else {
                    break;
                };
                next
            } else if rest.starts_with("</div>") {
                reader.close_div(pos)
            } else {
                pos + rest.chars().next().map_or(1, char::len_utf8)
            };
        }
        ((reader.depth == 0).then_some(reader.text), pos)
    }

    /// The `<div` at `pos`; returns where its tag ends.
    fn open_div(&mut self, pos: usize) -> Option<usize> {
        self.depth += 1;
        let rest = &self.html[pos..];
        let gt = rest.find('>')?;
        if self.header.is_none() && rest[..gt].contains(Self::HEADER) {
            self.header = Some(self.depth);
            self.text.push_str(&self.html[self.start..pos]);
        }
        Some(pos + gt + 1)
    }

    /// The `</div>` at `pos`; returns where it ends.
    fn close_div(&mut self, pos: usize) -> usize {
        if self.header == Some(self.depth) {
            self.header = None;
            self.start = pos + "</div>".len();
        }
        self.depth -= 1;
        // Swift's slice also keeps "</div" of the closing tag.
        if self.depth == 0 {
            self.text.push_str(&self.html[self.start..pos]);
        }
        pos + "</div>".len()
    }
}

impl LyricsProvider for GeniusProvider {
    fn id(&self) -> &'static str {
        "genius"
    }

    fn name(&self) -> &'static str {
        "Genius"
    }

    fn fetch<'a>(&'a self, query: &'a LyricsQuery, session: &'a Session) -> LyricsFuture<'a> {
        Box::pin(Self::fetch_lines(query, session))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pages_header_is_not_lyrics() {
        let page = r#"<div data-lyrics-container="true" class="a"><div data-exclude-from-selection="true" class="b"><div>3 Contributors</div><h2>Good Dog Lyrics</h2></div>[Verse]<br/>Who is a <div class="c">good</div> dog</div><div>Ad</div><div data-lyrics-container="true">You are</div>"#;
        let found = GeniusProvider::extract_lyrics_containers(page);
        assert_eq!(
            found,
            [
                r#"[Verse]<br/>Who is a <div class="c">good</div> dog"#,
                "You are"
            ]
        );
    }
}
