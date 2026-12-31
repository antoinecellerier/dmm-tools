//! The log's rows: which there are, where they sit, how wide their parts
//! are, and how a sample's and a marker's are drawn.

use crate::a11y::ResponseA11yExt;
use crate::listbox::{menu, menu_at_pointer};
use crate::markers::{Marker, NOTE_MAX_CHARS};
use crate::recording::{BufferRole, Sample};
use dmm_lib::flags::Flag;
use dmm_lib::measurement::{MeasuredValue, Measurement, aux_summary_line};
use dmm_lib::text::TextKind;
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::{self, RichText, Ui};
use std::borrow::Cow;
use std::collections::VecDeque;
use std::ops::Range;
use std::time::Instant;

/// The note keeps at least this much room on a line it shares: with less,
/// the controls start a line of their own.
const MIN_NOTE_WIDTH: f32 = 120.0;

/// The readings are given more room than they take only while that leaves the
/// note this much, some 35 characters.
const READABLE_NOTE_WIDTH: f32 = 2.0 * MIN_NOTE_WIDTH;

/// The least a note is drawn at, in a panel narrower than the controls.
const SQUEEZED_NOTE_WIDTH: f32 = 40.0;

/// Space between a marker tag's edge and its number.
const TAG_PAD: f32 = 3.0;
/// How far a marker tag's point reaches out towards its reading.
const TAG_TIP: f32 = 5.0;

/// The log's font: monospace, so the time, value and unit columns line up.
pub(super) fn log_font() -> egui::FontId {
    egui::FontId::monospace(11.0)
}

fn log_text_height(ui: &Ui) -> f32 {
    ui.fonts_mut(|f| f.row_height(&log_font()))
}

/// The height of a row, and from one row to the next.
///
/// Every row is one line of the log font tall, a marked one too, so the
/// controls on a marker's row are sized down to it. Under Touch a row is a
/// control's height instead: each row offers its tag.
pub(super) fn log_row(ui: &Ui) -> (f32, f32) {
    let sizing = crate::app::Sizing::of(ui.ctx());
    let text = log_text_height(ui);
    let line = if sizing.touch {
        text.max(sizing.control)
    } else {
        text
    };
    (line, line + ui.spacing().item_spacing.y)
}

/// A reading as a log line shows it after the time: value and unit, flags,
/// then any sub-values — which trail so the value and unit columns stay put
/// for meters that report none. A frame without a main reading has no value
/// for the unit to follow; its sub-values carry their own.
///
/// A marker keeps its reading's line, so a marker without a sample in the log
/// reads like one.
pub(in crate::app) fn log_line(l10n: &Localizer, m: &Measurement) -> String {
    let flags: Vec<Cow<'_, str>> = m.flags.active().filter_map(|f| l10n.flag(f)).collect();
    let flags = if flags.is_empty() {
        String::new()
    } else {
        format!(" [{}]", flags.join(" "))
    };
    let labels: Vec<Cow<'_, str>> = m
        .present_aux()
        .map(|aux| l10n.label(TextKind::Aux, &aux.label))
        .collect();
    let summary = aux_summary_line(m.present_aux().zip(&labels).map(|(aux, label)| {
        (
            label.as_ref(),
            aux.value_str(),
            aux.unit_or(&m.unit),
            aux.elapsed_secs,
        )
    }));
    let aux = if summary.is_empty() {
        String::new()
    } else {
        format!("  {summary}")
    };
    let unit = match m.value {
        MeasuredValue::Absent => "",
        _ => m.unit.as_ref(),
    };
    format!("{val:>10} {unit}{flags}{aux}", val = m.value_display_str())
}

/// One row of the log: a sample, a marker, or a marked sample. Samples by
/// their index in the buffer, markers by theirs in the caller's list.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Row {
    Sample(usize),
    Marker(usize),
    Marked(usize, usize),
}

/// The log's rows in time order: the samples it shows with each marker on
/// its sample's row, and the markers whose sample it doesn't show — placed
/// before Record, or older than the samples shown — in rows of their own.
///
/// Worked out by binary search, so a frame costs the markers, not the
/// samples: a recording can hold half a million.
pub(super) struct LogRows {
    /// The buffer's samples the log shows.
    shown: Range<usize>,
    /// Each marker's row and the sample it sits on, by the marker's index.
    pub(super) markers: Vec<(usize, Option<usize>)>,
    /// The rows of the markers without a sample shown, in order.
    own: Vec<usize>,
}

impl LogRows {
    /// `markers` are the markers' readings, in time order.
    pub(super) fn new(
        samples: &VecDeque<Sample>,
        shown: Range<usize>,
        markers: &[Instant],
    ) -> Self {
        let mut rows = Vec::with_capacity(markers.len());
        let mut own = Vec::new();
        for &at in markers {
            let p = samples.partition_point(|s| s.measurement.timestamp < at);
            // Every earlier own row comes before this marker: they are in
            // time order.
            let row = p.clamp(shown.start, shown.end) - shown.start + own.len();
            if shown.contains(&p) && samples[p].measurement.timestamp == at {
                rows.push((row, Some(p)));
            } else {
                own.push(row);
                rows.push((row, None));
            }
        }
        Self {
            shown,
            markers: rows,
            own,
        }
    }

    pub(super) fn len(&self) -> usize {
        self.shown.len() + self.own.len()
    }

    pub(super) fn row(&self, r: usize) -> Row {
        let n = self.markers.partition_point(|&(row, _)| row < r);
        match self.markers.get(n) {
            Some(&(row, None)) if row == r => Row::Marker(n),
            Some(&(row, Some(k))) if row == r => Row::Marked(k, n),
            _ => Row::Sample(self.shown.start + r - self.own.partition_point(|&row| row < r)),
        }
    }
}

/// Where the log's rows sit: a pitch each, and `lines` of them for the `tall`
/// ones — the markers' rows, where a marker's row takes more than one line.
pub(super) struct RowGeometry {
    pitch: f32,
    tall: Vec<usize>,
    /// The pitches a tall row takes.
    lines: usize,
    /// Where each tall row ends, in pitches.
    ends: Vec<usize>,
}

impl RowGeometry {
    /// `markers` are the markers' rows, each `lines` lines tall.
    pub(super) fn new(pitch: f32, markers: impl Iterator<Item = usize>, lines: usize) -> Self {
        let tall: Vec<usize> = if lines > 1 {
            markers.collect()
        } else {
            Vec::new()
        };
        let ends = tall
            .iter()
            .enumerate()
            .map(|(m, &t)| t + m * (lines - 1) + lines)
            .collect();
        Self {
            pitch,
            tall,
            lines,
            ends,
        }
    }

    pub(super) fn top(&self, r: usize) -> f32 {
        let above = self.tall.partition_point(|&t| t < r);
        (r + above * (self.lines - 1)) as f32 * self.pitch
    }

    pub(super) fn height(&self, r: usize) -> f32 {
        let pitches = if self.tall.binary_search(&r).is_ok() {
            self.lines
        } else {
            1
        };
        pitches as f32 * self.pitch
    }

    /// The row at `y`.
    pub(super) fn row_at(&self, y: f32) -> usize {
        let above = self.ends.partition_point(|&e| e as f32 * self.pitch <= y);
        let r = ((y.max(0.0) / self.pitch) as usize).saturating_sub(above * (self.lines - 1));
        self.tall.get(above).map_or(r, |&tall| r.min(tall))
    }
}

/// What the log's rows are sized and coloured by, this frame.
#[derive(Clone, Copy)]
pub(super) struct LogLayout {
    /// A row's width.
    pub(super) width: f32,
    /// A row's height, and each line of a marker's row: one line of the log
    /// font, or under Touch a control's height.
    pub(super) line: f32,
    /// One line of the log font, which the tags are drawn at.
    pub(super) text: f32,
    /// A marker's number tag, with room for three digits.
    pub(super) number_width: f32,
    /// The × that deletes a marker.
    pub(super) delete_width: f32,
    /// The gap between the items of a row.
    pub(super) spacing: f32,
    /// The gap between rows.
    pub(super) row_spacing: f32,
    /// What a floating scroll bar takes of the rows' right end.
    pub(super) gutter: f32,
    /// Where the parts of a marker's row go, the same on every such row.
    pub(super) marker: MarkerRow,
    /// A marker tag's fill, the graph's flag colour, and the faint `+` tag's
    /// outline.
    pub(super) flag: egui::Color32,
    /// A marker's number on its tag.
    pub(super) flag_text: egui::Color32,
    /// A dropped reading's tag, and a greyed number tag's fill.
    pub(super) weak: egui::Color32,
}

impl LogLayout {
    /// The layout of a log as wide as `ui`, whose markers' rows say `labels`.
    /// Every marker's row is arranged by the widest reading and the widest
    /// tag, so the tags and the controls line up.
    pub(super) fn new(
        ui: &Ui,
        l10n: &Localizer,
        labels: &[MarkerLabel],
        tc: &crate::theme::ThemeColors,
    ) -> Self {
        let (line, _) = log_row(ui);
        let weak = ui.visuals().weak_text_color();
        let egui::Vec2 {
            x: spacing,
            y: row_spacing,
        } = ui.spacing().item_spacing;
        let delete_width = ui.spacing().interact_size.y.max(line);
        // A floating scroll bar is drawn over the rows' right end: the ×
        // stays clear of it.
        let scroll = &ui.spacing().scroll;
        let gutter = if scroll.floating {
            scroll.bar_width + scroll.bar_outer_margin
        } else {
            0.0
        };
        // A tag with room for three digits, so the notes line up.
        let number_width =
            TAG_TIP + 2.0 * TAG_PAD + 3.0 * ui.fonts_mut(|f| f.glyph_width(&log_font(), '0'));
        let width = ui.available_width();
        // The controls with the note at its least: number, note, ×, the
        // gaps between them and the scroll bar's gutter.
        let controls_width = number_width + delete_width + 2.0 * spacing + gutter + MIN_NOTE_WIDTH;
        let (widest, tag_width) = marker_text_widths(ui, labels, weak);
        let others = tag_width.map_or(0.0, |tag| tag + spacing) + spacing + controls_width;
        let spare = width - others - (READABLE_NOTE_WIDTH - MIN_NOTE_WIDTH);
        let reading_width = roomy(widest, usual_reading_width(ui, l10n), spare);
        Self {
            width,
            line,
            text: log_text_height(ui),
            number_width,
            delete_width,
            spacing,
            row_spacing,
            gutter,
            marker: MarkerRow::pack(width, reading_width, tag_width, controls_width, spacing),
            // The graph's flag colours, a pair its contrast test covers.
            flag: tc.graph_marker(),
            flag_text: tc.plot_background(),
            weak,
        }
    }

    /// A ui for one part of a row, `width` wide on the line and at the x
    /// `place` names, its content centred on the line.
    pub(super) fn part(&self, row: &mut Ui, (line, x): (usize, f32), width: f32) -> Ui {
        let pitch = self.line + self.row_spacing;
        let min = row.max_rect().min + egui::vec2(x, line as f32 * pitch);
        row.new_child(
            egui::UiBuilder::new()
                .max_rect(egui::Rect::from_min_size(min, egui::vec2(width, self.line)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        )
    }

    /// The part of `slot` a tag is drawn in: a line of text, centred on it.
    fn text_slot(&self, slot: egui::Rect) -> egui::Rect {
        egui::Rect::from_center_size(slot.center(), egui::vec2(slot.width(), self.text))
    }

    /// The note's width in controls `room` wide: what the number, the ×,
    /// their gaps and the scroll bar's gutter leave.
    pub(super) fn note_width(&self, room: f32) -> f32 {
        (room - self.number_width - self.delete_width - 2.0 * self.spacing - self.gutter)
            .max(SQUEEZED_NOTE_WIDTH)
    }
}

/// Where the parts of a marker's row go: the reading, the tag that says what
/// became of it, and the controls (number, note, ×). Worked out once from
/// the widest reading and tag, so every marker's row has the same shape, and
/// the rows' heights and their drawing both go by it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct MarkerRow {
    /// The lines the row takes.
    pub(super) lines: usize,
    /// The reading's width, at the start of the first line.
    pub(super) reading: f32,
    /// The tag's (line, x) and its width, where a row has one.
    pub(super) tag: Option<((usize, f32), f32)>,
    /// The controls' (line, x); they run to the end of their line.
    pub(super) controls: (usize, f32),
}

impl MarkerRow {
    /// Pack the parts into rows `width` wide, `spacing` apart: each joins the
    /// line of the one before it while that line has room, and starts the
    /// next line otherwise. `controls` is their width with the note at its
    /// least. A part wider than the row is cut to it.
    pub(super) fn pack(
        width: f32,
        reading: f32,
        tag: Option<f32>,
        controls: f32,
        spacing: f32,
    ) -> Self {
        let reading = reading.min(width);
        let (mut line, mut used) = (0, reading);
        let mut place = |part: f32| {
            let x = used + spacing;
            if x + part <= width {
                used = x + part;
                (line, x)
            } else {
                line += 1;
                used = part;
                (line, 0.0)
            }
        };
        let tag = tag.map(|tag| (place(tag), tag.min(width)));
        let controls = place(controls);
        Self {
            lines: line + 1,
            reading,
            tag,
            controls,
        }
    }
}

/// A marker row's text, and what the row says of a reading the graph or the
/// recording has dropped.
pub(super) type MarkerLabel<'a> = (String, Option<Cow<'a, str>>);

/// The label of marker `m`'s row: its wall time then its reading, the
/// sample's line when the log shows it, otherwise the line the marker kept.
pub(super) fn marker_row_label<'a>(
    l10n: &'a Localizer,
    m: &Marker,
    sample: Option<&Measurement>,
    graph: &crate::graph::Graph,
    recording: &crate::recording::Recording,
) -> MarkerLabel<'a> {
    let reading = match sample {
        Some(measurement) => log_line(l10n, measurement),
        None => m.reading.clone(),
    };
    let tag = if !graph.holds(m.at) {
        Some(tr!(l10n, "markers-off-graph"))
    } else if recording.role() == BufferRole::Recording && !recording.in_recording(m.at) {
        Some(tr!(l10n, "markers-off-recording"))
    } else {
        None
    };
    (
        format!(
            "{}  {reading}",
            dmm_shared::wall_time::local(m.wall_time).strftime("%H:%M:%S%.3f")
        ),
        tag,
    )
}

/// The widest of the marker rows' readings, and the widest of their tags
/// where any row has one.
fn marker_text_widths(ui: &Ui, labels: &[MarkerLabel], weak: egui::Color32) -> (f32, Option<f32>) {
    let small = egui::TextStyle::Small.resolve(ui.style());
    ui.fonts_mut(|f| {
        let mut width = |text: &str, font: &egui::FontId| {
            f.layout_no_wrap(text.to_string(), font.clone(), weak)
                .size()
                .x
        };
        let (mut reading, mut widest_tag) = (0.0_f32, None::<f32>);
        for (text, tag) in labels {
            reading = reading.max(width(text, &log_font()));
            if let Some(tag) = tag {
                widest_tag = Some(widest_tag.unwrap_or(0.0).max(width(tag, &small)));
            }
        }
        (reading, widest_tag)
    })
}

/// How wide a marker's reading is with a prefixed unit and the flags most
/// meters send.
fn usual_reading_width(ui: &Ui, l10n: &Localizer) -> f32 {
    let flags = [Flag::Hold, Flag::AutoRange].map(|f| l10n.flag(f).unwrap_or_default());
    let usual = format!("00:00:00.000  {:>10} mV [{}]", "0", flags.join(" "));
    ui.fonts_mut(|f| {
        f.layout_no_wrap(usual, log_font(), egui::Color32::PLACEHOLDER)
            .size()
            .x
    })
}

/// The room the readings get, the `widest` of which is that wide: the `usual`
/// width as far as `most` allows, so that a reading marked with HOLD on moves
/// no note.
fn roomy(widest: f32, usual: f32, most: f32) -> f32 {
    widest.max(usual.min(most))
}

/// What a sample's row was asked for this frame.
#[derive(Default)]
pub(super) struct RowAsks {
    /// A finger tapped the row, its tag aside: the first tap selects it, the
    /// next marks it.
    pub(super) tapped: bool,
    /// Its tag, or its menu's entry, was pressed: mark it.
    pub(super) mark: bool,
    /// Its menu is open, from a long press or a right-click.
    pub(super) menu_open: bool,
    /// Its menu opened this frame.
    pub(super) menu_opened: bool,
}

/// A sample's row: its line, and a faint tag where a marker's would be that
/// marks it, shown while the pointer is on the row, while a finger's tap
/// has `selected` it, or on every row under Touch. A long press or a
/// right-click opens a menu that marks it.
pub(super) fn sample_row(
    ui: &mut Ui,
    layout: &LogLayout,
    l10n: &Localizer,
    s: &Sample,
    selected: bool,
) -> RowAsks {
    let time = dmm_shared::wall_time::local(s.wall_time).strftime("%H:%M:%S%.3f");
    let row_rect = ui.max_rect();
    // Over the row's share of the gaps too, so the tag doesn't flicker off
    // between rows, and a tap there still lands on a row.
    let pitch_rect = row_rect.expand2(egui::vec2(0.0, layout.row_spacing / 2.0));
    if selected {
        ui.painter()
            .rect_filled(pitch_rect, 0.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    // Under the line's text, which takes its own taps: a tap past the text
    // lands here.
    let tap = ui.interact(pitch_rect, ui.scope_id().with("tap"), egui::Sense::CLICK);
    crate::a11y::hide_from_screen_readers(ui, tap.id);
    // One line, cut short of the tag it may offer: a wrapped line would run
    // into the row below.
    ui.set_max_width((row_rect.width() - layout.number_width - layout.spacing).max(0.0));
    // Level with the controls of a Touch row, which is taller than its text.
    ui.add_space((layout.line - layout.text).max(0.0) / 2.0);
    let label = ui.add(
        egui::Label::new(
            RichText::new(format!("{time}  {}", log_line(l10n, &s.measurement))).font(log_font()),
        )
        .truncate(),
    );
    let row = tap.union(label.clone());
    let mut asks = RowAsks {
        // A finger's: a mouse's click on the line is the text's, to select
        // it, and the hover shows the tag.
        tapped: (tap.clicked() || label.clicked())
            && ui.input(|i| {
                i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Touch { .. }))
            }),
        ..RowAsks::default()
    };
    asks.mark = row_menu(l10n, &time.to_string(), &row, &mut asks);
    // Under Touch every row shows the tag: a finger has no hover to bring it
    // up.
    if !crate::app::Sizing::of(ui.ctx()).touch && !selected && !ui.rect_contains_pointer(pitch_rect)
    {
        return asks;
    }
    // Where the markers' numbers are, when those are on the reading's line.
    let numbers = match layout.marker.controls {
        (0, x) => x,
        _ => 0.0,
    };
    let x = (label.rect.width() + layout.spacing)
        .max(numbers)
        .min(row_rect.width() - layout.number_width);
    let slot = egui::Rect::from_min_size(
        row_rect.min + egui::vec2(x, 0.0),
        egui::vec2(layout.number_width, layout.line),
    );
    let plus = ui
        .painter()
        .layout_no_wrap("+".into(), log_font(), layout.flag);
    let (body, tip) = tag_shape(layout.text_slot(slot), plus.size().x);
    let add = tr!(l10n, "markers-add", time = time.to_string());
    let response = ui
        .interact(
            tag_hit_rect(body, tip, slot),
            egui::Id::unique(("marker_add", s.measurement.timestamp)),
            egui::Sense::CLICK,
        )
        .on_hover_text(add.as_ref())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, add.as_ref()));
    let stroke = egui::Stroke::new(if response.hovered() { 1.5 } else { 1.0 }, layout.flag);
    ui.painter().add(egui::Shape::closed_line(
        vec![
            tip,
            body.left_top(),
            body.right_top(),
            body.right_bottom(),
            body.left_bottom(),
        ],
        stroke,
    ));
    ui.painter()
        .galley(body.center() - plus.size() / 2.0, plus, layout.flag);
    asks.mark |= response.clicked();
    asks
}

/// The menu a long press or a right-click on a sample's `row`, taken at
/// `time`, opens, with the one entry that marks it. Whether that entry was
/// picked; `asks` says whether the menu is open after this frame, and
/// whether it opened in it.
fn row_menu(l10n: &Localizer, time: &str, row: &egui::Response, asks: &mut RowAsks) -> bool {
    let id = row.id.with("menu");
    let is_open = || egui::Popup::is_id_open(&row.ctx, id);
    let was_open = is_open();
    // A right-click or a long press opens it, a click on the row closes it.
    let open = row.secondary_clicked().then_some(true);
    let open = open.or(row.clicked().then_some(false));
    let picked = menu(menu_at_pointer(row, id, open), None, |ui| {
        let mark = ui.button(tr!(l10n, "markers-row-mark")).a11y_label(&tr!(
            l10n,
            "markers-row-mark.a11y",
            time = time
        ));
        vec![(mark, ())]
    });
    asks.menu_open = is_open();
    asks.menu_opened = !was_open && asks.menu_open;
    picked.is_some()
}

/// Marker `m`'s number tag: a button, so Tab stops on it, that brings the
/// marker into view, where tabbing past it moves nothing. Drawn as the
/// graph's flag, pointing at its reading, and greyed once the graph has
/// dropped the reading (`on_graph`), with nowhere left to show it.
pub(super) fn number_tag(
    ui: &mut Ui,
    layout: &LogLayout,
    l10n: &Localizer,
    m: &Marker,
    on_graph: bool,
) -> egui::Response {
    let (number, at) = (m.number, m.at);
    let show = tr!(l10n, "markers-show", number = number);
    let tag = |ui: &mut Ui| {
        let (slot, _) = ui.allocate_exact_size(
            egui::vec2(layout.number_width, layout.line),
            egui::Sense::hover(),
        );
        let fill = if ui.is_enabled() {
            layout.flag
        } else {
            layout.weak
        };
        let galley = ui
            .painter()
            .layout_no_wrap(number.to_string(), log_font(), layout.flag_text);
        let (body, tip) = tag_shape(layout.text_slot(slot), galley.size().x);
        let response = ui.interact(
            tag_hit_rect(body, tip, slot),
            egui::Id::unique(("marker_tag", at)),
            egui::Sense::click(),
        );
        let painter = ui.painter();
        painter.add(egui::Shape::convex_polygon(
            vec![body.left_top(), tip, body.left_bottom()],
            fill,
            egui::Stroke::NONE,
        ));
        painter.rect_filled(
            body,
            egui::CornerRadius {
                nw: 0,
                ne: 3,
                sw: 0,
                se: 3,
            },
            fill,
        );
        painter.galley(
            body.center() - galley.size() / 2.0,
            galley,
            layout.flag_text,
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), show.as_ref())
        });
        response
    };
    let button = ui
        .add_enabled(on_graph, tag)
        .on_hover_text(show.as_ref())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_disabled_hover_text(tr!(l10n, "markers-show.hover-disabled", number = number).as_ref())
        .a11y_label(&show);
    crate::a11y::paint_focus_ring(ui, &button);
    button
}

/// Where a marker's tag goes in `slot`: the graph's flag turned to point
/// left at its reading, right-aligned and as wide as a label `label_width`
/// wide needs. Its body, and the tip of its point.
fn tag_shape(slot: egui::Rect, label_width: f32) -> (egui::Rect, egui::Pos2) {
    let body = egui::Rect::from_min_max(
        egui::pos2(slot.right() - label_width - 2.0 * TAG_PAD, slot.top()),
        slot.right_bottom(),
    );
    (body, egui::pos2(body.left() - TAG_TIP, body.center().y))
}

/// Where a tag in `body`, with its point at `tip`, takes a click: the body
/// and the point's reach, over the whole height of its `slot` — a line of
/// text, or under Touch the taller row the tag is centred on.
fn tag_hit_rect(body: egui::Rect, tip: egui::Pos2, slot: egui::Rect) -> egui::Rect {
    egui::Rect::from_min_max(
        egui::pos2(tip.x, slot.top()),
        egui::pos2(body.right(), slot.bottom()),
    )
}

/// Marker `number`'s ×, which deletes it.
pub(super) fn delete_button(
    ui: &mut Ui,
    layout: &LogLayout,
    l10n: &Localizer,
    number: u32,
) -> egui::Response {
    let label = tr!(l10n, "markers-delete", number = number);
    ui.add_sized(
        [layout.delete_width, layout.line],
        egui::Button::new(RichText::new("\u{00D7}").font(log_font())),
    )
    .on_hover_text(label.as_ref())
    .a11y_label(&label)
}

/// Marker `m`'s note, `width` wide.
pub(super) fn note_field(
    ui: &mut Ui,
    l10n: &Localizer,
    m: &mut Marker,
    width: f32,
) -> egui::Response {
    let number = m.number;
    // Keyed by the reading, not the number: numbers start over once the list
    // empties, and a new marker must not inherit an old note's undo history.
    let id = egui::Id::unique(("marker_note", m.at));
    ui.add(
        egui::TextEdit::singleline(&mut m.note)
            .id(id)
            .hint_text(RichText::new(tr!(l10n, "markers-note")).font(log_font()))
            .font(log_font())
            .margin(egui::Margin::symmetric(4, 0))
            // Centred on a Touch row, which is taller than its text; egui
            // puts a text field's text at the top.
            .align(egui::Align2::LEFT_CENTER)
            .char_limit(NOTE_MAX_CHARS)
            .desired_width(width),
    )
    .a11y_label(&tr!(l10n, "markers-note.a11y", number = number))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::secs;
    use dmm_lib::flags::StatusFlags;

    /// The log and the CSV must never disagree about an overload or an NCV
    /// level: the export has always written the word, so the log line has to
    /// as well, even when the protocol left digits in `display_raw`.
    #[test]
    fn the_log_line_names_an_overload_and_an_ncv_level() {
        let mut m = Measurement::test_fixture(MeasuredValue::Overload, "V", StatusFlags::default());
        m.display_raw = Some("      0".into());
        assert_eq!(log_line(&crate::l10n::english(), &m).trim(), "OL V");
        assert_eq!(m.value_export_str(), "OL");
        m.value = MeasuredValue::NcvLevel(2);
        assert!(
            log_line(&crate::l10n::english(), &m)
                .trim()
                .starts_with("NCV:2"),
            "{}",
            log_line(&crate::l10n::english(), &m)
        );
        assert_eq!(m.value_export_str(), "NCV:2");
    }

    /// Samples at `seconds` after `t0`.
    fn samples_at(t0: Instant, seconds: impl Iterator<Item = u64>) -> VecDeque<Sample> {
        seconds
            .map(|i| {
                let mut m = Measurement::test_fixture(
                    MeasuredValue::Normal(1.0),
                    "V",
                    StatusFlags::default(),
                );
                m.timestamp = secs(t0, i);
                Sample::from_measurement(&m, 0)
            })
            .collect()
    }

    /// Every row of `rows`, as `s<seconds>` for a sample, `m<index>` for a
    /// marker, and both for a marked sample.
    fn row_names(rows: &LogRows, samples: &VecDeque<Sample>, t0: Instant) -> Vec<String> {
        let at = |k: usize| (samples[k].measurement.timestamp - t0).as_secs();
        (0..rows.len())
            .map(|r| match rows.row(r) {
                Row::Sample(k) => format!("s{}", at(k)),
                Row::Marker(i) => format!("m{i}"),
                Row::Marked(k, i) => format!("s{}m{i}", at(k)),
            })
            .collect()
    }

    #[test]
    fn a_usual_reading_moves_no_note() {
        assert_eq!(roomy(150.0, 200.0, 400.0), 200.0);
        assert_eq!(roomy(200.0, 200.0, 400.0), 200.0);
        assert_eq!(roomy(150.0, 200.0, 180.0), 180.0, "as the note allows");
        assert_eq!(roomy(150.0, 200.0, 90.0), 150.0, "the note is short");
        assert_eq!(roomy(260.0, 200.0, 180.0), 260.0, "a longer one is whole");
    }

    /// Each marker lands at its reading: on a shown sample's row, or in time
    /// order among them when the log doesn't show its sample.
    #[test]
    fn markers_sit_among_the_samples_in_time_order() {
        let t0 = Instant::now();
        let samples = samples_at(t0, 1..=3);
        let markers = [t0, secs(t0, 2), secs(t0, 9)];
        let rows = LogRows::new(&samples, 0..3, &markers);
        assert_eq!(
            row_names(&rows, &samples, t0),
            ["m0", "s1", "s2m1", "s3", "m2"]
        );
    }

    /// A marker on a sample the log doesn't show, older than its first,
    /// gets a row of its own at the top; with no samples shown, the
    /// markers are the log.
    #[test]
    fn a_marker_before_the_samples_shown_gets_its_own_row() {
        let t0 = Instant::now();
        let samples = samples_at(t0, 1..=4);
        let markers = [secs(t0, 1), secs(t0, 3)];
        let rows = LogRows::new(&samples, 2..4, &markers);
        assert_eq!(row_names(&rows, &samples, t0), ["m0", "s3m1", "s4"]);

        let rows = LogRows::new(&samples, 0..0, &markers);
        assert_eq!(row_names(&rows, &samples, t0), ["m0", "m1"]);
    }

    /// Tall rows push the rows under them down, and a position inside one
    /// finds it.
    #[test]
    fn tall_rows_take_their_lines() {
        let geometry = RowGeometry::new(10.0, [1, 3].into_iter(), 2);
        let tops: Vec<f32> = (0..5).map(|r| geometry.top(r)).collect();
        assert_eq!(tops, [0.0, 10.0, 30.0, 40.0, 60.0]);
        for (y, row) in [
            (0.0, 0),
            (9.0, 0),
            (10.0, 1),
            (29.0, 1),
            (30.0, 2),
            (45.0, 3),
            (59.0, 3),
            (60.0, 4),
        ] {
            assert_eq!(geometry.row_at(y), row, "at {y}");
        }
        assert_eq!(geometry.height(3), 20.0);
        assert_eq!(geometry.height(4), 10.0);

        let three = RowGeometry::new(10.0, [1, 3].into_iter(), 3);
        let tops: Vec<f32> = (0..5).map(|r| three.top(r)).collect();
        assert_eq!(tops, [0.0, 10.0, 40.0, 50.0, 80.0]);
        for (y, row) in [(39.0, 1), (40.0, 2), (50.0, 3), (79.0, 3), (80.0, 4)] {
            assert_eq!(three.row_at(y), row, "at {y}");
        }
        assert_eq!(three.height(1), 30.0);

        let flat = RowGeometry::new(10.0, [1, 3].into_iter(), 1);
        assert_eq!(flat.top(4), 40.0);
        assert_eq!(flat.height(3), 10.0);
        assert_eq!(flat.row_at(35.0), 3);
    }

    /// A reading 200 points wide, a tag 100 and controls 180 at their least,
    /// 8 apart: each part joins the line before it while that line has room.
    #[test]
    fn a_marker_rows_parts_fill_each_line_in_order() {
        let row = |width, tag| MarkerRow::pack(width, 200.0, tag, 180.0, 8.0);
        let tagged = |width| row(width, Some(100.0));
        assert_eq!(
            tagged(496.0),
            MarkerRow {
                lines: 1,
                reading: 200.0,
                tag: Some(((0, 208.0), 100.0)),
                controls: (0, 316.0),
            },
            "an exact fit on one line"
        );
        assert_eq!(
            tagged(495.0),
            MarkerRow {
                lines: 2,
                reading: 200.0,
                tag: Some(((0, 208.0), 100.0)),
                controls: (1, 0.0),
            },
            "the controls start a line"
        );
        assert_eq!(
            tagged(307.0),
            MarkerRow {
                lines: 2,
                reading: 200.0,
                tag: Some(((1, 0.0), 100.0)),
                controls: (1, 108.0),
            },
            "the tag starts a line, and the controls join it"
        );
        assert_eq!(
            tagged(287.0),
            MarkerRow {
                lines: 3,
                reading: 200.0,
                tag: Some(((1, 0.0), 100.0)),
                controls: (2, 0.0),
            },
            "a line each"
        );
        assert_eq!(
            tagged(150.0),
            MarkerRow {
                lines: 3,
                reading: 150.0,
                tag: Some(((1, 0.0), 100.0)),
                controls: (2, 0.0),
            },
            "only a reading wider than the row is cut"
        );
        // No row has a tag: the controls take its place.
        assert_eq!(row(388.0, None).controls, (0, 208.0));
        assert_eq!(row(387.0, None).controls, (1, 0.0));
        assert_eq!(row(387.0, None).lines, 2);
    }
}
