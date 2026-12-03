//! OS media controls: media keys and the desktop's "now playing" widget
//! (MPRIS on Linux, SMTC on Windows, Now Playing on macOS), via `playwire`.

use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use iced::futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use iced::futures::{StreamExt, stream};
use iced::{Subscription, Task, window};
use playwire::{Capabilities, Event, MediaControls, PlaybackState, PlayerConfig, Repeat, Track};
use trop::networking::models::yt_item::SongItem;
use trop::services::download_covers::{DownloadCovers, LocalSong};
use trop::utilities::connectivity::Connectivity;

use crate::{Message, PlayState, Player};

/// The controls, once attached to the window; `None` if they failed to start.
static CONTROLS: Mutex<Option<MediaControls>> = Mutex::new(None);
/// The player at the last `publish`.
static NOW: Mutex<Now> = Mutex::new(Now {
    is_playing: false,
    position: 0.0,
    is_shuffled: false,
    repeats: false,
});

#[derive(Clone, Copy)]
struct Now {
    is_playing: bool,
    position: f64,
    is_shuffled: bool,
    repeats: bool,
}

/// OS events, from playwire's thread to `events`, which takes the receiver.
type Channel = (
    UnboundedSender<Event>,
    Mutex<Option<UnboundedReceiver<Event>>>,
);
static CHANNEL: LazyLock<Channel> = LazyLock::new(|| {
    let (sender, receiver) = unbounded();
    (sender, Mutex::new(Some(receiver)))
});

/// Registers the controls. They need the window: SMTC attaches to its HWND.
pub fn attach() -> Task<Message> {
    window::latest()
        .and_then(|id| window::run(id, start))
        .discard()
}

fn start(window: &dyn window::Window) {
    let config = PlayerConfig::new("WoofMusic").desktop_entry(crate::APP_ID);
    #[cfg(windows)]
    let config = {
        use window::raw_window_handle::RawWindowHandle;
        match window.window_handle().map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::Win32(handle)) => config.hwnd(handle.hwnd.get() as u64),
            _ => config,
        }
    };
    #[cfg(not(windows))]
    let _ = window;
    let sender = CHANNEL.0.clone();
    match MediaControls::new(config, move |event| {
        let _ = sender.unbounded_send(event);
    }) {
        Ok(controls) => *CONTROLS.lock().unwrap() = Some(controls),
        Err(error) => eprintln!("Media controls are off: {error}"),
    }
}

/// Media keys and the OS widget, as player messages.
pub fn events() -> Subscription<Message> {
    Subscription::run(|| {
        let receiver = CHANNEL.1.lock().unwrap().take();
        stream::iter(receiver)
            .flatten()
            .flat_map(|event| stream::iter(messages(event, *NOW.lock().unwrap())))
    })
}

fn messages(event: Event, now: Now) -> Vec<Message> {
    let seek = |to: f64| vec![Message::Seeking(to.max(0.0)), Message::Seek];
    match event {
        Event::PlayPause => vec![Message::TogglePlay],
        Event::Play if !now.is_playing => vec![Message::TogglePlay],
        Event::Pause | Event::Stop if now.is_playing => vec![Message::TogglePlay],
        Event::Next => vec![Message::Next],
        Event::Previous => vec![Message::Previous],
        Event::SeekTo(to) => seek(to.as_secs_f64()),
        Event::SeekBy(by) => seek(now.position + by),
        Event::SetVolume(volume) => vec![Message::Volume(volume)],
        Event::SetShuffle(on) if on != now.is_shuffled => vec![Message::Shuffle],
        // Repeat plays one song again: there is no repeat of the whole queue.
        Event::SetRepeat(repeat) if (repeat == Repeat::One) != now.repeats => {
            vec![Message::Repeat]
        }
        _ => Vec::new(),
    }
}

/// Tells the OS what plays. Cheap to call often: playwire only sends changes.
pub fn publish(player: &Player, volume: f64, saved: &DownloadCovers) {
    let playing = player.state == PlayState::Playing;
    let (shuffle, repeats) = (player.queue.is_shuffle_on, player.queue.is_repeat_on);
    *NOW.lock().unwrap() = Now {
        is_playing: playing,
        position: player.position,
        is_shuffled: shuffle,
        repeats,
    };
    let mut controls = CONTROLS.lock().unwrap();
    let Some(controls) = controls.as_mut() else {
        return;
    };
    let song = player.song();
    // YouTube doesn't know a song from the user's files.
    let is_local = song.is_some_and(|song| LocalSong::is_local(&song.video_id));
    let duration = match player.duration {
        d if d > 0.0 => d,
        _ => song.map_or(0.0, |song| song.duration as f64),
    };
    let state = PlaybackState {
        track: song.map(|song| Track {
            id: song.video_id.clone(),
            title: song.title.clone(),
            artists: song.artists.iter().map(|a| a.name.clone()).collect(),
            album: song.album.clone().unwrap_or_default(),
            artwork_url: cover(song, saved, is_local).unwrap_or_default(),
            url: if is_local {
                String::new()
            } else {
                format!("https://music.youtube.com/watch?v={}", song.video_id)
            },
        }),
        playing,
        position: Duration::from_secs_f64(player.position.max(0.0)),
        duration: (duration > 0.0).then(|| Duration::from_secs_f64(duration)),
        volume,
        shuffle,
        repeat: if repeats { Repeat::One } else { Repeat::Off },
        capabilities: Capabilities {
            can_go_next: player.has_next(),
            can_go_previous: song.is_some(),
            can_seek: duration > 0.0,
        },
    };
    // ponytail: errors are transient (a D-Bus hiccup) and the next Tick retries, so they are dropped.
    let _ = controls.set_state(&state);
}

/// The cover's address. Windows takes only web ones: with a file's, playwire
/// would stop before it shows the title.
fn cover(song: &SongItem, saved: &DownloadCovers, is_local: bool) -> Option<String> {
    let url = song.thumbnail_url.as_ref()?;
    if cfg!(target_os = "linux")
        && (is_local || Connectivity::is_offline())
        && let Some(file) = saved.file_for(url)
    {
        return reqwest::Url::from_file_path(file).ok().map(String::from);
    }
    (!is_local).then(|| url.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_control_only_toggles_when_it_changes_something() {
        let now = Now {
            is_playing: true,
            position: 4.0,
            is_shuffled: true,
            repeats: false,
        };
        let paused = Now {
            is_playing: false,
            ..now
        };
        assert!(messages(Event::Play, now).is_empty());
        assert!(matches!(
            messages(Event::Play, paused)[..],
            [Message::TogglePlay]
        ));
        assert!(matches!(
            messages(Event::Pause, now)[..],
            [Message::TogglePlay]
        ));
        assert!(matches!(
            messages(Event::SeekBy(-10.0), now)[..],
            [Message::Seeking(0.0), Message::Seek]
        ));
        assert!(messages(Event::SetShuffle(true), now).is_empty());
        assert!(matches!(
            messages(Event::SetShuffle(false), now)[..],
            [Message::Shuffle]
        ));
        assert!(messages(Event::SetRepeat(Repeat::All), now).is_empty());
        assert!(matches!(
            messages(Event::SetRepeat(Repeat::One), now)[..],
            [Message::Repeat]
        ));
    }
}
