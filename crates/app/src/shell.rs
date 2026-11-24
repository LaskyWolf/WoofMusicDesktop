//! The frame around every page: the sidebar with the library, the top bar
//! with search and the account, and the page's title.

use std::sync::Arc;

use iced::font::Weight;
use iced::gradient::Linear;
use iced::widget::{
    Column, Space, button, column, container, row, scrollable, stack, svg, text, text_input,
};
use iced::{Alignment, Background, Border, Color, Element, Gradient, Length, Padding, Radians};
use trop::networking::models::yt_item::YTItem;

use crate::pages::LibraryFilter;
use crate::{App, Load, Message, Route, Session, search, theme, title_bar, ui};

/// Id of the sidebar's library list.
const LIBRARY_SCROLL: &str = "sidebar-library";
/// Widest the search field in the top bar gets.
const SEARCH_WIDTH: f32 = 520.0;
/// Width of the profile popup.
/// Height of the top bar's search field and account badge, as its round buttons.
const CONTROL: f32 = 34.0;
/// The top bar's logo and name with their margins: wider than a folded sidebar.
const BRAND_FOLDED: f32 = 170.0;
/// Side of the logo in the top bar.
const LOGO: f32 = 28.0;
/// Widest the account name in the badge gets.
const NAME_WIDTH: f32 = 140.0;
/// Glass surface ids: the search button or field, and incognito beside it.
const SEARCH_GLASS: u64 = 13;
pub(crate) const INCOGNITO_GLASS: u64 = 14;
const SEARCH_CLOSE_GLASS: u64 = 18;
/// Between the search field and the buttons beside it.
const GAP: f32 = 8.0;
/// How long the search field takes to grow out of its button.
pub(crate) const POP: std::time::Duration = std::time::Duration::from_millis(240);

impl Route {
    /// The title the shell shows over a top-level page. Pages with a header
    /// of their own (album, artist, playlist…) have none.
    pub fn title(&self) -> Option<&'static str> {
        match self {
            Route::Home => Some("Home"),
            Route::Explore => Some("Explore"),
            Route::Search => Some("Search"),
            Route::History => Some("History"),
            Route::Activity => Some("New Releases"),
            Route::Profile => Some("Profile"),
            Route::Settings => Some("Settings"),
            Route::SettingsTab(tab) => Some(tab.label()),
            Route::Equalizer => Some("Equalizer"),
            _ => None,
        }
    }
}

impl App {
    /// The sidebar under the top bar: Home and Explore, then the library.
    /// Folded, it keeps the icons and the covers.
    ///
    /// One layout for every width: icons and covers stay in one column
    /// while the panel narrows, the cards shrink to squares and the words
    /// fade, so folding has no jump between two layouts.
    pub(crate) fn sidebar(&self) -> Element<'_, Message> {
        let panel = self.sidebar_edge() - theme::INSET;
        // 0 open, 1 folded, following the panel's width while it slides.
        let fold = ((theme::SIDEBAR_WIDTH - panel)
            / (theme::SIDEBAR_WIDTH - theme::SIDEBAR_FOLDED))
            .clamp(0.0, 1.0);
        // A row like the pages', above them; folded, its label is the tooltip.
        let toggle = nav_item(
            icons::SIDEBAR,
            if self.defaults.sidebar_folded {
                "Expand"
            } else {
                "Collapse"
            },
            false,
            fold,
            Message::FoldSidebar,
        );
        let content = column![
            toggle,
            Space::new().height(4),
            self.tabs(fold),
            Space::new().height(8),
            self.library_head(fold, panel),
            self.library_list(fold),
        ]
        .spacing(2)
        .padding(Padding {
            top: 10.0,
            bottom: 10.0,
            left: SIDE,
            right: SIDE,
        });
        let panel = ui::glass_panel(1, PANEL_RADIUS, Length::Fixed(panel), Length::Fill, content);
        container(panel)
            .padding(Padding {
                top: title_bar::HEIGHT,
                bottom: theme::INSET,
                left: theme::INSET,
                right: 0.0,
            })
            .into()
    }

    /// Home and Explore as iOS 26 tabs: the selected one in the accent on a
    /// darker capsule, the platter, which slides to the tab clicked. Folded,
    /// each label sits small under its glyph, as in a tab bar.
    fn tabs(&self, fold: f32) -> Element<'_, Message> {
        let root = &self.stack[0].route;
        let height = TAB_OPEN + (TAB_FOLDED - TAB_OPEN) * fold;
        let tab = |glyph, label, route: Route| {
            tab(glyph, label, *root == route, fold, height, Message::Tab(route))
        };
        let rows = column![
            tab(icons::HOME, "Home", Route::Home),
            tab(icons::EXPLORE, "Explore", Route::Explore),
        ]
        .spacing(TAB_GAP);
        // A stack is as big as its first layer.
        let mut layers = stack![Space::new().width(Length::Fill).height(2.0 * height + TAB_GAP)];
        if let Some(at) = self.nav_platter() {
            let platter = container(Space::new())
                .width(Length::Fill)
                .height(height)
                .style(|_| container::Style {
                    background: Some(Background::Color(theme::platter())),
                    border: Border::default().rounded(theme::PILL),
                    ..container::Style::default()
                });
            layers = layers.push(
                container(platter).padding(Padding::ZERO.top(at * (height + TAB_GAP))),
            );
        }
        layers.push(rows).into()
    }

    /// Liked Songs, My Top 100 and Downloads as cards, then the filter chips
    /// over the saved items. Nothing for a guest: the list says how to sign in.
    fn library_head(&self, fold: f32, panel: f32) -> Element<'_, Message> {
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
                &library.liked_covers,
                Route::LikedSongs,
            ),
            (
                "My Top 100",
                "Most played".to_owned(),
                crate::icons::TROPHY,
                Color::from_rgb8(0xFF, 0x95, 0x00),
                &library.top_covers,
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
                &library.downloaded_covers,
                Route::Downloads,
            ),
        ]
        .map(|(title, subtitle, glyph, tint, urls, route)| {
            let selected = current == &route;
            shortcut_card(
                &self.covers,
                urls,
                Card {
                    title,
                    subtitle,
                    glyph,
                    tint,
                },
                fold,
                panel,
                selected,
                Message::Tab(route),
            )
        });
        let mut head = column(cards).spacing(6);
        if fold == 0.0
            && let Some(card) = crate::downloads::library_card()
        {
            head = head.push(card);
        }
        head = head.push(Space::new().height(10));
        // Only the kinds the library has: an empty filter shows nothing.
        // Laid out at the open width and cut by the panel, so they don't
        // rewrap while the sidebar slides. A fourth kind wraps under the
        // others: four chips don't fit beside the "+".
        let chips: Element<'_, Message> = if fold < 1.0 {
            let chips = row(LibraryFilter::ALL
                .into_iter()
                .filter(|(chip, _)| !items_of(library, *chip).is_empty())
                .map(|(chip, label)| {
                    small_chip(
                        label,
                        self.library_filter == Some(chip),
                        fade(fold),
                        Message::LibraryFilter(chip),
                    )
                }))
            .spacing(6)
            .wrap()
            .vertical_spacing(6);
            scrollable(container(chips).width(CHIPS))
                .direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::hidden(),
                ))
                .width(Length::Fill)
                .into()
        } else {
            Space::new().width(Length::Fill).into()
        };
        // Folded, the "+" lands centred under the icons.
        let line = row![chips, plus_chip()].spacing(6).padding(Padding {
            left: SIDE,
            right: SIDE + (PLUS_FOLDED_RIGHT - SIDE) * fold,
            ..Padding::ZERO
        });
        head.push(line).push(Space::new().height(6)).into()
    }

    /// The saved playlists, albums, artists and podcasts, scrolling. A guest
    /// sees how to sign in.
    fn library_list(&self, fold: f32) -> Element<'_, Message> {
        let words = fade(fold);
        let open = words > 0.0;
        let list: Element<'_, Message> = match (&self.session, &self.library) {
            (Session::SignedIn(_), Some(Load::Loaded(library))) => {
                let current = self.route();
                let no_songs = Arc::new(Vec::new());
                // Playlists, albums, artists and podcasts each in a group,
                // a gap between them.
                let groups = LibraryFilter::ALL
                    .into_iter()
                    .filter(|(kind, _)| self.library_filter.is_none_or(|filter| filter == *kind))
                    .map(|(kind, _)| items_of(library, kind))
                    .filter(|items| !items.is_empty())
                    .map(|items| {
                        column(items.iter().map(|(item, subtitle)| {
                            let open = ui::open(item, &no_songs);
                            // Selected: the row opens the page on screen.
                            let selected =
                                matches!(&open, Some(Message::Navigate(r)) if r == current);
                            library_row(&self.covers, item, subtitle, fold, selected, open)
                        }))
                        .spacing(2)
                        .into()
                    });
                let groups: Vec<Element<'_, Message>> = groups.collect();
                if groups.is_empty() && open {
                    note(
                        if self.syncing {
                            "Syncing your library…"
                        } else {
                            "Saved playlists, albums and artists show up here."
                        },
                        words,
                    )
                } else {
                    // A hairline between playlists, albums, artists and podcasts.
                    let mut list = Column::new();
                    for (index, group) in groups.into_iter().enumerate() {
                        if index > 0 {
                            list = list.push(divider());
                        }
                        list = list.push(group);
                    }
                    list.into()
                }
            }
            (Session::SignedIn(_), Some(Load::Failed(_))) if open => {
                note("Your library couldn't load.", words)
            }
            (Session::SignedIn(_), _) if open => note("Loading your library…", words),
            (Session::SigningIn, _) if open => note("Signing in…", words),
            (Session::Guest, _) if open => column![
                note(
                    "Sign in to see your playlists, albums and artists here.",
                    words
                ),
                container(ui::pill_button("Sign In", Message::SignIn)).padding([4, 12]),
            ]
            .spacing(6)
            .into(),
            _ => Space::new().into(),
        };
        // Folded or sliding, the wheel scrolls it: a scrollbar would squeeze
        // the covers, and would flicker while the panel narrows.
        let bar = if fold > 0.0 {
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

    /// Across the window: the brand over the sidebar, then Back, the
    /// search field, New Releases, History, the account and the window
    /// buttons. The empty parts move the window.
    /// `back` names the page Back returns to.
    pub(crate) fn top_bar(&self, back: Option<&'static str>) -> Element<'_, Message> {
        let drag = |content: Element<'static, title_bar::Message>| {
            title_bar::drag_area(content).map(Message::TitleBar)
        };
        let brand = row![
            svg(svg::Handle::from_memory(logo()))
                .width(LOGO)
                .height(LOGO),
            text("WoofMusic").size(18).font(theme::weight(Weight::Bold)),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let brand = drag(
            container(brand)
                .padding(Padding {
                    // The logo over the sidebar's icons.
                    left: theme::INSET + 8.0,
                    ..Padding::ZERO
                })
                .width(self.sidebar_edge().max(BRAND_FOLDED))
                .center_y(title_bar::HEIGHT)
                .into(),
        );
        let back: Element<'_, Message> = match back {
            Some(label) => back_button(label),
            None => Space::new().into(),
        };
        let space = drag(
            Space::new()
                .width(Length::Fill)
                .height(title_bar::HEIGHT)
                .into(),
        );
        row![
            brand,
            Space::new().width(theme::GUTTER - 6.0),
            back,
            space,
            title_bar::buttons(self.maximized).map(Message::TitleBar),
            Space::new().width(10),
        ]
        .height(title_bar::HEIGHT)
        .align_y(Alignment::Center)
        .into()
    }

    /// New Releases, History and the account at the right end of the
    /// page's title row.
    pub(crate) fn account_row(&self) -> Element<'_, Message> {
        let unseen = self.feeds.unseen();
        let bell = stack![icon_button(
            icons::BELL,
            Message::Navigate(Route::Activity),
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
        let buttons = row![
            bell,
            icon_button(
                search::icons::HISTORY,
                Message::Navigate(Route::History),
                "History"
            ),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        container(
            row![buttons, self.profile_badge()]
                .spacing(8)
                .align_y(Alignment::Center),
        )
        .padding(Padding {
            right: theme::CONTENT_RIGHT,
            ..Padding::ZERO
        })
        .align_right(Length::Fill)
        .center_y(theme::TITLE_HEIGHT)
        .into()
    }

    /// Search: a round button at the page's bottom right that grows into
    /// the field, with its close button as a glass circle of its own beside
    /// it (iOS 26), and shrinks back when closed or away from Search.
    pub(crate) fn search_fab(&self) -> Element<'_, Message> {
        const RADIUS: f32 = theme::FAB / 2.0;
        let progress = |at: std::time::Instant| (at.elapsed().as_secs_f32() / POP.as_secs_f32()).min(1.0);
        // 0 the button, 1 the field: easing out as it grows, in as it shrinks.
        let t = match (self.search_open, self.search_closed) {
            (Some(opened), _) => 1.0 - (1.0 - progress(opened)).powi(3),
            (None, Some(closed)) if closed.elapsed() < POP => (1.0 - progress(closed)).powi(3),
            _ => {
                let fab =
                    button(container(ui::icon(search::icons::SEARCH, 24.0)).center(theme::FAB))
                        .padding(0)
                        .on_press(Message::OpenSearch)
                        .style(|_, status| button::Style {
                            background: matches!(
                                status,
                                button::Status::Hovered | button::Status::Pressed
                            )
                            .then_some(Background::Color(theme::hover())),
                            border: Border::default().rounded(RADIUS),
                            ..button::Style::default()
                        });
                return place(crate::downloads::hint(
                    ui::glass_hug(SEARCH_GLASS, RADIUS, fab),
                    "Search".to_owned(),
                ));
            }
        };
        let room = self.window.width
            - self.sidebar_edge()
            - self.panel_width()
            - theme::INSET
            - 2.0 * theme::CONTENT_RIGHT;
        // The field, the gap and the close circle share the room.
        let wide = (SEARCH_WIDTH.min(room) - GAP - theme::FAB).max(theme::FAB);
        let width = theme::FAB + (wide - theme::FAB) * t;
        let field = text_input("Search songs, artists, albums", &self.search.query)
            .id(search::INPUT)
            .on_input(Message::SearchFor)
            .on_submit(Message::Search(search::Msg::Submit))
            .size(16)
            .padding(Padding {
                top: 19.0,
                bottom: 19.0,
                left: 52.0,
                right: 20.0,
            })
            // Clear: the glass under it is the field.
            .style(|theme, status| {
                let mut style = ui::field_style(theme, status);
                style.background = Background::Color(Color::TRANSPARENT);
                style.border = Border::default().rounded(RADIUS);
                style
            });
        let glyph = container(
            ui::icon(search::icons::SEARCH, 20.0).style(|_, _| svg::Style {
                color: Some(theme::secondary()),
            }),
        )
        .padding(Padding {
            left: 20.0,
            ..Padding::ZERO
        })
        .center_y(Length::Fill);
        let mut bar = row![ui::glass_panel(
            SEARCH_GLASS,
            RADIUS,
            Length::Fixed(width),
            Length::Fixed(theme::FAB),
            container(stack![field, glyph]).clip(true),
        )]
        .spacing(GAP * t)
        .align_y(Alignment::Center);
        // The close circle grows out of nothing beside the field.
        let side = theme::FAB * t;
        if side >= 1.0 {
            let close = button(
                container(ui::icon(crate::downloads::icons::CLOSE, 20.0)).center(side),
            )
            .padding(0)
            .on_press(Message::CloseSearch)
            .style(move |_, status| button::Style {
                background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                    .then_some(Background::Color(theme::hover())),
                border: Border::default().rounded(theme::PILL),
                ..button::Style::default()
            });
            bar = bar.push(crate::downloads::hint(
                ui::glass_panel(
                    SEARCH_CLOSE_GLASS,
                    side / 2.0,
                    Length::Fixed(side),
                    Length::Fixed(side),
                    container(close).clip(true),
                ),
                "Close Search".to_owned(),
            ));
        }
        if *self.route() == Route::Search {
            bar = row![search::incognito_button(self.settings.prefs.is_incognito)]
                .push(bar)
                .spacing(GAP)
                .align_y(Alignment::Center);
        }
        place(bar.into())
    }

    /// The account's photo URL, once loaded, and its name as the badge shows it.
    fn who(&self) -> (Option<&str>, &str) {
        let (photo, name) = match &self.session {
            Session::SignedIn(Some(Ok(info))) => {
                (info.thumbnail_url.as_deref(), info.name.as_str())
            }
            Session::SignedIn(_) => (None, "Profile"),
            Session::SigningIn => (None, "Signing in…"),
            Session::Guest => (None, "Guest"),
        };
        (photo.filter(|url| self.covers.contains_key(*url)), name)
    }

    /// The account, for the top of Settings.
    pub(crate) fn account(&self) -> crate::settings::Account<'_> {
        let (photo, name) = self.who();
        crate::settings::Account {
            covers: &self.covers,
            photo,
            name,
            signed_in: matches!(self.session, Session::SignedIn(_)),
        }
    }

    /// The account's photo and name in a glass capsule, or a person glyph
    /// for a guest. Opens Settings, as Swift's avatar does.
    fn profile_badge(&self) -> Element<'_, Message> {
        const FACE: f32 = CONTROL - 8.0;
        let (photo, name) = self.who();
        let face: Element<'_, Message> = match photo {
            Some(url) => ui::cover(&self.covers, Some(url), FACE, FACE / 2.0),
            None => container(ui::icon(icons::PERSON, 16.0))
                .center(FACE)
                .style(|_| container::Style {
                    background: Some(Background::Color(theme::pressed())),
                    border: Border::default().rounded(FACE / 2.0),
                    ..container::Style::default()
                })
                .into(),
        };
        let open = matches!(self.route(), Route::Settings | Route::SettingsTab(_));
        let badge = button(
            row![
                face,
                text(ui::fit(name, NAME_WIDTH, 13.0))
                    .size(13)
                    .font(theme::weight(Weight::Medium))
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding(Padding {
            top: 4.0,
            bottom: 4.0,
            left: 4.0,
            right: 14.0,
        })
        .height(CONTROL)
        .on_press(Message::Navigate(Route::Settings))
        .style(move |_, status| button::Style {
            background: (open || status == button::Status::Hovered)
                .then_some(Background::Color(theme::hover())),
            border: Border::default().rounded(CONTROL / 2.0),
            text_color: theme::text(),
            ..button::Style::default()
        });
        ui::glass_hug(8, CONTROL / 2.0, badge)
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
}

/// The sidebar's inner margin on each side.
const SIDE: f32 = 8.0;
/// The sidebar panel's corners: half its folded width, so folded it is a
/// capsule. The glass shader does not cap a radius, so it is given whole.
const PANEL_RADIUS: f32 = theme::SIDEBAR_FOLDED / 2.0;
/// Covers in the list and the box around each nav glyph, the same folded
/// or not (Swift `DesignTokens.thumbSmall`). Folded, the panel is this plus
/// its margins: every icon and cover sits in one column.
const ROW_ART: f32 = 40.0;
/// Space before a row's icon or cover, inside the row's highlight.
const ROW_INSET: f32 = (theme::SIDEBAR_FOLDED - 2.0 * SIDE - ROW_ART) / 2.0;
/// A tab's height open, and folded, where its caption sits under the glyph.
const TAB_OPEN: f32 = ROW_ART;
const TAB_FOLDED: f32 = 54.0;
const TAB_GAP: f32 = 2.0;
/// Room under a folded tab's glyph for its caption.
const CAPTION: f32 = 20.0;
/// A tab's glyph column: the folded panel's inside.
const TAB_GLYPHS: f32 = theme::SIDEBAR_FOLDED - 2.0 * SIDE;
/// The New Playlist button's width.
const PLUS: f32 = 30.0;
/// Room for the filter chips beside it in the open sidebar.
const CHIPS: f32 = theme::SIDEBAR_WIDTH - 4.0 * SIDE - PLUS - 6.0;
/// The "+"'s right margin folded, inside the sidebar's, so it is centred
/// under the icons.
const PLUS_FOLDED_RIGHT: f32 = (theme::SIDEBAR_FOLDED - PLUS) / 2.0 - SIDE;

/// The ring around a selected (or hovered) shortcut card or library cover.
const RING: f32 = 2.0;

fn ring(selected: bool, hovered: bool) -> Color {
    let alpha = if selected {
        0.7
    } else if hovered {
        0.35
    } else {
        0.0
    };
    faded(theme::text(), alpha)
}

/// How visible the sidebar's words are as it folds: gone halfway.
fn fade(fold: f32) -> f32 {
    (1.0 - 2.0 * fold).max(0.0)
}

fn faded(color: Color, alpha: f32) -> Color {
    Color {
        a: color.a * alpha,
        ..color
    }
}

/// A sidebar row: glyph and label. Folded, the label is gone and becomes
/// the tooltip.
fn nav_item<'a>(
    glyph: &'static [u8],
    label: &'a str,
    selected: bool,
    fold: f32,
    message: Message,
) -> Element<'a, Message> {
    // The selected page in the accent, as iOS tints the selected tab.
    let tint = if selected {
        theme::accent()
    } else {
        theme::secondary()
    };
    let glyph = ui::icon(glyph, 20.0).style(move |_, _| svg::Style { color: Some(tint) });
    // The gap is the label's padding, not row spacing: a row takes its
    // spacing off the top, which folded would squeeze the glyph's box.
    // Folded, the highlight is a circle around the glyph; open, a pill
    // around the row. They crossfade while the sidebar folds.
    let circle = move |alpha: f32| {
        move |_: &iced::Theme| container::Style {
            background: (alpha > 0.0).then(|| Background::Color(faded(theme::pressed(), alpha))),
            border: Border::default().rounded(theme::PILL),
            ..container::Style::default()
        }
    };
    let selected_circle = if selected { fold } else { 0.0 };
    let content = row![
        container(glyph)
            .center(ROW_ART)
            .style(circle(selected_circle)),
        container(
            text(label)
                .size(15)
                .font(theme::weight(Weight::Medium))
                .color(faded(tint, fade(fold)))
                .wrapping(text::Wrapping::None),
        )
        .padding(Padding::ZERO.left(12.0)),
    ]
    .align_y(Alignment::Center);
    let hover_circle = container(Space::new().width(ROW_ART).height(ROW_ART)).style(circle(fold));
    let content = iced::widget::hover(container(content).clip(true), hover_circle);
    let item = button(content)
        .padding([0.0, ROW_INSET])
        .width(Length::Fill)
        .on_press(message)
        .style(move |_, status| {
            let mut style = row_style(selected, status);
            if let Some(Background::Color(wash)) = &mut style.background {
                wash.a *= 1.0 - fold;
            }
            style
        });
    if fold >= 1.0 {
        crate::downloads::hint(item, label.to_owned())
    } else {
        item.into()
    }
}

/// One of `tabs`: its glyph in a column as wide as the folded panel's
/// inside, so folded the glyph and the caption under it centre there; open,
/// the label beside it. White, or the accent when selected, as iOS tints them.
fn tab<'a>(
    glyph: &'static [u8],
    label: &'a str,
    selected: bool,
    fold: f32,
    height: f32,
    message: Message,
) -> Element<'a, Message> {
    let tint = if selected {
        theme::accent()
    } else {
        theme::text()
    };
    let glyph = ui::icon(glyph, 20.0).style(move |_, _| svg::Style { color: Some(tint) });
    // The caption comes in as the label beside goes: one, then the other.
    let caption = text(label)
        .size(10)
        .font(theme::weight(Weight::Medium))
        .color(faded(tint, (2.0 * fold - 1.0).max(0.0)))
        .wrapping(text::Wrapping::None);
    let glyphs = column![
        container(glyph)
            .center_x(TAB_GLYPHS)
            .center_y(height - CAPTION * fold),
        container(caption)
            .center_x(TAB_GLYPHS)
            .height(CAPTION * fold)
            .clip(true),
    ];
    let label = text(label)
        .size(15)
        .font(theme::weight(Weight::Medium))
        .color(faded(tint, fade(fold)))
        .wrapping(text::Wrapping::None);
    let content = row![
        glyphs,
        container(label).padding(Padding::ZERO.left(12.0 - ROW_INSET))
    ]
    .align_y(Alignment::Center)
    .height(height);
    button(container(content).clip(true))
        .padding(0)
        .width(Length::Fill)
        .height(height)
        .on_press(message)
        .style(move |_, status| button::Style {
            // The platter marks the selected tab; the others wash when hovered.
            background: (!selected
                && matches!(status, button::Status::Hovered | button::Status::Pressed))
            .then(|| Background::Color(theme::hover())),
            border: Border::default().rounded(theme::PILL),
            ..button::Style::default()
        })
        .into()
}

/// What a shortcut card shows.
struct Card<'a> {
    title: &'a str,
    subtitle: String,
    glyph: &'static [u8],
    tint: Color,
}

/// Liked Songs, My Top 100 or Downloads (Swift `shortcutTile`): a card in
/// its colour lit from above, its first two covers fanned, over a big faded
/// glyph tilted left and cut off by the card's edge. Folding, it shrinks to
/// a square of the glyph alone, in line with the covers below.
fn shortcut_card<'a>(
    covers: &'a ui::Covers,
    urls: &'a [String],
    card: Card<'a>,
    fold: f32,
    panel: f32,
    selected: bool,
    message: Message,
) -> Element<'a, Message> {
    // The hover and selected ring sits in the button's padding: a button
    // draws its border under its content, which here is opaque.
    const HEIGHT: f32 = 58.0;
    const COVER: f32 = 34.0;
    let Card {
        title,
        subtitle,
        glyph,
        tint,
    } = card;
    // The panel less its margins, the card's and the ring: a 40 px square
    // folded, as the covers below.
    let width = panel - 2.0 * (SIDE + ROW_INSET - RING) - 2.0 * RING;
    let height = HEIGHT + (ROW_ART - HEIGHT) * fold;
    // Rounder open; folded, a 40 px square rounded as an app icon is.
    let radius = 16.0 - 6.0 * fold;
    // Swift mixes the tint 30 % toward black at the bottom right.
    let darker = Color::from_rgb(tint.r * 0.7, tint.g * 0.7, tint.b * 0.7);
    let fill = Linear::new(Radians(2.4))
        .add_stop(0.0, tint)
        .add_stop(1.0, darker);
    let paint = move |_: &iced::Theme| container::Style {
        background: Some(Background::Gradient(Gradient::Linear(fill))),
        border: Border::default().rounded(radius),
        shadow: iced::Shadow {
            color: Color { a: 0.4, ..tint },
            offset: iced::Vector::new(0.0, 4.0),
            blur_radius: 6.0,
        },
        ..container::Style::default()
    };
    // Light from above.
    let light = Linear::new(Radians(std::f32::consts::PI))
        .add_stop(0.0, Color::from_rgba(1.0, 1.0, 1.0, 0.16))
        .add_stop(0.5, Color::TRANSPARENT);
    let area = || Space::new().width(width).height(height);
    let mut layers = stack![
        container(area()).style(paint),
        container(area()).style(move |_| container::Style {
            background: Some(Background::Gradient(Gradient::Linear(light))),
            border: Border::default().rounded(radius),
            ..container::Style::default()
        }),
        svg(svg::Handle::from_memory(watermark(
            glyph, width, height, radius
        )))
        .width(width)
        .height(height)
        // White by tint: drawn untinted, the faded glyph comes out dark.
        .style(|_, _| svg::Style {
            color: Some(Color::WHITE)
        }),
    ];
    // The covers go first as the card narrows toward them, then the words.
    let shown = (1.0 - 3.0 * fold).max(0.0);
    if shown > 0.0 {
        // Two covers left of the glyph, the second over the first, tilted
        // apart as in Swift's `ShortcutCovers`.
        for (url, tilt, left, top) in urls
            .iter()
            .take(2)
            .zip([(-8.0_f32, 52.0, 12.0), (6.0, 30.0, 10.0)])
            .map(|(url, (tilt, right, top))| (url, tilt, width - right - COVER, top))
        {
            if let Some(handle) = covers.get(url) {
                layers = layers.push(
                    container(
                        iced::widget::image(handle.clone())
                            .width(COVER)
                            .height(COVER)
                            .content_fit(iced::ContentFit::Cover)
                            .border_radius(7.0)
                            .rotation(Radians(tilt.to_radians()))
                            .opacity(shown),
                    )
                    .padding(Padding {
                        left,
                        top,
                        ..Padding::ZERO
                    }),
                );
            }
        }
    }
    let words = fade(fold);
    if words > 0.0 {
        let words = column![
            text(title)
                .size(14)
                .font(theme::weight(Weight::Bold))
                .color(faded(Color::WHITE, words))
                .wrapping(text::Wrapping::None),
            text(subtitle)
                .size(12)
                .font(theme::weight(Weight::Semibold))
                .color(Color::from_rgba(1.0, 1.0, 1.0, 0.85 * words))
                .wrapping(text::Wrapping::None),
        ]
        .spacing(1);
        layers = layers.push(
            container(words)
                .padding(Padding::ZERO.left(12.0))
                .center_y(height)
                .clip(true),
        );
    }
    let ring = move |status| ring(selected, status == button::Status::Hovered);
    let card = container(
        button(layers)
            .padding(RING)
            .on_press(message)
            .style(move |_, status| button::Style {
                border: Border::default()
                    .rounded(radius + RING)
                    .width(RING)
                    .color(ring(status)),
                ..button::Style::default()
            }),
    )
    .padding([0.0, ROW_INSET - RING]);
    if fold >= 1.0 {
        crate::downloads::hint(card, title.to_owned())
    } else {
        card.into()
    }
}

/// `glyph` a little taller than the card, white at 30 %, tilted 18° left and pushed past the right
/// edge, inside a `width` × `height` card whose rounded corners cut it off.
fn watermark(glyph: &[u8], width: f32, height: f32, radius: f32) -> Vec<u8> {
    // 64 px over the 58 px card, pushed 10 px past its right edge.
    let size = height * 1.1;
    let (x, y) = (width - size * 0.84, height * 0.03);
    let (cx, cy) = (x + size / 2.0, y + size / 2.0);
    // The glyph's own document, placed as a nested `<svg>`.
    // Line glyphs drawn heavier, as Swift's `.semibold` symbol.
    let inner = String::from_utf8_lossy(glyph)
        .replacen(
            "<svg ",
            &format!(r#"<svg x="{x}" y="{y}" width="{size}" height="{size}" "#),
            1,
        )
        .replace(r#"stroke-width="2""#, r#"stroke-width="3""#);
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}"><clipPath id="card"><rect width="{width}" height="{height}" rx="{radius}"/></clipPath><g clip-path="url(#card)" opacity="0.3"><g transform="rotate(-18 {cx} {cy})">{inner}</g></g></svg>"#
    )
    .into_bytes()
}

/// A saved playlist, album, artist or podcast.
fn library_row<'a>(
    covers: &'a ui::Covers,
    item: &'a YTItem,
    subtitle: &'a str,
    fold: f32,
    selected: bool,
    message: Option<Message>,
) -> Element<'a, Message> {
    let radius = if matches!(item, YTItem::Artist(_)) {
        ROW_ART / 2.0
    } else {
        ui::THUMB_RADIUS
    };
    // Open, the row is washed as Home's is; folded, down to its cover, the
    // cover is ringed as the shortcut cards are. They cross while it folds.
    let alpha = fade(fold);
    let framed = move |content: Element<'a, Message>, hovered: bool| {
        container(content)
            .padding(RING)
            .style(move |_| container::Style {
                border: Border::default()
                    .rounded(radius + RING)
                    .width(RING)
                    .color(faded(ring(selected, hovered), 1.0 - alpha)),
                ..container::Style::default()
            })
    };
    let art = framed(
        ui::cover(covers, item.thumbnail_url(), ROW_ART, radius),
        false,
    );
    let subtitle = match (subtitle, item) {
        ("", YTItem::Playlist(_)) => "Playlist",
        ("", YTItem::Album(_)) => "Album",
        ("", YTItem::Artist(_)) => "Artist",
        ("", YTItem::Podcast(_)) => "Podcast",
        (subtitle, _) => subtitle,
    };
    // The open sidebar's inner width less the row's padding, the art and the gap.
    const TEXT: f32 = theme::SIDEBAR_WIDTH - 2.0 * SIDE - 2.0 * ROW_INSET - ROW_ART - 12.0;
    let words = column![
        text(ui::fit(item.title(), TEXT, 14.0))
            .size(14)
            .font(theme::weight(Weight::Medium))
            .color(faded(theme::text(), alpha))
            .wrapping(text::Wrapping::None),
        text(ui::fit(subtitle, TEXT, 12.0))
            .size(12)
            .color(faded(theme::secondary(), alpha))
            .wrapping(text::Wrapping::None),
    ]
    .spacing(1)
    // Padding, not row spacing, so folded the cover keeps its 40 px.
    .padding(Padding::ZERO.left(12.0 - RING));
    let content: Element<'a, Message> = row![art, words].align_y(Alignment::Center).into();
    let content = if selected {
        content
    } else {
        let ring = framed(Space::new().width(ROW_ART).height(ROW_ART).into(), true);
        iced::widget::hover(content, container(ring).center_y(Length::Fill))
    };
    let row = button(container(content).clip(true))
        .padding([4.0 - RING, ROW_INSET - RING])
        .width(Length::Fill)
        .on_press_maybe(message)
        .style(move |_, status| {
            let mut style = row_style(selected, status);
            if let Some(Background::Color(wash)) = &mut style.background {
                wash.a *= alpha;
            }
            style
        });
    if fold >= 1.0 {
        crate::downloads::hint(row, item.title().to_owned())
    } else {
        row.into()
    }
}

fn row_style(selected: bool, status: button::Status) -> button::Style {
    button::Style {
        background: if selected {
            Some(Background::Color(theme::pressed()))
        } else if status == button::Status::Hovered {
            Some(Background::Color(theme::hover()))
        } else {
            None
        },
        border: Border::default().rounded(theme::PILL),
        text_color: theme::text(),
        ..button::Style::default()
    }
}

/// A filter chip sized for the sidebar, at `alpha` while it folds.
fn small_chip<'a>(
    label: &'a str,
    selected: bool,
    alpha: f32,
    message: Message,
) -> Element<'a, Message> {
    button(text(label).size(12).font(theme::weight(Weight::Medium)))
        .padding([5, 8])
        .on_press(message)
        .style(move |_, status| button::Style {
            background: Some(Background::Color(faded(
                if selected {
                    theme::accent()
                } else if status == button::Status::Hovered {
                    theme::pressed()
                } else {
                    theme::hover()
                },
                alpha,
            ))),
            border: Border::default().rounded(theme::PILL),
            text_color: faded(
                if selected {
                    theme::background()
                } else {
                    theme::text()
                },
                alpha,
            ),
            ..button::Style::default()
        })
        .into()
}

/// The sidebar's New Playlist button, as tall as a filter chip.
fn plus_chip<'a>() -> Element<'a, Message> {
    crate::downloads::hint(
        button(container(ui::icon(crate::playlist_edit::icons::PLUS, 16.0)).center_x(Length::Fill))
            .padding([5, 0])
            .width(PLUS)
            .on_press(Message::PlaylistEdit(
                crate::playlist_edit::Msg::NewPlaylist,
            ))
            .style(|_, status| button::Style {
                background: Some(Background::Color(if status == button::Status::Hovered {
                    theme::pressed()
                } else {
                    theme::hover()
                })),
                border: Border::default().rounded(theme::PILL),
                ..button::Style::default()
            }),
        "New Playlist".to_owned(),
    )
}

/// A round glyph button with a tooltip.
/// `content` at the page's bottom right.
fn place(content: Element<'_, Message>) -> Element<'_, Message> {
    container(content)
        .padding(Padding {
            right: theme::CONTENT_RIGHT,
            bottom: theme::INSET,
            ..Padding::ZERO
        })
        .align_right(Length::Fill)
        .align_bottom(Length::Fill)
        .into()
}

/// The app icon with its note in the accent.
fn logo() -> Vec<u8> {
    let [r, g, b, _] = theme::accent().into_rgba8();
    String::from_utf8_lossy(include_bytes!("../assets/woofmusic.svg"))
        .replace("#007AFF", &format!("#{r:02X}{g:02X}{b:02X}"))
        .into_bytes()
}

/// A glass capsule with a chevron and the page it returns to, as iOS's.
fn back_button<'a>(label: &'static str) -> Element<'a, Message> {
    let button = button(
        container(
            row![
                ui::icon(crate::icons::BACK, 16.0),
                text(label)
                    .size(13)
                    .font(theme::weight(Weight::Medium))
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .center_y(Length::Fill),
    )
    .padding(Padding {
        top: 0.0,
        bottom: 0.0,
        left: 8.0,
        right: 14.0,
    })
    .height(CONTROL)
    .on_press(Message::Back)
    .style(|_, status| button::Style {
        background: match status {
            button::Status::Hovered => Some(Background::Color(theme::hover())),
            button::Status::Pressed => Some(Background::Color(theme::pressed())),
            _ => None,
        },
        border: Border::default().rounded(CONTROL / 2.0),
        text_color: theme::text(),
        ..button::Style::default()
    });
    ui::glass_hug(12, CONTROL / 2.0, container(button).center_y(CONTROL))
}

fn icon_button<'a>(glyph: &'static [u8], message: Message, label: &str) -> Element<'a, Message> {
    crate::downloads::hint(
        button(ui::icon(glyph, 20.0))
            .padding(7)
            .on_press(message)
            .style(|_, status| button::Style {
                background: match status {
                    button::Status::Hovered => Some(Background::Color(theme::hover())),
                    button::Status::Pressed => Some(Background::Color(theme::pressed())),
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
            background: Some(Background::Color(theme::pressed())),
            ..container::Style::default()
        }),
    )
    .padding([8, 8])
    .into()
}

fn note<'a>(line: &'a str, alpha: f32) -> Element<'a, Message> {
    container(text(line).size(13).color(faded(theme::secondary(), alpha)))
        .padding([6, 12])
        .into()
}

/// Glyphs, 24×24, white; `ui::icon` tints them.
pub(crate) mod icons {
    /// `house.fill`: roof and chimney over the house, door cut out.
    pub const HOME: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M2.6 11.4L12 3.5l9.4 7.9" fill="none" stroke="#fff" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/><rect x="16" y="3.4" width="2.6" height="4.9" rx=".6" fill="#fff"/><path fill="#fff" fill-rule="evenodd" d="M12 7.2l6 5.05v7.25a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 6 19.5v-7.25zM10.2 14.2h3.6v4.9h-3.6z"/></svg>"##;
    /// `flame.fill`, as iOS Explore: the inner flame cut out.
    pub const EXPLORE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" fill-rule="evenodd" d="M12 21c-3.9 0-6.6-2.7-6.6-6.4 0-3 1.9-5.1 3.5-6.9.9-1 1.7-2.3 1.8-3.8 2.6 1.4 4.3 3.9 4.4 6.4.7-.5 1.2-1.4 1.4-2.3 1.5 1.5 2.5 3.9 2.5 6.4C19 18.2 16.2 21 12 21zM12 19c-1.5 0-2.6-1.1-2.6-2.5 0-1.5 1.1-2.6 2.1-3.8 1.5.9 3.1 2.2 3.1 3.9 0 1.4-1.1 2.4-2.6 2.4z"/></svg>"##;
    pub const BELL: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 16.5V11a6 6 0 0 1 12 0v5.5l1.5 1.5h-15z"/><path d="M10 20.5a2 2 0 0 0 4 0"/></g></svg>"##;
    /// A window with its left column filled, as Home and Explore are
    /// filled: shows or hides the sidebar.
    pub const SIDEBAR: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" fill-rule="evenodd" d="M6.5 3.5h11a3.5 3.5 0 0 1 3.5 3.5v10a3.5 3.5 0 0 1-3.5 3.5h-11A3.5 3.5 0 0 1 3 17V7a3.5 3.5 0 0 1 3.5-3.5zM11 5.6v12.8h6.5a1.4 1.4 0 0 0 1.4-1.4V7a1.4 1.4 0 0 0-1.4-1.4z"/></svg>"##;
    /// `person.crop.circle.fill`.
    pub const PERSON: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" fill-rule="evenodd" d="M12 2a10 10 0 1 0 0 20a10 10 0 1 0 0-20zM12 5.9a3.6 3.6 0 1 0 0 7.2a3.6 3.6 0 1 0 0-7.2zM5.5 19.4c1.5-2.8 3.8-4.4 6.5-4.4s5 1.6 6.5 4.4A9.9 9.9 0 0 1 5.5 19.4z"/></svg>"##;
}
