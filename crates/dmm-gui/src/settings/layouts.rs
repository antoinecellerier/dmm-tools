//! The window's layouts: one arrangement of the panels for each number of
//! columns, and the window widths at which one gives way to the next.
//!
//! A layout is complete in itself: which column each panel is in and in
//! what order, which are shown, how wide the columns are, whether the
//! Specifications panel is unfolded and how tall the recording panel is.
//! Nothing is shared between two layouts, so arranging one never moves
//! anything in another.

use serde::{Deserialize, Serialize};

use super::{
    DEFAULT_RECORDING_HEIGHT, MIN_RECORDING_HEIGHT, Panel, SIDE_PANEL_DEFAULT_WIDTH,
    SIDE_PANEL_MAX_WIDTH, SIDE_PANEL_MIN_WIDTH,
};
use crate::display::MAX_READING_PCT;

/// How many layouts there are: one for each number of columns up to this.
pub(crate) const MAX_COLUMNS: usize = 3;

/// The window width from which the two-column layout is used: the least at
/// which the graph, beside a side column of the default width, still has
/// room for the axes of its right-hand traces.
pub(crate) const DEFAULT_TWO_FROM: f32 = 700.0;

/// The window width from which the three-column layout is used: the
/// graph, between the reading's column and the recording's at their
/// default widths, is then no narrower than it was in two columns a
/// little under this width, so a third column is not a step back.
pub(crate) const DEFAULT_THREE_FROM: f32 = 1300.0;

/// The least the two switch widths can be set to: under these a second or
/// a third column leaves the others less than their least widths.
pub(crate) const MIN_TWO_FROM: f32 = 480.0;
pub(crate) const MIN_THREE_FROM: f32 = 660.0;

/// How far one press of a switch width's − or + moves it, and the least
/// distance kept between the two.
pub(crate) const SWITCH_STEP: f32 = 10.0;

/// The width the default three-column layout gives its third column,
/// which holds the recording: a log row with its time, value and flags
/// fits, and most of a row with sub-values.
const RECORDING_COLUMN_DEFAULT_WIDTH: f32 = 420.0;

/// The most the three-column switch can be set to: past any window, so
/// "never three columns" is within reach, and short of a number the row
/// cannot show.
pub(crate) const MAX_THREE_FROM: f32 = 9990.0;

// A panel that is not in the list would never show.
const _: () = assert!(Panel::ALL.len() == Panel::Recording as usize + 1);

impl Panel {
    /// Every panel, in the order the default layouts stack them.
    pub(crate) const ALL: [Panel; 5] = [
        Panel::Reading,
        Panel::Specifications,
        Panel::Statistics,
        Panel::Graph,
        Panel::Recording,
    ];

    /// The panel's name in the settings file, and in a column's tree.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Panel::Reading => "reading",
            Panel::Specifications => "specifications",
            Panel::Statistics => "statistics",
            Panel::Graph => "graph",
            Panel::Recording => "recording",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.key() == key)
    }

    /// Whether the panel takes whatever height its column has left.
    pub(crate) fn stretches(self) -> bool {
        matches!(self, Panel::Graph | Panel::Recording)
    }

    /// The column the default layout of `columns` columns puts the panel
    /// in: the graph and the recording in the second where there is one,
    /// and the recording in a third, so the layout differs from the one
    /// it takes over from and the third column is found.
    fn default_column(self, columns: usize) -> usize {
        match (self, columns) {
            (Panel::Recording, 3..) => 2,
            _ => usize::from(columns > 1 && self.stretches()),
        }
    }
}

/// Which way an arrow in the layout editor moves a panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Move {
    Up,
    Down,
    Left,
    Right,
}

/// One of the two widths at which the window changes layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Switch {
    /// From one column to two.
    Two,
    /// From two columns to three.
    Three,
}

/// A panel's place in a layout. Its place among the panels of its column
/// is its place in [`Layout::panels`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Placed {
    pub(crate) panel: Panel,
    /// The column, counted from the left, from 0.
    pub(crate) column: usize,
    /// A panel that is not shown keeps its place.
    pub(crate) shown: bool,
}

/// One arrangement of the panels.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Layout {
    /// Every panel once, each column's top to bottom.
    pub(crate) panels: Vec<Placed>,
    /// The width kept for each column. The column that takes the rest of
    /// the window ignores its own.
    pub(crate) column_widths: Vec<f32>,
    /// Whether the Specifications panel is unfolded, where it has a fold.
    pub(crate) specs_expanded: bool,
    /// The recording panel's height where it shares a column with the
    /// graph, as dragged. The window fits it without changing it.
    pub(crate) recording_height: f32,
    /// The largest the reading is drawn, in percent of its standard size;
    /// the column's width holds it back where it would not fit. Any value
    /// from 100 to [`MAX_READING_PCT`] is kept, the editor's steps or not.
    pub(crate) reading_zoom_pct: u32,
}

/// The reading sizes the layout editor offers, in percent.
pub(crate) const READING_STEPS: [u32; 4] = [100, 150, 200, MAX_READING_PCT];

impl Layout {
    /// The layout of `columns` columns as a new install has it.
    pub(crate) fn default_for(columns: usize) -> Self {
        Self {
            panels: Panel::ALL
                .into_iter()
                .map(|panel| Placed {
                    panel,
                    column: panel.default_column(columns),
                    shown: true,
                })
                .collect(),
            column_widths: (0..columns)
                .map(|c| match c {
                    2 => RECORDING_COLUMN_DEFAULT_WIDTH,
                    _ => SIDE_PANEL_DEFAULT_WIDTH,
                })
                .collect(),
            specs_expanded: true,
            recording_height: DEFAULT_RECORDING_HEIGHT,
            reading_zoom_pct: 100,
        }
    }

    /// How many columns the layout has, empty ones counted.
    pub(crate) fn columns(&self) -> usize {
        self.column_widths.len()
    }

    /// Whether `panel` is shown. The reading always is.
    pub(crate) fn shows(&self, panel: Panel) -> bool {
        self.panels.iter().any(|p| p.panel == panel && p.shown)
    }

    /// Show or hide `panel`. The reading stays shown.
    pub(crate) fn set_shown(&mut self, panel: Panel, shown: bool) {
        if let Some(placed) = self.panels.iter_mut().find(|p| p.panel == panel) {
            placed.shown = shown || panel == Panel::Reading;
        }
    }

    /// The panels of column `column`, top to bottom, hidden ones included.
    pub(crate) fn column(&self, column: usize) -> impl Iterator<Item = Placed> + '_ {
        self.panels
            .iter()
            .copied()
            .filter(move |p| p.column == column)
    }

    /// Where `step` takes `panel`: over its neighbour in its column, or
    /// from the end of its column to the near end of the next one, which
    /// may be empty. `None` at the top of the first column and the bottom
    /// of the last.
    ///
    /// The result is the panels in their new order, so asking whether a
    /// panel can move and moving it cannot disagree.
    pub(crate) fn moved(&self, panel: Panel, step: Move) -> Option<Vec<Placed>> {
        let at = self.panels.iter().position(|p| p.panel == panel)?;
        let column = self.panels[at].column;
        let same_column = |p: &Placed| p.column == column;
        let neighbour = match step {
            Move::Up => self.panels[..at].iter().rposition(same_column),
            Move::Down => self.panels[at + 1..]
                .iter()
                .position(same_column)
                .map(|i| at + 1 + i),
            Move::Left | Move::Right => None,
        };
        let mut panels = self.panels.clone();
        if let Some(neighbour) = neighbour {
            panels.swap(at, neighbour);
            return Some(panels);
        }
        let mut placed = panels.remove(at);
        match step {
            // Last in the list is last in its column.
            Move::Up | Move::Left => {
                placed.column = column.checked_sub(1)?;
                panels.push(placed);
            }
            Move::Right => {
                placed.column = Some(column + 1).filter(|c| *c < self.columns())?;
                panels.push(placed);
            }
            Move::Down => {
                placed.column = Some(column + 1).filter(|c| *c < self.columns())?;
                panels.insert(0, placed);
            }
        }
        // By column, as the default is listed: the same window is the
        // same list, whichever moves led to it.
        panels.sort_by_key(|p| p.column);
        Some(panels)
    }

    /// The panels with `panel` dropped in `column` before the panel now
    /// `index` rows down it, `panel` itself not counted; past the last, at
    /// the column's foot. `None` for a column the layout does not have.
    pub(crate) fn placed_at(
        &self,
        panel: Panel,
        column: usize,
        index: usize,
    ) -> Option<Vec<Placed>> {
        let at = self.panels.iter().position(|p| p.panel == panel)?;
        if column >= self.columns() {
            return None;
        }
        let mut panels = self.panels.clone();
        let mut placed = panels.remove(at);
        placed.column = column;
        let before = panels
            .iter()
            .enumerate()
            .filter(|(_, p)| p.column == column)
            .nth(index)
            .map(|(i, _)| i);
        match before {
            Some(i) => panels.insert(i, placed),
            None => panels.push(placed),
        }
        panels.sort_by_key(|p| p.column);
        Some(panels)
    }

    /// Whether the layout shows the reading on its own, scaled to the
    /// window: neither the graph nor the recording is shown.
    pub(crate) fn is_big_meter(&self) -> bool {
        !self.shows(Panel::Graph) && !self.shows(Panel::Recording)
    }

    /// Make the layout one of `columns` columns holding every panel once,
    /// whatever a hand-edited file made of it. A panel listed twice keeps
    /// its first place, one in a column the layout does not have moves to
    /// the last, and one that is missing goes where the default has it, at
    /// the bottom of its column.
    fn sanitize(&mut self, columns: usize) {
        let mut seen = Vec::new();
        self.panels.retain(|p| {
            let first = !seen.contains(&p.panel);
            seen.push(p.panel);
            first
        });
        for panel in Panel::ALL {
            if !seen.contains(&panel) {
                self.panels.push(Placed {
                    panel,
                    column: panel.default_column(columns),
                    shown: true,
                });
            }
        }
        for placed in &mut self.panels {
            placed.column = placed.column.min(columns - 1);
            placed.shown |= placed.panel == Panel::Reading;
        }
        // Stable: each column keeps its order.
        self.panels.sort_by_key(|p| p.column);
        let default = Self::default_for(columns).column_widths;
        self.column_widths.truncate(columns);
        let missing = self.column_widths.len()..;
        self.column_widths.extend_from_slice(&default[missing]);
        for width in &mut self.column_widths {
            *width = width.clamp(SIDE_PANEL_MIN_WIDTH, SIDE_PANEL_MAX_WIDTH);
        }
        self.recording_height = self.recording_height.max(MIN_RECORDING_HEIGHT);
        self.reading_zoom_pct = self.reading_zoom_pct.clamp(100, MAX_READING_PCT);
    }
}

/// The three layouts and the window widths that pick between them.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(from = "RawLayouts", into = "RawLayouts")]
pub(crate) struct Layouts {
    /// The content width, in points after zoom, from which the window has
    /// two columns, and from which it has three.
    pub(crate) two_from: f32,
    pub(crate) three_from: f32,
    /// The layout of one column, of two and of three.
    by_columns: [Layout; MAX_COLUMNS],
    /// Which of them the window is drawn with, by its place in
    /// `by_columns`. Follows the window's width, so it is not kept.
    in_use: usize,
    /// Whether these are the defaults standing in for a file that had no
    /// layouts, which the keys older builds wrote are then read into.
    unsaved: bool,
}

/// Equal when they are kept as the same file: which layout the window is
/// drawn with follows its width.
impl PartialEq for Layouts {
    fn eq(&self, other: &Self) -> bool {
        self.two_from == other.two_from
            && self.three_from == other.three_from
            && self.by_columns == other.by_columns
    }
}

impl Default for Layouts {
    fn default() -> Self {
        Self {
            two_from: DEFAULT_TWO_FROM,
            three_from: DEFAULT_THREE_FROM,
            by_columns: std::array::from_fn(|i| Layout::default_for(i + 1)),
            in_use: 1,
            unsaved: false,
        }
    }
}

impl Layouts {
    /// The defaults, marked as standing in for a file without layouts.
    pub(super) fn unsaved() -> Self {
        Self {
            unsaved: true,
            ..Self::default()
        }
    }

    /// Whether the file had no layouts; asked once.
    pub(super) fn take_unsaved(&mut self) -> bool {
        std::mem::take(&mut self.unsaved)
    }

    /// The layout the window is drawn with.
    pub(crate) fn current(&self) -> &Layout {
        &self.by_columns[self.in_use]
    }

    pub(crate) fn current_mut(&mut self) -> &mut Layout {
        &mut self.by_columns[self.in_use]
    }

    /// Every layout, the one-column one first.
    pub(crate) fn all(&self) -> &[Layout; MAX_COLUMNS] {
        &self.by_columns
    }

    pub(crate) fn all_mut(&mut self) -> &mut [Layout; MAX_COLUMNS] {
        &mut self.by_columns
    }

    /// How many columns the layout in use has.
    pub(crate) fn columns_in_use(&self) -> usize {
        self.in_use + 1
    }

    /// How many columns a window `width` points wide has.
    pub(crate) fn columns_at(&self, width: f32) -> usize {
        if width >= self.three_from {
            3
        } else if width >= self.two_from {
            2
        } else {
            1
        }
    }

    /// Draw with the layout a window `width` points wide takes.
    pub(crate) fn use_for_width(&mut self, width: f32) {
        self.in_use = self.columns_at(width) - 1;
    }

    /// The width `switch` is at.
    pub(crate) fn switch_width(&self, switch: Switch) -> f32 {
        match switch {
            Switch::Two => self.two_from,
            Switch::Three => self.three_from,
        }
    }

    /// The width `switch` takes when asked for `width`: on a whole point,
    /// no lower than its least, and a step clear of the other switch, so
    /// the two never cross.
    pub(crate) fn switch_fit(&self, switch: Switch, width: f32) -> f32 {
        let width = width.round();
        match switch {
            Switch::Two => width.min(self.three_from - SWITCH_STEP).max(MIN_TWO_FROM),
            Switch::Three => width
                .min(MAX_THREE_FROM)
                .max(self.two_from + SWITCH_STEP)
                .max(MIN_THREE_FROM),
        }
    }

    /// Move `switch` to `width`, as far as [`Layouts::switch_fit`] lets it.
    #[cfg(test)]
    pub(crate) fn set_switch(&mut self, switch: Switch, width: f32) {
        let width = self.switch_fit(switch, width);
        match switch {
            Switch::Two => self.two_from = width,
            Switch::Three => self.three_from = width,
        }
    }

    /// Whether a window `width` points wide can be given `columns`
    /// columns: the switch widths have their least.
    pub(crate) fn can_use_at(width: f32, columns: usize) -> bool {
        match columns {
            2 => width >= MIN_TWO_FROM,
            3 => width >= MIN_THREE_FROM,
            _ => true,
        }
    }

    /// Move the switch widths so that a window `width` points wide has
    /// `columns` columns, and no further than that takes: a switch already
    /// on the right side of the window stays where it is.
    pub(crate) fn use_columns_at(&mut self, width: f32, columns: usize) {
        if !Self::can_use_at(width, columns) {
            return;
        }
        // The next step past the window: it has not reached that one.
        let past = ((width / SWITCH_STEP).floor() + 1.0) * SWITCH_STEP;
        match columns {
            1 => self.two_from = self.two_from.max(past),
            2 => {
                self.two_from = self.two_from.min(width);
                self.three_from = self.three_from.max(past);
            }
            _ => {
                self.three_from = self.three_from.min(width);
                self.two_from = self.two_from.min(self.three_from - SWITCH_STEP);
            }
        }
        // The other switch keeps clear of the one moved.
        self.three_from = self.three_from.max(self.two_from + SWITCH_STEP);
        self.sanitize();
    }

    /// Pull the switch widths and each layout back to what the window can
    /// draw.
    pub(super) fn sanitize(&mut self) {
        self.two_from = self
            .two_from
            .clamp(MIN_TWO_FROM, MAX_THREE_FROM - SWITCH_STEP);
        self.three_from = self.switch_fit(Switch::Three, self.three_from);
        for (i, layout) in self.by_columns.iter_mut().enumerate() {
            layout.sanitize(i + 1);
        }
    }
}

/// [`Layouts`] as the settings file has it: only what differs from this
/// build's defaults, so a later build's defaults reach whoever has not
/// chosen otherwise. Every part is optional and the panels go by name, so
/// a file written by hand or by another build is read as far as it goes
/// rather than refused.
///
/// The key itself is always written, an empty object for the defaults:
/// its absence is what reads an older build's panel choices in.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct RawLayouts {
    #[serde(skip_serializing_if = "Option::is_none")]
    two_from: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    three_from: Option<f32>,
    /// The layouts by number of columns, the one-column one first. A list,
    /// so a build with more of them reads this one's file.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    columns: Vec<RawLayout>,
}

/// One layout's choices. The hidden panels are apart from the order, so
/// unticking a panel does not keep the arrangement from following the
/// defaults; a kept arrangement brings its widths along, which were
/// dragged for it.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct RawLayout {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    panels: Vec<RawPlaced>,
    /// Present, even empty, when it is not the default's.
    #[serde(skip_serializing_if = "Option::is_none")]
    hidden: Option<Vec<String>>,
    /// By column; `null` for a column left at its default.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    column_widths: Vec<Option<f32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    specs_expanded: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recording_height: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reading_zoom_pct: Option<u32>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct RawPlaced {
    panel: String,
    #[serde(default)]
    column: usize,
    /// As builds before `hidden` wrote it; read, never written.
    #[serde(default = "shown_by_default", skip_serializing)]
    shown: bool,
}

fn shown_by_default() -> bool {
    true
}

/// The three-column switch a file that does not set it gets beside
/// `two_from`: the default, or just past a two-column switch set above it.
fn three_from_beside(two_from: f32) -> f32 {
    DEFAULT_THREE_FROM.max(two_from + SWITCH_STEP)
}

/// The two-column switch a file that does not set it gets beside
/// `three_from`.
fn two_from_beside(three_from: f32) -> f32 {
    DEFAULT_TWO_FROM
        .min(three_from - SWITCH_STEP)
        .max(MIN_TWO_FROM)
}

/// The panels a layout hides, by name, in the order it lists them.
fn hidden(layout: &Layout) -> Vec<String> {
    layout
        .panels
        .iter()
        .filter(|p| !p.shown)
        .map(|p| p.panel.key().to_string())
        .collect()
}

/// Where a layout has its panels, whether shown or not.
fn places(layout: &Layout) -> Vec<(Panel, usize)> {
    layout.panels.iter().map(|p| (p.panel, p.column)).collect()
}

impl From<RawLayouts> for Layouts {
    fn from(raw: RawLayouts) -> Self {
        let mut columns = raw.columns.into_iter();
        let by_columns = std::array::from_fn(|i| {
            let default = Layout::default_for(i + 1);
            let Some(raw) = columns.next() else {
                return default;
            };
            let mut layout = Layout {
                // A name this build does not know is dropped: the panel a
                // newer build added is not one this build can draw. None
                // listed is the default's order, which `sanitize` fills in.
                panels: raw
                    .panels
                    .iter()
                    .filter_map(|p| {
                        Some(Placed {
                            panel: Panel::from_key(&p.panel)?,
                            column: p.column,
                            shown: p.shown,
                        })
                    })
                    .collect(),
                column_widths: default
                    .column_widths
                    .iter()
                    .enumerate()
                    .map(|(c, width)| {
                        raw.column_widths
                            .get(c)
                            .copied()
                            .flatten()
                            .unwrap_or(*width)
                    })
                    .collect(),
                specs_expanded: raw.specs_expanded.unwrap_or(default.specs_expanded),
                recording_height: raw.recording_height.unwrap_or(default.recording_height),
                reading_zoom_pct: raw.reading_zoom_pct.unwrap_or(default.reading_zoom_pct),
            };
            layout.sanitize(i + 1);
            if let Some(hidden) = raw.hidden {
                for panel in Panel::ALL {
                    layout.set_shown(panel, !hidden.iter().any(|h| h == panel.key()));
                }
            }
            layout
        });
        let (two_from, three_from) = match (raw.two_from, raw.three_from) {
            (Some(two), Some(three)) => (two, three),
            (Some(two), None) => (two, three_from_beside(two)),
            (None, Some(three)) => (two_from_beside(three), three),
            (None, None) => (DEFAULT_TWO_FROM, DEFAULT_THREE_FROM),
        };
        let mut layouts = Self {
            two_from,
            three_from,
            by_columns,
            ..Self::default()
        };
        layouts.sanitize();
        layouts
    }
}

impl From<Layouts> for RawLayouts {
    fn from(layouts: Layouts) -> Self {
        let columns: Vec<RawLayout> = layouts
            .by_columns
            .iter()
            .enumerate()
            .map(|(i, layout)| {
                let default = Layout::default_for(i + 1);
                let arranged = places(layout) != places(&default);
                let widths: Vec<Option<f32>> = layout
                    .column_widths
                    .iter()
                    .zip(&default.column_widths)
                    .map(|(width, default)| (arranged || width != default).then_some(*width))
                    .collect();
                RawLayout {
                    panels: if arranged {
                        layout
                            .panels
                            .iter()
                            .map(|p| RawPlaced {
                                panel: p.panel.key().to_string(),
                                column: p.column,
                                shown: true,
                            })
                            .collect()
                    } else {
                        Vec::new()
                    },
                    hidden: (hidden(layout) != hidden(&default)).then(|| hidden(layout)),
                    column_widths: if widths.iter().any(Option::is_some) {
                        widths
                    } else {
                        Vec::new()
                    },
                    specs_expanded: (layout.specs_expanded != default.specs_expanded)
                        .then_some(layout.specs_expanded),
                    recording_height: (layout.recording_height != default.recording_height)
                        .then_some(layout.recording_height),
                    reading_zoom_pct: (layout.reading_zoom_pct != default.reading_zoom_pct)
                        .then_some(layout.reading_zoom_pct),
                }
            })
            .collect();
        let untouched = columns.iter().all(|c| *c == RawLayout::default());
        Self {
            two_from: (layouts.two_from != two_from_beside(layouts.three_from))
                .then_some(layouts.two_from),
            three_from: (layouts.three_from != three_from_beside(layouts.two_from))
                .then_some(layouts.three_from),
            // Whole or not at all: a layout's place in the list is its
            // number of columns.
            columns: if untouched { Vec::new() } else { columns },
        }
    }
}

/// Read the layouts, falling back to the defaults on a value that is not a
/// layouts object at all: one bad value here is not worth refusing the
/// whole settings file for, and the keys older builds wrote still say
/// which panels the user wants.
pub(super) fn lenient<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Layouts, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(value).unwrap_or_else(|e| {
        log::warn!("the settings file's layouts cannot be read, using the defaults: {e}");
        Layouts::unsaved()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: &str) -> Layouts {
        serde_json::from_str(json).unwrap()
    }

    /// One column stacks everything; two put the graph and the recording
    /// in the second; three give the recording the third.
    #[test]
    fn the_defaults_are_the_stack_and_the_reading_beside_the_graph() {
        let layouts = Layouts::default();
        let [one, two, three] = layouts.all();
        assert!(one.panels.iter().all(|p| p.column == 0 && p.shown));
        assert_eq!(by_column(two)[1..], [vec![Panel::Graph, Panel::Recording]]);
        assert_eq!(
            by_column(three)[1..],
            [vec![Panel::Graph], vec![Panel::Recording]]
        );
        for layout in [two, three] {
            assert_eq!(layout.column(0).count(), 3);
        }
    }

    #[test]
    fn the_window_width_picks_the_layout() {
        let mut layouts = Layouts::default();
        assert_eq!(layouts.columns_at(320.0), 1);
        assert_eq!(layouts.columns_at(DEFAULT_TWO_FROM - 1.0), 1);
        assert_eq!(layouts.columns_at(DEFAULT_TWO_FROM), 2);
        assert_eq!(layouts.columns_at(DEFAULT_THREE_FROM - 1.0), 2);
        assert_eq!(layouts.columns_at(DEFAULT_THREE_FROM), 3);
        assert_eq!(layouts.columns_at(3840.0), 3);
        layouts.use_for_width(500.0);
        assert_eq!(layouts.columns_in_use(), 1);
        assert_eq!(layouts.current().columns(), 1);
    }

    #[test]
    fn the_layouts_round_trip() {
        let mut layouts = Layouts {
            two_from: 820.0,
            three_from: 1400.0,
            ..Layouts::default()
        };
        let two = &mut layouts.all_mut()[1];
        two.panels.swap(0, 2);
        two.panels[3].column = 0;
        two.set_shown(Panel::Statistics, false);
        two.column_widths[0] = 300.0;
        two.specs_expanded = false;
        two.recording_height = 200.0;
        let json = serde_json::to_string(&layouts).unwrap();
        assert_eq!(parse(&json), layouts);
        assert!(json.contains(r#""panel":"statistics""#), "{json}");
    }

    /// A file written by hand: a panel twice, one missing, one this build
    /// does not know, a column the layout does not have, widths out of
    /// range and the reading hidden.
    #[test]
    fn a_hand_edited_layout_is_pulled_back_in() {
        let layouts = parse(
            r#"{"two_from": 100, "three_from": 50, "columns": [
                {},
                {"panels": [
                    {"panel": "graph", "column": 7},
                    {"panel": "reading", "shown": false},
                    {"panel": "graph", "column": 0},
                    {"panel": "oscilloscope"},
                    {"panel": "statistics", "column": 1, "shown": false}
                 ],
                 "column_widths": [9000],
                 "recording_height": -5}
            ]}"#,
        );
        assert_eq!(layouts.two_from, MIN_TWO_FROM);
        assert_eq!(layouts.three_from, MIN_THREE_FROM);
        let [one, two, three] = layouts.all();
        assert_eq!(*one, Layout::default_for(1));
        assert_eq!(*three, Layout::default_for(3), "absent from the list");
        let placed: Vec<(Panel, usize, bool)> = two
            .panels
            .iter()
            .map(|p| (p.panel, p.column, p.shown))
            .collect();
        assert_eq!(
            placed,
            [
                (Panel::Reading, 0, true),
                (Panel::Specifications, 0, true),
                (Panel::Graph, 1, true),
                (Panel::Statistics, 1, false),
                (Panel::Recording, 1, true),
            ]
        );
        assert_eq!(
            two.column_widths,
            [SIDE_PANEL_MAX_WIDTH, SIDE_PANEL_DEFAULT_WIDTH]
        );
        assert_eq!(two.recording_height, MIN_RECORDING_HEIGHT);
        assert!(two.specs_expanded, "the default");
    }

    /// The third column never opens under a width the second does.
    #[test]
    fn the_switch_widths_stay_in_order() {
        let layouts = parse(r#"{"two_from": 900, "three_from": 800}"#);
        assert_eq!(layouts.two_from, 900.0);
        assert_eq!(layouts.three_from, 900.0 + SWITCH_STEP);
    }

    fn written(layouts: &Layouts) -> serde_json::Value {
        serde_json::to_value(layouts).unwrap()
    }

    /// The defaults are an empty object, and each choice is written alone:
    /// the rest is left to follow the defaults of the build that reads it.
    #[test]
    fn only_what_differs_from_the_defaults_is_written() {
        let mut layouts = Layouts::default();
        assert_eq!(written(&layouts), serde_json::json!({}));

        layouts.all_mut()[1].set_shown(Panel::Statistics, false);
        layouts.all_mut()[2].column_widths[0] = 260.0;
        layouts.all_mut()[2].specs_expanded = false;
        layouts.set_switch(Switch::Two, 800.0);
        assert_eq!(
            written(&layouts),
            serde_json::json!({
                "two_from": 800.0,
                "columns": [
                    {},
                    {"hidden": ["statistics"]},
                    {"column_widths": [260.0, null, null], "specs_expanded": false},
                ],
            })
        );
        assert_eq!(parse(&written(&layouts).to_string()), layouts);

        // The reading's size is written where it is not the standard,
        // and any size in range is kept, the editor's steps or not.
        let mut layouts = Layouts::default();
        layouts.all_mut()[1].reading_zoom_pct = 250;
        assert_eq!(
            written(&layouts),
            serde_json::json!({"columns": [{}, {"reading_zoom_pct": 250}, {}]})
        );
        assert_eq!(parse(&written(&layouts).to_string()), layouts);
        let wild =
            parse(r#"{"columns": [{"reading_zoom_pct": 20}, {"reading_zoom_pct": 900}, {}]}"#);
        assert_eq!(wild.all()[0].reading_zoom_pct, 100);
        assert_eq!(wild.all()[1].reading_zoom_pct, 300);

        // A kept arrangement brings every width along.
        let mut layouts = Layouts::default();
        let two = &mut layouts.all_mut()[1];
        two.panels = two.moved(Panel::Statistics, Move::Down).unwrap();
        let file = written(&layouts);
        assert_eq!(file["columns"][1]["panels"].as_array().unwrap().len(), 5);
        assert_eq!(
            file["columns"][1]["column_widths"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert!(file["columns"][1].get("hidden").is_none());
        assert_eq!(parse(&file.to_string()), layouts);
    }

    /// A panel moved away and back is the default again, not a kept
    /// arrangement that happens to draw the same.
    #[test]
    fn a_move_undone_is_the_default() {
        let mut layouts = Layouts::default();
        for step in [Move::Down, Move::Up] {
            let two = &mut layouts.all_mut()[1];
            two.panels = two.moved(Panel::Statistics, step).unwrap();
        }
        assert_eq!(layouts, Layouts::default());
        assert_eq!(written(&layouts), serde_json::json!({}));
    }

    /// An empty hidden list is a choice: it shows what a default hides.
    /// The ticks a build before the list wrote on the panels are read.
    #[test]
    fn the_hidden_list_overrides_the_panels_own_ticks() {
        let layouts = parse(
            r#"{"columns": [{"panels": [{"panel": "graph", "column": 0, "shown": false}]},
                            {"panels": [{"panel": "graph", "column": 1, "shown": false}],
                             "hidden": []},
                            {"hidden": ["recording", "reading", "no-such-panel"]}]}"#,
        );
        let [one, two, three] = layouts.all();
        assert!(!one.shows(Panel::Graph));
        assert!(two.shows(Panel::Graph));
        assert!(!three.shows(Panel::Recording));
        assert!(three.shows(Panel::Reading), "the reading always shows");
    }

    /// A panel dropped on a column takes the row it was dropped on, in
    /// its own column or another, and the foot past the last.
    #[test]
    fn a_dropped_panel_takes_the_row_it_was_dropped_on() {
        let layout = Layout::default_for(3);
        let names = |panels: &[Placed], column: usize| -> Vec<Panel> {
            panels
                .iter()
                .filter(|p| p.column == column)
                .map(|p| p.panel)
                .collect()
        };
        let to = layout.placed_at(Panel::Recording, 0, 1).unwrap();
        assert_eq!(
            names(&to, 0),
            [
                Panel::Reading,
                Panel::Recording,
                Panel::Specifications,
                Panel::Statistics
            ]
        );
        assert!(names(&to, 2).is_empty());
        let to = layout.placed_at(Panel::Reading, 0, 2).unwrap();
        assert_eq!(
            names(&to, 0),
            [Panel::Specifications, Panel::Statistics, Panel::Reading]
        );
        let to = layout.placed_at(Panel::Statistics, 1, 9).unwrap();
        assert_eq!(names(&to, 1), [Panel::Graph, Panel::Statistics]);
        assert_eq!(
            layout.placed_at(Panel::Reading, 0, 0).unwrap(),
            layout.panels
        );
        assert!(layout.placed_at(Panel::Reading, 3, 0).is_none());
    }

    /// A switch the file leaves out stands clear of the one it sets, and
    /// is still left out when written back.
    #[test]
    fn a_switch_left_out_keeps_clear_of_the_one_set() {
        let high = parse(r#"{"two_from": 1200}"#);
        assert_eq!((high.two_from, high.three_from), (1200.0, 1300.0));
        assert_eq!(written(&high), serde_json::json!({"two_from": 1200.0}));
        let low = parse(r#"{"three_from": 680}"#);
        assert_eq!((low.two_from, low.three_from), (670.0, 680.0));
        assert_eq!(written(&low), serde_json::json!({"three_from": 680.0}));
    }

    /// The panels of `layout` by column, top to bottom.
    fn by_column(layout: &Layout) -> Vec<Vec<Panel>> {
        (0..layout.columns())
            .map(|c| layout.column(c).map(|p| p.panel).collect())
            .collect()
    }

    /// Up and Down swap a panel with its neighbour, cross to the next
    /// column at the end of one, an empty one included, and stop at the
    /// first column's top and the last one's bottom.
    #[test]
    fn the_arrows_move_a_panel_through_the_columns() {
        use Panel::{Graph, Reading, Recording, Specifications as Specs, Statistics as Stats};
        // Three columns, the third empty.
        let mut layout = Layout::default_for(3);
        layout.panels = Layout::default_for(2).panels;
        let step = |layout: &mut Layout, panel, step| match layout.moved(panel, step) {
            Some(panels) => {
                layout.panels = panels;
                true
            }
            None => false,
        };
        assert!(!step(&mut layout, Reading, Move::Up), "the very top");
        assert!(step(&mut layout, Reading, Move::Down));
        assert_eq!(by_column(&layout)[0], [Specs, Reading, Stats]);
        assert!(step(&mut layout, Stats, Move::Down));
        assert_eq!(
            by_column(&layout),
            [vec![Specs, Reading], vec![Stats, Graph, Recording], vec![]]
        );
        assert!(step(&mut layout, Stats, Move::Up));
        assert_eq!(by_column(&layout)[0], [Specs, Reading, Stats]);

        assert!(step(&mut layout, Recording, Move::Down));
        assert_eq!(by_column(&layout)[2], [Recording], "into the empty column");
        assert!(!step(&mut layout, Recording, Move::Down), "the very bottom");
        assert!(step(&mut layout, Graph, Move::Down));
        assert_eq!(by_column(&layout)[2], [Graph, Recording]);
        assert!(by_column(&layout)[1].is_empty());
        assert!(step(&mut layout, Graph, Move::Up));
        assert_eq!(by_column(&layout)[1], [Graph], "back into the emptied one");

        // A hidden panel is a place like any other.
        layout.set_shown(Specs, false);
        assert!(step(&mut layout, Reading, Move::Up));
        assert_eq!(by_column(&layout)[0], [Reading, Specs, Stats]);
        let mut sane = layout.clone();
        sane.sanitize(3);
        assert_eq!(sane, layout, "still a layout");
    }

    /// A switch moves on whole points between its least and the other
    /// switch, a step apart.
    #[test]
    fn the_switch_widths_stop_at_each_other() {
        let mut layouts = Layouts::default();
        layouts.set_switch(Switch::Two, 2000.0);
        assert_eq!(layouts.two_from, DEFAULT_THREE_FROM - SWITCH_STEP);
        layouts.set_switch(Switch::Two, 0.0);
        assert_eq!(layouts.two_from, MIN_TWO_FROM);
        layouts.set_switch(Switch::Three, 0.0);
        assert_eq!(layouts.three_from, MIN_THREE_FROM);
        layouts.set_switch(Switch::Two, 811.6);
        assert_eq!(
            layouts.two_from,
            MIN_THREE_FROM - SWITCH_STEP,
            "under the other"
        );
        layouts.set_switch(Switch::Three, 1e9);
        assert_eq!(layouts.three_from, MAX_THREE_FROM);
        layouts.set_switch(Switch::Two, 811.6);
        assert_eq!(layouts.two_from, 812.0);
        assert_eq!(layouts.switch_width(Switch::Two), 812.0);
    }

    #[test]
    fn a_layout_without_graph_or_recording_is_the_big_meter() {
        let mut layout = Layout::default_for(2);
        assert!(!layout.is_big_meter());
        layout.set_shown(Panel::Graph, false);
        assert!(!layout.is_big_meter(), "the recording is still shown");
        layout.set_shown(Panel::Recording, false);
        assert!(layout.is_big_meter());
        layout.set_shown(Panel::Reading, false);
        assert!(layout.shows(Panel::Reading), "the reading cannot be hidden");
    }
}
