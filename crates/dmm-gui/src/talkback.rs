//! The window's accessibility tree, for Android's screen readers.
//!
//! eframe hands egui's tree to the system itself on a desktop. Beside a
//! `NativeActivity` it refuses to (its `accesskit` feature), so here an egui
//! plugin does it: each frame's tree goes to the adapter `crates/dmm-android`
//! made, and what the screen reader asks for in return goes to the next
//! frame as input. The JNI stays in that crate.

use eframe::egui;
use egui::accesskit::{ActionRequest, TreeUpdate};
use std::sync::{Arc, Mutex, PoisonError};

/// Makes the adapter to Android's accessibility service, which the link lets
/// reach the window, and answers what each frame's tree is given to; `None`
/// when it could not be made. Called once, on the window's thread.
pub type ScreenReader = Box<dyn FnOnce(ScreenReaderLink) -> Option<TreeSink>>;

/// Takes the tree of a frame just drawn. Called on the window's thread.
pub type TreeSink = Box<dyn FnMut(TreeUpdate) + Send + Sync>;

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
        ctx.add_plugin(TalkBack { sink, requests });
    }
}

struct TalkBack {
    sink: TreeSink,
    requests: Arc<Mutex<Vec<ActionRequest>>>,
}

impl egui::Plugin for TalkBack {
    fn debug_name(&self) -> &'static str {
        "talkback"
    }

    fn input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        let mut requests = self.requests.lock().unwrap_or_else(PoisonError::into_inner);
        input
            .events
            .extend(requests.drain(..).map(egui::Event::AccessKitActionRequest));
    }

    fn output_hook(&mut self, _ctx: &egui::Context, output: &mut egui::FullOutput) {
        if let Some(update) = output.platform_output.accesskit_update.take() {
            (self.sink)(update);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::accesskit::{Action, NodeId, TreeId};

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
                Some(Box::new(move |tree| seen.lock().unwrap().push(tree)))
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
