//! The pages (Home is in `home.rs`, Search in `search.rs`): Explore, album, artist, playlist, podcast, mood, Library, Liked Songs, My Top 100.

use std::sync::Arc;

use crate::design::focus::button;
use iced::font::Weight;
use iced::widget::{Space, column, container, row, text, text_input};
use iced::{Alignment, Background, Border, Color, Element, Length};
use trop::activity::activity_store::ActivityItem;
use trop::data::database_service::{LibrarySongSort, TopPeriod};
use trop::detail::detail_models::{
    AlbumDetailInfo, ArtistDetailInfo, PlaylistDetailInfo, PodcastDetailInfo,
};
use trop::explore::mood_card::{MoodFamily, MoodFamilyEntry};
use trop::network::models::home_page::{ExploreSection, ExploreSectionKind, MoodItem};
use trop::network::models::yt_item::{SongItem, YTArtist, YTItem};
use trop::player::episode_playback_store::EpisodePlaybackStore;

use crate::collections::{self, Caps, Ctx};
use crate::playlist_edit;
use crate::services::SongOrder;
use crate::ui::{self, Covers, Shelf};
use crate::{Message, Route, theme, tiles};

/// Explore feed, or a mood's page: shelves of rows and cards, mood chips.
#[allow(clippy::too_many_arguments)]
pub fn explore<'a>(
    covers: &'a Covers,
    sections: &'a [ExploreSection],
    playing: Option<&str>,
    likes: ui::Likes<'a>,
    family: Option<&str>,
    lead: Option<Element<'a, Message>>,
    hide_videos: bool,
    mut new_releases: Option<(u64, Element<'a, Message>)>,
) -> Element<'a, Message> {
    let shelves = sections
        .iter()
        .filter(|section| !section.items.is_empty())
        .map(|section| match section.kind {
            _ if let Some((_, shelf)) = new_releases.take_if(|(id, _)| *id == section.id) => shelf,
            kind => {
                let shape = if kind == ExploreSectionKind::Rows && section.items.iter().all(is_song)
                {
                    Shelf::Rows
                } else if !hide_videos && YTItem::are_all_videos(&section.items) {
                    Shelf::Videos
                } else {
                    Shelf::Cards
                };
                // Swift `openItem`: a song here plays with its radio.
                let no_songs = Arc::default();
                ui::shelf(
                    covers,
                    &section.title,
                    &section.items,
                    shape,
                    &no_songs,
                    playing,
                    likes,
                )
            }
        });
    let genres = family.map(|family| family_genres(sections, family));
    ui::scroll_page(lead.into_iter().chain(genres).chain(shelves).collect())
}

/// The moods and genres among `sections`.
fn all_moods(sections: &[ExploreSection]) -> impl Iterator<Item = &MoodItem> {
    sections
        .iter()
        .filter(|section| section.kind == ExploreSectionKind::Moods)
        .flat_map(|section| &section.moods)
}

/// Swift `FilterChipBar` of `MoodFamily.entries`, in the top bar: a family
/// with several genres is one chip, and the chosen family's genres show as
/// cards on the page. A single genre opens its page; `mood` is the one open,
/// and its chip goes back.
pub fn genre_chips<'a>(
    sections: &[ExploreSection],
    family: Option<&str>,
    mood: Option<&MoodItem>,
) -> Vec<Element<'a, Message>> {
    let all: Vec<MoodItem> = all_moods(sections).cloned().collect();
    let family = match mood {
        Some(mood) => MoodFamily::family(&mood.title),
        None => family,
    };
    MoodFamily::entries(&all)
        .into_iter()
        .map(|entry| match entry {
            MoodFamilyEntry::Group { family: name, .. } => {
                let chosen = family == Some(name.as_str());
                let message = if mood.is_some() {
                    Message::ExplorePath(name.clone())
                } else {
                    Message::ExploreFamily((!chosen).then(|| name.clone()))
                };
                ui::chip(name, chosen, message)
            }
            MoodFamilyEntry::Mood(entry) => {
                let chosen = mood == Some(&entry);
                let message = if chosen {
                    Message::Tab(Route::Explore)
                } else {
                    Message::OpenMood(entry.clone())
                };
                ui::chip(entry.title, chosen, message)
            }
        })
        .collect()
}

/// The chosen family's genres, as cards.
fn family_genres<'a>(sections: &[ExploreSection], family: &str) -> Element<'a, Message> {
    let genres = all_moods(sections)
        .filter(|mood| MoodFamily::family(&mood.title) == Some(family))
        .cloned()
        .collect();
    moods(format!("{family} sub-genres"), genres)
}

/// Every family of genres and every single genre as a coloured card.
pub(crate) fn genre_cards<'a>(sections: &[ExploreSection]) -> Vec<tiles::Card<'a>> {
    let all: Vec<MoodItem> = all_moods(sections).cloned().collect();
    MoodFamily::entries(&all)
        .into_iter()
        .map(|entry| {
            let (title, color, message) = match entry {
                MoodFamilyEntry::Group { family, members } => (
                    family.clone(),
                    members.iter().find_map(|mood| mood.color),
                    Message::ExplorePath(family),
                ),
                MoodFamilyEntry::Mood(mood) => {
                    (mood.title.clone(), mood.color, Message::OpenMood(mood))
                }
            };
            tiles::Card {
                title,
                detail: String::new(),
                color: color.map_or_else(theme::accent, |rgb| {
                    let [_, r, g, b] = rgb.to_be_bytes();
                    Color::from_rgb8(r, g, b)
                }),
                cover: None,
                message,
            }
        })
        .collect()
}

/// "Pop › Brazilian Pop ✕" on a sub-genre's page: the family chip and the ✕ both
/// go back to all of Pop. `None` for a genre that is not in a family, or is the family.
pub fn mood_path<'a>(mood: &MoodItem) -> Option<Element<'a, Message>> {
    let family =
        MoodFamily::family(&mood.title).filter(|f| !f.eq_ignore_ascii_case(&mood.title))?;
    let pill = |label: String, shade: f32| {
        button(text(label).size(14).font(theme::weight(Weight::Medium)))
            .padding([6, 16])
            .on_press(Message::ExplorePath(family.to_owned()))
            .style(move |_, _| button::Style {
                background: Some(Background::Color(Color {
                    r: theme::accent().r * shade,
                    g: theme::accent().g * shade,
                    b: theme::accent().b * shade,
                    a: 1.0,
                })),
                border: Border::default().rounded(crate::theme::PILL),
                text_color: Color::WHITE,
                ..button::Style::default()
            })
    };
    Some(
        row![
            pill(family.to_owned(), 1.0),
            pill(format!("›  {}  ✕", mood.title), 0.7),
        ]
        .spacing(8)
        .into(),
    )
}

/// Mood chips: one line each, so every chip in a row has the same height.
fn moods<'a>(title: impl text::IntoFragment<'a>, moods: Vec<MoodItem>) -> Element<'a, Message> {
    const CHIP: f32 = 228.0;
    // Chip width minus padding, swatch and gap.
    const LABEL: f32 = CHIP - 2.0 * 14.0 - 4.0 - 12.0;
    let chips = moods.into_iter().map(|mood| {
        let color = mood
            .color
            .map(|rgb| Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8))
            .unwrap_or(theme::accent());
        let swatch = container(Space::new())
            .width(4)
            .height(22)
            .style(move |_| container::Style {
                background: Some(Background::Color(color)),
                border: Border::default().rounded(2),
                ..container::Style::default()
            });
        button(
            row![
                swatch,
                text(ui::fit(&mood.title, LABEL, 14.0))
                    .size(14)
                    .font(theme::weight(Weight::Medium))
                    .wrapping(text::Wrapping::None)
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .padding([10, 14])
        .width(CHIP)
        .on_press(Message::Navigate(Route::Mood(mood)))
        .style(|_, status| button::Style {
            background: Some(Background::Color(if status == button::Status::Hovered {
                theme::pressed()
            } else {
                theme::hover()
            })),
            border: Border::default().rounded(crate::theme::PILL),
            text_color: theme::text(),
            ..button::Style::default()
        })
        .into()
    });
    column![
        ui::section_title(title),
        iced::widget::Row::with_children(chips)
            .spacing(10)
            .wrap()
            .vertical_spacing(10),
    ]
    .spacing(14)
    .into()
}

pub fn album<'a>(
    covers: &'a Covers,
    album: &'a AlbumDetailInfo,
    songs: &Arc<Vec<SongItem>>,
    playing: Option<&str>,
    cx: Ctx<'a>,
) -> Element<'a, Message> {
    let line = [
        album.year.map(|y| y.to_string()).unwrap_or_default(),
        count(album.song_count.max(album.songs.len() as i64), "song"),
        ui::total_length(album.duration),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" • ");
    let link = collections::share_url(
        &Route::Album(album.browse_id.clone()),
        album.playlist_id.as_deref(),
    );
    let labels = [
        ("Save", crate::song_menu::icons::BOOKMARK),
        ("Saved", crate::song_menu::icons::BOOKMARK_FILL),
    ];
    let menu = collections::page_menu(cx, songs, link, labels, Some(&album.browse_id));
    let mut page = vec![ui::header_with(
        ui::cover(covers, album.thumbnail_url.as_deref(), 220.0, 14.0),
        &album.title,
        &album.artists,
        vec![line, crate::downloads::downloads::summary(songs)],
        None,
        Some(collections::header_buttons(cx, songs, menu, true, true)),
        crate::downloads::downloads::confirm(&album.browse_id, songs),
    )];
    page.extend(selectable(
        covers,
        songs,
        true,
        playing,
        cx,
        Caps::default(),
    ));
    ui::scroll_page(page)
}

pub fn playlist<'a>(
    covers: &'a Covers,
    playlist: &'a PlaylistDetailInfo,
    songs: &Arc<Vec<SongItem>>,
    playing: Option<&str>,
    edit: &'a playlist_edit::State,
    removal: Option<bool>,
    cx: Ctx<'a>,
) -> Element<'a, Message> {
    let line = [
        count(playlist.song_count.max(playlist.songs.len() as i64), "song"),
        ui::total_length(playlist.duration),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" • ");
    let author: Vec<_> = playlist
        .author_name
        .iter()
        .map(|name| YTArtist {
            name: name.clone(),
            // A shared one shows its people instead.
            id: playlist
                .author_browse_id
                .clone()
                .filter(|_| playlist.collaborators_panel_params.is_none()),
        })
        .collect();
    let description = playlist
        .description_text
        .as_deref()
        .map(|d| ui::fit(d.lines().next().unwrap_or_default(), 560.0, 14.0))
        .unwrap_or_default();
    let link = collections::share_url(&Route::Playlist(playlist.playlist_id.clone()), None);
    // No cover of its own: the first four song covers.
    let art = match playlist.thumbnail_url {
        _ if ui::is_liked(&playlist.playlist_id) => {
            ui::cover(covers, Some(crate::services::LIKED_COVER), 220.0, 14.0)
        }
        Some(_) => ui::cover(covers, playlist.thumbnail_url.as_deref(), 220.0, 14.0),
        None => collections::mosaic(covers, songs, 220.0),
    };
    let id = &playlist.playlist_id;
    let mut menu = collections::page_menu(cx, songs, link, [("", &[]); 2], Some(id));
    playlist_edit::menu_entries(&mut menu, edit, playlist, removal);
    let mut page = vec![ui::header_with(
        art,
        &playlist.title,
        &author,
        vec![
            line,
            crate::downloads::downloads::summary(songs),
            description,
        ],
        None,
        Some(collections::header_buttons(cx, songs, menu, true, true)),
        crate::downloads::downloads::confirm(id, songs),
    )];
    page.extend(playlist_edit::actions(covers, edit, playlist, removal));
    if edit.editing(&playlist.playlist_id) {
        page.push(playlist_edit::edit_tracks(
            covers, edit, playlist, songs, playing,
        ));
    } else {
        let caps = Caps {
            remove: playlist.is_editable || playlist.is_collaborative,
            delete: false,
        };
        page.extend(selectable(covers, songs, true, playing, cx, caps));
    }
    ui::scroll_page(page)
}

pub fn artist<'a>(
    covers: &'a Covers,
    artist: &'a ArtistDetailInfo,
    songs: &Arc<Vec<SongItem>>,
    related: &'a [YTItem],
    playing: Option<&str>,
    cx: Ctx<'a>,
    hide_videos: bool,
) -> Element<'a, Message> {
    let link = collections::share_url(&Route::Artist(artist.browse_id.clone()), None);
    let mut page = vec![ui::header_with(
        ui::cover(covers, artist.thumbnail_url.as_deref(), 220.0, 110.0),
        &artist.name,
        &[],
        vec![
            artist
                .subscriber_count_text
                .as_deref()
                .map(subscriber_label)
                .unwrap_or_default(),
        ],
        (!songs.is_empty()).then(|| Message::PlayQueue(songs.clone(), 0)),
        None,
        Some(collections::actions(
            cx,
            songs,
            link,
            [
                ("Subscribe", crate::song_menu::icons::PERSON_PLUS),
                ("Subscribed", crate::song_menu::icons::PERSON_CHECK),
            ],
            true,
            false,
        )),
    )];
    if !songs.is_empty() {
        page.push(
            column![
                ui::section_title("Songs"),
                tracks(covers, songs, true, playing)
            ]
            .spacing(14)
            .into(),
        );
    }
    // Its other shelves, kept as YTItems. Their only songs are the videos.
    for (title, items) in shelves(related) {
        let shape = if !hide_videos && is_song(&items[0]) {
            Shelf::Videos
        } else {
            Shelf::Cards
        };
        let songs = ui::songs_of(items);
        page.push(ui::shelf(
            covers, title, items, shape, &songs, playing, cx.likes,
        ));
    }
    page.extend(artist_about(artist));
    ui::scroll_page(page)
}

/// The artist's description under About, when YouTube has one.
fn artist_about(artist: &ArtistDetailInfo) -> Option<Element<'_, Message>> {
    let about = artist
        .description_text
        .as_deref()
        .filter(|d| !d.is_empty())?;
    Some(
        column![
            ui::section_title("About"),
            container(text(about).size(14).color(theme::secondary())).max_width(720),
        ]
        .spacing(14)
        .into(),
    )
}

/// A podcast: header, `current` (see `home::episode_card`), description, then
/// its episodes, newest first as YouTube sends them.
pub fn podcast<'a>(
    covers: &'a Covers,
    podcast: &'a PodcastDetailInfo,
    songs: &Arc<Vec<SongItem>>,
    playing: Option<&str>,
    cx: Ctx<'a>,
    positions: &EpisodePlaybackStore,
    current: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let link = collections::share_url(&Route::Podcast(podcast.browse_id.clone()), None);
    let labels = [
        ("Subscribe", crate::song_menu::icons::BOOKMARK),
        ("Subscribed", crate::song_menu::icons::BOOKMARK_FILL),
    ];
    let menu = collections::page_menu(cx, songs, link, labels, Some(&podcast.browse_id));
    let mut page = vec![ui::header_with(
        ui::cover(covers, podcast.thumbnail_url.as_deref(), 220.0, 14.0),
        &podcast.title,
        &[],
        vec![
            podcast.author.clone().unwrap_or_default(),
            count(podcast.episodes.len() as i64, "episode"),
        ],
        None,
        Some(collections::header_buttons(cx, songs, menu, false, false)),
        crate::downloads::downloads::confirm(&podcast.browse_id, songs),
    )];
    page.extend(current);
    if let Some(about) = podcast
        .description_text
        .as_deref()
        .filter(|d| !d.is_empty())
    {
        page.push(collections::description(cx.state, about));
    }
    // `songs` holds the episodes in the same order (`Detail::podcast`).
    let rows = podcast.episodes.iter().enumerate().map(|(index, episode)| {
        let subtitle = [
            episode.publish_date.clone().unwrap_or_default(),
            episode.views_text.clone().unwrap_or_default(),
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" • ");
        let is_playing = playing == Some(episode.video_id.as_str());
        let track = ui::track_row(covers, songs, index, true, is_playing, subtitle, None);
        match collections::episode_tag(positions.position(&episode.video_id), is_playing) {
            Some(label) => row![
                container(track).width(Length::Fill),
                collections::tag(label)
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into(),
            None => track,
        }
    });
    page.push(column(rows).spacing(2).into());
    ui::scroll_page(page)
}

/// The artist page's item shelves, as (title, items) slices of one list built
/// by `artist_items`: albums, singles, videos, playlists, related artists.
fn shelves(items: &[YTItem]) -> Vec<(&'static str, &[YTItem])> {
    let mut out = Vec::new();
    let mut start = 0;
    for (title, is) in [
        ("Albums", is_album as fn(&YTItem) -> bool),
        ("Singles & EPs", is_single),
        ("Videos", is_song),
        ("Playlists", |i| matches!(i, YTItem::Playlist(_))),
        ("Fans also like", |i| matches!(i, YTItem::Artist(_))),
    ] {
        let len = items[start..].iter().take_while(|item| is(item)).count();
        if len > 0 {
            out.push((title, &items[start..start + len]));
        }
        start += len;
    }
    out
}

fn is_album(item: &YTItem) -> bool {
    matches!(item, YTItem::Album(album) if !album.browse_id.is_empty() && album.playlist_id.as_deref() != Some("single"))
}

fn is_single(item: &YTItem) -> bool {
    matches!(item, YTItem::Album(album) if album.playlist_id.as_deref() == Some("single"))
}

pub fn is_song(item: &YTItem) -> bool {
    matches!(item, YTItem::Song(_))
}

/// The artist's shelves flattened in `shelves` order. Singles are marked with
/// a `playlist_id` of "single" so the two album shelves stay apart.
pub fn artist_items(artist: &ArtistDetailInfo) -> Vec<YTItem> {
    let mut items: Vec<YTItem> = artist.albums.iter().cloned().map(YTItem::Album).collect();
    items.extend(artist.singles.iter().cloned().map(|mut single| {
        single.playlist_id = Some("single".to_owned());
        YTItem::Album(single)
    }));
    items.extend(artist.videos.iter().cloned().map(YTItem::Song));
    items.extend(artist.playlists.iter().cloned().map(YTItem::Playlist));
    items.extend(artist.related_artists.iter().cloned().map(YTItem::Artist));
    items
}

fn tracks<'a>(
    covers: &'a Covers,
    songs: &Arc<Vec<SongItem>>,
    show_cover: bool,
    playing: Option<&str>,
) -> Element<'a, Message> {
    // ponytail: builds every row; a 5,000-song playlist should move to
    // virtual_list once the header can scroll with it.
    column((0..songs.len()).map(|index| {
        let is_playing = playing == Some(songs[index].video_id.as_str());
        let subtitle = ui::artists(&songs[index].artists);
        ui::track_row(covers, songs, index, show_cover, is_playing, subtitle, None)
    }))
    .spacing(2)
    .into()
}

/// The song list; in select mode a bar of bulk actions and rows that tick.
fn selectable<'a>(
    covers: &'a Covers,
    songs: &Arc<Vec<SongItem>>,
    show_cover: bool,
    playing: Option<&str>,
    cx: Ctx<'a>,
    caps: Caps,
) -> Vec<Element<'a, Message>> {
    if cx.state.on_page() {
        vec![
            collections::bulk_bar(cx, songs, caps),
            collections::pick_rows(covers, songs, cx.state),
        ]
    } else {
        vec![tracks(covers, songs, show_cover, playing)]
    }
}

/// Swift `ArtistDetailView.subscriberLabel`: "63.5M" becomes "63.5M subscribers".
pub(crate) fn subscriber_label(count: &str) -> String {
    if count.is_empty() || count.to_lowercase().contains("subscriber") {
        count.to_owned()
    } else {
        format!("{count} subscribers")
    }
}

pub(crate) fn count(n: i64, noun: &str) -> String {
    match n {
        0 => String::new(),
        1 => format!("1 {noun}"),
        n => format!("{n} {noun}s"),
    }
}

/// Library while signed out: Google sign-in, and the cookie paste under it.
pub fn sign_in<'a>(
    signing_in: bool,
    cookie_header: &'a str,
    error: Option<&'a str>,
) -> Element<'a, Message> {
    let mut prompt = column![
        text("Sign in to see your library")
            .size(28)
            .font(theme::weight(Weight::Bold)),
        text(
            "Your playlists, albums, artists and liked songs come from your YouTube Music account."
        )
        .size(15)
        .color(theme::secondary())
        .width(Length::Fill)
        .align_x(Alignment::Center),
        Space::new().height(12),
        ui::accent_button(
            if signing_in {
                "Finish in the Google window"
            } else {
                "Sign in with Google"
            },
            None,
            (!signing_in).then_some(Message::SignIn),
        ),
    ]
    .spacing(8)
    .align_x(Alignment::Center)
    .max_width(520);
    if let Some(error) = error {
        prompt = prompt.push(text(error).size(13).color(theme::readable(theme::CLOSE)));
    }
    let paste = row![
        text_input("Cookie header", cookie_header)
            .secure(true)
            .on_input(Message::CookieInput)
            .on_submit(Message::ImportCookies)
            .size(14)
            .padding([10, 14])
            .style(ui::field_style),
        ui::pill_button("Use cookies", Message::ImportCookies),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    ui::centered(
        prompt
            .push(Space::new().height(28))
            .push(
                text("Or paste the Cookie header of a signed-in music.youtube.com tab.")
                    .size(13)
                    .color(theme::secondary()),
            )
            .push(paste),
    )
}

/// Library's filter chips: one section alone instead of all four.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibraryFilter {
    Playlists,
    Albums,
    Artists,
    Podcasts,
}

impl LibraryFilter {
    pub const ALL: [(LibraryFilter, &'static str); 4] = [
        (LibraryFilter::Playlists, "Playlists"),
        (LibraryFilter::Albums, "Albums"),
        (LibraryFilter::Artists, "Artists"),
        (LibraryFilter::Podcasts, "Podcasts"),
    ];
}

/// Liked Songs or My Top 100, from the database, or similar songs.
pub fn songs<'a>(
    covers: &'a Covers,
    route: &Route,
    songs: &Arc<Vec<SongItem>>,
    playing: Option<&str>,
    order: SongOrder,
    cx: Ctx<'a>,
) -> Element<'a, Message> {
    let title = own_list_title(route).unwrap_or("Similar Songs");
    let empty = match route {
        Route::LikedSongs => "Songs you like show up here.",
        Route::Uploads => "Music files you upload to YouTube Music show up here.",
        Route::Similar(_) => "No similar tracks. Try again later.",
        _ => "The songs you play most show up here.",
    };
    let line = songs_line(songs);
    // Swift shows Similar Songs in a sheet without them.
    let is_saved = !matches!(route, Route::Similar(_));
    let key = route.key().filter(|_| is_saved);
    let menu = match &key {
        Some(key) => collections::page_menu(cx, songs, None, [("", &[]); 2], Some(key)),
        None => Default::default(),
    };
    let mut page = vec![ui::header_with(
        ui::cover(
            covers,
            match route {
                Route::LikedSongs => Some(crate::services::LIKED_COVER),
                _ => songs.first().and_then(|song| song.thumbnail_url.as_deref()),
            },
            ui::HEADER_COVER,
            14.0,
        ),
        title,
        &[],
        vec![
            line,
            key.as_ref()
                .map(|_| crate::downloads::downloads::summary(songs))
                .unwrap_or_default(),
        ],
        None,
        Some(collections::header_buttons(
            cx, songs, menu, is_saved, is_saved,
        )),
        key.and_then(|key| crate::downloads::downloads::confirm(&key, songs)),
    )];
    if *route == Route::Uploads {
        page.extend(crate::downloads::downloads::upload_controls());
    }
    if is_saved {
        page.push(order_chips(route, order));
    }
    if songs.is_empty() {
        page.push(text(empty).size(15).color(theme::secondary()).into());
    } else if is_saved {
        page.extend(selectable(
            covers,
            songs,
            true,
            playing,
            cx,
            Caps::default(),
        ));
    } else {
        page.push(tracks(covers, songs, true, playing));
    }
    ui::scroll_page(page)
}

/// The title of the app's own lists of songs that look like a playlist.
pub fn own_list_title(route: &Route) -> Option<&'static str> {
    match route {
        Route::LikedSongs => Some("Liked Songs"),
        Route::TopSongs => Some("My Top 100"),
        Route::Uploads => Some("Uploaded Songs"),
        Route::Downloads => Some("Downloads"),
        _ => None,
    }
}

/// The song count and total length, joined.
fn songs_line(songs: &[SongItem]) -> String {
    let length: i64 = songs.iter().map(|song| song.duration).sum();
    [count(songs.len() as i64, "song"), ui::total_length(length)]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" • ")
}

/// Liked Songs' and Uploaded Songs' sort chips, or My Top 100's period chips.
fn order_chips<'a>(route: &Route, order: SongOrder) -> Element<'a, Message> {
    let chips: Vec<Element<'a, Message>> = if *route != Route::TopSongs {
        let chip = |sort: LibrarySongSort| {
            let picked = SongOrder { sort, ..order };
            ui::chip(
                sort.display_name(),
                sort == order.sort,
                Message::SongOrder(picked),
            )
        };
        LibrarySongSort::ALL.map(chip).into()
    } else {
        let chip = |period: TopPeriod| {
            let picked = SongOrder { period, ..order };
            ui::chip(
                period.display_name(),
                period == order.period,
                Message::SongOrder(picked),
            )
        };
        TopPeriod::ALL.map(chip).into()
    };
    iced::widget::Row::from_vec(chips).spacing(8).into()
}

/// Swift `ActivityView`: new releases from followed artists, newest first.
/// A dot marks the ones that are new on this visit.
pub fn activity<'a>(
    covers: &'a Covers,
    feeds: &'a crate::feeds::Feeds,
    items: &'a [ActivityItem],
) -> Element<'a, Message> {
    column(items.iter().map(|item| {
        let mut lines = column![
            text(&item.message)
                .size(14)
                .font(theme::weight(Weight::Medium))
        ]
        .spacing(2)
        .width(Length::Fill);
        if let Some(time) = &item.time {
            lines = lines.push(text(time).size(13).color(theme::secondary()));
        }
        let dot = feeds.is_new(&item.id).then(|| {
            container(Space::new())
                .width(10)
                .height(10)
                .style(|_| crate::dock::fill(theme::accent(), 5.0))
        });
        let content = row![
            ui::cover(
                covers,
                item.thumbnail.as_deref(),
                ui::ROW_COVER,
                ui::ROW_RADIUS
            ),
            lines,
        ]
        .push(dot)
        .spacing(14)
        .align_y(Alignment::Center);
        let open = item
            .album_id
            .clone()
            .map(|album| Message::Feeds(crate::feeds::Msg::Open(item.id.clone(), album)));
        ui::clickable(container(content).padding([6, 8]), open, 0.0)
    }))
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_sub_genre_has_a_path() {
        let mood = |title: &str| MoodItem::new(title, None, None);
        assert!(mood_path(&mood("Brazilian Pop")).is_some());
        assert!(mood_path(&mood("Pop")).is_none());
        assert!(mood_path(&mood("Chill")).is_none());
    }
}
