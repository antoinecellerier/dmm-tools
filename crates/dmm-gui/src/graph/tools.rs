//! The analysis tools drawn over the graph: what each one's chip says, and
//! what switches it. A chip and a key are two ways to the same tool.

use super::{Graph, GraphAction};
use crate::layout::{self, Button, Said, said};

/// What the graph's parts are made with: their controls act on the graph.
pub(super) type Cx<'a> = layout::Cx<'a, Graph>;

/// A tool that is on or off, by its chip or its key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tool {
    Mean,
    Envelope,
    Histogram,
    RefLines,
    Triggers,
    Cursors,
}

impl Tool {
    fn key(self) -> GraphAction {
        match self {
            Self::Mean => GraphAction::ToggleMean,
            Self::Envelope => GraphAction::ToggleEnvelope,
            Self::Histogram => GraphAction::ToggleHistogram,
            Self::RefLines => GraphAction::ToggleRefLines,
            Self::Triggers => GraphAction::ToggleTriggers,
            Self::Cursors => GraphAction::ToggleCursors,
        }
    }
}

impl Graph {
    /// The chip that switches `tool`.
    pub(super) fn tool(&self, cx: &Cx<'_>, tool: Tool) -> Button<Self> {
        cx.chip(self.tool_says(cx, tool), self.has_on(tool))
            .does(move |graph| graph.switch(tool))
    }

    pub(super) fn tool_says<'a>(&self, cx: &Cx<'a>, tool: Tool) -> Said<'a> {
        let said = match tool {
            Tool::Mean => said!(cx, "graph-mean"),
            Tool::Envelope => said!(cx, "graph-envelope"),
            // Hidden, it has nothing to show, and that matters more than a key.
            Tool::Histogram if self.show_histogram && self.main_hidden => {
                return said!(cx, "graph-histogram", state = "hidden");
            }
            Tool::Histogram => said!(cx, "graph-histogram", state = "shown"),
            Tool::RefLines => said!(cx, "graph-ref"),
            Tool::Triggers => said!(cx, "graph-triggers"),
            Tool::Cursors => said!(cx, "graph-cursors"),
        };
        said.keys(self.key_text.of(tool.key()))
    }

    fn has_on(&self, tool: Tool) -> bool {
        match tool {
            Tool::Mean => self.show_mean,
            Tool::Envelope => self.show_envelope,
            Tool::Histogram => self.show_histogram,
            Tool::RefLines => self.show_ref_line,
            Tool::Triggers => self.show_crossings,
            Tool::Cursors => self.cursors.active,
        }
    }

    pub(super) fn switch(&mut self, tool: Tool) {
        match tool {
            Tool::Mean => self.show_mean = !self.show_mean,
            Tool::Envelope => self.show_envelope = !self.show_envelope,
            Tool::Histogram => self.show_histogram = !self.show_histogram,
            Tool::RefLines => self.toggle_ref_lines(),
            // Its chip is there only with the reference lines, and its key
            // does nothing without them.
            Tool::Triggers => self.show_crossings ^= self.show_ref_line,
            Tool::Cursors => self.cursors.toggle(),
        }
    }
}
