//! `Trop/Core/Player/SwitchFade.swift`: the short crossfade when another song
//! is picked while one plays.
//!
//! The new song loads on the spare deck, which becomes the playing one at
//! once. The old song plays on until the new one is heard, then the two are
//! mixed. `Crossfade` handles the transition at the end of a song instead.
//!
//! The controller owns the fade, so a pause, a stop or a seek always ends it.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::crossfade::{fade_gains, fade_progress, mpv_volume};
use super::player_controller::{MpvDeck, PlayerController, State, lock};

/// How long the two songs are mixed.
pub const SECONDS: f64 = 3.0;
const STEP: Duration = Duration::from_millis(50);

pub(super) struct SwitchFade {
    /// The old song, on what is now the spare deck.
    outgoing: MpvDeck,
    /// How loud the old song was when it was left, 0...1.
    from: f64,
    /// How loud the new one is, 0...1; `None` until it's heard.
    level: Option<f64>,
    /// Tells this fade from an older one whose thread still runs.
    id: u64,
}

impl PlayerController {
    /// Moves playback to the spare deck while the old song plays on. False
    /// when nothing is heard to fade from, or the same song loads again.
    pub(super) fn begin_switch(self: &Arc<Self>, video_id: Option<&str>, fades: bool) -> bool {
        let mut switch = lock(&self.switch);
        let id = switch.as_ref().map_or(0, |fade| fade.id) + 1;
        let mut from = 1.0;
        match switch.take() {
            // The song picked before never got to play: the new one takes its place.
            Some(fade) if fades && fade.level.is_none() && video_id.is_some() => {
                *switch = Some(SwitchFade { id, ..fade });
                self.run_switch(id, video_id);
                return true;
            }
            // Picked mid-fade: the song fading in fades out from where it is.
            Some(fade) => {
                self.silence(&fade.outgoing);
                self.set_crossfading(false);
                from = fade.level.unwrap_or(1.0);
            }
            None => {}
        }
        if !fades || self.is_idle() || !self.plays_another(video_id) {
            return false;
        }
        if self.spare_deck().is_err() {
            return false;
        }
        let Some(outgoing) = self.swap_decks() else {
            return false;
        };
        {
            let mut shared = lock(&self.shared);
            shared.is_crossfading = true;
            // The playing deck is the new song: its end is the song's end.
            shared.mix_promoted = true;
        }
        *switch = Some(SwitchFade {
            outgoing,
            from,
            level: None,
            id,
        });
        self.run_switch(id, video_id);
        true
    }

    /// Whether a song other than `video_id` plays, with no AutoMix running.
    fn plays_another(&self, video_id: Option<&str>) -> bool {
        let shared = lock(&self.shared);
        video_id.is_some()
            && shared.play_state == State::Playing
            && !shared.is_crossfading
            && shared.current_video_id.as_deref() != video_id
    }

    /// Ends the fade at once, with only the new song left. Does nothing
    /// without one.
    pub fn end_switch(&self) {
        let mut switch = lock(&self.switch);
        if let Some(fade) = switch.take() {
            self.leave_new_song(&fade.outgoing);
        }
    }

    /// The old song, while it still plays beside the new one.
    pub(super) fn switching_from(&self) -> Option<MpvDeck> {
        lock(&self.switch).as_ref().map(|it| it.outgoing.clone())
    }

    fn leave_new_song(&self, outgoing: &MpvDeck) {
        self.silence(outgoing);
        let volume = mpv_volume(self.volume().powi(3));
        let _ = self.active_deck().set("volume", &volume);
        self.set_crossfading(false);
    }

    /// Stop, not pause: a paused deck keeps its audio output open.
    fn silence(&self, deck: &MpvDeck) {
        let _ = deck.command("stop", &[]);
        let _ = deck.set("speed", "1");
        let _ = deck.set("pitch", "1");
    }

    /// Runs the fade `id` on a thread of its own, until it's over or replaced.
    fn run_switch(self: &Arc<Self>, id: u64, video_id: Option<&str>) {
        // Weak: a closed player ends the fade.
        let player = Arc::downgrade(self);
        let video_id = video_id.map(str::to_owned);
        let spawned = std::thread::Builder::new()
            .name("SwitchFade".into())
            .spawn(move || {
                let mut start = None;
                while player
                    .upgrade()
                    .is_some_and(|it| it.step_switch(id, video_id.as_deref(), &mut start))
                {
                    std::thread::sleep(STEP);
                }
            });
        if let Err(error) = spawned {
            log::error!("The song fade could not start: {error}");
        }
    }

    /// One step of the fade; false when it's over.
    fn step_switch(&self, id: u64, video_id: Option<&str>, start: &mut Option<Instant>) -> bool {
        // Held for the whole step, so no volume is set after the fade was ended.
        let mut switch = lock(&self.switch);
        let Some(fade) = switch.as_mut().filter(|fade| fade.id == id) else {
            return false;
        };
        let incoming = self.active_deck();
        // mpv's volume is cubic, so the slider scales the gains by its cube.
        let master = self.volume().powi(3);
        let started = match *start {
            Some(started) => started,
            None => {
                let (loaded, failed) = {
                    let shared = lock(&self.shared);
                    (
                        shared.current_video_id.as_deref() == video_id,
                        shared.play_state == State::Stopped,
                    )
                };
                // Nothing left to fade from: the new song starts at full volume.
                if failed || fade.outgoing.is_idle() {
                    let outgoing = fade.outgoing.clone();
                    *switch = None;
                    self.leave_new_song(&outgoing);
                    return false;
                }
                // Loaded isn't heard yet: a slow stream buffers first.
                if !loaded || self.is_idle() {
                    let _ = (fade.outgoing).set("volume", &mpv_volume(fade.from * master));
                    return true;
                }
                *start.insert(Instant::now())
            }
        };
        let t = fade_progress(started.elapsed().as_secs_f64(), SECONDS);
        if t >= 1.0 {
            let outgoing = fade.outgoing.clone();
            *switch = None;
            self.leave_new_song(&outgoing);
            return false;
        }
        let (out_gain, in_gain) = fade_gains(t);
        fade.level = Some(in_gain);
        let _ = (fade.outgoing).set("volume", &mpv_volume(fade.from * out_gain * master));
        let _ = incoming.set("volume", &mpv_volume(in_gain * master));
        true
    }
}

pub(super) type Switch = Arc<Mutex<Option<SwitchFade>>>;

#[cfg(test)]
mod tests {
    use super::*;

    /// A minute of silence for each of `names`, in a folder of its own.
    fn songs<const N: usize>(names: [&str; N]) -> [String; N] {
        const RATE: u32 = 8_000;
        let size = RATE * 60;
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + size).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16_u32.to_le_bytes());
        wav.extend([1_u8, 0, 1, 0]);
        wav.extend(RATE.to_le_bytes());
        wav.extend(RATE.to_le_bytes());
        wav.extend([1_u8, 0, 8, 0]);
        wav.extend(b"data");
        wav.extend(size.to_le_bytes());
        wav.resize(wav.len() + size as usize, 128);
        let dir = std::env::temp_dir().join(format!("woof-switch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        names.map(|name| {
            let path = dir.join(format!("{name}.wav"));
            std::fs::write(&path, &wav).unwrap();
            path.to_string_lossy().into_owned()
        })
    }

    fn wait(what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(15), "never: {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// A player with no sound device, playing `url`.
    fn playing(url: &str) -> Arc<PlayerController> {
        let player = Arc::new(PlayerController::new().unwrap());
        for deck in [player.active_deck(), player.spare_deck().unwrap()] {
            deck.set("ao", "null").unwrap();
        }
        pick(&player, url);
        wait("the first song plays", || !player.is_idle());
        player
    }

    fn pick(player: &Arc<PlayerController>, url: &str) {
        player.play(url, Some(url), None, None, true).unwrap();
    }

    fn volume(deck: &MpvDeck) -> f64 {
        deck.double_property("volume")
    }

    /// Only the song at `url` plays, at full volume.
    fn is_alone(player: &PlayerController, url: &str) -> bool {
        !player.is_crossfading()
            && player.current_video_id().as_deref() == Some(url)
            && (volume(&player.active_deck()) - 100.0).abs() < 0.5
            && player.spare().is_some_and(|deck| deck.is_idle())
    }

    #[test]
    fn a_picked_song_fades_in_as_the_old_one_fades_out() {
        let [a, b] = songs(["fade-a", "fade-b"]);
        let player = playing(&a);
        pick(&player, &b);
        assert!(player.is_crossfading());
        wait("both are heard", || {
            let (new, old) = (player.active_deck(), player.spare().unwrap());
            !new.is_idle() && !old.is_idle() && volume(&new) > 60.0 && volume(&old) < 95.0
        });
        assert_eq!(player.current_video_id().as_deref(), Some(b.as_str()));
        wait("the new song is alone", || is_alone(&player, &b));
    }

    #[test]
    fn the_second_click_cuts_and_a_pause_or_a_seek_ends_the_fade() {
        type Act = fn(&PlayerController);
        let cut: Act = PlayerController::end_switch;
        let pause: Act = |player| player.set_paused(true);
        let seek: Act = |player| player.seek(20.0);
        let [a, b] = songs(["cut-a", "cut-b"]);
        for act in [cut, pause, seek] {
            let player = playing(&a);
            pick(&player, &b);
            wait("the new song is heard", || {
                volume(&player.active_deck()) > 1.0
            });
            act(&player);
            assert!(!player.is_crossfading());
            assert!((volume(&player.active_deck()) - 100.0).abs() < 0.5);
            // The fade's thread sets nothing afterwards.
            wait("the old song is silent", || is_alone(&player, &b));
            std::thread::sleep(STEP * 3);
            assert!(is_alone(&player, &b));
        }
    }

    #[test]
    fn a_third_song_picked_mid_fade_takes_over() {
        let [a, b, c] = songs(["third-a", "third-b", "third-c"]);
        let player = playing(&a);
        pick(&player, &b);
        wait("the second song is heard", || {
            volume(&player.active_deck()) > 1.0
        });
        pick(&player, &c);
        wait("the third song is alone", || is_alone(&player, &c));
        // Picked one after the other before any loads: the last one plays.
        for url in [&a, &b, &c, &a] {
            pick(&player, url);
        }
        wait("the last song is alone", || is_alone(&player, &a));
    }

    #[test]
    fn a_song_that_fails_ends_the_fade() {
        let [a] = songs(["fail-a"]);
        let player = playing(&a);
        pick(&player, "/nowhere/missing.wav");
        wait("the fade ends", || !player.is_crossfading());
        assert!(player.spare().unwrap().is_idle());
        wait("the failure is told", || player.take_failed());
    }

    #[test]
    fn a_paused_player_the_same_song_and_the_setting_off_never_fade() {
        let [a, b] = songs(["none-a", "none-b"]);
        let player = playing(&a);
        pick(&player, &a);
        assert!(!player.is_crossfading(), "the same song");
        wait("it plays again", || !player.is_idle());
        player.play(&b, Some(&b), None, None, false).unwrap();
        assert!(!player.is_crossfading(), "fading is off");
        wait("it plays", || !player.is_idle());
        player.set_paused(true);
        pick(&player, &a);
        assert!(!player.is_crossfading(), "paused");
    }
}
