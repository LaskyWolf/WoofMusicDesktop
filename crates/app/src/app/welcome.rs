//! Swift `WelcomeView`: shown once. Hello, the sync code on the pup's name tag,
//! then signing in. Every step after hello can wait for later. A desktop
//! window is wide, so the pup is on the left and the text on the right.

use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use crate::design::focus::button;
use iced::font::Weight;
use iced::widget::{
    Space, canvas, column, container, image, responsive, row, stack, svg, text, text_input,
};
use iced::{
    Alignment, Background, Border, Color, Element, Length, Padding, Point, Radians, Rectangle,
    Rotation, Shadow, Size, Task, Vector,
};
use swiftytube::auth::profile_storage;
use trop::network::connectivity::Connectivity;
use trop::sync::woof_cloud::SyncError;

use crate::glide::{self, Glide};
use crate::pup::{self, Stance};
use crate::woof_look::{self, Look, hex};
use crate::{App, Message, Session, frame, share_card, stickers, sync, theme, title_bar, ui};

/// How long the scene takes to reach the next step, as in Swift.
const GLIDE: Duration = Duration::from_secs(1);
const POSE: Duration = Duration::from_millis(300);
const STAMP: Duration = Duration::from_millis(450);
/// New poses a second while the pup only wags: each one redraws the whole SVG.
const IDLE_RATE: f32 = 30.0;
/// How long the app takes to show once the welcome is over.
const LEAVE: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Hello,
    Code,
    Existing,
    SignIn,
}

#[derive(Clone, Debug)]
pub enum Msg {
    Go(Step),
    Back,
    /// Save It Later: asks first.
    AskLater(bool),
    /// The code can wait, or it's here.
    CodeDone,
    /// Continue with the typed code.
    UseCode,
    Done,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pose {
    Idle,
    Wag,
    Happy,
    Sad,
}

/// What the tag shows. The paw stays until the person asks for a code.
enum Tag {
    Paw,
    Making,
    Missing(SyncError),
    Code(String),
}

pub struct Welcome {
    /// The steps so far, so Back returns to the one before. The last one is on screen.
    steps: Vec<Step>,
    /// The step the scene comes from, and how far along it is.
    from: Step,
    along: Glide,
    asks_later: bool,
    /// When the scene first showed. The pup moves by it.
    start: Instant,
    /// When the tag last began to swing, and the pup last hopped.
    swung: Instant,
    hopped: Option<Instant>,
    pose: Pose,
    /// Each from 0 to 1, so a new pose blends in.
    tilts: Glide,
    sadness: Glide,
    mouth: Glide,
    stamp: Glide,
    /// When it ended. The app shows through until it's gone.
    left: Option<Instant>,
}

/// It's the computer's, not an account's, so a new account doesn't bring it back.
fn marker() -> Option<PathBuf> {
    profile_storage::base_dir().map(|dir| dir.join("welcome_done"))
}

impl Welcome {
    /// `None` once it was shown. Dev aid: WOOF_WELCOME=hello|code|existing|signin
    /// shows it at that step.
    pub fn first() -> Option<Self> {
        let step = match std::env::var("WOOF_WELCOME").as_deref() {
            Ok("code") => Step::Code,
            Ok("existing") => Step::Existing,
            Ok("signin") => Step::SignIn,
            Ok(_) => Step::Hello,
            // Without a folder it couldn't remember that it was shown.
            Err(_) if marker().is_none_or(|marker| marker.exists()) => return None,
            Err(_) => Step::Hello,
        };
        Some(Self::at(step))
    }

    fn at(step: Step) -> Self {
        let now = Instant::now();
        Self {
            steps: match step {
                Step::Hello => vec![step],
                step => vec![Step::Hello, step],
            },
            from: step,
            along: Glide::at(1.0),
            asks_later: false,
            start: now,
            swung: now,
            hopped: None,
            pose: Pose::Wag,
            tilts: Glide::at(1.0),
            sadness: Glide::at(0.0),
            mouth: Glide::at(0.0),
            stamp: Glide::at(0.0),
            left: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.left.is_none()
    }

    /// Its fade is over, so it can go.
    pub fn is_gone(&self) -> bool {
        self.left.is_some_and(|left| left.elapsed() >= LEAVE)
    }

    fn step(&self) -> Step {
        self.steps.last().copied().unwrap_or(Step::Hello)
    }

    /// A quick second click doesn't add the step twice.
    fn go(&mut self, next: Step) {
        if self.step() != next {
            let from = self.step();
            self.steps.push(next);
            self.turn(from);
        }
    }

    /// Back one step. While "save later?" is asked, Back only closes it.
    fn back(&mut self) {
        if std::mem::take(&mut self.asks_later) || self.steps.len() < 2 {
            return;
        }
        let from = self.step();
        self.steps.pop();
        self.turn(from);
    }

    fn turn(&mut self, from: Step) {
        self.from = from;
        self.asks_later = false;
        self.along = Glide::at(0.0);
        self.along.go(1.0, GLIDE);
        if matches!(self.step(), Step::Hello | Step::Code) {
            self.swung = Instant::now();
        }
    }

    /// Moves the pup to what the step needs.
    fn follow(&mut self, pose: Pose, is_kept: bool) {
        let on = |yes: bool| f32::from(u8::from(yes));
        if pose != self.pose {
            self.pose = pose;
            self.tilts.go(on(pose == Pose::Wag), POSE);
            self.sadness.go(on(pose == Pose::Sad), POSE);
            self.mouth.go(on(pose == Pose::Happy), POSE);
            if pose == Pose::Happy {
                self.hopped = Some(Instant::now());
            }
        }
        self.stamp
            .go(on(is_kept && self.step() == Step::Code), STAMP);
    }

    fn stance(&self) -> Stance {
        let time = (self.start.elapsed().as_secs_f32() * IDLE_RATE).floor() / IDLE_RATE;
        let is_fast = matches!(self.pose, Pose::Wag | Pose::Happy);
        let mut stance = Stance {
            tail: pup::wag(time, is_fast),
            head_turn: pup::tilt(time) * self.tilts.value(),
            mouth: self.mouth.value(),
            ..Stance::default()
        };
        stance.sadden(self.sadness.value());
        stance
    }
}

impl App {
    fn tag(&self, step: Step) -> Tag {
        match self.sync.shown_code() {
            _ if step != Step::Code => Tag::Paw,
            Some(code) => Tag::Code(code.on_two_lines()),
            None if self.sync.is_making() => Tag::Making,
            None => self.sync.making_problem().map_or(Tag::Paw, Tag::Missing),
        }
    }

    pub(crate) fn update_welcome(&mut self, msg: Msg) -> Task<Message> {
        let Some(welcome) = self.welcome.as_mut().filter(|welcome| welcome.is_open()) else {
            return Task::none();
        };
        match msg {
            Msg::Go(step) => {
                welcome.go(step);
                let closed = self.update_sync(sync::sync::Msg::Opened);
                if step == Step::Existing {
                    return Task::batch([
                        closed,
                        iced::widget::operation::focus(sync::sync::ENTRY),
                    ]);
                }
                closed
            }
            Msg::Back => {
                if self.sync.is_asking() {
                    return self.update_sync(sync::sync::Msg::Cancel);
                }
                welcome.back();
                Task::none()
            }
            Msg::AskLater(asks) => {
                welcome.asks_later = asks;
                Task::none()
            }
            Msg::CodeDone if matches!(self.session, Session::SignedIn(_)) => {
                self.update_welcome(Msg::Done)
            }
            Msg::CodeDone => {
                welcome.go(Step::SignIn);
                Task::none()
            }
            Msg::UseCode => {
                let is_same = self.sync.typed_is_saved();
                let asked = self.update_sync(sync::sync::Msg::Ask(sync::sync::Work::Use));
                // It's a new choice here, so nothing is left to ask.
                let used = self.update_sync(sync::sync::Msg::Confirm);
                let done = if is_same {
                    self.update_welcome(Msg::CodeDone)
                } else {
                    Task::none()
                };
                Task::batch([asked, used, done])
            }
            Msg::Done => {
                welcome.left = Some(Instant::now());
                remember_welcomed();
                Task::none()
            }
        }
    }

    /// A code was saved. The typed one is all its step was for, unless Back
    /// was pressed while it was checked.
    pub(crate) fn welcome_code(&mut self) -> Task<Message> {
        match &self.welcome {
            Some(welcome) if welcome.step() == Step::Existing => self.update_welcome(Msg::CodeDone),
            _ => Task::none(),
        }
    }

    /// Runs after every change: the pup's pose, and the end of the fade.
    pub(crate) fn follow_welcome(&mut self) {
        let Some(step) = self.welcome.as_ref().map(Welcome::step) else {
            return;
        };
        let is_kept = self.sync.shown_code().is_some() && self.sync.is_kept();
        let pose = match (step, self.tag(step)) {
            (Step::Hello, _) => Pose::Wag,
            (Step::Code, Tag::Missing(_)) => Pose::Sad,
            (Step::Code, _) if is_kept => Pose::Happy,
            (Step::SignIn, _) if matches!(self.session, Session::SignedIn(_)) => Pose::Happy,
            _ => Pose::Idle,
        };
        if let Some(welcome) = &mut self.welcome {
            welcome.follow(pose, is_kept);
            if welcome.is_gone() {
                self.welcome = None;
            }
        }
    }

    /// Over the whole app, under the window's buttons.
    pub(crate) fn welcome_layer(&self) -> Option<Element<'_, Message>> {
        let welcome = self.welcome.as_ref()?;
        let look = woof_look::look();
        let shown = match welcome.left {
            Some(left) => 1.0 - glide::since(left, LEAVE),
            None => 1.0,
        };
        let ground = container(Space::new())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(look.ground.scale_alpha(shown))),
                ..container::Style::default()
            });
        if !welcome.is_open() {
            return Some(ground.into());
        }
        let step = welcome.step();
        let scene = responsive(move |room| welcome.scene(self.tag(step), room));
        let panel = container(self.welcome_panel(step, look))
            .max_width(PANEL_WIDTH)
            .padding(Padding::new(PANEL_GAP).top(title_bar::HEIGHT));
        let page = row![
            container(scene).width(Length::FillPortion(1)),
            container(panel)
                .width(Length::FillPortion(1))
                .center_y(Length::Fill),
        ];
        let back = (welcome.steps.len() > 1).then(|| {
            let icon =
                ui::icon(crate::song_menu::icons::BACK, 18.0).style(move |_, _| svg::Style {
                    color: Some(look.ink),
                });
            let back = button(container(icon).center(44))
                .padding(0)
                .on_press(Message::Welcome(Msg::Back))
                .style(move |_, status| face(look.ink, 0.12, status, theme::PILL));
            container(back).padding([10, 14])
        });
        Some(iced::widget::opaque(stack![ground, page].push(back)))
    }

    fn welcome_panel(&self, step: Step, look: Look) -> Element<'_, Message> {
        const CODE: &str = "Its sync code brings your settings to your other devices. Keep it \
             private. If you lose it, nobody can get it back for you.";
        let asks_later = self.welcome.as_ref().is_some_and(|w| w.asks_later);
        let (title, lead) = match (step, self.tag(step)) {
            (Step::Hello, _) => (
                "Welcome to Woof Music",
                "Your YouTube Music library, native on your computer.".to_owned(),
            ),
            (Step::Code, _) if self.sync.is_asking() => (
                "Does another Woof app have a code?",
                sync::sync::OTHER_APP.to_owned(),
            ),
            (Step::Code, _) if asks_later => (
                "Save your code later?",
                "It stays in your profile. If you lose this computer before you save it, your \
                 synced settings can't be recovered."
                    .to_owned(),
            ),
            (Step::Code, Tag::Paw) => (
                "Sync your settings",
                "A sync code keeps your settings the same here and in Woof Music on your iPhone. \
                 The same code works in every Woof app, with no email or password."
                    .to_owned(),
            ),
            (Step::Code, Tag::Making | Tag::Code(_)) => ("This tag is yours", CODE.to_owned()),
            (Step::Code, Tag::Missing(SyncError::NoAnswer)) if Connectivity::is_offline() => (
                "You're offline",
                "We couldn't make your code. Check your internet connection, then try again."
                    .to_owned(),
            ),
            (Step::Code, Tag::Missing(error)) => ("No code yet", error.to_string()),
            (Step::Existing, _) => (
                "Welcome back",
                "Enter the sync code you saved. It's also in the settings of your other Woof apps."
                    .to_owned(),
            ),
            (Step::SignIn, _) => (
                "Now, sign in",
                "Your library and playlists come with you.".to_owned(),
            ),
        };
        let note = (step == Step::SignIn).then(|| {
            let line = "You sign in on Google's own page. Your sign-in stays on this computer and \
                        never syncs.";
            container(text(line).size(13).color(look.soft)).padding(Padding::ZERO.top(4))
        });
        column![
            text(title)
                .size(38)
                .line_height(1.1)
                .font(theme::BRICOLAGE)
                .color(look.ink),
            text(lead).size(17).color(look.soft),
            container(self.welcome_buttons(step, look, asks_later)).padding(Padding::ZERO.top(12)),
        ]
        .push(note)
        .spacing(10)
        .into()
    }

    fn welcome_buttons(&self, step: Step, look: Look, asks_later: bool) -> Element<'_, Message> {
        match step {
            Step::Hello => hello_buttons(look),
            Step::Code if self.sync.is_asking() => asking_buttons(look),
            Step::Code if asks_later => later_buttons(look),
            Step::Code => self.code_buttons(look),
            Step::Existing => self.existing_buttons(look),
            Step::SignIn => self.sign_in_buttons(look),
        }
        .into()
    }

    /// The code step's buttons for the tag on show: make the code, or save
    /// and copy it.
    fn code_buttons(&self, look: Look) -> iced::widget::Column<'_, Message> {
        let later = || {
            let done = Some(Message::Welcome(Msg::CodeDone));
            choice("Set Up Sync Later", Kind::Plain, look, done)
        };
        let make = || {
            self.sync
                .can_make()
                .then_some(Message::Sync(sync::sync::Msg::Ask(sync::sync::Work::Make)))
        };
        let buttons = column![].spacing(8);
        match self.tag(Step::Code) {
            Tag::Paw => buttons
                .push(choice("Make My Code", Kind::Main, look, make()))
                .push(later()),
            Tag::Making => buttons.push(choice("Making Your Code…", Kind::Main, look, None)),
            Tag::Missing(_) => buttons
                .push(choice("Try Again", Kind::Main, look, make()))
                .push(later()),
            Tag::Code(_) => self.keep_code_buttons(look),
        }
    }

    /// Save and Copy for the code on the tag, then Continue once it's kept.
    fn keep_code_buttons(&self, look: Look) -> iced::widget::Column<'_, Message> {
        let (saved, copied) = (self.sync.saved_file, self.sync.copied);
        let is_kept = saved || copied;
        let save = choice(
            match (saved, is_kept) {
                (true, _) => "Saved",
                (_, true) => "Save",
                _ => "Save Code",
            },
            if is_kept { Kind::Soft } else { Kind::Main },
            look,
            Some(Message::Sync(sync::sync::Msg::SaveFile)),
        );
        let copy = choice(
            if copied { "Copied" } else { "Copy" },
            Kind::Soft,
            look,
            Some(Message::Sync(sync::sync::Msg::Copy)),
        );
        let next = if is_kept {
            let done = Some(Message::Welcome(Msg::CodeDone));
            choice("Continue", Kind::Main, look, done)
        } else {
            let ask = Some(Message::Welcome(Msg::AskLater(true)));
            choice("Save It Later", Kind::Plain, look, ask)
        };
        column![]
            .spacing(8)
            .push(row![save, copy].spacing(8))
            .push(next)
    }

    /// The field for a saved code, what's wrong with it, and Continue.
    fn existing_buttons(&self, look: Look) -> iced::widget::Column<'_, Message> {
        let is_busy = self.sync.is_checking();
        let mut field = text_input("XXXX-XXXX-XXXX-XXXX", self.sync.typed())
            .id(sync::sync::ENTRY)
            .size(17)
            .font(theme::weight(Weight::Bold))
            .align_x(Alignment::Center)
            .padding([15, 16])
            .style(move |theme, status| text_input::Style {
                background: Background::Color(look.field),
                border: Border::default().rounded(15).color(look.ink).width(
                    if matches!(status, text_input::Status::Focused { .. }) {
                        2
                    } else {
                        0
                    },
                ),
                placeholder: look.soft,
                value: look.ink,
                ..ui::field_style(theme, status)
            });
        if !is_busy {
            field = field
                .on_input(|typed| Message::Sync(sync::sync::Msg::Input(typed)))
                .on_submit(Message::Welcome(Msg::UseCode));
        }
        let problem = self.sync.entry_problem().map(|problem| {
            text(problem.to_string())
                .size(15)
                .font(theme::weight(Weight::Semibold))
                .color(look.bad)
        });
        let (label, press) = if is_busy {
            ("Checking…", None)
        } else {
            ("Continue", Some(Message::Welcome(Msg::UseCode)))
        };
        column![]
            .spacing(8)
            .push(field)
            .push(problem)
            .push(choice(label, Kind::Main, look, press))
    }

    /// Sign in with Google, what went wrong, then Open Woof Music or later.
    fn sign_in_buttons(&self, look: Look) -> iced::widget::Column<'_, Message> {
        let done = Some(Message::Welcome(Msg::Done));
        let (label, press) = match self.session {
            Session::SignedIn(_) => ("Google Added", None),
            Session::SigningIn => ("Finish in the Google window", None),
            Session::Guest => ("Continue with Google", Some(Message::SignIn)),
        };
        let is_in = matches!(self.session, Session::SignedIn(_));
        let problem = (self.sign_in_error.as_deref().filter(|_| !is_in))
            .map(|problem| text(problem).size(15).color(look.bad));
        column![]
            .spacing(8)
            .push(choice(label, Kind::Sticker { is_in }, look, press))
            .push(problem)
            .push(if is_in {
                choice("Open Woof Music", Kind::Main, look, done)
            } else {
                choice("Sign In Later", Kind::Plain, look, done)
            })
    }
}

/// The first step's buttons: start, or bring a sync code.
fn hello_buttons<'a>(look: Look) -> iced::widget::Column<'a, Message> {
    let go = |step| Some(Message::Welcome(Msg::Go(step)));
    column![]
        .spacing(8)
        .push(choice("Get Started", Kind::Main, look, go(Step::Code)))
        .push(choice(
            "I Have a Sync Code",
            Kind::Plain,
            look,
            go(Step::Existing),
        ))
}

/// While asked whether another Woof app has a code: use it, make a new
/// one, or cancel.
fn asking_buttons<'a>(look: Look) -> iced::widget::Column<'a, Message> {
    column![]
        .spacing(8)
        .push(choice(
            "Use That Code",
            Kind::Main,
            look,
            Some(Message::Welcome(Msg::Go(Step::Existing))),
        ))
        .push(choice(
            "Make a New Code",
            Kind::Soft,
            look,
            Some(Message::Sync(sync::sync::Msg::Confirm)),
        ))
        .push(choice(
            "Cancel",
            Kind::Plain,
            look,
            Some(Message::Sync(sync::sync::Msg::Cancel)),
        ))
}

/// While asked whether to save the code later: go back, or save later.
fn later_buttons<'a>(look: Look) -> iced::widget::Column<'a, Message> {
    column![]
        .spacing(8)
        .push(choice(
            "Go Back",
            Kind::Main,
            look,
            Some(Message::Welcome(Msg::AskLater(false))),
        ))
        .push(choice(
            "Save Later",
            Kind::Plain,
            look,
            Some(Message::Welcome(Msg::CodeDone)),
        ))
}

/// Keeps the welcome from showing again. Asked for by a dev aid, it can
/// show again.
fn remember_welcomed() {
    if std::env::var("WOOF_WELCOME").is_err()
        && let Some(marker) = marker()
        && let Err(error) = marker
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&marker, b""))
    {
        log::warn!("The welcome will show again: {error}");
    }
}

const PANEL_WIDTH: f32 = 520.0;
const PANEL_GAP: f32 = 32.0;

/// A button's look in the sticker world (Swift `WelcomeButtonFace.Kind`).
#[derive(Clone, Copy)]
enum Kind {
    Main,
    Soft,
    Plain,
    /// Google's, with a tick once it's added.
    Sticker {
        is_in: bool,
    },
}

fn face(ink: Color, alpha: f32, status: button::Status, radius: f32) -> button::Style {
    let lit = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: Some(Background::Color(
            ink.scale_alpha(alpha + if lit { 0.1 } else { 0.0 }),
        )),
        border: Border::default().rounded(radius),
        text_color: ink,
        ..button::Style::default()
    }
}

fn choice<'a>(
    label: &'a str,
    kind: Kind,
    look: Look,
    press: Option<Message>,
) -> Element<'a, Message> {
    const STICKER_INK: Color = hex(0x1a1b20);
    const STICKER: Color = hex(0xfdfdfb);
    let (height, padding) = match kind {
        Kind::Main | Kind::Soft => (50.0, 18),
        Kind::Plain => (44.0, 18),
        Kind::Sticker { .. } => (56.0, 18),
    };
    let sign: Option<Element<'a, Message>> = match kind {
        Kind::Sticker { is_in: true } => Some(
            ui::icon(crate::song_menu::icons::CHECK, 18.0)
                .style(|_, _| svg::Style {
                    color: Some(STICKER_INK),
                })
                .into(),
        ),
        Kind::Sticker { is_in: false } => Some(image(&ART.google).width(20).height(20).into()),
        _ => None,
    };
    let words = text(label).size(17).font(theme::weight(Weight::Semibold));
    let content = row![]
        .push(sign)
        .push(words)
        .spacing(9)
        .align_y(Alignment::Center);
    button(container(content).center(Length::Fill))
        .width(Length::Fill)
        .height(height)
        .padding([0, padding])
        .on_press_maybe(press)
        .style(move |_, status| {
            let lit = matches!(status, button::Status::Hovered | button::Status::Pressed);
            match kind {
                Kind::Main | Kind::Sticker { .. } => {
                    let (fill, ink, radius) = match kind {
                        Kind::Main => (look.main, look.on_main, theme::PILL),
                        _ => (STICKER, STICKER_INK, 17.0),
                    };
                    let is_sticker = matches!(kind, Kind::Sticker { .. });
                    // A busy button keeps its colour, so its words stay readable.
                    button::Style {
                        background: Some(Background::Color(if lit {
                            woof_look::blend(fill, look.ground, 0.12)
                        } else {
                            fill
                        })),
                        border: Border::default().rounded(radius),
                        text_color: ink,
                        shadow: if is_sticker {
                            Shadow {
                                color: Color::BLACK.scale_alpha(0.2),
                                offset: Vector::new(0.0, 3.0),
                                blur_radius: 6.0,
                            }
                        } else {
                            Shadow::default()
                        },
                        ..button::Style::default()
                    }
                }
                Kind::Soft => face(look.ink, 0.11, status, theme::PILL),
                Kind::Plain => face(look.ink, 0.0, status, theme::PILL),
            }
        })
        .into()
}

// MARK: - Scene

/// Stickers from the Woof website, with their shadows.
struct Stickers {
    icon: Sticker,
    record: Sticker,
    equalizer: Sticker,
    bone: Sticker,
    google: image::Handle,
}

struct Sticker {
    picture: image::Handle,
    /// With its shadow, in widths of the sticker itself.
    size: Size,
}

/// Enough pixels for the biggest one on a sharp screen. Bigger pictures load
/// in the background, and the scene would show without them at first.
const STICKER_PIXELS: u32 = 560;

static ART: LazyLock<Stickers> = LazyLock::new(|| Stickers {
    icon: Sticker::new(include_bytes!("../../assets/welcome/app-woofmusic.webp")),
    record: Sticker::new(include_bytes!("../../assets/welcome/record.webp")),
    equalizer: Sticker::new(include_bytes!("../../assets/welcome/eq.webp")),
    bone: Sticker::new(include_bytes!("../../assets/welcome/bone.webp")),
    google: {
        let logo = picture(include_bytes!("../../assets/welcome/logo-google.webp"));
        image::Handle::from_rgba(logo.width(), logo.height(), logo.into_raw())
    },
});

fn picture(bytes: &[u8]) -> ::image::RgbaImage {
    ::image::load_from_memory(bytes)
        .expect("the app's own pictures open")
        .into_rgba8()
}

impl Sticker {
    fn new(bytes: &[u8]) -> Self {
        /// Of the sticker's width: the room round it, and its shadow's fall and blur.
        const ROOM: f32 = 0.1;
        const FALL: f32 = 0.025;
        const BLUR: f32 = 0.016;
        const SHADE: f32 = 0.2;
        use ::image::imageops;
        let full = picture(bytes);
        let width = full.width().min(STICKER_PIXELS);
        let height = full.height() * width / full.width();
        let drawing = imageops::resize(&full, width, height, imageops::FilterType::Triangle);
        let of = |part: f32| (width as f32 * part).round();
        let room = of(ROOM) as u32;
        let (wide, high) = (width + room * 2, height + room * 2);
        let mut shadow = ::image::RgbaImage::new(wide, high);
        for (x, y, pixel) in drawing.enumerate_pixels() {
            let shade = (f32::from(pixel[3]) * SHADE) as u8;
            let place = (x + room, y + room + of(FALL) as u32);
            shadow.put_pixel(place.0, place.1, ::image::Rgba([0, 0, 0, shade]));
        }
        let mut sticker = imageops::blur(&shadow, of(BLUR));
        imageops::overlay(&mut sticker, &drawing, room.into(), room.into());
        Self {
            size: Size::new(wide as f32 / width as f32, high as f32 / width as f32),
            picture: image::Handle::from_rgba(wide, high, sticker.into_raw()),
        }
    }

    /// The middle of the sticker's height, in widths.
    fn middle(&self) -> f32 {
        let room = (self.size.width - 1.0) / 2.0;
        self.size.height / 2.0 - room
    }
}

/// Where a sticker sits: its top left corner before it's turned and resized
/// around its middle.
#[derive(Clone, Copy)]
struct Spot {
    x: f32,
    y: f32,
    degrees: f32,
    scale: f32,
    opacity: f32,
}

const fn spot(x: f32, y: f32, degrees: f32, scale: f32, opacity: f32) -> Spot {
    Spot {
        x,
        y,
        degrees,
        scale,
        opacity,
    }
}

/// The scene at one step, in Swift's points.
#[derive(Clone, Copy)]
struct Layout {
    record: Spot,
    equalizer: Spot,
    bone: Spot,
    icon: Spot,
    /// The pup's corner and scale, the turn of its body, of its head, and the
    /// tag's scale.
    pup: [f32; 6],
    /// What has to fit: how far down the stickers reach, the size after that,
    /// and how far the scene moves up.
    view: [f32; 3],
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

impl Spot {
    fn toward(self, to: Self, t: f32) -> Self {
        Self {
            x: mix(self.x, to.x, t),
            y: mix(self.y, to.y, t),
            degrees: mix(self.degrees, to.degrees, t),
            scale: mix(self.scale, to.scale, t),
            opacity: mix(self.opacity, to.opacity, t),
        }
    }
}

impl Layout {
    fn of(step: Step) -> Self {
        // Close up, the pup leans back to show its tag and keeps its head level.
        let is_close = step == Step::Code;
        let is_small = matches!(step, Step::Existing | Step::SignIn);
        let view = if is_small {
            [350.0, 0.8, 22.0]
        } else {
            [462.0, 1.0, 0.0]
        };
        if is_close {
            return Self {
                record: spot(-220.0, 42.0, -18.0, 1.0, 0.0),
                equalizer: spot(-142.0, 256.0, -30.0, 1.0, 0.0),
                bone: spot(314.0, 380.0, 28.0, 1.0, 1.0),
                icon: spot(-14.0, 104.0, -10.0, 0.42, 1.0),
                pup: [-196.0, 52.0, 0.92, -24.0, 15.0, 1.06],
                view,
            };
        }
        Self {
            record: if is_small {
                spot(36.0, 94.0, -9.0, 1.0, 1.0)
            } else {
                spot(-30.0, 76.0, -9.0, 1.0, 1.0)
            },
            equalizer: spot(18.0, 196.0, -8.0, 1.0, 1.0),
            bone: spot(288.0, 440.0, -6.0, 1.0, 1.0),
            icon: spot(152.0, 112.0, 5.0, 1.0, 1.0),
            pup: [8.0, 268.0, 0.6, 0.0, 0.0, 0.32],
            view,
        }
    }

    fn toward(self, to: Self, t: f32) -> Self {
        Self {
            record: self.record.toward(to.record, t),
            equalizer: self.equalizer.toward(to.equalizer, t),
            bone: self.bone.toward(to.bone, t),
            icon: self.icon.toward(to.icon, t),
            pup: std::array::from_fn(|i| mix(self.pup[i], to.pup[i], t)),
            view: std::array::from_fn(|i| mix(self.view[i], to.view[i], t)),
        }
    }
}

/// The scene is laid out this wide.
const WIDTH: f32 = 390.0;
/// Swift counts from the top of the screen, and the scene starts here.
const TOP: f32 = 54.0;
/// Where the tag hangs from the collar, in the pup's box of 570 by 400. The
/// body turns just below it.
const COLLAR: Point = Point::new(425.0, 215.0);
const BODY_JOINT: Point = Point::new(425.0, 217.0);
/// Where the tag hangs, in its own box.
const HOOK: Point = Point::new(130.0, 8.0);
/// 5 points for each of the pup's units, whose box starts 6 above zero.
const PUP_UNIT: f32 = 5.0;
const PUP_TOP: f32 = 6.0;

const TAG_INK: u32 = 0x1e2619;
const PAW: [[f32; 5]; 5] = [
    [12.0, 16.2, 5.6, 4.6, 0.0],
    [4.6, 10.0, 2.2, 2.9, -20.0],
    [9.2, 5.6, 2.3, 3.0, 0.0],
    [14.8, 5.6, 2.3, 3.0, 0.0],
    [19.4, 10.0, 2.2, 2.9, 20.0],
];

impl Welcome {
    /// The sticker table, as big as `room` allows.
    fn scene(&self, tag: Tag, room: Size) -> Element<'_, Message> {
        let step = self.step();
        let along = self.along.value();
        let layout = Layout::of(self.from).toward(Layout::of(step), along);
        let [reach, zoom, lift] = layout.view;
        let scale = (room.width / WIDTH).min(room.height / reach) * zoom;
        let origin = Point::new(
            (room.width - WIDTH * scale) / 2.0,
            (room.height - reach * scale) / 2.0 - (TOP + lift) * scale,
        );
        let sticker = |art: &'static Sticker, width: f32, spot: Spot| {
            let shown = width * scale * spot.scale;
            let size = Size::new(art.size.width * shown, art.size.height * shown);
            let middle = Point::new(
                origin.x + (spot.x + width / 2.0) * scale,
                origin.y + (spot.y + art.middle() * width) * scale,
            );
            let place = Rectangle::new(
                middle - Vector::new(size.width / 2.0, size.height / 2.0),
                size,
            );
            let picture = image(&art.picture)
                .width(size.width)
                .height(size.height)
                .rotation(Rotation::Floating(Radians(spot.degrees.to_radians())))
                .opacity(spot.opacity);
            frame::at(place, picture)
        };
        let art = &*ART;
        stack![
            sticker(&art.record, 230.0, layout.record),
            sticker(&art.equalizer, 132.0, layout.equalizer),
            sticker(&art.bone, 92.0, layout.bone),
            sticker(&art.icon, 204.0, layout.icon),
            self.pup_and_tag(tag, layout, origin, scale, room),
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    /// ponytail: each new pose draws the whole SVG again. That's fine for a
    /// screen shown once; split the tail and head out if it has to stay open.
    fn pup_and_tag(
        &self,
        tag: Tag,
        layout: Layout,
        origin: Point,
        scale: f32,
        room: Size,
    ) -> Element<'_, Message> {
        let [x, y, size, lean, head_turn, tag_size] = layout.pup;
        let is_close = self.step() == Step::Code;
        let hop = self.hop(is_close);
        let stamp = self.stamp.value();
        let swing = self.swing(is_close) - 3.0 * stamp;

        let mut stance = self.stance();
        stance.head_turn += head_turn * (1.0 - self.sadness.value());
        let place = format!(
            "transform=\"translate({} {}) scale({})\"",
            origin.x + x * scale,
            origin.y + (y - hop * size) * scale,
            scale * size
        );
        let mut out = String::new();
        let mut brush = stickers::Brush {
            out: &mut out,
            edge: None,
        };
        brush.group(&place, |brush| {
            let pose = format!(
                "transform=\"rotate({lean} {} {}) scale({PUP_UNIT}) translate(0 {PUP_TOP})\"",
                BODY_JOINT.x, BODY_JOINT.y
            );
            brush.group(&pose, |brush| {
                stickers::cut_out(brush.out, pup::EDGE, |brush| pup::standing(brush, stance));
            });
            let hang = format!(
                "transform=\"translate({} {}) rotate({swing}) scale({tag_size}) translate({} {})\"",
                COLLAR.x, COLLAR.y, -HOOK.x, -HOOK.y
            );
            brush.group(&hang, |brush| draw_tag(brush, &tag, stamp));
        });
        // No shadow: its blur takes most of the time to draw a pose, and the
        // white edge shows on the green without it.
        let drawing = svg(stickers::document(
            [0.0, 0.0, room.width, room.height],
            None,
            &out,
        ))
        .width(room.width)
        .height(room.height);

        let hook = Point::new(
            origin.x + (x + COLLAR.x * size) * scale,
            origin.y + (y - hop * size + COLLAR.y * size) * scale,
        );
        let words = tag_words(tag, room, hook, swing, scale * size * tag_size, stamp);
        stack![drawing, words].into()
    }

    /// How high the pup is in its hop: up, then back down, like a small jump.
    fn hop(&self, is_close: bool) -> f32 {
        self.hopped.map_or(0.0, |at| {
            let top = if is_close { 20.0 } else { 60.0 };
            let time = at.elapsed().as_secs_f32();
            match (time / 0.18, (time - 0.18) / 0.27) {
                (up, _) if up < 1.0 => top * up * (2.0 - up),
                (_, down) if down < 1.0 => top * (1.0 - down * down),
                _ => 0.0,
            }
        })
    }

    /// The tag's swing, in degrees. Each swing goes less far than the one before.
    fn swing(&self, is_close: bool) -> f32 {
        let swings = if is_close {
            [-15.0, 10.0, -5.0, 2.0]
        } else {
            [9.0, -5.0, 2.0, 0.0]
        };
        let keys = [
            (0.0, swings[0]),
            (0.5, swings[1]),
            (0.9, swings[2]),
            (1.3, swings[3]),
            (1.7, 0.0),
        ];
        glide::through(&keys, self.swung.elapsed().as_secs_f32())
    }
}

/// The words on the tag hung at `hook`, turned `swing` degrees and drawn
/// `unit` times its size, and the Saved stamp once it shows.
fn tag_words<'a>(
    tag: Tag,
    room: Size,
    hook: Point,
    swing: f32,
    unit: f32,
    stamp: f32,
) -> Element<'a, Message> {
    share_card::paint(room.width, room.height, move |frame, _| {
        woof_look::turned(frame, hook, swing, unit, |frame| {
            frame.translate(Point::ORIGIN - HOOK);
            let mut write = |line: &str, size: f32, middle: Point, font, color: Color| {
                frame.fill_text(canvas::Text {
                    content: line.to_owned(),
                    position: middle,
                    color,
                    size: size.into(),
                    line_height: text::LineHeight::Relative(1.1),
                    font,
                    align_x: text::Alignment::Center,
                    align_y: iced::alignment::Vertical::Center,
                    shaping: text::Shaping::Advanced,
                    ..canvas::Text::default()
                });
            };
            let middle = Point::new(130.0, 150.0);
            match &tag {
                Tag::Paw => {}
                Tag::Making => write("Making…", 22.0, middle, theme::BRICOLAGE, hex(TAG_INK)),
                Tag::Missing(_) => {
                    write("No code yet", 22.0, middle, theme::BRICOLAGE, hex(TAG_INK))
                }
                Tag::Code(code) => {
                    write(code, 31.0, middle, theme::BRICOLAGE, hex(TAG_INK));
                }
            }
        });
        if stamp > 0.5 {
            woof_look::turned(frame, hook, swing, unit, |frame| {
                frame.translate(STAMP_MIDDLE - HOOK);
                frame.rotate(Radians(STAMP_TURN.to_radians()));
                frame.fill_text(canvas::Text {
                    content: "Saved".to_owned(),
                    color: Color::WHITE.scale_alpha(stamp),
                    size: 20.0.into(),
                    font: theme::BRICOLAGE,
                    align_x: text::Alignment::Center,
                    align_y: iced::alignment::Vertical::Center,
                    ..canvas::Text::default()
                });
            });
        }
    })
}

const STAMP_MIDDLE: Point = Point::new(244.0, 236.0);
const STAMP_TURN: f32 = 10.0;

/// Swift `PupTag`, in its box of 260 by 264. The words go over it.
fn draw_tag(brush: &mut stickers::Brush, tag: &Tag, stamp: f32) {
    const RIM: &str = "M235 146A105 105 0 1 1 25 146A105 105 0 1 1 235 146Z";
    const RING: &str = "M145 32A15 24 0 1 1 115 32A15 24 0 1 1 145 32Z";
    brush.oval(130.0, 146.0, 121.5, 121.5, 0xffffff);
    brush.oval(130.0, 146.0, 114.0, 114.0, pup::GOLD);
    brush.line(RIM, 0xc08a17, 3.0);
    brush.oval(130.0, 56.0, 8.0, 8.0, 0x8a5f08);
    brush.line(RING, 0xffffff, 15.0);
    brush.line(RING, 0xa9b4c0, 8.0);
    if matches!(tag, Tag::Paw) {
        // 128 wide, from a box of 20 by 19 that starts at (2, 2).
        brush.group(
            "transform=\"translate(66 89.2) scale(6.4) translate(-2 -2)\"",
            |brush| {
                for [x, y, radius_x, radius_y, turn] in PAW {
                    brush.group(&format!("transform=\"rotate({turn} {x} {y})\""), |brush| {
                        brush.oval(x, y, radius_x, radius_y, TAG_INK);
                    });
                }
            },
        );
    }
    if stamp > 0.0 {
        let place = format!(
            "opacity=\"{stamp}\" transform=\"translate({} {}) scale({})\"",
            STAMP_MIDDLE.x,
            STAMP_MIDDLE.y,
            mix(1.7, 1.0, stamp)
        );
        brush.group(&place, |brush| {
            brush.oval(0.0, 0.0, 46.0, 46.0, 0xffffff);
            brush.oval(0.0, 0.0, 40.0, 40.0, 0x1f4fd8);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_returns_through_the_steps_and_a_double_click_adds_one() {
        let mut welcome = Welcome::at(Step::Hello);
        welcome.go(Step::Code);
        welcome.go(Step::Code);
        welcome.go(Step::SignIn);
        assert_eq!(welcome.steps, [Step::Hello, Step::Code, Step::SignIn]);
    }
}
