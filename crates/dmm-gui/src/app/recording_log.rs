//! The recording's log in the Recording panel: the samples with each marker
//! at its reading, scrolling with the newest one, and the note written in a
//! marker's row. Marking a reading is [`super::marking`]'s.

mod rows;

use super::App;
use super::toast::Toast;
use crate::markers::Marker;
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::{self, Key, RichText, Ui};
use std::time::Instant;

pub(super) use rows::log_line;
use rows::{
    LogLayout, LogRows, MarkerLabel, Row, RowGeometry, delete_button, log_font, log_row,
    marker_row_label, note_field, number_tag, sample_row,
};

/// Past this many pixels an `f32` position steps by more than one, so the log
/// shows no more rows than fit in it.
const LOG_MAX_HEIGHT: f32 = 16_777_216.0;

/// The rows the log keeps in a column that can scroll: a column too short
/// for the graph and the log both scrolls rather than squeeze the log below
/// them — a phone's keyboard took it down to less than the row being
/// written in.
const LOG_LEAST_ROWS: f32 = 3.0;

/// The least height the log is squeezed to.
pub(super) fn log_least_height(ui: &Ui) -> f32 {
    LOG_LEAST_ROWS * log_row(ui).1
}

/// The list's own state, between frames.
#[derive(Debug, Default)]
pub(super) struct MarkerList {
    /// The marker whose note takes the focus when its row is next drawn:
    /// the one `Ctrl+N` just placed.
    pub(super) focus: Option<u32>,
    /// The note being edited.
    pub(super) editing: Option<NoteEdit>,
    /// Whether the user wants the log at its newest row: until they scroll
    /// it away, and again once they scroll it back. What holds the log still
    /// for a while (see [`Self::resting`]) leaves this as it is, and the log
    /// goes back to its newest row by it as the hold ends.
    follow: bool,
    /// Whether the log was scrolled to its newest row last frame.
    following: bool,
    /// The log's offset at its end, last frame.
    end: f32,
    /// The sample row a finger tapped, or a long press or a right-click
    /// opened the menu of: it keeps its tag, and the log holds still under
    /// it.
    selected: Option<Instant>,
    /// Whether the menu of the selected row was open last frame.
    menu_open: bool,
    /// Where the log was on screen last frame: a press on it holds it still.
    view: Option<egui::Rect>,
    /// The offset last frame's rows were drawn at.
    drawn: f32,
    /// The offset the log was at as the press on it came down, until it
    /// lifts.
    pressed_at: Option<f32>,
    /// The marker whose row held the focus last frame: drawn wherever it
    /// is, or egui takes the focus from it.
    focused: Option<u32>,
    /// Whether a key that moves the focus came last frame: egui hands the
    /// focus over a frame later for some.
    focus_moved: bool,
}

impl MarkerList {
    /// The sample row selected, for the recording panel's tests.
    #[cfg(test)]
    pub(super) fn selected(&self) -> Option<Instant> {
        self.selected
    }

    /// Whether the log was at its newest row last frame, for the recording
    /// panel's tests.
    #[cfg(test)]
    pub(super) fn following(&self) -> bool {
        self.following
    }

    /// Whether a note being edited, or about to be, or a selected row holds
    /// the log still. A press on it does too, while it lasts.
    fn resting(&self) -> bool {
        self.editing.is_some() || self.focus.is_some() || self.selected.is_some()
    }
}

/// A note being edited.
#[derive(Debug)]
pub(super) struct NoteEdit {
    pub(super) number: u32,
    /// The note when editing began: what Esc puts back.
    before: String,
    /// Whether this edit has brought the marker into view yet.
    revealed: bool,
    /// Whether the user has scrolled the log since it began. Until then the
    /// log is where its own scroll to the note took it.
    scrolled: bool,
}

impl App {
    /// Whether there is anything to list.
    pub(super) fn has_log(&self) -> bool {
        !self.capture.recording.recording_slice().1.is_empty() || !self.markers.is_empty()
    }

    /// The first of the recording's samples the log lists, its rows `pitch`
    /// apart.
    fn first_logged(&self, pitch: f32) -> usize {
        let (_, recorded) = self.capture.recording.recording_slice();
        let most = (LOG_MAX_HEIGHT / pitch) as usize;
        recorded.end.saturating_sub(most).max(recorded.start)
    }

    /// Since when the log lists its recording, where that is too long to list
    /// whole.
    pub(super) fn log_cut(&self, ui: &Ui) -> Option<String> {
        let (samples, recorded) = self.capture.recording.recording_slice();
        let first = self.first_logged(log_row(ui).1);
        (first > recorded.start).then(|| {
            let from = dmm_shared::wall_time::local(samples[first].wall_time);
            let time = from.strftime("%H:%M:%S").to_string();
            tr!(self.l10n, "markers-log-cut", time = time).into_owned()
        })
    }

    /// The log under the Record row: while recording, the whole recording
    /// with each marker on its reading's row; otherwise just the markers.
    /// One scroller, to the end of the panel, following the newest row while
    /// scrolled to it. Nothing when there is nothing to list.
    ///
    /// Only the rows in view are drawn. Tab still reaches every marker's note
    /// and brings it into view: all their rows are drawn on the frames the
    /// focus can move.
    ///
    /// A marker's number, note and `×` sit in a column of their own at the
    /// right, so they line up whatever the reading's line says.
    pub(super) fn show_log(&mut self, ui: &mut Ui) {
        let (line, pitch) = log_row(ui);
        let first = self.first_logged(pitch);
        // A handle, as the end of the log borrows the app.
        let l10n = self.l10n.clone();
        let (samples, recorded) = self.capture.recording.recording_slice();
        if recorded.is_empty() && self.markers.is_empty() {
            return;
        }
        if let Some(n) = self.marker_list.focus
            && self.markers.get(n).is_none()
        {
            // Trimmed away before its row was drawn.
            self.marker_list.focus = None;
        }
        if let Some(at) = self.marker_list.selected
            && self.capture.recording.sample_at(at).is_none()
        {
            // Its sample is gone from the buffer.
            self.marker_list.selected = None;
        }

        // The rest of the panel, floored: past it, the column scrolls.
        let max_height = ui.available_height().max(0.0).floor();
        // A panel squeezed below one row has nowhere to show the note Ctrl+N
        // opened: say so rather than type into a row no one can see.
        if max_height < line
            && let Some(n) = self.marker_list.focus.take()
        {
            self.toasts
                .push(Toast::info(tr!(l10n, "markers-log-too-short", number = n)));
        }

        let tc = self.settings.theme_colors(ui.visuals().dark_mode);
        let recording = &self.capture.recording;
        let graph = &self.graph;
        let list = &mut self.marker_list;
        let mut markers: Vec<&mut Marker> = self.markers.iter_mut().collect();
        let times: Vec<Instant> = markers.iter().map(|m| m.at).collect();
        let rows = LogRows::new(samples, first..recorded.end, &times);
        // By marker index, as the rows name them.
        let labels: Vec<MarkerLabel> = rows
            .markers
            .iter()
            .enumerate()
            .map(|(i, &(_, sample))| {
                let sample = sample.map(|k| &samples[k].measurement);
                marker_row_label(&l10n, markers[i], sample, graph, recording)
            })
            .collect();
        let mut reveal = None;
        let mut delete = None;
        let mut mark = None;
        let mut select = None;
        let mut menu_open = false;

        let pressed =
            list.pressed_at.is_some() || list.view.is_some_and(|view| pressed_on(ui, view));
        let held = list.resting() || pressed;
        if let Some(edit) = &mut list.editing {
            edit.scrolled |= pressed || ui.input(|i| i.smooth_scroll_delta().y < 0.0);
        }
        let mut area = egui::ScrollArea::vertical()
            .id_salt("recording_log")
            .max_height(max_height)
            // egui's floor for a scrolling area is 64 px, taller than the
            // panel it is in when that is short.
            .min_scrolled_height(max_height)
            .auto_shrink([false, true])
            // Not under a note being edited: a note on the newest row needs
            // no scroll to be in view, so nothing would unstick the log, and
            // the readings after it would push it out of a log that a phone's
            // keyboard has cut down to a row or two.
            .stick_to_bottom(!held);
        // While the log follows, a wheel toward its end has nothing to
        // scroll there: it goes to the page, as at any scroller's end. Taken
        // by the log, the tail of a wheel step egui spreads over the next
        // frames would move it on as each reading made room, never quite to
        // its end, and stop it following.
        if list.following && ui.input(|i| i.smooth_scroll_delta().y < 0.0) {
            area = area.scroll_source(egui::containers::scroll_area::ScrollSource {
                mouse_wheel: false,
                ..Default::default()
            });
        }
        if pressed && list.pressed_at.is_none() {
            // Where the rows were drawn, under the press as it came down:
            // following, the log has moved on since to a reading that
            // frame took.
            area = area.vertical_scroll_offset(list.drawn);
            list.pressed_at = Some(list.drawn);
        } else if list.follow && !list.following && !held {
            // Back to the newest row after a hold: `stick_to_bottom` only
            // keeps a log there that is there. To last frame's end, not past
            // it: egui springs an offset past the end back over the next
            // seconds, and the spring's speed later carries the log off its
            // end.
            area = area.vertical_scroll_offset(list.end);
        }
        // Tab, an arrow and a screen reader reach every marker's row, in view
        // or not, through what is drawn: every row is, on the frames one of
        // them can move the focus. On the others a row out of sight draws
        // nothing, and an alarm can place thousands.
        let focus_moves = crate::a11y::focus_key_pressed(ui.ctx());
        let focus_moved = std::mem::replace(&mut list.focus_moved, focus_moves);
        let every_row = focus_moves || focus_moved || crate::a11y::screen_reader_on(ui.ctx());
        let kept_rows = [
            list.focus,
            list.focused.take(),
            list.editing.as_ref().map(|e| e.number),
            // Shift+Tab from the window's first control goes to the last one
            // of the frame before, which may be this row's.
            markers.last().map(|m| m.number),
        ];
        // No spring past the end of a log readings are still coming into:
        // the end moves on under it, and the spring's speed carries the log
        // back up rather than to its newest row. A fling stops at the end,
        // which keeps the log there.
        let rubber_band = ui.spacing().scroll.kinetic.rubber_band;
        ui.spacing_mut().scroll.kinetic.rubber_band &= !recording.is_active();
        let output = area.show_viewport(ui, |ui, viewport| {
            let layout = LogLayout::new(ui, &l10n, &labels, &tc);
            ui.spacing_mut().interact_size.y = line;
            ui.spacing_mut().button_padding.y = 0.0;
            let marker_rows = rows.markers.iter().map(|&(row, _)| row);
            let geometry = RowGeometry::new(pitch, marker_rows.clone(), layout.marker.lines);
            let height = geometry.top(rows.len()) - layout.row_spacing;
            // The rows are children placed by rect, which the content's own
            // rect doesn't grow to hold: it is set here, whole, as
            // `scroll_to_focus` checks a focused widget against it.
            ui.set_min_size(egui::vec2(layout.width, height.max(0.0)));
            // The rows at last frame's offset, which this frame is drawn at
            // — clamped, as a jump to the end asks for past it. While
            // following, the last screenful too: `stick_to_bottom` moves down
            // to it only once this frame is drawn. Only a screenful, however
            // many rows came in while the log was hidden.
            let screen = |top: f32| {
                geometry.row_at(top).saturating_sub(1)
                    ..(geometry.row_at(top + viewport.height()) + 2).min(rows.len())
            };
            list.drawn = viewport.min.y;
            let last = (height - viewport.height()).max(0.0);
            let in_view = screen(viewport.min.y.min(last));
            let newest = if list.following { screen(last) } else { 0..0 };
            let marker_rows = marker_rows
                .zip(&markers)
                .filter(|(_, m)| every_row || kept_rows.contains(&Some(m.number)))
                .map(|(row, _)| row);
            // In row order, so Tab goes through the notes in time order.
            let mut drawn: Vec<usize> = in_view.chain(newest).chain(marker_rows).collect();
            drawn.sort_unstable();
            drawn.dedup();
            let origin = ui.max_rect().min;
            for r in drawn {
                let row = rows.row(r);
                let at = match row {
                    Row::Sample(k) | Row::Marked(k, _) => samples[k].measurement.timestamp,
                    Row::Marker(i) => markers[i].at,
                };
                // Its own id, so the ids of the widgets in it don't shift as
                // rows scroll in and out of view: a salt alone would still
                // be mixed with a count of the rows drawn before it.
                let ui = &mut ui.new_child(
                    egui::UiBuilder::new()
                        .scope_id(egui::Id::unique(("log_row", at)))
                        .max_rect(egui::Rect::from_min_size(
                            origin + egui::vec2(0.0, geometry.top(r)),
                            egui::vec2(layout.width, geometry.height(r) - layout.row_spacing),
                        ))
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                let i = match row {
                    Row::Sample(k) => {
                        let s = &samples[k];
                        let at = s.measurement.timestamp;
                        let selected = list.selected == Some(at);
                        let asks = sample_row(ui, &layout, &l10n, s, selected);
                        // A tap while a row's menu is open only closes it.
                        let tapped = asks.tapped && !list.menu_open;
                        if asks.mark || tapped && selected {
                            mark = Some((at, log_line(&l10n, &s.measurement)));
                        } else if tapped || asks.menu_opened {
                            // A long press or a right-click selects the row
                            // too, for the log to hold it still under its
                            // menu.
                            select = Some(at);
                        }
                        menu_open |= asks.menu_open;
                        continue;
                    }
                    Row::Marker(i) | Row::Marked(_, i) => i,
                };
                let m = &mut *markers[i];
                let on_graph = graph.holds(m.at);
                let asks = list.marker_row(ui, &layout, &l10n, m, &labels[i], on_graph);
                if asks.reveal {
                    reveal = Some(m.at);
                }
                if asks.delete {
                    delete = Some(m.number);
                }
            }
            // Tab and Shift+Tab reach every row, drawn or scrolled out of
            // sight, and bring the one they land on into view: into the
            // log's own, which the narrow layout's column can cut short.
            let own = egui::Rect::from_min_size(origin + viewport.min.to_vec2(), viewport.size());
            crate::a11y::scroll_to_focus_nested(ui, own);
        });
        ui.spacing_mut().scroll.kinetic.rubber_band = rubber_band;
        let offset = output.state.clamped_offset().y;
        let end = (output.content_size.y - output.inner_rect.height()).max(0.0);
        // The end before this frame's readings moved it.
        let old_end = std::mem::replace(&mut list.end, end).min(end);
        list.following = offset >= end - 1.0;
        list.view = Some(output.inner_rect);
        // A selection ends at a click anywhere else, as its menu closes, or as
        // its row is marked, where the note's edit takes over its hold.
        let menu_closed = list.menu_open && !menu_open;
        list.menu_open = menu_open;
        if select.is_some() {
            list.selected = select;
        } else if mark.is_some() || menu_closed || ui.input(|i| i.pointer.any_click()) && !menu_open
        {
            list.selected = None;
        }
        if !ui.input(|i| i.pointer.any_down())
            && let Some(at) = list.pressed_at.take()
            && (list.drawn - at).abs() >= pitch
            && !list.resting()
        {
            // The press that ends here was a drag of the log or of its scroll
            // bar: the log stays where that put it.
            list.follow = false;
        }
        // Short of where the end was, the user scrolled it away; short of the
        // new end alone, a reading came in.
        if offset >= old_end - 1.0 {
            list.follow |= list.editing.as_ref().is_none_or(|edit| edit.scrolled);
        } else if !held && !list.resting() {
            list.follow = false;
        }

        if let Some(at) = reveal {
            self.graph.reveal(at);
            // The graph and the visible window's figures were drawn this
            // frame before the view moved: another frame shows them there.
            ui.ctx().request_repaint();
        }
        if let Some(number) = delete {
            self.markers.remove(number);
        }
        if let Some((at, reading)) = mark {
            self.mark_reading(at, reading, true);
        }
    }
}

/// Whether a press on `view`, a finger's or a mouse button's, came down or up
/// this frame. The press holds the log still, so the row it pressed stays
/// under it until it lifts, and where it tapped or clicked: a quick tap comes
/// down and up within one frame. A click must come down and up on the same
/// tag, which a reading arriving in between would move away.
fn pressed_on(ui: &Ui, view: egui::Rect) -> bool {
    ui.input(|i| {
        i.events.iter().any(|e| match e {
            egui::Event::Touch { pos, .. } | egui::Event::PointerButton { pos, .. } => {
                view.contains(*pos)
            }
            _ => false,
        })
    })
}

/// What a marker's row was asked for this frame.
struct MarkerAsks {
    /// Bring the marker into view on the graph.
    reveal: bool,
    delete: bool,
}

impl MarkerList {
    /// The row of marker `m`: its reading, what became of it, and its number,
    /// note and ×, each in the place `MarkerRow::pack` gave it, the same on
    /// every marker's row.
    fn marker_row(
        &mut self,
        ui: &mut Ui,
        layout: &LogLayout,
        l10n: &Localizer,
        m: &mut Marker,
        (reading, tag): &MarkerLabel,
        on_graph: bool,
    ) -> MarkerAsks {
        let shape = layout.marker;
        layout
            .part(ui, (0, 0.0), shape.reading)
            .add(egui::Label::new(RichText::new(reading).font(log_font())).truncate());
        if let (Some(tag), Some((place, tag_width))) = (tag, shape.tag) {
            layout
                .part(ui, place, tag_width)
                .add(egui::Label::new(RichText::new(&**tag).small().color(layout.weak)).truncate());
        }
        let room = layout.width - shape.controls.1;
        let controls = &mut layout.part(ui, shape.controls, room);
        // In this order for Tab.
        let number = number_tag(controls, layout, l10n, m, on_graph);
        let note = note_field(controls, l10n, m, layout.note_width(room));
        let cross = delete_button(controls, layout, l10n, m.number);
        let acted_on_note = self.track_note(ui, &note, m.number, &mut m.note);
        if [&number, &note, &cross].iter().any(|r| r.has_focus()) {
            self.focused = Some(m.number);
        }
        MarkerAsks {
            reveal: number.clicked() || acted_on_note,
            delete: cross.clicked(),
        }
    }

    /// The focus and the edit of marker `number`'s note, whose field gave
    /// `response`: focus it when `focus` names it (Ctrl+N, a flag clicked),
    /// start an edit as it gains the focus, end it as it loses it, and put
    /// the note back on Esc. Called each frame the field is drawn, after it.
    /// Whether to bring the marker into view: acting on a note does.
    fn track_note(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        number: u32,
        note: &mut String,
    ) -> bool {
        if self.focus == Some(number) {
            // Brought into view by the log's `scroll_to_focus_nested`: as it
            // takes the focus, or asked for again while it has it.
            response.request_focus();
            crate::a11y::bring_focus_into_view(ui.ctx());
            // Asked again next frame after a click — a marker's flag, the
            // row's +: egui takes the focus back from a note on a click
            // outside it, the next time it reads the note.
            if !ui.input(|i| i.pointer.any_click()) {
                self.focus = None;
            }
        }
        if response.gained_focus() {
            self.editing = Some(NoteEdit {
                number,
                before: note.clone(),
                revealed: false,
                scrolled: false,
            });
        }
        // Acting on a note brings its marker into view: a click, or the first
        // keystroke of an edit. Tabbing through the list does not, and neither
        // do the keystrokes after — by then the view is the user's, live or
        // not.
        let edit = self.editing.as_mut().filter(|e| e.number == number);
        let reveal =
            response.clicked() || response.changed() && edit.as_ref().is_some_and(|e| !e.revealed);
        if reveal && let Some(edit) = edit {
            edit.revealed = true;
        }
        // Also where the focus went while the log was not drawn, which
        // `lost_focus` does not say.
        if !response.has_focus()
            && let Some(edit) = self.editing.take_if(|e| e.number == number)
            && ui.input(|i| i.key_pressed(Key::Escape))
        {
            *note = edit.before;
        }
        reveal
    }
}

#[cfg(test)]
mod tests;
