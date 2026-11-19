//! The frame around every page: the sidebar with the library, the top bar
//! with search and the account, and the page's title.

use std::sync::Arc;

use iced::font::Weight;
use iced::gradient::Linear;
use iced::widget::{
    Space, button, column, container, mouse_area, opaque, row, scrollable, stack, svg, text,
    text_input,
};
use iced::{Alignment, Background, Border, Color, Element, Gradient, Length, Padding, Radians};
use trop::networking::models::yt_item::YTItem;

use crate::pages::LibraryFilter;
use crate::{App, Load, Message, Route, Session, search, theme, title_bar, ui};

/// Id of the sidebar's library list.
const LIBRARY_SCROLL: &str = "sidebar-library";
/// Widest the search field in the top bar gets.
const SEARCH_WIDTH: f32 = 440.0;
/// Width of the profile popup.
const PROFILE_WIDTH: f32 = 440.0;

impl Route {
    /// The title the shell shows over a top-level page. Pages with a header
    /// of their own (album, artist, playlist…) have none.
    pub fn title(&self) -> Option<&'static str> {
        match self {
            Route::Home => Some("Home"),
            Route::Explore => Some("Explore"),
            Route::Library => Some("Library"),
            Route::Search => Some("Search"),
            Route::History => Some("History"),
            Route::Activity => Some("New Releases"),
            Route::Settings => Some("Settings"),
            Route::Equalizer => Some("Equalizer"),
            _ => None,
        }
    }
}

impl App {
    /// The sidebar: Home and Explore, then the library, then Settings.
    /// Folded, it keeps the icons and the covers.
    pub(crate) fn sidebar(&self) -> Element<'_, Message> {
        let folded = self.defaults.sidebar_folded;
        let root = &self.stack[0].route;
        let nav = |glyph, label, route: Route| {
            nav_item(glyph, label, *root == route, folded, Message::Tab(route))
        };
        let fold = icon_button(
            icons::SIDEBAR,
            Message::FoldSidebar,
            if folded {
                "Show Sidebar"
            } else {
                "Hide Sidebar"
            },
        );
        let head: Element<'_, Message> = if folded {
            container(fold)
                .center_x(Length::Fill)
                .center_y(title_bar::HEIGHT - 8.0)
                .into()
        } else {
            let brand = row![
                svg(svg::Handle::from_memory(
                    include_bytes!("../assets/woofmusic.svg").as_slice()
                ))
                .width(22)
                .height(22),
                text("WoofMusic").size(15).font(theme::weight(Weight::Bold)),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            row![
                title_bar::drag_area(
                    container(brand)
                        .padding([0, 6])
                        .width(Length::Fill)
                        .center_y(title_bar::HEIGHT - 8.0)
                )
                .map(Message::TitleBar),
                fold,
            ]
            .align_y(Alignment::Center)
            .into()
        };
        let content = column![
            head,
            nav(icons::HOME, "Home", Route::Home),
            nav(icons::EXPLORE, "Explore", Route::Explore),
            divider(),
            self.library_head(folded),
            self.library_list(folded),
            nav(icons::SETTINGS, "Settings", Route::Settings),
        ]
        .spacing(2)
        .padding(10);
        container(ui::glass_panel(
            1,
            22.0,
            Length::Fixed(if folded {
                theme::SIDEBAR_FOLDED
            } else {
                theme::SIDEBAR_WIDTH
            }),
            Length::Fill,
            content,
        ))
        .padding(Padding {
            top: theme::INSET,
            bottom: theme::INSET,
            left: theme::INSET,
            right: 0.0,
        })
        .into()
    }

    /// Liked Songs, My Top 100 and Downloads as cards, then the filter chips
    /// over the saved items. Nothing for a guest: the list says how to sign in.
    fn library_head(&self, folded: bool) -> Element<'_, Message> {
        let (Session::SignedIn(_), Some(Load::Loaded(library))) = (&self.session, &self.library)
        else {
            return Space::new().into();
        };
        let songs = |n: i64| format!("{n} song{}", if n == 1 { "" } else { "s" });
        let current = self.route();
        let cards = [
            (
                "Liked Songs",
                songs(library.liked_count),
                crate::icons::HEART,
                Color::from_rgb8(0xFF, 0x2D, 0x55),
                Route::LikedSongs,
            ),
            (
                "My Top 100",
                "Most played".to_owned(),
                crate::icons::TROPHY,
                Color::from_rgb8(0xFF, 0x95, 0x00),
                Route::TopSongs,
            ),
            (
                "Downloads",
                match library.downloaded_count {
                    0 => "Offline".to_owned(),
                    n => songs(n),
                },
                crate::downloads::icons::DOWNLOAD,
                Color::from_rgb8(0x2F, 0x6F, 0xDB),
                Route::Downloads,
            ),
        ]
        .map(|(title, subtitle, glyph, tint, route)| {
            let selected = current == &route;
            shortcut_card(
                title,
                subtitle,
                glyph,
                tint,
                folded,
                selected,
                Message::Tab(route),
            )
        });
        let mut head = column(cards).spacing(6).push(divider());
        let plus = icon_button(
            crate::playlist_edit::icons::PLUS,
            Message::PlaylistEdit(crate::playlist_edit::Msg::NewPlaylist),
            "New Playlist",
        );
        if folded {
            head = head.push(container(plus).center_x(Length::Fill));
        } else {
            // Only the kinds the library has: an empty filter shows nothing.
            let chips = row(LibraryFilter::ALL
                .into_iter()
                .filter(|(chip, _)| !items_of(library, *chip).is_empty())
                .map(|(chip, label)| {
                    small_chip(
                        label,
                        self.library_filter == Some(chip),
                        Message::LibraryFilter(chip),
                    )
                }))
            .spacing(6);
            let chips = scrollable(container(chips).padding(Padding {
                left: 4.0,
                ..Padding::ZERO
            }))
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new().width(0).scroller_width(0),
            ))
            .width(Length::Fill);
            head = head.push(
                container(row![chips, plus].spacing(4).align_y(Alignment::Center)).padding(
                    Padding {
                        bottom: 6.0,
                        ..Padding::ZERO
                    },
                ),
            );
        }
        head.into()
    }

    /// The saved playlists, albums, artists and podcasts, scrolling. A guest
    /// sees how to sign in.
    fn library_list(&self, folded: bool) -> Element<'_, Message> {
        let list: Element<'_, Message> = match (&self.session, &self.library) {
            (Session::SignedIn(_), Some(Load::Loaded(library))) => {
                let current = self.route();
                let mut rows: Vec<Element<'_, Message>> = Vec::new();
                let no_songs = Arc::new(Vec::new());
                for (kind, _) in LibraryFilter::ALL {
                    if self.library_filter.is_some_and(|filter| filter != kind) {
                        continue;
                    }
                    rows.extend(items_of(library, kind).iter().map(|(item, subtitle)| {
                        let selected =
                            crate::collections::route_of(item).is_some_and(|r| &r == current);
                        let open = ui::open(item, &no_songs);
                        library_row(&self.covers, item, subtitle, folded, selected, open)
                    }));
                }
                column(rows).spacing(2).into()
            }
            (Session::SignedIn(_), Some(Load::Failed(_))) if !folded => {
                note("Your library couldn't load.")
            }
            (Session::SignedIn(_), _) if !folded => note("Loading your library…"),
            (Session::SigningIn, _) if !folded => note("Signing in…"),
            (Session::Guest, _) if !folded => column![
                note("Sign in to see your playlists, albums and artists here."),
                container(ui::pill_button("Sign In", Message::SignIn)).padding([4, 12]),
            ]
            .spacing(6)
            .into(),
            _ => Space::new().into(),
        };
        // Folded, the wheel scrolls it: a scrollbar would squeeze the covers.
        let bar = if folded {
            scrollable::Direction::Vertical(scrollable::Scrollbar::new().width(0).scroller_width(0))
        } else {
            theme::scrollbar()
        };
        scrollable(list)
            .id(LIBRARY_SCROLL)
            .direction(bar)
            .style(theme::scroll_style)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    /// Back, the search field, New Releases, History, the account and the
    /// window buttons. The empty parts move the window.
    pub(crate) fn top_bar(&self, can_go_back: bool) -> Element<'_, Message> {
        let back: Element<'_, Message> = if can_go_back {
            icon_button(crate::icons::BACK, Message::Back, "Back")
        } else {
            Space::new().width(32).into()
        };
        let field = text_input("Search songs, artists, albums", &self.search.query)
            .id(search::INPUT)
            .on_input(Message::SearchFor)
            .on_submit(Message::Search(search::Msg::Submit))
            .size(14)
            .padding(Padding {
                top: 9.0,
                bottom: 9.0,
                left: 38.0,
                right: 14.0,
            })
            .style(ui::field_style);
        let glyph = container(
            ui::icon(search::icons::SEARCH, 16.0).style(|_, _| svg::Style {
                color: Some(theme::SECONDARY),
            }),
        )
        .padding(Padding {
            left: 14.0,
            ..Padding::ZERO
        })
        .center_y(Length::Fill);
        let mut search = row![stack![field, glyph].height(38)]
            .spacing(6)
            .align_y(Alignment::Center);
        if *self.route() == Route::Search {
            search = search.push(search::incognito_button(self.settings.prefs.is_incognito));
        }
        // Narrows with the window, so the buttons on the right always fit.
        let search = container(search)
            .width(Length::FillPortion(6))
            .max_width(SEARCH_WIDTH);
        let drag = || {
            title_bar::drag_area(Space::new().width(Length::Fill).height(title_bar::HEIGHT))
                .map(Message::TitleBar)
        };
        let unseen = self.feeds.unseen();
        let bell = stack![icon_button(
            icons::BELL,
            Message::Tab(Route::Activity),
            "New Releases"
        )];
        let bell = if unseen > 0 {
            bell.push(
                container(
                    container(Space::new().width(8).height(8)).style(|_| container::Style {
                        background: Some(Background::Color(theme::accent())),
                        border: Border::default().rounded(4),
                        ..container::Style::default()
                    }),
                )
                .padding([7, 7])
                .align_right(Length::Fill),
            )
        } else {
            bell
        };
        row![
            Space::new().width(theme::GUTTER - 6.0),
            back,
            drag(),
            search,
            drag(),
            row![
                bell,
                icon_button(
                    search::icons::HISTORY,
                    Message::Tab(Route::History),
                    "History"
                ),
                self.profile_badge(),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
            Space::new().width(10),
            title_bar::buttons(self.maximized).map(Message::TitleBar),
            Space::new().width(10),
        ]
        .height(title_bar::HEIGHT)
        .align_y(Alignment::Center)
        .into()
    }

    /// The account's photo, or a person glyph for a guest. Opens the profile.
    fn profile_badge(&self) -> Element<'_, Message> {
        const SIZE: f32 = 30.0;
        let photo = match &self.session {
            Session::SignedIn(Some(Ok(info))) => info.thumbnail_url.as_deref(),
            _ => None,
        };
        let face: Element<'_, Message> = match photo.filter(|url| self.covers.contains_key(*url)) {
            Some(url) => ui::cover(&self.covers, Some(url), SIZE, SIZE / 2.0),
            None => container(ui::icon(icons::PERSON, 18.0))
                .center(SIZE)
                .style(|_| container::Style {
                    background: Some(Background::Color(theme::PRESSED)),
                    border: Border::default().rounded(SIZE / 2.0),
                    ..container::Style::default()
                })
                .into(),
        };
        let open = self.profile_open;
        crate::downloads::hint(
            button(face)
                .padding(3)
                .on_press(Message::ToggleProfile)
                .style(move |_, status| button::Style {
                    background: (open || status == button::Status::Hovered)
                        .then_some(Background::Color(theme::HOVER)),
                    border: Border::default().rounded(SIZE),
                    ..button::Style::default()
                }),
            "Profile".to_owned(),
        )
    }

    /// The page's title under the top bar, if it has one.
    pub(crate) fn page_title(&self, title: &'static str) -> Element<'_, Message> {
        container(
            text(title)
                .size(28)
                .font(theme::weight(Weight::Bold))
                .wrapping(text::Wrapping::None),
        )
        .padding(Padding {
            left: theme::GUTTER,
            ..Padding::ZERO
        })
        .center_y(theme::TITLE_HEIGHT)
        .into()
    }

    /// The profile, in a glass popup under its badge. A click outside closes it.
    pub(crate) fn profile_popup(&self) -> Option<Element<'_, Message>> {
        if !self.profile_open {
            return None;
        }
        let body = self.profile.view(
            &self.covers,
            &self.session,
            self.settings.prefs.track_play_history,
            &self.profiles,
            self.changing_account(),
        );
        let height =
            (self.window.height - title_bar::HEIGHT - theme::PLAYER_HEIGHT - 3.0 * theme::INSET)
                .clamp(240.0, 760.0);
        let panel = ui::glass_panel(
            3,
            22.0,
            Length::Fixed(PROFILE_WIDTH),
            Length::Fixed(height),
            scrollable(container(body).padding([24, 24]))
                .direction(theme::scrollbar())
                .style(theme::scroll_style)
                .height(Length::Fill),
        );
        let outside = mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
            .on_press(Message::ToggleProfile);
        Some(
            stack![
                outside,
                container(opaque(panel))
                    .padding(Padding {
                        top: title_bar::HEIGHT,
                        // Its right edge under the badge's: past the window buttons.
                        right: title_bar::BUTTONS_WIDTH + 20.0,
                        ..Padding::ZERO
                    })
                    .align_right(Length::Fill)
            ]
            .into(),
        )
    }
}

/// A sidebar row: glyph and label, or the glyph alone when folded.
fn nav_item<'a>(
    glyph: &'static [u8],
    label: &'a str,
    selected: bool,
    folded: bool,
    message: Message,
) -> Element<'a, Message> {
    let tint = if selected {
        theme::TEXT
    } else {
        theme::SECONDARY
    };
    let glyph = ui::icon(glyph, if folded { 24.0 } else { 20.0 })
        .style(move |_, _| svg::Style { color: Some(tint) });
    let content: Element<'a, Message> = if folded {
        container(glyph).center_x(Length::Fill).into()
    } else {
        row![
            glyph,
            text(label)
                .size(15)
                .font(theme::weight(Weight::Medium))
                .color(tint),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .into()
    };
    let item = button(content)
        .padding(if folded { [12, 12] } else { [8, 12] })
        .width(Length::Fill)
        .on_press(message)
        .style(move |_, status| row_style(selected, status));
    if folded {
        crate::downloads::hint(item, label.to_owned())
    } else {
        item.into()
    }
}

/// Liked Songs, My Top 100 or Downloads: a card in its colour with the
/// title inside, as on the Library page. Folded, the glyph alone.
fn shortcut_card<'a>(
    title: &'a str,
    subtitle: String,
    glyph: &'static [u8],
    tint: Color,
    folded: bool,
    selected: bool,
    message: Message,
) -> Element<'a, Message> {
    const RADIUS: f32 = 12.0;
    let darker = Color::from_rgb(tint.r * 0.7, tint.g * 0.7, tint.b * 0.7);
    let fill = Linear::new(Radians(2.4))
        .add_stop(0.0, tint)
        .add_stop(1.0, darker);
    let card: Element<'a, Message> = if folded {
        container(ui::icon(glyph, 22.0))
            .center(art_size(true))
            .into()
    } else {
        let words = column![
            text(title).size(14).font(theme::weight(Weight::Bold)),
            text(subtitle)
                .size(12)
                .font(theme::weight(Weight::Medium))
                .color(Color::from_rgba(1.0, 1.0, 1.0, 0.85)),
        ]
        .spacing(1)
        .width(Length::Fill);
        row![words, ui::icon(glyph, 26.0).opacity(0.45_f32)]
            .align_y(Alignment::Center)
            .padding([9, 12])
            .into()
    };
    let card = container(card)
        .width(if folded { Length::Shrink } else { Length::Fill })
        .style(move |_| container::Style {
            background: Some(Background::Gradient(Gradient::Linear(fill))),
            border: Border::default().rounded(RADIUS),
            ..container::Style::default()
        });
    let ring = move |status| {
        if selected {
            Color::from_rgba(1.0, 1.0, 1.0, 0.7)
        } else if status == button::Status::Hovered {
            Color::from_rgba(1.0, 1.0, 1.0, 0.35)
        } else {
            Color::TRANSPARENT
        }
    };
    let card = button(card)
        .padding(0)
        .on_press(message)
        .style(move |_, status| button::Style {
            border: Border::default()
                .rounded(RADIUS)
                .width(2)
                .color(ring(status)),
            ..button::Style::default()
        });
    if folded {
        crate::downloads::hint(container(card).center_x(Length::Fill), title.to_owned())
    } else {
        card.into()
    }
}

/// A saved playlist, album, artist or podcast.
fn library_row<'a>(
    covers: &'a ui::Covers,
    item: &'a YTItem,
    subtitle: &'a str,
    folded: bool,
    selected: bool,
    message: Option<Message>,
) -> Element<'a, Message> {
    let round = matches!(item, YTItem::Artist(_));
    let art = ui::cover(
        covers,
        item.thumbnail_url(),
        art_size(folded),
        if round { art_size(folded) / 2.0 } else { 8.0 },
    );
    let subtitle = match (subtitle, item) {
        ("", YTItem::Playlist(_)) => "Playlist",
        ("", YTItem::Album(_)) => "Album",
        ("", YTItem::Artist(_)) => "Artist",
        ("", YTItem::Podcast(_)) => "Podcast",
        (subtitle, _) => subtitle,
    };
    list_button(
        art,
        item.title(),
        Some(subtitle.to_owned()),
        folded,
        selected,
        message,
    )
}

const ROW_ART: f32 = 40.0;

/// A cover in the list: larger when it stands alone in the folded sidebar.
/// It fits the folded sidebar's inner width with the row's padding.
const fn art_size(folded: bool) -> f32 {
    if folded {
        theme::SIDEBAR_FOLDED - 20.0 - 2.0 * 4.0 - 8.0
    } else {
        ROW_ART
    }
}

fn list_button<'a>(
    art: Element<'a, Message>,
    title: &'a str,
    subtitle: Option<String>,
    folded: bool,
    selected: bool,
    message: Option<Message>,
) -> Element<'a, Message> {
    // The sidebar's inner width less the row's padding, the art and the gap.
    const TEXT: f32 = theme::SIDEBAR_WIDTH - 20.0 - 16.0 - ROW_ART - 12.0;
    let content: Element<'a, Message> = if folded {
        container(art).center_x(Length::Fill).into()
    } else {
        let mut words = column![
            text(ui::fit(title, TEXT, 14.0))
                .size(14)
                .font(theme::weight(Weight::Medium))
                .wrapping(text::Wrapping::None),
        ];
        if let Some(subtitle) = subtitle {
            words = words.push(
                text(ui::fit(&subtitle, TEXT, 12.0))
                    .size(12)
                    .color(theme::SECONDARY)
                    .wrapping(text::Wrapping::None),
            );
        }
        row![art, words.spacing(1)]
            .spacing(12)
            .align_y(Alignment::Center)
            .into()
    };
    let item = button(content)
        .padding(if folded { [4, 4] } else { [4, 8] })
        .width(Length::Fill)
        .on_press_maybe(message)
        .style(move |_, status| row_style(selected, status));
    if folded {
        crate::downloads::hint(item, title.to_owned())
    } else {
        item.into()
    }
}

fn row_style(selected: bool, status: button::Status) -> button::Style {
    button::Style {
        background: if selected {
            Some(Background::Color(theme::PRESSED))
        } else if status == button::Status::Hovered {
            Some(Background::Color(theme::HOVER))
        } else {
            None
        },
        border: Border::default().rounded(10),
        text_color: theme::TEXT,
        ..button::Style::default()
    }
}

/// A filter chip sized for the sidebar.
fn small_chip<'a>(label: &'a str, selected: bool, message: Message) -> Element<'a, Message> {
    button(text(label).size(12).font(theme::weight(Weight::Medium)))
        .padding([5, 11])
        .on_press(message)
        .style(move |_, status| button::Style {
            background: Some(Background::Color(if selected {
                theme::TEXT
            } else if status == button::Status::Hovered {
                theme::PRESSED
            } else {
                theme::HOVER
            })),
            border: Border::default().rounded(14),
            text_color: if selected {
                theme::BACKGROUND
            } else {
                theme::TEXT
            },
            ..button::Style::default()
        })
        .into()
}

/// A round glyph button with a tooltip.
fn icon_button<'a>(glyph: &'static [u8], message: Message, label: &str) -> Element<'a, Message> {
    crate::downloads::hint(
        button(ui::icon(glyph, 20.0))
            .padding(7)
            .on_press(message)
            .style(|_, status| button::Style {
                background: match status {
                    button::Status::Hovered => Some(Background::Color(theme::HOVER)),
                    button::Status::Pressed => Some(Background::Color(theme::PRESSED)),
                    _ => None,
                },
                border: Border::default().rounded(17),
                ..button::Style::default()
            }),
        label.to_owned(),
    )
}

fn items_of(library: &crate::services::Library, kind: LibraryFilter) -> &[(YTItem, String)] {
    match kind {
        LibraryFilter::Playlists => &library.playlists,
        LibraryFilter::Albums => &library.albums,
        LibraryFilter::Artists => &library.artists,
        LibraryFilter::Podcasts => &library.podcasts,
    }
}

/// A hairline between the sidebar's groups.
fn divider<'a>() -> Element<'a, Message> {
    container(
        container(Space::new().width(Length::Fill).height(1)).style(|_| container::Style {
            background: Some(Background::Color(theme::PRESSED)),
            ..container::Style::default()
        }),
    )
    .padding([8, 8])
    .into()
}

fn note<'a>(line: &'a str) -> Element<'a, Message> {
    container(text(line).size(13).color(theme::SECONDARY))
        .padding([6, 12])
        .into()
}

/// Glyphs, 24×24, white; `ui::icon` tints them.
pub(crate) mod icons {
    pub const HOME: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M4 10.4 12 4l8 6.4V19a1 1 0 0 1-1 1h-4.5v-5.5h-5V20H5a1 1 0 0 1-1-1z" fill="none" stroke="#fff" stroke-width="2" stroke-linejoin="round"/></svg>"##;
    /// A compass.
    pub const EXPLORE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5" fill="none" stroke="#fff" stroke-width="2"/><path d="M15.4 8.6l-1.9 4.9-4.9 1.9 1.9-4.9z" fill="#fff" stroke="#fff" stroke-width="1.2" stroke-linejoin="round"/></svg>"##;
    /// Two sliders.
    pub const SETTINGS: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"><path d="M4 7.5h9.5M18.5 7.5H20M4 16.5h1.5M10.5 16.5H20"/><circle cx="16" cy="7.5" r="2.5"/><circle cx="8" cy="16.5" r="2.5"/></g></svg>"##;
    pub const BELL: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 16.5V11a6 6 0 0 1 12 0v5.5l1.5 1.5h-15z"/><path d="M10 20.5a2 2 0 0 0 4 0"/></g></svg>"##;
    /// A window with its left column: shows or hides the sidebar.
    pub const SIDEBAR: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linejoin="round"><rect x="3.5" y="4.5" width="17" height="15" rx="3"/><path d="M9.5 4.5v15"/></g></svg>"##;
    pub const PERSON: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="8.5" r="3.6"/><path d="M5 20c.8-3.6 3.6-5.5 7-5.5s6.2 1.9 7 5.5"/></g></svg>"##;
}
