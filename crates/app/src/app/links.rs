//! Music links from outside the app: `woofmusic <link>`, or the
//! `woofmusic://open?url=<link>`, `woofmusic://search?q=<text>` and
//! `woofmusic://play?q=<text>` the system hands over (the desktop file's
//! `MimeType` on Linux, the installer's registry keys on Windows). When the
//! app is already open, the new process hands it the link and ends.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{Read, Write};
use std::thread;

use iced::futures::Stream;
use iced::futures::channel::mpsc;
use iced::{Subscription, Task, window};
use interprocess::local_socket::prelude::*;
use interprocess::local_socket::{GenericNamespaced, ListenerOptions, Stream as Socket};
use serde::{Deserialize, Serialize};
use trop::utilities::music_link::MusicLink;

use crate::Message;

/// More than any link: a longer message is cut, and so ignored.
const MAX_BYTES: u64 = 16 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Opened {
    pub link: String,
    /// Lets the open window come forward on Wayland.
    pub token: Option<String>,
}

/// The link the app was started with.
pub fn launched() -> Option<Opened> {
    Some(Opened {
        link: link(std::env::args().nth(1)?)?,
        token: std::env::var("XDG_ACTIVATION_TOKEN").ok(),
    })
}

fn link(arg: String) -> Option<String> {
    if arg.starts_with("woofmusic:") {
        MusicLink::wrapped_link(&arg).or_else(|| {
            let has_text = MusicLink::search_text(&arg).or_else(|| MusicLink::play_text(&arg));
            has_text.map(|_| arg)
        })
    } else {
        crate::is_music_link(&arg).then_some(arg)
    }
}

/// Where the open app listens. Each user's data folder has its own.
fn name() -> String {
    let mut hasher = DefaultHasher::new();
    swiftytube::auth::profile_storage::base_dir().hash(&mut hasher);
    format!("{}.{:016x}", crate::APP_ID, hasher.finish())
}

/// Gives `opened` to the app already open; `false` when there is none.
pub fn hand_over(opened: &Opened) -> bool {
    // Windows lets only the program in use bring a window forward, and this
    // one is until it ends.
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
        AllowSetForegroundWindow(ASFW_ANY);
    }
    send(&name(), opened).is_ok()
}

fn send(name: &str, opened: &Opened) -> std::io::Result<()> {
    let mut socket = Socket::connect(name.to_ns_name::<GenericNamespaced>()?)?;
    socket.write_all(&serde_json::to_vec(opened)?)?;
    socket.flush()
}

/// Waits for links from new processes.
pub fn subscription() -> Subscription<Message> {
    Subscription::run(|| listen(&name()))
}

// ponytail: only the first window opened gets links; once it's closed, a
// second one that's still open doesn't take over.
fn listen(name: &str) -> impl Stream<Item = Message> + use<> {
    let (sender, opened) = mpsc::unbounded();
    let listener = name
        .to_ns_name::<GenericNamespaced>()
        .and_then(|name| ListenerOptions::new().name(name).create_sync());
    match listener {
        Ok(listener) => {
            thread::spawn(move || {
                for socket in listener.incoming().flatten() {
                    let sender = sender.clone();
                    // A thread each, so one that sends nothing holds up no other.
                    thread::spawn(move || {
                        let mut bytes = Vec::new();
                        if socket.take(MAX_BYTES).read_to_end(&mut bytes).is_ok()
                            && let Ok(opened) = serde_json::from_slice(&bytes)
                        {
                            let _ = sender.unbounded_send(Message::LinkOpenedOutside(opened));
                        }
                    });
                }
            });
        }
        Err(error) => log::info!("Links open in another window, or a new one: {error}"),
    }
    opened
}

/// Brings the window forward for a link opened elsewhere.
pub fn show(token: Option<String>) -> Task<Message> {
    // Only Wayland needs the token.
    #[cfg(not(target_os = "linux"))]
    let _ = token;
    window::latest().and_then(move |id| {
        let shown = Task::batch([window::minimize(id, false), window::gain_focus(id)]);
        #[cfg(target_os = "linux")]
        if let Some(token) = token.clone() {
            // Wayland lets no window come forward without one.
            return shown.chain(
                window::run(id, |window| crate::backdrop::activate(window, token)).discard(),
            );
        }
        shown
    })
}

#[cfg(test)]
mod tests {
    use iced::futures::{StreamExt, executor::block_on};

    use super::*;

    #[test]
    fn the_open_app_gets_a_new_process_s_link() {
        let name = format!("woofmusic-test-{:016x}", fastrand::u64(..));
        let opened = Opened {
            link: "https://youtu.be/dQw4w9WgXcQ".into(),
            token: Some("token".into()),
        };
        assert!(send(&name, &opened).is_err());

        let mut links = Box::pin(listen(&name));
        // This one sends nothing, and the next one something else.
        let quiet = Socket::connect(name.as_str().to_ns_name::<GenericNamespaced>().unwrap());
        let mut wrong =
            Socket::connect(name.as_str().to_ns_name::<GenericNamespaced>().unwrap()).unwrap();
        wrong.write_all(b"not a link").unwrap();
        drop(wrong);
        send(&name, &opened).unwrap();
        match block_on(links.next()) {
            Some(Message::LinkOpenedOutside(got)) => assert_eq!(got, opened),
            other => panic!("{other:?}"),
        }
        drop(quiet);
    }

    #[test]
    fn only_music_links_open() {
        let open = |arg: &str| link(arg.into());
        let video = "https://youtu.be/dQw4w9WgXcQ";
        assert_eq!(open(video).as_deref(), Some(video));
        let wrapped = "woofmusic://open?url=https%3A%2F%2Fyoutu.be%2FdQw4w9WgXcQ";
        assert_eq!(open(wrapped).as_deref(), Some(video));
        assert_eq!(open("woofmusic://open"), None);
        for text in ["woofmusic://search?q=Halo", "woofmusic://play?q=Halo"] {
            assert_eq!(open(text).as_deref(), Some(text));
        }
        assert_eq!(open("woofmusic://play?q="), None);
        assert_eq!(open("woofmusic://quit?q=Halo"), None);
        assert_eq!(open("--help"), None);
    }
}
