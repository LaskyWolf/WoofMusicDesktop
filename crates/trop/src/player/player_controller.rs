// Trop/Audio/PlayerController/PlayerController.swift: an mpv deck that loads,
// plays, pauses, seeks and stops a stream, and the spare deck crossfades and
// AutoMix play the next song on (`spare_deck`, `promote_spare`, `filter_chain`).
//
// Left out:
// - NowPlaying, PlaybackStateService, PlaybackSpeed, lock screen and remote
//   commands live in the app.
// - AVAudioSession, interruptions, route changes and `restoreAudioOutput`:
//   no desktop equivalent (each mpv opens its own output).
// - `pendingURL` parking: the deck is created synchronously in `new`, so mpv
//   is always ready before `play`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;

use libmpv2::events::Event;
use libmpv2::{Mpv, mpv_end_file_reason};
use swiftytube::streaming::volume_normalization::VolumeNormalization;

use super::switch_fade::Switch;
use crate::player::crossfade::{
    BASS_FILTER_LABEL, EFFECTS_LABEL, HIGH_PASS_LABEL, LOW_PASS_LABEL, fmt,
};
use crate::player::mix_planner::ECHO_REPEATS;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Stopped,
    Playing,
    Paused,
}

/// Fields Swift reads on the mpv event thread and writes on the main actor.
#[derive(Debug)]
pub(super) struct Shared {
    pub(super) play_state: State,
    pub(super) current_video_id: Option<String>,
    pending_video_id: Option<String>,
    desired_playing: bool,
    /// The playing file ended with an error (Swift `stopped(isEof: false)`),
    /// until `take_failed`.
    failed: bool,
    /// The volume slider, 0...1; mpv's volume is `100 × volume`.
    volume: f64,
    /// The equalizer's gains, `None` while it is off.
    equalizer: Option<Vec<f64>>,
    /// Swift `audioNormalization`: songs play at `normalization_gain`.
    normalization: bool,
    /// The playing song's loudness from YouTube, in dB.
    loudness: Option<f64>,
    /// Swift `persistentPlayPause`: a song picked while paused stays paused.
    persistent_play_pause: bool,
    /// Swift `gaplessPlayback`: mpv's `gapless-audio`.
    gapless: bool,
    /// The speed songs load at (Swift `PlaybackSpeed.rate`).
    speed: f64,
    /// The pitch factor songs load at.
    pitch: f64,
    /// While true, the outgoing song's end finishes the crossfade instead of
    /// stopping playback.
    pub(super) is_crossfading: bool,
    /// The decks swapped during the running mix: the playing deck is the
    /// incoming song, so its end is the song's end, not the outgoing one's.
    pub(super) mix_promoted: bool,
    /// Events for the crossfade, taken by `take_deck_events`.
    events: DeckEvents,
    /// False once mpv rejects the AutoMix bass or effect filters.
    has_bass_filter: bool,
    has_effect_filters: bool,
    has_logged_chain_failure: bool,
    /// The filters changed during a mix: they are set when it ends.
    refilters: bool,
}

/// What happened on the decks since the crossfade last asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeckEvents {
    /// The spare deck loaded the next song (Swift `Crossfade.deckLoaded`).
    pub spare_loaded: bool,
    /// The spare deck failed to load it (`deckFailed`).
    pub spare_failed: bool,
    /// The outgoing song ended during the mix (`outgoingEnded`).
    pub outgoing_ended: bool,
}

struct Decks {
    active: MpvDeck,
    /// Second mpv instance that plays the next song during a crossfade.
    /// Created on first use; swapped with `active` halfway through the fade.
    spare: Option<MpvDeck>,
}

/// One mpv instance. mpv handles are thread-safe, and the event thread holds a clone.
#[derive(Clone)]
pub struct MpvDeck {
    handle: Arc<Mpv>,
}

impl PartialEq for MpvDeck {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.handle, &other.handle)
    }
}

impl MpvDeck {
    /// Swift `deck(_:set:_:)`.
    pub fn set(&self, name: &str, value: &str) -> Result<(), libmpv2::Error> {
        self.handle.set_property(name, value)
    }

    /// Swift `deck(_:command:)`.
    pub fn command(&self, name: &str, args: &[&str]) -> Result<(), libmpv2::Error> {
        self.handle.command(name, args)
    }

    /// Playback position; `audio-pts` accounts for the audio output delay.
    pub fn position(&self) -> Option<f64> {
        ["audio-pts", "time-pos"]
            .iter()
            .find_map(|name| self.handle.get_property::<f64>(name).ok())
    }

    /// Whether no sound comes out: it's paused, loading, buffering or stopped.
    pub fn is_idle(&self) -> bool {
        self.handle.get_property("core-idle").unwrap_or(true)
    }

    /// Playback speed; 1 when unknown.
    pub fn speed(&self) -> f64 {
        self.handle.get_property("speed").unwrap_or(1.0)
    }

    /// A number property; 0 when unset or not ready.
    pub(super) fn double_property(&self, name: &str) -> f64 {
        self.handle.get_property(name).unwrap_or(0.0)
    }
}

pub struct PlayerController {
    decks: Arc<Mutex<Decks>>,
    pub(super) shared: Arc<Mutex<Shared>>,
    /// The fade into a song picked while another one played.
    pub(super) switch: Switch,
    is_running: Arc<AtomicBool>,
    event_loop_threads: Mutex<Vec<JoinHandle<()>>>,
}

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl PlayerController {
    /// Swift `applyPostInitProperties`: the stream CDN sees the same client as on iOS.
    pub const USER_AGENT: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1";

    /// Swift `init` + `startMpv`. Fails when libmpv cannot start.
    pub fn new() -> Result<Self, libmpv2::Error> {
        let active = MpvDeck {
            handle: Arc::new(Self::create_handle()?),
        };
        let shared = Arc::new(Mutex::new(Shared {
            play_state: State::Stopped,
            current_video_id: None,
            pending_video_id: None,
            desired_playing: false,
            failed: false,
            volume: 1.0,
            equalizer: None,
            normalization: false,
            loudness: None,
            persistent_play_pause: false,
            gapless: true,
            speed: 1.0,
            pitch: 1.0,
            is_crossfading: false,
            mix_promoted: false,
            events: DeckEvents::default(),
            has_bass_filter: true,
            has_effect_filters: true,
            has_logged_chain_failure: false,
            refilters: false,
        }));
        let decks = Arc::new(Mutex::new(Decks {
            active: active.clone(),
            spare: None,
        }));
        let is_running = Arc::new(AtomicBool::new(true));
        let thread =
            Self::start_event_loop(active, decks.clone(), shared.clone(), is_running.clone());
        Ok(Self {
            decks,
            shared,
            switch: Switch::default(),
            is_running,
            event_loop_threads: Mutex::new(vec![thread]),
        })
    }

    pub fn active_deck(&self) -> MpvDeck {
        lock(&self.decks).active.clone()
    }

    pub fn current_time(&self) -> f64 {
        self.active_deck().double_property("time-pos")
    }

    pub fn duration(&self) -> f64 {
        self.active_deck().double_property("duration")
    }

    /// Whether no sound comes out: it's paused, loading or buffering.
    pub fn is_idle(&self) -> bool {
        self.active_deck().is_idle()
    }

    pub fn play_state(&self) -> State {
        lock(&self.shared).play_state
    }

    pub fn current_video_id(&self) -> Option<String> {
        lock(&self.shared).current_video_id.clone()
    }

    /// File path or stream URL of the playing song.
    pub fn active_path(&self) -> Option<String> {
        self.active_deck().handle.get_property("path").ok()
    }

    // MARK: - Playback

    /// Plays `url` from `start` seconds (Swift `resumeOnLoad`), or from the
    /// beginning. `loudness` is the stream's, for Audio Normalization. With
    /// `fades`, a song that plays now is mixed into it (`switch_fade`).
    pub fn play(
        self: &Arc<Self>,
        url: &str,
        video_id: Option<&str>,
        start: Option<f64>,
        loudness: Option<f64>,
        fades: bool,
    ) -> Result<(), libmpv2::Error> {
        let fades = self.begin_switch(video_id, fades);
        let desired_playing = {
            let mut shared = lock(&self.shared);
            shared.failed = false;
            shared.desired_playing =
                !shared.persistent_play_pause || shared.play_state != State::Paused;
            shared.pending_video_id = video_id.map(str::to_string);
            shared.loudness = loudness;
            shared.desired_playing
        };
        log::info!("TRANSITION play videoId={}", video_id.unwrap_or("nil"));
        let deck = self.active_deck();
        let mpv = &deck.handle;
        mpv.set_property("pause", !desired_playing)?;
        // A cancelled crossfade can leave the deck faded or sped up.
        let volume = if fades { 0.0 } else { 100.0 * self.volume() };
        mpv.set_property("volume", volume)?;
        mpv.set_property("speed", self.speed())?;
        // An older libmpv has no `pitch`.
        let _ = mpv.set_property("pitch", lock(&self.shared).pitch);
        mpv.set_property("start", start.map_or("none".to_string(), fmt))?;
        self.apply_filters(&deck, None, None, loudness);
        if let Err(error) = mpv.command("loadfile", &[url, "replace"]) {
            log::error!("mpv_command loadfile failed result={error}");
            self.end_switch();
            return Err(error);
        }
        if desired_playing {
            lock(&self.shared).play_state = State::Playing;
        }
        Ok(())
    }

    pub fn seek(&self, time: f64) {
        self.end_switch();
        // With nothing loaded the seek fails by design.
        let is_loaded = self.play_state() != State::Stopped;
        if let Err(error) = self.active_deck().handle.set_property("time-pos", time)
            && is_loaded
        {
            log::error!("seek failed: mpv error {error}");
        }
    }

    /// Ends playback with nothing left to resume.
    pub fn stop(&self) {
        self.end_switch();
        {
            let mut shared = lock(&self.shared);
            shared.pending_video_id = None;
            shared.current_video_id = None;
            shared.desired_playing = false;
            shared.play_state = State::Stopped;
        }
        let _ = self.active_deck().command("stop", &[]);
    }

    pub fn set_paused(&self, paused: bool) {
        if paused {
            self.end_switch();
        }
        let mut shared = lock(&self.shared);
        // After the queue ends mpv holds no file: unpausing it would play silence.
        if !paused && shared.play_state == State::Stopped && shared.pending_video_id.is_none() {
            return;
        }
        shared.desired_playing = !paused;
        let currently_paused = shared.play_state != State::Playing;
        if currently_paused == paused {
            return;
        }
        let _ = self.active_deck().handle.set_property("pause", paused);
        shared.play_state = if paused {
            State::Paused
        } else {
            State::Playing
        };
    }

    pub fn toggle_play_pause(&self) {
        self.set_paused(self.play_state() == State::Playing);
    }

    // MARK: - Crossfade decks

    /// The second instance, created and started on first use. It starts
    /// muted when the playing deck is (`WOOF_MUTE`).
    pub fn spare_deck(&self) -> Result<MpvDeck, libmpv2::Error> {
        if let Some(spare) = lock(&self.decks).spare.clone() {
            return Ok(spare);
        }
        let spare = MpvDeck {
            handle: Arc::new(Self::create_handle()?),
        };
        if let Ok(mute) = self.active_deck().handle.get_property::<bool>("mute") {
            let _ = spare.handle.set_property("mute", mute);
        }
        let thread = Self::start_event_loop(
            spare.clone(),
            self.decks.clone(),
            self.shared.clone(),
            self.is_running.clone(),
        );
        lock(&self.event_loop_threads).push(thread);
        lock(&self.decks).spare = Some(spare.clone());
        Ok(spare)
    }

    /// A deck of its own that nothing listens to, for sound beside the
    /// queue (the Recap's music). It starts muted when the playing deck is.
    pub fn lone_deck(&self) -> Result<MpvDeck, libmpv2::Error> {
        let deck = MpvDeck {
            handle: Arc::new(Self::create_handle()?),
        };
        if let Ok(mute) = self.active_deck().handle.get_property::<bool>("mute") {
            let _ = deck.handle.set_property("mute", mute);
        }
        Ok(deck)
    }

    /// The spare deck once it exists.
    pub fn spare(&self) -> Option<MpvDeck> {
        lock(&self.decks).spare.clone()
    }

    /// Playback positions of two decks read together, so they can be compared.
    pub fn positions(&self, outgoing: &MpvDeck, incoming: &MpvDeck) -> Option<(f64, f64)> {
        Some((outgoing.position()?, incoming.position()?))
    }

    /// Makes the spare deck the playing one. The old deck keeps fading out
    /// as the new spare until the crossfade pauses it.
    pub fn promote_spare(&self, video_id: &str, loudness: Option<f64>) {
        if self.swap_decks().is_none() {
            return;
        }
        let mut shared = lock(&self.shared);
        shared.current_video_id = Some(video_id.to_string());
        shared.pending_video_id = None;
        shared.loudness = loudness;
        shared.mix_promoted = true;
    }

    /// Swaps the two decks. The one that played, or `None` without a spare.
    pub(super) fn swap_decks(&self) -> Option<MpvDeck> {
        let mut decks = lock(&self.decks);
        let spare = decks.spare.take()?;
        let old = std::mem::replace(&mut decks.active, spare);
        decks.spare = Some(old.clone());
        Some(old)
    }

    /// Swift `isCrossfading`.
    pub fn set_crossfading(&self, on: bool) {
        let refilters = {
            let mut shared = lock(&self.shared);
            shared.is_crossfading = on;
            shared.mix_promoted = false;
            !on && std::mem::take(&mut shared.refilters)
        };
        if refilters {
            self.refilter();
        }
    }

    pub fn is_crossfading(&self) -> bool {
        lock(&self.shared).is_crossfading
    }

    pub fn volume(&self) -> f64 {
        lock(&self.shared).volume
    }

    /// Sets the volume slider (0...1). A running crossfade picks it up on
    /// its next step; otherwise the playing deck changes now.
    pub fn set_volume(&self, volume: f64) {
        let crossfading = {
            let mut shared = lock(&self.shared);
            shared.volume = volume.clamp(0.0, 1.0);
            shared.is_crossfading
        };
        if !crossfading {
            let _ = self
                .active_deck()
                .set("volume", &fmt(100.0 * volume.clamp(0.0, 1.0)));
        }
    }

    /// This app's own volume in the system mixer (its row in KDE's audio
    /// applet), 0–1. `None` until the sound output is open.
    pub fn stream_volume(&self) -> Option<f64> {
        // A song that fades in has no output of its own until it's heard.
        [Some(self.active_deck()), self.switching_from()]
            .into_iter()
            .flatten()
            .find_map(|deck| deck.handle.get_property::<f64>("ao-volume").ok())
            .map(|volume| volume / 100.0)
    }

    /// Sets that mixer volume on both decks, so a mix doesn't jump.
    pub fn set_stream_volume(&self, volume: f64) {
        let value = fmt(100.0 * volume.clamp(0.0, 1.0));
        let _ = self.active_deck().set("ao-volume", &value);
        if let Some(spare) = self.spare() {
            let _ = spare.set("ao-volume", &value);
        }
    }

    pub fn speed(&self) -> f64 {
        lock(&self.shared).speed
    }

    /// The speed of the playing song and the next ones loaded (Swift
    /// `setSpeed`; mpv keeps the pitch). The app ends a running mix first.
    pub fn set_speed(&self, rate: f64) {
        lock(&self.shared).speed = rate;
        let _ = self.active_deck().set("speed", &fmt(rate));
    }

    /// The speed the next song loads at, at its own pitch. The playing one
    /// keeps its own.
    pub fn set_next_speed(&self, rate: f64, pitch: f64) {
        let mut shared = lock(&self.shared);
        (shared.speed, shared.pitch) = (rate, pitch);
    }

    /// The pitch of the playing song, as a factor. The app ends a running
    /// mix first.
    pub fn set_pitch(&self, factor: f64) {
        lock(&self.shared).pitch = factor;
        let _ = self.active_deck().set("pitch", &fmt(factor));
    }

    /// Whether this libmpv can change the pitch; versions before 0.40 can't.
    pub fn has_pitch(&self) -> bool {
        self.active_deck()
            .handle
            .get_property::<f64>("pitch")
            .is_ok()
    }

    /// Turns the equalizer on with `gains`, or off with `None`. The playing
    /// song gets it now unless a mix runs; the next song loads with it.
    pub fn set_equalizer(&self, gains: Option<Vec<f64>>) {
        lock(&self.shared).equalizer = gains;
        self.refilter();
    }

    /// Turns Audio Normalization on or off, like `set_equalizer`.
    pub fn set_normalization(&self, on: bool) {
        lock(&self.shared).normalization = on;
        self.refilter();
    }

    /// Swift `applyPlaybackSettings`' `gapless-audio`; the next song loads with it.
    pub fn set_gapless(&self, on: bool) {
        lock(&self.shared).gapless = on;
        let _ = self
            .active_deck()
            .set("gapless-audio", if on { "yes" } else { "no" });
    }

    pub fn set_persistent_play_pause(&self, on: bool) {
        lock(&self.shared).persistent_play_pause = on;
    }

    /// Rebuilds the playing song's filters, after the mix if one runs.
    fn refilter(&self) {
        let (crossfading, loudness) = {
            let mut shared = lock(&self.shared);
            shared.refilters = shared.is_crossfading;
            (shared.is_crossfading, shared.loudness)
        };
        if !crossfading {
            self.apply_filters(&self.active_deck(), None, None, loudness);
        }
    }

    /// Whether the playing file ended with an error since the last call: the
    /// app retries it instead of moving on.
    pub fn take_failed(&self) -> bool {
        std::mem::take(&mut lock(&self.shared).failed)
    }

    /// The deck events since the last call.
    pub fn take_deck_events(&self) -> DeckEvents {
        std::mem::take(&mut lock(&self.shared).events)
    }

    pub fn has_bass_filter(&self) -> bool {
        lock(&self.shared).has_bass_filter
    }

    pub fn has_effect_filters(&self) -> bool {
        lock(&self.shared).has_effect_filters
    }

    /// Swift `applyPlaybackSettings`: sets `deck`'s filter chain. mpv rejects
    /// the whole chain when its FFmpeg build lacks a filter, so the chain is
    /// set again without the AutoMix effects, then without the bass filter,
    /// and mixes skip what is missing.
    pub fn apply_filters(
        &self,
        deck: &MpvDeck,
        bass_gain: Option<f64>,
        echo_delay: Option<f64>,
        loudness: Option<f64>,
    ) {
        let (has_bass, has_effects, equalizer, gain, gapless) = {
            let shared = lock(&self.shared);
            (
                shared.has_bass_filter,
                shared.has_effect_filters,
                shared.equalizer.clone(),
                normalization_gain(loudness).filter(|_| shared.normalization),
                shared.gapless,
            )
        };
        let _ = deck.set("gapless-audio", if gapless { "yes" } else { "no" });
        let tiers = [(true, true), (false, true), (true, false), (false, false)]
            .into_iter()
            .filter(|(bass, effects)| (has_bass || !bass) && (has_effects || !effects));
        let (accepted, failure) = Self::set_first_accepted_chain(deck, tiers, |bass, effects| {
            filter_chain(
                bass_gain,
                echo_delay,
                bass,
                effects,
                equalizer.as_deref(),
                gain,
            )
        });
        self.record_filter_support(accepted, failure);
    }

    /// Sets the first chain mpv accepts, from the richest tier down. Returns
    /// the accepted `(bass, effects)` tier and the last failure when none was.
    fn set_first_accepted_chain(
        deck: &MpvDeck,
        tiers: impl Iterator<Item = (bool, bool)>,
        chain_for: impl Fn(bool, bool) -> String,
    ) -> ((bool, bool), Option<(String, libmpv2::Error)>) {
        let mut failure = None;
        for (bass, effects) in tiers {
            let chain = chain_for(bass, effects);
            match deck.set("af", &chain) {
                Ok(()) => return ((bass, effects), None),
                Err(error) => failure = Some((chain, error)),
            }
        }
        ((false, false), failure)
    }

    /// Turns off the filters mpv rejected and logs the first chain failure.
    fn record_filter_support(
        &self,
        accepted: (bool, bool),
        failure: Option<(String, libmpv2::Error)>,
    ) {
        let mut shared = lock(&self.shared);
        if shared.has_effect_filters && !accepted.1 {
            shared.has_effect_filters = false;
            log::info!("mpv rejected the AutoMix effect filters; AutoMix mixes without effects");
        }
        if shared.has_bass_filter && !accepted.0 {
            shared.has_bass_filter = false;
            log::info!("mpv has no bass filter; AutoMix mixes without the bass dip");
        }
        // Logged once: the same settings fail the same way on every song.
        if let Some((chain, error)) = failure
            && !shared.has_logged_chain_failure
        {
            shared.has_logged_chain_failure = true;
            log::error!("Failed to set af chain '{chain}': mpv error {error}");
        }
    }

    // MARK: - mpv lifecycle & event loop

    fn create_handle() -> Result<Mpv, libmpv2::Error> {
        let mpv = Mpv::with_initializer(|init| {
            Self::apply_mpv_startup_options(&init)?;
            log::info!("mpv initializing...");
            Ok(())
        })
        .inspect_err(|error| log::error!("mpv_initialize failed: {error}"))?;
        log::info!("mpv initialized successfully");
        Self::apply_post_init_properties(&mpv)?;
        Ok(mpv)
    }

    /// Swift `applyMpvStartupOptions`, minus the Apple-only `hwdec` and `audio-exclusive`.
    fn apply_mpv_startup_options(init: &libmpv2::MpvInitializer) -> Result<(), libmpv2::Error> {
        for (name, value) in [
            ("vo", "null"),
            ("vid", "no"),
            ("force-window", "no"),
            ("msg-level", "all=error"),
            ("keep-open", "no"),
            ("cache", "yes"),
            ("cache-secs", "120"),
            ("demuxer-max-bytes", "200M"),
            ("gapless-audio", "yes"),
            // The name the system's volume mixer shows for this sound.
            ("audio-client-name", "WoofMusic"),
            // The sound's title in the mixer, instead of the stream's address.
            ("title", "WoofMusic"),
        ] {
            init.set_option(name, value)?;
        }
        // Pulse first on Linux: PipeWire's own output names the app after the
        // program file ("woofmusic"), Pulse uses `audio-client-name`.
        #[cfg(target_os = "linux")]
        init.set_option("ao", "pulse,pipewire,alsa")?;
        Ok(())
    }

    /// Swift also sets `tls-ca-file` to a bundled cacert.pem; desktop mpv uses the system store.
    fn apply_post_init_properties(mpv: &Mpv) -> Result<(), libmpv2::Error> {
        mpv.set_property("user-agent", Self::USER_AGENT)
    }

    fn start_event_loop(
        deck: MpvDeck,
        decks: Arc<Mutex<Decks>>,
        shared: Arc<Mutex<Shared>>,
        is_running: Arc<AtomicBool>,
    ) -> JoinHandle<()> {
        std::thread::Builder::new()
            .name("PlayerController.eventLoop".into())
            .spawn(move || Self::event_loop(&deck, &decks, &shared, &is_running))
            .expect("spawn mpv event thread")
    }

    fn event_loop(
        deck: &MpvDeck,
        decks: &Mutex<Decks>,
        shared: &Mutex<Shared>,
        is_running: &AtomicBool,
    ) {
        while is_running.load(Ordering::Acquire) {
            // Blocks until an event; Drop sends `quit`, which ends with Shutdown.
            let event = deck.handle.wait_event(-1.0);
            if matches!(event, Some(Ok(Event::Shutdown))) {
                break;
            }
            // The spare deck reports to the crossfade only.
            if lock(decks).active != *deck {
                Self::handle_spare_event(shared, event);
                continue;
            }
            match event {
                Some(Ok(Event::FileLoaded)) => Self::handle_file_loaded(deck, shared),
                Some(Ok(Event::StartFile)) => log::debug!("TRANSITION START_FILE"),
                Some(Ok(Event::EndFile(reason))) => Self::handle_end_file(shared, reason),
                // libmpv2 reports an END_FILE with an error as `Err` (we send no async commands).
                Some(Err(error)) => {
                    log::debug!("TRANSITION END_FILE error={error}");
                    Self::handle_end_file(shared, mpv_end_file_reason::Error);
                }
                _ => {}
            }
        }
    }

    /// The spare deck's event: it only tells the crossfade whether it loaded.
    fn handle_spare_event(shared: &Mutex<Shared>, event: Option<Result<Event, libmpv2::Error>>) {
        let mut shared = lock(shared);
        match event {
            Some(Ok(Event::FileLoaded)) => shared.events.spare_loaded = true,
            Some(Err(error)) => {
                log::warn!("Spare deck failed to load: {error}");
                shared.events.spare_failed = true;
            }
            Some(Ok(Event::EndFile(reason))) if reason == mpv_end_file_reason::Error => {
                log::warn!("Spare deck failed to load: end of file with an error");
                shared.events.spare_failed = true;
            }
            _ => {}
        }
    }

    fn handle_file_loaded(deck: &MpvDeck, shared: &Mutex<Shared>) {
        let mpv = &deck.handle;
        let mut shared = lock(shared);
        let mut paused = mpv.get_property::<bool>("pause").unwrap_or(true);
        if paused && shared.desired_playing {
            let _ = mpv.set_property("pause", false);
            paused = mpv.get_property::<bool>("pause").unwrap_or(true);
        }
        let actually_playing = !paused;
        log::debug!(
            "TRANSITION FILE_LOADED videoId={} playing={actually_playing}",
            shared.pending_video_id.as_deref().unwrap_or("nil")
        );
        shared.play_state = if actually_playing {
            State::Playing
        } else {
            State::Paused
        };
        // A late event of a skipped song found the next song's id, so this one finds none.
        if let Some(pending) = shared.pending_video_id.take() {
            shared.current_video_id = Some(pending);
        }
    }

    fn handle_end_file(shared: &Mutex<Shared>, reason: libmpv2::EndFileReason) {
        let is_eof = reason == mpv_end_file_reason::Eof;
        let is_error = reason == mpv_end_file_reason::Error;
        let mut shared = lock(shared);
        log::debug!("TRANSITION END_FILE reason={reason} isEof={is_eof} isError={is_error}");
        if is_error {
            shared.current_video_id = None;
            shared.failed = true;
            shared.play_state = State::Stopped;
        } else if is_eof && shared.is_crossfading && !shared.mix_promoted {
            // The outgoing song ran out before the mix swapped decks.
            shared.events.outgoing_ended = true;
        } else if is_eof {
            // The app sees `Stopped` and advances the queue.
            shared.play_state = State::Stopped;
        } else {
            log::debug!("END_FILE non-EOF ignored for auto-advance");
        }
    }
}

impl Drop for PlayerController {
    /// Swift `deinit`: stop the event loop, then mpv is destroyed with the last handle.
    fn drop(&mut self) {
        self.is_running.store(false, Ordering::Release);
        {
            let decks = lock(&self.decks);
            for deck in std::iter::once(&decks.active).chain(&decks.spare) {
                let _ = deck.command("quit", &[]);
            }
        }
        for thread in lock(&self.event_loop_threads).drain(..) {
            let _ = thread.join();
        }
    }
}

/// Swift `filterChain`: a bass filter (flat unless `bass_gain` is set), a
/// high-pass and a low-pass (bypassed), the echo and reverb sends of
/// `effects_graph` (silent), the equalizer and the normalization `volume_gain`.
/// Always present, so turning AutoMix on or off never rebuilds the filters of
/// the playing song.
pub fn filter_chain(
    bass_gain: Option<f64>,
    echo_delay: Option<f64>,
    includes_bass: bool,
    includes_effects: bool,
    equalizer: Option<&[f64]>,
    volume_gain: Option<f64>,
) -> String {
    let mut filters = Vec::new();
    if includes_bass {
        let bass = fmt(bass_gain.unwrap_or(0.0));
        filters.push(format!("@{BASS_FILTER_LABEL}:bass=f=180:g={bass}"));
    }
    if includes_effects {
        // 1 kHz is valid at any sample rate; `m=0` passes the sound through.
        filters.push(format!("@{HIGH_PASS_LABEL}:highpass=f=1000:m=0"));
        filters.push(format!("@{LOW_PASS_LABEL}:lowpass=f=1000:m=0"));
        let graph = effects_graph(echo_delay);
        filters.push(format!(
            "@{EFFECTS_LABEL}:lavfi=graph=%{}%{graph}",
            graph.len()
        ));
    }
    if let Some(eq) = equalizer.and_then(crate::player::equalizer::filter) {
        filters.push(eq);
    }
    if let Some(gain) = volume_gain {
        filters.push(format!("volume={}dB", fmt(gain)));
    }
    filters.join(",")
}

/// The normalization gain in dB (SwiftyTube `VolumeNormalization`): `loudness`
/// is relative to YouTube's target, so louder songs are turned down by the
/// difference and quieter ones play as they are. None without a loudness.
pub fn normalization_gain(loudness: Option<f64>) -> Option<f64> {
    loudness
        .filter(|l| l.is_finite())
        .map(|l| VolumeNormalization::gain_db(Some(l)))
}

/// Swift `effectsGraph`: the song split into a dry path and two sends, mixed
/// back together: an echo repeating on the beat (when the tempo is known) and
/// a reverb-like tail of many short echoes. Both sends start at 0. `aecho`
/// delays can't change live, so the echo is built for the song's beat when it
/// loads. `duration=first` ends with the song, so the tails add no silence.
pub fn effects_graph(echo_delay: Option<f64>) -> String {
    let reverb = "[verb]volume@verbsend=0,aecho=0.7:0.7:13|19|29|37:0.5|0.4|0.3|0.2,\
        aecho=0:0.6:41|67|97|131|173|223|281|353|439|547|677|839:\
        0.6|0.5|0.42|0.35|0.29|0.24|0.2|0.17|0.14|0.12|0.1|0.08[wet]";
    let Some(echo_delay) = echo_delay else {
        return format!(
            "asplit=2[dry][verb];{reverb};[dry]volume@dry=1[d];[d][wet]amix=inputs=2:normalize=0:duration=first"
        );
    };
    let repeats = 1..=ECHO_REPEATS;
    let delays: Vec<String> = repeats
        .clone()
        .map(|n| fmt(echo_delay * 1000.0 * n as f64))
        .collect();
    let decays: Vec<String> = repeats
        .map(|n| fmt(0.5 * 0.6_f64.powi(n as i32 - 1)))
        .collect();
    format!(
        "asplit=3[dry][echo][verb];[echo]volume@echosend=0,aecho=0:1:{}:{}[rep];{reverb};\
         [dry]volume@dry=1[d];[d][rep][wet]amix=inputs=3:normalize=0:duration=first",
        delays.join("|"),
        decays.join("|")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shared(is_crossfading: bool, mix_promoted: bool) -> Mutex<Shared> {
        Mutex::new(Shared {
            play_state: State::Playing,
            current_video_id: None,
            pending_video_id: None,
            desired_playing: true,
            failed: false,
            volume: 1.0,
            equalizer: None,
            normalization: false,
            loudness: None,
            persistent_play_pause: false,
            gapless: true,
            speed: 1.0,
            pitch: 1.0,
            is_crossfading,
            mix_promoted,
            events: DeckEvents::default(),
            has_bass_filter: true,
            has_effect_filters: true,
            has_logged_chain_failure: false,
            refilters: false,
        })
    }

    #[test]
    fn the_end_of_the_deck_before_the_swap_is_the_outgoing_song() {
        let shared = shared(true, false);
        PlayerController::handle_end_file(&shared, mpv_end_file_reason::Eof);
        let shared = lock(&shared);
        assert!(shared.events.outgoing_ended);
        assert_eq!(shared.play_state, State::Playing);
    }

    #[test]
    fn the_end_of_the_promoted_deck_ends_the_song() {
        // The incoming song is shorter than the rest of the mix.
        let shared = shared(true, true);
        PlayerController::handle_end_file(&shared, mpv_end_file_reason::Eof);
        let shared = lock(&shared);
        assert!(!shared.events.outgoing_ended);
        assert_eq!(shared.play_state, State::Stopped);
    }
}
