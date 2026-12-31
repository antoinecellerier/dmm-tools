//! The plot's right-click menu: what can be done at the point clicked —
//! mark or copy its reading, draw a reference line or set an alarm limit at
//! its height, put a cursor on it — and the removal of what lies under the
//! pointer, its line or its label: a marker, a cursor, a reference line, a
//! limit, the mean.

use dmm_lib::transform::PrefixRatio;
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::{self, Ui};
use egui_plot::{PlotPoint, PlotTransform};
use std::time::Instant;

use super::cursors::{Cursor, MeasureCursors};
use super::labels::OverlayLabelData;
use super::time::format_pointer_time;
use super::{Graph, LimitSide};
use crate::a11y::ResponseA11yExt;
use crate::markers::Marker;

/// How far the focus ring reaches past an entry: see
/// [`crate::a11y::paint_focus_ring`].
const FOCUS_RING_REACH: f32 = 4.0;

/// How near the pointer, in screen pixels, a line must pass for the menu to
/// offer its removal. A line's label offers it too, wherever it was put.
const NEAR_PX: f32 = 6.0;

/// How far a label reaches past its text: the halo around its letters.
const LABEL_REACH_PX: f32 = 1.0;

/// What a label painted on the plot labels, which the menu opened on it
/// removes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum LabelTarget {
    Mean,
    /// The reference line at that value.
    Ref(f64),
    Limit(LimitSide),
    /// That cursor's readout.
    Cursor(Cursor),
}

/// The plot's right-click menu. One plot, so one id, known before the plot
/// is drawn.
pub(super) fn plot_menu_id() -> egui::Id {
    egui::Id::unique("main_plot_menu")
}

/// The digits the meter showed for its reading taken at an instant, of the
/// sub-value of that label or of the main reading on `None`; `None` where
/// the app no longer holds the reading. The app's, which keeps the readings
/// in full: the graph keeps only their values.
pub(crate) type ReadingDigits<'a> = &'a dyn Fn(Instant, Option<&str>) -> Option<String>;

/// The reading the menu's entries act on, and how they name it.
#[derive(Debug, Clone, PartialEq)]
struct MenuReading {
    at: Instant,
    /// Its value on the trace.
    value: f64,
    /// Its time on the plot, as the crosshair writes it. A name for the
    /// reading only: a marker or cursor goes on `at`, exactly.
    time: String,
    /// What "Copy" puts on the clipboard: the meter's digits, else the
    /// trace's value to five significant digits in a prefix that fits it,
    /// as the statistics write a figure, followed by its unit: a point read
    /// before an auto-range step is in the plotted unit now, a thousand
    /// times the number it showed. A level keeps the crosshair's digits.
    digits: String,
}

/// What the plot's right-click menu was opened on, fixed as it opens: by
/// the time an entry is picked the pointer is on the menu, and a live view
/// has moved.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct MenuPoint {
    /// The reading nearest the right-click among those in view: what the
    /// menu marks, copies and puts a cursor on.
    reading: Option<MenuReading>,
    /// The height right-clicked, in the plotted unit, rounded to what a
    /// pixel tells apart: where "Add reference line" draws.
    y: f64,
    /// The reference line under the pointer.
    ref_line: Option<f64>,
    /// That line as its entry in the Ref field writes it ("1 Ω").
    ref_label: Option<String>,
    /// The number of the marker whose line is under the pointer.
    marker: Option<u32>,
    /// The cursor whose line is under the pointer.
    cursor: Option<Cursor>,
    /// Where the menu was opened, which decides its entries.
    scope: MenuScope,
    /// Whether the alarm's limits can be set here: the alarm judges the
    /// main reading, so not while a sub-value is plotted, nor on a level.
    limits_apply: bool,
    /// The alarm limit whose line is under the pointer.
    limit: Option<LimitSide>,
    /// Whether the mean's line is under the pointer.
    mean: bool,
    /// The prefix the value axis wrote its ticks in, which the entries name
    /// a height in (see `axes::axis_prefix`).
    prefix: Option<(String, PrefixRatio)>,
    /// The history the menu was opened over. Once restarted — a clear, a
    /// mode change, another series plotted — the times and heights above are
    /// another trace's, and once re-expressed by a decade step its heights
    /// are in another prefix: the menu closes unpicked.
    epoch: u64,
}

/// Where the menu was opened: the plot offers everything; the value axis
/// what is done at a value, the time axis what is done to a reading, a
/// marker's flag that marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MenuScope {
    Plot,
    Value,
    Time,
    Flag(u32),
}

impl MenuScope {
    /// Whether the reading's entries are offered: mark, copy, cursors.
    fn offers_reading(self) -> bool {
        matches!(self, Self::Plot | Self::Time)
    }

    /// Whether the value's are: reference lines, alarm limits.
    fn offers_value(self) -> bool {
        matches!(self, Self::Plot | Self::Value)
    }
}

/// What opens the menu besides the plot body: the click areas laid over the
/// axes' strips beside and under it, and the marker flag right-clicked.
pub(super) struct MenuOpeners {
    pub(super) value: egui::Response,
    pub(super) time: egui::Response,
    pub(super) flag: Option<u32>,
}

/// What an entry of the plot's menu asks of the app, which holds what it
/// acts on.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum MenuAction {
    /// Mark the reading taken then, of that value on the trace.
    Mark(Instant, f64),
    /// Put that text, a reading's digits, on the clipboard.
    Copy(String),
    /// Delete the marker of that number.
    DeleteMarker(u32),
    /// Set that alarm limit at that height, in the plotted unit.
    SetLimit(LimitSide, f64),
    /// Remove that alarm limit.
    ClearLimit(LimitSide),
}

/// An entry picked, applied once the menu is drawn.
#[derive(Debug, Clone, Copy)]
enum Pick {
    Mark,
    Copy,
    DeleteMarker(u32),
    AddRefLine,
    RemoveRefLine(f64),
    SetCursor(Cursor),
    RemoveCursor(Cursor),
    RemoveCursors,
    SetLimit(LimitSide),
    ClearLimit(LimitSide),
    HideMean,
}

/// `y` rounded to the coarsest decimal step finer than `units_per_px`, the
/// height a pixel spans, so a line lands where it was asked for and its value
/// reads as typed: 3.29 on a 10 V span 300 px high. A level's are whole.
///
/// Through text at the end: the reference field writes its values with
/// `to_string`, which would show the rounding's last-bit noise
/// (`3.2900000000000005`).
pub(super) fn round_to_pixel(y: f64, units_per_px: f64, levels: bool) -> f64 {
    if levels {
        return y.round() + 0.0;
    }
    if !(units_per_px.is_finite() && units_per_px > 0.0) {
        return y;
    }
    let exponent = units_per_px.log10().floor() as i32;
    let decimals = usize::try_from(-exponent).unwrap_or(0);
    let step = 10f64.powi(exponent);
    let rounded = (y / step).round() * step;
    // `+ 0.0` turns a -0 into 0, which would otherwise read "-0".
    format!("{rounded:.decimals$}")
        .parse::<f64>()
        .map_or(rounded, |v| v + 0.0)
}

/// Of `lines`, each with its distance from the pointer in screen pixels,
/// the nearest, if near enough to be the one under it.
///
/// `near` is how close counts ([`NEAR_PX`], or a finger's reach).
fn under_pointer<T>(lines: impl Iterator<Item = (T, f32)>, near: f32) -> Option<T> {
    lines
        .filter(|&(_, distance)| distance <= near)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(line, _)| line)
}

/// What an entry putting a cursor on the menu's reading does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CursorEntry {
    /// Puts the first cursor, with none placed.
    First,
    /// Puts the cursor missing.
    Put,
    /// Moves a placed cursor.
    Move,
}

/// Draw the menu's headings and entries for `menu` — a flag's Delete
/// marker, the reading group, then the height group, as its scope offers
/// them — and return each entry's response with what picking it does.
fn add_entries(
    ui: &mut egui::Ui,
    l10n: &Localizer,
    menu: &MenuPoint,
    unit: &str,
    cursors: MeasureCursors,
    reading_secs: Option<f64>,
) -> Vec<(egui::Response, Pick)> {
    let reading = menu.reading.as_ref();
    let has_reading = reading.is_some();
    // Two groups, each under a muted heading naming what its entries act on —
    // the reading nearest the click, the height clicked — so the entries are
    // verbs alone. A screen reader walks the entries, not the headings: each is
    // named in full for it.
    let mut entries: Vec<(egui::Response, Pick)> = Vec::new();
    let no_reading = tr!(l10n, "graph-menu-no-reading");
    let mut entry = |ui: &mut egui::Ui, enabled, short: String, spoken: String, pick| {
        let response = ui
            .add_enabled(enabled, egui::Button::new(short))
            .on_disabled_hover_text(&*no_reading)
            .a11y_label(&spoken);
        entries.push((response, pick));
    };
    // An entry whose label is its whole name.
    let plain = |text: std::borrow::Cow<'_, str>| {
        let text = text.into_owned();
        (text.clone(), text)
    };

    if let MenuScope::Flag(number) = menu.scope {
        let (short, spoken) = plain(tr!(l10n, "graph-menu-delete-marker", number = number));
        entry(ui, true, short, spoken, Pick::DeleteMarker(number));
    }
    if menu.scope.offers_reading() {
        let time = reading.map(|r| r.time.as_str());
        let (has, time_arg) = match time {
            Some(t) => ("some", t),
            None => ("none", ""),
        };
        match reading {
            Some(r) => heading(
                ui,
                &tr!(l10n, "graph-menu-reading-heading", time = &r.time),
                Some(&r.time),
            ),
            None => heading(ui, &no_reading, None),
        }
        entry(
            ui,
            has_reading,
            tr!(l10n, "graph-menu-mark").into_owned(),
            tr!(l10n, "graph-menu-mark.a11y", reading = has, time = time_arg).into_owned(),
            Pick::Mark,
        );
        let (short, spoken) = plain(match reading {
            Some(r) => tr!(l10n, "graph-menu-copy-digits", digits = &r.digits),
            None => tr!(l10n, "graph-menu-copy"),
        });
        entry(ui, has_reading, short, spoken, Pick::Copy);
        if let Some(number) = menu.marker {
            let (short, spoken) = plain(tr!(l10n, "graph-menu-delete-marker", number = number));
            entry(ui, true, short, spoken, Pick::DeleteMarker(number));
        }
        for (kind, which) in cursor_entries(cursors, reading_secs) {
            let (short, spoken) = cursor_entry_text(l10n, kind, which, time);
            entry(ui, has_reading, short, spoken, Pick::SetCursor(which));
        }
        if let Some(which) = menu.cursor {
            let (short, spoken) =
                plain(tr!(l10n, "graph-menu-remove-cursor", cursor = which.name()));
            entry(ui, true, short, spoken, Pick::RemoveCursor(which));
        }
        if cursors.placed().next().is_some() {
            let (short, spoken) = plain(tr!(l10n, "graph-menu-remove-cursors"));
            entry(ui, true, short, spoken, Pick::RemoveCursors);
        }
    }
    if menu.scope == MenuScope::Plot {
        ui.separator();
    }
    if menu.scope.offers_value() {
        let height = with_unit(menu.y, unit, menu.prefix.as_ref());
        heading(
            ui,
            &tr!(l10n, "graph-menu-height-heading", height = &height),
            Some(&height),
        );
        // Not over a line at that very height, where it would add none.
        if menu.ref_line != Some(menu.y) {
            entry(
                ui,
                true,
                tr!(l10n, "graph-menu-add-ref").into_owned(),
                tr!(l10n, "graph-menu-add-ref.a11y", height = &height).into_owned(),
                Pick::AddRefLine,
            );
        }
        if let Some(v) = menu.ref_line {
            let (short, spoken) = plain(tr!(
                l10n,
                "graph-menu-remove-ref",
                height = menu
                    .ref_label
                    .clone()
                    .unwrap_or_else(|| super::axes::set_value_text(v, unit))
            ));
            entry(ui, true, short, spoken, Pick::RemoveRefLine(v));
        }
        if menu.mean {
            let (short, spoken) = plain(tr!(l10n, "graph-menu-hide-mean"));
            entry(ui, true, short, spoken, Pick::HideMean);
        }
        if menu.limits_apply {
            for side in [LimitSide::High, LimitSide::Low] {
                let side_arg = side_arg(side);
                entry(
                    ui,
                    true,
                    tr!(l10n, "graph-menu-set-alarm", side = side_arg).into_owned(),
                    tr!(
                        l10n,
                        "graph-menu-set-alarm.a11y",
                        side = side_arg,
                        height = &height
                    )
                    .into_owned(),
                    Pick::SetLimit(side),
                );
            }
            if let Some(side) = menu.limit {
                let (short, spoken) =
                    plain(tr!(l10n, "graph-menu-remove-alarm", side = side_arg(side)));
                entry(ui, true, short, spoken, Pick::ClearLimit(side));
            }
        }
    }
    entries
}

/// The entries putting a cursor on the menu's reading, each with the
/// cursor it sets: one for the first cursor, then one placing the missing
/// cursor and one moving each placed one not already on the reading at
/// `reading_secs`. Named by what they do, so a second pick of the same
/// entry can't move the cursor just placed where a pair was meant.
fn cursor_entries(
    cursors: MeasureCursors,
    reading_secs: Option<f64>,
) -> Vec<(CursorEntry, Cursor)> {
    let placed = [Cursor::A, Cursor::B].map(|c| (c, cursors.at(c)));
    if placed.iter().all(|(_, t)| t.is_none()) {
        return vec![(CursorEntry::First, Cursor::A)];
    }
    let put = placed
        .iter()
        .filter(|(_, t)| t.is_none())
        .map(|&(c, _)| (CursorEntry::Put, c));
    let moves = placed
        .iter()
        // Not the cursor already on the reading: it would stay put.
        .filter(|(_, t)| t.is_some() && *t != reading_secs)
        .map(|&(c, _)| (CursorEntry::Move, c));
    put.chain(moves).collect()
}

/// A cursor entry's label and its name for a screen reader, which names
/// the reading at `time` (`None`: no reading in view).
fn cursor_entry_text(
    l10n: &Localizer,
    entry: CursorEntry,
    which: Cursor,
    time: Option<&str>,
) -> (String, String) {
    let reading = if time.is_some() { "some" } else { "none" };
    let time = time.unwrap_or("");
    let cursor = which.name();
    let (short, spoken) = match entry {
        CursorEntry::First => (
            tr!(l10n, "graph-menu-put-cursor"),
            tr!(
                l10n,
                "graph-menu-put-cursor.a11y",
                reading = reading,
                time = time
            ),
        ),
        CursorEntry::Put => (
            tr!(l10n, "graph-menu-put-cursor-named", cursor = cursor),
            tr!(
                l10n,
                "graph-menu-put-cursor-named.a11y",
                cursor = cursor,
                reading = reading,
                time = time
            ),
        ),
        CursorEntry::Move => (
            tr!(l10n, "graph-menu-move-cursor", cursor = cursor),
            tr!(
                l10n,
                "graph-menu-move-cursor.a11y",
                cursor = cursor,
                reading = reading,
                time = time
            ),
        ),
    };
    (short.into_owned(), spoken.into_owned())
}

/// A line naming what the entries under it act on: `text` muted, with
/// `value`, where it holds it, in the text colour, all small, so it reads
/// apart from an entry, greyed or not. Spaced from the first entry by the
/// focus ring's reach, which would otherwise cover its lower edge.
fn heading(ui: &mut egui::Ui, text: &str, value: Option<&str>) {
    let style = ui.style().clone();
    let mut job = egui::text::LayoutJob::default();
    let mut part = |text: egui::RichText| {
        text.small().append_to(
            &mut job,
            &style,
            egui::FontSelection::Default,
            egui::Align::Center,
        );
    };
    let weak = ui.visuals().weak_text_color();
    // The value sits where the language put it in the sentence.
    match value.and_then(|v| text.rfind(v).map(|at| (at, v.len()))) {
        Some((at, len)) => {
            let (before, rest) = text.split_at(at);
            let (value, after) = rest.split_at(len);
            for (part_text, strong) in [(before, false), (value, true), (after, false)] {
                if part_text.is_empty() {
                    continue;
                }
                let rich = egui::RichText::new(part_text);
                part(if strong {
                    rich.strong()
                } else {
                    rich.color(weak)
                });
            }
        }
        None => part(egui::RichText::new(text).color(weak)),
    }
    ui.label(job);
    ui.add_space(FOCUS_RING_REACH);
}

/// The alarm limit `side` as the menu's messages, and the limit lines'
/// labels, select on it.
pub(super) fn side_arg(side: LimitSide) -> &'static str {
    match side {
        LimitSide::Low => "low",
        LimitSide::High => "high",
    }
}

/// `v`, in the plotted `unit`, with its unit after it, as the menu's
/// entries name a height: in the axis's `prefix`, as its ticks are.
fn with_unit(v: f64, unit: &str, prefix: Option<&(String, PrefixRatio)>) -> String {
    let (v, unit) = match prefix {
        // Re-expressed, without the float error of the step.
        Some(_) => {
            let (v, unit) = super::axes::in_prefix(prefix, unit, v);
            (super::axes::short_figure(v), unit)
        }
        None => (v.to_string(), unit),
    };
    if unit.is_empty() {
        v
    } else {
        format!("{v} {unit}")
    }
}

impl Graph {
    /// What the menu opened at `pos` offers, over the markers `in_view`, the
    /// lines of `overlay` and the `labels` painted for them, naming its
    /// reading with `digits`.
    ///
    /// The label under the pointer decides for its kind of line: stacked
    /// away from its own line, it can lie on a neighbour's.
    #[expect(
        clippy::too_many_arguments,
        reason = "the menu reads separate graph and app state"
    )]
    fn menu_point(
        &self,
        pos: egui::Pos2,
        plot: egui::Rect,
        transform: &PlotTransform,
        in_view: &[(f64, &Marker)],
        overlay: &OverlayLabelData,
        labels: &[(egui::Rect, LabelTarget)],
        digits: ReadingDigits,
        near: f32,
    ) -> MenuPoint {
        let limit_lines = &overlay.limit_lines;
        // A finger's wider reach, past the label as past a line.
        let label = under_pointer(
            labels
                .iter()
                .map(|&(rect, target)| (target, rect.distance_to_pos(pos))),
            LABEL_REACH_PX + near - NEAR_PX,
        );
        let at = transform.value_from_position(pos);
        let units_per_px =
            (at.y - transform.value_from_position(pos + egui::vec2(0.0, 1.0)).y).abs();
        let screen_y = |v: f64| transform.position_from_point(&PlotPoint::new(at.x, v)).y;
        let ref_values = self.show_ref_line.then(|| self.ref_lines.values());
        let ref_line = under_pointer(
            ref_values
                .into_iter()
                .flatten()
                .map(|&v| (v, (screen_y(v) - pos.y).abs())),
            near,
        );
        let ref_line = match label {
            Some(LabelTarget::Ref(v)) => Some(v),
            _ => ref_line,
        };
        let limit = under_pointer(
            limit_lines
                .iter()
                .map(|&(v, side)| (side, (screen_y(v) - pos.y).abs())),
            near,
        );
        let limit = match label {
            Some(LabelTarget::Limit(side)) => Some(side),
            _ => limit,
        };
        let mean = label == Some(LabelTarget::Mean)
            || overlay.show_mean
                && overlay
                    .mean_value
                    .is_some_and(|v| (screen_y(v) - pos.y).abs() <= near);
        let screen_x = |t: f64| transform.position_from_point(&PlotPoint::new(t, at.y)).x;
        let marker = under_pointer(
            in_view
                .iter()
                .map(|&(t, m)| (m.number, (screen_x(t) - pos.x).abs())),
            near,
        );
        let cursor = under_pointer(
            [Cursor::A, Cursor::B].into_iter().filter_map(|c| {
                let t = self.cursors.at(c)?;
                Some((c, (screen_x(t) - pos.x).abs()))
            }),
            near,
        );
        // Its readout first, then its own line; the dashed line at its
        // reading's height last, and in the plot only: that one runs the
        // plot's width, under the other cursor's line too, and on past the
        // time axis's strip.
        let level_values = [
            (Cursor::A, overlay.cursor_va),
            (Cursor::B, overlay.cursor_vb),
        ];
        let cursor = match label {
            Some(LabelTarget::Cursor(c)) => Some(c),
            _ => cursor,
        }
        .or_else(|| {
            under_pointer(
                level_values
                    .into_iter()
                    .filter(|&(c, _)| plot.contains(pos) && self.cursors.at(c).is_some())
                    .filter_map(|(c, v)| Some((c, (screen_y(v?) - pos.y).abs()))),
                near,
            )
        });
        // The series the history holds, which a sub-value just chosen
        // becomes only with its first reading.
        let plotted = self.current_series.as_deref();
        let reading = self
            .nearest_reading_in_view(at.x)
            .map(|(at, value)| MenuReading {
                at,
                value,
                time: format_pointer_time(self.elapsed_secs(at)),
                digits: digits(at, plotted)
                    .map(|d| d.trim().to_string())
                    .filter(|d| !d.is_empty())
                    .unwrap_or_else(|| {
                        let (digits, unit) = if self.levels {
                            let digits = format!("{value:.prec$}", prec = self.decimals(true));
                            (digits, self.current_unit.as_str().into())
                        } else {
                            dmm_shared::stat_figure(value, &self.current_unit, None)
                        };
                        match &*unit {
                            "" => digits,
                            unit => format!("{digits} {unit}"),
                        }
                    }),
            });
        MenuPoint {
            reading,
            y: round_to_pixel(at.y, units_per_px, self.levels),
            ref_line,
            ref_label: ref_line
                .and_then(|v| self.ref_lines.label_of(v))
                .map(str::to_string),
            marker,
            cursor,
            scope: MenuScope::Plot,
            limits_apply: !self.levels && self.current_series.is_none(),
            limit,
            mean,
            prefix: {
                let bounds = transform.bounds();
                super::axes::axis_prefix(&self.current_unit, bounds.min()[1], bounds.max()[1])
            },
            epoch: self.history_epoch,
        }
    }

    /// Click areas over the left value axis and the time axis, beside and
    /// under `plot` in `complete`, for the menu to open from: egui_plot's own
    /// axis widgets only hover. Clicks only, so neither is a Tab stop.
    pub(super) fn axis_strips(ui: &Ui, complete: egui::Rect, plot: egui::Rect) -> MenuOpeners {
        let strip = |rect: egui::Rect, salt: &str| {
            ui.interact(rect, ui.scope_id().with(salt), egui::Sense::CLICK)
        };
        MenuOpeners {
            value: strip(
                egui::Rect::from_min_max(
                    egui::pos2(complete.left(), plot.top()),
                    egui::pos2(plot.left(), plot.bottom()),
                ),
                "value_axis_menu",
            ),
            time: strip(
                egui::Rect::from_min_max(
                    egui::pos2(plot.left(), plot.bottom()),
                    egui::pos2(plot.right(), complete.bottom()),
                ),
                "time_axis_menu",
            ),
            flag: None,
        }
    }

    /// The plot's right-click menu, in groups: the reading, the reference
    /// lines, the cursors, the alarm. What each entry acts on is fixed as
    /// the menu opens ([`MenuPoint`]).
    ///
    /// Keyboard handling follows the Export… menu: the first entry that can
    /// be picked takes the focus as the menu opens, the arrows move it, and
    /// Tab or Esc close the menu. The focus then goes nowhere rather than to
    /// the plot, where it would turn the graph's keys off.
    #[expect(
        clippy::too_many_arguments,
        reason = "the menu reads separate graph and app state"
    )]
    pub(super) fn show_context_menu(
        &mut self,
        l10n: &Localizer,
        plot: &egui::Response,
        openers: &MenuOpeners,
        transform: &PlotTransform,
        in_view: &[(f64, &Marker)],
        overlay: &OverlayLabelData,
        labels: &[(egui::Rect, LabelTarget)],
        digits: ReadingDigits,
    ) {
        let ctx = plot.ctx.clone();
        let scope = if plot.secondary_clicked() {
            Some(MenuScope::Plot)
        } else if openers.value.secondary_clicked() {
            Some(MenuScope::Value)
        } else if openers.time.secondary_clicked() {
            Some(MenuScope::Time)
        } else {
            openers.flag.map(MenuScope::Flag)
        };
        let opened = scope.is_some();
        if let Some(scope) = scope
            && let Some(pos) = ctx.pointer_interact_pos()
        {
            let near = crate::app::Sizing::of(&ctx).grab(NEAR_PX);
            let point = self.menu_point(
                pos, plot.rect, transform, in_view, overlay, labels, digits, near,
            );
            self.menu = Some(MenuPoint { scope, ..point });
        }
        if opened {
            // Kept for as long as the menu is open: the finger lifts.
            self.menu_by_touch = ctx.input(|i| i.any_touches());
        }
        let popup_id = plot_menu_id();
        let was_open = egui::Popup::is_id_open(&ctx, popup_id);
        if was_open {
            let stale = self
                .menu
                .as_ref()
                .is_none_or(|m| m.epoch != self.history_epoch);
            let leave = ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::NONE, egui::Key::Tab)
                    | i.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab)
                    | i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
            });
            if leave || stale {
                egui::Popup::close_id(&ctx, popup_id);
                ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            }
        }
        let Some(menu) = self.menu.clone() else {
            return;
        };
        let unit = self.plotted_unit().to_string();
        let cursors = self.cursors;
        let reading_secs = menu.reading.as_ref().map(|r| self.elapsed_secs(r.at));
        // Asked again the frame after it opens: the right-click that opened
        // it is a click outside the entry, which surrenders its focus.
        let focus_again = std::mem::take(&mut self.menu_focus_pending);
        let mut entry_ids = Vec::new();
        let mut picked = None;
        // One menu, opened from the plot or the axes' strips or a flag, at
        // the pointer; a click on the plot closes it, as a context menu's
        // own does.
        let open = if opened {
            Some(egui::SetOpenCommand::Bool(true))
        } else if plot.clicked() {
            Some(egui::SetOpenCommand::Bool(false))
        } else {
            None
        };
        let mut popup = egui::Popup::menu(plot)
            .style(crate::app::Sizing::menu_style(&ctx))
            .id(popup_id)
            .open_memory(open)
            .at_pointer_fixed();
        if self.menu_by_touch {
            popup = crate::app::Sizing::above_the_finger(popup);
        }
        popup.show(|ui| {
            let entries = add_entries(ui, l10n, &menu, &unit, cursors, reading_secs);
            let enabled: Vec<egui::Response> = entries
                .iter()
                .filter(|(entry, _)| entry.enabled())
                .map(|(entry, _)| entry.clone())
                .collect();
            if (!was_open || focus_again)
                && let Some(first) = enabled.first()
            {
                first.request_focus();
            }
            for (entry, pick) in &entries {
                // Menu entries have no frame, so egui's focus styling is a
                // fill too faint to find; ring the focused one.
                crate::a11y::paint_focus_ring(ui, entry);
                if was_open && entry.clicked() {
                    picked = Some(*pick);
                }
                entry_ids.push(entry.id);
            }
            // A disabled entry cannot take the focus, so it is not a stop
            // for the arrows either: Down would strand the focus on it.
            crate::listbox::navigate_choice_entries(ui.ctx(), &enabled);
        });
        if let Some(pick) = picked {
            // Enter and Space click without a pointer click, which is the
            // only thing a menu closes on by itself.
            egui::Popup::close_id(&ctx, popup_id);
            self.apply_pick(pick, &menu);
        }
        let is_open = egui::Popup::is_id_open(&ctx, popup_id);
        if !was_open && is_open {
            self.menu_focus_pending = true;
        }
        if was_open && !is_open {
            ctx.memory_mut(|m| {
                for id in entry_ids {
                    m.surrender_focus(id);
                }
            });
        }
        if !is_open {
            self.menu = None;
        }
    }

    /// Ask what an entry of the menu asks, as if picked.
    #[cfg(test)]
    pub(crate) fn request(&mut self, action: MenuAction) {
        self.menu_action = Some(action);
    }

    /// Do what the entry picked says, at the point the menu was opened on.
    fn apply_pick(&mut self, pick: Pick, menu: &MenuPoint) {
        let reading = menu.reading.as_ref();
        let reading_secs = reading.map(|r| self.elapsed_secs(r.at));
        match pick {
            Pick::Mark => self.menu_action = reading.map(|r| MenuAction::Mark(r.at, r.value)),
            Pick::Copy => self.menu_action = reading.map(|r| MenuAction::Copy(r.digits.clone())),
            Pick::DeleteMarker(number) => self.menu_action = Some(MenuAction::DeleteMarker(number)),
            Pick::AddRefLine => self.add_ref_line(menu.y),
            Pick::RemoveRefLine(v) => self.remove_ref_line(v),
            Pick::SetCursor(which) => {
                if let Some(t) = reading_secs {
                    self.cursors.set(which, t);
                }
            }
            Pick::RemoveCursor(which) => self.cursors.remove(which),
            // Off, as the chip leaves them: kept on, the next click on the
            // plot would place A again.
            Pick::RemoveCursors => self.cursors.toggle(),
            Pick::SetLimit(side) => self.menu_action = Some(MenuAction::SetLimit(side, menu.y)),
            Pick::ClearLimit(side) => self.menu_action = Some(MenuAction::ClearLimit(side)),
            Pick::HideMean => self.show_mean = false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heights_round_to_what_a_pixel_tells_apart() {
        // 10 V over 300 px: a pixel is 0.033 V, so hundredths.
        assert_eq!(round_to_pixel(3.287_163, 10.0 / 300.0, false), 3.29);
        // 10 kΩ over 300 px: tens of ohms.
        assert_eq!(round_to_pixel(4_321.7, 10_000.0 / 300.0, false), 4_320.0);
        assert_eq!(round_to_pixel(-0.001, 0.05, false).to_string(), "0");
        assert_eq!(round_to_pixel(2.6, 0.01, true), 3.0);
        assert_eq!(round_to_pixel(1.5, 0.0, false), 1.5, "a flat axis");
        assert_eq!(round_to_pixel(1.5, f64::NAN, false), 1.5);
    }

    /// The field writes what the rounding gives with `to_string`: no
    /// last-bit noise may reach it.
    #[test]
    fn rounded_heights_write_as_typed() {
        for i in 0..1000 {
            let y = f64::from(i) * 0.0137 - 5.0;
            let text = round_to_pixel(y, 0.004, false).to_string();
            assert!(
                text.split('.').nth(1).is_none_or(|d| d.len() <= 3),
                "{y} rounded to {text}"
            );
        }
    }
}
