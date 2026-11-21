//! The menu under the account badge (Swift `SettingsView`, which the
//! avatar opens): the account on top, opening the profile, then the
//! settings' categories, grouped as Swift's sections.

use iced::font::Weight;
use iced::widget::{Space, button, column, container, mouse_area, row, stack, text};
use iced::{Alignment, Background, Border, Element, Length, Padding, Size};

use crate::settings::Tab;
use crate::song_menu;
use crate::{Message, theme, ui};

const WIDTH: f32 = 260.0;
/// The account row: a 40 px photo and two lines.
const ACCOUNT: f32 = 56.0;
const FACE: f32 = 40.0;
/// The glass shader's id, apart from the song menu's.
const GLASS: u64 = 18;

/// Who is signed in, as the badge shows it.
pub struct Account<'a> {
    pub photo: Option<Element<'a, Message>>,
    pub name: &'a str,
    pub signed_in: bool,
}

/// The menu, its top right corner at `right` from the window's right edge
/// and `top` from its top. A click outside closes it.
pub fn view<'a>(account: Account<'a>, window: Size, right: f32, top: f32) -> Element<'a, Message> {
    let pick = |icon, label, tab| {
        song_menu::chevron_row(icon, label, Message::AccountMenuPick(Some(tab)))
    };
    let sections = vec![
        vec![pick(icons::PALETTE, "Appearance", Tab::Appearance)],
        vec![
            pick(icons::PLAY_CIRCLE, "Player", Tab::Player),
            pick(
                song_menu::icons::DOWNLOAD,
                "Downloads",
                Tab::Downloads,
            ),
        ],
        vec![
            pick(icons::GLOBE, "Content", Tab::Content),
            pick(song_menu::icons::QUOTE, "Lyrics", Tab::Lyrics),
        ],
        vec![pick(icons::PUZZLE, "Integrations", Tab::Integrations)],
    ];
    let (panel, width, _) = song_menu::frame(
        Some((account_row(account), ACCOUNT)),
        sections,
        WIDTH,
        GLASS,
        window,
    );
    let backdrop = mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
        .on_press(Message::AccountMenu(false))
        .on_right_press(Message::AccountMenu(false));
    let left = (window.width - right - width).max(theme::INSET);
    stack![
        backdrop,
        container(panel).padding(Padding {
            top,
            left,
            ..Padding::ZERO
        }),
    ]
    .into()
}

/// The photo, the name and what the account is: opens the profile.
fn account_row(account: Account<'_>) -> Element<'_, Message> {
    let face = account.photo.unwrap_or_else(|| {
        container(ui::icon(crate::shell::icons::PERSON, 22.0))
            .center(FACE)
            .style(|_| container::Style {
                background: Some(Background::Color(theme::PRESSED)),
                border: Border::default().rounded(FACE / 2.0),
                ..container::Style::default()
            })
            .into()
    });
    let (name, what) = if account.signed_in {
        (account.name, "YouTube Music")
    } else {
        ("Not Signed In", "Sign in to sync your library")
    };
    let words = column![
        text(ui::fit(name, WIDTH - FACE - 64.0, 15.0))
            .size(15)
            .font(theme::weight(Weight::Bold))
            .wrapping(text::Wrapping::None),
        text(what)
            .size(12)
            .color(theme::SECONDARY)
            .wrapping(text::Wrapping::None),
    ]
    .spacing(1)
    .width(Length::Fill);
    let content = row![
        face,
        words,
        ui::icon(song_menu::icons::FORWARD, 14.0).style(|_, _| iced::widget::svg::Style {
            color: Some(theme::SECONDARY)
        }),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    button(container(content).center_y(ACCOUNT).padding([0, 8]))
        .width(Length::Fill)
        .padding(0)
        .on_press(Message::AccountMenuPick(None))
        .style(|_, status| button::Style {
            background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                .then_some(Background::Color(theme::PRESSED)),
            border: Border::default().rounded(song_menu::ROW_RADIUS),
            text_color: theme::TEXT,
            ..button::Style::default()
        })
        .into()
}

/// How far below the window's top the menu opens: under the badge.
pub fn top() -> f32 {
    crate::title_bar::HEIGHT + theme::TITLE_HEIGHT * 0.5 + 24.0
}

/// Glyphs drawn for this menu, after SF Symbols' shapes.
mod icons {
    /// `paintpalette`.
    pub const PALETTE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="none" stroke="#fff" stroke-width="2" stroke-linejoin="round" d="M12 3.5c-4.9 0-8.5 3.6-8.5 8.2 0 4.3 3.4 7.8 7.9 7.8 1.4 0 2.1-.8 2.1-1.8 0-1.3-1.1-1.7-1.1-2.9 0-1 .8-1.6 1.8-1.6h2.2c2.4 0 4.1-1.6 4.1-4C20.5 6.3 16.8 3.5 12 3.5z"/><g fill="#fff"><circle cx="7.6" cy="11.5" r="1.4"/><circle cx="10" cy="7.6" r="1.4"/><circle cx="14.6" cy="7.6" r="1.4"/></g></svg>"##;
    /// `play.circle`.
    pub const PLAY_CIRCLE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5" fill="none" stroke="#fff" stroke-width="2"/><path fill="#fff" d="M10 8.4v7.2a.6.6 0 0 0 .9.5l5.7-3.6a.6.6 0 0 0 0-1l-5.7-3.6a.6.6 0 0 0-.9.5z"/></svg>"##;
    /// `globe`.
    pub const GLOBE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#fff" stroke-width="1.8"><circle cx="12" cy="12" r="8.5"/><ellipse cx="12" cy="12" rx="3.6" ry="8.5"/><path d="M3.5 12h17M5 7.5h14M5 16.5h14"/></g></svg>"##;
    /// `puzzlepiece.extension`.
    pub const PUZZLE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="none" stroke="#fff" stroke-width="2" stroke-linejoin="round" d="M5 8h3.2a2.3 2.3 0 1 1 4.6 0H16v3.2a2.3 2.3 0 1 1 0 4.6V19H12.8a2.3 2.3 0 1 0-4.6 0H5v-3.2a2.3 2.3 0 1 0 0-4.6z"/></svg>"##;
}
