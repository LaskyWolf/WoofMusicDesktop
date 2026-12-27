//! `App::subscription`: what the app listens to, and the connection watch.

use crate::*;

impl App {
    pub(crate) fn subscription(&self) -> Subscription<Message> {
        let mut subscriptions = always();
        subscriptions.extend(self.tick());
        subscriptions.extend(self.drags());
        if self.board.editing() && !self.now_playing && !self.popup_open() {
            subscriptions.push(keyboard::listen().filter_map(board_key));
        }
        if self.panels.open == Some(Panel::Search) {
            subscriptions.push(search_escape());
        }
        if self.downloads.running() {
            subscriptions.push(
                iced::time::every(Duration::from_millis(100))
                    .map(|_| Message::Download(downloads::downloads::Msg::Tick)),
            );
        }
        subscriptions.push(self.lyrics_extras.subscription(self.showing_lyrics()));
        subscriptions.push(self.profile.subscription());
        subscriptions.push(self.skip.subscription());
        // Frames while anything here moves.
        if self.anything_moving() {
            subscriptions.push(window::frames().map(Message::LooksFrame));
        }
        subscriptions.push(self.looks.subscription(self.sleep_left(Instant::now())));
        if let Some(studio) = &self.studio {
            subscriptions.push(studio.subscription());
        }
        if self.animated.any() {
            subscriptions.push(
                iced::time::every(Duration::from_secs(1)).map(|_| Message::AnimatedCoverTick),
            );
        }
        subscriptions.push(self.together.subscription());
        subscriptions.push(self.sync.subscription());
        subscriptions.push(self.devices_subscription());
        subscriptions.push(self.home_subscription());
        subscriptions.push(self.crate_dig_subscription());
        Subscription::batch(subscriptions)
    }

    /// The player's tick, while a song is loaded.
    fn tick(&self) -> Option<Subscription<Message>> {
        self.player.song()?;
        // Lyric lines change on the beat; crossfades plan and start on a 0.25 s tick (Swift).
        // Karaoke fills words within a word's length: redraw more often.
        let every = match (self.showing_lyrics(), self.lyrics_extras.karaoke) {
            (true, true) => 50,
            (true, false) => 150,
            _ => 250,
        };
        Some(iced::time::every(Duration::from_millis(every)).map(|_| Message::Tick))
    }

    /// The pointer during a drag: in the queue, a playlist or the board.
    fn drags(&self) -> Vec<Subscription<Message>> {
        let mut drags = Vec::new();
        if self.queue_drag.is_some() {
            // The drop lands wherever the button comes up, even outside the panel.
            drags.push(iced::event::listen_with(|event, _, _| match event {
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )) => Some(Message::QueueDrop),
                _ => None,
            }));
        }
        if self.playlist_edit.dragging() {
            drags.push(iced::event::listen_with(|event, _, _| match event {
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )) => Some(Message::PlaylistEdit(playlist_edit::Msg::Drop)),
                _ => None,
            }));
        }
        if self.board.holding() {
            drags.push(board_pointer());
        }
        drags
    }

    /// Whether anything on screen is moving and needs frames.
    fn anything_moving(&self) -> bool {
        [
            theme::page_scrollbar() > 0.0,
            self.home.moving(),
            self.downloads.dropping(),
            self.shelves.moving(),
            self.releases_moving(),
            self.panels.moving(),
            self.popovers.moving(),
            self.menu.as_ref().is_some_and(song_menu::Menu::moving),
            self.view.moving(),
            self.tabs.moving(),
            self.platter_moving(),
            self.touch.moving(),
            self.tab_popping(),
            self.heard_moving(),
            self.feeds.ringing(),
            self.profile.moving(),
            self.board.moving(),
            self.crate_dig.moving(),
            self.offline_title.moving(),
            self.colors.moving(),
            self.wash.moving(),
            self.animated.starting(),
            // The pup is never still.
            self.welcome.is_some(),
            self.speed_dial.is_some_and(|dial| dial.moving()),
        ]
        .contains(&true)
    }
}

/// What the app always listens to: the window, keys, media keys, the
/// connection and links.
fn always() -> Vec<Subscription<Message>> {
    vec![
        window::resize_events().map(|(_, size)| Message::Resized(size)),
        iced::system::theme_changes().map(Message::SystemTheme),
        keyboard::listen().filter_map(shortcuts::shortcut),
        window::events().filter_map(|(_, event)| {
            matches!(event, window::Event::Focused).then_some(Message::Focused)
        }),
        media_controls::events(),
        Subscription::run(connection_changes),
        window::close_requests().map(Message::CloseWindow),
        links::subscription(),
    ]
}

/// Wherever the pointer goes and the button comes up, while a board tile is held.
fn board_pointer() -> Subscription<Message> {
    iced::event::listen_with(|event, _, _| {
        let msg = match event {
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                board::Msg::Moved(position)
            }
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
                board::Msg::Released
            }
            _ => return None,
        };
        Some(Message::Board(msg))
    })
}

/// The search field takes Escape for itself: that closes Search too.
fn search_escape() -> Subscription<Message> {
    iced::event::listen_with(|event, status, _| match (event, status) {
        (
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                repeat: false,
                ..
            }),
            iced::event::Status::Captured,
        ) => Some(Message::Dismiss),
        _ => None,
    })
}

/// The checks stop while the computer sleeps. Nothing else holds one up
/// for this long.
const SLEPT: Duration = Duration::from_secs(10);

type Addresses = [Option<std::net::IpAddr>; 2];

/// The connection at the last check.
struct Before {
    online: bool,
    route: Addresses,
    at: SystemTime,
}

/// Watches the connection: a message each time it's lost or back.
/// Dev aid: WOOF_OFFLINE=1 makes the app think it's offline.
fn connection_changes() -> impl iced::futures::Stream<Item = Message> {
    let before = Before {
        online: true,
        route: Connectivity::route(),
        at: SystemTime::now(),
    };
    iced::futures::stream::unfold(before, |mut before| async move {
        loop {
            let message;
            (before, message) = check(before);
            if let Some(message) = message {
                return Some((message, before));
            }
            tokio::time::sleep(Connectivity::CHECK_EVERY).await;
        }
    })
}

/// One check of the connection, and what to say about it.
fn check(before: Before) -> (Before, Option<Message>) {
    let route = current_route();
    let online = route.iter().any(Option::is_some);
    let changed = Connectivity::update(before.online, online);
    let at = SystemTime::now();
    let slept = at.duration_since(before.at).is_ok_and(|it| it >= SLEPT);
    let returned = online && (!before.online || slept || route != before.route);
    let after = Before {
        online,
        route: if online { route } else { before.route },
        at,
    };
    let message = if changed {
        Some(Message::ConnectionChanged)
    } else if returned {
        Some(Message::Devices(devices::Msg::Returned))
    } else {
        None
    };
    (after, message)
}

/// The addresses the computer goes out on now; none with WOOF_OFFLINE.
fn current_route() -> Addresses {
    match std::env::var("WOOF_OFFLINE") {
        Ok(_) => Addresses::default(),
        Err(_) => Connectivity::route(),
    }
}
