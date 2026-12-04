//! The rows, switches and buttons every section is built from.

use iced::widget::column;

use super::*;

/// A label and a slider on one row.
pub(super) fn slider_row<'a>(
    label: String,
    range: std::ops::RangeInclusive<f64>,
    value: f64,
    step: f64,
    change: impl Fn(f64) -> crate::Message + 'a,
) -> Element<'a, crate::Message> {
    row![
        text(label).size(14).width(Length::Fixed(190.0)),
        slider(range, value, change)
            .step(step)
            .style(crate::seek_style),
    ]
    .spacing(16)
    .padding([14, 18])
    .align_y(Alignment::Center)
    .into()
}

/// Rows on one rounded surface, a hairline between each.
/// A group's corners; a row's wash rounds the same.
pub(crate) const GROUP_RADIUS: f32 = 16.0;

pub(crate) fn group(rows: Vec<Element<'_, crate::Message>>) -> Element<'_, crate::Message> {
    let mut list = column![];
    for (i, row) in rows.into_iter().enumerate() {
        if i > 0 {
            list = list.push(divider());
        }
        list = list.push(row);
    }
    container(list)
        .style(|_| container::Style {
            background: Some(Background::Color(theme::placeholder())),
            border: Border::default().rounded(GROUP_RADIUS),
            ..container::Style::default()
        })
        .into()
}

pub(super) fn divider<'a>() -> Element<'a, crate::Message> {
    container(Space::new().width(Length::Fill).height(1))
        .padding([0, 18])
        .style(|_| container::Style {
            background: Some(Background::Color(theme::hover())),
            ..container::Style::default()
        })
        .into()
}

/// A setting: its name and details on the left, its control on the right.
pub(crate) fn setting<'a>(
    title: impl text::IntoFragment<'a>,
    detail: Element<'a, crate::Message>,
    control: Option<Element<'a, crate::Message>>,
) -> Element<'a, crate::Message> {
    row![
        column![
            text(title).size(15).font(theme::weight(Weight::Medium)),
            detail,
        ]
        .spacing(4)
        .width(Length::Fill),
    ]
    .push(control)
    .spacing(24)
    .padding([16, 18])
    .align_y(Alignment::Center)
    .into()
}

pub(crate) fn caption<'a>(line: impl text::IntoFragment<'a>) -> Element<'a, crate::Message> {
    text(line).size(13).color(theme::secondary()).into()
}

pub(crate) fn error_text<'a>(error: impl text::IntoFragment<'a>) -> Element<'a, crate::Message> {
    text(error)
        .size(13)
        .color(theme::readable(theme::CLOSE))
        .into()
}

pub(super) fn switch<'a>(on: bool, action: fn(bool) -> Action) -> Element<'a, crate::Message> {
    toggle(on, move |on| {
        crate::Message::Settings(Message::Set(action(on)))
    })
}

pub(crate) fn toggle<'a>(
    on: bool,
    message: impl Fn(bool) -> crate::Message + 'a,
) -> Element<'a, crate::Message> {
    toggler(on)
        .on_toggle(message)
        .size(22)
        .style(toggle_style)
        .into()
}

/// A switch with the white knob of iOS.
pub(crate) fn toggle_style(theme: &iced::Theme, status: toggler::Status) -> toggler::Style {
    let on = matches!(
        status,
        toggler::Status::Active { is_toggled: true }
            | toggler::Status::Hovered { is_toggled: true }
    );
    toggler::Style {
        background: Background::Color(if on {
            theme::accent()
        } else {
            theme::pressed()
        }),
        foreground: Background::Color(Color::WHITE),
        background_border_width: 0.0,
        foreground_border_width: 0.0,
        ..toggler::default(theme, status)
    }
}

pub(super) fn quiet_button<'a>(
    label: &'a str,
    message: Option<Message>,
) -> Element<'a, crate::Message> {
    pill(label, message.map(crate::Message::Settings))
}

/// The light pill of `ui::pill_button`, dimmed while it does nothing.
pub(crate) fn pill<'a>(
    label: &'a str,
    message: Option<crate::Message>,
) -> Element<'a, crate::Message> {
    button(text(label).size(14).font(theme::weight(Weight::Medium)))
        .padding([8, 16])
        .on_press_maybe(message)
        .style(|_, status| button::Style {
            background: Some(Background::Color(match status {
                button::Status::Hovered => theme::pressed(),
                _ => theme::hover(),
            })),
            border: Border::default().rounded(crate::theme::PILL),
            text_color: match status {
                button::Status::Disabled => Color {
                    a: 0.4,
                    ..theme::text()
                },
                _ => theme::text(),
            },
            ..button::Style::default()
        })
        .into()
}

pub(super) const CHECK: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M5 12.5l4.5 4.5L19 7.5" fill="none" stroke="#fff" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;

/// A setting with only a name and its control.
pub(super) fn plain<'a>(
    title: impl text::IntoFragment<'a>,
    control: Element<'a, crate::Message>,
) -> Element<'a, crate::Message> {
    row![
        text(title)
            .size(15)
            .font(theme::weight(Weight::Medium))
            .width(Length::Fill),
        control,
    ]
    .spacing(24)
    .padding([14, 18])
    .align_y(Alignment::Center)
    .into()
}

/// Titled groups, each with an optional line under its title.
pub(crate) fn sections<'a>(
    list: Vec<(&'a str, &'a str, Element<'a, crate::Message>)>,
) -> Element<'a, crate::Message> {
    let mut page = column![];
    for (index, (title, detail, body)) in list.into_iter().enumerate() {
        if index > 0 {
            page = page.push(Space::new().height(32));
        }
        if !title.is_empty() {
            page = page.push(ui::section_title(title));
        }
        if !detail.is_empty() {
            page = page.push(Space::new().height(4)).push(caption(detail));
        }
        if !title.is_empty() || !detail.is_empty() {
            page = page.push(Space::new().height(12));
        }
        page = page.push(body);
    }
    page.into()
}

/// A pill like the Library filters: white when selected.
pub(crate) fn chip<'a>(
    label: impl text::IntoFragment<'a>,
    selected: bool,
    message: crate::Message,
) -> Element<'a, crate::Message> {
    button(text(label).size(14).font(theme::weight(Weight::Medium)))
        .padding([7, 16])
        .on_press(message)
        .style(move |_, status| button::Style {
            background: Some(Background::Color(match (selected, status) {
                (true, _) => theme::text(),
                (false, button::Status::Hovered) => theme::pressed(),
                (false, _) => theme::hover(),
            })),
            border: Border::default().rounded(crate::theme::PILL),
            text_color: if selected {
                theme::background()
            } else {
                theme::text()
            },
            ..button::Style::default()
        })
        .into()
}

/// One choice of a few, as touching segments on one track.
pub(super) fn segmented<'a>(
    options: impl IntoIterator<Item = (&'a str, bool, crate::Message)>,
) -> Element<'a, crate::Message> {
    let segments = row(options.into_iter().map(|(label, selected, message)| {
        button(text(label).size(13).font(theme::weight(Weight::Medium)))
            .padding([6, 12])
            .on_press(message)
            .style(move |_, status| button::Style {
                background: match (selected, status) {
                    (true, _) => Some(Background::Color(theme::text())),
                    (false, button::Status::Hovered) => Some(Background::Color(theme::hover())),
                    _ => None,
                },
                border: Border::default().rounded(crate::theme::PILL),
                text_color: if selected {
                    theme::background()
                } else {
                    theme::text()
                },
                ..button::Style::default()
            })
            .into()
    }))
    .spacing(2);
    container(segments)
        .padding(3)
        .style(|_| container::Style {
            background: Some(Background::Color(theme::hover())),
            border: Border::default().rounded(crate::theme::PILL),
            ..container::Style::default()
        })
        .into()
}

/// Moves a lyrics source up or down; dimmed at the end of the list.
pub(super) fn arrow_button<'a>(
    glyph: &'static [u8],
    message: Option<crate::Message>,
) -> Element<'a, crate::Message> {
    crate::transport_button(glyph, 18.0, message).into()
}

pub(crate) fn pick_style(_: &iced::Theme, status: pick_list::Status) -> pick_list::Style {
    pick_list::Style {
        text_color: theme::text(),
        placeholder_color: theme::secondary(),
        handle_color: theme::secondary(),
        background: Background::Color(match status {
            pick_list::Status::Hovered | pick_list::Status::Opened { .. } => theme::pressed(),
            pick_list::Status::Active => theme::hover(),
        }),
        border: Border::default().rounded(crate::theme::PILL),
    }
}

pub(crate) fn menu_style(_: &iced::Theme) -> iced::overlay::menu::Style {
    iced::overlay::menu::Style {
        background: Background::Color(theme::menu()),
        border: Border::default().rounded(crate::theme::PILL),
        text_color: theme::text(),
        selected_text_color: theme::background(),
        selected_background: Background::Color(theme::text()),
        shadow: iced::Shadow::default(),
    }
}
