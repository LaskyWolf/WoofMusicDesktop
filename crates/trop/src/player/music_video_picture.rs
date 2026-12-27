//! `MusicVideoPicture` of Trop/Audio/MusicVideos.swift: a music video's picture.
//! Another mpv plays the sound, and the picture follows its time.
//!
//! Swift shows it with an AVPlayer. Here a second, silent mpv draws the frames
//! into memory (its software renderer) on a thread of its own, and the app
//! shows them.

use std::ffi::{c_int, c_void};
use std::fmt;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Instant;

use libmpv2::events::Event;
use libmpv2::{Mpv, mpv_end_file_reason};
use libmpv2_sys as sys;
use reqwest::Url;
use swiftytube::core::youtube_client::YouTubeClient;
use swiftytube::networking::http_client::HttpClient;
use swiftytube::networking::inner_tube_client::{InnerTubeClient, PlayerArgs};
use swiftytube::streaming::player_response::PlayerResponse;

use crate::player::player_controller::PlayerController;

/// The most detail it loads, as a height. A cropped picture is enlarged, so it
/// needs more.
const FULL_HD: u32 = 1080;
const HD: u32 = 720;

/// Seconds apart from the sound: closer than the first is in time, and further
/// than the second jumps. In between, the picture runs a little faster or slower.
const IN_TIME: f64 = 0.04;
const MAX_DRIFT: f64 = 0.7;
const MAX_PAUSED_DRIFT: f64 = 0.1;
const MAX_CORRECTION: f64 = 0.1;
/// The most seconds a jump aims ahead, for the time it takes itself.
const MAX_LEAD: f64 = 3.0;

/// mpv is fastest with rows and memory that start on this many bytes.
const ALIGNMENT: usize = 64;
const PIXEL_BYTES: usize = 4;
/// The largest side a playlist can ask for, so a wrong one can't fill the memory.
const MAX_SIDE: u32 = 4096;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// One quality of a video: its HLS playlist and the size of its picture.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoStream {
    pub url: String,
    pub width: u32,
    pub height: u32,
}

impl VideoStream {
    /// These clients give HLS. `None` when the video has none that can be played.
    pub async fn load(client: &InnerTubeClient, video_id: &str, is_cropped: bool) -> Option<Self> {
        let max_height = if is_cropped { FULL_HD } else { HD };
        for youtube in [YouTubeClient::VISION_OS, YouTubeClient::IOS] {
            let response = client
                .player_response::<PlayerResponse>(PlayerArgs {
                    video_id: video_id.to_owned(),
                    client: Some(youtube),
                    ..PlayerArgs::default()
                })
                .await;
            let Some(url) = response
                .ok()
                .filter(PlayerResponse::is_playable)
                .and_then(|response| response.streaming_data?.hls_manifest_url)
                .and_then(|url| Url::parse(&url).ok())
            else {
                continue;
            };
            let Ok(answer) = HttpClient::data_from(url.clone(), client.session()).await else {
                continue;
            };
            let playlist = String::from_utf8_lossy(&answer.data);
            if let Some(stream) = Self::best(&playlist, &url, max_height) {
                return Some(stream);
            }
        }
        log::info!("No HLS video for {video_id}");
        None
    }

    /// The largest picture up to `max_height` in an HLS master playlist. Of
    /// two, H.264 is the easier one to play.
    fn best(playlist: &str, base: &Url, max_height: u32) -> Option<Self> {
        let mut lines = playlist.lines();
        let mut best: Option<(u32, bool, Self)> = None;
        while let Some(line) = lines.next() {
            let Some(info) = line.strip_prefix("#EXT-X-STREAM-INF:") else {
                continue;
            };
            let (Some((width, height)), Some(url)) = (
                resolution(info),
                lines.next().and_then(|url| base.join(url.trim()).ok()),
            ) else {
                continue;
            };
            let sides = 1..=MAX_SIDE;
            if !matches!(url.scheme(), "http" | "https")
                || !sides.contains(&width)
                || !sides.contains(&height)
                || width.min(height) > max_height
            {
                continue;
            }
            let rank = (width.min(height), info.contains("avc1"));
            if best.as_ref().is_none_or(|(h, avc, _)| rank > (*h, *avc)) {
                let url = url.into();
                best = Some((rank.0, rank.1, Self { url, width, height }));
            }
        }
        best.map(|(_, _, stream)| stream)
    }
}

/// `RESOLUTION=1280x720` of an `#EXT-X-STREAM-INF` line.
fn resolution(info: &str) -> Option<(u32, u32)> {
    let (_, size) = info.split_once("RESOLUTION=")?;
    let (width, height) = size.split(',').next()?.split_once('x')?;
    Some((width.parse().ok()?, height.parse().ok()?))
}

/// A drawn frame: rows of red, green, blue and one unused byte.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    /// Bytes from one row to the next.
    pub stride: usize,
    /// Counts the frames drawn. 0: none yet.
    pub number: u64,
    bytes: Vec<u8>,
    /// Where the first row starts in `bytes`, so it's aligned.
    start: usize,
}

impl Frame {
    fn new(width: u32, height: u32) -> Self {
        let stride = (width as usize * PIXEL_BYTES).next_multiple_of(ALIGNMENT);
        let bytes = vec![0; stride * height as usize + ALIGNMENT];
        let start = bytes.as_ptr().align_offset(ALIGNMENT).min(ALIGNMENT);
        Self {
            width,
            height,
            stride,
            number: 0,
            bytes,
            start,
        }
    }

    pub fn pixels(&self) -> &[u8] {
        &self.bytes[self.start..][..self.stride * self.height as usize]
    }
}

#[derive(Default)]
struct Signal {
    has_update: bool,
    has_ended: bool,
}

/// The frames of one picture, shared with what shows them.
pub struct Frames {
    latest: Mutex<Frame>,
    signal: Mutex<Signal>,
    changed: Condvar,
    /// When a frame was last put on screen.
    shown: Mutex<Option<Instant>>,
}

impl fmt::Debug for Frames {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Frames").finish_non_exhaustive()
    }
}

impl Frames {
    /// Reads the latest frame. Drawing waits meanwhile.
    pub fn latest<T>(&self, read: impl FnOnce(&Frame) -> T) -> T {
        read(&lock(&self.latest))
    }

    /// `latest`, to put it on screen.
    pub fn show<T>(&self, read: impl FnOnce(&Frame) -> T) -> T {
        *lock(&self.shown) = Some(Instant::now());
        self.latest(read)
    }

    pub fn last_shown(&self) -> Option<Instant> {
        *lock(&self.shown)
    }

    fn tell(&self, change: impl FnOnce(&mut Signal)) {
        change(&mut lock(&self.signal));
        self.changed.notify_one();
    }

    /// Waits for mpv to have something new. `false` once the picture is gone.
    fn wait(&self) -> bool {
        let signal = lock(&self.signal);
        let mut signal = self
            .changed
            .wait_while(signal, |s| !s.has_update && !s.has_ended)
            .unwrap_or_else(|e| e.into_inner());
        signal.has_update = false;
        !signal.has_ended
    }
}

/// mpv's software renderer. The thread that draws owns it.
struct Renderer {
    context: *mut sys::mpv_render_context,
    /// mpv's callback points at them, so they must outlive the context. `Drop`
    /// frees the context, and fields go after it.
    frames: Arc<Frames>,
    /// The context must go before its mpv, so it keeps mpv alive too.
    _mpv: Arc<Mpv>,
}

// SAFETY: a context has no thread of its own. It's made on one thread, then
// moved to the drawing thread, the only one that uses it from then on.
unsafe impl Send for Renderer {}

impl Renderer {
    fn new(mpv: Arc<Mpv>, frames: Arc<Frames>) -> Result<Self, libmpv2::Error> {
        let mut context = null_mut();
        let mut params = [
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE,
                sys::MPV_RENDER_API_TYPE_SW.as_ptr(),
            ),
            END,
        ];
        // SAFETY: `mpv` is a running player, and the parameters and `context`
        // outlive the call, which only reads the parameters.
        let error = unsafe {
            sys::mpv_render_context_create(&mut context, mpv.ctx.as_ptr(), params.as_mut_ptr())
        };
        if error < 0 {
            return Err(libmpv2::Error::Raw(error));
        }
        let data = Arc::as_ptr(&frames).cast_mut().cast();
        // SAFETY: the context was just made. `data` points at `frames`, which
        // this renderer keeps until after it frees the context.
        unsafe { sys::mpv_render_context_set_update_callback(context, Some(has_update), data) };
        Ok(Self {
            context,
            frames,
            _mpv: mpv,
        })
    }

    /// Draws each new frame until the picture is gone.
    fn run(self, mut back: Frame) {
        let mut number = 0;
        while self.frames.wait() {
            // SAFETY: the context is alive, and only this thread uses it.
            let flags = unsafe { sys::mpv_render_context_update(self.context) };
            let has_frame = sys::mpv_render_update_flag_MPV_RENDER_UPDATE_FRAME as u64;
            if flags & has_frame != 0 && self.draw(&mut back) {
                number += 1;
                back.number = number;
                std::mem::swap(&mut *lock(&self.frames.latest), &mut back);
            }
        }
    }

    /// Draws the current frame. mpv waits for the time to show it first.
    fn draw(&self, frame: &mut Frame) -> bool {
        let mut size = [frame.width as c_int, frame.height as c_int];
        let mut stride = frame.stride;
        let mut params = [
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_SIZE,
                size.as_mut_ptr(),
            ),
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_FORMAT,
                c"rgb0".as_ptr(),
            ),
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_STRIDE,
                &raw mut stride,
            ),
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_POINTER,
                frame.bytes[frame.start..].as_mut_ptr(),
            ),
            END,
        ];
        // SAFETY: the context is alive, and only this thread uses it. Every
        // parameter outlives the call. `Frame::new` made room for `stride`
        // bytes in each of the `height` rows after `start`.
        let error = unsafe { sys::mpv_render_context_render(self.context, params.as_mut_ptr()) };
        error >= 0
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        // SAFETY: nothing else uses the context, its mpv is still alive, and
        // mpv doesn't call `has_update` again after this.
        unsafe { sys::mpv_render_context_free(self.context) };
    }
}

const END: sys::mpv_render_param = sys::mpv_render_param {
    type_: sys::mpv_render_param_type_MPV_RENDER_PARAM_INVALID,
    data: null_mut(),
};

fn param<T>(kind: sys::mpv_render_param_type, data: *const T) -> sys::mpv_render_param {
    sys::mpv_render_param {
        type_: kind,
        data: data.cast_mut().cast(),
    }
}

/// mpv calls it on its own threads, where it must not call mpv back.
unsafe extern "C" fn has_update(frames: *mut c_void) {
    // SAFETY: `Renderer::new` set it to the `Frames` the renderer keeps alive.
    let frames = unsafe { &*frames.cast_const().cast::<Frames>() };
    frames.tell(|signal| signal.has_update = true);
}

/// Tells the drawing thread that the picture is gone.
struct End(Arc<Frames>);

impl Drop for End {
    fn drop(&mut self) {
        self.0.tell(|signal| signal.has_ended = true);
    }
}

pub struct MusicVideoPicture {
    mpv: Arc<Mpv>,
    /// After `mpv`, because fields drop in order: the drawing thread then has
    /// the last one, and closes it. That can take a moment.
    _end: End,
    pub frames: Arc<Frames>,
    has_failed: bool,
    is_paused: bool,
    speed: f64,
    is_seeking: bool,
    /// How much a jump falls behind while it loads, learned from earlier jumps.
    lead: f64,
}

impl MusicVideoPicture {
    /// Loads the picture at `time`, paused. `follow` plays it.
    pub fn new(stream: &VideoStream, time: f64) -> Result<Self, libmpv2::Error> {
        let start = time.max(0.0).to_string();
        // The last frame stays when the sound is longer.
        let options = [
            ("start", start.as_str()),
            ("keep-open", "yes"),
            ("keep-open-pause", "no"),
        ];
        Self::open(&stream.url, (stream.width, stream.height), &options)
    }

    /// Loads a silent video that plays over and over, paused. It fills
    /// `size`. `set_playing` plays it.
    pub fn looping(file: &Path, size: (u32, u32)) -> Result<Self, libmpv2::Error> {
        let options = [("loop-file", "inf"), ("keepaspect", "no")];
        Self::open(&file.to_string_lossy(), size, &options)
    }

    fn open(
        address: &str,
        (width, height): (u32, u32),
        options: &[(&str, &str)],
    ) -> Result<Self, libmpv2::Error> {
        let mpv = Arc::new(Mpv::with_initializer(|init| {
            for (name, value) in [
                ("vo", "libmpv"),
                // Fast scaling. The app scales the picture itself.
                ("profile", "sw-fast"),
                ("aid", "no"),
                ("sid", "no"),
                ("osd-level", "0"),
                ("msg-level", "all=error"),
                ("pause", "yes"),
                // Little is wasted when the video is hidden again.
                ("cache-secs", "20"),
                ("user-agent", PlayerController::USER_AGENT),
            ] {
                init.set_option(name, value)?;
            }
            for (name, value) in options {
                init.set_option(name, *value)?;
            }
            Ok(())
        })?);
        let frames = Arc::new(Frames {
            latest: Mutex::new(Frame::new(width, height)),
            signal: Mutex::default(),
            changed: Condvar::new(),
            shown: Mutex::default(),
        });
        // mpv needs it before the file, or it opens without a picture.
        let renderer = Renderer::new(mpv.clone(), frames.clone())?;
        let back = Frame::new(width, height);
        std::thread::Builder::new()
            .name("MusicVideoPicture".into())
            .spawn(move || renderer.run(back))
            .map_err(|_| libmpv2::Error::Raw(sys::mpv_error_MPV_ERROR_NOMEM))?;
        let picture = Self {
            mpv,
            _end: End(frames.clone()),
            frames,
            has_failed: false,
            is_paused: true,
            speed: 1.0,
            is_seeking: false,
            lead: 0.0,
        };
        picture.mpv.command("loadfile", &[address])?;
        Ok(picture)
    }

    pub fn is_ready(&self) -> bool {
        self.frames.latest(|frame| frame.number > 0)
    }

    pub fn has_failed(&self) -> bool {
        self.has_failed
    }

    /// The time of the frame on screen.
    pub fn position(&self) -> Option<f64> {
        self.mpv.get_property("time-pos").ok()
    }

    /// Keeps the picture at the sound's `time` and `speed`.
    pub fn follow(&mut self, time: f64, is_playing: bool, speed: f64) {
        let has_jumped = self.read_events();
        if self.has_failed || !self.is_ready() {
            return;
        }
        let Some(position) = self.position() else {
            return;
        };
        // After a shorter video's end, its last frame stays.
        let length = self.mpv.get_property("duration").unwrap_or(f64::INFINITY);
        let time = time.min(length);
        let drift = time - position;
        if has_jumped && is_playing {
            self.learn_lead(drift);
        }
        if !self.is_seeking && must_jump(drift, is_playing) {
            self.jump(time, length, is_playing);
        }
        if is_playing {
            self.set_speed(speed * (1.0 + correction(drift)));
        }
        self.set_paused(!is_playing);
    }

    /// A jump made while playing landed `drift` behind: jump further ahead next time.
    fn learn_lead(&mut self, drift: f64) {
        if !self.is_paused {
            self.lead = (self.lead + drift).clamp(0.0, MAX_LEAD);
        }
    }

    fn set_paused(&mut self, is_paused: bool) {
        if self.is_paused != is_paused && self.mpv.set_property("pause", is_paused).is_ok() {
            self.is_paused = is_paused;
        }
    }

    /// Reads mpv's waiting events. Returns whether a jump just finished.
    fn read_events(&mut self) -> bool {
        let mut has_jumped = false;
        while let Some(event) = self.mpv.wait_event(0.0) {
            match event {
                Ok(Event::PlaybackRestart) => {
                    has_jumped = std::mem::take(&mut self.is_seeking);
                }
                Ok(Event::EndFile(reason)) if reason == mpv_end_file_reason::Error => {
                    self.has_failed = true;
                }
                Err(error) => {
                    log::warn!("The video's picture failed: {error}");
                    self.has_failed = true;
                }
                _ => {}
            }
        }
        has_jumped
    }

    /// Jumps to `time`, ahead by the learned lead while playing.
    fn jump(&mut self, time: f64, length: f64, is_playing: bool) {
        let lead = if is_playing { self.lead } else { 0.0 };
        let target = (time + lead).min(length).max(0.0).to_string();
        self.is_seeking = self
            .mpv
            .command("seek", &[&target, "absolute+exact"])
            .is_ok();
    }

    /// Plays at `speed`, unless it is already close.
    fn set_speed(&mut self, speed: f64) {
        if (self.speed - speed).abs() > 0.005 && self.mpv.set_property("speed", speed).is_ok() {
            self.speed = speed;
        }
    }

    /// Plays or pauses a `looping` picture, and notices when it can't.
    pub fn set_playing(&mut self, is_playing: bool) {
        self.read_events();
        self.set_paused(!is_playing);
    }

    /// Stops the picture where it is.
    pub fn pause(&mut self) {
        self.set_paused(true);
    }
}

fn must_jump(drift: f64, is_playing: bool) -> bool {
    drift.abs()
        > if is_playing {
            MAX_DRIFT
        } else {
            MAX_PAUSED_DRIFT
        }
}

/// How much faster (or slower, below 0) the picture plays to catch up.
fn correction(drift: f64) -> f64 {
    if drift.abs() < IN_TIME {
        0.0
    } else {
        (drift / 2.0).clamp(-MAX_CORRECTION, MAX_CORRECTION)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_largest_allowed_picture_is_picked_and_h264_wins_a_tie() {
        let base = Url::parse("https://manifest.example/api/master.m3u8").unwrap();
        let playlist = "#EXTM3U\n\
            #EXT-X-STREAM-INF:BANDWIDTH=1,CODECS=\"vp09.00.40.08\",RESOLUTION=1280x720,FRAME-RATE=24\n\
            https://video.example/vp9-720\n\
            #EXT-X-STREAM-INF:BANDWIDTH=1,CODECS=\"avc1.4D401F,mp4a.40.2\",RESOLUTION=1280x720\n\
            avc-720\n\
            #EXT-X-STREAM-INF:BANDWIDTH=9,RESOLUTION=1920x1080,CODECS=\"vp09\"\n\
            https://video.example/vp9-1080\n\
            #EXT-X-STREAM-INF:BANDWIDTH=9,RESOLUTION=640x360\n\
            file:///etc/passwd\n\
            #EXT-X-STREAM-INF:BANDWIDTH=9,RESOLUTION=99999x1\n\
            https://video.example/wide\n\
            #EXT-X-STREAM-INF:BANDWIDTH=9\n\
            https://video.example/sound\n";
        let best = |height| VideoStream::best(playlist, &base, height).map(|stream| stream.url);
        assert_eq!(
            best(HD).as_deref(),
            Some("https://manifest.example/api/avc-720")
        );
        assert_eq!(
            best(FULL_HD).as_deref(),
            Some("https://video.example/vp9-1080")
        );
        assert_eq!(best(480), None);
    }

    #[test]
    fn small_drifts_change_the_speed_and_large_ones_jump() {
        assert_eq!(correction(0.03), 0.0);
        assert_eq!(correction(-0.1), -0.05);
        assert_eq!(correction(0.6), MAX_CORRECTION);
        assert!(!must_jump(-0.6, true) && must_jump(-0.8, true));
        assert!(!must_jump(0.05, false) && must_jump(0.2, false));
    }

    #[test]
    fn rows_are_aligned_and_fit() {
        let frame = Frame::new(854, 480);
        assert_eq!(frame.stride % ALIGNMENT, 0);
        assert_eq!(frame.pixels().as_ptr().align_offset(ALIGNMENT), 0);
        assert_eq!(frame.pixels().len(), frame.stride * 480);
    }
}
