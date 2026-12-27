//! The keys that act anywhere, what they do, and the card that lists them.
//! Moving between buttons is `design::focus`.

use iced::keyboard::{self, key::Named};
use iced::widget::{column, container, row, scrollable, text};
use iced::{Alignment, Background, Border, Element, Length, Padding, Task};

use crate::design::focus;
use crate::popover::Popover;
use crate::*;

/// A shortcut that needs to know what's on now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Key {
    /// Seconds, back when negative.
    SeekBy(f64),
    VolumeBy(f32),
    Mute,
    Like,
    Lyrics,
    Queue,
    NowPlaying,
    /// Opens it, or closes it when it's open.
    Panel(Panel),
    /// On its own: another song or the volume, in the full player.
    Arrow(Named),
    Help,
}

const SEEK: f64 = 10.0;
const VOLUME: f32 = 0.05;

/// Every shortcut, as the card shows them. Keys joined by a space are pressed
/// together.
const LIST: [(&str, &[(&str, &str)]); 4] = [
    (
        "Playback",
        &[
            ("Play or pause", "Space"),
            ("Next song", "Ctrl →"),
            ("Previous song", "Ctrl ←"),
            ("Forward 10 seconds", "Shift →"),
            ("Back 10 seconds", "Shift ←"),
            ("Volume up", "Ctrl ↑"),
            ("Volume down", "Ctrl ↓"),
            ("Mute", "M"),
            ("Shuffle", "S"),
            ("Repeat", "R"),
            ("Like", "L"),
        ],
    ),
    (
        "In the full player",
        &[
            ("Next song", "→"),
            ("Previous song", "←"),
            ("Volume up", "↑"),
            ("Volume down", "↓"),
            ("Full-screen cover", "F"),
        ],
    ),
    (
        "Go to",
        &[
            ("Home", "Ctrl 1"),
            ("Library", "Ctrl 2"),
            ("Explore", "Ctrl 3"),
            ("Settings", "Ctrl ,"),
            ("Search", "Ctrl K"),
            ("Board", "B"),
            ("Recently played", "H"),
            ("Now Playing", "N"),
            ("Lyrics", "Y"),
            ("Up Next", "Q"),
        ],
    ),
    (
        "Anywhere",
        &[
            ("Next control", "Tab"),
            ("Previous control", "Shift Tab"),
            ("Nearest control that way", "← ↑ ↓ →"),
            ("Press it", "Enter"),
            ("Open its menu", "Shift F10"),
            ("Move a slider", "← →"),
            ("Close or go back", "Esc"),
            ("Previous page", "Alt ←"),
            ("Refresh", "F5"),
            ("These shortcuts", "?"),
        ],
    ),
];

/// Keys that act anywhere, unless a text field took them.
pub fn shortcut(event: keyboard::Event) -> Option<Message> {
    let keyboard::Event::KeyPressed {
        key,
        modified_key,
        modifiers,
        repeat,
        ..
    } = event
    else {
        return None;
    };
    if modifiers.logo() {
        return None;
    }
    // Held down, these go on.
    if let keyboard::Key::Named(named) = key {
        let key = match (named, modifiers.command(), modifiers.shift()) {
            (Named::ArrowRight, false, true) => Some(Key::SeekBy(SEEK)),
            (Named::ArrowLeft, false, true) => Some(Key::SeekBy(-SEEK)),
            (Named::ArrowUp, true, false) => Some(Key::VolumeBy(VOLUME)),
            (Named::ArrowDown, true, false) => Some(Key::VolumeBy(-VOLUME)),
            (Named::ArrowUp | Named::ArrowDown, false, false) => Some(Key::Arrow(named)),
            // Held, it would run through the songs.
            (Named::ArrowLeft | Named::ArrowRight, false, false) if !repeat => {
                Some(Key::Arrow(named))
            }
            _ => None,
        };
        if key.is_some() && !modifiers.alt() {
            return key.map(Message::Key);
        }
    }
    // Space held would flip play and pause on and off.
    if repeat {
        return None;
    }
    // As typed: on many keyboards these need Shift.
    if !modifiers.command() && !modifiers.alt() {
        match modified_key.as_ref() {
            keyboard::Key::Character("/") => return Some(Message::FocusSearch),
            keyboard::Key::Character("?") => return Some(Message::Key(Key::Help)),
            _ => {}
        }
    }
    match key.as_ref() {
        keyboard::Key::Named(named) => named_shortcut(named, modifiers),
        keyboard::Key::Character(letter) if modifiers.command() && !modifiers.alt() => match letter
        {
            "r" => Some(Message::Refresh),
            "k" | "f" => Some(Message::FocusSearch),
            "1" => Some(Message::Tab(Route::Home)),
            "2" => Some(Message::Tab(Route::Library)),
            "3" => Some(Message::Tab(Route::Explore)),
            "," => Some(Message::Navigate(Route::SettingsTab(
                settings::Tab::default(),
            ))),
            _ => None,
        },
        keyboard::Key::Character(letter) if !modifiers.alt() && !modifiers.shift() => {
            Some(match letter {
                "s" => Message::Shuffle,
                "r" => Message::Repeat,
                "m" => Message::Key(Key::Mute),
                "l" => Message::Key(Key::Like),
                "y" => Message::Key(Key::Lyrics),
                "q" => Message::Key(Key::Queue),
                "n" => Message::Key(Key::NowPlaying),
                "f" => Message::FullscreenCover(true),
                "b" => Message::Key(Key::Panel(Panel::Board)),
                "h" => Message::Key(Key::Panel(Panel::Recent)),
                _ => return None,
            })
        }
        _ => None,
    }
}

fn named_shortcut(named: Named, modifiers: keyboard::Modifiers) -> Option<Message> {
    match named {
        Named::Space => Some(Message::TogglePlay),
        Named::Escape => Some(Message::Dismiss),
        Named::ArrowLeft if modifiers.alt() => Some(Message::Back),
        Named::ArrowRight if modifiers.command() => Some(Message::Next),
        Named::ArrowLeft if modifiers.command() => Some(Message::Previous),
        Named::F5 => Some(Message::Refresh),
        Named::F11 => Some(Message::FullscreenCover(true)),
        _ => None,
    }
}

impl App {
    /// Which keys move the focus. On the board being edited they move its
    /// tiles; in the full player the arrows control the music.
    pub(crate) fn focus_keys(&self) -> focus::Keys {
        if self.in_full_player() {
            focus::Keys::Tab
        } else if self.board.editing() && !self.now_playing && !self.popup_open() {
            focus::Keys::Off
        } else {
            focus::Keys::All
        }
    }

    /// The full player is open, with nothing over it.
    fn in_full_player(&self) -> bool {
        self.now_playing
            && !self.popup_open()
            && self.welcome.is_none()
            && !self.speed_dial.is_some_and(|dial| dial.open)
    }

    pub(crate) fn press_key(&mut self, key: Key) -> Task<Message> {
        let song = self.player.song().cloned();
        // Behind a card or the welcome, nothing opens or closes.
        let is_under = self.welcome.is_some() || self.popup_open();
        match key {
            Key::SeekBy(by) if song.is_some() && self.player.duration > 0.0 => {
                let from = self.player.seeking.unwrap_or(self.player.position);
                let to = (from + by).clamp(0.0, self.player.duration);
                self.update(Message::SeekTo(to))
            }
            Key::Arrow(arrow) if self.in_full_player() => self.update(match arrow {
                Named::ArrowRight => Message::Next,
                Named::ArrowLeft => Message::Previous,
                Named::ArrowUp => Message::Key(Key::VolumeBy(VOLUME)),
                _ => Message::Key(Key::VolumeBy(-VOLUME)),
            }),
            Key::VolumeBy(by) => match self.stream_volume {
                Some(volume) => {
                    self.update(Message::SetStreamVolume((volume + by).clamp(0.0, 1.0)))
                }
                None => Task::none(),
            },
            Key::Mute => match self.stream_volume {
                Some(volume) if volume > 0.0 => {
                    self.muted_from = Some(volume);
                    self.update(Message::SetStreamVolume(0.0))
                }
                Some(_) => {
                    let volume = self.muted_from.take().unwrap_or(1.0);
                    self.update(Message::SetStreamVolume(volume))
                }
                None => Task::none(),
            },
            Key::Like => match song {
                Some(song) => {
                    let liked = self.liked.contains(&song.video_id);
                    self.update(Message::Like(Box::new(song), !liked))
                }
                None => Task::none(),
            },
            Key::Help if self.popovers.open == Some(Popover::Shortcuts) => self.show_popover(None),
            Key::Help if !is_under => {
                // No button to grow out of: the middle of the top bar.
                self.press = iced::Point::new(self.window.width / 2.0, title_bar::HEIGHT / 2.0);
                self.show_popover(Some(Popover::Shortcuts))
            }
            Key::Panel(panel) if !is_under => {
                let closed = self.close_now_playing();
                let to = (self.panels.open != Some(panel)).then_some(panel);
                Task::batch([closed, self.show_panel(to)])
            }
            Key::NowPlaying if !is_under && song.is_some() => {
                self.update(Message::ToggleNowPlaying)
            }
            Key::Lyrics | Key::Queue if !is_under && song.is_some() => {
                let message = if key == Key::Queue {
                    Message::ShowQueue
                } else {
                    Message::ShowCard(player::Card::Lyrics)
                };
                if self.now_playing || self.panels.open == Some(Panel::Song) {
                    return self.update(message);
                }
                let opened = self.show_panel(Some(Panel::Song));
                // The panel remembers its card: only open it, never fold it.
                self.view.open_top(false);
                Task::batch([opened, self.update(message)])
            }
            _ => Task::none(),
        }
    }
}

/// The card with every shortcut.
pub(crate) fn card<'a>() -> Element<'a, Message> {
    let mut list = column![
        text("Keyboard Shortcuts")
            .size(18)
            .font(theme::weight(iced::font::Weight::Bold))
    ]
    .spacing(6);
    for (title, keys) in LIST {
        list = list.push(
            container(
                text(title)
                    .size(15)
                    .font(theme::weight(iced::font::Weight::Semibold)),
            )
            .padding(Padding::ZERO.top(14).bottom(2)),
        );
        for (what, keys) in keys {
            let caps = keys.split(' ').map(cap);
            list = list.push(
                row![text(*what).size(14).width(Length::Fill)]
                    .push(iced::widget::Row::with_children(caps).spacing(4))
                    .height(30)
                    .align_y(Alignment::Center),
            );
        }
    }
    scrollable(container(list).padding([18, 20]))
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::hidden(),
        ))
        .width(Length::Fill)
        .into()
}

/// One key.
fn cap<'a>(key: &'a str) -> Element<'a, Message> {
    container(
        text(key)
            .size(12)
            .font(theme::weight(iced::font::Weight::Medium)),
    )
    .center_y(24)
    .padding([0, 8])
    .style(|_| container::Style {
        background: Some(Background::Color(theme::pressed())),
        border: Border::default().rounded(6),
        ..container::Style::default()
    })
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use keyboard::Modifiers;

    fn press(key: &str, modified: &str, modifiers: Modifiers, repeat: bool) -> Option<Message> {
        let of = |key: &str| match key {
            "Space" => keyboard::Key::Named(Named::Space),
            "Esc" => keyboard::Key::Named(Named::Escape),
            "→" => keyboard::Key::Named(Named::ArrowRight),
            "←" => keyboard::Key::Named(Named::ArrowLeft),
            "↑" => keyboard::Key::Named(Named::ArrowUp),
            "↓" => keyboard::Key::Named(Named::ArrowDown),
            "F5" => keyboard::Key::Named(Named::F5),
            "F11" => keyboard::Key::Named(Named::F11),
            key => keyboard::Key::Character(key.to_lowercase().into()),
        };
        shortcut(keyboard::Event::KeyPressed {
            key: of(key),
            modified_key: of(modified),
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            location: keyboard::Location::Standard,
            modifiers,
            text: None,
            repeat,
        })
    }

    /// The card can't promise a key that does nothing.
    #[test]
    fn every_shortcut_listed_does_something() {
        // `design::focus` takes these.
        let moves = ["Tab", "Shift Tab", "← ↑ ↓ →", "Enter", "Shift F10", "← →"];
        for (what, keys) in LIST.iter().flat_map(|(_, keys)| keys.iter()) {
            if moves.contains(keys) {
                continue;
            }
            let mut modifiers = Modifiers::empty();
            let mut last = "";
            for key in keys.split(' ') {
                match key {
                    "Ctrl" => modifiers |= Modifiers::COMMAND,
                    "Shift" => modifiers |= Modifiers::SHIFT,
                    "Alt" => modifiers |= Modifiers::ALT,
                    key => last = key,
                }
            }
            assert!(press(last, last, modifiers, false).is_some(), "{what}");
        }
    }

    #[test]
    fn typed_signs_work_on_any_keyboard_and_held_keys_repeat_only_where_it_helps() {
        // `/` on an Italian keyboard is Shift+7, `?` is Shift+'.
        let none = Modifiers::empty();
        assert!(matches!(
            press("7", "/", Modifiers::SHIFT, false),
            Some(Message::FocusSearch)
        ));
        assert!(matches!(
            press("'", "?", Modifiers::SHIFT, false),
            Some(Message::Key(Key::Help))
        ));
        assert!(press("s", "s", none, true).is_none());
        assert!(press("→", "→", Modifiers::COMMAND, true).is_none());
        assert!(press("→", "→", none, true).is_none());
        assert!(press("↑", "↑", none, true).is_some());
        assert!(press("→", "→", Modifiers::SHIFT, true).is_some());
        assert!(press("↑", "↑", Modifiers::COMMAND, true).is_some());
        assert!(press("s", "s", Modifiers::ALT, false).is_none());
        assert!(press("l", "l", Modifiers::LOGO, false).is_none());
    }
}
