//! The floating window: the app shrunk to its reading, over other
//! applications, as Android's picture-in-picture shows it.
//!
//! It is the minimal mode with nothing to press, as no touch reaches the app
//! there. The mode, the zoom and an open dialog of the whole window are left
//! alone, and come back with it.

use super::{App, BigMeterMode};

/// What the floating window keeps clear of its edges, in points: the system
/// rounds its corners and does not say by how much.
pub(super) const MARGIN: f32 = 6.0;

impl App {
    /// The big meter's mode as it is drawn: the one the user is in, but for
    /// the floating window.
    pub(super) fn big_meter_shown(&self) -> BigMeterMode {
        if self.floating {
            BigMeterMode::Minimal
        } else {
            self.big_meter_mode
        }
    }

    /// The zoom in force, in percent. The reading fills a floating window at
    /// any zoom, and a large one would leave no room for the words under it.
    pub(super) fn zoom_shown(&self) -> u32 {
        if self.floating {
            100
        } else {
            self.settings.zoom_pct
        }
    }

    /// The shape the window is to float in when the user leaves it, width to
    /// height, or `None` when it is to go to the background: nothing live is
    /// on screen with no meter, and a paused reading would pass for live.
    ///
    /// A reading alone fills about 7:3, near the widest Android allows (2.39),
    /// and sub-values under it need more height. Android picks the size: a
    /// wider window is wider on Android 12, for larger digits, and lower on
    /// 14, hiding less.
    fn floats_as(&self) -> Option<[i32; 2]> {
        let live = self.connection.state.is_linked() && !self.connection.paused;
        if !self.settings.always_on_top || !live {
            return None;
        }
        let tall = self.minimal_has_rows() || self.floats_tall_in_this_mode();
        Some(if tall { [16, 9] } else { [7, 3] })
    }

    /// Whether the floating window showed sub-values in the mode on screen:
    /// it keeps their shape until the mode changes, or a lone one that comes
    /// and goes would reshape it each time over what the user is doing.
    fn floats_tall_in_this_mode(&self) -> bool {
        let mode = self.last_measurement.as_ref().map(|m| &m.mode);
        mode.is_some() && self.floats_tall_in.as_ref() == mode
    }

    /// Tell the system how the window is to float, when that has changed.
    pub(super) fn sync_floating(&mut self) {
        if !self.floating {
            self.floats_tall_in = None;
        } else if self.minimal_has_rows() && !self.floats_tall_in_this_mode() {
            self.floats_tall_in = self.last_measurement.as_ref().map(|m| m.mode.clone());
        }
        let shape = self.floats_as();
        if self.applied.floats_as != shape {
            self.applied.floats_as = shape;
            crate::keep_on_top(shape);
        }
    }
}

#[cfg(test)]
mod tests;
