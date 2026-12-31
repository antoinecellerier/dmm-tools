//! The recording's log in the Recording panel: the samples with each marker
//! at its reading, scrolling with the newest one, and the note written in a
//! marker's row. Marking a reading is [`super::marking`]'s.

mod rows;

use super::App;
use super::toast::Toast;
use crate::markers::Marker;
use dmm_shared::tr;
use eframe::egui::{self, Key, RichText, Ui};
use std::borrow::Cow;
use std::time::Instant;

pub(super) use rows::log_line;
use rows::{
    LogLayout, LogRows, MIN_NOTE_WIDTH, MarkerRow, READABLE_NOTE_WIDTH, Row, RowGeometry, RowMenu,
    TAG_PAD, TAG_TIP, delete_button, log_font, log_row, log_text_height, marker_row_label,
    marker_text_widths, note_field, number_tag, roomy, sample_row, usual_reading_width,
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
    /// Whether the log was scrolled to its newest row last frame.
    following: bool,
    /// Whether it was, the last frame no pointer was down: a finger's press
    /// on the log starts a drag of it, which stops it following before the
    /// press turns out to be a tap.
    rest_following: bool,
    /// Scroll the log back to its newest row, from the next frame until it
    /// is there.
    pub(super) refollow: bool,
    /// The log's offset at its end, last frame.
    end: f32,
    /// The sample row a finger tapped, or a long press or a right-click
    /// opened the menu of: it keeps its tag, and the log holds still under
    /// it.
    selected: Option<Instant>,
    /// Whether the log was following its newest row when the selection
    /// began: it follows again once the selection, or the note it leads to,
    /// ends.
    held: Option<bool>,
    /// The menu of the selected row.
    row_menu: RowMenu,
    /// Whether that menu was open last frame.
    menu_open: bool,
    /// Where the log was on screen last frame: a press on it holds it still.
    view: Option<egui::Rect>,
    /// The offset last frame's rows were drawn at, and whether a press held
    /// the log then.
    drawn: (f32, bool),
    /// The offset the press holding the log holds it at.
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

    /// Select the sample row taken at `at`, holding the log still. A
    /// return to the newest row still owed, a note's that just ended, waits
    /// for the selection's end.
    fn select(&mut self, at: Instant) {
        if self.selected.is_none() {
            self.held = Some(self.rest_following || std::mem::take(&mut self.refollow));
        }
        self.selected = Some(at);
    }

    /// End the selection, and follow again if the log was following.
    fn deselect(&mut self) {
        if self.selected.take().is_some() {
            self.refollow |= self.held.take().unwrap_or(false);
        }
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
    /// Whether the log was following its newest row when editing began. The
    /// log holds still while a note is edited; once the edit ends, it
    /// follows again.
    pub(super) following: bool,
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
    /// Only the rows in view are drawn, and every marker's, wherever it is:
    /// Tab reaches each note, and brings it into view.
    ///
    /// A marker's number, note and `×` sit in a column of their own at the
    /// right, so they line up whatever the reading's line says.
    pub(super) fn show_log(&mut self, ui: &mut Ui) {
        let text = log_text_height(ui);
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
            self.marker_list.deselect();
        }

        let delete_width = ui.spacing().interact_size.y.max(line);
        let weak = ui.visuals().weak_text_color();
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
        // The graph's flag colours, a pair its contrast test covers.
        let (flag, flag_text) = (tc.graph_marker(), tc.plot_background());
        let recording = &self.capture.recording;
        let graph = &self.graph;
        let list = &mut self.marker_list;
        let mut markers: Vec<&mut Marker> = self.markers.iter_mut().collect();
        let times: Vec<Instant> = markers.iter().map(|m| m.at).collect();
        let rows = LogRows::new(samples, first..recorded.end, &times);
        // By marker index, as the rows name them.
        let labels: Vec<(String, Option<Cow<str>>)> = rows
            .markers
            .iter()
            .enumerate()
            .map(|(i, &(_, sample))| {
                let sample = sample.map(|k| &samples[k].measurement);
                marker_row_label(&l10n, markers[i], sample, graph, recording)
            })
            .collect();
        // The widest reading and the widest tag: every marker's row is
        // arranged by them, so the tags and the controls line up.
        let (reading_width, tag_width) = marker_text_widths(ui, &labels, weak);
        let usual_width = usual_reading_width(ui, &l10n);
        let spacing = ui.spacing().item_spacing.x;
        // A floating scroll bar is drawn over the rows' right end: the ×
        // stays clear of it.
        let scroll = &ui.spacing().scroll;
        let gutter = if scroll.floating {
            scroll.bar_width + scroll.bar_outer_margin
        } else {
            0.0
        };
        let mut reveal = None;
        let mut delete = None;
        let mut mark = None;
        let mut select = None;
        let mut menu_open = false;

        // A press on the log, a finger's or a mouse button's, holds it
        // still, so the row it pressed stays under it until it lifts, and
        // where it tapped or clicked: a quick tap comes down and up within
        // one frame. A click must come down and up on the same tag, which a
        // reading arriving in between would move away.
        let on_log = |p: egui::Pos2| list.view.is_some_and(|view| view.contains(p));
        let pressed = ui.input(|i| {
            i.pointer.any_down() && i.pointer.press_origin().is_some_and(on_log)
                || i.events.iter().any(|e| match e {
                    egui::Event::Touch { pos, .. } | egui::Event::PointerButton { pos, .. } => {
                        on_log(*pos)
                    }
                    _ => false,
                })
        });
        // What holds the log still: a note being edited, a selected row, a
        // press.
        let held = list.editing.is_some() || list.selected.is_some() || pressed;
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
        let mut refollowing = None;
        if pressed && !list.drawn.1 {
            // Where the rows were drawn, under the press as it came down:
            // following, the log has moved on since to a reading that
            // frame took.
            area = area.vertical_scroll_offset(list.drawn.0);
            list.pressed_at = Some(list.drawn.0);
        } else if list.refollow && !held {
            // Last frame's end, where `stick_to_bottom` takes over again once
            // a frame brings no new row. Not past it: egui springs an offset
            // past the end back over the next seconds, and the spring's
            // speed later carries the log off its end.
            area = area.vertical_scroll_offset(list.end);
            refollowing = Some(list.end);
        }
        // No spring past the end of a log readings are still coming into:
        // the end moves on under it, and the spring's speed carries the log
        // back up rather than to its newest row. A fling stops at the end,
        // which keeps the log there.
        let rubber_band = ui.spacing().scroll.kinetic.rubber_band;
        ui.spacing_mut().scroll.kinetic.rubber_band &= !recording.is_active();
        let output = area.show_viewport(ui, |ui, viewport| {
            ui.spacing_mut().interact_size.y = line;
            ui.spacing_mut().button_padding.y = 0.0;
            // A tag with room for three digits, so the notes line up.
            let number_width =
                TAG_TIP + 2.0 * TAG_PAD + 3.0 * ui.fonts_mut(|f| f.glyph_width(&log_font(), '0'));
            let width = ui.available_width();
            // The controls with the note at its least: number, note, ×, the
            // gaps between them and the scroll bar's gutter.
            let controls_width =
                number_width + delete_width + 2.0 * spacing + gutter + MIN_NOTE_WIDTH;
            let others = tag_width.map_or(0.0, |tag| tag + spacing) + spacing + controls_width;
            let spare = width - others - (READABLE_NOTE_WIDTH - MIN_NOTE_WIDTH);
            let reading_width = roomy(reading_width, usual_width, spare);
            let layout = LogLayout {
                line,
                text,
                number_width,
                delete_width,
                spacing,
                row_spacing: ui.spacing().item_spacing.y,
                gutter,
                marker: MarkerRow::pack(width, reading_width, tag_width, controls_width, spacing),
                flag,
                flag_text,
                weak,
            };
            let marker_rows = rows.markers.iter().map(|&(row, _)| row);
            let geometry = RowGeometry::new(pitch, marker_rows.clone(), layout.marker.lines);
            let height = geometry.top(rows.len()) - layout.row_spacing;
            // The rows are children placed by rect, which the content's own
            // rect doesn't grow to hold: it is set here, whole, as
            // `scroll_to_focus` checks a focused widget against it.
            ui.set_min_size(egui::vec2(width, height.max(0.0)));
            // The rows at last frame's offset, which this frame is drawn at
            // — clamped, as a jump to the end asks for past it. While
            // following, the last screenful too: `stick_to_bottom` moves down
            // to it only once this frame is drawn. Only a screenful, however
            // many rows came in while the log was hidden.
            let screen = |top: f32| {
                geometry.row_at(top).saturating_sub(1)
                    ..(geometry.row_at(top + viewport.height()) + 2).min(rows.len())
            };
            list.drawn = (viewport.min.y, pressed);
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
                            egui::vec2(width, geometry.height(r) - layout.row_spacing),
                        ))
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                let i = match row {
                    Row::Sample(k) => {
                        let s = &samples[k];
                        let at = s.measurement.timestamp;
                        let selected = list.selected == Some(at);
                        let asks = sample_row(ui, &layout, &l10n, s, selected, &mut list.row_menu);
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
                let number = m.number;
                let at = m.at;
                let on_graph = graph.holds(at);
                let (text, tag) = &labels[i];
                // number, note, ×, in that order for Tab.
                let mut controls = |ui: &mut Ui, note_width: f32| {
                    let tag = number_tag(ui, &layout, &l10n, m, on_graph);
                    if tag.clicked() {
                        reveal = Some(at);
                    }
                    let note = note_field(ui, &l10n, m, note_width);
                    let cross = delete_button(ui, &layout, &l10n, number);
                    if cross.clicked() {
                        delete = Some(number);
                    }
                    [tag, note, cross]
                };
                // Each part in the place `MarkerRow::pack` gave it, the same
                // on every marker's row.
                let shape = layout.marker;
                layout
                    .part(ui, (0, 0.0), shape.reading)
                    .add(egui::Label::new(RichText::new(text).font(log_font())).truncate());
                if let (Some(tag), Some((place, tag_width))) = (tag, shape.tag) {
                    layout.part(ui, place, tag_width).add(
                        egui::Label::new(RichText::new(&**tag).small().color(weak)).truncate(),
                    );
                }
                let (_, x) = shape.controls;
                let responses = controls(
                    &mut layout.part(ui, shape.controls, width - x),
                    layout.note_width(width - x),
                );
                if list.track_note(ui, &responses[1], number, &mut m.note) {
                    reveal = Some(at);
                }
                if responses.iter().any(egui::Response::has_focus) {
                    list.focused = Some(number);
                }
            }
            // Tab and Shift+Tab reach every row, drawn or scrolled out of
            // sight, and bring the one they land on into view: into the
            // log's own, which the narrow layout's column can cut short.
            let own = egui::Rect::from_min_size(origin + viewport.min.to_vec2(), viewport.size());
            crate::a11y::scroll_to_focus_nested(ui, own);
        });
        ui.spacing_mut().scroll.kinetic.rubber_band = rubber_band;
        list.following = output.state.clamped_offset().y + output.inner_rect.height()
            >= output.content_size.y - 1.0;
        list.end = (output.content_size.y - output.inner_rect.height()).max(0.0);
        list.view = Some(output.inner_rect);
        // Until the log is there, or the user scrolls it away from where the
        // refollow put it.
        let scrolled_away =
            refollowing.is_some_and(|end| output.state.clamped_offset().y < end - 1.0);
        if !held {
            list.refollow &= !list.following && !scrolled_away;
        }
        // A selection ends at a click anywhere else, as its menu closes, or as
        // its row is marked, where the note's edit takes over its hold.
        let menu_closed = list.menu_open && !menu_open;
        list.menu_open = menu_open;
        if let Some(at) = select {
            list.select(at);
        } else if mark.is_some() {
            list.selected = None;
        } else if menu_closed || ui.input(|i| i.pointer.any_click()) && !menu_open {
            list.deselect();
        }
        // A press on the log that started no selection, mark or note gives
        // back the hold it took as it lifts, a click or not, unless it moved
        // the log: a drag of it or of its scroll bar.
        let still = list
            .pressed_at
            .is_some_and(|at| (list.drawn.0 - at).abs() < pitch);
        if list.pressed_at.is_some() && !still {
            // The log is where the user put it, whatever return to its
            // newest row was owed.
            list.refollow = false;
        }
        if still
            && ui.input(|i| i.pointer.any_released())
            && list.selected.is_none()
            && mark.is_none()
            && list.focus.is_none()
            && list.editing.is_none()
        {
            list.refollow |= list.rest_following;
        }
        if !pressed {
            list.pressed_at = None;
        }
        if mark.is_none()
            && list.selected.is_none()
            && list.focus.is_none()
            && list.editing.is_none()
        {
            // A mark that opened no note leaves no hold for a later one.
            list.held = None;
        }
        if ui.input(|i| !i.pointer.any_down() && !i.pointer.any_released()) {
            list.rest_following = list.following;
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

impl MarkerList {
    /// The focus and the edit of marker `number`'s note, whose field gave
    /// `response`: focus it when `focus` names it (Ctrl+N, a flag clicked),
    /// start an edit as it gains the focus, put the note back on Esc and
    /// follow the log again as the edit ends. Called each frame the field is
    /// drawn, after it. Whether to bring the marker into view: acting on a
    /// note does.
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
                // A return to the newest row still owed waits for its end.
                following: self.held.take().unwrap_or(self.rest_following)
                    || std::mem::take(&mut self.refollow),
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
        if response.lost_focus()
            && let Some(edit) = self.editing.take_if(|e| e.number == number)
        {
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                *note = edit.before;
            }
            self.refollow |= edit.following;
        }
        reveal
    }
}

#[cfg(test)]
mod tests;
