use std::collections::HashSet;

use serde_json::Value;
use swiftytube::formatting::duration_format::DurationFormat;
use swiftytube::networking::inner_tube_decode::{
    InnerTubeDecode, JsonDict, as_dict, as_dict_list, as_string,
};
use swiftytube::networking::inner_tube_json::InnerTubeJSON;
use swiftytube::streaming::video_availability::VideoAvailability;

use crate::networking::models::yt_item::{
    AlbumItem, ArtistItem, PlaylistItem, PodcastItem, SongItem, YTArtist, YTItem,
};
use crate::utilities::video_match::{Track, VideoMatch};

#[derive(Clone, Debug, PartialEq)]
pub struct SearchSection {
    /// Each title is listed once, so it's also Swift's `id`.
    pub title: String,
    pub items: Vec<YTItem>,
    /// The top result card's subtitle after its kind word, such as
    /// "12.3M monthly audience" for an artist.
    pub subtitle: Option<String>,
}

impl SearchSection {
    pub fn new(title: impl Into<String>, items: Vec<YTItem>, subtitle: Option<String>) -> Self {
        Self {
            title: title.into(),
            items,
            subtitle,
        }
    }
}

/// Shelves the app can't play or open; their results are dropped.
const UNSUPPORTED_SECTIONS: &[&str] = &["Episodes"];

pub const TOP_RESULT_TITLE: &str = "Top result";
pub const VIDEOS_TITLE: &str = "Videos";

const SECTION_ORDER: &[&str] = &[
    TOP_RESULT_TITLE,
    "Songs",
    VIDEOS_TITLE,
    "Albums",
    "Artists",
    "Playlists",
    "Podcasts",
    "Profiles",
];

pub(super) fn responsive_items(contents: Option<&Value>) -> Vec<YTItem> {
    as_dict_list(contents)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|dict| as_dict(dict.get("musicResponsiveListItemRenderer")))
        .filter_map(YTItem::from_responsive_list_item)
        .collect()
}

pub struct SearchParser;

impl SearchParser {
    pub fn parse_search_results(json: &JsonDict) -> Vec<SearchSection> {
        let Some(contents) = as_dict(json.get("contents")) else {
            return Vec::new();
        };
        let Some(section_list) = Self::section_list(contents) else {
            return Vec::new();
        };

        let mut all_sections = Vec::new();
        for section in section_list {
            // MARK: Top result
            if let Some(card_shelf) = as_dict(section.get("musicCardShelfRenderer")) {
                all_sections.extend(Self::top_result_section(card_shelf));
            }

            // MARK: Shelf
            if let Some(shelf) = as_dict(section.get("musicShelfRenderer")) {
                let items = responsive_items(shelf.get("contents"));
                if items.is_empty() {
                    continue;
                }
                match Self::runs_text(shelf.get("title")) {
                    Some(title) => all_sections.push(SearchSection::new(title, items, None)),
                    None => all_sections.extend(Self::group_items_by_type(items)),
                }
            }

            // MARK: Fallback section
            if let Some(item_section) = as_dict(section.get("itemSectionRenderer")) {
                let items = responsive_items(item_section.get("contents"));
                all_sections.extend(Self::group_items_by_type(items));
            }
        }

        all_sections.retain(|s| !UNSUPPORTED_SECTIONS.contains(&s.title.as_str()));
        Self::merged_in_order(Self::moving_videos(all_sections))
    }

    /// The result sections: those of the first tab, or of the bare section list.
    fn section_list(contents: &JsonDict) -> Option<Vec<&JsonDict>> {
        let tabbed = InnerTubeDecode::array(&["tabbedSearchResultsRenderer", "tabs"], contents)
            .and_then(|tabs| tabs.first().copied())
            .and_then(|tab| {
                InnerTubeDecode::dict(&["tabRenderer", "content", "sectionListRenderer"], tab)
            });
        match tabbed {
            Some(tabbed) => as_dict_list(tabbed.get("contents")),
            None => as_dict(contents.get("sectionListRenderer"))
                .and_then(|slr| as_dict_list(slr.get("contents"))),
        }
    }

    /// The top result card and the rows under it; None when it has neither.
    fn top_result_section(card_shelf: &JsonDict) -> Option<SearchSection> {
        let basic_header =
            InnerTubeDecode::dict(&["header", "musicCardShelfHeaderBasicRenderer"], card_shelf);
        let title =
            Self::runs_text(basic_header.and_then(|h| h.get("title"))).unwrap_or(TOP_RESULT_TITLE);
        let mut items: Vec<YTItem> = Vec::new();
        items.extend(Self::parse_top_result(card_shelf));
        // The songs under an artist card leave their own artist out
        // ("Song • 1:36"): they are that artist's.
        let owner = match items.first() {
            Some(YTItem::Artist(artist)) => Some(YTArtist {
                name: artist.name.clone(),
                id: Some(artist.browse_id.clone()),
            }),
            _ => None,
        };
        for mut item in responsive_items(card_shelf.get("contents")) {
            if let (YTItem::Song(song), Some(owner)) = (&mut item, &owner)
                && song.artists.is_empty()
            {
                song.artists.push(owner.clone());
            }
            if items.first().is_none_or(|first| first.id() != item.id()) {
                items.push(item);
            }
        }
        (!items.is_empty())
            .then(|| SearchSection::new(title, items, Self::top_result_detail(card_shelf)))
    }

    /// Sections with the same title merged into one, in the fixed order.
    fn merged_in_order(sections: Vec<SearchSection>) -> Vec<SearchSection> {
        // Swift groups through a Dictionary (unordered) and then sorts by the
        // fixed order; titles outside it keep first-seen order here.
        let mut grouped: Vec<(String, Vec<SearchSection>)> = Vec::new();
        for section in sections {
            match grouped
                .iter_mut()
                .find(|(title, _)| *title == section.title)
            {
                Some((_, group)) => group.push(section),
                None => grouped.push((section.title.clone(), vec![section])),
            }
        }
        let mut merged: Vec<SearchSection> = grouped
            .into_iter()
            .map(|(title, group)| {
                let subtitle = group[0].subtitle.clone();
                let items = group.into_iter().flat_map(|s| s.items).collect();
                SearchSection::new(title, items, subtitle)
            })
            .collect();
        // Stable sort: ties keep first-seen order.
        merged.sort_by_key(|s| {
            SECTION_ORDER
                .iter()
                .position(|t| *t == s.title)
                .unwrap_or(999)
        });
        merged
    }

    /// Moves the videos to their own section, once each. A video that is the
    /// top result also stays there, unless its song is in the results.
    pub fn moving_videos(sections: Vec<SearchSection>) -> Vec<SearchSection> {
        let songs: Vec<Track> = sections
            .iter()
            .flat_map(|section| &section.items)
            .filter_map(|item| match item {
                YTItem::Song(song) if !song.is_music_video() => Some(song.match_track()),
                _ => None,
            })
            .collect();
        let mut videos: Vec<YTItem> = Vec::new();
        let mut seen = HashSet::new();
        let mut others = Vec::new();
        for mut section in sections {
            let top = (section.title == TOP_RESULT_TITLE)
                .then(|| section.items.first().map(|item| item.id().to_owned()))
                .flatten();
            section.items.retain(|item| {
                let YTItem::Song(video) = item else {
                    return true;
                };
                if !video.is_music_video() {
                    return true;
                }
                if seen.insert(video.video_id.clone()) {
                    videos.push(item.clone());
                }
                let track = video.match_track();
                top.as_deref() == Some(item.id())
                    && !songs
                        .iter()
                        .any(|song| VideoMatch::is_same_song(song, &track))
            });
            if !section.items.is_empty() {
                others.push(section);
            }
        }
        if !videos.is_empty() {
            others.push(SearchSection::new(VIDEOS_TITLE, videos, None));
        }
        others
    }

    // MARK: - Private

    fn group_items_by_type(items: Vec<YTItem>) -> Vec<SearchSection> {
        const NAMES: [&str; 5] = ["Songs", "Albums", "Artists", "Playlists", "Podcasts"];
        let mut groups: Vec<Vec<YTItem>> = vec![Vec::new(); NAMES.len()];
        for item in items {
            let key = match &item {
                YTItem::Song(_) => 0,
                YTItem::Album(_) => 1,
                YTItem::Artist(_) => 2,
                YTItem::Playlist(_) => 3,
                YTItem::Podcast(_) => 4,
                YTItem::Episode(_) => continue, // "Episodes"
            };
            groups[key].push(item);
        }
        NAMES
            .iter()
            .zip(groups)
            .filter(|(_, items)| !items.is_empty())
            .map(|(name, items)| SearchSection::new(*name, items, None))
            .collect()
    }

    fn parse_top_result(card_shelf: &JsonDict) -> Option<YTItem> {
        let nav = as_dict(card_shelf.get("onTap"))
            .or_else(|| as_dict(card_shelf.get("navigationEndpoint")));
        let title = Self::runs_text(card_shelf.get("title"))
            .unwrap_or("Unknown")
            .to_string();
        let thumbnail_url = InnerTubeJSON::music_thumbnail_url(card_shelf);

        let watch = nav.and_then(|n| as_dict(n.get("watchEndpoint")));
        if let Some(video_id) = as_string(watch.and_then(|w| w.get("videoId"))) {
            // Subtitle runs: "Song"/"Video" • artists • album • stats • duration.
            let song = SongItem::from_two_row_item(
                card_shelf,
                video_id.to_string(),
                DurationFormat::parse_renderer_duration(card_shelf),
                as_string(watch.and_then(|w| w.get("playlistId"))).map(str::to_string),
            );
            let endpoint = nav.cloned().unwrap_or_default();
            let row = JsonDict::from_iter([("navigationEndpoint".to_owned(), endpoint.into())]);
            return Some(YTItem::Song(SongItem {
                title,
                thumbnail_url,
                music_video_type: VideoAvailability::row_music_video_type(&row),
                ..song
            }));
        }

        let browse = nav.and_then(|n| as_dict(n.get("browseEndpoint")))?;
        let card = TopCard {
            browse_id: as_string(browse.get("browseId"))?.to_string(),
            title,
            thumbnail_url,
        };
        let page_type = InnerTubeDecode::string(
            &[
                "browseEndpointContextSupportedConfigs",
                "browseEndpointContextMusicConfig",
                "pageType",
            ],
            browse,
        );
        match page_type {
            Some("MUSIC_PAGE_TYPE_ALBUM" | "MUSIC_PAGE_TYPE_AUDIOBOOK") => Some(card.album()),
            Some("MUSIC_PAGE_TYPE_ARTIST" | "MUSIC_PAGE_TYPE_USER_CHANNEL") => Some(card.artist()),
            Some("MUSIC_PAGE_TYPE_PLAYLIST") => Some(card.playlist()),
            Some("MUSIC_PAGE_TYPE_PODCAST_SHOW_DETAIL_PAGE") => Some(card.podcast()),
            _ => card.by_browse_id(),
        }
    }

    /// The card's subtitle runs ("Artist", " • ", "12.3M monthly audience")
    /// without the leading kind word and the separators.
    fn top_result_detail(card_shelf: &JsonDict) -> Option<String> {
        let runs = InnerTubeDecode::array(&["subtitle", "runs"], card_shelf).unwrap_or_default();
        let details: Vec<&str> = runs
            .iter()
            .skip(1)
            .filter_map(|r| as_string(r.get("text")))
            .filter(|t| t.trim() != "•")
            .collect();
        (!details.is_empty()).then(|| details.join(" • "))
    }

    /// First run's text, not the joined runs.
    fn runs_text(value: Option<&Value>) -> Option<&str> {
        let runs = as_dict_list(as_dict(value)?.get("runs"))?;
        as_string(runs.first()?.get("text"))
    }
}

/// What the top result card opens: its page, its title and its cover.
struct TopCard {
    browse_id: String,
    title: String,
    thumbnail_url: Option<String>,
}

impl TopCard {
    /// The card as an album with only these fields.
    fn album(self) -> YTItem {
        YTItem::Album(AlbumItem {
            browse_id: self.browse_id,
            title: self.title,
            thumbnail_url: self.thumbnail_url,
            ..AlbumItem::default()
        })
    }

    /// The card as an artist.
    fn artist(self) -> YTItem {
        YTItem::Artist(ArtistItem {
            browse_id: self.browse_id,
            name: self.title,
            thumbnail_url: self.thumbnail_url,
            is_subscribed: false,
        })
    }

    /// The card as a playlist, its id without the "VL" prefix.
    fn playlist(self) -> YTItem {
        YTItem::Playlist(PlaylistItem {
            id: self
                .browse_id
                .strip_prefix("VL")
                .unwrap_or(&self.browse_id)
                .to_string(),
            title: self.title,
            thumbnail_url: self.thumbnail_url,
            ..PlaylistItem::default()
        })
    }

    /// The card as a podcast show.
    fn podcast(self) -> YTItem {
        YTItem::Podcast(PodcastItem {
            browse_id: self.browse_id,
            title: self.title,
            author: None,
            thumbnail_url: self.thumbnail_url,
        })
    }

    /// A card without a known page type, told apart by its browse id prefix.
    fn by_browse_id(self) -> Option<YTItem> {
        let id = self.browse_id.as_str();
        if id.starts_with("VL") {
            Some(self.playlist())
        } else if id.starts_with("UC") || id.starts_with("MPCH") {
            Some(self.artist())
        } else if id.starts_with("MPREb_") {
            Some(self.album())
        } else {
            None
        }
    }
}
