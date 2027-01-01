use super::*;
use crate::app::test_support::{
    ColumnSeen, Columns, headless_frame, headless_run, on_threads, test_app,
};
use crate::layout::{Scrolled, found, set_room};
use crate::settings::Settings;
use crate::settings::layouts::MAX_COLUMNS;
use eframe::egui::ViewportInfo;

/// Specifications hidden draws no section, so the wide column draws no
/// separator for it either, though the meter has a manual to link.
#[test]
fn hidden_specifications_take_no_separator() {
    let mut app = test_app();
    app.settings.shared.device_family = "ut61eplus".to_string();
    assert!(app.manual_url().is_some(), "the UT61E+ links its manual");
    assert!(app.specs_shown());
    app.settings.set_shown(Panel::Specifications, false);
    assert!(!app.specs_shown());
}

/// With panels to go back to, the big meter goes round three steps.
/// A layout showing neither the graph nor the recording is the big
/// meter already: the round is to the reading alone and back, and the
/// layout's panels stay as they were set.
#[test]
fn the_big_meter_round_follows_the_layout() {
    let mut app = crate::app::test_support::test_app();
    let round = |app: &mut App| {
        app.cycle_big_meter();
        app.big_meter_mode
    };
    assert_eq!(round(&mut app), BigMeterMode::Full);
    assert_eq!(round(&mut app), BigMeterMode::Minimal);
    assert_eq!(round(&mut app), BigMeterMode::Off);

    for panel in [Panel::Graph, Panel::Recording, Panel::Statistics] {
        app.settings.set_shown(panel, false);
    }
    assert!(app.meter_only());
    assert_eq!(round(&mut app), BigMeterMode::Minimal);
    assert_eq!(round(&mut app), BigMeterMode::Off);
    assert!(!app.settings.shows(Panel::Graph), "nothing is shown again");
    assert!(!app.settings.shows(Panel::Statistics));
    assert!(app.settings.shows(Panel::Specifications));
}

/// The ids of the buttons named `labels`, in `app`'s window at `width`.
fn button_ids(app: &mut App, width: f32, labels: &[&str]) -> Vec<Option<egui::accesskit::NodeId>> {
    let ctx = crate::app::styled_context();
    ctx.enable_accesskit();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 640.0));
    let mut tree = Vec::new();
    for _ in 0..3 {
        let out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
            let ctx = ui.ctx().clone();
            app.show_window(ui, &ctx);
        });
        tree = crate::app::test_support::a11y(&out).0;
    }
    labels
        .iter()
        .map(|label| {
            tree.iter()
                .find(|(_, n)| n.label() == Some(label))
                .map(|(id, _)| *id)
        })
        .collect()
}

/// Each panel's buttons are the same widgets to
/// egui on either side of the width that restacks the window, so a focus
/// or an open menu on one stays where it was.
#[test]
fn the_panels_keep_their_ids_across_the_layouts() {
    let labels = ["Scale", "Mean", "Mark"];
    let mut app = session_app(Settings::default(), true, 0);
    let narrow = button_ids(&mut app, 699.0, &labels);
    let wide = button_ids(&mut app, 700.0, &labels);
    assert!(narrow.iter().all(Option::is_some), "drawn: {narrow:?}");
    assert_eq!(narrow, wide);
}

/// With all there is to open open, each part takes the room it was
/// measured to at either density: one drawn over that panics
/// ([`crate::layout`]).
#[test]
fn everything_open_is_drawn_as_measured() {
    for density in [
        crate::settings::Density::Compact,
        crate::settings::Density::Touch,
    ] {
        for editor in [App::toggle_transform_editor, App::toggle_alarm_editor] {
            for lines in [false, true] {
                let settings = Settings {
                    density: Some(density),
                    ..Settings::default()
                };
                let mut app = session_app(settings, true, 3);
                editor(&mut app);
                app.graph.show_histogram = true;
                app.graph.cursors.active = true;
                app.graph.show_ref_line = lines;
                app.graph.show_envelope = lines;
                for width in (320..=1300).step_by(140) {
                    run_layout_of(&mut app, width as f32, 700.0);
                }
            }
        }
    }
}

/// Lay the window out at `width` x `height` as a frame does — top bar
/// pinned outside the scrollers, then the wide or narrow layout — and
/// return the last frame's scrollers. Three frames because a scroll area
/// sizes itself from the state the previous one left.
fn run_layout(width: f32, height: f32) -> Columns {
    run_layout_with(width, height, Settings::default())
}

/// As [`run_layout`], with the panels the given settings show.
fn run_layout_with(width: f32, height: f32, settings: Settings) -> Columns {
    run_layout_as(width, height, settings, true)
}

/// As [`run_layout_with`]; `record` says whether the session's samples
/// are a recording or, with nothing recorded, the graph's history.
fn run_layout_as(width: f32, height: f32, settings: Settings, record: bool) -> Columns {
    run_layout_marked(width, height, settings, record, 0)
}

/// As [`run_layout_as`], with `markers` markers in the Markers list.
fn run_layout_marked(
    width: f32,
    height: f32,
    settings: Settings,
    record: bool,
    markers: u64,
) -> Columns {
    let mut app = session_app(settings, record, markers);
    run_layout_of(&mut app, width, height)
}

/// An app on `settings` with a session's worth of data and `markers`
/// markers; `record` says whether the samples are a recording.
fn session_app(settings: Settings, record: bool, markers: u64) -> App {
    let settings = Settings {
        // No acquisition thread: this is about layout only.
        auto_connect: false,
        ..settings
    };
    let mut app = App::from_settings(settings, dmm_lib::Clock::real());
    // A session's worth of data: only then does the graph draw its traces
    // and the recording its sample log — or the line saying Export… saves
    // the graph's samples — and only then does the split fill its
    // allocation to the last pixel, the case where a stray fraction of
    // content would raise a scrollbar on a window that fits.
    let m = dmm_lib::measurement::Measurement::test_fixture(
        dmm_lib::measurement::MeasuredValue::Normal(1.234),
        "V",
        dmm_lib::flags::StatusFlags::default(),
    );
    if record {
        app.capture.recording.toggle(app.clock.now());
    }
    for _ in 0..50 {
        app.graph.push(
            1.234,
            std::time::Instant::now(),
            "DC V",
            "V",
            Some("  1.234"),
        );
        app.capture.recording.push(&m, 0);
    }
    for i in 0..markers {
        let at = m.timestamp + std::time::Duration::from_millis(i);
        let _ = app
            .markers
            .add(at, std::time::SystemTime::now(), "1.234 V".to_string());
    }
    app.last_measurement = Some(m);
    app
}

/// The scrollers of `app`'s window laid out at `width` x `height`.
fn run_layout_of(app: &mut App, width: f32, height: f32) -> Columns {
    let ctx = crate::app::styled_context();
    crate::app::appearance::install_styles(&ctx, app.settings.density(), 1.0);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height));
    // Three frames because a scroll area sizes itself from the state
    // the previous one left, and as many again for a column that sizes
    // its graph from what the panels under it measured.
    for _ in 0..6 {
        headless_frame(&ctx, Some(screen), None, vec![], |ui| {
            let ctx = ui.ctx().clone();
            app.show_window(ui, &ctx);
        });
    }

    Columns::drawn(app, &ctx)
}

/// Settings whose layout of `columns` columns has `placed`, each panel
/// with its column, top to bottom, and `hidden` unticked.
fn arranged(columns: usize, placed: &[(Panel, usize)], hidden: &[Panel]) -> Settings {
    use crate::settings::layouts::Placed;
    let mut settings = Settings::default();
    let layout = &mut settings.layouts.all_mut()[columns - 1];
    layout.panels = placed
        .iter()
        .map(|&(panel, column)| Placed {
            panel,
            column,
            shown: !hidden.contains(&panel),
        })
        .collect();
    assert_eq!(layout.panels.len(), Panel::ALL.len(), "every panel placed");
    settings
}

/// The reading is drawn at the size its layout asks for, as far as
/// its column's width allows: twice the standard in a column with the
/// room, less in the 300 pt side column, and no smaller than standard
/// for asking.
#[test]
fn the_reading_takes_its_layouts_size_within_its_columns_width() {
    let base = display::BASE_READING_FONT_SIZE;
    let drawn = |settings: Settings, pct: u32, width: f32| {
        let mut settings = settings;
        for layout in settings.layouts.all_mut() {
            layout.reading_zoom_pct = pct;
        }
        let mut app = session_app(settings, true, 0);
        run_layout_of(&mut app, width, 800.0);
        app.reading_size_drawn
    };
    let above_graph = || {
        arranged(
            3,
            &[
                (Specs, 0),
                (Stats, 0),
                (Reading, 1),
                (Graph, 1),
                (Recording, 2),
            ],
            &[],
        )
    };
    assert_eq!(drawn(above_graph(), 100, 1400.0), base);
    assert_eq!(drawn(above_graph(), 200, 1400.0), 2.0 * base);
    // The default first column: the width decides.
    let side = drawn(Settings::default(), 300, 1400.0);
    assert!(base < side && side < 3.0 * base, "{side}");
    assert_eq!(drawn(Settings::default(), 100, 1400.0), base);

    // Turned back down, the reading has its standard form again: the
    // size it was last drawn at counts for no more than is asked for.
    let mut settings = above_graph();
    settings.layouts.all_mut()[2].reading_zoom_pct = 300;
    let mut app = session_app(settings, true, 0);
    run_layout_of(&mut app, 1400.0, 520.0);
    assert_eq!(app.reading_size_drawn, 3.0 * base);
    app.settings.layouts.all_mut()[2].reading_zoom_pct = 100;
    run_layout_of(&mut app, 1400.0, 520.0);
    assert_eq!(
        app.reading_size_drawn, base,
        "the full form, at its standard size"
    );
}

/// Every column of `columns` fits its viewport, and the one that takes
/// the spare height fills it: no scrollbar, and no gap under the last
/// panel.
fn assert_columns_fit(name: &str, columns: &Columns, graph_shown: bool) {
    let all = std::iter::once(&columns.reading)
        .chain(&columns.graph)
        .chain(&columns.rest);
    for (i, column) in all.enumerate() {
        assert_no_scrollbar(&format!("{name}, column {i}"), column);
    }
    if !graph_shown {
        // The recording's log is as tall as its rows, not as its column.
        return;
    }
    let stretch = columns.graph.as_ref().unwrap_or(&columns.reading);
    assert!(
        stretch.content_size.y > stretch.inner_rect.height() - 1.5,
        "{name}: content {} leaves a gap in the {} viewport",
        stretch.content_size.y,
        stretch.inner_rect.height(),
    );
}

use Panel::{Graph, Reading, Recording, Specifications as Specs, Statistics as Stats};

/// A name, each panel with its column, top to bottom, and the panels
/// unticked.
type Arrangement = (&'static str, &'static [(Panel, usize)], &'static [Panel]);

/// A column dragged to its least width still holds what it draws:
/// nothing runs past its edge, whichever panels it has and whichever
/// forms they take at that height.
#[test]
fn a_column_at_its_least_width_holds_its_content() {
    let arrangements: [Arrangement; 3] = [
        (
            "the recording under the reading",
            &[
                (Reading, 0),
                (Specs, 0),
                (Stats, 0),
                (Recording, 0),
                (Graph, 1),
            ],
            &[],
        ),
        (
            "the defaults",
            &[
                (Reading, 0),
                (Specs, 0),
                (Stats, 0),
                (Graph, 1),
                (Recording, 1),
            ],
            &[],
        ),
        (
            "the graph under the reading",
            &[
                (Reading, 0),
                (Specs, 0),
                (Stats, 0),
                (Graph, 0),
                (Recording, 1),
            ],
            &[],
        ),
    ];
    for (name, placed, hidden) in arrangements {
        for density in [
            crate::settings::Density::Compact,
            crate::settings::Density::Touch,
        ] {
            for height in [1000.0, 480.0] {
                let mut settings = Settings {
                    density: Some(density),
                    ..arranged(2, placed, hidden)
                };
                settings.layouts.all_mut()[1].column_widths = vec![180.0, 180.0];
                let mut app = session_app(settings, true, 3);
                let columns = run_layout_of(&mut app, 900.0, height);
                let all = std::iter::once(&columns.reading)
                    .chain(&columns.graph)
                    .chain(&columns.rest);
                for (i, column) in all.enumerate() {
                    assert!(
                        column.content_size.x <= column.inner_rect.width() + 0.5,
                        "{name}, {density:?}, {height} high, column {i}: content {} wide \
                         in {}",
                        column.content_size.x,
                        column.inner_rect.width()
                    );
                }
            }
        }
    }
}

/// Beside no graph the specifications are in full from the height that
/// takes, with nothing left over under them. As the meter steps between two
/// ranges, one with more to say than the other, they stay as they are.
#[test]
fn the_specifications_are_in_full_where_they_fit() {
    use dmm_lib::specs::{AccuracyBand, SpecInfo};
    const BAND: AccuracyBand = AccuracyBand {
        freq_range: Some("45Hz~1kHz"),
        accuracy: "0.8%+10",
    };
    static SHORT: SpecInfo = SpecInfo {
        resolution: "0.01V",
        accuracy: &[BAND],
    };
    static TALL: SpecInfo = SpecInfo {
        resolution: "0.01V",
        accuracy: &[BAND, BAND, BAND, BAND],
    };
    // Whether they are, and how far down the column goes.
    let draw = |(ctx, app): &mut (egui::Context, App), spec, height: f32| {
        app.last_measurement.as_mut().unwrap().spec = Some(spec);
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, height));
        let out = headless_frame(ctx, Some(area), None, vec![], |ui| {
            app.show_column(ui, 0, &[Reading, Specs, Stats]);
        });
        let texts = crate::app::test_support::drawn_texts(&out);
        let ends = texts.iter().map(|t| t.pos.y + t.galley.rect.bottom());
        let [.., specs] = ColumnSeen::drawn(ctx, 0).unwrap().forms();
        (specs == Some("full"), ends.fold(0.0, f32::max))
    };
    let window = || {
        let app = session_app(Settings::default(), false, 0);
        (crate::app::styled_context(), app)
    };
    let least = |spec| {
        let heights: Vec<f32> = (100..1200).map(|h| h as f32).collect();
        let first = heights.partition_point(|h| !draw(&mut window(), spec, *h).0);
        let first = heights[first];
        let left = first - draw(&mut window(), spec, first).1;
        assert!((0.0..15.0).contains(&left), "{left} of {first} left over");
        first
    };
    let (short, tall) = (least(&SHORT), least(&TALL));
    assert!(short + 30.0 < tall, "{short} {tall}");
    for (height, from_then_on) in [(tall, true), (tall - 1.0, false)] {
        let mut window = window();
        assert!(draw(&mut window, &SHORT, height).0, "the first seen");
        for spec in [&TALL, &SHORT, &TALL, &SHORT] {
            let full = draw(&mut window, spec, height).0;
            assert_eq!(full, from_then_on, "at {height}");
        }
    }
}

/// Under the open settings the forms keep the height the columns have
/// with them closed, and still follow the window: one narrowed there
/// gets the forms of its new width.
#[test]
fn the_forms_follow_the_window_under_the_open_settings() {
    let mut app = session_app(Settings::default(), true, 0);
    app.settings_open = true;
    let reading_full = |app: &mut App, width| {
        let columns = run_layout_of(app, width, 480.0);
        columns.seen[0].expect("the column was drawn").reading == Some("full")
    };
    assert!(!reading_full(&mut app, 650.0));
    assert!(reading_full(&mut app, 320.0), "too narrow for the one line");
}

/// Whatever the arrangement, the column's width and height, the
/// density and the reading's sub-values, the forms are a fair use of
/// the column: nothing past its edge, no full form taken out of a log
/// or a graph left a sliver, and no panel kept short beside a log or
/// a graph with room to give.
#[test]
fn the_forms_are_reasonable_at_any_size() {
    let arrangements: [Arrangement; 5] = [
        (
            "the specifications under the recording",
            &[
                (Reading, 0),
                (Stats, 0),
                (Recording, 0),
                (Specs, 0),
                (Graph, 1),
            ],
            &[],
        ),
        (
            "the recording under the reading",
            &[
                (Reading, 0),
                (Specs, 0),
                (Stats, 0),
                (Recording, 0),
                (Graph, 1),
            ],
            &[],
        ),
        (
            "the graph under the reading",
            &[
                (Reading, 0),
                (Specs, 0),
                (Stats, 0),
                (Graph, 0),
                (Recording, 1),
            ],
            &[],
        ),
        (
            "everything but the reading on the right",
            &[
                (Reading, 0),
                (Specs, 1),
                (Stats, 1),
                (Graph, 1),
                (Recording, 1),
            ],
            &[],
        ),
        (
            "the statistics with the recording",
            &[
                (Reading, 0),
                (Specs, 0),
                (Graph, 0),
                (Stats, 1),
                (Recording, 1),
            ],
            &[],
        ),
    ];
    let mut cases = Vec::new();
    for arrangement in arrangements {
        for density in [
            crate::settings::Density::Compact,
            crate::settings::Density::Touch,
        ] {
            for side in [180.0, 240.0, 300.0, 420.0] {
                for subs in [0, 3] {
                    cases.push((arrangement, density, side, subs));
                }
            }
        }
    }
    let checked = on_threads(&cases, |&((name, placed, hidden), density, side, subs)| {
        let mut checked = 0;
        // The forms a column has when it is as low as can be.
        let mut lowest = [None; 3];
        for height in [160.0, 360.0, 480.0, 600.0, 760.0, 940.0, 1200.0] {
            let mut settings = Settings {
                density: Some(density),
                ..arranged(2, placed, hidden)
            };
            settings.layouts.all_mut()[1].column_widths = vec![side, side];
            let mut app = session_app(settings, true, 0);
            if let Some(m) = app.last_measurement.as_mut() {
                m.aux_values = (0..subs)
                    .map(|i| dmm_lib::measurement::AuxValue {
                        label: format!("Sub {i}").into(),
                        value: dmm_lib::measurement::MeasuredValue::Normal(59.962),
                        unit: "Hz".into(),
                        display_raw: Some("59.962".to_string()),
                        elapsed_secs: None,
                    })
                    .collect();
            }
            let columns = run_layout_of(&mut app, 1000.0, height);
            let at = format!(
                "{name}, {density:?}, {side} wide side column, {height} high, \
                 {subs} sub-values"
            );
            let all = std::iter::once(&columns.reading)
                .chain(&columns.graph)
                .chain(&columns.rest);
            for (i, column) in all.enumerate() {
                assert!(
                    column.content_size.x <= column.inner_rect.width() + 0.5,
                    "{at}, column {i}: content {} wide in {}",
                    column.content_size.x,
                    column.inner_rect.width()
                );
            }
            for (c, seen) in columns.seen.iter().enumerate() {
                let Some(seen) = *seen else {
                    continue;
                };
                if height == 160.0 {
                    lowest[c] = Some(seen.forms());
                }
                let (forms, lowest) = (seen.forms(), lowest[c].unwrap());
                let room = seen.graph.unwrap_or(0.0) + seen.recording.unwrap_or(0.0);
                let panels: Vec<Panel> = placed
                    .iter()
                    .filter(|(_, column)| *column == c)
                    .map(|(panel, _)| *panel)
                    .filter(|panel| app.draws(*panel))
                    .collect();
                let graph = panels.contains(&Graph);
                let comfort = match (graph, panels.contains(&Recording)) {
                    (true, true) => GRAPH_COMFORT + 120.0,
                    (true, false) => GRAPH_COMFORT,
                    (false, _) => RECORDING_COMFORT,
                };
                // A form taken for its height: the graph and
                // the log keep most of their comfortable one.
                if forms != lowest {
                    // The reading's column is the first here: a form
                    // taken for the room does not make it scroll.
                    if c == 0 {
                        assert_no_scrollbar(&at, &columns.reading);
                    }
                    assert!(
                        room >= 0.5 * comfort,
                        "{at}, column {c}: {forms:?} leaves the stretch part {room}"
                    );
                }
                // A panel kept short: the stretch part has
                // no more than its comfort and that panel's
                // full form to give.
                let [reading, stats, specs] = forms;
                let short = reading == Some("short")
                    || stats == Some("lines")
                    || (!graph && specs == Some("line"));
                if short {
                    assert!(
                        room <= comfort + 260.0,
                        "{at}, column {c}: {forms:?} with {room} left to the \
                         stretch part"
                    );
                }
                checked += 1;
            }
        }
        checked
    });
    let checked: usize = checked.into_iter().sum();
    assert!(checked > 500, "{checked}");
}

/// The panels of a column take their full forms one at a time as it
/// gets taller, the reading first; and a column too narrow for the
/// one-line reading has the full one at any height.
#[test]
fn a_columns_forms_follow_its_room() {
    let forms = |panels: &[Panel], width: f32, height: f32, subs: usize| {
        let mut app = session_app(Settings::default(), true, 0);
        let m = app.last_measurement.as_mut().expect("a reading");
        let sub = dmm_lib::measurement::AuxValue {
            label: "Sub".into(),
            value: dmm_lib::measurement::MeasuredValue::Normal(59.962),
            unit: "Hz".into(),
            display_raw: Some("59.962".to_string()),
            elapsed_secs: None,
        };
        m.aux_values = vec![sub; subs];
        let ctx = crate::app::styled_context();
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height));
        headless_frame(&ctx, Some(area), None, vec![], |ui| {
            app.show_column(ui, 0, panels);
        });
        ColumnSeen::drawn(&ctx, 0)
            .expect("drawn")
            .forms()
            .map(|f| f.unwrap_or("none"))
    };
    /// The forms in turn as a column gets taller.
    type Steps<'a> = &'a [[&'a str; 3]];
    let steps = |panels: &[Panel], width, expect: Steps<'_>| {
        let heights: Vec<_> = (100..=1200).step_by(10).collect();
        let mut all = on_threads(&heights, |h| forms(panels, width, *h as f32, 0));
        all.dedup();
        assert_eq!(all, expect, "{panels:?} at {width}");
    };
    let (lines, table) = (["full", "lines", "none"], ["full", "columns", "none"]);
    let short = ["short", "lines", "none"];
    // A column of their own: the reading is full at any height.
    let alone = [Reading, Specs, Stats];
    steps(&alone, 500.0, &[lines, table]);
    let with_log = [Reading, Specs, Stats, Recording];
    steps(&with_log, 500.0, &[short, lines, table]);
    let with_graph = [Reading, Specs, Stats, Graph, Recording];
    steps(&with_graph, 500.0, &[short, lines, table]);
    // Too narrow for the one line; and the lines fold past the table's
    // height at one of the widths.
    for panels in [&with_log[..], &with_graph] {
        steps(panels, 200.0, &[lines, ["full", "stacked", "none"]]);
        steps(panels, 300.0, &[lines, table]);
    }
    // A reading with sub-values asks for more.
    let full_from = |subs| {
        let full = |h: &u32| forms(&with_log, 500.0, *h as f32, subs)[0] == "full";
        (100..=1200).step_by(10).find(full).expect("full")
    };
    let (none, three) = (full_from(0), full_from(3));
    assert!(none < three, "full from {none} and {three}");
}

/// The arrangements a user can make in the two-column layout, each in
/// a window with room for it: the graph fills what the panels around it
/// leave, wherever they are.
#[test]
fn two_column_arrangements_fit_without_a_scrollbar() {
    let arrangements: [Arrangement; 7] = [
        (
            "the reading on the right",
            &[
                (Graph, 0),
                (Recording, 0),
                (Reading, 1),
                (Specs, 1),
                (Stats, 1),
            ],
            &[],
        ),
        (
            "statistics between the graph and the recording",
            &[
                (Reading, 0),
                (Specs, 0),
                (Graph, 1),
                (Stats, 1),
                (Recording, 1),
            ],
            &[],
        ),
        (
            "statistics under the recording",
            &[
                (Reading, 0),
                (Specs, 0),
                (Graph, 1),
                (Recording, 1),
                (Stats, 1),
            ],
            &[],
        ),
        (
            "the recording above the graph",
            &[
                (Reading, 0),
                (Specs, 0),
                (Stats, 0),
                (Recording, 1),
                (Graph, 1),
            ],
            &[],
        ),
        (
            "the reading under the graph",
            &[
                (Specs, 0),
                (Stats, 0),
                (Graph, 1),
                (Reading, 1),
                (Recording, 1),
            ],
            &[],
        ),
        (
            "the graph hidden",
            &[
                (Reading, 0),
                (Specs, 0),
                (Stats, 0),
                (Graph, 1),
                (Recording, 1),
            ],
            &[Graph],
        ),
        (
            "the recording alone beside everything",
            &[
                (Reading, 0),
                (Specs, 0),
                (Stats, 0),
                (Graph, 0),
                (Recording, 1),
            ],
            &[],
        ),
    ];
    for (name, placed, hidden) in arrangements {
        for (width, height) in [(1000.0, 640.0), (760.0, 900.0)] {
            let mut app = session_app(arranged(2, placed, hidden), true, 3);
            let columns = run_layout_of(&mut app, width, height);
            assert_columns_fit(
                &format!("{name} at {width} x {height}"),
                &columns,
                !hidden.contains(&Graph),
            );
        }
    }
}

/// The one-column layout in any order, on a phone held upright.
#[test]
fn one_column_arrangements_fit_without_a_scrollbar() {
    let arrangements: [Arrangement; 3] = [
        (
            "the graph on top",
            &[
                (Graph, 0),
                (Reading, 0),
                (Stats, 0),
                (Recording, 0),
                (Specs, 0),
            ],
            &[],
        ),
        (
            "the recording first",
            &[
                (Recording, 0),
                (Reading, 0),
                (Graph, 0),
                (Stats, 0),
                (Specs, 0),
            ],
            &[],
        ),
        (
            "the recording hidden",
            &[
                (Reading, 0),
                (Graph, 0),
                (Specs, 0),
                (Stats, 0),
                (Recording, 0),
            ],
            &[Recording],
        ),
    ];
    for (name, placed, hidden) in arrangements {
        for density in [
            crate::settings::Density::Compact,
            crate::settings::Density::Touch,
        ] {
            let settings = Settings {
                density: Some(density),
                ..arranged(1, placed, hidden)
            };
            let mut app = session_app(settings, true, 3);
            let columns = run_layout_of(&mut app, 457.0, 940.0);
            assert!(columns.graph.is_none() && columns.rest.is_empty());
            assert_columns_fit(&format!("{name}, {density:?}"), &columns, true);
        }
    }
}

/// Three columns: the graph between the reading and a recording column
/// at its least width, in both densities; and everything stacked in
/// one column of the three, which draws as one.
#[test]
fn three_column_arrangements_fit_without_a_scrollbar() {
    let apart: &[(Panel, usize)] = &[
        (Reading, 0),
        (Specs, 0),
        (Stats, 0),
        (Graph, 1),
        (Recording, 2),
    ];
    for density in [
        crate::settings::Density::Compact,
        crate::settings::Density::Touch,
    ] {
        let mut settings = Settings {
            density: Some(density),
            ..arranged(3, apart, &[])
        };
        settings.layouts.all_mut()[2].column_widths[2] = SIDE_PANEL_MIN_WIDTH;
        let mut app = session_app(settings, true, 3);
        let columns = run_layout_of(&mut app, 1600.0, 900.0);
        assert_eq!(columns.rest.len(), 1, "three columns drawn");
        let recording = &columns.rest[0];
        assert_eq!(recording.inner_rect.width().round(), 180.0 - 16.0 - 1.0);
        assert_columns_fit(&format!("apart, {density:?}"), &columns, true);
    }

    let stacked: Vec<(Panel, usize)> = Panel::ALL.into_iter().map(|p| (p, 2)).collect();
    let mut app = session_app(arranged(3, &stacked, &[]), true, 3);
    let columns = run_layout_of(&mut app, 1600.0, 900.0);
    assert!(columns.graph.is_none() && columns.rest.is_empty());
    assert_eq!(columns.reading.inner_rect.width().round(), 1600.0 - 16.0);
    assert_columns_fit("one column of three", &columns, true);
}

/// A window too short for an arrangement scrolls its columns, and the
/// frames settle.
#[test]
fn a_short_window_scrolls_and_the_frames_settle() {
    let placed: &[(Panel, usize)] = &[
        (Reading, 0),
        (Specs, 0),
        (Graph, 1),
        (Stats, 1),
        (Recording, 1),
    ];
    let settings = Settings {
        density: Some(crate::settings::Density::Touch),
        ..arranged(2, placed, &[])
    };
    let mut app = session_app(settings, true, 3);
    let columns = run_layout_of(&mut app, 800.0, 360.0);
    let graph = columns.graph.expect("two columns");
    assert!(graph.content_size.y > graph.inner_rect.height() + 1.0);
    let again = run_layout_of(&mut app, 800.0, 360.0);
    assert_eq!(again.seen, columns.seen);
}

/// A column whose content is no taller than its viewport: egui raises a
/// scrollbar — and starts taking the wheel — the moment it is taller.
fn assert_no_scrollbar(name: &str, column: &Scrolled) {
    assert!(
        column.content_size.y <= column.inner_rect.height() + 0.01,
        "{name}: content {} taller than the {} viewport",
        column.content_size.y,
        column.inner_rect.height(),
    );
    assert_eq!(column.offset, egui::Vec2::ZERO, "{name} is scrolled");
}

/// The Markers list takes only the room the recording panel has, with a
/// recording's sample log after it or as the panel's last line.
#[test]
fn markers_fit_the_recording_panel_without_a_scrollbar() {
    for record in [false, true] {
        for (width, name) in [(1000.0, "wide"), (640.0, "narrow")] {
            let columns = run_layout_marked(width, 640.0, Settings::default(), record, 5);
            let column = columns.graph.as_ref().unwrap_or(&columns.reading);
            assert_no_scrollbar(&format!("{name}, record = {record}"), column);
        }
    }
}

/// A window with room for everything looks exactly as it did before the
/// columns became scrollable: no scrollbar over the reading or the graph,
/// and nothing scrolled out of sight at the top.
#[test]
fn a_wide_window_that_fits_shows_no_scrollbar_on_either_column() {
    let columns = run_layout(1000.0, 640.0);
    assert_no_scrollbar("the reading column", &columns.reading);
    assert_no_scrollbar(
        "the graph column",
        columns.graph.as_ref().expect("wide has a graph column"),
    );
}

/// With the recording panel hidden the graph is alone in the column and
/// sizes itself, so nothing downstream can absorb a pixel it overshoots by.
#[test]
fn a_wide_window_without_the_recording_panel_shows_no_scrollbar() {
    let columns = run_layout_with(
        1000.0,
        640.0,
        Settings::default().hiding(&[Panel::Recording]),
    );
    assert_no_scrollbar(
        "the graph column",
        columns.graph.as_ref().expect("wide has a graph column"),
    );
}

/// The histogram's band under the minimap is counted in the graph's own
/// height: alone in the narrow column, the graph has nothing after it to
/// absorb what it overshoots.
#[test]
fn a_histogram_band_without_the_recording_panel_shows_no_scrollbar() {
    let settings = Settings::default().hiding(&[Panel::Recording]);
    let mut app = session_app(settings, true, 0);
    app.graph.show_histogram = true;
    let columns = run_layout_of(&mut app, 454.0, 800.0);
    assert!(columns.graph.is_none(), "narrow has one column");
    assert!(app.graph.histogram_band_height(454.0) > 0.0, "a band");
    assert_no_scrollbar("the narrow column", &columns.reading);
}

/// The narrow column stacks the graph and recording below the reading, so
/// it is the one that has to fill its viewport exactly — the split is
/// handed the height that is left rather than reading the viewport itself.
#[test]
fn a_narrow_window_that_fits_shows_no_scrollbar() {
    let columns = run_layout(640.0, 640.0);
    assert_no_scrollbar("the narrow column", &columns.reading);
    assert!(columns.graph.is_none(), "narrow has one column");
}

/// The narrow layout's log takes the rest of its panel, as the wide
/// layout's does: a recording panel dragged tall shows more of the log,
/// down to the bottom of the window, and the column still fits.
#[test]
fn a_tall_recording_panel_in_the_narrow_layout_is_filled_by_its_log() {
    let mut settings = Settings::default();
    settings.set_recording_heights(500.0);
    let mut app = session_app(settings, true, 0);
    // A row a second, more than the panel holds.
    let mut m = app.last_measurement.clone().expect("a reading");
    for _ in 0..50 {
        m.timestamp += std::time::Duration::from_secs(1);
        m.wall_time = app.clock.wall_time_for(m.timestamp);
        app.capture.recording.push(&m, 0);
    }
    let ctx = crate::app::styled_context();
    ctx.enable_accesskit();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(454.0, 980.0));
    let mut tree = Vec::new();
    for _ in 0..3 {
        let out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
            let ctx = ui.ctx().clone();
            app.show_window(ui, &ctx);
        });
        tree = crate::app::test_support::a11y(&out).0;
    }
    let columns = Columns::drawn(&app, &ctx);
    assert!(columns.graph.is_none(), "narrow has one column");
    assert_no_scrollbar("the narrow column", &columns.reading);

    // The log's rows, each a time of day and its reading.
    let rows: Vec<egui::Rect> = tree
        .iter()
        .filter(|(_, n)| n.value().is_some_and(|v| v.contains(':')))
        .filter_map(|(_, n)| n.bounds())
        .map(crate::app::test_support::to_rect)
        .filter(|r| r.top() > screen.bottom() - 500.0)
        .collect();
    let top = rows.iter().map(|r| r.top()).fold(f32::INFINITY, f32::min);
    let bottom = rows.iter().map(|r| r.bottom()).fold(0.0, f32::max);
    assert!(
        bottom > screen.bottom() - 30.0,
        "the log ends at {bottom}, short of the window's {}",
        screen.bottom()
    );
    assert!(
        bottom - top > 400.0,
        "the log shows rows from {top} to {bottom} of a 500-point panel"
    );
}

/// With nothing recorded the panel shows one wrapped line instead of the
/// sample log, and the columns still fit without a scrollbar.
#[test]
fn a_session_with_nothing_recorded_shows_no_scrollbar() {
    let wide = run_layout_as(1000.0, 640.0, Settings::default(), false);
    assert_no_scrollbar("the reading column", &wide.reading);
    assert_no_scrollbar(
        "the graph column",
        wide.graph.as_ref().expect("wide has a graph column"),
    );
    let narrow = run_layout_as(640.0, 640.0, Settings::default(), false);
    assert_no_scrollbar("the narrow column", &narrow.reading);
}

/// Too short for the stack: the graph keeps its floor and the column grows
/// past the viewport, which is what hands the user a scrollbar and the
/// wheel instead of cropping the graph.
#[test]
fn a_window_too_short_for_the_stack_scrolls_the_column() {
    let columns = run_layout(640.0, 300.0);
    assert!(
        columns.reading.content_size.y > columns.reading.inner_rect.height() + 1.0,
        "content {} fits the {} viewport, so nothing would scroll",
        columns.reading.content_size.y,
        columns.reading.inner_rect.height(),
    );
}

/// The graph's toolbar takes the lines that were counted for it in a window
/// too low for more, also where the window's margins are no whole pixels.
#[test]
fn the_graphs_toolbar_is_as_high_as_counted() {
    use dmm_lib::measurement::{AuxValue, MeasuredValue, Measurement};
    let value = MeasuredValue::Normal(1.234);
    let mut reading = Measurement::test_fixture(value.clone(), "V", Default::default());
    let aux = |label: &'static str| AuxValue {
        label: label.into(),
        value: value.clone(),
        unit: "V".into(),
        display_raw: None,
        elapsed_secs: None,
    };
    reading.aux_values = ["Maximum", "Average", "Minimum", "Reference", "Delta"]
        .map(aux)
        .to_vec();
    let mut app = session_app(Settings::default(), true, 0);
    app.deliver(crate::app::connection::DmmMessage::Measurement(reading));
    let (mut lines, mut rest) = (Vec::new(), Vec::new());
    for pixels in [1.2, 1.3, 1.6, 2.0] {
        let ctx = crate::app::styled_context();
        ctx.set_pixels_per_point(pixels);
        // Either side of where its last line goes.
        for w in (5040..5100).step_by(2).map(|w| w as f32 / 10.0) {
            set_room(&ctx, "graph toolbar", Default::default());
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, 400.0));
            headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                let ctx = ui.ctx().clone();
                app.show_window(ui, &ctx);
            });
            let mut columns = (0..MAX_COLUMNS).filter_map(|i| found(&ctx, ("column", i)));
            let column = columns.next().expect("one column");
            let height = |panel: Panel| column.place(panel.key()).expect("drawn").h;
            let both = height(Panel::Graph) + height(Panel::Recording);
            let least = both - app.recording_panel.most_height;
            let toolbar = found(&ctx, "graph toolbar").expect("drawn");
            let toolbar = toolbar.place("toolbar").expect("placed").h;
            lines.push(toolbar.round() as i32);
            rest.push((least - toolbar).round() as i32);
        }
    }
    for heights in [&mut lines, &mut rest] {
        heights.sort_unstable();
        heights.dedup();
    }
    assert!(lines.len() > 1, "always {lines:?}");
    assert_eq!(rest.len(), 1, "{rest:?}");
}

/// One frame of [`App::track_layout`] in a `size` window (OS logical
/// points) at `zoom`, with the viewport state the backend reports. The
/// screen is in egui points, as egui-winit passes it: `size / zoom`.
fn track(app: &mut App, ctx: &egui::Context, size: [f32; 2], zoom: f32, info: ViewportInfo) {
    ctx.set_zoom_factor(zoom);
    // Twice: a zoom set between passes applies from the next one.
    for _ in 0..2 {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::Vec2::from(size) / zoom,
            )),
            viewports: std::iter::once((egui::ViewportId::ROOT, info.clone())).collect(),
            ..Default::default()
        };
        headless_run(ctx, raw, |ui| app.track_layout(ui));
    }
}

fn normal() -> ViewportInfo {
    ViewportInfo {
        maximized: Some(false),
        fullscreen: Some(false),
        minimized: Some(false),
        ..Default::default()
    }
}

/// A phone held sideways has the width for two columns: the reading
/// beside the graph, not above a graph that is under the bottom edge.
#[test]
fn a_landscape_phone_puts_the_reading_beside_the_graph() {
    let settings = Settings {
        density: Some(crate::settings::Density::Touch),
        ..Settings::default()
    };
    let mut app = session_app(settings, true, 0);
    let columns = run_layout_of(&mut app, 800.0, 360.0);
    let graph = columns.graph.expect("two columns");
    assert!(graph.inner_rect.width() >= 500.0, "{:?}", graph.inner_rect);
}

/// The side columns take their kept widths within the range a column
/// may have; a window too narrow for them and the flexible column's
/// least squeezes them, each by the same share of what it has to give.
#[test]
fn the_columns_share_the_window_width() {
    let ctx = crate::app::styled_context();
    let column_widths = |available: f32, wishes: &[f32], flexible: usize| {
        let ids: Vec<usize> = (0..wishes.len()).collect();
        let node = columns_node(available, &ids, flexible, wishes, |_, _, _| {});
        let mut widths = Vec::new();
        headless_frame(&ctx, None, None, vec![], |ui| {
            let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(available, 9.0));
            let mut app = App::from_settings(Settings::default(), dmm_lib::Clock::default());
            let layout = show(&mut app, ui, area, "columns", &node);
            let width = |i: &usize| layout.place(*i).unwrap().w.round();
            widths = ids.iter().map(width).collect();
        });
        widths
    };
    assert_eq!(column_widths(1000.0, &[240.0, 0.0], 1), [240.0, 760.0]);
    assert_eq!(column_widths(1000.0, &[0.0, 240.0], 0), [760.0, 240.0]);
    assert_eq!(column_widths(700.0, &[0.0], 0), [700.0]);
    // Out of range, as a hand-edited file can make them.
    assert_eq!(column_widths(1000.0, &[50.0, 0.0], 1), [180.0, 820.0]);
    assert_eq!(column_widths(1000.0, &[900.0, 0.0], 1), [480.0, 520.0]);
    // Squeezed: the flexible column keeps 300 pt.
    assert_eq!(column_widths(630.0, &[480.0, 0.0], 1), [330.0, 300.0]);
    assert_eq!(
        column_widths(1010.0, &[480.0, 0.0, 380.0], 1),
        [390.0, 300.0, 320.0]
    );
    // Nothing left to give: the side columns keep their least.
    assert_eq!(column_widths(400.0, &[480.0, 0.0], 1), [180.0, 220.0]);
}

/// `app`'s window at 1200 x 800 over `frames` frames of events; the
/// last frame's AccessKit tree.
fn wide_frames(
    app: &mut App,
    ctx: &egui::Context,
    frames: Vec<Vec<egui::Event>>,
) -> Vec<(egui::accesskit::NodeId, egui::accesskit::Node)> {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0));
    let mut tree = Vec::new();
    for events in frames {
        let out = headless_frame(ctx, Some(screen), None, events, |ui| {
            let ctx = ui.ctx().clone();
            app.show_window(ui, &ctx);
        });
        tree = crate::app::test_support::a11y(&out).0;
    }
    tree
}

/// The line between the columns is dragged to resize the side column,
/// within its range, and the width is the one the settings keep.
#[test]
fn dragging_the_column_edge_sets_the_kept_width() {
    use crate::app::test_support::{primary_button, to_rect};
    let mut app = session_app(Settings::default(), true, 0);
    let ctx = crate::app::styled_context();
    ctx.enable_accesskit();
    let tree = wide_frames(&mut app, &ctx, vec![vec![], vec![]]);
    let edge = tree
        .iter()
        .find(|(_, n)| n.label().is_some_and(|l| l.starts_with("Resize column")))
        .and_then(|(_, n)| n.bounds())
        .map(to_rect)
        .expect("the divider is in the tree");
    let before = app.settings.side_column_width();
    assert!((edge.center().x - before).abs() < 2.0, "{edge:?}");

    let from = edge.center();
    let to = from + egui::vec2(60.0, 0.0);
    wide_frames(
        &mut app,
        &ctx,
        vec![
            vec![egui::Event::PointerMoved(from)],
            vec![primary_button(from, true)],
            vec![egui::Event::PointerMoved(to)],
            vec![primary_button(to, false)],
            vec![],
        ],
    );
    assert_eq!(app.settings.side_column_width(), before + 60.0);

    // Far past the most a side column takes.
    let far = to + egui::vec2(600.0, 0.0);
    wide_frames(
        &mut app,
        &ctx,
        vec![
            vec![egui::Event::PointerMoved(to)],
            vec![primary_button(to, true)],
            vec![egui::Event::PointerMoved(far)],
            vec![primary_button(far, false)],
            vec![],
        ],
    );
    assert_eq!(app.settings.side_column_width(), SIDE_PANEL_MAX_WIDTH);
}

/// A window too narrow for the kept width draws the column narrower and
/// leaves the kept width alone, so widening the window gives it back.
#[test]
fn a_squeezed_column_keeps_its_width_in_the_settings() {
    let mut settings = Settings::default();
    settings.set_side_column_width(480.0);
    let mut app = session_app(settings, true, 0);
    let columns = run_layout_of(&mut app, 700.0, 640.0);
    assert_eq!(app.settings.side_column_width(), 480.0);
    assert!(columns.graph.is_some());
    let columns = run_layout_of(&mut app, 2000.0, 640.0);
    assert!(columns.reading.inner_rect.width() > 440.0);
}

/// A resized window is kept in OS logical points whatever the UI zoom;
/// the default size, the same size again, and a maximized, fullscreen,
/// minimized or big-meter window change nothing but the maximized flag.
#[test]
fn the_window_size_is_kept_only_when_the_user_picked_it() {
    let mut app = test_app();
    let ctx = crate::app::styled_context();

    track(
        &mut app,
        &ctx,
        crate::settings::DEFAULT_WINDOW_SIZE,
        1.0,
        normal(),
    );
    assert_eq!(app.settings.window_size, None);
    assert!(!app.settings_save_owed(), "the default size");

    track(&mut app, &ctx, [1300.0, 900.0], 1.5, normal());
    assert_eq!(
        app.settings.window_size,
        Some([1300.0, 900.0]),
        "zoom undone"
    );
    assert!(app.settings_save_owed(), "resized");
    track(&mut app, &ctx, [1300.0, 900.0], 1.0, normal());
    assert!(!app.settings_save_owed(), "a zoom change alone");

    let maximized = ViewportInfo {
        maximized: Some(true),
        ..normal()
    };
    track(&mut app, &ctx, [1920.0, 1080.0], 1.0, maximized);
    assert_eq!(app.settings.window_size, Some([1300.0, 900.0]));
    assert!(app.settings.window_maximized);
    assert!(app.settings_save_owed(), "maximized");

    for info in [
        ViewportInfo {
            fullscreen: Some(true),
            ..normal()
        },
        // Some platforms report a minimized maximized window as not
        // maximized.
        ViewportInfo {
            minimized: Some(true),
            ..normal()
        },
    ] {
        track(&mut app, &ctx, [640.0, 480.0], 1.0, info);
        assert_eq!(app.settings.window_size, Some([1300.0, 900.0]));
        assert!(app.settings.window_maximized);
        assert!(!app.settings_save_owed());
    }

    track(&mut app, &ctx, [1300.0, 900.0], 1.0, normal());
    assert!(!app.settings.window_maximized, "un-maximized");
    app.settings_save_owed();
    app.big_meter_mode = BigMeterMode::Minimal;
    track(&mut app, &ctx, [300.0, 200.0], 1.0, normal());
    assert_eq!(app.settings.window_size, Some([1300.0, 900.0]));
    assert!(!app.settings_save_owed(), "a big meter readout");
}
