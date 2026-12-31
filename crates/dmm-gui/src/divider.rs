//! The line between two parts of the window that is dragged, or moved with
//! the arrow keys, to resize them.

use eframe::egui::{self, CursorIcon, Id, Key, Modifiers, Rangef, Rect, Sense, Stroke, Ui};

use crate::a11y::{ResponseA11yExt as _, focus_ring_color};

/// How far an arrow key moves it, in points.
const STEP: f32 = 10.0;

/// Which way a divider goes: one between two things side by side, or one
/// between two under each other.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Moves {
    Sideways,
    UpAndDown,
}

pub(crate) struct Divider<'a> {
    pub(crate) id: Id,
    /// What a screen reader calls it.
    pub(crate) name: &'a str,
    pub(crate) moves: Moves,
    /// Where the line is, and from where to where it goes.
    pub(crate) at: f32,
    pub(crate) span: Rangef,
    /// How far before the line and after it a press still takes it.
    pub(crate) reach: [f32; 2],
}

impl Divider<'_> {
    /// How far it is to move, to the right or down counted up. The line
    /// itself is the caller's: this lights it up.
    pub(crate) fn show(&self, ui: &Ui) -> Option<f32> {
        let reach = Rangef::new(self.at - self.reach[0], self.at + self.reach[1]);
        let rect = match self.moves {
            Moves::Sideways => Rect::from_x_y_ranges(reach, self.span),
            Moves::UpAndDown => Rect::from_x_y_ranges(self.span, reach),
        };
        let response = ui.interact(rect, self.id, Sense::drag());
        let response = response.a11y_label(self.name);
        // To where the pointer is, not by how far it moved this frame: a
        // press that arrives in the frame the pointer got there would count
        // the way there as the drag. Less where on the handle it was
        // pressed, so a press alone moves nothing.
        let pointer = response.interact_pointer_pos().map(|pointer| {
            let pointer = match self.moves {
                Moves::Sideways => pointer.x,
                Moves::UpAndDown => pointer.y,
            };
            pointer - self.at
        });
        if let Some(held_at) = pointer.filter(|_| response.drag_started()) {
            ui.data_mut(|d| d.insert_temp(self.id, held_at));
        }
        let held_at = ui.data(|d| d.get_temp::<f32>(self.id)).unwrap_or(0.0);
        let dragged = pointer.filter(|_| response.dragged());
        let moved = dragged.map_or(0.0, |pointer| pointer - held_at) + self.keys(ui.ctx());
        // Under a finger, with no cursor to change, the line is the only sign
        // it moves.
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(match self.moves {
                Moves::Sideways => CursorIcon::ResizeHorizontal,
                Moves::UpAndDown => CursorIcon::ResizeVertical,
            });
            self.line(ui, ui.style().interact(&response).fg_stroke);
        }
        // A ring around a handle this thin would be two lines a hair apart.
        if response.has_focus() {
            self.line(ui, Stroke::new(3.0_f32, focus_ring_color(ui.visuals())));
        }
        (moved != 0.0).then_some(moved)
    }

    /// The arrow keys' part, while it has the focus.
    fn keys(&self, ctx: &egui::Context) -> f32 {
        if ctx.memory(|m| m.focused()) != Some(self.id) {
            return 0.0;
        }
        // Every frame, whatever arrow is pressed: egui has noted all of them
        // before this runs, and one the divider has no use for would take the
        // focus off it as the frame ends.
        ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        let (back, on) = match self.moves {
            Moves::Sideways => (Key::ArrowLeft, Key::ArrowRight),
            Moves::UpAndDown => (Key::ArrowUp, Key::ArrowDown),
        };
        let pressed = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let step = |key| if pressed(key) { STEP } else { 0.0 };
        step(on) - step(back)
    }

    /// On whole pixels: a line centred between two rows of them blurs over
    /// both and reads heavier than the same stroke elsewhere.
    fn line(&self, ui: &Ui, stroke: Stroke) {
        let ppp = ui.ctx().pixels_per_point();
        let half = 0.5 * stroke.width * ppp;
        let at = ((self.at * ppp - half).round() + half) / ppp;
        match self.moves {
            Moves::Sideways => ui.painter().vline(at, self.span, stroke),
            Moves::UpAndDown => ui.painter().hline(self.span, at, stroke),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::{headless_frame, key_tap};

    /// The arrows along its way move the divider that has the focus, and
    /// those across it do nothing and leave it the focus.
    #[test]
    fn the_arrows_move_the_one_with_the_focus() {
        let id = Id::unique("divider");
        for (moves, key, want) in [
            (Moves::Sideways, Key::ArrowRight, Some(STEP)),
            (Moves::Sideways, Key::ArrowLeft, Some(-STEP)),
            (Moves::Sideways, Key::ArrowUp, None),
            (Moves::UpAndDown, Key::ArrowDown, Some(STEP)),
            (Moves::UpAndDown, Key::ArrowUp, Some(-STEP)),
            (Moves::UpAndDown, Key::ArrowLeft, None),
        ] {
            let divider = Divider {
                id,
                name: "Divider",
                moves,
                at: 50.0,
                span: Rangef::new(0.0, 100.0),
                reach: [4.0, 4.0],
            };
            let ctx = crate::app::styled_context();
            let frame = |events| {
                let mut moved = None;
                headless_frame(&ctx, None, None, events, |ui| moved = divider.show(ui));
                moved
            };
            frame(vec![]);
            assert_eq!(frame(key_tap(key)), None, "without the focus");
            ctx.memory_mut(|m| m.request_focus(id));
            assert_eq!(frame(key_tap(key)), want);
            frame(vec![]);
            assert_eq!(ctx.memory(|m| m.focused()), Some(id), "{key:?}");
        }
    }
}
