//! The whole app from the keyboard. iced's buttons, sliders and switches
//! take no focus: here they do, with a ring. `root` moves the focus with Tab
//! and the arrows, and clicks what has it with Enter.

use std::cell::Cell;
use std::rc::Rc;

use iced::advanced::widget::operation::{Focusable, Scrollable};
use iced::advanced::widget::{Id, Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Renderer as _, Shell, Widget, layout, overlay, renderer};
use iced::keyboard::{self, key::Named};
use iced::widget::scrollable::AbsoluteOffset;
use iced::{
    Border, Color, Element, Event, Length, Padding, Point, Rectangle, Size, Theme, Vector, border,
    mouse,
};

/// `iced::widget::button`, reachable from the keyboard.
pub fn button<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
) -> button::Button<'a, Message> {
    button::Button::new(content)
}

pub mod button {
    use super::*;
    pub use iced::widget::button::{Status, Style};

    type StyleFn<'a> = Rc<dyn Fn(&Theme, Status) -> Style + 'a>;

    pub struct Button<'a, Message> {
        inner: iced::widget::Button<'a, Message>,
        style: Option<StyleFn<'a>>,
        live: bool,
    }

    impl<'a, Message: Clone + 'a> Button<'a, Message> {
        pub(super) fn new(content: impl Into<Element<'a, Message>>) -> Self {
            Self {
                inner: iced::widget::button(content),
                style: None,
                live: false,
            }
        }

        pub fn padding(mut self, padding: impl Into<Padding>) -> Self {
            self.inner = self.inner.padding(padding);
            self
        }

        pub fn width(mut self, width: impl Into<Length>) -> Self {
            self.inner = self.inner.width(width);
            self
        }

        pub fn height(mut self, height: impl Into<Length>) -> Self {
            self.inner = self.inner.height(height);
            self
        }

        pub fn clip(mut self, clip: bool) -> Self {
            self.inner = self.inner.clip(clip);
            self
        }

        pub fn on_press(mut self, message: Message) -> Self {
            self.live = true;
            self.inner = self.inner.on_press(message);
            self
        }

        pub fn on_press_maybe(mut self, message: Option<Message>) -> Self {
            self.live = message.is_some();
            self.inner = self.inner.on_press_maybe(message);
            self
        }

        pub fn on_press_with(mut self, message: impl Fn() -> Message + 'a) -> Self {
            self.live = true;
            self.inner = self.inner.on_press_with(message);
            self
        }

        pub fn style(mut self, style: impl Fn(&Theme, Status) -> Style + 'a) -> Self {
            let style: StyleFn<'a> = Rc::new(style);
            let drawn = style.clone();
            self.inner = self.inner.style(move |theme, status| drawn(theme, status));
            self.style = Some(style);
            self
        }
    }

    impl<'a, Message: Clone + 'a> From<Button<'a, Message>> for Element<'a, Message> {
        fn from(button: Button<'a, Message>) -> Self {
            let style = button.style;
            Element::new(Stop {
                content: button.inner.into(),
                radius: Box::new(move |theme| {
                    style
                        .as_ref()
                        .map_or_else(border::Radius::default, |style| {
                            style(theme, Status::Active).border.radius
                        })
                }),
                kind: Kind::Click,
                live: button.live,
                released: None,
            })
        }
    }
}

/// What the keys do to the thing with the focus.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Kind {
    /// Enter clicks it.
    #[default]
    Click,
    /// Left and right move a slider by this many of its steps.
    Slide(u8),
    /// Left and right take a menu's previous or next choice.
    Pick,
}

/// Anything clicked, reachable from the keyboard.
pub fn stop<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    radius: f32,
) -> Element<'a, Message> {
    wrap(content, radius, Kind::Click, None)
}

/// A slider, reachable from the keyboard: an arrow moves it `steps` of its
/// steps, then sends `released`, as letting go of it does.
pub fn slides<'a, Message: 'a>(
    steps: u8,
    released: Option<Message>,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    wrap(content, 6.0, Kind::Slide(steps), released)
}

/// A menu of choices, reachable from the keyboard.
pub fn picks<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    radius: f32,
) -> Element<'a, Message> {
    wrap(content, radius, Kind::Pick, None)
}

fn wrap<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    radius: f32,
    kind: Kind,
    released: Option<Message>,
) -> Element<'a, Message> {
    Element::new(Stop {
        content: content.into(),
        radius: Box::new(move |_| radius.into()),
        kind,
        live: true,
        released,
    })
}

thread_local! {
    /// The place of the last thing a probe found under its point.
    static FOUND: Cell<Option<Rectangle>> = const { Cell::new(None) };
    /// `root` is clicking: what has the focus keeps it.
    static CLICKING: Cell<bool> = const { Cell::new(false) };
}

struct Stop<'a, Message> {
    content: Element<'a, Message>,
    radius: Box<dyn Fn(&Theme) -> border::Radius + 'a>,
    kind: Kind,
    /// Whether a click does anything.
    live: bool,
    released: Option<Message>,
}

struct State {
    focused: bool,
    kind: Kind,
    live: bool,
    /// Whether an operation is inside it now.
    entered: bool,
}

impl Focusable for State {
    fn is_focused(&self) -> bool {
        self.focused
    }

    fn focus(&mut self) {
        self.focused = true;
    }

    fn unfocus(&mut self) {
        self.focused = false;
    }
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Stop<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            focused: false,
            kind: self.kind,
            live: self.live,
            entered: false,
        })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        state.kind = self.kind;
        state.live = self.live;
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        let state = tree.state.downcast_mut::<State>();
        operation.focusable(None, layout.bounds(), state);
        state.entered = true;
        operation.custom(None, layout.bounds(), state);
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
        state.entered = false;
        operation.custom(None, layout.bounds(), state);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        // iced's sliders take the arrows from under the pointer.
        if matches!(self.kind, Kind::Slide(_))
            && !CLICKING.get()
            && matches!(event, Event::Keyboard(keyboard::Event::KeyPressed { .. }))
        {
            return;
        }
        let state = tree.state.downcast_mut::<State>();
        if state.focused
            && !CLICKING.get()
            && matches!(event, Event::Mouse(mouse::Event::ButtonPressed(_)))
        {
            state.focused = false;
            shell.request_redraw();
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        // `root` ends an arrow's move with this, as a drag would.
        if CLICKING.get()
            && matches!(event, Event::Mouse(mouse::Event::ButtonReleased(_)))
            && cursor.is_over(layout.bounds())
            && let Some(released) = self.released.take()
        {
            shell.publish(released);
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        let interaction = self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        );
        if is_live(interaction) {
            FOUND.set(Some(layout.bounds()));
        }
        interaction
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
        let bounds = layout.bounds();
        let Some(shown) = bounds.intersection(viewport) else {
            return;
        };
        if !tree.state.downcast_ref::<State>().focused {
            return;
        }
        let ring = |renderer: &mut iced::Renderer, bounds, width, color| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    border: Border {
                        color,
                        width,
                        radius: (self.radius)(theme),
                    },
                    ..renderer::Quad::default()
                },
                Color::TRANSPARENT,
            );
        };
        // Two tones, so it shows on a cover of any colour. On a layer of its
        // own: pictures and text are drawn over the quads of theirs.
        renderer.with_layer(shown, |renderer| {
            ring(renderer, bounds, 3.0, crate::theme::background());
            ring(renderer, bounds, 2.0, crate::theme::text());
        });
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

/// Whether the pointer shows there's something to click. A disabled button
/// shows nothing.
fn is_live(interaction: mouse::Interaction) -> bool {
    !matches!(
        interaction,
        mouse::Interaction::None | mouse::Interaction::Idle | mouse::Interaction::NotAllowed
    )
}

/// Something that can have the focus, as the window has it now.
#[derive(Debug, Clone)]
struct Place {
    /// Where it says it is, inside what scrolls it.
    local: Rectangle,
    /// Where it is in the window.
    rect: Rectangle,
    focused: bool,
    kind: Kind,
    live: bool,
    /// The buttons it's in: they answer for what's inside them.
    outer: Vec<Rectangle>,
    /// The scrolling lists it's in, outermost first: their index and the
    /// part of the window they show.
    lists: Vec<(usize, Rectangle)>,
}

impl Place {
    /// Whether its middle is on screen.
    fn is_shown(&self) -> bool {
        (self.lists.iter()).all(|(_, bounds)| bounds.contains(self.rect.center()))
    }

    /// Whether a list has it scrolled away, or under the top bar or the dock.
    fn is_out(&self) -> bool {
        (self.lists.iter()).any(|(_, bounds)| !clear(*bounds).contains(self.rect.center()))
    }
}

/// Reads every place, in the order the window has them.
#[derive(Default)]
struct Read {
    places: Vec<Place>,
    lists: Vec<(usize, Rectangle)>,
    count: usize,
    offset: Vector,
    /// The places the walk is inside now.
    inside: Vec<usize>,
    /// The list whose rows come next.
    entering: Option<(Rectangle, Vector)>,
}

impl Operation for Read {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        let Some((bounds, translation)) = self.entering.take() else {
            operate(self);
            return;
        };
        let offset = self.offset;
        self.lists.push((self.count, bounds));
        self.count += 1;
        self.offset = offset - translation;
        operate(self);
        self.offset = offset;
        self.lists.pop();
    }

    fn scrollable(
        &mut self,
        _: Option<&Id>,
        bounds: Rectangle,
        _: Rectangle,
        translation: Vector,
        _: &mut dyn Scrollable,
    ) {
        self.entering = Some((bounds + self.offset, translation));
    }

    fn focusable(&mut self, _: Option<&Id>, bounds: Rectangle, state: &mut dyn Focusable) {
        self.places.push(Place {
            local: bounds,
            rect: bounds + self.offset,
            focused: state.is_focused(),
            kind: Kind::Click,
            live: true,
            outer: (self.inside.iter())
                .map(|place| self.places[*place].local)
                .collect(),
            lists: self.lists.clone(),
        });
    }

    fn custom(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn std::any::Any) {
        let Some(state) = state.downcast_ref::<State>() else {
            return;
        };
        if !state.entered {
            self.inside.pop();
        } else if let Some(place) = self.places.last_mut() {
            place.kind = state.kind;
            place.live = state.live;
            self.inside.push(self.places.len() - 1);
        }
    }
}

/// Focuses the place `to` and scrolls it into view.
struct Go {
    to: usize,
    place: Place,
    next: usize,
    list: usize,
}

impl Operation for Go {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        _: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        _: Vector,
        state: &mut dyn Scrollable,
    ) {
        let list = self.list;
        self.list += 1;
        let Some((_, shown)) = self.place.lists.iter().find(|(index, _)| *index == list) else {
            return;
        };
        let by = scroll_for(self.place.rect, *shown);
        if by != Vector::ZERO {
            state.scroll_by(AbsoluteOffset { x: by.x, y: by.y }, bounds, content);
        }
    }

    fn focusable(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
        if self.next == self.to {
            state.focus();
        } else {
            state.unfocus();
        }
        self.next += 1;
    }
}

/// The part of a list showing `shown` that nothing lies over: a page runs
/// under the top bar and the dock.
fn clear(shown: Rectangle) -> Rectangle {
    let is_page = shown.height > PAGE;
    let (above, below) = if is_page {
        (80.0, crate::theme::DOCK_ROOM)
    } else {
        (0.0, 0.0)
    };
    Rectangle {
        y: shown.y + above,
        height: shown.height - above - below,
        ..shown
    }
}

/// Lists taller than this are pages.
const PAGE: f32 = 400.0;

/// How far a list showing `shown` scrolls for `rect` to be clear of its edges.
fn scroll_for(rect: Rectangle, shown: Rectangle) -> Vector {
    let along = |start: f32, end: f32, from: f32, to: f32| {
        if start < from {
            start - from
        } else if end > to {
            // Something bigger than the list shows its start.
            (end - to).min(start - from)
        } else {
            0.0
        }
    };
    let clear = clear(shown).shrink(8.0);
    Vector::new(
        along(rect.x, rect.x + rect.width, clear.x, clear.x + clear.width),
        along(
            rect.y,
            rect.y + rect.height,
            clear.y,
            clear.y + clear.height,
        ),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Next,
    Back,
    Up,
    Down,
    Left,
    Right,
}

/// Where the focus goes from `focused`. `open[i]` says whether place `i` can
/// have it.
fn step(places: &[Place], open: &[bool], way: Way) -> Option<usize> {
    let can: Vec<usize> = (0..places.len()).filter(|i| open[*i]).collect();
    let Some(from) = places.iter().position(|place| place.focused) else {
        return match way {
            Way::Back => can.last().copied(),
            _ => can.first().copied(),
        };
    };
    // From something a menu covered, on into the menu: it comes later.
    let way = if open[from] || way == Way::Back {
        way
    } else {
        Way::Next
    };
    match way {
        Way::Next => can.iter().find(|i| **i > from).or(can.first()).copied(),
        Way::Back => can
            .iter()
            .rev()
            .find(|i| **i < from)
            .or(can.last())
            .copied(),
        _ => {
            let here = places[from].rect;
            can.into_iter()
                .filter(|i| *i != from)
                .filter_map(|i| Some((i, distance(here, places[i].rect, way)?)))
                .min_by(|(_, a), (_, b)| a.total_cmp(b))
                .map(|(i, _)| i)
        }
    }
}

/// How much further something not straight ahead counts as.
const BESIDE: f32 = 200.0;

/// How far `to` is from `from` going `way`; `None` when it isn't that way.
/// Something straight ahead beats something nearer to the side.
fn distance(from: Rectangle, to: Rectangle, way: Way) -> Option<f32> {
    let (a, b) = (from.center(), to.center());
    // How far ahead it starts, and how far its middle is.
    let (gap, ahead, aside) = match way {
        Way::Up => (
            from.y - (to.y + to.height),
            a.y - b.y,
            across(from, to, true),
        ),
        Way::Down => (
            to.y - (from.y + from.height),
            b.y - a.y,
            across(from, to, true),
        ),
        Way::Left => (
            from.x - (to.x + to.width),
            a.x - b.x,
            across(from, to, false),
        ),
        Way::Right => (
            to.x - (from.x + from.width),
            b.x - a.x,
            across(from, to, false),
        ),
        Way::Next | Way::Back => return None,
    };
    let beside = if aside > 0.0 { BESIDE } else { 0.0 };
    (ahead > 1.0 && gap > -8.0).then(|| gap.max(0.0) + ahead * 0.1 + aside * 3.0 + beside)
}

/// How far apart two places are sideways: 0 when they overlap there.
fn across(a: Rectangle, b: Rectangle, vertical: bool) -> f32 {
    let (a, b) = if vertical {
        ((a.x, a.x + a.width), (b.x, b.x + b.width))
    } else {
        ((a.y, a.y + a.height), (b.y, b.y + b.height))
    };
    (b.0 - a.1).max(a.0 - b.1).max(0.0)
}

/// Which keys move the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keys {
    Off,
    /// Tab; the arrows only change a slider or a menu that has it.
    Tab,
    /// Tab and the arrows.
    All,
}

/// The window. `moves` says which keys move the focus, unless something took
/// them; Enter clicks what has it, and the Menu key or Shift+F10
/// right-clicks it.
pub fn root<'a, Message: 'a>(
    moves: Keys,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(Root {
        moves,
        content: content.into(),
    })
}

struct Root<'a, Message> {
    moves: Keys,
    content: Element<'a, Message>,
}

/// What a key does.
#[derive(Debug, PartialEq, Eq)]
enum Press {
    Go(Way),
    Click(mouse::Button),
}

fn press_of(event: &Event) -> Option<Press> {
    let Event::Keyboard(keyboard::Event::KeyPressed {
        key: keyboard::Key::Named(key),
        modifiers,
        repeat,
        ..
    }) = event
    else {
        return None;
    };
    if modifiers.command() || modifiers.alt() {
        return None;
    }
    let press = match (key, modifiers.shift()) {
        (Named::Tab, false) => Press::Go(Way::Next),
        (Named::Tab, true) => Press::Go(Way::Back),
        (Named::ArrowUp, false) => Press::Go(Way::Up),
        (Named::ArrowDown, false) => Press::Go(Way::Down),
        (Named::ArrowLeft, false) => Press::Go(Way::Left),
        (Named::ArrowRight, false) => Press::Go(Way::Right),
        (Named::Enter, false) if !repeat => Press::Click(mouse::Button::Left),
        (Named::ContextMenu, false) | (Named::F10, true) if !repeat => {
            Press::Click(mouse::Button::Right)
        }
        _ => return None,
    };
    Some(press)
}

impl<Message> Root<'_, Message> {
    fn read(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
    ) -> Vec<Place> {
        let mut read = Read::default();
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, &mut read);
        read.places
    }

    /// Whether a click in the middle of `place` would reach it: nothing lies
    /// over it, and it isn't disabled.
    fn reaches(
        &self,
        place: &Place,
        tree: &Tree,
        layout: Layout<'_>,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> bool {
        FOUND.set(None);
        let interaction = self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            mouse::Cursor::Available(place.rect.center()),
            viewport,
            renderer,
        );
        match FOUND.take() {
            Some(found) => place.live && (found == place.local || place.outer.contains(&found)),
            // A text field.
            None => interaction == mouse::Interaction::Text,
        }
    }
}

/// What can have the focus: what a click reaches, and what's scrolled out of
/// a list something in it reaches.
fn open(places: &[Place], reached: &[bool]) -> Vec<bool> {
    let lists: std::collections::HashSet<usize> = places
        .iter()
        .zip(reached)
        .filter(|(_, reached)| **reached)
        .flat_map(|(place, _)| place.lists.iter().map(|(list, _)| *list))
        .collect();
    let is_out = |place: &Place| {
        place.live && place.is_out() && place.lists.iter().any(|(list, _)| lists.contains(list))
    };
    places
        .iter()
        .zip(reached)
        .map(|(place, reached)| *reached || is_out(place))
        .collect()
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Root<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        // A click a layer took never reaches a text field under it, which
        // would go on taking the keys.
        if matches!(event, Event::Mouse(mouse::Event::ButtonPressed(_)))
            && let Some(at) = cursor.position()
            && (self.read(tree, layout, renderer).iter())
                .any(|place| place.focused && !place.rect.contains(at))
        {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout,
                renderer,
                &mut iced::advanced::widget::operation::focusable::unfocus::<()>(),
            );
            shell.request_redraw();
        }
        let Some(press) =
            press_of(event).filter(|_| self.moves != Keys::Off && !shell.is_event_captured())
        else {
            return;
        };
        let places = self.read(tree, layout, renderer);
        let focused = places.iter().find(|place| place.focused);
        let reaches = |place: &Place| {
            place.is_shown() && self.reaches(place, tree, layout, viewport, renderer)
        };
        let on = focused.filter(|place| reaches(place)).cloned();

        let events: Vec<Event> = match (&press, on.as_ref().map(|place| place.kind)) {
            (Press::Go(way @ (Way::Left | Way::Right)), Some(Kind::Slide(steps))) => {
                // iced's sliders take up and down, from the one under the pointer.
                let arrow = arrow(*way == Way::Right);
                let mut events = vec![arrow; usize::from(steps)];
                events.push(released(mouse::Button::Left));
                events
            }
            (Press::Go(way @ (Way::Left | Way::Right)), Some(Kind::Pick)) => {
                // iced's menus step with Ctrl and the wheel.
                let y = if *way == Way::Right { -1.0 } else { 1.0 };
                let modifiers = |now| Event::Keyboard(keyboard::Event::ModifiersChanged(now));
                vec![
                    modifiers(keyboard::Modifiers::COMMAND),
                    Event::Mouse(mouse::Event::WheelScrolled {
                        delta: mouse::ScrollDelta::Lines { x: 0.0, y },
                    }),
                    modifiers(keyboard::Modifiers::empty()),
                ]
            }
            (Press::Go(way), _)
                if self.moves == Keys::Tab && !matches!(way, Way::Next | Way::Back) =>
            {
                return;
            }
            (Press::Go(way), _) => {
                let reached: Vec<bool> = places.iter().map(reaches).collect();
                if let Some(to) = step(&places, &open(&places, &reached), *way) {
                    let mut go = Go {
                        to,
                        place: places[to].clone(),
                        next: 0,
                        list: 0,
                    };
                    self.content.as_widget_mut().operate(
                        &mut tree.children[0],
                        layout,
                        renderer,
                        &mut go,
                    );
                    shell.capture_event();
                    shell.request_redraw();
                }
                return;
            }
            (Press::Click(button), Some(Kind::Click)) => vec![
                Event::Mouse(mouse::Event::ButtonPressed(*button)),
                released(*button),
            ],
            (Press::Click(_), _) => return,
        };
        let at: Point = on.map_or(Point::ORIGIN, |place| place.rect.center());
        CLICKING.set(true);
        for event in &events {
            // Each has a shell of its own: a button lets go only when nothing
            // took the event yet.
            let mut messages = Vec::new();
            let mut own = Shell::new(&mut messages);
            self.content.as_widget_mut().update(
                &mut tree.children[0],
                event,
                layout,
                mouse::Cursor::Available(at),
                renderer,
                clipboard,
                &mut own,
                viewport,
            );
            shell.merge(own, |message| message);
        }
        CLICKING.set(false);
        shell.capture_event();
        shell.request_redraw();
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

fn released(button: mouse::Button) -> Event {
    Event::Mouse(mouse::Event::ButtonReleased(button))
}

/// The key iced's slider moves with.
fn arrow(up: bool) -> Event {
    let key = keyboard::Key::Named(if up { Named::ArrowUp } else { Named::ArrowDown });
    Event::Keyboard(keyboard::Event::KeyPressed {
        key: key.clone(),
        modified_key: key,
        physical_key: keyboard::key::Physical::Unidentified(
            keyboard::key::NativeCode::Unidentified,
        ),
        location: keyboard::Location::Standard,
        modifiers: keyboard::Modifiers::default(),
        text: None,
        repeat: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(x: f32, y: f32) -> Place {
        let rect = Rectangle::new(Point::new(x, y), Size::new(80.0, 40.0));
        Place {
            local: rect,
            rect,
            focused: false,
            kind: Kind::Click,
            live: true,
            outer: Vec::new(),
            lists: Vec::new(),
        }
    }

    /// A 3 × 2 grid with the focus on `from`.
    fn grid(from: usize) -> Vec<Place> {
        let mut places: Vec<Place> = (0..6)
            .map(|i| place((i % 3) as f32 * 100.0, (i / 3) as f32 * 60.0))
            .collect();
        places[from].focused = true;
        places
    }

    #[test]
    fn arrows_go_to_the_neighbour_and_tab_follows_the_order() {
        let go = |from, way| step(&grid(from), &[true; 6], way);
        assert_eq!(go(0, Way::Right), Some(1));
        assert_eq!(go(0, Way::Down), Some(3));
        assert_eq!(go(4, Way::Up), Some(1));
        assert_eq!(go(4, Way::Left), Some(3));
        assert_eq!((go(0, Way::Up), go(0, Way::Left)), (None, None));
        assert_eq!((go(2, Way::Next), go(5, Way::Next)), (Some(3), Some(0)));
        assert_eq!((go(3, Way::Back), go(0, Way::Back)), (Some(2), Some(5)));
    }

    #[test]
    fn what_is_covered_or_disabled_is_passed_over() {
        let open = [true, false, true, true, true, true];
        assert_eq!(step(&grid(0), &open, Way::Next), Some(2));
        assert_eq!(step(&grid(0), &open, Way::Right), Some(2));
        // The focus is under a menu that opened: it starts over in the menu.
        let menu = [false, false, false, false, true, true];
        assert_eq!(step(&grid(0), &menu, Way::Down), Some(4));
        assert_eq!(step(&grid(0), &[false; 6], Way::Next), None);
    }

    #[test]
    fn rows_scrolled_out_of_a_reached_list_stay_open() {
        let shown = Rectangle::new(Point::ORIGIN, Size::new(200.0, 100.0));
        let mut places = vec![place(0.0, 0.0), place(0.0, 200.0), place(0.0, 200.0)];
        for (index, list) in [(0, 0), (1, 0), (2, 1)] {
            places[index].lists = vec![(list, shown)];
        }
        // The last one's list is under a menu: nothing in it is reached.
        assert_eq!(
            open(&places, &[true, false, false]),
            vec![true, true, false]
        );
        assert_eq!(scroll_for(places[1].rect, shown), Vector::new(-8.0, 148.0));
        assert_eq!(scroll_for(place(20.0, 20.0).rect, shown), Vector::ZERO);
    }

    use iced::widget::{column, container, scrollable, slider, stack, toggler};
    use iced_test::simulator::Simulator;

    #[derive(Debug, Clone, PartialEq)]
    enum Sent {
        Pressed(&'static str),
        Menu,
        Toggled(bool),
        Slid(i32),
        LetGo,
    }

    /// `keys` pressed one after the other on `content`, and what it sent.
    fn typed<'a>(content: impl Into<Element<'a, Sent>>, keys: &[(Named, bool)]) -> Vec<Sent> {
        typed_with(Keys::All, content, keys)
    }

    fn typed_with<'a>(
        moves: Keys,
        content: impl Into<Element<'a, Sent>>,
        keys: &[(Named, bool)],
    ) -> Vec<Sent> {
        // SAFETY: tests set it alike; only the test renderer reads it.
        unsafe { std::env::set_var("ICED_TEST_BACKEND", "tiny-skia") };
        let mut ui = Simulator::with_size(
            iced::Settings::default(),
            Size::new(300.0, 300.0),
            root(moves, content),
        );
        for (key, shift) in keys {
            let modifiers = if *shift {
                keyboard::Modifiers::SHIFT
            } else {
                keyboard::Modifiers::empty()
            };
            ui.simulate([pressed(*key, modifiers)]);
        }
        ui.into_messages().collect()
    }

    fn pressed(key: Named, modifiers: keyboard::Modifiers) -> Event {
        let key = keyboard::Key::Named(key);
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            location: keyboard::Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        })
    }

    fn named<'a>(name: &'static str) -> button::Button<'a, Sent> {
        button(iced::widget::Space::new().width(80).height(20)).on_press(Sent::Pressed(name))
    }

    const TAB: (Named, bool) = (Named::Tab, false);
    const BACK: (Named, bool) = (Named::Tab, true);
    const ENTER: (Named, bool) = (Named::Enter, false);
    const RIGHT: (Named, bool) = (Named::ArrowRight, false);
    const LEFT: (Named, bool) = (Named::ArrowLeft, false);
    const DOWN: (Named, bool) = (Named::ArrowDown, false);

    #[test]
    fn enter_clicks_what_has_the_focus_and_passes_disabled_buttons() {
        let page = || {
            let disabled = button(iced::widget::Space::new().width(80).height(20));
            column![named("a"), disabled, named("b")]
        };
        let a = Sent::Pressed("a");
        let b = Sent::Pressed("b");
        assert_eq!(typed(page(), &[ENTER]), []);
        assert_eq!(typed(page(), &[TAB, ENTER]), std::slice::from_ref(&a));
        assert_eq!(
            typed(page(), &[TAB, TAB, ENTER, ENTER]),
            [b.clone(), b.clone()]
        );
        assert_eq!(typed(page(), &[TAB, DOWN, ENTER, BACK, ENTER]), [b, a]);
    }

    #[test]
    fn a_button_inside_a_button_has_the_focus_too() {
        let row = || {
            let inside = iced::widget::row![
                iced::widget::Space::new().width(150).height(20),
                named("heart")
            ];
            button(inside).on_press(Sent::Pressed("row"))
        };
        assert_eq!(typed(row(), &[TAB, ENTER]), [Sent::Pressed("row")]);
        assert_eq!(typed(row(), &[TAB, TAB, ENTER]), [Sent::Pressed("heart")]);
    }

    #[test]
    fn sliders_switches_and_right_clicks_work_from_the_keyboard() {
        let bar = || {
            slides(
                3,
                Some(Sent::LetGo),
                slider(0..=10, 5, Sent::Slid).on_release(Sent::LetGo),
            )
        };
        // Three steps, then let go once; Enter leaves the value alone.
        assert_eq!(
            typed(bar(), &[TAB, RIGHT, ENTER]),
            [Sent::Slid(6), Sent::Slid(7), Sent::Slid(8), Sent::LetGo]
        );
        assert_eq!(
            typed(bar(), &[TAB, LEFT]),
            [Sent::Slid(4), Sent::Slid(3), Sent::Slid(2), Sent::LetGo]
        );
        let switch = stop(toggler(false).on_toggle(Sent::Toggled), 8.0);
        assert_eq!(typed(switch, &[TAB, ENTER]), [Sent::Toggled(true)]);
        let menu = iced::widget::mouse_area(named("a")).on_right_press(Sent::Menu);
        assert_eq!(typed(menu, &[TAB, (Named::F10, true)]), [Sent::Menu]);
    }

    #[test]
    fn in_the_player_only_tab_moves_the_focus() {
        let page = || {
            let bar = slider(0..=10, 5, Sent::Slid);
            column![named("a"), named("b"), slides(1, None, bar)]
        };
        let typed = |keys: &[(Named, bool)]| typed_with(Keys::Tab, page(), keys);
        assert_eq!(typed(&[TAB, DOWN, ENTER]), [Sent::Pressed("a")]);
        assert_eq!(typed(&[TAB, TAB, ENTER]), [Sent::Pressed("b")]);
        assert_eq!(typed(&[TAB, TAB, TAB, RIGHT]), [Sent::Slid(6)]);
    }

    /// Space after a click pauses: a field under what was clicked lets go.
    #[test]
    fn a_click_on_a_layer_takes_the_focus_from_a_field_under_it() {
        let taken = |over: Point| {
            // SAFETY: tests set it alike; only the test renderer reads it.
            unsafe { std::env::set_var("ICED_TEST_BACKEND", "tiny-skia") };
            let field = iced::widget::text_input("", "").on_input(|_| Sent::Menu);
            let page = stack![
                container(field.width(100)).height(Length::Fill),
                container(named("over")).padding(Padding::ZERO.top(200)),
            ];
            let mut ui = Simulator::with_size(
                iced::Settings::default(),
                Size::new(300.0, 300.0),
                root(Keys::All, page),
            );
            let click = |ui: &mut Simulator<'_, Sent>, at| {
                ui.point_at(at);
                ui.simulate(iced_test::simulator::click());
            };
            click(&mut ui, Point::new(20.0, 10.0));
            click(&mut ui, over);
            ui.typewrite("x");
            let sent: Vec<Sent> = ui.into_messages().collect();
            (
                sent.contains(&Sent::Menu),
                sent.contains(&Sent::Pressed("over")),
            )
        };
        // Whether the field took the key, and whether the button was clicked.
        assert_eq!(taken(Point::new(30.0, 10.0)), (true, false));
        assert_eq!(taken(Point::new(20.0, 210.0)), (false, true));
    }

    #[test]
    fn a_menu_choice_steps_with_the_arrows() {
        let menu = || {
            let names = ["one", "two", "three"];
            let list = iced::widget::pick_list(names, Some("two"), Sent::Pressed);
            picks(list, 4.0)
        };
        assert_eq!(typed(menu(), &[TAB, RIGHT]), [Sent::Pressed("three")]);
        assert_eq!(typed(menu(), &[TAB, LEFT]), [Sent::Pressed("one")]);
    }

    #[test]
    fn the_focus_scrolls_a_list_and_never_lands_behind_a_card() {
        const NAMES: [&str; 30] = [
            "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15",
            "16", "17", "18", "19", "20", "21", "22", "23", "24", "25", "26", "27", "28", "29",
        ];
        let list = || {
            scrollable(iced::widget::Column::with_children(
                NAMES.map(|name| named(name).into()),
            ))
        };
        let mut keys = vec![TAB; 25];
        keys.push(ENTER);
        assert_eq!(typed(list(), &keys), [Sent::Pressed("24")]);
        assert_eq!(typed(list(), &[BACK, ENTER]), [Sent::Pressed("29")]);
        // Under a card, only the card's button has it.
        let covered = stack![
            list(),
            iced::widget::opaque(container(named("card")).center(Length::Fill)),
        ];
        assert_eq!(
            typed(covered, &[TAB, TAB, DOWN, ENTER]),
            [Sent::Pressed("card")]
        );
    }
}
