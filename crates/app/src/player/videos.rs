//! Music videos in the player, its panel too (Swift `MusicVideos` and
//! `MusicVideoView`): finds the song's other version, loads the video's
//! picture and keeps it at the sound's time.

use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::widget::{container, text};
use iced::{Background, Border, Color, Element, Length, Padding, Task};
use trop::network::connectivity::Connectivity;
use trop::network::models::yt_item::SongItem;
use trop::player::music_video_picture::{MusicVideoPicture, VideoStream};
use trop::player::music_videos::{Found, MusicVideos};
use trop::player::player_controller::State as PlayState;
use trop::settings::settings_store::PlayerStyle;

use crate::services::Services;
use crate::{App, Message, bleed, theme};

const FOLLOW_EVERY: Duration = Duration::from_millis(500);
/// How long a failed search waits before the next one.
const RETRY_AFTER: Duration = Duration::from_secs(20);

#[derive(Default)]
pub struct Videos {
    songs: MusicVideos,
    /// The last song looked up and when, so a failed search isn't repeated at once.
    looked_up: Option<(String, Instant)>,
    shown: Option<Shown>,
    /// A video playing in its song's place, and how many seconds into it
    /// the song starts: its lyrics are shifted by that much.
    lag: Option<(String, f64)>,
    /// When a song was swapped for its video, to move the sound to the same
    /// part of the song once the lag is known.
    swapped: Option<(String, Instant)>,
    /// A video playing in its song's place, and that song: lyrics are
    /// looked up as the song, whose length the word-timed ones must match.
    stands_in: Option<(String, SongItem)>,
}

/// The lag only moves the sound this soon after the swap; later it would
/// jump under the listener.
const MOVE_WITHIN: Duration = Duration::from_secs(20);

/// The video on screen, or on its way there.
struct Shown {
    video_id: String,
    is_cropped: bool,
    /// `None` while it loads, and when it can't.
    picture: Option<MusicVideoPicture>,
    has_failed: bool,
    /// When the picture appeared.
    since: Option<Instant>,
    /// When it last followed the sound, and whether that played.
    followed: Option<(Instant, bool)>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// `Err` when the search failed.
    Found(Result<Box<Found>, String>),
    /// The stream of a video, or `None` when it has none. Asked for with these.
    Stream(String, bool, Option<VideoStream>),
    /// Show Video or Hide Video.
    Toggle,
    /// How many seconds into this video its song starts. `Some(None)` when
    /// the two don't line up: another recording. `None` when unmeasured.
    Lag(String, Option<Option<f64>>),
}

impl Videos {
    /// The search for the song's other version, unless it was looked up
    /// moments ago or there is nothing to find.
    fn look_up(&mut self, song: &SongItem, services: &Arc<Services>) -> Option<Task<Message>> {
        let last = self.looked_up.as_ref();
        if last.is_some_and(|(id, at)| *id == song.video_id && at.elapsed() < RETRY_AFTER) {
            return None;
        }
        let wanted = self.songs.to_find(song)?;
        self.looked_up = Some((song.video_id.clone(), Instant::now()));
        let find = services.clone().find_video(wanted);
        Some(Task::perform(find, |found| {
            Message::Video(Msg::Found(found.map(Box::new)))
        }))
    }

    /// Puts the wanted video on screen and loads its stream, or drops the
    /// shown one when none is wanted. A video already shown stays as is.
    fn show(
        &mut self,
        wanted: Option<&SongItem>,
        is_cropped: bool,
        services: &Arc<Services>,
    ) -> Option<Task<Message>> {
        let Some(song) = wanted else {
            self.shown = None;
            return None;
        };
        if let Some(shown) = &self.shown
            && shown.video_id == song.video_id
            && shown.is_cropped == is_cropped
        {
            return None;
        }
        let id = song.video_id.clone();
        self.shown = Some(Shown {
            video_id: id.clone(),
            is_cropped,
            picture: None,
            has_failed: false,
            since: None,
            followed: None,
        });
        let load = services.clone().video_stream(id.clone(), is_cropped);
        Some(Task::perform(load, move |stream| {
            Message::Video(Msg::Stream(id.clone(), is_cropped, stream))
        }))
    }
}

/// Dev aid: WOOF_VIDEO=1 shows the video once it's found, and
/// WOOF_VIDEO=error one that doesn't load.
fn dev_video() -> Option<String> {
    std::env::var("WOOF_VIDEO").ok()
}

impl App {
    fn videos_allowed(&self) -> bool {
        !self.settings.prefs.hide_videos && !Connectivity::is_offline()
    }

    /// Whether the playing song's menu offers its video (`None`: it has
    /// none), and whether the video is on screen.
    pub(crate) fn video_choice(&self) -> Option<bool> {
        let song = self.player.song().filter(|_| self.videos_allowed())?;
        let songs = &self.videos.songs;
        songs
            .has_video(song)
            .then(|| self.player_seen() && songs.shows_video(song))
    }

    /// Whether the player shows this song as a video.
    pub(crate) fn plays_video(&self) -> bool {
        self.videos_allowed()
            && self
                .player
                .song()
                .is_some_and(|song| self.videos.songs.shows_video(song))
    }

    pub(crate) fn update_videos(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            Msg::Found(found) => self.video_found(found),
            Msg::Stream(video_id, is_cropped, stream) => {
                self.video_stream_loaded(&video_id, is_cropped, stream);
                Task::none()
            }
            Msg::Lag(video_id, Some(Some(lag))) => self.video_lag(video_id, lag),
            Msg::Lag(video_id, Some(None)) => self.other_recording(&video_id),
            Msg::Lag(_, None) => Task::none(),
            Msg::Toggle => self.toggle_video(),
        }
    }

    /// Keeps what the search found; the dev aid then shows the video.
    fn video_found(&mut self, found: Result<Box<Found>, String>) -> Task<Message> {
        match found {
            Ok(found) => self.videos.songs.add(*found),
            Err(error) => log::warn!("The search for a song's video failed: {error}"),
        }
        if dev_video().is_some() && self.video_choice().is_some() && !self.plays_video() {
            return self.update_videos(Msg::Toggle);
        }
        Task::none()
    }

    /// Starts the picture of the video still wanted, from the sound's time.
    fn video_stream_loaded(
        &mut self,
        video_id: &str,
        is_cropped: bool,
        stream: Option<VideoStream>,
    ) {
        let stream = stream.filter(|_| dev_video().as_deref() != Some("error"));
        let time = self.player.position;
        if let Some(shown) = &mut self.videos.shown
            && shown.video_id == video_id
            && shown.is_cropped == is_cropped
        {
            shown.picture = stream.and_then(|stream| {
                MusicVideoPicture::new(&stream, time)
                    .inspect_err(|error| log::warn!("The video didn't start: {error}"))
                    .ok()
            });
            shown.has_failed = shown.picture.is_none();
        }
    }

    /// Keeps the video's lag, and right after a swap moves the sound to the
    /// same part of the song.
    fn video_lag(&mut self, video_id: String, lag: f64) -> Task<Message> {
        log::info!("The video {video_id} starts its song {lag:.2} s in");
        self.videos.lag = Some((video_id.clone(), lag));
        let recent = self
            .videos
            .swapped
            .take()
            .filter(|(id, at)| *id == video_id && at.elapsed() < MOVE_WITHIN);
        let current = self
            .player
            .song()
            .is_some_and(|song| song.video_id == video_id);
        if recent.is_some() && current && lag.abs() >= 0.5 {
            // The swap kept the clock, not the place in the song.
            let to = (self.player.position + lag).clamp(0.0, self.player.duration.max(0.0));
            self.player.seeking = Some(to);
            return self.update(Message::Seek);
        }
        Task::none()
    }

    /// Show Video or Hide Video for the playing song.
    fn toggle_video(&mut self) -> Task<Message> {
        let Some(song) = self.player.song().cloned() else {
            return Task::none();
        };
        // Out of sight, it only needs the whole window.
        let is_seen = self.player_seen();
        if !is_seen && self.videos.songs.shows_video(&song) {
            return self.open_now_playing();
        }
        // A song that is still loading has no time to go on from.
        if self.player.starting && !self.videos.songs.shows_video(&song) {
            return Task::none();
        }
        let replaced = match self.videos.songs.toggle(&song) {
            // The same sound goes on under another cover.
            Some(same) if same.video_id == song.video_id => {
                let cover = same.thumbnail_url.clone();
                self.player.queue.replace_current(same);
                self.artwork = None;
                Task::batch([self.fetch_covers(cover.clone()), self.fetch_artwork(cover)])
            }
            Some(video) => self.swap_in_video(song, video),
            None => Task::none(),
        };
        if is_seen {
            return replaced;
        }
        Task::batch([replaced, self.open_now_playing()])
    }

    /// Plays `video` in place of `song` and measures how far into it the
    /// song starts.
    fn swap_in_video(&mut self, song: SongItem, video: SongItem) -> Task<Message> {
        let id = video.video_id.clone();
        self.videos.swapped = Some((id.clone(), Instant::now()));
        self.videos.stands_in = Some((id.clone(), song.clone()));
        let lag = self
            .services
            .clone()
            .version_lag(song.video_id.clone(), id.clone());
        let measured = Task::perform(lag, move |lag| Message::Video(Msg::Lag(id.clone(), lag)));
        Task::batch([self.replace_current(video), measured])
    }

    /// The video's sound doesn't line up with its song's: same names, another
    /// recording, such as a different mix. The pair is forgotten and, if the
    /// video still plays in the song's place, the song comes back.
    fn other_recording(&mut self, video_id: &str) -> Task<Message> {
        log::info!("The video {video_id} is another recording of its song");
        self.videos.songs.forget(video_id);
        let current = self
            .player
            .song()
            .is_some_and(|song| song.video_id == video_id);
        match self.videos.stands_in.take() {
            Some((id, song)) if current && id == video_id => self.replace_current(song),
            _ => Task::none(),
        }
    }

    /// Puts the current song's video in its place. The song plays until the
    /// video is loaded, and the video goes on from there. A paused song stays
    /// paused. (Swift starts over unless both are as long.)
    fn replace_current(&mut self, video: SongItem) -> Task<Message> {
        let finished = self.finish_transition();
        let time = self.player.position;
        let is_playing = self.player.state == PlayState::Playing;
        self.player.queue.replace_current(video);
        let start = self.start();
        self.player.resume_at = Some(time);
        self.player.keeps_time = true;
        self.player.starts_paused = !is_playing;
        Task::batch([finished, start])
    }

    /// Runs after every change: looks for the song's other version once it
    /// has loaded, and loads, follows or drops its picture.
    pub(crate) fn follow_video(&mut self) -> Task<Message> {
        let is_allowed = self.videos_allowed();
        let is_seen = self.player_seen();
        if !is_allowed {
            self.videos.looked_up = None;
        }
        let song = self.player.song().filter(|_| is_allowed);
        let mut tasks = Vec::new();

        let is_loaded = !self.player.starting && self.player.state != PlayState::Stopped;
        if let Some(song) = song.filter(|_| is_loaded || is_seen) {
            tasks.extend(self.videos.look_up(song, &self.services));
        }

        let is_cropped = self.settings.prefs.player_style == PlayerStyle::Immersive;
        let wanted = song.filter(|song| is_seen && self.videos.songs.shows_video(song));
        tasks.extend(self.videos.show(wanted, is_cropped, &self.services));
        self.follow_picture();
        self.view.widen(!is_cropped && self.plays_video());
        Task::batch(tasks)
    }

    /// How far the lyrics' clock is behind the sound: the playing video's
    /// intro, when its song was swapped for it.
    pub(crate) fn lyrics_lag(&self) -> f64 {
        let song = self.player.song();
        match &self.videos.lag {
            Some((id, lag)) if song.is_some_and(|song| song.video_id == *id) => *lag,
            _ => 0.0,
        }
    }

    /// What to look `current`'s lyrics up as: the song a video stands in
    /// for, under the video's id.
    pub(crate) fn lyrics_song(&self, current: SongItem) -> SongItem {
        match &self.videos.stands_in {
            Some((id, song)) if *id == current.video_id => SongItem {
                video_id: current.video_id,
                ..song.clone()
            },
            _ => current,
        }
    }

    /// Keeps the picture at the sound's time.
    fn follow_picture(&mut self) {
        let Some(shown) = &mut self.videos.shown else {
            return;
        };
        let (Some(picture), Some(player)) = (&mut shown.picture, &self.services.player) else {
            return;
        };
        // The video's own sound, not the one still playing before it.
        let is_current =
            !self.player.starting && player.current_video_id().as_ref() == Some(&shown.video_id);
        let is_playing = is_current && self.player.state == PlayState::Playing;
        let now = Instant::now();
        let is_due = shown.followed.is_none_or(|(at, was_playing)| {
            was_playing != is_playing || now.duration_since(at) >= FOLLOW_EVERY
        });
        if !is_due {
            return;
        }
        shown.followed = Some((now, is_playing));
        if !is_current {
            picture.pause();
            return;
        }
        let Some(time) = player.active_deck().position() else {
            return;
        };
        picture.follow(time, is_playing, self.speed.rate);
        if shown.since.is_none() && picture.is_ready() {
            shown.since = Some(now);
        }
        shown.has_failed |= picture.has_failed();
    }

    /// The video over the cover once it's ready, `opacity` there.
    pub(crate) fn video(&self, opacity: f32) -> Option<bleed::Video> {
        let shown = self.videos.shown.as_ref()?;
        Some(bleed::Video {
            frames: shown.picture.as_ref()?.frames.clone(),
            since: shown.since?,
            is_playing: self.player.state == PlayState::Playing,
            is_whole: !shown.is_cropped,
            is_calm: false,
            opacity,
        })
    }

    /// Says that the video couldn't load. It sits in the middle of a picture
    /// that fills its frame, because the Immersive one fades at the bottom.
    pub(crate) fn video_problem(&self) -> Option<Element<'_, Message>> {
        let shown = self.videos.shown.as_ref().filter(|v| v.has_failed)?;
        let pill = container(
            text("The video couldn't load")
                .size(13)
                .font(theme::weight(iced::font::Weight::Semibold))
                .color(Color::WHITE),
        )
        .padding([6, 12])
        .style(|_| container::Style {
            background: Some(Background::Color(Color::BLACK.scale_alpha(0.7))),
            border: Border::default().rounded(theme::PILL),
            ..container::Style::default()
        });
        let place = container(pill).center_x(Length::Fill);
        Some(if shown.is_cropped {
            place.center_y(Length::Fill).into()
        } else {
            place
                .align_bottom(Length::Fill)
                .padding(Padding::ZERO.bottom(12.0))
                .into()
        })
    }
}

impl Services {
    async fn find_video(self: Arc<Self>, song: SongItem) -> Result<Found, String> {
        let found = MusicVideos::find(&self.client, song).await;
        found.map_err(|error| error.to_string())
    }

    /// How many seconds into the video `video_id` the song `song_id` starts:
    /// the start of each is decoded and their loudness lined up.
    async fn version_lag(
        self: Arc<Self>,
        song_id: String,
        video_id: String,
    ) -> Option<Option<f64>> {
        use trop::player::track_analyzer::{SAMPLE_RATE, version_offset};
        let (song, video) = iced::futures::join!(
            self.clone().resolve(song_id),
            self.clone().resolve(video_id)
        );
        let (song, video) = iced::futures::join!(
            crate::transitions::decode(song.ok()?.0, 60.0, false),
            crate::transitions::decode(video.ok()?.0, 140.0, false)
        );
        let (song, video) = (song?, video?);
        tokio::task::spawn_blocking(move || version_offset(&song, &video, SAMPLE_RATE))
            .await
            .ok()
    }

    async fn video_stream(self: Arc<Self>, id: String, is_cropped: bool) -> Option<VideoStream> {
        VideoStream::load(&self.client, &id, is_cropped).await
    }
}
