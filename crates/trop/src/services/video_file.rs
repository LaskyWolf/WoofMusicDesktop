//! Makes an H.264 video out of pictures with libmpv, so it needs no other
//! program (Swift `ShareCardVideo` uses AVFoundation).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use libmpv2::Mpv;
use libmpv2::events::Event;

/// The encoders libmpv can have: not every build has the first one.
const ENCODERS: [&str; 3] = ["libx264", "libopenh264", "h264_mf"];
const TIMEOUT: Duration = Duration::from_secs(120);
/// Pictures are RGB, or full-range JPEGs. Other players expect this instead.
const FILTER: &str = "lavfi=[scale=out_color_matrix=bt709:out_range=tv,format=yuv420p]";

/// Writes `pictures`, in their order, as an MP4 that loops. `list` is written
/// with their paths. Blocks.
pub fn encode(pictures: &[PathBuf], fps: u32, list: &Path, video: &Path) -> Result<(), String> {
    // libmpv gives the last one no time on screen.
    let paths: String = pictures
        .iter()
        .chain(pictures.first())
        .map(|picture| format!("{}\n", picture.display()))
        .collect();
    std::fs::write(list, paths).map_err(|error| error.to_string())?;
    for encoder in ENCODERS {
        let done = encode_with(encoder, fps, list, video);
        let is_video = std::fs::metadata(video).is_ok_and(|file| file.len() > 0);
        match done {
            Ok(true) if is_video => return Ok(()),
            Ok(_) => log::info!("libmpv made no video with {encoder}"),
            Err(error) => log::info!("libmpv made no video with {encoder}: {error}"),
        }
        let _ = std::fs::remove_file(video);
    }
    Err("this computer's libmpv can't make H.264 videos".to_owned())
}

/// `false` when it takes too long. The video is whole once this returns.
fn encode_with(encoder: &str, fps: u32, list: &Path, video: &Path) -> Result<bool, libmpv2::Error> {
    let output = video.to_string_lossy();
    let fps = fps.to_string();
    let options = [
        ("config", "no"),
        ("load-scripts", "no"),
        ("ytdl", "no"),
        ("msg-level", "all=error"),
        ("audio", "no"),
        ("mf-fps", &fps),
        ("vf", FILTER),
        ("o", &output),
        ("of", "mp4"),
        // Starts to play before all of it has loaded.
        ("ofopts", "movflags=+faststart"),
        ("ovc", encoder),
    ];
    let mpv = Mpv::with_initializer(|init| {
        for (name, value) in options {
            init.set_option(name, value)?;
        }
        Ok(())
    })?;
    mpv.command("loadfile", &[&format!("mf://@{}", list.display())])?;
    let end = Instant::now() + TIMEOUT;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(false);
        }
        match mpv.wait_event(left.as_secs_f64()) {
            Some(Ok(Event::EndFile(_) | Event::Shutdown)) => return Ok(true),
            Some(Err(error)) => return Err(error),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use image::{Rgb, RgbImage};

    use super::*;

    #[test]
    fn pictures_become_a_video_and_a_missing_one_doesnt() {
        let dir = std::env::temp_dir().join(format!("woof video, %d {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pictures: Vec<PathBuf> = (0..48).map(|n| dir.join(format!("{n}.jpg"))).collect();
        for picture in &pictures {
            let image = RgbImage::from_pixel(108, 192, Rgb([200, 60, 30]));
            image.save(picture).unwrap();
        }
        let (list, video) = (dir.join("list.txt"), dir.join("Wöof: card.mp4"));
        assert_eq!(encode(&pictures, 24, &list, &video), Ok(()));
        assert_eq!(std::fs::read(&video).unwrap()[4..8], *b"ftyp");
        let mpv = Mpv::with_initializer(|init| {
            init.set_option("config", "no")?;
            init.set_option("vo", "null")?;
            init.set_option("pause", "yes")
        })
        .unwrap();
        mpv.command("loadfile", &[video.to_str().unwrap()]).unwrap();
        while !matches!(mpv.wait_event(10.0), Some(Ok(Event::PlaybackRestart))) {}
        assert_eq!(mpv.get_property::<f64>("duration"), Ok(2.0));
        assert_eq!(mpv.get_property::<i64>("width"), Ok(108));

        assert!(encode(&[dir.join("none.jpg")], 24, &list, &video).is_err());
        assert!(!video.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
