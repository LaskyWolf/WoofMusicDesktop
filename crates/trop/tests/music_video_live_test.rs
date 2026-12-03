//! Live, anonymous check of music videos (no cookies, no account): finds a
//! song's video and back, then plays its picture next to a clock.
//!
//! cargo test -p trop --test music_video_live_test -- --ignored --nocapture

use std::time::{Duration, Instant};

use swiftytube::auth::auth_state::AuthState;
use swiftytube::core::swiftytube_config::SwiftyTubeConfig;
use swiftytube::networking::inner_tube_client::InnerTubeClient;
use trop::audio::music_video_picture::{MusicVideoPicture, VideoStream};
use trop::audio::music_videos::MusicVideos;
use trop::networking::models::yt_item::{SongItem, YTArtist};

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs network and libmpv"]
async fn finds_a_video_and_its_picture_follows_the_sound() {
    let client = InnerTubeClient::new(SwiftyTubeConfig::music(), AuthState::guest());
    client.ensure_visitor_data(None, None).await.unwrap();

    let song = SongItem {
        video_id: "5NV6Rdv1a3I".to_owned(),
        title: "Get Lucky (feat. Pharrell Williams and Nile Rodgers)".to_owned(),
        artists: vec![YTArtist {
            name: "Daft Punk".to_owned(),
            id: None,
        }],
        ..SongItem::default()
    };
    let mut videos = MusicVideos::default();
    let found = MusicVideos::find(&client, song.clone()).await;
    println!("found: {found:#?}");
    videos.add(found.expect("YouTube answers"));
    println!("has a video: {}", videos.has_video(&song));

    // A long-lived official video.
    let stream = VideoStream::load(&client, "dQw4w9WgXcQ", false)
        .await
        .expect("an HLS video");
    println!("picture: {}x{}", stream.width, stream.height);

    tokio::task::spawn_blocking(move || {
        let start = 60.0;
        let speed = 1.0;
        let began = Instant::now();
        let mut picture = MusicVideoPicture::new(&stream, start).unwrap();
        let mut drifts = Vec::new();
        for step in 0..24 {
            // Halfway, the sound jumps.
            let jump = if step < 12 { 0.0 } else { 70.0 };
            let time = start + jump + began.elapsed().as_secs_f64() * speed;
            picture.follow(time, true, speed);
            assert!(!picture.has_failed());
            let shown = picture.position().unwrap_or(0.0);
            let frames = picture.frames.latest(|frame| frame.number);
            println!(
                "{time:7.2}  picture {shown:7.2}  drift {:6.2}  frames {frames}",
                time - shown
            );
            drifts.push((time - shown).abs());
            std::thread::sleep(Duration::from_millis(500));
        }
        assert!(picture.is_ready());
        let is_drawn = |frame: &trop::audio::music_video_picture::Frame| {
            frame.pixels().iter().any(|byte| *byte > 32)
        };
        assert!(picture.frames.latest(is_drawn));
        assert!(drifts[11] < 0.2 && drifts[23] < 0.2, "{drifts:?}");
    })
    .await
    .unwrap();
}
