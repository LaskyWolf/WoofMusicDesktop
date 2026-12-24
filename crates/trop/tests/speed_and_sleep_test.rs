use std::time::{Duration, Instant};

use trop::player::playback_speed::PlaybackSpeed;
use trop::player::sleep_timer::SleepTimer;

#[test]
fn speed_resets_for_songs_and_remembers_podcasts() {
    let mut speed = PlaybackSpeed::default();
    let show = |id: &str| Some(id.to_owned());
    assert_eq!(speed.select("song", None), 1.0);
    assert_eq!(speed.set(1.26), Some(1.25));
    assert_eq!(speed.set(1.25), None);
    assert_eq!(speed.select("song", None), 1.25, "reloading keeps it");
    assert_eq!(speed.select("other", None), 1.0);

    assert_eq!(speed.select("episode", show("a")), 1.0);
    assert_eq!(speed.set(9.0), Some(3.0));
    assert_eq!(speed.select("song", None), 1.0);
    assert_eq!(speed.select("next episode", show("a")), 3.0);
    assert_eq!(speed.select("another show's", show("b")), 1.0);

    assert_eq!(PlaybackSpeed::label(1.0), "1×");
    assert_eq!(PlaybackSpeed::label(1.25), "1.25×");
    assert_eq!(PlaybackSpeed::label(1.5), "1.5×");
}

#[test]
fn speed_stays_in_range_for_bad_values() {
    let mut speed = PlaybackSpeed::default();
    speed.select("song", None);
    assert_eq!(speed.set(f64::NAN), None);
    assert_eq!(speed.rate, 1.0);
    assert_eq!(speed.set(-4.0), Some(0.5));
    assert_eq!(speed.set(f64::INFINITY), Some(3.0));
    // A hand-edited settings file must not start an episode at 0x or 99x.
    for bad in [0.0, 99.0, f64::NAN] {
        let mut speed = PlaybackSpeed::default();
        speed.show_rates.insert("a".to_owned(), bad);
        let rate = speed.select("episode", Some("a".to_owned()));
        assert!((0.5..=3.0).contains(&rate), "{bad} gave {rate}");
    }
}

#[test]
fn the_pitch_goes_back_to_normal_with_a_new_song() {
    let mut speed = PlaybackSpeed::default();
    speed.select("song", None);
    assert!(speed.set_pitch(20), "at most an octave");
    assert_eq!((speed.pitch, speed.pitch_factor()), (12, 2.0));
    speed.select("song", None);
    assert_eq!(speed.pitch, 12, "reloading keeps it");
    speed.select("other", None);
    assert_eq!((speed.pitch, speed.pitch_factor()), (0, 1.0));
    assert_eq!(
        [2, -3, 0].map(PlaybackSpeed::pitch_label),
        ["+2", "−3", "0"]
    );
}

#[test]
fn the_music_fades_before_the_countdown_ends() {
    let now = Instant::now();
    let mut timer = SleepTimer::default();
    timer.start(1, now);
    assert_eq!(timer.volume(now), None);
    assert_eq!(timer.volume(now + Duration::from_secs(56)), Some(0.5));
    timer.cancel();
    assert_eq!(timer.volume(now), Some(1.0), "the volume comes back");
    assert_eq!(timer.volume(now), None);
}

#[test]
fn sleep_timer_counts_down_once() {
    let now = Instant::now();
    let mut timer = SleepTimer::default();
    timer.start(15, now);
    assert!(timer.is_active());
    assert_eq!(timer.summary(now).as_deref(), Some("15 min left"));
    let later = now + Duration::from_secs(65);
    assert_eq!(timer.clock(later).as_deref(), Some("13:55"));
    assert!(!timer.due(now + Duration::from_secs(14 * 60)));
    assert!(timer.due(now + Duration::from_secs(15 * 60)));
    assert!(!timer.is_active());
    assert!(!timer.due(now + Duration::from_secs(16 * 60)));

    timer.stop_at_song_end();
    assert_eq!(timer.summary(now).as_deref(), Some("end of song"));
    assert!(!timer.due(now + Duration::from_secs(3600)));
    assert_eq!(timer.finish_message(), "Good night");
    assert_eq!(timer.finish_message(), "Sleep well");
}
