use super::*;
use crate::app::connection::ConnectionState;
use crate::app::connection_issue::ConnectionIssue;
use crate::app::test_support::{AppRun, connected_to, drawn_texts};
use crate::app::toast::Toast;
use crate::display::ReadoutChoices;
use crate::settings::Density;
use dmm_lib::measurement::{AuxValue, MeasuredValue};
use dmm_lib::protocol::Choice;
use eframe::egui::{Rect, Vec2, accesskit, vec2};

/// What the floating window leaves the reading: a phone's own small window
/// and the one a double tap enlarges it to, at either of its shapes.
const PLACES: [(f32, f32); 4] = [
    (191.0, 107.0),
    (252.0, 108.0),
    (425.0, 239.0),
    (425.0, 182.0),
];

/// A meter in AC volts that can be switched, with sub-values `aux`.
fn meter(aux: &[(&'static str, &str, &'static str)]) -> App {
    let mut app = connected_to("ut61eplus");
    let m = app.last_measurement.as_mut().expect("a reading");
    m.mode = "AC V".into();
    m.range_label = "220V".into();
    m.flags.auto_range = true;
    m.value = MeasuredValue::Normal(118.66);
    m.display_raw = Some(" 118.66".to_owned());
    let row = |&(label, digits, unit): &(&'static str, &str, &'static str)| AuxValue {
        label: label.into(),
        value: MeasuredValue::Normal(digits.parse().unwrap()),
        unit: unit.into(),
        display_raw: Some(digits.to_owned()),
        elapsed_secs: None,
    };
    m.aux_values = aux.iter().map(row).collect();
    app
}

/// `app` floating in a window of this size, the frame's own margin off.
fn floating(mut app: App, (w, h): (f32, f32)) -> AppRun {
    app.floating = true;
    run(app, vec2(w, h) - Vec2::splat(2.0 * MARGIN))
}

fn run(app: App, size: Vec2) -> AppRun {
    let mut run = AppRun::new(app, size, |app, ui| {
        let ctx = ui.ctx().clone();
        app.apply_density(&ctx);
        let toast_top = app.show_window(ui, &ctx);
        app.show_over_window(ui, toast_top);
    });
    run.ctx.enable_accesskit();
    run.settle();
    run
}

/// The texts on screen and where, without what is scrolled out of view.
fn seen(run: &AppRun) -> Vec<(String, Rect)> {
    let texts = drawn_texts(&run.out).into_iter();
    texts
        .filter(|t| !t.galley.text().trim().is_empty() && t.opacity_factor > 0.0)
        .map(|t| (t.galley.text().to_owned(), t.visual_bounding_rect()))
        .filter(|(_, rect)| rect.is_positive() && run.screen().intersects(*rect))
        .collect()
}

/// No text runs out of the window or over another.
#[track_caller]
fn assert_whole(run: &AppRun, case: &str) {
    let seen = seen(run);
    for (i, (text, rect)) in seen.iter().enumerate() {
        let inside = run.screen().expand(1.0).contains_rect(*rect);
        assert!(inside, "{case}: {text:?} at {rect:?} in {:?}", run.size);
        for (other, over) in &seen[i + 1..] {
            let both = rect.shrink(1.0).intersect(over.shrink(1.0));
            assert!(!both.is_positive(), "{case}: {text:?} over {other:?}");
        }
    }
}

#[track_caller]
fn assert_says(run: &AppRun, text: &str, case: &str) {
    let seen = seen(run);
    assert!(
        seen.iter().any(|(t, _)| t.contains(text)),
        "{case}: {seen:?}"
    );
}

/// The reading, its unit and its mode, whole in every window and at every
/// zoom, density and language: the zoom does not reach the small window.
#[test]
fn the_reading_is_whole_whatever_the_settings() {
    for place in PLACES {
        for zoom in [30, 100, 200, 300] {
            for density in [Density::Compact, Density::Touch] {
                for language in ["en-US", "fr", "ja"] {
                    let mut app = meter(&[]);
                    app.settings.zoom_pct = zoom;
                    app.settings.density = Some(density);
                    app.l10n = crate::l10n::startup(language).into();
                    let run = floating(app, place);
                    let case = format!("{place:?} {zoom}% {density:?} {language}");
                    assert_eq!(run.ctx.zoom_factor(), 1.0, "{case}");
                    for text in ["118.66", "220V"] {
                        assert_says(&run, text, &case);
                    }
                    assert_whole(&run, &case);
                    assert_eq!(run.app.settings.zoom_pct, zoom);
                }
            }
        }
    }
}

/// The other things it can have to say are whole too: sub-values, a lost
/// connection under the last reading or with none, and no reading yet.
#[test]
fn every_state_is_whole() {
    for place in PLACES {
        let run = floating(meter(&[("Frequency", "50.00", "Hz")]), place);
        assert_says(&run, "50.00", "a sub-value");
        assert_whole(&run, "a sub-value");

        let timeout = || Some(ConnectionIssue::of(dmm_lib::error::Error::Timeout));
        let mut app = meter(&[]);
        app.connection.last_error = timeout();
        app.connection.waiting_timeouts = 2;
        let run = floating(app, place);
        let title = run.app.connection_notice().expect("a notice").title;
        assert_says(&run, "118.66", "lost");
        assert_says(&run, title.trim_end_matches('.'), "lost");
        assert_whole(&run, "lost");

        let mut app = meter(&[]);
        app.last_measurement = None;
        app.connection.last_error = timeout();
        let run = floating(app, place);
        assert_whole(&run, "lost, no reading");
        // There is no big meter to leave for the details.
        assert!(!run.texts().iter().any(|t| t.contains("big meter")));

        for state in [ConnectionState::Reconnecting, ConnectionState::Disconnected] {
            let mut app = meter(&[]);
            app.connection.state = state.clone();
            let run = floating(app, place);
            if state == ConnectionState::Reconnecting {
                assert_says(&run, "Reconnecting", "a link that went down");
            }
            assert_says(&run, "118.66", "the last reading");
            assert_whole(&run, &format!("{state:?}"));
        }

        let mut app = meter(&[]);
        app.last_measurement = None;
        let run = floating(app, place);
        assert_says(&run, crate::NO_DATA, "no reading");
        assert_whole(&run, "no reading");
    }
}

/// No touch reaches the window, so it offers nothing to press.
#[test]
fn nothing_is_there_to_press() {
    // Text takes a click too, to be selected.
    let buttons = |run: &AppRun| {
        let nodes = run.nodes.iter().filter(|(_, n)| {
            n.supports_action(accesskit::Action::Click) && n.role() != accesskit::Role::Label
        });
        nodes
            .map(|(_, n)| format!("{:?} {:?}", n.role(), n.label()))
            .collect::<Vec<_>>()
    };
    let switchable = || {
        let mut app = meter(&[("Frequency", "50.00", "Hz")]);
        let list = [1, 2].map(|id| Choice {
            id,
            label: "AC V".into(),
            current: id == 1,
        });
        app.offer(ReadoutChoices {
            mode: &list,
            range: &list,
            ..Default::default()
        });
        app
    };
    let mut minimal = switchable();
    minimal.big_meter_mode = BigMeterMode::Minimal;
    assert!(!buttons(&run(minimal, vec2(425.0, 239.0))).is_empty());
    for place in PLACES {
        assert_eq!(buttons(&floating(switchable(), place)), [""; 0]);
    }
}

/// A sub-value folded away that is over range is named all the same:
/// nothing else says so.
#[test]
fn a_folded_warning_is_named() {
    let rows = [
        "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "DC V",
    ];
    let rows = rows.map(|label| (label, "1.00", "V"));
    let mut app = meter(&rows);
    app.last_measurement.as_mut().unwrap().aux_values[11].value = MeasuredValue::Overload;
    let run = floating(app, PLACES[0]);
    assert_says(&run, "DC V OL", "a folded warning");
}

/// Leaving the floating window finds the app as it was: its mode, its
/// layout, the dialog that was open and a message raised meanwhile.
#[test]
fn the_window_comes_back_as_it_was() {
    let owned = |labels: Vec<&str>| labels.into_iter().map(str::to_owned).collect::<Vec<_>>();
    for mode in [BigMeterMode::Off, BigMeterMode::Full, BigMeterMode::Minimal] {
        let mut app = meter(&[]);
        app.big_meter_mode = mode;
        app.settings.zoom_pct = 150;
        app.shortcut_help.open = true;
        let whole = vec2(685.0, 1410.0);
        let mut run = run(app, whole);
        let before = (
            owned(run.labels()),
            serde_json::to_value(&run.app.settings).unwrap(),
        );

        run.app.floating = true;
        run.size = vec2(179.0, 95.0);
        run.settle();
        run.app.toasts.push(Toast::info("Saved meanwhile"));
        run.settle();
        assert!(run.app.meter_only());
        assert!(
            !run.says("Saved meanwhile") && !run.has("Close"),
            "{mode:?}"
        );

        run.app.floating = false;
        run.size = whole;
        run.settle();
        assert!(run.says("Saved meanwhile"), "{mode:?}");
        run.app.toasts = Default::default();
        run.settle();
        let after = (
            owned(run.labels()),
            serde_json::to_value(&run.app.settings).unwrap(),
        );
        assert_eq!(after, before, "{mode:?}");
        assert!(run.app.shortcut_help.open && run.app.big_meter_mode == mode);
        assert_eq!(run.ctx.zoom_factor(), 1.5);
    }
}

/// The margin is the floating window's own, whatever the screen's corners and
/// the system's bars take from the whole one.
#[test]
fn the_margin_is_its_own() {
    let mut app = meter(&[]);
    app.screen_corner_px = 100.0;
    let window = vec2(604.0, 340.0);
    let content = Some(Rect::from_min_size(eframe::egui::pos2(0.0, 60.0), window));
    app.floating = true;
    let insets = app.safe_insets(3.15, window, content).expect("insets");
    assert_eq!(insets, eframe::egui::SafeAreaInsets(MARGIN.into()));
}

/// The window floats only with the setting on and a live meter to show, and
/// its shape follows whether sub-values are drawn, not what they are.
#[test]
fn it_floats_for_a_live_meter_alone() {
    let mut app = meter(&[]);
    assert_eq!(app.floats_as(), None, "the setting is off");
    app.settings.always_on_top = true;
    assert_eq!(app.floats_as(), Some([7, 3]));

    app.connection.state = ConnectionState::Reconnecting;
    assert_eq!(app.floats_as(), Some([7, 3]), "the notice says so");
    for state in [ConnectionState::Connecting, ConnectionState::Disconnected] {
        app.connection.state = state.clone();
        assert_eq!(app.floats_as(), None, "{state:?}");
    }
    app.connection.state = ConnectionState::Connected;
    app.connection.paused = true;
    assert_eq!(app.floats_as(), None, "a paused reading is not live");

    let mut app = meter(&[("Frequency", "50.00", "Hz"), ("Period", "20.00", "ms")]);
    app.settings.always_on_top = true;
    assert_eq!(app.floats_as(), Some([16, 9]));
    let m = app.last_measurement.as_mut().unwrap();
    m.aux_values[0].value = MeasuredValue::Absent;
    m.aux_values[1].value = MeasuredValue::Overload;
    assert_eq!(app.floats_as(), Some([16, 9]), "the values do not matter");
    app.choose_pins(Some(vec![false; 2]));
    assert_eq!(app.floats_as(), Some([7, 3]), "none of them is drawn");
    app.unfold(true);
    assert_eq!(app.floats_as(), Some([7, 3]), "nor unfolded elsewhere");
}

/// A sub-value that comes and goes does not reshape the window each time;
/// another mode does.
#[test]
fn the_shape_is_kept_while_the_mode_is() {
    let mut app = meter(&[("Frequency", "50.00", "Hz")]);
    app.settings.always_on_top = true;
    let rows = app.last_measurement.as_ref().unwrap().aux_values.clone();
    let shape = |app: &mut App, rows: &[AuxValue], mode: &'static str| {
        let m = app.last_measurement.as_mut().unwrap();
        m.aux_values = rows.to_vec();
        m.mode = mode.into();
        app.sync_floating();
        app.applied.floats_as
    };
    assert_eq!(shape(&mut app, &rows, "AC V"), Some([16, 9]));
    assert_eq!(
        shape(&mut app, &[], "AC V"),
        Some([7, 3]),
        "not floating yet"
    );

    app.floating = true;
    assert_eq!(shape(&mut app, &[], "AC V"), Some([7, 3]));
    assert_eq!(shape(&mut app, &rows, "AC V"), Some([16, 9]));
    assert_eq!(shape(&mut app, &[], "AC V"), Some([16, 9]), "kept");
    assert_eq!(shape(&mut app, &[], "DC V"), Some([7, 3]), "another mode");

    app.connection.paused = true;
    assert_eq!(shape(&mut app, &rows, "AC V"), None);
}
