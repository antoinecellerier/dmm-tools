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

/// How many layouts there are: one for each number of columns up to this.
pub(crate) const MAX_COLUMNS: usize = 3;

/// The window width from which the two-column layout is used: the least at
/// which the graph, beside a side column of the default width, still has
/// room for the axes of its right-hand traces.
pub(crate) const DEFAULT_TWO_FROM: f32 = 700.0;

/// The window width from which the three-column layout is used: two side
/// columns of the default width beside a graph as wide as the two-column
/// layout's is at its least.
pub(crate) const DEFAULT_THREE_FROM: f32 = 1010.0;

/// The least the two switch widths can be set to: under these a second or
/// a third column leaves the others less than their least widths.
pub(crate) const MIN_TWO_FROM: f32 = 480.0;
pub(crate) const MIN_THREE_FROM: f32 = 660.0;

/// How far one press of a switch width's − or + moves it, and the least
/// distance kept between the two.
pub(crate) const SWITCH_STEP: f32 = 10.0;

impl Panel {
    /// Every panel, in the order the default layouts stack them.
    pub(crate) const ALL: [Panel; 5] = [
        Panel::Reading,
        Panel::Specifications,
        Panel::Statistics,
        Panel::Graph,
        Panel::Recording,
    ];

    /// The panel's name in the settings file.
    fn key(self) -> &'static str {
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
    /// in: the graph and the recording in the second where there is one.
    fn default_column(self, columns: usize) -> usize {
        usize::from(columns > 1 && self.stretches())
    }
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
}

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
            column_widths: vec![SIDE_PANEL_DEFAULT_WIDTH; columns],
            specs_expanded: true,
            recording_height: DEFAULT_RECORDING_HEIGHT,
        }
    }

    /// How many columns the layout has, empty ones counted.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "for drawing any arrangement and for the editor")
    )]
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
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "for drawing any arrangement and for the editor")
    )]
    pub(crate) fn column(&self, column: usize) -> impl Iterator<Item = Placed> + '_ {
        self.panels
            .iter()
            .copied()
            .filter(move |p| p.column == column)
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
        self.column_widths.resize(columns, SIDE_PANEL_DEFAULT_WIDTH);
        for width in &mut self.column_widths {
            *width = width.clamp(SIDE_PANEL_MIN_WIDTH, SIDE_PANEL_MAX_WIDTH);
        }
        self.recording_height = self.recording_height.max(MIN_RECORDING_HEIGHT);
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

    #[expect(
        dead_code,
        reason = "for the editor, which arranges one layout at a time"
    )]
    pub(crate) fn current_mut(&mut self) -> &mut Layout {
        &mut self.by_columns[self.in_use]
    }

    /// Every layout, the one-column one first.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "for drawing any arrangement and for the editor")
    )]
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

    /// Pull the switch widths and each layout back to what the window can
    /// draw.
    pub(super) fn sanitize(&mut self) {
        self.two_from = self.two_from.max(MIN_TWO_FROM);
        self.three_from = self
            .three_from
            .max(self.two_from + SWITCH_STEP)
            .max(MIN_THREE_FROM);
        for (i, layout) in self.by_columns.iter_mut().enumerate() {
            layout.sanitize(i + 1);
        }
    }
}

/// [`Layouts`] as the settings file has it: the panels by name, and every
/// part optional, so a file written by hand or by another build is read as
/// far as it goes rather than refused.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct RawLayouts {
    two_from: Option<f32>,
    three_from: Option<f32>,
    /// The layouts by number of columns, the one-column one first. A list,
    /// so a build with more of them reads this one's file.
    columns: Vec<RawLayout>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct RawLayout {
    panels: Vec<RawPlaced>,
    column_widths: Vec<f32>,
    specs_expanded: Option<bool>,
    recording_height: Option<f32>,
}

#[derive(Debug, Serialize, Deserialize)]
struct RawPlaced {
    panel: String,
    #[serde(default)]
    column: usize,
    #[serde(default = "shown_by_default")]
    shown: bool,
}

fn shown_by_default() -> bool {
    true
}

impl From<RawLayouts> for Layouts {
    fn from(raw: RawLayouts) -> Self {
        let mut columns = raw.columns.into_iter();
        let by_columns = std::array::from_fn(|i| {
            let default = Layout::default_for(i + 1);
            let Some(raw) = columns.next() else {
                return default;
            };
            Layout {
                // A name this build does not know is dropped: the panel a
                // newer build added is not one this build can draw.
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
                column_widths: raw.column_widths,
                specs_expanded: raw.specs_expanded.unwrap_or(default.specs_expanded),
                recording_height: raw.recording_height.unwrap_or(default.recording_height),
            }
        });
        let mut layouts = Self {
            two_from: raw.two_from.unwrap_or(DEFAULT_TWO_FROM),
            three_from: raw.three_from.unwrap_or(DEFAULT_THREE_FROM),
            by_columns,
            ..Self::default()
        };
        layouts.sanitize();
        layouts
    }
}

impl From<Layouts> for RawLayouts {
    fn from(layouts: Layouts) -> Self {
        Self {
            two_from: Some(layouts.two_from),
            three_from: Some(layouts.three_from),
            columns: layouts
                .by_columns
                .into_iter()
                .map(|layout| RawLayout {
                    panels: layout
                        .panels
                        .iter()
                        .map(|p| RawPlaced {
                            panel: p.panel.key().to_string(),
                            column: p.column,
                            shown: p.shown,
                        })
                        .collect(),
                    column_widths: layout.column_widths,
                    specs_expanded: Some(layout.specs_expanded),
                    recording_height: Some(layout.recording_height),
                })
                .collect(),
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

    /// One column stacks everything; two and three put the graph and the
    /// recording in the second, and the third starts empty.
    #[test]
    fn the_defaults_are_the_stack_and_the_reading_beside_the_graph() {
        let layouts = Layouts::default();
        let [one, two, three] = layouts.all();
        assert!(one.panels.iter().all(|p| p.column == 0 && p.shown));
        for layout in [two, three] {
            let graph_column: Vec<Panel> = layout.column(1).map(|p| p.panel).collect();
            assert_eq!(graph_column, [Panel::Graph, Panel::Recording]);
            assert_eq!(layout.column(0).count(), 3);
        }
        assert_eq!(three.columns(), 3);
        assert_eq!(three.column(2).count(), 0);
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
                (Panel::Graph, 1, true),
                (Panel::Reading, 0, true),
                (Panel::Statistics, 1, false),
                (Panel::Specifications, 0, true),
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
