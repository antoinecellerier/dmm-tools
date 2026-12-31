//! What the graph's keys do, apart from which keys those are.
//!
//! The keys themselves are rows of the app's table of actions
//! (`app/shortcuts/table.rs`), walked with every other shortcut. The app
//! hands a press over with [`Graph::press`] and the keys' text with
//! [`Graph::key_text`]; the graph never names a key of its own.

use super::Graph;
use super::cursors::Cursor;
use super::jump::{Among, Direction};
use super::tools::Tool;
use crate::markers::Markers;

/// One thing a key does to the graph.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum GraphAction {
    WindowShorter,
    WindowLonger,
    ScrollBack,
    ScrollForward,
    JumpToStart,
    JumpToLive,
    PreviousEvent,
    NextEvent,
    PreviousMarker,
    NextMarker,
    PreviousTrigger,
    NextTrigger,
    PreviousBreak,
    NextBreak,
    GoToCursorA,
    GoToCursorB,
    Toggle(Tool),
}

/// Each action's key as the hovers write it: empty for an action the user
/// left without one, and for all until the app sets it — the binding table
/// is the app's.
#[derive(Default)]
pub(crate) struct KeyText(Vec<(GraphAction, String)>);

impl KeyText {
    pub(crate) fn new(keys: impl IntoIterator<Item = (GraphAction, String)>) -> Self {
        Self(keys.into_iter().collect())
    }

    pub(crate) fn of(&self, action: GraphAction) -> &str {
        let found = self.0.iter().find(|(of, _)| *of == action);
        found.map_or("", |(_, key)| key)
    }

    /// The keys of a pair of actions named together: `[ / ]`, or the one
    /// key of the two that is bound, or nothing.
    pub(crate) fn pair(&self, first: GraphAction, second: GraphAction) -> String {
        [self.of(first), self.of(second)]
            .into_iter()
            .filter(|key| !key.is_empty())
            .collect::<Vec<_>>()
            .join(" / ")
    }
}

impl Graph {
    /// Take a key press the app resolved, to act on when the graph is next
    /// drawn: a graph that is not on screen has no keys.
    pub(crate) fn press(&mut self, action: GraphAction) {
        self.pressed.push(action);
    }

    /// Drop the presses no frame drew the graph for. The app calls this
    /// before it reads a frame's keys, the global ones first, which is also
    /// what bounds the list.
    pub(crate) fn forget_presses(&mut self) {
        self.pressed.clear();
    }

    /// Whether a graph key, `modified` if pressed with a modifier, is the
    /// focused widget's own. The plot, reached with `Tab`, types nothing
    /// and has no keys of its own, so every graph key is its key. The
    /// minimap pans on the bare arrows itself; the arrows with a modifier
    /// are the graph's there too. With any other widget focused they wait.
    pub(crate) fn has_keyboard(&self, ctx: &egui::Context, modified: bool) -> bool {
        let focused =
            |id: Option<egui::Id>| id.is_some_and(|id| ctx.memory(|memory| memory.has_focus(id)));
        focused(self.plot_id) || modified && focused(self.minimap_id)
    }

    /// The main plot's widget id, and the minimap's, once drawn.
    #[cfg(test)]
    pub(crate) fn plot_id(&self) -> Option<egui::Id> {
        self.plot_id
    }

    #[cfg(test)]
    pub(crate) fn minimap_id(&self) -> Option<egui::Id> {
        self.minimap_id
    }

    /// The presses waiting for the graph to be drawn.
    #[cfg(test)]
    pub(crate) fn presses(&self) -> &[GraphAction] {
        &self.pressed
    }

    /// Act on the presses taken since the graph was last drawn.
    ///
    /// Minimap pan keys are NOT among them — they live in `show_minimap`
    /// instead, gated on `pointer_response.has_focus()`. Doing the focus
    /// check + `move_focus(FocusDirection::None)` reset *after*
    /// `interested_in_focus` has already run on the pointer response is
    /// what lets Tab / Shift+Tab still escape the minimap. If we did the
    /// reset at the top of the frame, it would also wipe egui's
    /// `Focus::begin_pass` snapshot of Tab into `focus_direction = Next`
    /// (egui treats Tab and arrow keys with the same field), trapping
    /// keyboard focus on the minimap.
    ///
    /// `markers` are the app's, for the keys that step through them.
    pub(super) fn act_on_presses(&mut self, markers: &Markers) {
        for action in std::mem::take(&mut self.pressed) {
            self.perform(action, markers);
        }
    }

    fn perform(&mut self, action: GraphAction, markers: &Markers) {
        match action {
            GraphAction::WindowShorter => self.cycle_time_window(-1),
            GraphAction::WindowLonger => self.cycle_time_window(1),
            GraphAction::ScrollBack => self.scroll_view(-0.25),
            GraphAction::ScrollForward => self.scroll_view(0.25),
            GraphAction::JumpToStart => self.jump_to_start(),
            GraphAction::JumpToLive => self.set_live(true),
            GraphAction::Toggle(tool) => self.switch(tool),
            GraphAction::PreviousMarker => {
                self.jump(markers, Among::Markers, Direction::Previous);
            }
            GraphAction::NextMarker => self.jump(markers, Among::Markers, Direction::Next),
            GraphAction::PreviousEvent => self.jump(markers, Among::Shown, Direction::Previous),
            GraphAction::NextEvent => self.jump(markers, Among::Shown, Direction::Next),
            GraphAction::PreviousTrigger => {
                self.jump(markers, Among::Triggers, Direction::Previous);
            }
            GraphAction::NextTrigger => self.jump(markers, Among::Triggers, Direction::Next),
            GraphAction::PreviousBreak => self.jump(markers, Among::Breaks, Direction::Previous),
            GraphAction::NextBreak => self.jump(markers, Among::Breaks, Direction::Next),
            GraphAction::GoToCursorA => self.jump_to_cursor(Cursor::A),
            GraphAction::GoToCursorB => self.jump_to_cursor(Cursor::B),
        }
    }
}
