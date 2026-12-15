//! What the graph's keys do, apart from which keys those are.
//!
//! The keys themselves are rows of the app's binding table
//! (`app/shortcuts.rs`), walked with every other shortcut. The app hands a
//! press over with [`Graph::press`] and the keys' text with
//! [`Graph::key_text`]; the graph never names a key of its own.

use super::jump::{Among, Direction};
use super::{Cursor, Graph};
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
    ToggleMean,
    ToggleEnvelope,
    ToggleHistogram,
    ToggleRefLines,
    ToggleTriggers,
    ToggleCursors,
    PreviousMarker,
    NextMarker,
    PreviousEvent,
    NextEvent,
    PreviousTrigger,
    NextTrigger,
    PreviousBreak,
    NextBreak,
    GoToCursorA,
    GoToCursorB,
}

impl GraphAction {
    /// Every action, in declaration order: [`KeyText`] is indexed by it.
    pub(crate) const ALL: [Self; 22] = [
        Self::WindowShorter,
        Self::WindowLonger,
        Self::ScrollBack,
        Self::ScrollForward,
        Self::JumpToStart,
        Self::JumpToLive,
        Self::ToggleMean,
        Self::ToggleEnvelope,
        Self::ToggleHistogram,
        Self::ToggleRefLines,
        Self::ToggleTriggers,
        Self::ToggleCursors,
        Self::PreviousMarker,
        Self::NextMarker,
        Self::PreviousEvent,
        Self::NextEvent,
        Self::PreviousTrigger,
        Self::NextTrigger,
        Self::PreviousBreak,
        Self::NextBreak,
        Self::GoToCursorA,
        Self::GoToCursorB,
    ];
}

/// Each action's key as the hovers write it: empty for an action the user
/// left without one, and for all until the app sets it — the binding table
/// is the app's.
#[derive(Default)]
pub(crate) struct KeyText([String; GraphAction::ALL.len()]);

impl KeyText {
    pub(crate) fn new(text: impl FnMut(GraphAction) -> String) -> Self {
        Self(GraphAction::ALL.map(text))
    }

    pub(crate) fn of(&self, action: GraphAction) -> &str {
        &self.0[action as usize]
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
            // The analysis overlays. Mean, Min/Max and Histogram are plain
            // flags; the Ref and Cursors chips do more than flip one, so key
            // and click share the one method. The toolbar is drawn later in
            // the same frame, where the chips pick the new state up.
            GraphAction::ToggleMean => self.show_mean = !self.show_mean,
            GraphAction::ToggleEnvelope => self.show_envelope = !self.show_envelope,
            GraphAction::ToggleHistogram => self.show_histogram = !self.show_histogram,
            GraphAction::ToggleRefLines => self.toggle_ref_lines(),
            // The key is taken whether or not it does anything, like the
            // app's own keys: the Triggers chip exists only while the
            // reference lines do, and the key is inert exactly where the
            // chip is absent.
            GraphAction::ToggleTriggers => {
                if self.show_ref_line {
                    self.show_crossings = !self.show_crossings;
                }
            }
            GraphAction::ToggleCursors => self.cursors.toggle(),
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

#[cfg(test)]
mod tests {
    use super::*;

    /// [`KeyText`] finds an action's text by its place in `ALL`.
    #[test]
    fn all_lists_every_action_in_declaration_order() {
        for (i, action) in GraphAction::ALL.into_iter().enumerate() {
            assert_eq!(action as usize, i, "{action:?} is out of place");
            // Exhaustive, so a new action fails to compile here until `ALL`
            // has it too: its index would otherwise run off the end.
            match action {
                GraphAction::WindowShorter
                | GraphAction::WindowLonger
                | GraphAction::ScrollBack
                | GraphAction::ScrollForward
                | GraphAction::JumpToStart
                | GraphAction::JumpToLive
                | GraphAction::ToggleMean
                | GraphAction::ToggleEnvelope
                | GraphAction::ToggleHistogram
                | GraphAction::ToggleRefLines
                | GraphAction::ToggleTriggers
                | GraphAction::ToggleCursors
                | GraphAction::PreviousMarker
                | GraphAction::NextMarker
                | GraphAction::PreviousEvent
                | GraphAction::NextEvent
                | GraphAction::PreviousTrigger
                | GraphAction::NextTrigger
                | GraphAction::PreviousBreak
                | GraphAction::NextBreak
                | GraphAction::GoToCursorA
                | GraphAction::GoToCursorB => {}
            }
        }
    }
}
