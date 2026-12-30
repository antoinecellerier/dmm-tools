//! The window's accessibility tree, for Android's screen readers.
//!
//! eframe hands egui's tree to the system itself on a desktop. Beside a
//! `NativeActivity` it refuses to (its `accesskit` feature), so here an egui
//! plugin does it: each frame's tree goes to the adapter `crates/dmm-android`
//! made, and what the screen reader asks for in return goes to the next
//! frame as input. The JNI stays in that crate.

use eframe::egui;
use egui::accesskit::{ActionRequest, NodeId, Role, Toggled, TreeUpdate};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

/// Makes the adapter to Android's accessibility service, which the link lets
/// reach the window, and answers what each frame's tree is given to; `None`
/// when it could not be made. Called once, on the window's thread.
pub type ScreenReader = Box<dyn FnOnce(ScreenReaderLink) -> Option<TreeSink>>;

/// Takes the tree of a frame just drawn, and what is new in it. Called on the
/// window's thread.
pub type TreeSink = Box<dyn FnMut(TreeUpdate, News) + Send + Sync>;

/// What a tree has that the adapter does not tell the screen reader of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct News {
    /// A control was switched on or off since the last tree.
    pub toggled: bool,
}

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
            toggled: HashMap::new(),
        });
    }
}

struct TalkBack {
    sink: TreeSink,
    requests: Arc<Mutex<Vec<ActionRequest>>>,
    /// Which controls were on in the last frame, of those that can be.
    toggled: HashMap<NodeId, Toggled>,
}

impl egui::Plugin for TalkBack {
    fn debug_name(&self) -> &'static str {
        "talkback"
    }

    fn input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        let requests =
            std::mem::take(&mut *self.requests.lock().unwrap_or_else(PoisonError::into_inner));
        input.events.extend(
            requests
                .into_iter()
                .map(egui::Event::AccessKitActionRequest),
        );
    }

    fn output_hook(&mut self, ctx: &egui::Context, output: &mut egui::FullOutput) {
        // A pass about to be drawn again can lack most of the window: a zoom
        // button came back from one already on, and was not told of.
        let passes = output.platform_output.num_completed_passes;
        if output.platform_output.requested_discard()
            && passes < ctx.options(|o| o.max_passes.get())
        {
            return;
        }
        if let Some(mut update) = output.platform_output.accesskit_update.take() {
            keep_text_runs_to_fields(&mut update);
            hide_scroll_bars(&mut update);
            let toggled: HashMap<_, _> = update
                .nodes
                .iter()
                .filter_map(|(id, node)| Some((*id, node.toggled()?)))
                .collect();
            let news = News {
                toggled: toggled
                    .iter()
                    .any(|(id, on)| self.toggled.get(id).is_some_and(|was| was != on)),
            };
            self.toggled = toggled;
            (self.sink)(update, news);
        }
    }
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

/// Hide the scroll bars. egui gives them no name, and each is the last thing
/// in its area and always on screen: swiping past the last row in view, a
/// screen reader went to the bar and then out of the area, where with
/// nothing after that row it turns the page and carries on with the next.
fn hide_scroll_bars(update: &mut TreeUpdate) {
    for (_, node) in &mut update.nodes {
        if node.role() == Role::ScrollBar {
            node.set_hidden();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::accesskit::{Action, TreeId};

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

    /// A scroll bar is hidden, and what it scrolls is not.
    #[test]
    fn scroll_bars_are_hidden() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let frame = || {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                egui::ScrollArea::vertical()
                    .max_height(50.0)
                    .show(ui, |ui| {
                        for row in 0..20 {
                            ui.label(row.to_string());
                        }
                    });
            });
            output.textures_delta.clear();
            output.platform_output.accesskit_update.unwrap()
        };
        // The bar shows once the rows are known not to fit.
        frame();
        let mut tree = frame();
        hide_scroll_bars(&mut tree);
        let hidden = |role| {
            let nodes = tree.nodes.iter().filter(|(_, n)| n.role() == role);
            nodes.map(|(_, n)| n.is_hidden()).collect::<Vec<_>>()
        };
        assert_eq!(hidden(Role::ScrollBar), [true]);
        assert_eq!(hidden(Role::Label), [false; 20]);
    }

    /// A checkbox switched is told once, and one that comes or goes is not.
    #[test]
    fn a_checkbox_switched_is_told_once() {
        let ctx = egui::Context::default();
        let told: Arc<Mutex<Vec<bool>>> = Arc::default();
        let seen = Arc::clone(&told);
        install(
            &ctx,
            Box::new(move |link| {
                link.activate();
                Some(Box::new(move |_, news: News| {
                    seen.lock().unwrap().push(news.toggled);
                }))
            }),
        );
        for on in [None, Some(true), Some(false), Some(false), Some(true), None] {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                if let Some(mut on) = on {
                    ui.checkbox(&mut on, "Statistics");
                }
            });
            output.textures_delta.clear();
        }
        assert_eq!(
            *told.lock().unwrap(),
            [false, false, true, false, true, false]
        );
    }

    /// A pass drawn again is not given on, and a checkbox missing from it is
    /// told of from the next, once.
    #[test]
    fn a_checkbox_switched_as_a_pass_is_discarded_is_told() {
        let ctx = egui::Context::default();
        let told: Arc<Mutex<Vec<(bool, bool)>>> = Arc::default();
        let seen = Arc::clone(&told);
        install(
            &ctx,
            Box::new(move |link| {
                link.activate();
                Some(Box::new(move |tree: TreeUpdate, news: News| {
                    let whole = tree.nodes.iter().any(|(_, n)| n.toggled().is_some());
                    seen.lock().unwrap().push((whole, news.toggled));
                }))
            }),
        );
        for (mut on, discard) in [(false, false), (true, true), (true, false)] {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                if discard && ui.ctx().current_pass_index() == 0 {
                    ui.ctx().request_discard("test");
                } else {
                    ui.checkbox(&mut on, "Statistics");
                }
            });
            output.textures_delta.clear();
        }
        assert_eq!(
            *told.lock().unwrap(),
            [(true, false), (true, true), (true, false)]
        );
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
