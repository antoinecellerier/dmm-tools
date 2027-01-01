//! The app in a headless window, for tests that drive it as a user does.

use super::{a11y, click_frames, headless_frame, key_tap_with, node_rect, to_rect};
use crate::app::App;
use eframe::egui;
use egui::accesskit::{Node, NodeId};
use egui::{Event, FullOutput, Key, Modifiers, PointerButton, Pos2, Rect, Vec2};

/// Whether the frame `out` is the one that stays: it draws and says what the
/// one `before` did, and asks for no other.
pub(in crate::app) fn is_still(before: &FullOutput, out: &FullOutput) -> bool {
    let said = |out: &FullOutput| out.platform_output.accesskit_update.clone();
    let mut windows = out.viewport_output.values();
    windows.all(|window| !window.repaint_delay.is_zero())
        && before.shapes == out.shapes
        && said(before) == said(out)
}

/// The app in a window, or as much of it as `draw` draws, a frame at a time:
/// input goes in, and what the last frame gave is there to read.
///
/// ```ignore
/// let mut run = AppRun::new(test_app(), vec2(800.0, 400.0), |app, ui| app.show_log(ui));
/// run.ctx.enable_accesskit();
/// run.frames(2);
/// run.click(run.node_rect("Export…").center());
/// assert_eq!(run.focused(), Some("CSV…"));
/// ```
///
/// What is on screen and where the focus is are read off the accessibility
/// tree, so a test that asks calls `enable_accesskit` first. It is not on from
/// the start: the app draws and scrolls differently for a screen reader.
pub(in crate::app) struct AppRun<T = ()> {
    pub(in crate::app) app: App,
    pub(in crate::app) ctx: egui::Context,
    /// The window's size at 100% zoom.
    pub(in crate::app) size: Vec2,
    /// Seconds from one frame to the next. The one it starts at is long enough
    /// for any scroll or fade to have finished by the next frame.
    pub(in crate::app) step: f64,
    time: f64,
    pub(in crate::app) draw: fn(&mut App, &mut egui::Ui) -> T,
    drawn: Option<T>,
    /// The last frame's accessibility tree, and its node with the focus.
    pub(in crate::app) nodes: Vec<(NodeId, Node)>,
    pub(in crate::app) focus: Option<NodeId>,
    /// The rest of what the last frame gave: its shapes, and what it asked of
    /// the window.
    pub(in crate::app) out: FullOutput,
}

impl<T> AppRun<T> {
    pub(in crate::app) fn new(
        app: App,
        size: Vec2,
        draw: fn(&mut App, &mut egui::Ui) -> T,
    ) -> Self {
        Self {
            app,
            ctx: crate::app::styled_context(),
            size,
            step: 1.0,
            time: 0.0,
            draw,
            drawn: None,
            nodes: Vec::new(),
            focus: None,
            out: FullOutput::default(),
        }
    }

    /// The window in points, as egui-winit passes it: a zoom shrinks it.
    pub(in crate::app) fn screen(&self) -> Rect {
        Rect::from_min_size(Pos2::ZERO, self.size / self.ctx.pixels_per_point())
    }

    pub(in crate::app) fn frame(&mut self, events: Vec<Event>) {
        self.frame_after(self.step, events);
    }

    pub(in crate::app) fn frames(&mut self, count: usize) {
        for _ in 0..count {
            self.frame(vec![]);
        }
    }

    /// Frames with no input until one is [still](is_still): what sizes itself
    /// from the frame before has its size, and the focus is where it stays.
    pub(in crate::app) fn settle(&mut self) {
        for _ in 0..4 {
            let before = std::mem::take(&mut self.out);
            self.frame(vec![]);
            if is_still(&before, &self.out) {
                break;
            }
        }
    }

    /// One frame, `secs` after the last, in the order of `App::logic` and
    /// `App::ui`: the keys, what is drawn, and what `App::handle_escape` is to
    /// know of this frame in the next.
    pub(in crate::app) fn frame_after(&mut self, secs: f64, events: Vec<Event>) {
        self.time += secs;
        let screen = self.screen();
        let (app, draw, drawn) = (&mut self.app, self.draw, &mut self.drawn);
        self.out = headless_frame(&self.ctx, Some(screen), Some(self.time), events, |ui| {
            let ctx = ui.ctx().clone();
            app.handle_global_keys(&ctx);
            app.apply_zoom(&ctx);
            app.handle_keys(&ctx);
            *drawn = Some(draw(app, ui));
            app.typing_last_frame = ctx.text_edit_focused();
            app.settings_focus.last = ctx.memory(|m| m.focused());
        });
        (self.nodes, self.focus) = a11y(&self.out);
    }

    /// What `draw` returned in the last frame.
    pub(in crate::app) fn drawn(&self) -> &T {
        self.drawn.as_ref().expect("a frame before this")
    }

    /// `key` tapped, and a frame for what follows from it.
    pub(in crate::app) fn key(&mut self, key: Key) {
        self.key_with(key, Modifiers::NONE);
    }

    pub(in crate::app) fn key_with(&mut self, key: Key, modifiers: Modifiers) {
        self.frame(key_tap_with(key, modifiers));
        self.frame(vec![]);
    }

    /// Tab until the widget labelled `label` has the focus, `most` times at
    /// most.
    #[track_caller]
    pub(in crate::app) fn tab_to(&mut self, label: &str, most: usize) {
        for _ in 0..most {
            if self.focused() == Some(label) {
                return;
            }
            self.key(Key::Tab);
        }
        assert_eq!(self.focused(), Some(label), "after {most} Tabs");
    }

    /// Click `pos` as a mouse does, a frame each for the move, the press and
    /// the release, and a frame for what follows from it.
    pub(in crate::app) fn click(&mut self, pos: Pos2) {
        self.click_with(pos, PointerButton::Primary);
    }

    pub(in crate::app) fn click_with(&mut self, pos: Pos2, button: PointerButton) {
        let [moved, pressed, released] = click_frames(pos, button);
        self.frame(moved);
        self.frame(pressed);
        // Soon enough to be a click and not a long press.
        self.frame_after(self.step.min(0.1), released);
        self.frame(vec![]);
    }

    /// Whether a widget labelled `label` is on screen.
    pub(in crate::app) fn has(&self, label: &str) -> bool {
        self.labels().contains(&label)
    }

    /// Whether the text `text` is on screen.
    pub(in crate::app) fn says(&self, text: &str) -> bool {
        self.texts().contains(&text)
    }

    /// The widget labelled `label`.
    #[track_caller]
    pub(in crate::app) fn node(&self, label: &str) -> &Node {
        let mut nodes = self.nodes.iter().map(|(_, node)| node);
        nodes
            .find(|n| n.label() == Some(label))
            .unwrap_or_else(|| panic!("no {label:?} on screen; {:?}", self.labels()))
    }

    /// Where the widget labelled `label` is.
    #[track_caller]
    pub(in crate::app) fn node_rect(&self, label: &str) -> Rect {
        let bounds = self.node(label).bounds();
        to_rect(bounds.unwrap_or_else(|| panic!("{label:?} is nowhere")))
    }

    /// Where the text `text` is.
    #[track_caller]
    pub(in crate::app) fn text_rect(&self, text: &str) -> Rect {
        node_rect(&self.nodes, |n| n.value() == Some(text))
            .unwrap_or_else(|| panic!("no {text:?} on screen; {:?}", self.texts()))
    }

    pub(in crate::app) fn labels(&self) -> Vec<&str> {
        self.nodes.iter().filter_map(|(_, n)| n.label()).collect()
    }

    /// Every text on screen. A label's text is its node's value.
    pub(in crate::app) fn texts(&self) -> Vec<&str> {
        self.nodes.iter().filter_map(|(_, n)| n.value()).collect()
    }

    /// The label of the widget with the focus.
    pub(in crate::app) fn focused(&self) -> Option<&str> {
        self.focused_node()?.label()
    }

    /// Where the widget with the focus is.
    pub(in crate::app) fn focused_rect(&self) -> Option<Rect> {
        self.focused_node()?.bounds().map(to_rect)
    }

    /// The node with the focus: the root, which has neither a label nor
    /// bounds, when nothing does.
    pub(in crate::app) fn focused_node(&self) -> Option<&Node> {
        let focus = self.focus?;
        let mut nodes = self.nodes.iter();
        nodes.find(|(id, _)| *id == focus).map(|(_, node)| node)
    }
}
