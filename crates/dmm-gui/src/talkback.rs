//! The window's accessibility tree, for Android's screen readers.
//!
//! eframe hands egui's tree to the system itself on a desktop. Beside a
//! `NativeActivity` it refuses to (its `accesskit` feature), so here an egui
//! plugin does it: each frame's tree goes to the adapter `crates/dmm-android`
//! made, and what the screen reader asks for in return goes to the next
//! frame as input. The JNI stays in that crate.

use eframe::egui;
use egui::accesskit::{Action, ActionRequest, Live, NodeId, Role, TreeUpdate};
use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};

/// Makes the adapter to Android's accessibility service, which the link lets
/// reach the window, and answers what each frame's tree is given to; `None`
/// when it could not be made. Called once, on the window's thread.
pub type ScreenReader = Box<dyn FnOnce(ScreenReaderLink) -> Option<TreeSink>>;

/// Takes the tree of a frame just drawn, and whether to stop what is being
/// said before it is given on. Called on the window's thread.
pub type TreeSink = Box<dyn FnMut(TreeUpdate, bool) + Send + Sync>;

/// The adapter's way back to the window, from any thread.
#[derive(Clone)]
pub struct ScreenReaderLink {
    ctx: egui::Context,
    requests: Arc<Mutex<Vec<ActionRequest>>>,
}

impl ScreenReaderLink {
    /// A screen reader looks at the window: build the tree from the next
    /// frame on, and draw that frame now. Without one, none is built.
    pub fn activate(&self) {
        self.ctx.enable_accesskit();
        self.ctx.request_repaint();
    }

    /// Do what the screen reader's user asked of a control.
    pub fn act(&self, request: ActionRequest) {
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(request);
        self.ctx.request_repaint();
    }
}

/// Connect the window to the screen reader `start` reaches.
pub(crate) fn install(ctx: &egui::Context, start: ScreenReader) {
    let requests = Arc::default();
    let link = ScreenReaderLink {
        ctx: ctx.clone(),
        requests: Arc::clone(&requests),
    };
    if let Some(sink) = start(link) {
        ctx.add_plugin(TalkBack {
            sink,
            requests,
            urgent: None,
        });
    }
}

struct TalkBack {
    sink: TreeSink,
    requests: Arc<Mutex<Vec<ActionRequest>>>,
    /// What the last frame's assertive node said.
    urgent: Option<String>,
}

impl egui::Plugin for TalkBack {
    fn debug_name(&self) -> &'static str {
        "talkback"
    }

    fn input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        let requests =
            std::mem::take(&mut *self.requests.lock().unwrap_or_else(PoisonError::into_inner));
        input.events.extend(
            requests
                .into_iter()
                .filter(|r| r.action != Action::ScrollIntoView || !in_view(ctx, r.target_node))
                .map(egui::Event::AccessKitActionRequest),
        );
    }

    fn output_hook(&mut self, _ctx: &egui::Context, output: &mut egui::FullOutput) {
        if let Some(mut update) = output.platform_output.accesskit_update.take() {
            keep_text_runs_to_fields(&mut update);
            // TalkBack speaks a polite region's news to the end whatever
            // comes after, an assertive one's included: a button pressed
            // on the meter waited for the last reading to be said.
            let urgent = update
                .nodes
                .iter()
                .find(|(_, node)| node.live() == Some(Live::Assertive))
                .and_then(|(_, node)| node.value().map(str::to_owned));
            let interrupt = urgent.is_some() && urgent != self.urgent;
            self.urgent = urgent;
            (self.sink)(update, interrupt);
        }
    }
}

/// Whether the middle of a control is on screen. egui brings what it is asked
/// to scroll to the middle of its panel, wherever it was: rows would slide
/// away under a finger that feels its way over them.
fn in_view(ctx: &egui::Context, node: NodeId) -> bool {
    ctx.viewport(|v| {
        v.prev_pass
            .widgets
            .layers()
            .flat_map(|(_, widgets)| widgets)
            .find(|w| w.id.accesskit_id() == node)
            .is_some_and(|w| w.interact_rect.contains(w.rect.center()))
    })
}

/// Take the text runs, the pieces a caret moves through, from everything but
/// the text fields. The adapter reports a change in a node that has them as
/// an edit, whatever the node: TalkBack said "replaced" and the digit each
/// time the count of samples in a label went up. A label keeps its text,
/// which is its value.
fn keep_text_runs_to_fields(update: &mut TreeUpdate) {
    let runs: HashSet<NodeId> = update
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::TextRun)
        .map(|(id, _)| *id)
        .collect();
    let mut dropped = HashSet::new();
    for (_, node) in &mut update.nodes {
        let field = matches!(
            node.role(),
            Role::TextInput | Role::MultilineTextInput | Role::PasswordInput
        );
        if field || !node.children().iter().any(|id| runs.contains(id)) {
            continue;
        }
        let (gone, kept): (Vec<_>, Vec<_>) =
            node.children().iter().partition(|id| runs.contains(id));
        dropped.extend(gone);
        node.set_children(kept);
        // It names a place in a run.
        node.clear_text_selection();
    }
    update.nodes.retain(|(id, _)| !dropped.contains(id));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::accesskit::TreeId;

    /// A label's text is all a screen reader gets of it; a field keeps the
    /// runs its caret moves through. No node is left that nothing holds,
    /// which the adapter panics on.
    #[test]
    fn only_a_field_has_text_runs() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut typed = "1.5".to_string();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.label("saves 55 samples");
            ui.text_edit_singleline(&mut typed);
        });
        output.textures_delta.clear();
        let mut tree = output.platform_output.accesskit_update.unwrap();
        let runs = |tree: &TreeUpdate| {
            let is_run = |(_, node): &&(NodeId, _)| {
                let node: &egui::accesskit::Node = node;
                node.role() == Role::TextRun
            };
            tree.nodes.iter().filter(is_run).count()
        };
        assert_eq!(runs(&tree), 2);

        keep_text_runs_to_fields(&mut tree);
        assert_eq!(runs(&tree), 1);
        let label = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::Label)
            .map(|(_, node)| node)
            .unwrap();
        assert_eq!(label.value(), Some("saves 55 samples"));
        assert!(label.children().is_empty());
        let held: HashSet<NodeId> = tree
            .nodes
            .iter()
            .flat_map(|(_, node)| node.children().to_vec())
            .collect();
        let root = tree.tree.as_ref().unwrap().root;
        for (id, _) in &tree.nodes {
            assert!(*id == root || held.contains(id));
        }
    }

    /// Speech is stopped once for each assertive text, and for no polite one.
    #[test]
    fn assertive_news_stops_the_speech_once() {
        let ctx = egui::Context::default();
        let stops: Arc<Mutex<Vec<bool>>> = Arc::default();
        let seen = Arc::clone(&stops);
        install(
            &ctx,
            Box::new(move |link| {
                link.activate();
                Some(Box::new(move |_, stop| seen.lock().unwrap().push(stop)))
            }),
        );
        for (text, live) in [
            ("1 volt", Live::Polite),
            ("hold", Live::Assertive),
            ("hold", Live::Assertive),
            ("2 volts", Live::Polite),
            ("hold", Live::Assertive),
            ("hold off", Live::Assertive),
        ] {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let id = ui.label(text).id;
                ui.ctx().accesskit_node_builder(id, |node| {
                    node.set_value(text);
                    node.set_live(live);
                });
            });
            output.textures_delta.clear();
        }
        assert_eq!(
            *stops.lock().unwrap(),
            [false, true, false, false, true, true]
        );
    }

    /// The screen reader's cursor on a row below the fold scrolls to it; on
    /// one in view, it moves nothing.
    #[test]
    fn the_cursor_scrolls_a_row_into_view() {
        let ctx = egui::Context::default();
        let link: Arc<Mutex<Option<ScreenReaderLink>>> = Arc::default();
        let kept = Arc::clone(&link);
        install(
            &ctx,
            Box::new(move |link| {
                *kept.lock().unwrap() = Some(link);
                Some(Box::new(|_, _| {}))
            }),
        );
        let link = link.lock().unwrap().take().unwrap();
        link.activate();
        let mut rows = Vec::new();
        let mut offset = || {
            let mut offset = 0.0;
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let area = egui::ScrollArea::vertical().max_height(100.0);
                let shown = area.show(ui, |ui| {
                    (0..40).map(|i| ui.button(format!("row {i}")).id).collect()
                });
                rows = shown.inner;
                offset = shown.state.clamped_offset().y;
            });
            output.textures_delta.clear();
            (offset, rows.clone())
        };
        let (_, rows) = offset();
        let mut focus = |row: usize| {
            link.act(ActionRequest {
                action: Action::ScrollIntoView,
                target_tree: TreeId::ROOT,
                target_node: rows[row].accesskit_id(),
                data: None,
            });
            for _ in 0..3 {
                offset();
            }
            offset().0
        };
        assert_eq!(focus(1), 0.0);
        let there = focus(30);
        assert!(there > 300.0, "{there}");
        assert_eq!(focus(31), there);
        assert!(focus(0) < 1.0);
    }

    /// The tree reaches the sink only once a screen reader looks, and what
    /// it then asks of a button clicks the button.
    #[test]
    fn a_screen_reader_reads_and_presses_a_button() {
        let ctx = egui::Context::default();
        let trees: Arc<Mutex<Vec<TreeUpdate>>> = Arc::default();
        let link: Arc<Mutex<Option<ScreenReaderLink>>> = Arc::default();
        let (seen, kept) = (Arc::clone(&trees), Arc::clone(&link));
        install(
            &ctx,
            Box::new(move |link| {
                *kept.lock().unwrap() = Some(link);
                Some(Box::new(move |tree, _| seen.lock().unwrap().push(tree)))
            }),
        );
        let link = link.lock().unwrap().take().unwrap();
        let mut clicks = 0;
        let mut frame = || {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                clicks += usize::from(ui.button("HOLD").clicked());
            });
            // Nothing paints here, and egui panics on textures left over.
            output.textures_delta.clear();
            clicks
        };

        frame();
        assert!(trees.lock().unwrap().is_empty());

        link.activate();
        assert_eq!(frame(), 0);
        let button: NodeId = trees
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some("HOLD"))
            .map(|(id, _)| *id)
            .unwrap();

        link.act(ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: button,
            data: None,
        });
        assert_eq!(frame(), 1);
        assert_eq!(frame(), 1);
    }
}
