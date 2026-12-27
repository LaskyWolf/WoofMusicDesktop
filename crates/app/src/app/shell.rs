//! The frame around every page: the top bar with its title, filters and
//! account, and the window's own buttons.

use crate::design::focus::button;
use iced::font::Weight;
use iced::widget::{Row, Space, column, container, mouse_area, row, scrollable, stack, text};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding, Point, Radians};
use trop::network::models::yt_item::YTItem;
use trop::settings::settings_store::LibrarySort;

use crate::glide::Glide;
use crate::pages::LibraryFilter;
use crate::popover::Popover;
use crate::stickers::{self, Art};
use crate::{
    App, Load, Message, Route, Session, home, offline, pages, search, theme, title_bar, ui,
    woof_look,
};

/// Height of the top bar's filters, Back button and account badge.
pub(crate) const CONTROL: f32 = 34.0;
/// Height of the account badge: it stands out from the buttons beside it.
const BADGE_HEIGHT: f32 = 44.0;
/// The account's photo in the badge, and what's before it, between it and the
/// name, and after that.
pub(crate) const FACE: f32 = BADGE_HEIGHT - 8.0;
const BADGE: [f32; 3] = [4.0, 10.0, 18.0];
/// Widest the account name in the badge gets, and its size.
const NAME_WIDTH: f32 = 140.0;
const NAME_SIZE: f32 = 15.0;
/// Between the badge and the window's buttons.
const BAR_GAP: f32 = 14.0;
/// The filters' glass ids, one per chip from here up.
const CHIP_GLASS: u64 = 200;
/// The glass id of the Library's sort button.
const SORT_GLASS: u64 = 199;
/// Id of the filters' sideways scroll.
pub(crate) const CHIPS_SCROLL: &str = "filters";
/// The bell's count of unseen notifications shows no more than this.
const MAX_COUNT: usize = 9;
const COUNT_HEIGHT: f32 = 16.0;
/// Between the Library shortcuts.
const SHORTCUT_GAP: f32 = 12.0;
/// How wide the filters fade out at the right.
const CHIPS_FADE: f32 = 36.0;

impl Route {
    /// The title the top bar shows over a top-level page. Pages with a
    /// header of their own (album, artist, playlist…) have none.
    pub fn title(&self) -> Option<&'static str> {
        match self {
            Route::Home => Some("Home"),
            Route::Explore | Route::Mood(_) => Some("Explore"),
            Route::Library => Some("Library"),
            Route::Profile => Some("Profile"),
            Route::SettingsTab(tab) => Some(tab.label()),
            Route::Equalizer => Some("Equalizer"),
            Route::History => Some("History"),
            Route::Search => Some("Search"),
            _ => None,
        }
    }
}

impl App {
    /// Over the page: Back, the title and its filters, then New Playlist, New
    /// Releases, History and the account. The empty parts move the window.
    pub(crate) fn top_bar(&self) -> Element<'_, Message> {
        let mut left = row![].spacing(14).align_y(Alignment::Center);
        if let Some(label) = self.back_label() {
            left = left.push(back_button(label));
        }
        if let Some(title) = self.route().title() {
            // The results page is named after what was searched.
            let title = match self.route() {
                Route::Search => self.search.submitted(),
                _ => title,
            };
            let size = if self.dock().small { 24.0 } else { 28.0 };
            let offline = match self.route() {
                Route::Home => self.offline_title,
                _ => Glide::at(0.0),
            };
            let is_live = self.offline_home_shows();
            left = left.push(drag(offline::home_title(title, size, offline, is_live)));
        }
        let left = left.push(self.filters());
        row![
            stack![
                drag(Space::new().width(Length::Fill).height(title_bar::HEIGHT)),
                container(left)
                    .padding(Padding::ZERO.left(theme::GUTTER))
                    .center_y(title_bar::HEIGHT),
            ]
            .width(Length::Fill),
            self.account_buttons(),
            Space::new().width(title_bar::BUTTONS + theme::INSET),
        ]
        .spacing(BAR_GAP)
        .height(title_bar::HEIGHT)
        .align_y(Alignment::Center)
        .into()
    }

    /// The window's buttons, over everything. Over the full player its way
    /// back too, the space between moving the window.
    pub(crate) fn window_bar(&self) -> Element<'_, Message> {
        let buttons = title_bar::buttons(self.maximized).map(Message::TitleBar);
        let mut bar = row![].align_y(Alignment::Center);
        if self.now_playing && self.player.song().is_some() {
            bar = bar
                .push(Space::new().width(theme::GUTTER))
                .push(back_button(self.player_back_label()))
                .push(drag(
                    Space::new().width(Length::Fill).height(title_bar::HEIGHT),
                ));
        }
        container(bar.push(buttons).push(Space::new().width(theme::INSET)))
            .align_right(Length::Fill)
            .center_y(title_bar::HEIGHT)
            .into()
    }

    /// The page's filters beside its title: Home's moods, Explore's genres,
    /// Library's kinds. They scroll sideways and fade out
    /// where there's no more room.
    fn filters(&self) -> Element<'_, Message> {
        let chips: Vec<Element<'_, Message>> = match self.route() {
            Route::Home => home::chips(self),
            Route::Explore | Route::Mood(_) => match &self.explore {
                Some(Load::Loaded(sections)) => {
                    let mood = match self.route() {
                        Route::Mood(mood) => Some(mood),
                        _ => None,
                    };
                    pages::genre_chips(sections, self.explore_family.as_deref(), mood)
                }
                _ => Vec::new(),
            },
            Route::Library => self.library_chips(),
            _ => Vec::new(),
        };
        if chips.is_empty() {
            return Space::new().into();
        }
        // Frosted, since the page scrolls under them.
        let chips =
            Row::with_children(chips.into_iter().enumerate().map(|(index, chip)| {
                ui::glass_hug(CHIP_GLASS + index as u64, CONTROL / 2.0, chip)
            }))
            .spacing(8)
            // The last one scrolls clear of the fade.
            .padding(Padding::ZERO.right(CHIPS_FADE));
        let chips = scrollable(chips)
            .id(CHIPS_SCROLL)
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::hidden(),
            ))
            .width(Length::Shrink);
        // A mouse wheel only turns up and down: that moves the chips sideways.
        let chips = mouse_area(crate::design::drag::drag(chips))
            .on_scroll(|delta| Message::Home(home::Msg::ChipsWheel(delta)));
        let chips = stack![
            chips,
            container(crate::fade::right(CHIPS_FADE, self.wash_look())).align_right(Length::Fill),
        ];
        if *self.route() != Route::Library {
            return chips.into();
        }
        // The filters take the room that is left, so they fade out before it.
        row![container(chips).width(Length::Fill), self.sort_button()]
            .align_y(Alignment::Center)
            .into()
    }

    /// The order of every shelf in the Library: a click changes to the other
    /// one. A round button that matches the filters.
    fn sort_button(&self) -> Element<'_, Message> {
        let (now, next) = match self.settings.prefs.library_sort {
            LibrarySort::Saved => ("recently saved", LibrarySort::Name),
            LibrarySort::Name => ("name", LibrarySort::Saved),
        };
        let sort = button(container(ui::icon(icons::SORT, 17.0)).center(Length::Fill))
            .padding(0)
            .width(CONTROL)
            .height(CONTROL)
            .on_press(Message::Library(crate::library::Msg::Sort(next)))
            .style(|_, status| button::Style {
                background: Some(Background::Color(match status {
                    button::Status::Hovered => theme::pressed(),
                    _ => theme::hover(),
                })),
                border: Border::default().rounded(CONTROL / 2.0),
                ..button::Style::default()
            });
        let sort = ui::glass_hug(SORT_GLASS, CONTROL / 2.0, sort);
        crate::downloads::downloads::hint(sort, format!("Sorted by {now}"))
    }

    /// New Playlist for an account, New Releases, History and the account.
    fn account_buttons(&self) -> Element<'_, Message> {
        let bell = stack![icon_button(
            // ponytail: swings around its middle, since iced can't turn it from its top.
            ui::icon(icons::BELL, 20.0).rotation(Radians(self.feeds.bell_angle().to_radians())),
            self.popover_button(Popover::Notifications),
            "Notifications"
        )];
        // Swift `bellLabel`'s capsule, on its corner.
        let count = match self.feeds.unseen() {
            0 => None,
            unseen @ 1..=MAX_COUNT => Some(unseen.to_string()),
            _ => Some(format!("{MAX_COUNT}+")),
        };
        let bell = bell.push(count.map(unseen_badge));
        // Home and Explore show what's new, not what's yours.
        let account = matches!(self.session, Session::SignedIn(_))
            && !matches!(self.route(), Route::Home | Route::Explore);
        let new_playlist = account.then(|| {
            let message = match self.popover_button(Popover::NewPlaylist) {
                Message::Popover(Some(_)) => {
                    Message::PlaylistEdit(crate::playlist_edit::Msg::NewPlaylist(Vec::new()))
                }
                close => close,
            };
            icon_button(
                ui::icon(crate::song_menu::icons::PLUS, 20.0),
                message,
                "New Playlist",
            )
        });
        row![]
            .push(new_playlist)
            .push(bell)
            .push(icon_button(
                ui::icon(search::icons::HISTORY, 20.0),
                Message::Navigate(Route::History),
                "History",
            ))
            .push(Space::new().width(4))
            .push(self.profile_badge())
            .spacing(4)
            .align_y(Alignment::Center)
            .into()
    }

    /// What a click on `popover`'s button does: open it, or close it again.
    fn popover_button(&self, popover: Popover) -> Message {
        Message::Popover((self.popovers.open != Some(popover)).then_some(popover))
    }

    /// A chip for each kind the library has: an empty filter shows nothing.
    fn library_chips(&self) -> Vec<Element<'_, Message>> {
        let (Session::SignedIn(_), Some(Load::Loaded(library))) = (&self.session, &self.library)
        else {
            return Vec::new();
        };
        LibraryFilter::ALL
            .into_iter()
            .filter(|(kind, _)| !items_of(library, *kind).is_empty())
            .map(|(kind, label)| {
                ui::chip(
                    label,
                    self.library_filter == Some(kind),
                    Message::LibraryFilter(kind),
                )
            })
            .collect()
    }

    /// Liked Songs, My Top 100 and Downloads in a column beside a page. It
    /// stays while the page scrolls (Swift `sideColumn`).
    pub(crate) fn side_shortcuts<'a>(
        &self,
        library: &'a crate::services::Library,
    ) -> Element<'a, Message> {
        let side = self.side();
        let stickers = column(shortcuts(library).map(|card| side_shortcut(card, side)))
            .spacing(SHORTCUT_GAP)
            .width(side.width);
        container(stickers)
            .padding(
                Padding::ZERO
                    .top(ui::CONTENT_PADDING.top)
                    .left(theme::GUTTER),
            )
            .into()
    }

    /// Width of the content of the page beside them.
    pub(crate) fn width_beside_shortcuts(&self) -> f32 {
        self.page_width() - self.side().width - theme::GUTTER
    }

    pub(crate) fn side(&self) -> &'static Side {
        if self.dock().small {
            &SMALL_SIDE
        } else {
            &SIDE
        }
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

    /// The account, for the top of its card.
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
    /// for a guest. Opens its card, with Settings.
    fn profile_badge(&self) -> Element<'_, Message> {
        // Drawn as the dock is: black on its white glass in the light theme.
        self.badge_on_glass()
    }

    fn badge_on_glass(&self) -> Element<'_, Message> {
        let (photo, name) = self.who();
        let face: Element<'_, Message> = match photo {
            Some(url) => ui::cover(&self.covers, Some(url), FACE, FACE / 2.0),
            None => container(ui::icon(icons::PERSON, 20.0))
                .center(FACE)
                .style(|_| container::Style {
                    background: Some(Background::Color(theme::pressed())),
                    border: Border::default().rounded(FACE / 2.0),
                    ..container::Style::default()
                })
                .into(),
        };
        let open = self.popovers.open == Some(Popover::Account);
        let badge = button(
            row![
                face,
                text(ui::fit(name, NAME_WIDTH, NAME_SIZE))
                    .size(NAME_SIZE)
                    .font(theme::weight(Weight::Medium))
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(BADGE[1])
            .align_y(Alignment::Center),
        )
        .padding(Padding {
            top: 4.0,
            bottom: 4.0,
            left: BADGE[0],
            right: BADGE[2],
        })
        .height(BADGE_HEIGHT)
        .on_press(self.popover_button(Popover::Account))
        .style(move |_, status| button::Style {
            background: (open || status == button::Status::Hovered)
                .then_some(Background::Color(theme::hover())),
            border: Border::default().rounded(BADGE_HEIGHT / 2.0),
            text_color: theme::text(),
            ..button::Style::default()
        });
        // The dock bar's glass, and its shadow.
        stack![badge]
            .push_under(crate::dock::bar_surface(8, BADGE_HEIGHT / 2.0))
            .into()
    }

    /// The middle of the photo in the badge.
    pub(crate) fn badge_face(&self) -> Point {
        let name = ui::width(&ui::fit(self.who().1, NAME_WIDTH, NAME_SIZE), NAME_SIZE);
        let after = title_bar::BUTTONS + theme::INSET + BAR_GAP + BADGE[2] + name + BADGE[1];
        Point::new(
            self.window.width - after - FACE / 2.0,
            title_bar::HEIGHT / 2.0,
        )
    }
}

/// `content`, moving the window when dragged.
fn drag<'a>(content: impl Into<Element<'a, title_bar::Message>>) -> Element<'a, Message> {
    title_bar::drag_area(content).map(Message::TitleBar)
}

/// What a shortcut card shows.
pub(crate) struct Shortcut<'a> {
    pub title: &'a str,
    pub subtitle: String,
    pub art: Art,
    /// How far its sticker leans, in degrees.
    pub tilt: f32,
    pub tint: Color,
    pub urls: &'a [String],
    pub has_songs: bool,
    pub route: Route,
}

/// Liked Songs, My Top 100 and Downloads.
pub(crate) fn shortcuts(library: &crate::services::Library) -> [Shortcut<'_>; 3] {
    let songs = |n: i64| format!("{n} song{}", if n == 1 { "" } else { "s" });
    [
        Shortcut {
            title: "Liked Songs",
            subtitle: songs(library.liked_count),
            art: stickers::HEART,
            tilt: -6.0,
            tint: Color::from_rgb8(0xFF, 0x2D, 0x55),
            urls: &library.liked_covers,
            has_songs: library.liked_count > 0,
            route: Route::LikedSongs,
        },
        Shortcut {
            title: "My Top 100",
            subtitle: "Most played".to_owned(),
            art: stickers::TROPHY,
            tilt: 5.0,
            tint: Color::from_rgb8(0xFF, 0x95, 0x00),
            urls: &library.top_covers,
            has_songs: !library.top_covers.is_empty(),
            route: Route::TopSongs,
        },
        Shortcut {
            title: "Downloads",
            subtitle: match library.downloaded_count {
                _ if crate::downloads::downloads::is_adding() => "Adding songs…".to_owned(),
                0 => "Offline".to_owned(),
                n => songs(n),
            },
            art: stickers::DOWNLOAD,
            tilt: -4.0,
            tint: Color::from_rgb8(0xA8, 0x84, 0xFF),
            urls: &library.downloaded_covers,
            has_songs: library.downloaded_count > 0,
            route: Route::Downloads,
        },
    ]
}

/// The column of shortcuts beside Library's page.
pub(crate) struct Side {
    width: f32,
    sticker: f32,
    name: f32,
}

/// As wide as Swift's beside its 64 pt stickers, and the sizes of its own
/// Library's when there's less room.
const SIDE: Side = Side {
    width: 300.0,
    sticker: 112.0,
    name: 18.0,
};
const SMALL_SIDE: Side = Side {
    width: 222.0,
    sticker: 72.0,
    name: 14.0,
};
/// Swift `LibraryShortcuts` in landscape: a tilted sticker, with its name and
/// a line beside it.
fn side_shortcut<'a>(card: Shortcut<'a>, side: &Side) -> Element<'a, Message> {
    const PADDING: f32 = 6.0;
    const GAP: f32 = 6.0;
    let room = side.width - 2.0 * PADDING - side.sticker - GAP;
    let picture = woof_look::overhang(
        stickers::sticker(card.art, side.sticker, card.tilt),
        side.sticker * (stickers::ROOM - 1.0) / 2.0,
    );
    let words = column![
        woof_look::sticker_label(card.title, Color::WHITE, side.name, 0.0, room, 1.0),
        container(text(card.subtitle).size(13).color(theme::secondary()))
            .padding(Padding::ZERO.left(4)),
    ]
    .spacing(4);
    let content = row![picture, words]
        .spacing(GAP)
        .align_y(Alignment::Center)
        .width(side.width - 2.0 * PADDING);
    ui::clickable(content, Some(Message::Navigate(card.route)), PADDING)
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

fn icon_button<'a>(
    icon: iced::widget::Svg<'a>,
    message: Message,
    label: &str,
) -> Element<'a, Message> {
    crate::downloads::downloads::hint(
        button(icon)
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

pub(crate) fn items_of(
    library: &crate::services::Library,
    kind: LibraryFilter,
) -> &[(YTItem, String)] {
    match kind {
        LibraryFilter::Playlists => &library.playlists,
        LibraryFilter::Albums => &library.albums,
        LibraryFilter::Artists => &library.artists,
        LibraryFilter::Podcasts => &library.podcasts,
    }
}

/// Glyphs, 24×24, white; `ui::icon` tints them.
pub(crate) mod icons {
    /// `house.fill`: roof and chimney over the house, door cut out.
    pub const HOME: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M2.6 11.4L12 3.5l9.4 7.9" fill="none" stroke="#fff" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/><rect x="16" y="3.4" width="2.6" height="4.9" rx=".6" fill="#fff"/><path fill="#fff" fill-rule="evenodd" d="M12 7.2l6 5.05v7.25a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 6 19.5v-7.25zM10.2 14.2h3.6v4.9h-3.6z"/></svg>"##;
    /// `flame.fill`, as iOS Explore: the inner flame cut out.
    pub const EXPLORE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" fill-rule="evenodd" d="M12 21c-3.9 0-6.6-2.7-6.6-6.4 0-3 1.9-5.1 3.5-6.9.9-1 1.7-2.3 1.8-3.8 2.6 1.4 4.3 3.9 4.4 6.4.7-.5 1.2-1.4 1.4-2.3 1.5 1.5 2.5 3.9 2.5 6.4C19 18.2 16.2 21 12 21zM12 19c-1.5 0-2.6-1.1-2.6-2.5 0-1.5 1.1-2.6 2.1-3.8 1.5.9 3.1 2.2 3.1 3.9 0 1.4-1.1 2.4-2.6 2.4z"/></svg>"##;
    pub const BELL: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 16.5V11a6 6 0 0 1 12 0v5.5l1.5 1.5h-15z"/><path d="M10 20.5a2 2 0 0 0 4 0"/></g></svg>"##;
    /// `person.crop.circle.fill`.
    pub const PERSON: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" fill-rule="evenodd" d="M12 2a10 10 0 1 0 0 20a10 10 0 1 0 0-20zM12 5.9a3.6 3.6 0 1 0 0 7.2a3.6 3.6 0 1 0 0-7.2zM5.5 19.4c1.5-2.8 3.8-4.4 6.5-4.4s5 1.6 6.5 4.4A9.9 9.9 0 0 1 5.5 19.4z"/></svg>"##;
    /// Two records in their sleeves: the library.
    pub const LIBRARY: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M7.5 3.6h9M5.5 6.6h13" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/><path fill="#fff" fill-rule="evenodd" d="M6.6 9.2h10.8A2.6 2.6 0 0 1 20 11.8v6.4a2.6 2.6 0 0 1-2.6 2.6H6.6A2.6 2.6 0 0 1 4 18.2v-6.4a2.6 2.6 0 0 1 2.6-2.6zm7.9 2.3l-4.3 1v3.6a1.5 1.5 0 1 0 1.2 1.5v-3.2l1.9-.5v1.6a1.5 1.5 0 1 0 1.2 1.5z"/></svg>"##;
    /// Four tiles of different sizes: the board.
    pub const BOARD: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="#fff"><rect x="3.5" y="3.5" width="9.5" height="9.5" rx="2.6"/><rect x="15" y="3.5" width="5.5" height="9.5" rx="2.2"/><rect x="3.5" y="15" width="5.5" height="5.5" rx="2.2"/><rect x="11" y="15" width="9.5" height="5.5" rx="2.2"/></g></svg>"##;
    /// `arrow.up.arrow.down`.
    pub const SORT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M8 19V5M4 9l4-4 4 4M16 5v14M12 15l4 4 4-4" fill="none" stroke="#fff" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;
    /// Two arrows apart: the whole window.
    pub const EXPAND: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M14 4.5h5.5V10M19.5 4.5L13.5 10.5M10 19.5H4.5V14M4.5 19.5l6-6" fill="none" stroke="#fff" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;
    pub const UP: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M5.5 15l6.5-6.5 6.5 6.5" fill="none" stroke="#fff" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;
    pub const DOWN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M5.5 9l6.5 6.5L18.5 9" fill="none" stroke="#fff" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;
}

/// The count of unseen releases in its capsule, on the bell's corner.
fn unseen_badge<'a>(count: String) -> Element<'a, Message> {
    let width = if count.len() == 1 {
        Length::Fixed(COUNT_HEIGHT)
    } else {
        Length::Shrink
    };
    let count = container(
        text(count)
            .size(10)
            .line_height(1.0)
            .font(theme::weight(Weight::Bold))
            .color(Color::WHITE),
    )
    .center_y(COUNT_HEIGHT)
    .align_x(Alignment::Center)
    .width(width)
    .padding([0, 4])
    .style(|_| {
        crate::dock::fill(
            crate::tiles::under_white(theme::accent()),
            COUNT_HEIGHT / 2.0,
        )
    });
    container(count).align_right(Length::Fill).into()
}
