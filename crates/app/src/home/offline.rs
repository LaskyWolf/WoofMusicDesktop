//! Home while offline (Swift `OfflineHome.swift`): the Crate Dig game and the
//! Library shortcuts, then everything that's saved on this computer. A
//! sleeping pup takes its title.

use std::sync::LazyLock;
use std::time::{Duration, Instant};

use iced::alignment::Vertical;
use iced::font::Weight;
use iced::mouse;
use iced::widget::canvas::{self, Action, Canvas, Frame, Geometry, Path};
use iced::widget::image::Handle;
use iced::widget::{Row, Space, column, container, row, stack, text};
use iced::{Alignment, Element, Event, Font, Length, Point, Rectangle, Size, Vector, window};
use trop::network::models::yt_item::SongItem;

use crate::glide::Glide;
use crate::playlist_edit::pill;
use crate::{
    App, Load, Message, crate_dig, downloads, frame, pup, stickers, theme, title_bar, ui, woof_look,
};

pub fn view(app: &App) -> Element<'_, Message> {
    let shortcuts = match &app.library {
        Some(Load::Loaded(library)) => Some(app.side_shortcuts(library)),
        _ => None,
    };
    let width = match shortcuts {
        Some(_) => app.width_beside_shortcuts(),
        None => app.page_width(),
    };
    let mut page = vec![crate_dig::card(app, width)];
    page.extend(downloads::downloads::failed_files());
    page.extend(saved_playlists(app));
    page.extend(saved_songs(app));
    Row::new()
        .push(shortcuts)
        .push(ui::scroll_page(page))
        .into()
}

/// The saved playlists' tiles in a row, when there are some.
fn saved_playlists(app: &App) -> Option<Element<'_, Message>> {
    let saved = &app.downloads.listed;
    if saved.playlists.is_empty() {
        return None;
    }
    let no_songs = std::sync::Arc::new(Vec::new());
    let tiles = saved.playlists.iter().map(|(playlist, count)| {
        ui::tile(
            &app.covers,
            playlist,
            count.clone(),
            &no_songs,
            false,
            true,
            ui::TILE,
        )
    });
    let tiles = Row::with_children(tiles).spacing(4);
    Some(
        column![ui::section_title("Saved Playlists"), ui::sideways(tiles)]
            .spacing(14)
            .into(),
    )
}

/// The saved songs with Shuffle and Play, or what to do while there are none.
fn saved_songs(app: &App) -> Option<Element<'_, Message>> {
    let songs = &app.downloads.listed.songs;
    if songs.is_empty() {
        return app.downloads.is_loaded.then(|| {
            container(woof_look::empty(
                woof_look::Page::Downloads,
                "Nothing Saved Yet",
                "Songs you download play here without a connection. You can also add songs \
                 from your files now.",
                Some(downloads::downloads::add_files_button()),
            ))
            .center_x(Length::Fill)
            .into()
        });
    }
    let playing = app.player.song().map(|song| song.video_id.as_str());
    let is_playing = |song: &SongItem| playing == Some(song.video_id.as_str());
    let rows = songs
        .iter()
        .enumerate()
        .map(|(index, song)| ui::saved_row(&app.covers, songs, index, is_playing(song)));
    let shuffle = Message::Download(downloads::downloads::Msg::Shuffle);
    let play = Message::PlayQueue(songs.clone(), 0);
    let header = row![
        ui::section_title("Saved Songs"),
        Space::new().width(Length::Fill),
        pill(
            "Shuffle",
            Some(crate::song_menu::icons::SHUFFLE),
            Some(shuffle),
            false
        ),
        pill("Play", Some(crate::icons::PLAY), Some(play), false),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let rows = column(rows).spacing(2);
    Some(column![header, rows].spacing(14).into())
}

// MARK: - Title

pub const TITLE_TIME: Duration = Duration::from_millis(350);
const WORD: &str = "Offline";
const FONT: Font = theme::weight(Weight::ExtraBold);

/// The part of the drawing the pup fills, in its own units.
const PUP_BOX: [f32; 4] = [10.0, 22.0, 106.0, 54.0];
const PUP_SCALE: f32 = 0.68;
const PUP: Size = Size::new(PUP_BOX[2] * PUP_SCALE, PUP_BOX[3] * PUP_SCALE);
/// The badge's padding.
const LEFT: f32 = 10.0;
const RIGHT: f32 = 16.0;
const UP: f32 = 5.0;
/// Between the pup and the word.
const GAP: f32 = 10.0;
/// Room at each side for the badge to grow with its breath.
const ROOM: f32 = 6.0;

/// Home's title at `size`, which is `title` online. `offline` is how much of
/// the badge shows; with `is_live` the pup breathes.
pub fn home_title<'a, M: 'a>(
    title: &'a str,
    size: f32,
    offline: Glide,
    is_live: bool,
) -> Element<'a, M> {
    let shown = offline.value();
    let word: Element<'a, M> = container(
        text(title)
            .size(size)
            .font(theme::weight(Weight::Bold))
            .color(theme::text().scale_alpha(1.0 - shown))
            .wrapping(text::Wrapping::None),
    )
    .center_y(title_bar::HEIGHT)
    .into();
    if shown <= 0.0 {
        return word;
    }
    let badge = Badge {
        size,
        shown,
        is_live,
    };
    let full = Size::new(badge.bounds().width + ROOM * 2.0, title_bar::HEIGHT);
    let place = Rectangle::new(Point::new(-ROOM, 0.0), full);
    let width = full.width - ROOM * 2.0;
    let badge = Canvas::new(badge).width(full.width).height(full.height);
    if offline.target() > 0.0 {
        let room = Space::new().width(width).height(full.height);
        let mut layers = stack![room, frame::at(place, badge)];
        if shown < 1.0 {
            let here = Rectangle::new(Point::ORIGIN, full);
            layers = layers.push(frame::at(here, word));
        }
        layers.into()
    } else {
        stack![word, frame::at(place, badge)].into()
    }
}

/// A pup asleep next to the word Offline, on a grey badge that grows and
/// shrinks with its breath. It draws itself again without the rest of the app.
struct Badge {
    size: f32,
    shown: f32,
    is_live: bool,
}

/// Squashed on every frame, so it's a picture, sharp on dense screens too.
static SLEEPING_PUP: LazyLock<Option<Handle>> = LazyLock::new(|| {
    const DETAIL: f32 = 2.0;
    let mut content = String::new();
    let mut brush = stickers::Brush {
        out: &mut content,
        edge: None,
    };
    pup::asleep(&mut brush, true);
    let picture = stickers::pixels(PUP_BOX, &content, (PUP.width * DETAIL) as u32)?;
    let (width, height) = picture.dimensions();
    Some(Handle::from_rgba(width, height, picture.into_raw()))
});

impl Badge {
    const RADIUS: f32 = 16.0;
    const BREATH: f32 = 0.035;
    const PUP_BREATH: f32 = 0.06;
    /// Seconds between frames: smooth enough for a slow breath.
    const FRAME: Duration = Duration::from_millis(50);
    /// How many seconds a z takes to rise. A breath takes as long.
    const CYCLE: f32 = 3.2;
    const Z_COUNT: u8 = 3;

    fn bounds(&self) -> Rectangle {
        let word = woof_look::width_of(WORD, self.size, FONT);
        let height = PUP.height + UP * 2.0;
        Rectangle {
            x: ROOM,
            y: (title_bar::HEIGHT - height) / 2.0,
            width: LEFT + PUP.width + GAP + word + RIGHT,
            height,
        }
    }

    fn paint(&self, frame: &mut Frame, time: f32) {
        let badge = self.bounds();
        let cycles = time / Self::CYCLE;
        // From 0, breathed out, to 1.
        let breath = (1.0 - (cycles * std::f32::consts::TAU).cos()) / 2.0;
        let grow = |frame: &mut Frame, around: Point, scale: f32| {
            let middle = around - Point::ORIGIN;
            frame.translate(middle);
            frame.scale(scale);
            frame.translate(middle * -1.0);
        };
        // It comes in from its left edge.
        let left = Point::new(badge.x, badge.center_y());
        grow(frame, left, 0.7 + 0.3 * self.shown);
        grow(frame, badge.center(), 1.0 + Self::BREATH * breath);

        let back = Path::rounded_rectangle(badge.position(), badge.size(), Self::RADIUS.into());
        frame.fill(&back, theme::badge().scale_alpha(self.shown));
        let pup = Rectangle::new(badge.position() + Vector::new(LEFT, UP), PUP);
        if let Some(picture) = &*SLEEPING_PUP {
            let height = PUP.height * (1.0 + Self::PUP_BREATH * breath);
            let place = Rectangle {
                y: pup.y + PUP.height - height,
                height,
                ..pup
            };
            let picture = canvas::Image::new(picture).opacity(self.shown).snap(false);
            frame.draw_image(place, picture);
        }
        let word = |content: &str, position, size: f32, color| canvas::Text {
            content: content.to_owned(),
            position,
            color,
            size: size.into(),
            font: FONT,
            align_y: Vertical::Center,
            ..canvas::Text::default()
        };
        let start = Point::new(pup.x + PUP.width + GAP, badge.center_y());
        let ink = theme::text().scale_alpha(self.shown);
        frame.fill_text(word(WORD, start, self.size, ink));
        for index in 0..Self::Z_COUNT {
            let progress = (cycles + f32::from(index) / f32::from(Self::Z_COUNT)).fract();
            self.paint_z(frame, pup.position(), progress, &word);
        }
    }

    /// It grows, drifts right and fades as it rises. `pup` is the top left of
    /// the pup.
    fn paint_z(
        &self,
        frame: &mut Frame,
        pup: Point,
        progress: f32,
        word: &impl Fn(&str, Point, f32, iced::Color) -> canvas::Text,
    ) {
        const SIZE: f32 = 15.0;
        /// From the middle of its first place to the top left of its line.
        const MIDDLE: Vector = Vector::new(4.0, 9.0);
        let opacity = (progress / 0.2).min(1.0) * (1.0 - progress);
        let moved = Vector::new(64.0 + 14.0 * progress, -8.0 - 22.0 * progress);
        let color = theme::accent().scale_alpha(opacity * self.shown);
        let size = SIZE * (0.6 + 0.55 * progress);
        frame.fill_text(canvas::Text {
            align_x: text::Alignment::Center,
            ..word("z", pup + MIDDLE + moved, size, color)
        });
    }
}

impl<M> canvas::Program<M> for Badge {
    /// When it first showed.
    type State = Option<Instant>;

    fn update(
        &self,
        start: &mut Self::State,
        event: &Event,
        _: Rectangle,
        _: mouse::Cursor,
    ) -> Option<Action<M>> {
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return None;
        };
        start.get_or_insert(*now);
        (self.is_live).then(|| Action::request_redraw_at(*now + Self::FRAME))
    }

    fn draw(
        &self,
        start: &Self::State,
        renderer: &iced::Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let time = start.map_or(0.0, |start| start.elapsed().as_secs_f32());
        self.paint(&mut frame, time);
        vec![frame.into_geometry()]
    }
}
