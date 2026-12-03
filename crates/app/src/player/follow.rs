//! A list that keeps one of its lines at the same height, as lyrics do. The
//! wheel scrolls it by hand; it then stays there until it's told to follow again.

use std::time::Duration;

use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Renderer as _, Shell, Widget};
use iced::advanced::{layout, mouse, renderer};
use iced::{Element, Event, Length, Rectangle, Size, Theme, Vector, window};

use crate::glide::Glide;

/// How far down the list the line's middle stays.
const ANCHOR: f32 = 0.4;
const TIME: Duration = Duration::from_millis(400);
/// One notch of the wheel, as in iced's own lists.
const NOTCH: f32 = 60.0;

pub struct Follow<'a, Message> {
    pub lines: Vec<Element<'a, Message>>,
    /// The line it keeps in place.
    pub line: usize,
    /// How far below its place each line is drawn, px; empty for none.
    pub drops: Vec<f32>,
    /// What the lines belong to. Other lines start in place, without a glide.
    pub key: &'a str,
    /// It was scrolled by hand.
    pub free: bool,
    pub on_scroll: Message,
}

impl<'a, Message: Clone + 'a> From<Follow<'a, Message>> for Element<'a, Message> {
    fn from(follow: Follow<'a, Message>) -> Self {
        Element::new(follow)
    }
}

#[derive(Default)]
struct State {
    key: String,
    /// What's at the top of the list, in px from the first line's top.
    /// `None` until its first layout.
    offset: Option<Glide>,
    /// The furthest it scrolls each way: the first and the last line in place.
    ends: (f32, f32),
}

impl State {
    fn offset(&self) -> Vector {
        let offset = self.offset.map_or(0.0, |glide| glide.live());
        Vector::new(0.0, offset.round())
    }

    /// The lines were laid out: `rows` are their tops and heights.
    fn place(&mut self, rows: &[(f32, f32)], line: usize, height: f32, key: &str, free: bool) {
        let offset = |index: usize| {
            rows.get(index)
                .map_or(0.0, |(top, row)| top + row / 2.0 - height * ANCHOR)
        };
        let last = rows.len().saturating_sub(1);
        self.ends = (offset(0), offset(last));
        let target = offset(line.min(last));
        let is_new = self.key != key;
        match &mut self.offset {
            Some(glide) if !is_new => {
                if free {
                    let kept = glide.target().clamp(self.ends.0, self.ends.1);
                    glide.go(kept, TIME);
                } else {
                    glide.go(target, TIME);
                }
            }
            offset => *offset = Some(Glide::at(target)),
        }
        if is_new {
            key.clone_into(&mut self.key);
        }
    }

    fn scroll(&mut self, by: f32) {
        let offset = (self.offset().y - by).clamp(self.ends.0, self.ends.1);
        self.offset = Some(Glide::at(offset));
    }
}

/// The pointer as the lines see it: not at all outside the list.
fn inside(bounds: Rectangle, cursor: mouse::Cursor, offset: Vector) -> mouse::Cursor {
    match cursor.position_over(bounds) {
        Some(position) => mouse::Cursor::Available(position + offset),
        None => mouse::Cursor::Unavailable,
    }
}

impl<Message: Clone> Widget<Message, Theme, iced::Renderer> for Follow<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        self.lines.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.lines);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let size = limits.max();
        let limits = layout::Limits::new(Size::ZERO, Size::new(size.width, f32::INFINITY));
        let mut bottom = 0.0;
        let nodes: Vec<_> = self
            .lines
            .iter_mut()
            .zip(&mut tree.children)
            .map(|(line, tree)| {
                let node = line.as_widget_mut().layout(tree, renderer, &limits);
                let top = bottom;
                bottom += node.size().height;
                node.move_to((0.0, top))
            })
            .collect();
        let rows: Vec<_> = nodes
            .iter()
            .map(|node| (node.bounds().y, node.size().height))
            .collect();
        let state = tree.state.downcast_mut::<State>();
        state.place(&rows, self.line, size.height, self.key, self.free);
        layout::Node::with_children(size, nodes)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        let lines = self.lines.iter_mut().zip(&mut tree.children);
        for ((line, tree), layout) in lines.zip(layout.children()) {
            line.as_widget_mut()
                .operate(tree, layout, renderer, operation);
        }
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
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let state = tree.state.downcast_mut::<State>();
        let offset = state.offset();
        let lines = self.lines.iter_mut().zip(&mut tree.children);
        for ((line, tree), layout) in lines.zip(layout.children()) {
            line.as_widget_mut().update(
                tree,
                event,
                layout,
                inside(bounds, cursor, offset),
                renderer,
                clipboard,
                shell,
                &(bounds + offset),
            );
        }
        match event {
            Event::Mouse(mouse::Event::WheelScrolled { delta })
                if cursor.is_over(bounds) && !shell.is_event_captured() =>
            {
                let by = match *delta {
                    mouse::ScrollDelta::Lines { y, .. } => y * NOTCH,
                    mouse::ScrollDelta::Pixels { y, .. } => y,
                };
                // A touchpad ends with a scroll of nothing.
                if by != 0.0 {
                    state.scroll(by);
                    if !self.free {
                        shell.publish(self.on_scroll.clone());
                    }
                    shell.capture_event();
                    shell.request_redraw();
                }
            }
            Event::Window(window::Event::RedrawRequested(_))
                if state.offset.is_some_and(|glide| glide.moving()) =>
            {
                shell.request_redraw();
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        let bounds = layout.bounds();
        let offset = tree.state.downcast_ref::<State>().offset();
        let cursor = inside(bounds, cursor, offset);
        let lines = self.lines.iter().zip(&tree.children);
        lines
            .zip(layout.children())
            .map(|((line, tree), layout)| {
                let viewport = bounds + offset;
                line.as_widget()
                    .mouse_interaction(tree, layout, cursor, &viewport, renderer)
            })
            .max()
            .unwrap_or_default()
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
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let offset = tree.state.downcast_ref::<State>().offset();
        let cursor = inside(bounds, cursor, offset);
        let seen = clip + offset;
        renderer.with_layer(clip, |renderer| {
            renderer.with_translation(Vector::ZERO - offset, |renderer| {
                let lines = self.lines.iter().zip(&tree.children);
                for (index, ((line, tree), layout)) in lines.zip(layout.children()).enumerate() {
                    let drop = self.drops.get(index).copied().unwrap_or(0.0);
                    if layout.bounds().intersects(&seen) {
                        renderer.with_translation(Vector::new(0.0, drop), |renderer| {
                            line.as_widget()
                                .draw(tree, renderer, theme, style, layout, cursor, &seen);
                        });
                    }
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_follows_until_it_is_scrolled_and_stops_at_both_ends() {
        let rows: Vec<_> = (0..10).map(|row| (row as f32 * 50.0, 50.0)).collect();
        let mut state = State::default();
        let target = |state: &State| state.offset.unwrap().target();

        // The first time, the line is in place at once.
        state.place(&rows, 4, 200.0, "a", false);
        assert_eq!(state.offset().y, 4.0 * 50.0 + 25.0 - 80.0);
        state.place(&rows, 5, 200.0, "a", false);
        assert_eq!(target(&state), 195.0);

        // Scrolled by hand, it stays when the song moves on.
        state.scroll(10_000.0);
        assert_eq!(state.offset().y, 25.0 - 80.0);
        state.place(&rows, 6, 200.0, "a", true);
        assert_eq!(target(&state), -55.0);
        state.scroll(-10_000.0);
        assert_eq!(state.offset().y, 9.0 * 50.0 + 25.0 - 80.0);

        // Following again, or another song's lines.
        state.place(&rows, 6, 200.0, "a", false);
        assert_eq!(target(&state), 245.0);
        state.place(&rows[..2], 0, 200.0, "b", false);
        assert_eq!(state.offset().y, -55.0);
    }
}
