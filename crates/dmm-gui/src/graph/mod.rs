//! Real-time scrolling graph: the history buffer the App pushes samples into,
//! and the widget that draws it.
//!
//! The concerns live in submodules. These add methods to the one [`Graph`]
//! declared here, so callers see a single type: [`ingest`] (taking readings
//! in), [`plotted`] (the plotted series, the traces kept beside it and the
//! swap between them), [`breaks`] (where the plotted series is interrupted
//! and why), [`view`] (what slice is shown and the gestures that move it),
//! [`action`] (what its keys do, the keys being the app's to bind),
//! [`view_state`] (the view as an export saves it), [`toolbar`] and
//! [`series`] (its row of series), [`choice`] (which lines are drawn),
//! [`traces`] (those lines' points, cut and thinned for the plot and kept
//! between frames), [`main_plot`] (the main plot and its layers),
//! [`plot_axes`] (the axes drawn round it), [`hover`] (the readings under
//! the pointer), [`labels`] (the text painted over the plot), [`spoken`]
//! (what the plot says to a screen reader), [`key`] (how each line looks,
//! and its sample on the toolbar's chips), [`menu`] (the right-click menu),
//! [`limits`] (the alarm limits drawn), [`minimap`], [`analysis`]
//! (visible-slice statistics), [`figures`] (the caches the statistics and
//! the histogram read) and [`past`] (a line just picked filled in from the
//! readings the app keeps). These hold types and functions of their own:
//! [`cursors`] (where the measurement cursors are), [`pattern`] (the dashed
//! and dotted lines), [`axes`] (the steps of the Y axes, and how another
//! unit's is aligned on the plotted one's), [`level`] (the minimap's
//! bucketed trace), [`histogram`] (the histogram pane), [`field`] (the
//! toolbar's text-edit buffers and the values they parse to) and [`time`]
//! (axis label formatting).
//!
//! Drawing has two tiers, so a frame costs the same an hour into a session as
//! a minute in. The minimap shows the whole history, so it reads an
//! incremental min/max level ([`level`]) rather than the points. Everything
//! else — the main plot, the statistics, the Y range, the envelope, the
//! crossings — works on the visible slice, found by binary search, and never
//! scans the whole history.

mod action;
mod analysis;
mod axes;
mod breaks;
mod choice;
mod cursors;
mod empty;
mod field;
mod figures;
pub(crate) mod histogram;
mod hover;
mod ingest;
mod jump;
mod key;
mod labels;
mod level;
mod limits;
mod main_plot;
mod menu;
mod minimap;
mod past;
mod pattern;
mod plot_axes;
mod plotted;
mod series;
mod spoken;
mod time;
mod toolbar;
mod tools;
mod traces;
mod view;
mod view_state;

pub(crate) use action::{GraphAction, KeyText};
pub(crate) use breaks::GapKind;
pub(crate) use empty::Feed;
pub(crate) use ingest::PlotSample;
pub(crate) use jump::{Among, Direction, NoFurther};
pub(crate) use limits::{LimitSide, WatchedLimits};
pub(crate) use menu::{MenuAction, ReadingDigits};
pub(crate) use past::{InFrame, PastOf};
pub(crate) use plotted::MAIN_SERIES;
pub(crate) use tools::Tool;
pub(crate) use view_state::ViewState;

#[cfg(test)]
mod tests;

use dmm_lib::measurement::MainLabel;
use dmm_shared::l10n::Localizer;
use eframe::egui::{self, Ui};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::markers::{Marker, Markers};
use crate::settings::DEFAULT_MAX_SAMPLES;
use crate::theme::ThemeColors;
use axes::AxisMap;
use breaks::Breaks;
use cursors::MeasureCursors;
use field::{NumberField, NumberListField};
use figures::{BinnedHistogram, RangeFigures, strip_room};
use level::MinimapLevel;
use menu::MenuPoint;
use minimap::MinimapDrag;
use plot_axes::MAX_AXES;
use plotted::{DataPoint, OverlaySeries, SeriesOption};
use view::{BoxZoom, YAxis};

/// The plot's part, its time axis included, of the least the graph gives
/// the plot and the minimap's trace between them ([`MIN_PLOT_AND_TRACE`]):
/// what the plot kept over a full minimap. It is drawn taller than this
/// now, the two sharing that least two to one ([`share_heights`]).
const MIN_PLOT_HEIGHT: f32 = 60.0;
/// The space between the plot and the minimap.
const MINIMAP_GAP: f32 = 4.0;
/// Held back with the minimap and its gap for what the layout puts between
/// the pieces: egui's item spacing after the plot (3 points in the app's
/// style) and a point to spare.
const UNDER_PLOT_SLACK: f32 = 4.0;
/// What the graph keeps under the plot for a minimap whose trace is `trace`
/// high.
const fn under_plot(trace: f32) -> f32 {
    minimap::strip_height(trace) + MINIMAP_GAP + UNDER_PLOT_SLACK
}
/// The least the plot, its time axis included, and the minimap's trace are
/// given between them, however little the graph is given: the column the
/// graph sits in scrolls rather than squeeze them further.
const MIN_PLOT_AND_TRACE: f32 = MIN_PLOT_HEIGHT + minimap::TRACE_HEIGHT;

/// The heights of the plot's body and of the minimap's trace, in the `room`
/// the two drawing areas have between them: the plot's time axis, the
/// minimap's labels and the gaps are outside it.
///
/// The trace keeps [`minimap::TRACE_HEIGHT`] and the plot takes the rest
/// while that leaves the plot twice the trace; with less room the trace takes
/// a third and the plot two, so a short graph's overview never stands taller
/// than its plot. The two rules meet where the room is three times the
/// trace's height, and nothing jumps as a window is resized through it.
fn share_heights(room: f32) -> (f32, f32) {
    let trace = (room / 3.0).min(minimap::TRACE_HEIGHT);
    (room - trace, trace)
}

/// The heights of the plot, its time axis of `time_row` included, and of the
/// minimap's trace, in a graph with `height` under its toolbar, `band_room`
/// of it the histogram's band. The one place the two are worked out: the
/// plot is allocated the first and the minimap drawn at the second, empty or
/// not.
fn plot_and_trace_heights(height: f32, band_room: f32, time_row: f32) -> (f32, f32) {
    let between = (height - band_room - under_plot(0.0)).max(MIN_PLOT_AND_TRACE);
    let (_, trace) = share_heights(between - time_row);
    // Not the body with the time axis added back: with room for a full
    // minimap that would land a rounding off the height the plot had.
    (between - trace, trace)
}

/// Real-time scrolling graph with minimap navigation.
pub struct Graph {
    // -- Recorded trace --
    history: VecDeque<DataPoint>,
    /// Points the history keeps before the oldest are dropped. Shared with
    /// the recording buffer through the Buffer size setting, and changed
    /// under a running session by [`Graph::set_max_points`].
    max_points: usize,
    /// Samples pushed since the trace last restarted, so that a point keeps
    /// an identity across eviction: `history[0]` is
    /// `pushed_total - history.len()`. The level's bands are dropped by it.
    pushed_total: u64,
    /// Bumped whenever the history is replaced or restarts, when sequence
    /// numbers start over on other readings: see [`ReadingsKey`](figures::ReadingsKey).
    history_epoch: u64,
    origin: Option<Instant>,
    /// Sub-value traces, each point at its own frame's time, at most
    /// [`MAX_OVERLAYS`](choice::MAX_OVERLAYS): the ones chosen drawn, the others kept ([`choice`]).
    /// An index here is a line's place, which gives it its colour and dash.
    overlays: Vec<OverlaySeries>,
    /// The interruption since the last plotted point, if any, which the
    /// next one records as its break.
    breaks: Breaks,
    /// When the trace's first over-range reading came, in a trace that
    /// opened on one: what its first point breaks from, as a later point
    /// breaks from the one before it, so the stretch draws as a band.
    /// Dropped with that first point.
    lead_in: Option<Instant>,
    /// Stretches in which no frame of any kind arrived for longer than the gap
    /// threshold in force at the time, oldest first, as (last frame before,
    /// first frame after).
    ///
    /// A trace breaks for want of data only across one of these — not merely
    /// because two of its own points are far apart. A meter that sends a
    /// reading's parts in turn (the UT61E+'s AC+DC V, answering every 0.67 s)
    /// spaces each part's points wider than the threshold while it never goes
    /// quiet at all. Judged when the silence ends, against the interval the
    /// readings were taken at: a sample interval changed later does not turn
    /// the spacing of a slower stretch into gaps after the fact. There are
    /// only as many as the meter had real silences.
    silences: VecDeque<(Instant, Instant)>,
    /// The last frame before each loss of data ([`Graph::push_data_loss`]),
    /// oldest first: where a line filled in later breaks, as those recorded
    /// then did.
    losses: VecDeque<Instant>,
    /// Timestamp of the newest frame of any kind: a point, a frame of
    /// sub-values only, an overload or a word shown instead of a reading.
    last_heard: Option<Instant>,
    /// Gap detection threshold in seconds.
    gap_threshold_secs: f64,
    /// The threshold the silence since the last frame is judged by: the
    /// largest in force since that frame, so the stretch across a change to a
    /// shorter interval, which began at the slower one, is no gap.
    silence_threshold_secs: f64,
    /// Frames of sub-values only since the last point of the plotted series;
    /// see [`Graph::stopped_for`].
    main_missing_frames: u32,

    // -- Plotted series --
    current_mode: Option<String>,
    current_unit: String,
    /// Label of the series `history` was recorded from; `None` for the main
    /// reading. Distinct from `selected_series`: this one only moves when a
    /// sample actually arrives for the new choice.
    current_series: Option<String>,
    /// The meter's name for its main reading, from the latest sample; `None`
    /// for [`MAIN_SERIES`].
    main_label: Option<MainLabel>,
    /// The plotted series is a level, from the latest point: see
    /// [`PlotSample::levels`].
    levels: bool,
    /// Last `display_raw` string from the latest pushed measurement, kept
    /// for the a11y plot summary so screen readers hear the same digits the
    /// sighted user sees (e.g. "1.234 mV" instead of the raw f64 value
    /// printed at fixed precision, which mis-scales auto-range readings).
    last_display_raw: Option<String>,

    // -- Series choice: the toolbar's Plot: and Show: groups --
    /// Sub-values the meter is sending, with their resolved units, in the
    /// order first sent. Drives the toolbar's selector.
    series_options: Vec<SeriesOption>,
    /// Which series the toolbar is asking for. Session-only — a selection is
    /// about the meter's current mode, so persisting it across restarts would
    /// silently plot a sub-value the next session may not even have. Dropped
    /// with its option, see [`Graph::set_series_options`].
    selected_series: Option<String>,
    /// Which of the sub-values are drawn beside the plotted series.
    trace_choice: choice::TraceChoice,
    /// The user picked a series under **Plot:** or a line under **Show:**,
    /// and the app is to hand over the past of those without one
    /// ([`Graph::draw_picked`]).
    picked: bool,
    /// The main reading's own trace switched off, while a sub-value is
    /// plotted. Session-only and apart from `trace_choice`, whose
    /// labels can name another arrangement's main reading: a UT181A hiding
    /// its T2 sub-value must still draw T2 where T2 is the main one.
    main_hidden: bool,
    /// The open list of lines to draw, if it is.
    show_list: Option<series::ShowList>,
    /// The keyboard goes to the button that opens it as it is next drawn:
    /// the chip it was on has left for the list.
    focus_more: bool,
    /// The meter the readings are of, and the mode of the last one, past a
    /// clear: what the widths kept from frame to frame are kept for
    /// ([`Graph::widest`]).
    meter: &'static str,
    last_mode: String,
    /// Sub-value lines drawn solid rather than dashed and dotted, as the
    /// user chose in Settings → Graph lines.
    pub(crate) solid_lines: bool,
    /// Whether readings are on their way, for what an empty plot says: the
    /// app's to set before each frame.
    pub(crate) feed: Feed,
    /// The key presses the app resolved to graph actions, held until the
    /// graph is drawn (see [`Graph::press`]).
    pressed: Vec<GraphAction>,
    /// The graph's keys as its hovers name them: the app's to set, from its
    /// binding table.
    pub(crate) key_text: KeyText,

    // -- View --
    /// Time window width in seconds for the main view.
    pub time_window_secs: f64,
    /// When true, main graph auto-scrolls to latest data.
    pub live: bool,
    /// User-controlled view center (seconds from origin). Used when not live.
    view_center: f64,
    /// The width turning LIVE off froze the view at, while the session was
    /// shorter than the window: live shows it without the empty rest of the
    /// window, and the frozen view, panned or not, keeps that width. A zoom,
    /// a window change or a reset clears it.
    frozen_width: Option<f64>,
    /// Fixed Y ranges, while **Y:Fixed** is on.
    y_axis: YAxis,
    pub(crate) cursors: MeasureCursors,

    // -- Guide lines --
    /// Show mean line overlay.
    pub show_mean: bool,
    /// Show min/max envelope band.
    pub show_envelope: bool,
    /// Envelope bucket width in seconds (user-configurable).
    envelope_window: NumberField,
    /// Reference lines: show horizontal lines at these values.
    pub show_ref_line: bool,
    /// Show trigger crossing markers on reference lines.
    pub show_crossings: bool,
    /// Values the reference lines are drawn at, as typed and as parsed.
    ref_lines: NumberListField,
    /// Put the caret in the reference-values field the next time it is drawn.
    /// Set when the lines are switched on, by the chip or by its key: the
    /// field appears empty, and nothing is drawn until a value is typed.
    focus_ref_field: bool,

    // -- Histogram pane --
    /// Show the histogram pane.
    pub show_histogram: bool,
    /// The strip's width and the band's height as last dragged. The app sets
    /// them from its settings at start, and saves them when
    /// [`Graph::take_histogram_resize`] reports a drag.
    pub(crate) histogram_sizes: (f32, f32),
    /// Where the pane goes this frame, `None` while it is off, the main
    /// trace is hidden or the window is too short: see [`histogram::place`].
    histogram_place: Option<histogram::Placement>,

    // -- Carried from the last frame --
    /// How many units' axes fit the graph's width, from the last frame: see
    /// [`Graph::axis_units`].
    axis_room: usize,
    /// This frame's right axes, by unit, for a box zoom to pin each to its
    /// share of the box: see [`Graph::apply_bbox_zoom`].
    axis_maps: Vec<(String, AxisMap)>,
    /// The main plot's area at the last frame, where the marker flags are
    /// placed while the time labels they cover are chosen.
    plot_rect: Option<egui::Rect>,
    /// The main plot's transform at the last frame, which the histogram
    /// strip reads its bar heights from.
    plot_transform: Option<egui_plot::PlotTransform>,
    /// Where the dashed and dotted lines' patterns stand, so they move with
    /// the data: see [`pattern`].
    dash_phases: pattern::DashPhases,
    /// The plot's value grid was last one of round steps, for want of
    /// decades to label: it keeps that grid while its range is near the
    /// line between the two (`axes::takes_decades`).
    on_round_steps: bool,

    /// The figures the toolbar writes after **Cursors**, each ending in its
    /// separator but the last: written by the app as Statistics writes the
    /// cursors' group, and set before each frame. Empty until both cursors
    /// are placed, when the toolbar says how to place them.
    pub(crate) cursor_readout: Vec<String>,

    // -- Caches, redone when what they cover changes --
    /// The cursors' figures and the visible window's, computed again only
    /// when the readings they cover change.
    cursor_figures: Option<RangeFigures>,
    visible_figures: Option<RangeFigures>,
    /// Moves on with every change to the readings kept: see [`Graph::touch`].
    revision: u64,
    /// The drawn traces of the last frame: see [`traces`].
    traces: Option<traces::Traces>,
    /// This frame's bins, cut by `update_histogram` over its Y range.
    histogram: Option<BinnedHistogram>,
    /// The minimap's whole-session trace, bucketed at whatever width its
    /// strip last asked for. `None` until the strip first draws, and again
    /// whenever the buckets stop meaning what they did: a `clear` (a trace
    /// restart included), an auto-range rescale, a swap of the plotted
    /// series, or a lower `set_max_points`.
    minimap_level: Option<MinimapLevel>,
    /// Cached AccessKit label for the plot — rebuilt only when state changes.
    a11y_label: String,
    /// Signature of the state used to build `a11y_label`, for change detection.
    a11y_label_sig: u64,

    // -- Gestures in progress --
    /// Current minimap drag state.
    minimap_drag: MinimapDrag,
    /// The Shift+drag box zoom in progress, if any.
    box_zoom: Option<BoxZoom>,
    /// The touchpad scroll in progress over the plot or the minimap.
    swipe: view::SwipeLatch,
    /// What the plot's right-click menu was opened on.
    menu: Option<MenuPoint>,
    /// Put the focus on the menu's first entry again next frame.
    menu_focus_pending: bool,
    /// Whether a finger opened the open context menu, which then sits above
    /// the touch rather than under the hand.
    menu_by_touch: bool,
    /// The button that opens the list of lines, where this frame drew it.
    more_lines: Option<egui::Id>,
    /// The crosshair a tap left on the plot ([`hover::Pin`]).
    pin: Option<hover::Pin>,
    /// Where the last jump landed ([`jump::Landed`]).
    landed: Option<jump::Landed>,
    /// The main plot's widget, once a frame has drawn it: what `Tab` puts
    /// the keyboard on ([`Graph::has_keyboard`]).
    plot_id: Option<egui::Id>,
    /// The minimap's strip, likewise.
    minimap_id: Option<egui::Id>,

    // -- Requests for the app, collected by the take_* methods --
    /// The lines the user chose since the last call, on and off by label —
    /// see [`Graph::take_trace_choice`].
    traces_chosen: Option<BTreeMap<String, bool>>,
    /// The marker whose flag was clicked this frame, for the app to open its
    /// note — see [`Graph::take_clicked_marker`].
    clicked_marker: Option<u32>,
    /// What the plot's menu asked of the app — see
    /// [`Graph::take_menu_action`].
    menu_action: Option<MenuAction>,
    /// A jump that found nothing to land on — see
    /// [`Graph::take_no_further`].
    no_further: Option<NoFurther>,
    histogram_resized: bool,
}

impl Graph {
    pub fn new() -> Self {
        let gap_secs = dmm_lib::stats::gap_threshold(Duration::ZERO).as_secs_f64();
        Self {
            // Not the bound: half a million points is 24 MB claimed up front
            // for a session that may last a minute. The deque doubles a
            // handful of times over an afternoon instead.
            history: VecDeque::with_capacity(1024),
            max_points: DEFAULT_MAX_SAMPLES,
            pushed_total: 0,
            history_epoch: 0,
            origin: None,
            overlays: Vec::new(),
            breaks: Breaks::default(),
            lead_in: None,
            silences: VecDeque::new(),
            losses: VecDeque::new(),
            last_heard: None,
            // As fast as the meter answers, until told the sample interval.
            gap_threshold_secs: gap_secs,
            silence_threshold_secs: gap_secs,
            main_missing_frames: 0,
            current_mode: None,
            current_unit: String::new(),
            current_series: None,
            main_label: None,
            levels: false,
            last_display_raw: None,
            series_options: Vec::new(),
            selected_series: None,
            trace_choice: choice::TraceChoice::default(),
            picked: false,
            main_hidden: false,
            show_list: None,
            focus_more: false,
            meter: "",
            last_mode: String::new(),
            solid_lines: false,
            feed: Feed::default(),
            pressed: Vec::new(),
            key_text: KeyText::default(),
            time_window_secs: 60.0,
            live: true,
            view_center: 0.0,
            frozen_width: None,
            y_axis: YAxis::default(),
            cursors: MeasureCursors::default(),
            show_mean: false,
            show_envelope: false,
            envelope_window: NumberField::new("1", 1.0),
            show_ref_line: false,
            show_crossings: true,
            ref_lines: NumberListField::default(),
            focus_ref_field: false,
            show_histogram: false,
            histogram_sizes: (histogram::STRIP_WIDTH, histogram::BAND_HEIGHT),
            histogram_place: None,
            axis_room: MAX_AXES,
            axis_maps: Vec::new(),
            plot_rect: None,
            plot_transform: None,
            dash_phases: pattern::DashPhases::default(),
            on_round_steps: false,
            cursor_figures: None,
            cursor_readout: Vec::new(),
            visible_figures: None,
            revision: 0,
            traces: None,
            histogram: None,
            minimap_level: None,
            a11y_label: String::new(),
            a11y_label_sig: 0,
            minimap_drag: MinimapDrag::None,
            box_zoom: None,
            swipe: view::SwipeLatch::default(),
            menu: None,
            menu_focus_pending: false,
            plot_id: None,
            minimap_id: None,
            menu_by_touch: false,
            more_lines: None,
            pin: None,
            landed: None,
            traces_chosen: None,
            clicked_marker: None,
            menu_action: None,
            no_further: None,
            histogram_resized: false,
        }
    }

    /// When the oldest point still in the history or a sub-value trace was
    /// sampled, or the over-range reading a trace opened on came, or `None`
    /// while there is none: where what the graph holds begins.
    pub fn first_point_time(&self) -> Option<Instant> {
        self.history
            .front()
            .map(|p| p.time)
            .into_iter()
            .chain(self.lead_in)
            .chain(
                self.overlays
                    .iter()
                    .filter_map(|o| o.points.front().map(|p| p.time)),
            )
            .min()
    }

    /// When the newest point in the history or a sub-value trace was
    /// sampled.
    fn last_point_time(&self) -> Option<Instant> {
        self.history
            .back()
            .map(|p| p.time)
            .into_iter()
            .chain(
                self.overlays
                    .iter()
                    .filter_map(|o| o.points.back().map(|p| p.time)),
            )
            .max()
    }

    fn elapsed_secs(&self, t: Instant) -> f64 {
        match self.origin {
            // Use checked_duration_since to avoid panic if clock goes backward
            // (can happen on VM suspend/resume or NTP adjustments).
            Some(origin) => t
                .checked_duration_since(origin)
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0),
            None => 0.0,
        }
    }

    /// Return the half-open index range `[start, end)` of history points
    /// whose elapsed time falls within `[x_min, x_max]`.
    fn visible_index_range(&self, x_min: f64, x_max: f64) -> (usize, usize) {
        self.time_index_range(&self.history, |p| p.time, x_min, x_max)
    }

    /// The half-open index range `[start, end)` of `points` whose elapsed
    /// time falls within `[x_min, x_max]`.
    ///
    /// The history and every overlay are time-ordered (push_back only,
    /// pop_front on eviction), so `partition_point` can binary-search them.
    fn time_index_range<T>(
        &self,
        points: &VecDeque<T>,
        time: impl Fn(&T) -> Instant,
        x_min: f64,
        x_max: f64,
    ) -> (usize, usize) {
        (
            points.partition_point(|p| self.elapsed_secs(time(p)) < x_min),
            points.partition_point(|p| self.elapsed_secs(time(p)) <= x_max),
        )
    }

    /// Combined render: toolbar + main graph + minimap, with `markers` on
    /// both and the alarm's `limits` on the main graph; `digits` names a
    /// reading in its menu.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        l10n: &Arc<Localizer>,
        tc: &ThemeColors,
        markers: &Markers,
        limits: Option<WatchedLimits>,
        digits: ReadingDigits,
    ) {
        let before = self.figures_key();
        self.act_on_presses(markers);
        // Before the toolbar, whose Show: chips say which units have no axis.
        let width = ui.available_width();
        self.fit_axes_to(width);
        self.show_toolbar(ui, l10n, tc, digits);
        let height = ui.available_height();
        // What the band may grow into is reckoned over a minimap at its full
        // height, so the band's size does not follow the plot's share.
        let room = height - under_plot(minimap::TRACE_HEIGHT);
        // It gets half of that, and no more than leaves the plot and the trace
        // their least: the graph would be drawn over what is under it.
        let spare = height - under_plot(0.0) - MIN_PLOT_AND_TRACE - histogram::DIVIDER;
        let room = room.min(2.0 * spare);
        // After the toolbar, so a click on the Histogram chip lays the pane
        // out in the frame it lands in.
        self.histogram_place = self
            .histogram_shown()
            .then(|| histogram::place(width, strip_room(width), room, self.histogram_sizes));
        let place = self.histogram_place;
        let band_room = match place {
            Some(p) if p.dock == histogram::Dock::Below => histogram::band_block(p.size),
            _ => 0.0,
        };
        let (main_height, trace_height) =
            plot_and_trace_heights(height, band_room, plot_axes::time_row_height(ui));
        if let Some(p) = place.filter(|p| p.dock == histogram::Dock::Side) {
            let area = ui
                .horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width() - p.size, main_height),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| self.show_main(ui, l10n, tc, markers, limits, digits),
                    );
                    let (area, _) = ui
                        .allocate_exact_size(egui::vec2(p.size, main_height), egui::Sense::hover());
                    self.paint_histogram(ui, l10n, area, tc, limits);
                    area
                })
                .inner;
            // The divider spans the strip's bars, which stand beside the plot.
            let y = self.plot_rect.map_or(area.y_range(), |plot| plot.y_range());
            let rect =
                egui::Rect::from_x_y_ranges(area.left()..=area.left() + histogram::DIVIDER, y);
            // Here, after the plot and before the minimap, so Tab reaches it
            // in the order it stands on screen.
            self.histogram_divider(ui, l10n, rect, p);
        } else {
            ui.allocate_ui(egui::vec2(ui.available_width(), main_height), |ui| {
                self.show_main(ui, l10n, tc, markers, limits, digits);
            });
        }
        ui.add_space(MINIMAP_GAP);
        // The minimap and the band's block with nothing between them, so the
        // room reserved for the band above is all it takes.
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            self.show_minimap(ui, l10n, tc, markers, trace_height);
            if let Some(p) = place.filter(|p| p.dock == histogram::Dock::Below) {
                let (block, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), histogram::band_block(p.size)),
                    egui::Sense::hover(),
                );
                let (rect, area) = block.split_top_bottom_at_y(block.top() + histogram::DIVIDER);
                self.paint_histogram(ui, l10n, area, tc, limits);
                self.histogram_divider(ui, l10n, rect, p);
            }
        });
        if self.figures_key() != before {
            ui.ctx().request_repaint();
        }
    }

    /// The markers on readings between `x_min` and `x_max` seconds from the
    /// origin, with where they sit. None before the origin: a marker from
    /// before the graph restarted is on a trace it no longer shows.
    pub(crate) fn markers_between<'a>(
        &self,
        markers: &'a Markers,
        x_min: f64,
        x_max: f64,
    ) -> Vec<(f64, &'a Marker)> {
        let Some(origin) = self.origin else {
            return Vec::new();
        };
        let at = |secs: f64| origin + std::time::Duration::from_secs_f64(secs.max(0.0));
        markers
            .between(at(x_min), at(x_max.max(x_min)))
            .map(|m| (self.elapsed_secs(m.at), m))
            .collect()
    }

    /// The number of the marker whose flag was clicked since the last call.
    pub(crate) fn take_clicked_marker(&mut self) -> Option<u32> {
        self.clicked_marker.take()
    }

    /// What an entry picked in the plot's menu since the last call asks of
    /// the app.
    pub(crate) fn take_menu_action(&mut self) -> Option<MenuAction> {
        self.menu_action.take()
    }

    /// Whether the graph still shows the reading taken at `at`.
    pub(crate) fn holds(&self, at: Instant) -> bool {
        self.origin.is_some_and(|origin| at >= origin)
            && self.first_point_time().is_some_and(|first| at >= first)
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.history.len()
    }

    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.history.is_empty()
    }
}

impl Default for Graph {
    fn default() -> Self {
        Self::new()
    }
}
