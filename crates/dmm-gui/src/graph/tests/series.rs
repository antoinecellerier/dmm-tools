//! The toolbar's series row as a user meets it, chips and lists, over frames
//! of the whole graph.

use super::*;
use crate::app::test_support::{assert_glyphs_drawn, drawn_texts, key_tap_with, to_rect};
use crate::graph::choice::LineState;
use crate::graph::key::KeyStyle;
use crate::graph::plotted::SERIES_DROP_FRAMES;
use dmm_lib::transform::RAW_LABEL;
use egui::accesskit::{Node, NodeId, Role, Toggled};
use egui::{Key, Rect};
use std::collections::{BTreeMap, BTreeSet};

/// What the mock's power analyser sends beside its watts.
const POWER: [(&str, &str); 15] = [
    ("Voltage", "V"),
    ("Current", "mA"),
    ("Energy", "Wh"),
    ("PF", ""),
    ("Apparent power", "VA"),
    ("Reactive power", "var"),
    ("Frequency", "Hz"),
    ("Apparent energy", "VAh"),
    ("Burden voltage", "V"),
    ("DC power", "W"),
    ("AC power", "W"),
    ("DC V", "V"),
    ("AC V", "V"),
    ("DC A", "mA"),
    ("AC A", "mA"),
];

const VOLTAGES: [(&str, &str); 3] = [
    ("Burden voltage", "V"),
    ("Voltage at the peak", "V"),
    ("Average voltage", "V"),
];

/// The graph in a window, fed a reading a second.
struct Window {
    g: Graph,
    ctx: egui::Context,
    size: egui::Vec2,
    t0: Instant,
    readings: u64,
    frames: u32,
    nodes: Vec<(NodeId, Node)>,
    /// What the last frame drew.
    shapes: Vec<egui::Shape>,
    focus: Option<NodeId>,
    texts: Vec<(String, Rect)>,
}

impl Window {
    fn new(width: f32, unit: &str, sent: &[(&str, &str)]) -> Self {
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let mut window = Self {
            g: Graph::new(),
            ctx,
            size: egui::vec2(width, 700.0),
            t0: Instant::now(),
            readings: 0,
            frames: 0,
            nodes: Vec::new(),
            shapes: Vec::new(),
            focus: None,
            texts: Vec::new(),
        };
        for _ in 0..3 {
            window.read(unit, sent);
        }
        window.settle();
        window
    }

    /// A reading in `unit` with the sub-values `sent`, in the mode "Power".
    fn read(&mut self, unit: &str, sent: &[(&str, &str)]) {
        let at = self.t0 + Duration::from_secs(self.readings);
        self.readings += 1;
        self.g.set_series_options(sent, at);
        let series = self.g.selected_series_offer();
        let series = series.map(|(label, unit)| (label.to_owned(), unit.to_owned()));
        let plotted = series.as_ref().map(|(label, _)| label.as_str());
        let others = sent.iter().filter(|(label, _)| Some(*label) != plotted);
        let mut overlays: Vec<_> = others.map(|&(l, u)| (l, u, Some(1.25))).collect();
        if plotted.is_some() {
            overlays.push((MAIN_SERIES, unit, Some(1.25)));
        }
        self.g.push_sample(PlotSample {
            series: plotted,
            overlays: &overlays,
            ..sample(
                Some(1.25 + (self.readings % 3) as f64),
                at,
                "Power",
                series.as_ref().map_or(unit, |(_, unit)| unit),
            )
        });
    }

    fn frame(&mut self, events: Vec<egui::Event>) {
        self.frames += 1;
        let screen = Rect::from_min_size(egui::Pos2::ZERO, self.size);
        let tc = dark_colors();
        let g = &mut self.g;
        let markers = crate::markers::Markers::default();
        let digits = |_: Instant, label: Option<&str>| {
            Some(label.map_or("13.50 W".to_owned(), |_| "1.25 V".to_owned()))
        };
        // A twentieth of a second a frame, so that a press and its release
        // are a click.
        let time = f64::from(self.frames) * 0.05;
        let out = headless_frame(&self.ctx, Some(screen), Some(time), events, |ui| {
            g.show(ui, &crate::l10n::english(), &tc, &markers, None, &digits);
        });
        let shapes = crate::app::test_support::drawn_shapes(&out);
        self.shapes = shapes.into_iter().cloned().collect();
        let texts = drawn_texts(&out);
        let texts = texts.iter().map(|t| {
            let rect = Rect::from_min_size(t.pos, t.galley.size());
            (t.galley.text().trim().to_owned(), rect)
        });
        self.texts = texts.collect();
        (self.nodes, self.focus) = a11y(&out);
    }

    fn settle(&mut self) {
        for _ in 0..4 {
            self.frame(vec![]);
        }
    }

    fn click(&mut self, label: &str) {
        let at = self.rect(label).unwrap_or_else(|| panic!("no {label:?}"));
        for events in click_frames(at.center(), egui::PointerButton::Primary) {
            self.frame(events);
        }
        self.settle();
    }

    fn key(&mut self, key: Key) {
        self.frame(key_tap(key));
        self.settle();
    }

    /// The widget `label` names: the row of the list, where one is open and
    /// there is a chip of that name too.
    fn node(&self, label: &str) -> Option<&Node> {
        let nodes = self.nodes.iter().map(|(_, node)| node);
        nodes
            .filter(|n| n.label() == Some(label))
            .max_by_key(|n| n.role() == Role::CheckBox)
    }

    fn rect(&self, label: &str) -> Option<Rect> {
        Some(to_rect(self.node(label)?.bounds()?))
    }

    fn focused(&self) -> Option<&str> {
        let focus = self.focus?;
        let (_, node) = self.nodes.iter().find(|(id, _)| *id == focus)?;
        node.label()
    }

    /// The **Show:** chips that are on, or the rows of the list where it is
    /// open, by label as they stand.
    fn on(&self) -> Vec<&str> {
        let nodes = || self.nodes.iter().map(|(_, node)| node);
        let open = nodes().any(|n| n.role() == Role::CheckBox);
        let mut on: Vec<_> = nodes()
            .filter(|n| n.toggled() == Some(Toggled::True))
            .filter(|n| (n.role() == Role::CheckBox) == open)
            .filter_map(|n| {
                let label = n.label()?.strip_prefix("Show ")?.strip_suffix(" trace")?;
                let at = n.bounds()?;
                Some((at.y0 as i32, at.x0 as i32, label))
            })
            .collect();
        on.sort();
        on.into_iter().map(|(.., label)| label).collect()
    }

    /// The accessible name of the button that opens the list of lines.
    fn more(&self) -> Option<&str> {
        let mut names = self.nodes.iter().filter_map(|(_, node)| node.label());
        names.find(|name| name.starts_with("Choose the traces to draw"))
    }

    fn open_lines(&mut self) {
        let more = self.more().expect("a button for the rest").to_owned();
        self.click(&more);
    }

    /// Whether the two groups are lists.
    fn listed(&self) -> (bool, bool) {
        (self.node("Plotted series").is_some(), self.more().is_some())
    }

    /// Where everything of the row is, and the plot.
    fn layout(&self) -> (Vec<(String, Rect)>, Option<Rect>) {
        let row = self.nodes.iter().filter_map(|(_, node)| {
            let label = node.label()?;
            let ours = ["Plot", "Show", "Choose the traces"];
            ours.iter().any(|p| label.starts_with(p)).then_some(())?;
            let rect = to_rect(node.bounds()?);
            Some((label.to_owned(), rect))
        });
        (row.collect(), self.g.plot_rect)
    }
}

/// Each group is chips while it fits one line, else a list, each by its own
/// width; and values and units changing at a width where a chip would just
/// fit, or not, flips neither.
#[test]
fn a_group_past_one_line_is_a_list_and_stays_one() {
    let mut w = Window::new(1400.0, "V", &VOLTAGES);
    assert_eq!(w.listed(), (false, false));
    let mut lists = vec![w.listed()];
    for width in (260..1400).step_by(20).rev() {
        w.size.x = width as f32;
        w.settle();
        if lists.last() != Some(&w.listed()) {
            lists.push(w.listed());
            // Just turned: readings in either prefix, and back over the
            // border by nothing.
            for unit in ["mV", "V", "mV"] {
                w.read(unit, &VOLTAGES.map(|(label, _)| (label, unit)));
                w.settle();
                assert_eq!(lists.last(), Some(&w.listed()), "{width} in {unit}");
            }
        }
    }
    // All on in one line each; no other line to offer, so no button.
    assert_eq!(lists, [(false, false), (true, false)]);
    w.size.x = 1400.0;
    w.settle();
    assert_eq!(w.listed(), (false, false));

    let w = Window::new(1100.0, "W", &POWER);
    assert_eq!(w.listed(), (true, true));
    assert_eq!(w.on(), ["Voltage", "Current", "Energy"], "no axis for PF");
}

/// A meter that autoranges steps its sub-values' prefixes, together or one
/// by one: no chip, list or plot edge moves, whatever is plotted.
#[test]
fn a_unit_changing_prefix_moves_nothing() {
    for (width, plot) in [
        (1400.0, None),
        (420.0, None),
        (1400.0, Some("Plot Average voltage")),
    ] {
        let mut w = Window::new(width, "V", &VOLTAGES);
        if let Some(plot) = plot {
            w.click(plot);
        }
        let mut layout = None;
        for units in [
            ["mV"; 3],
            ["V"; 3],
            ["mV", "V", "V"],
            ["V", "V", "mV"],
            ["V"; 3],
            ["mV"; 3],
        ] {
            let sent: Vec<_> = VOLTAGES
                .iter()
                .zip(units)
                .map(|((l, _), u)| (*l, u))
                .collect();
            w.read(units[0], &sent);
            w.settle();
            assert!(w.g.axis_units().len() == 1, "{:?}", w.g.axis_units());
            // The first two readings show either prefix's widest.
            if layout.is_some() || units == ["mV", "V", "V"] {
                let before = layout.get_or_insert_with(|| w.layout());
                assert_eq!(*before, w.layout(), "{units:?} at {width}");
            }
        }
    }
}

/// Any value the meter sends can be drawn, the twelfth too, once there is a
/// place for it: at four lines the list says so and only lets one go. The
/// others keep their colour.
#[test]
fn the_twelfth_value_can_be_drawn() {
    let mut w = Window::new(1100.0, "W", &POWER);
    w.open_lines();
    assert_eq!(w.on(), ["Voltage", "Current", "Energy"]);
    w.click("Show DC V trace");
    assert_eq!(w.on(), ["Voltage", "DC V", "Current", "Energy"]);
    let places = |w: &Window| -> Vec<(String, Option<usize>)> {
        let lines = w.g.lines().into_iter();
        let drawn = lines.filter(|line| line.state == LineState::Drawn);
        drawn.map(|line| (line.label, line.place)).collect()
    };
    let before = places(&w);
    let texts = |w: &Window, text: &str| w.texts.iter().any(|(t, _)| t == text);
    assert!(
        texts(&w, "4 lines drawn. Hide one to draw another"),
        "{:?}",
        w.texts
    );
    let burden = w.node("Show Burden voltage trace").expect("in the list");
    assert!(burden.is_disabled());
    assert_eq!(burden.role(), Role::CheckBox);

    w.click("Show Current trace");
    w.click("Show AC V trace");
    w.key(Key::Escape);
    w.read("W", &POWER);
    w.settle();
    assert_eq!(w.on(), ["Voltage", "Energy", "DC V", "AC V"]);
    let after = places(&w);
    for (label, place) in &before {
        let now = after.iter().find(|(l, _)| l == label);
        assert!(now.is_none_or(|(_, p)| p == place), "{label} moved");
    }
    assert_eq!(
        w.g.overlay_values("AC V"),
        [Some(1.25)],
        "no app to give its past"
    );
    assert_eq!(w.g.overlay_values("DC V").len(), 1);
}

/// The list names the lines where a low graph leaves no room for the chips: a
/// row has its line's sample while that is drawn. Opened from the button that
/// stands for the chips, it stays open as its rows are ticked.
#[test]
fn the_list_is_the_key_of_a_low_graph() {
    let mut w = Window::new(420.0, "V", &VOLTAGES);
    w.size.y = 300.0;
    w.settle();
    assert_eq!(w.listed(), (true, true));
    let colors = [0, 1, 2].map(|k| KeyStyle::Overlay(k).line(&dark_colors(), false).0);
    let in_row = |w: &Window, name: &str| {
        let row = w.rect(name).expect("in the list");
        let drawn = w.shapes.iter().filter_map(|shape| match shape {
            egui::Shape::LineSegment { points, stroke } if row.contains(points[0]) => {
                Some(stroke.color)
            }
            egui::Shape::Circle(dot) if row.contains(dot.center) => Some(dot.fill),
            _ => None,
        });
        let ours = drawn.filter(|color| colors.contains(color));
        ours.collect::<std::collections::HashSet<_>>()
    };
    w.open_lines();
    let names = VOLTAGES.map(|(label, _)| format!("Show {label} trace"));
    for (name, color) in names.iter().zip(colors) {
        assert_eq!(in_row(&w, name), [color].into(), "{name}");
    }
    w.click(&names[1]);
    assert_eq!(in_row(&w, &names[1]), [].into());
    assert!(w.more().is_some() && w.on().len() == 2);
    let heard = "Choose the traces to draw, 2 of 3 drawn";
    assert!(w.node(heard).is_some(), "the button says what it reads");
    w.key(Key::Escape);
    assert_eq!(w.focused(), w.more(), "the focus goes back to the button");
}

/// The list of lines stays inside a window too narrow for its names.
#[test]
fn a_long_name_keeps_the_list_in_the_window() {
    let long = "A name far too long for a narrow window of a phone";
    let mut w = Window::new(300.0, "V", &[(long, "V"), ("Short", "V")]);
    w.size.y = 300.0;
    w.settle();
    w.open_lines();
    let row = w.rect(&format!("Show {long} trace")).expect("in the list");
    assert!(row.left() >= 0.0 && row.right() <= 300.0, "{row:?}");
}

/// With a sub-value plotted the main reading keeps a place of its own, the
/// last, and three are left for the others.
#[test]
fn a_plotted_sub_value_leaves_three_places() {
    let sent: Vec<_> = ["A", "B", "C", "D", "E", "F"].map(|l| (l, "W")).to_vec();
    let mut w = Window::new(1400.0, "W", &sent);
    assert_eq!(drawn_overlay_labels(&w.g), ["A", "B", "C", "D"]);
    w.click("Plot F");
    for _ in 0..2 {
        w.read("W", &sent);
    }
    w.settle();
    assert_eq!(drawn_overlay_labels(&w.g), ["A", "B", "C", MAIN_SERIES]);
    assert_eq!(w.g.line_state("E"), LineState::Crowded);

    // Its chip switches the main reading off, which makes no room.
    w.click("Show Main trace");
    assert_eq!(w.g.line_state("E"), LineState::Crowded);
    w.click("Show Main trace");
    w.click("Show A trace");
    w.click("Show E trace");
    w.read("W", &sent);
    assert_eq!(drawn_overlay_labels(&w.g), ["E", "B", "C", MAIN_SERIES]);
}

/// With the four axes taken, the values that would need another are offered
/// but can't be ticked, and the caption over them says why; hiding a unit
/// frees its axis, and nothing comes to take it unasked.
#[test]
fn a_fifth_unit_in_the_list_waits_for_an_axis() {
    let mut w = Window::new(1100.0, "W", &POWER);
    w.open_lines();
    let caption = "All 4 axes in use. Hide a unit to draw these";
    assert!(w.texts.iter().any(|(t, _)| t == caption), "{:?}", w.texts);
    assert!(w.node("Show Frequency trace").expect("a row").is_disabled());
    assert!(!w.node("Show DC V trace").expect("a row").is_disabled());

    w.click("Show Energy trace");
    w.read("W", &POWER);
    w.settle();
    assert_eq!(w.on(), ["Voltage", "Current"]);
    let caption = "Need an axis of their own";
    assert!(
        w.texts.iter().any(|(t, _)| t == caption),
        "{:?} {:?}",
        w.texts,
        w.g.lines()
    );
    w.click("Show Frequency trace");
    assert_eq!(w.on(), ["Voltage", "Current", "Frequency"]);
}

/// The list of series: the keyboard goes to the one plotted as it opens and
/// moves by the arrows, Enter picks, Esc and Tab close, and each leaves it
/// on the button.
#[test]
fn the_plot_list_works_from_the_keyboard() {
    let mut w = Window::new(700.0, "W", &POWER);
    let button = "Plotted series";
    w.click(button);
    let main = w.node("Plot main reading").expect("a row");
    assert_eq!(main.role(), Role::RadioButton);
    assert_eq!(main.toggled(), Some(Toggled::True));
    assert_eq!(w.focused(), Some("Plot main reading"));
    w.key(Key::ArrowDown);
    w.key(Key::ArrowDown);
    assert_eq!(w.focused(), Some("Plot Current"));
    w.key(Key::Escape);
    assert_eq!(w.focused(), Some(button));
    assert!(w.node("Plot Current").is_none(), "closed");
    assert_eq!(w.g.selected_series(), None);

    w.click(button);
    for _ in POWER {
        w.key(Key::ArrowDown);
    }
    assert_eq!(w.focused(), Some("Plot AC A"));
    w.key(Key::Enter);
    assert_eq!(w.g.selected_series(), Some("AC A"));
    assert_eq!(w.focused(), Some(button));
    assert!(
        w.texts.iter().any(|(t, _)| t == "AC A (mA)"),
        "{:?}",
        w.texts
    );

    w.click(button);
    assert_eq!(w.focused(), Some("Plot AC A"));
    w.key(Key::Tab);
    assert!(w.node("Plot Current").is_none(), "closed");
}

/// The list of lines likewise; Space ticks and leaves it open.
#[test]
fn the_line_list_works_from_the_keyboard() {
    let mut w = Window::new(1100.0, "W", &POWER);
    w.open_lines();
    assert_eq!(w.focused(), Some("Show Voltage trace"));
    w.key(Key::ArrowDown);
    assert_eq!(w.focused(), Some("Show Burden voltage trace"));
    w.key(Key::Space);
    assert_eq!(w.focused(), Some("Show Burden voltage trace"));
    assert!(w.on().contains(&"Burden voltage"));
    w.key(Key::Escape);
    let more = w.more().expect("still there").to_owned();
    assert_eq!(w.focused(), Some(&*more));
    assert!(w.node("Show Frequency trace").is_none(), "closed");

    // A chip switched off from the keyboard leaves the row; the focus goes
    // on to the button, not nowhere.
    w.frame(key_tap_with(Key::Tab, egui::Modifiers::SHIFT));
    w.settle();
    let chip = w.focused().expect("a chip").to_owned();
    assert_eq!(chip, "Show Burden voltage trace");
    w.key(Key::Space);
    assert!(w.node(&chip).is_none());
    assert_eq!(w.focused(), w.more());

    w.key(Key::Enter);
    assert!(w.node("Show Frequency trace").is_some(), "open again");
    w.key(Key::Tab);
    assert!(w.node("Show Frequency trace").is_none(), "closed");
}

/// Ticking the last line there is leaves the list open, for the user to
/// change their mind; the button goes once it is closed.
#[test]
fn the_list_stays_open_as_its_last_line_is_ticked() {
    let mut w = Window::new(1400.0, "V", &VOLTAGES);
    w.click("Show Burden voltage trace");
    w.size.x = 320.0;
    w.settle();
    w.open_lines();
    w.click("Show Burden voltage trace");
    assert_eq!(w.on().len(), VOLTAGES.len());
    w.click("Show Burden voltage trace");
    w.click("Show Burden voltage trace");
    w.key(Key::Escape);
    assert_eq!(w.on().len(), VOLTAGES.len());
    assert_eq!(w.more(), None);
}

/// The list keeps its rows where they are while it is open: a value that
/// stops coming stays, with dashes, and is itself again once it is back.
#[test]
fn a_value_gone_from_an_open_list_keeps_its_row() {
    let mut w = Window::new(1100.0, "W", &POWER);
    w.open_lines();
    w.click("Show AC V trace");
    let at = w.rect("Show Reactive power trace").expect("a row");
    let without: Vec<_> = POWER.into_iter().filter(|(l, _)| *l != "AC V").collect();
    for _ in 0..SERIES_DROP_FRAMES + 3 {
        w.read("W", &without);
    }
    w.settle();
    assert_eq!(w.rect("Show Reactive power trace"), Some(at));
    assert!(
        w.node("Show AC V trace").is_some(),
        "its line is still in view"
    );
    w.read("W", &POWER);
    w.settle();
    assert_eq!(w.rect("Show Reactive power trace"), Some(at));
    assert!(w.on().contains(&"AC V"));

    let (gone, last) = POWER.split_first().expect("fifteen");
    w.click("Show Voltage trace");
    for _ in 0..SERIES_DROP_FRAMES + 3 {
        w.read("W", last);
    }
    w.settle();
    let name = format!("Show {} trace", gone.0);
    assert_eq!(w.rect("Show Reactive power trace"), Some(at));
    assert!(w.node(&name).is_some());
}

/// A choice the settings keep applies from a mode's first reading, whatever
/// the meter sends first; a value it doesn't name is off.
#[test]
fn a_kept_choice_applies_from_the_first_reading() {
    let named = BTreeMap::from([("AC V".to_owned(), true), ("Voltage".to_owned(), false)]);
    let mut g = Graph::new();
    g.set_trace_choice("em", "Power", &named, &BTreeSet::from(["AC V".to_owned()]));
    let t0 = Instant::now();
    g.set_series_options(&POWER, t0);
    let overlays = POWER.map(|(l, u)| (l, u, Some(1.0)));
    g.push_sample(PlotSample {
        overlays: &overlays,
        ..sample(Some(1.0), t0, "Power", "W")
    });
    assert_eq!(drawn_overlay_labels(&g), ["AC V"]);
}

/// A choice made of a UT181A's MIN/MAX under a Scale names Raw, which is
/// there beside its comparison too: the comparison's lines stay automatic.
#[test]
fn raw_ties_no_set_to_the_choice_of_another() {
    let named = ["Max", "Average", "Min", RAW_LABEL].map(|l| (l.to_owned(), l == RAW_LABEL));
    let mut g = Graph::new();
    g.set_trace_choice("ut181a", "V DC", &BTreeMap::from(named), &BTreeSet::new());
    let t0 = Instant::now();
    let sent = [("High", "V"), ("Low", "V"), (RAW_LABEL, "V")];
    g.set_series_options(&sent, t0);
    let overlays = sent.map(|(l, u)| (l, u, Some(1.0)));
    g.push_sample(PlotSample {
        overlays: &overlays,
        ..sample(Some(1.0), t0, "V DC", "V")
    });
    assert_eq!(drawn_overlay_labels(&g), ["High", "Low", RAW_LABEL]);
}

/// A choice for Raw alone, the one value beside the reading of a Scale, holds
/// beside a set of values that stays automatic, on or off.
#[test]
fn a_choice_for_raw_holds_beside_an_automatic_set() {
    let raw = (RAW_LABEL, "V");
    let mut w = Window::new(1400.0, "V", &[raw]);
    w.click("Show Raw trace");
    let (_, named) = w.g.take_trace_choice().expect("a choice");
    assert_eq!(named, [(RAW_LABEL.to_owned(), false)].into());
    for _ in 0..5 {
        w.read("V", &[("Max", "V"), ("Average", "V"), ("Min", "V"), raw]);
    }
    assert_eq!(drawn_overlay_labels(&w.g), ["Max", "Average", "Min"]);

    // Switched on, it is one of the four, whatever comes with it.
    let mut w = Window::new(1400.0, "V", &[raw]);
    w.click("Show Raw trace");
    w.click("Show Raw trace");
    w.g.clear();
    let six = [volts(&[]), vec![raw]].concat();
    for _ in 0..5 {
        w.read("V", &six);
    }
    let mut drawn = drawn_overlay_labels(&w.g);
    drawn.sort();
    assert_eq!(drawn, ["A", "B", "C", RAW_LABEL]);
}

/// The values in one unit, "A" to "F", less those `left_out`.
fn volts(left_out: &[&str]) -> Vec<(&'static str, &'static str)> {
    let all = ["A", "B", "C", "D", "E", "F"].map(|l| (l, "V"));
    all.into_iter()
        .filter(|(l, _)| !left_out.contains(l))
        .collect()
}

/// One of the first four values gone leaves its place empty, for a moment, or
/// for good where no other needs it: back it is the line it was.
#[test]
fn a_value_back_has_its_place_and_its_past() {
    for (none, gone) in [(&[][..], 2), (&["E", "F"], 30)] {
        let sent = volts(none);
        let without_b = volts(&[none, &["B"]].concat());
        let mut w = Window::new(1400.0, "V", &sent);
        let first = ["A", "B", "C", "D"];
        assert_eq!(w.g.overlay_labels(), first);
        for _ in 0..gone {
            w.read("V", &without_b);
            assert_eq!(w.g.overlay_labels(), first);
            assert_eq!(drawn_overlay_labels(&w.g), first, "after {gone}");
        }
        w.read("V", &sent);
        assert_eq!(drawn_overlay_labels(&w.g), first, "after {gone}");
        let points = w.g.overlay_values("B").into_iter().flatten().count();
        assert_eq!(points, 4, "after {gone}");

        if !none.is_empty() {
            continue;
        }
        // Nor while another is plotted, which leaves three places.
        w.click("Plot F");
        w.read("V", &volts(&[]));
        for _ in 0..gone {
            w.read("V", &volts(&["B"]));
        }
        w.read("V", &volts(&[]));
        assert_eq!(drawn_overlay_labels(&w.g), ["A", "B", "C", MAIN_SERIES]);
    }
}

/// A line switched while a value is gone, for a moment or for good, leaves
/// that value as it was: named, or it would count as switched off.
#[test]
fn a_choice_names_a_value_that_is_gone() {
    for (none, gone) in [(&[][..], 1), (&["E", "F"], 1), (&["E", "F"], 30)] {
        let mut w = Window::new(1400.0, "V", &volts(none));
        for _ in 0..gone {
            w.read("V", &volts(&[none, &["B"]].concat()));
        }
        w.settle();
        w.click("Show C trace");
        let (_, named) = w.g.take_trace_choice().expect("a choice");
        let on = ["A", "B", "D"];
        let all = volts(none).into_iter();
        let all = all.map(|(l, _)| (l.to_owned(), on.contains(&l)));
        assert_eq!(named, all.collect(), "after {gone}");
        w.read("V", &volts(none));
        assert_eq!(drawn_overlay_labels(&w.g), on, "after {gone}");
    }
}

/// A value sent for the first time while another is gone takes no place from
/// it: they are of one set. A Scale's Raw holds none once the Scale is off.
#[test]
fn a_new_value_takes_no_place_and_raw_gives_its_own_up() {
    let sent = |left_out: &[&str], more: &[&'static str]| {
        let more = more.iter().map(|l| (*l, "V"));
        volts(left_out).into_iter().chain(more).collect::<Vec<_>>()
    };
    let mut w = Window::new(1400.0, "V", &volts(&[]));
    for _ in 0..2 {
        w.read("V", &sent(&["B"], &["G"]));
    }
    w.read("V", &sent(&[], &["G"]));
    assert_eq!(drawn_overlay_labels(&w.g), ["A", "B", "C", "D"]);

    let four = ["E", "F"];
    let mut w = Window::new(1400.0, "V", &sent(&four, &[RAW_LABEL]));
    w.click("Show D trace");
    w.g.clear();
    for _ in 0..=SERIES_DROP_FRAMES {
        w.read("V", &sent(&four, &[]));
    }
    assert_eq!(w.g.overlay_labels(), ["A", "B", "C", "D"], "all recorded");
}

/// One gone since a clear takes no line from the user's own once it is back:
/// with the places full it is switched off, as it stands.
#[test]
fn a_value_back_after_a_clear_takes_no_chosen_line() {
    let mut w = Window::new(1400.0, "V", &volts(&[]));
    w.click("Show D trace");
    w.click("Show D trace");
    w.g.clear();
    for _ in 0..30 {
        w.read("V", &volts(&["B"]));
    }
    w.settle();
    assert_eq!(drawn_overlay_labels(&w.g), ["A", "C", "D"]);
    w.click("Show A trace");
    w.click("Show E trace");
    let (_, named) = w.g.take_trace_choice().expect("a choice");
    assert!(named["B"], "a place is left for it");
    w.click("Show F trace");
    w.read("V", &volts(&[]));
    assert_eq!(drawn_overlay_labels(&w.g), ["F", "C", "D", "E"]);
}

/// Of two sets of values under one mode name, a choice is of one alone, the
/// whole of it: the one sent, or where the line switched is still in view
/// from the other, that one.
#[test]
fn a_choice_names_one_set_and_the_whole_of_it() {
    let comparison = [("COMP High", "V"), ("COMP Low", "V")];
    let min_max = [("Max", "V"), ("Average", "V"), ("Min", "V")];
    let lines = |lines: &[(&str, bool)]| -> BTreeMap<String, bool> {
        lines.iter().map(|&(l, on)| (l.to_owned(), on)).collect()
    };
    let both = || {
        let mut w = Window::new(1400.0, "V", &comparison);
        for _ in 0..5 {
            w.read("V", &min_max);
        }
        w.settle();
        let left = ["Min", "COMP Low", "Max", "Average"];
        assert_eq!(drawn_overlay_labels(&w.g), left);
        w
    };
    let mut w = both();
    w.click("Show Max trace");
    let (_, named) = w.g.take_trace_choice().expect("a choice");
    let max_off = lines(&[("Max", false), ("Average", true), ("Min", true)]);
    assert_eq!(named, max_off);
    for _ in 0..5 {
        w.read("V", &comparison);
    }
    let drawn = drawn_overlay_labels(&w.g);
    assert_eq!(drawn, ["COMP High", "COMP Low", "Average"]);

    let mut w = both();
    w.click("Show COMP Low trace");
    let (_, named) = w.g.take_trace_choice().expect("a choice");
    assert_eq!(named, lines(&[("COMP High", true), ("COMP Low", false)]));
    let left = ["Min", "Max", "Average"];
    assert_eq!(drawn_overlay_labels(&w.g), left);
}

/// One that stopped for good holds no place from a value being sent, nor
/// takes it back.
#[test]
fn a_value_that_stopped_gives_its_place_up() {
    let mut w = Window::new(1400.0, "V", &volts(&[]));
    for _ in 0..30 {
        w.read("V", &volts(&["B"]));
    }
    let after = ["A", "E", "C", "D"];
    assert_eq!(drawn_overlay_labels(&w.g), after);
    for _ in 0..5 {
        w.read("V", &volts(&[]));
    }
    assert_eq!(drawn_overlay_labels(&w.g), after);
}

#[test]
fn the_list_buttons_arrow_draws() {
    let font = egui::FontSelection::Style(egui::TextStyle::Button);
    assert_glyphs_drawn(font, &["\u{23F7}"]);
}
