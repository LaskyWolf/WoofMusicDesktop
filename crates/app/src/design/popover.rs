//! What the top bar's buttons and Devices open: a card of the menus' glass
//! that grows out of the click.

use std::time::Duration;

use crate::design::focus::button;
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, Widget, mouse, overlay, renderer};
use iced::font::Weight;
use iced::widget::{Space, column, container, mouse_area, opaque, row, scrollable, text};
use iced::{
    Alignment, Background, Border, Element, Event, Length, Padding, Point, Rectangle, Size, Task,
    Theme, Vector,
};

use crate::frame::{at, between};
use crate::glide::Glide;
use crate::settings::{Tab, icons};
use crate::{
    App, Message, Route, Session, dock, pages, playlist_edit, settings, song_menu, theme,
    title_bar, ui, woof_look,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Popover {
    NewPlaylist,
    Notifications,
    Account,
    Devices,
    Shortcuts,
}

impl Popover {
    pub fn width(self) -> f32 {
        match self {
            Popover::NewPlaylist | Popover::Notifications => 380.0,
            Popover::Devices => 340.0,
            Popover::Shortcuts => 420.0,
            Popover::Account => 300.0,
        }
    }
}

pub struct Popovers {
    pub open: Option<Popover>,
    /// The one drawn: open, or closing.
    shown: Popover,
    /// The click it grows out of.
    press: Point,
    grown: Glide,
}

impl Default for Popovers {
    fn default() -> Self {
        Self {
            open: None,
            shown: Popover::Account,
            press: Point::ORIGIN,
            grown: Glide::at(0.0),
        }
    }
}

impl Popovers {
    pub fn moving(&self) -> bool {
        self.grown.moving()
    }
}

const GROW: Duration = Duration::from_millis(420);
const GLASS: u64 = 6;
/// Between the click and a card above it.
const ABOVE: f32 = 24.0;
/// The account photo.
const FACE: f32 = 44.0;

impl App {
    /// Opens `to` in place of what's open, or closes it.
    pub(crate) fn show_popover(&mut self, to: Option<Popover>) -> Task<Message> {
        let popovers = &mut self.popovers;
        if popovers.open == to {
            return Task::none();
        }
        if let Some(popover) = to {
            popovers.shown = popover;
            popovers.press = self.press;
            popovers.grown = Glide::at(0.0);
        }
        popovers.open = to;
        popovers
            .grown
            .go(if to.is_some() { 1.0 } else { 0.0 }, GROW);
        let notifications = to == Some(Popover::Notifications);
        self.feeds.show_activity(notifications);
        match to {
            Some(Popover::Notifications) if matches!(self.session, Session::SignedIn(_)) => {
                self.feeds.enter_activity(&self.services)
            }
            Some(Popover::NewPlaylist) => {
                iced::widget::operation::focus(playlist_edit::NEW_PLAYLIST_INPUT)
            }
            _ => Task::none(),
        }
    }

    /// The open card, over what closes it. The top bar stays in reach.
    pub(crate) fn popover_layers(&self) -> Vec<Element<'_, Message>> {
        let popovers = &self.popovers;
        let mut layers = Vec::new();
        if popovers.open.is_some() {
            let below = Rectangle::new(
                Point::new(0.0, title_bar::HEIGHT),
                Size::new(
                    self.window.width,
                    (self.window.height - title_bar::HEIGHT).max(0.0),
                ),
            );
            let outside = Space::new().width(Length::Fill).height(Length::Fill);
            layers.push(at(
                below,
                opaque(mouse_area(outside).on_press(Message::Popover(None))),
            ));
        } else if !popovers.moving() {
            return layers;
        }
        let content = match popovers.shown {
            Popover::NewPlaylist => playlist_edit::new_playlist(&self.playlist_edit),
            Popover::Notifications => self.notifications(),
            Popover::Account => account(self.account()),
            Popover::Devices => self.devices_card(),
            Popover::Shortcuts => crate::shortcuts::card(),
        };
        let width = popovers
            .shown
            .width()
            .min(self.window.width - 2.0 * theme::INSET);
        let grown = popovers.grown.value();
        let x = (popovers.press.x - width / 2.0)
            .min(self.window.width - theme::INSET - width)
            .max(theme::INSET);
        // Under the top bar, or over a button further down.
        let upward = popovers.press.y > self.window.height / 2.0;
        let (edge, end) = if upward {
            let edge = popovers.press.y - ABOVE;
            (edge, title_bar::HEIGHT)
        } else {
            // Ends above the dock, so the bar stays in sight.
            (title_bar::HEIGHT, self.dock().bar.y - theme::INSET)
        };
        layers.push(
            Grow {
                from: Rectangle::new(popovers.press, Size::ZERO),
                at: Point::new(x, edge),
                upward,
                room: Size::new(width, (end - edge).abs()),
                grown,
                surface: dock::surface(GLASS, song_menu::RADIUS * grown),
                content,
            }
            .into(),
        );
        layers
    }

    /// The new releases, and why there are none.
    fn notifications(&self) -> Element<'_, Message> {
        let empty = |title, line, action| {
            container(woof_look::empty(
                woof_look::Page::Notifications,
                title,
                line,
                action,
            ))
            .padding([24, 20])
            .center_x(Length::Fill)
            .into()
        };
        if !matches!(self.session, Session::SignedIn(_)) {
            return empty(
                "Sign In First",
                "New releases from the artists you follow show up here.",
                Some(ui::pill_button("Sign In", Message::Tab(Route::Library))),
            );
        }
        let list = match self.feeds.activity.as_deref() {
            None => container(text("Loading…").color(theme::secondary()))
                .padding([12, 8])
                .into(),
            Some([]) => {
                return empty(
                    "No Notifications",
                    "New releases from the artists you follow show up here.",
                    None,
                );
            }
            Some(items) => pages::activity(&self.covers, &self.feeds, items),
        };
        column![
            container(
                text("Notifications")
                    .size(18)
                    .font(theme::weight(Weight::Bold))
            )
            .padding(Padding::from([8, 8]).top(10)),
            scrollable(list)
                .direction(scrollable::Direction::Vertical(
                    scrollable::Scrollbar::hidden(),
                ))
                .width(Length::Fill),
        ]
        .padding(song_menu::PAD)
        .into()
    }
}

/// Swift `SettingsView`: the account, opening the profile, then the
/// categories in Swift's sections.
fn account(account: settings::Account<'_>) -> Element<'_, Message> {
    let who = who(account);
    let tab = |icon, tab: Tab| {
        song_menu::row_button(
            icon,
            tab.label(),
            Message::Navigate(Route::SettingsTab(tab)),
        )
    };
    let sections = [
        vec![tab(icons::PALETTE, Tab::Appearance)],
        vec![
            tab(icons::PLAY_CIRCLE, Tab::Player),
            tab(song_menu::icons::DOWNLOAD, Tab::Downloads),
        ],
        vec![
            tab(icons::GLOBE, Tab::Content),
            tab(song_menu::icons::QUOTE, Tab::Lyrics),
        ],
        vec![tab(icons::PUZZLE, Tab::Integrations)],
        vec![song_menu::row_button(
            icons::KEYBOARD,
            "Keyboard Shortcuts",
            Message::Popover(Some(Popover::Shortcuts)),
        )],
    ];
    let mut list = column![who].padding(song_menu::PAD);
    for section in sections {
        list = list.push(song_menu::separator()).extend(section);
    }
    scrollable(list)
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::hidden(),
        ))
        .width(Length::Fill)
        .into()
}

/// The account's photo and name, opening the profile.
fn who(account: settings::Account<'_>) -> Element<'_, Message> {
    let face: Element<'_, Message> = match account.photo {
        Some(url) => ui::cover(account.covers, Some(url), FACE, FACE / 2.0),
        None => container(ui::icon(crate::shell::icons::PERSON, FACE / 2.0))
            .center(FACE)
            .style(|_| dock::fill(theme::pressed(), FACE / 2.0))
            .into(),
    };
    let (name, what) = if account.signed_in {
        (account.name, "View profile")
    } else {
        ("Not Signed In", "Sign in to sync your library")
    };
    let room = Popover::Account.width() - FACE - 90.0;
    button(
        row![
            face,
            column![
                text(ui::fit(name, room, 15.0))
                    .size(15)
                    .font(theme::weight(Weight::Semibold))
                    .wrapping(text::Wrapping::None),
                text(what)
                    .size(13)
                    .color(theme::secondary())
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(2)
            .width(Length::Fill),
            settings::chevron(),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([8, 12])
    .on_press(Message::Navigate(Route::Profile))
    .style(|_, status| button::Style {
        background: matches!(status, button::Status::Hovered | button::Status::Pressed)
            .then_some(Background::Color(theme::hover())),
        border: Border::default().rounded(song_menu::RADIUS - song_menu::PAD),
        text_color: theme::text(),
        ..button::Style::default()
    })
    .into()
}

/// `content` as tall as it needs, at most `room`, with its top left corner
/// `at`, or its bottom left one when it opens `upward`. It
/// shows through `surface`, which is `grown` of the way from `from` to it.
pub(crate) struct Grow<'a> {
    pub(crate) from: Rectangle,
    pub(crate) at: Point,
    pub(crate) upward: bool,
    pub(crate) room: Size,
    pub(crate) grown: f32,
    pub(crate) surface: Element<'a, Message>,
    pub(crate) content: Element<'a, Message>,
}

impl Grow<'_> {
    /// The pointer as the content sees it: not at all outside the surface.
    fn cursor(shape: Rectangle, cursor: mouse::Cursor) -> mouse::Cursor {
        if cursor.is_over(shape) {
            cursor
        } else {
            mouse::Cursor::Unavailable
        }
    }
}

/// The surface's and the content's layouts.
fn both(layout: Layout<'_>) -> (Layout<'_>, Layout<'_>) {
    (layout.child(0), layout.child(1))
}

impl Widget<Message, Theme, iced::Renderer> for Grow<'_> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.surface), Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.surface, &self.content]);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let width = self.room.width;
        let content = self.content.as_widget_mut().layout(
            &mut tree.children[1],
            renderer,
            &layout::Limits::new(Size::new(width, 0.0), self.room),
        );
        let height = content.size().height;
        let corner = if self.upward {
            Point::new(self.at.x, self.at.y - height)
        } else {
            self.at
        };
        let whole = Rectangle::new(corner, Size::new(width, height));
        let shape = between(self.from, whole, self.grown);
        let surface = self.surface.as_widget_mut().layout(
            &mut tree.children[0],
            renderer,
            &layout::Limits::new(shape.size(), shape.size()),
        );
        layout::Node::with_children(
            limits.max(),
            vec![surface.move_to(shape.position()), content.move_to(corner)],
        )
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content.as_widget_mut().operate(
            &mut tree.children[1],
            both(layout).1,
            renderer,
            operation,
        );
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let (surface, content) = both(layout);
        let shape = surface.bounds();
        self.content.as_widget_mut().update(
            &mut tree.children[1],
            event,
            content,
            Self::cursor(shape, cursor),
            renderer,
            clipboard,
            shell,
            &shape,
        );
        // Nothing behind the card takes a press or a scroll on it.
        if matches!(
            event,
            Event::Mouse(mouse::Event::ButtonPressed(_) | mouse::Event::WheelScrolled { .. })
        ) && cursor.is_over(shape)
        {
            shell.capture_event();
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        let (surface, content) = both(layout);
        let shape = surface.bounds();
        if !cursor.is_over(shape) {
            return mouse::Interaction::None;
        }
        match self.content.as_widget().mouse_interaction(
            &tree.children[1],
            content,
            cursor,
            &shape,
            renderer,
        ) {
            // Or what's behind would light up.
            mouse::Interaction::None => mouse::Interaction::Idle,
            interaction => interaction,
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let (surface, content) = both(layout);
        let shape = surface.bounds();
        self.surface.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            surface,
            mouse::Cursor::Unavailable,
            viewport,
        );
        renderer.with_layer(shape, |renderer| {
            self.content.as_widget().draw(
                &tree.children[1],
                renderer,
                theme,
                style,
                content,
                Self::cursor(shape, cursor),
                &shape,
            );
        });
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[1],
            both(layout).1,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a> From<Grow<'a>> for Element<'a, Message> {
    fn from(grow: Grow<'a>) -> Self {
        Element::new(grow)
    }
}
