//! Keeps scrolling from AccessKit's adapter on Android 8.
//!
//! The adapter tells of a page that scrolled by a method Android 9 brought,
//! and ended the application where there is none. It tells only of a page
//! whose offset it knows, so there the offsets are taken from the tree and
//! `AdapterGaps` in the activity tells of them.

use accesskit::{NodeId, TreeUpdate};
use std::collections::HashMap;

/// Android 9.
const SCROLL_DELTA_SINCE: i32 = 28;

/// The offset each page had in the last tree.
#[derive(Default)]
pub struct Scrolls(HashMap<NodeId, f64>);

/// Where a page is, and how far it goes.
pub struct Scrolled {
    pub offset: f64,
    pub max: f64,
}

impl Scrolls {
    /// `None` where the adapter can tell of them itself.
    pub fn for_sdk(version: i32) -> Option<Self> {
        (version < SCROLL_DELTA_SINCE).then(Self::default)
    }

    /// Take the offsets from `tree`; the page that moved since the last one.
    pub fn take(&mut self, tree: &mut TreeUpdate) -> Option<Scrolled> {
        let mut now = HashMap::new();
        let mut moved = None;
        for (id, node) in &mut tree.nodes {
            node.clear_scroll_x();
            let Some(offset) = node.scroll_y() else {
                continue;
            };
            let max = node.scroll_y_max().unwrap_or(offset);
            node.clear_scroll_y();
            if self.0.get(id).is_some_and(|was| *was != offset) {
                moved = Some(Scrolled { offset, max });
            }
            now.insert(*id, offset);
        }
        self.0 = now;
        moved
    }
}
