use super::*;
use crate::app::connection::ConnectedMeter;
use crate::app::connection_issue::ConnectionIssue;
use crate::app::test_support::{AppRun, a11y, click_frames, headless_frame, node_rect, to_rect};
use dmm_lib::mock::MockMode;
use dmm_lib::protocol::registry;
use egui::accesskit::{Node, NodeId};

/// A corner hides nothing further in than r·(1 − 1/√2) from both edges,
/// and the margin is in points, so a denser screen takes fewer.
#[test]
fn a_rounded_screen_insets_every_side_alike() {
    let mut app = App::from_cli(
        Settings::default(),
        crate::CliOverrides {
            screen_corner_px: 100.0,
            ..crate::CliOverrides::none()
        },
    );
    let window = egui::vec2(1080.0, 2400.0);
    let egui::SafeAreaInsets(margin) = app
        .safe_insets(2.0, window, None)
        .expect("a rounded screen");
    for side in [margin.left, margin.right, margin.top, margin.bottom] {
        assert!((side - 14.645).abs() < 0.01, "{side}");
    }
    app.screen_corner_px = 0.0;
    assert_eq!(app.safe_insets(2.0, window, None), None);
}

/// The window keeps clear of what the system draws over it: a status
/// bar above, a soft keyboard below. A side the system leaves alone
/// still clears the screen's corner, and a rectangle from before the
/// window was laid out, or not this window's, is no rectangle.
#[test]
fn the_window_stays_inside_what_the_system_leaves_it() {
    let mut app = App::from_cli(Settings::default(), crate::CliOverrides::none());
    let window = egui::vec2(1080.0, 2400.0);
    let px = |l: f32, t: f32, r: f32, b: f32| {
        Some(egui::Rect::from_min_max(egui::pos2(l, t), egui::pos2(r, b)))
    };
    let insets = |app: &App, content| {
        let egui::SafeAreaInsets(m) = app.safe_insets(2.0, window, content).expect("insets");
        [m.left, m.top, m.right, m.bottom]
    };
    // A 60 px status bar and a 900 px keyboard.
    let keyboard = px(0.0, 60.0, 1080.0, 1500.0);
    assert_eq!(insets(&app, keyboard), [0.0, 30.0, 0.0, 450.0]);
    // The whole window: zero insets, sent all the same, as egui keeps
    // the last ones it was given.
    assert_eq!(insets(&app, px(0.0, 0.0, 1080.0, 2400.0)), [0.0; 4]);
    assert_eq!(insets(&app, px(0.0, 0.0, 0.0, 0.0)), [0.0; 4]);
    assert_eq!(insets(&app, px(0.0, 0.0, 2400.0, 1080.0)), [0.0; 4]);

    app.screen_corner_px = 100.0;
    let [left, top, right, bottom] = insets(&app, keyboard);
    assert!((left - 14.645).abs() < 0.01 && (right - 14.645).abs() < 0.01);
    assert_eq!([top, bottom], [30.0, 450.0]);
}

pub(super) fn app(device: &str, mock_mode: &str) -> App {
    let mut settings = Settings::default();
    settings.shared.device_family = device.to_string();
    settings.shared.mock_mode = mock_mode.to_string();
    // As after `--mock-mode`: the pin on screen is an override.
    settings.overrides.mock_mode = Some(String::new());
    App::from_settings(settings, dmm_lib::Clock::real())
}

/// A settings file that could not be loaded raises one error toast,
/// naming the copy kept when there is one, else the file.
#[test]
fn a_settings_load_problem_is_toasted_once() {
    let file = std::path::PathBuf::from("/config/settings.json");
    let copy = std::path::PathBuf::from("/config/settings.json.bad");
    for (kept, expected) in [
        (
            Some(copy),
            "Your settings file could not be read, so the defaults are in use. \
             A copy of it is kept as /config/settings.json.bad.",
        ),
        (
            None,
            "Your settings file /config/settings.json could not be read, \
             so the defaults are in use.",
        ),
    ] {
        let settings = Settings {
            load_problem: Some(crate::settings::LoadProblem {
                path: file.clone(),
                kept,
            }),
            ..Settings::default()
        };
        let mut app = App::from_settings(settings, dmm_lib::Clock::real());
        app.settings_load_toast();
        let toast = app.toasts.take_latest().expect("no toast");
        assert!(toast.is_error());
        assert_eq!(toast.message, expected);
        app.settings_load_toast();
        assert!(app.toasts.is_empty(), "raised twice");
    }
}

/// A saved device no entry answers to raises one caution, naming it,
/// and a run that names its own meter raises none.
#[test]
fn an_unknown_saved_device_is_said_once() {
    let unknown = crate::CliOverrides::none;
    let mut settings = Settings::default();
    settings.shared.device_family = "nope".to_string();
    let mut app = App::from_cli(settings.clone(), unknown());
    app.saved_device_toast();
    let toast = app.toasts.take_latest().expect("no toast");
    assert!(toast.is_caution());
    assert!(
        toast.message.contains("names the device \"nope\"")
            && toast.message.ends_with("so the meter is detected instead."),
        "{}",
        toast.message
    );
    app.saved_device_toast();
    assert!(app.toasts.is_empty(), "raised twice");

    // `--device` or a replay names the meter.
    for device in ["mock", "ut61eplus"] {
        let named = crate::CliOverrides {
            device: Some(device.to_string()),
            ..crate::CliOverrides::none()
        };
        let mut app = App::from_cli(settings.clone(), named);
        app.saved_device_toast();
        assert!(app.toasts.is_empty(), "{device}");
    }

    // A failure on screen stays, with the caution over it.
    let mut settings = Settings::default();
    settings.shared.device_family = "nope".to_string();
    let mut app = App::from_cli(settings, unknown());
    app.toasts
        .push(Toast::error("The meter stopped answering."));
    app.saved_device_toast();
    assert!(app.toasts.take_latest().is_some_and(|t| t.is_caution()));
    assert!(app.toasts.take_latest().is_some_and(|t| t.is_error()));

    // Another device picked before the first Connect: nothing to say.
    let mut settings = Settings::default();
    settings.shared.device_family = "nope".to_string();
    let mut app = App::from_cli(settings, unknown());
    app.settings.shared.device_family = "ut61eplus".to_string();
    app.saved_device_toast();
    assert!(app.toasts.is_empty());
}

/// The most strings the main scenes may draw without going through the
/// localizer. Comes down as each panel's text moves into `i18n/`, and
/// ends at what is meant to stay as it is: brand and model names, key
/// names, theme names, the version, numbers formatted in Rust (`500K`) and
/// their units, the commands and links a notice quotes, a spec text's
/// English on the hover of its translation, and egui's own colour picker
/// (Hue, R, G, B, U8). Two above the Linux count: macOS draws a Minimise row in the
/// shortcut help.
const UNTRANSLATED_CEILING: usize = 50;

/// Every distinct text the whole app draws or names to a screen reader
/// in `scene`, under the pseudo-locale, that has a word outside the
/// brackets the pseudo-locale puts around each message.
///
/// Numbers and unit symbols are never translated — a reading's "22V"
/// range, its "V", a "0.5 s" tick — and the library's labels made of
/// nothing else come back from the localizer as they are, unbracketed
/// ([`dmm_shared::l10n::is_units_only`]); text whose words outside the
/// brackets are all unit symbols is not counted ([`units_only`]).
///
/// Blind spot: English passed into a message as a variable sits inside
/// its brackets, so a caller that hands a message an English word, or
/// a whole English sentence, is not counted. Only reading the call
/// sites finds those.
fn untranslated_texts(scene: impl Fn(&mut App)) -> std::collections::BTreeSet<String> {
    untranslated_after_clicks(scene, &[], &[])
}

/// Where a scene clicks once its first frames have settled, and with
/// which button, found in the frame before: `None` fails the test.
type Click = dyn Fn(&App, &egui::FullOutput) -> Option<(egui::Pos2, egui::PointerButton)>;

/// [`untranslated_texts`] once `clicks` have been made, in order, on a
/// frame that shows each message of `shows`: what the clicks opened.
fn untranslated_after_clicks(
    scene: impl Fn(&mut App),
    clicks: &[&Click],
    shows: &[&str],
) -> std::collections::BTreeSet<String> {
    let mut settings = Settings {
        auto_connect: false,
        // On a release version, What's New would open over the scene
        // and take its clicks.
        last_seen_version: Some(env!("CARGO_PKG_VERSION").to_string()),
        ..Settings::default()
    };
    settings.shared.device_family = "ut61eplus".to_string();
    let mut app = App::from_settings(settings, dmm_lib::Clock::real());
    let options = dmm_shared::l10n::Options {
        pseudo: true,
        ..Default::default()
    };
    app.l10n = std::sync::Arc::new(dmm_shared::l10n::Localizer::new(
        &dmm_shared::l10n::EN_US,
        &crate::l10n::resources(),
        &options,
    ));
    scene(&mut app);
    let mut texts = drawn_texts(&frame_after_clicks(&mut app, clicks));
    for id in shows {
        let shown = app.l10n.message(id, &[]);
        assert!(
            texts.iter().any(|t| t.contains(&*shown)),
            "no {shown:?} drawn: {texts:#?}"
        );
    }
    texts.retain(|t| {
        let mut depth = 0usize;
        let outside: String = t
            .chars()
            .filter(|&c| match c {
                '[' => {
                    depth += 1;
                    false
                }
                ']' => {
                    depth = depth.saturating_sub(1);
                    false
                }
                _ => depth == 0,
            })
            .collect();
        outside.chars().any(|c| c.is_ascii_alphabetic()) && !units_only(&outside)
    });
    texts
}

/// Whether `text` is nothing but numbers and units, as
/// [`dmm_shared::l10n::is_units_only`] reads it, except for a lone
/// letter: an SI prefix or a one-letter unit (M, k, F, S) alone is more
/// likely a key's name than a unit, so it counts only right after a
/// number or the `---` of a missing one ("5 V", "2 M", "--- V"), after
/// the `·` of a compound unit (an integral's "V·s"), or as the whole
/// text when it is a unit (a reading's "V").
fn units_only(text: &str) -> bool {
    const PREFIXES: [&str; 8] = ["p", "n", "\u{b5}", "u", "m", "k", "M", "G"];
    let mut words = Vec::new();
    let (mut before, mut start) = (None, None);
    for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
        if c.is_alphabetic() || c == '\u{b0}' {
            start.get_or_insert((i, before));
            continue;
        }
        if let Some((from, before)) = start.take() {
            words.push((&text[from..i], before));
        }
        if !c.is_whitespace() {
            before = Some(c);
        }
    }
    let lone = |word: &str, before: Option<char>| {
        word.chars().count() == 1
            && !before.is_some_and(|c| c.is_ascii_digit() || c == '-' || c == '\u{b7}')
            && !(text.trim() == word && !PREFIXES.contains(&word))
    };
    dmm_shared::l10n::is_units_only(text) && !words.iter().any(|&(w, b)| lone(w, b))
}

#[test]
fn a_lone_letter_is_a_unit_only_after_a_number() {
    for units in [
        "22V",
        "5 V",
        "0.5 s",
        "2 M",
        "100kHz",
        "\u{b0}C",
        "V",
        "--- V",
        "24.5 V\u{b7}s",
    ] {
        assert!(units_only(units), "{units}");
    }
    for words in ["M", "k", "F11", "Ctrl+F", "S / V"] {
        assert!(!units_only(words), "{words}");
    }
}

/// The fourth frame of `app` in a 1600×1000 window, AccessKit on: by
/// then the layout has settled.
fn last_frame(app: &mut App) -> egui::FullOutput {
    frame_after_clicks(app, &[])
}

/// [`last_frame`], then each of `clicks` — a press and a release on
/// frames of their own — and the frames that settle after each.
fn frame_after_clicks(app: &mut App, clicks: &[&Click]) -> egui::FullOutput {
    let ctx = crate::app::styled_context();
    ctx.enable_accesskit();
    let mut frame = eframe::Frame::_new_kittest();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1000.0));
    let mut run = |app: &mut App, events: Vec<egui::Event>| {
        headless_frame(&ctx, Some(screen), None, events, |ui| {
            eframe::App::ui(app, ui, &mut frame)
        })
    };
    let mut out = run(app, vec![]);
    for _ in 0..3 {
        out = run(app, vec![]);
    }
    for (i, click) in clicks.iter().enumerate() {
        let (pos, button) = click(app, &out).unwrap_or_else(|| panic!("click {i}: no target"));
        let [moved, pressed, released] = click_frames(pos, button);
        run(app, moved);
        run(app, pressed);
        out = run(app, released);
        for _ in 0..4 {
            out = run(app, vec![]);
        }
    }
    out
}

/// The centre of the first AccessKit node whose label `label` accepts.
fn node_centre(out: &egui::FullOutput, label: impl Fn(&str) -> bool) -> Option<egui::Pos2> {
    node_rect(&a11y(out).0, |n| n.label().is_some_and(&label)).map(|r| r.center())
}

/// Connected to the mock UT61E+, with a few seconds of its readings
/// through the pipeline — the graph, the statistics, the
/// Specifications panel — and a marker on the last.
fn with_readings(app: &mut App) {
    app.connection.state = ConnectionState::Connected;
    app.connection.meter = Some(ConnectedMeter::test_fixture(Some("mock")));
    let mut dmm =
        dmm_lib::mock::open_mock_mode(dmm_lib::mock::MockMode::DcV).expect("the mock opens");
    let start = app.clock.now();
    for i in 0..50 {
        let mut m = dmm.request_measurement().expect("the mock reads");
        m.timestamp = start + std::time::Duration::from_millis(100 * i);
        let (m, _) = app
            .capture
            .ingest(m, &app.transform, &mut app.graph, &app.connection);
        app.last_measurement = Some(m);
    }
    app.add_marker(false);
    assert!(!app.markers.is_empty(), "the last reading took a marker");
}

/// Every distinct text a frame draws or names to a screen reader.
fn drawn_texts(out: &egui::FullOutput) -> std::collections::BTreeSet<String> {
    let mut texts: std::collections::BTreeSet<String> = crate::app::test_support::drawn_texts(out)
        .into_iter()
        .map(|t| t.galley.text().to_string())
        .collect();
    for (_, node) in a11y(out).0 {
        texts.extend(node.label().map(str::to_string));
        texts.extend(node.value().map(str::to_string));
        texts.extend(node.description().map(str::to_string));
    }
    texts
}

/// Text that never went through the localizer shows unbracketed under
/// the pseudo-locale; its count may only come down.
#[test]
fn untranslated_text_only_comes_down() {
    let mut found = untranslated_texts(|_| {});
    found.extend(untranslated_texts(|app| app.settings_open = true));
    found.extend(untranslated_texts(|app| app.shortcut_help.open = true));
    found.extend(untranslated_texts(|app| {
        app.last_measurement = Some(labelled_reading());
    }));
    found.extend(untranslated_after_clicks(
        |app| {
            app.connection.last_error = Some(ConnectionIssue::of(
                dmm_lib::error::Error::NoTransportFound {
                    cables: Vec::new(),
                    bluetooth_searched: false,
                },
            ));
        },
        &[],
        &["not-found-usb"],
    ));
    found.extend(untranslated_after_clicks(
        App::buffer_full_toast,
        &[],
        &["connection-dismiss.a11y"],
    ));
    found.extend(untranslated_after_clicks(
        with_readings,
        &[],
        &["stats-heading", "specs-heading"],
    ));
    // The plot's right-click menu, over the readings.
    let plot: &Click = &|app, out| {
        let title = dmm_shared::tr!(app.l10n, "graph-plot-a11y-title");
        let at = node_centre(out, |l| l.starts_with(&*title))?;
        Some((at, egui::PointerButton::Secondary))
    };
    found.extend(untranslated_after_clicks(
        with_readings,
        &[plot],
        &["graph-menu-mark"],
    ));
    // A colour's editor, open from the Settings panel's Customize
    // colours section.
    let customize: &Click = &|app, out| {
        let header = dmm_shared::tr!(app.l10n, "colors-customize");
        let at = node_centre(out, |l| l == header)?;
        Some((at, egui::PointerButton::Primary))
    };
    let swatch: &Click = &|app, out| {
        let label = crate::theme::PaletteField::Background.label(&app.l10n);
        let at = node_centre(out, |l| l == label)?;
        Some((at, egui::PointerButton::Primary))
    };
    found.extend(untranslated_after_clicks(
        |app| app.settings_open = true,
        &[customize, swatch],
        &["colors-hex"],
    ));
    assert!(
        found.len() <= UNTRANSLATED_CEILING,
        "{} untranslated strings, the ceiling is {UNTRANSLATED_CEILING}: {found:#?}",
        found.len()
    );
    assert!(
        found.len() + 20 > UNTRANSLATED_CEILING,
        "{} untranslated strings: lower UNTRANSLATED_CEILING to match",
        found.len()
    );
}

/// A reading with a library label in every place the display has one: a
/// mode, a named main reading, sub-values with MIN/MAX timestamps, flags,
/// and a range of digits and a unit only.
fn labelled_reading() -> Measurement {
    use dmm_lib::flags::StatusFlags;
    use dmm_lib::measurement::{AuxValue, Elapsed, MainLabel, MeasuredValue};
    let mut m = Measurement::test_fixture(
        MeasuredValue::Normal(1.234),
        "V",
        StatusFlags {
            hold: true,
            max: true,
            low_battery: true,
            ..StatusFlags::default()
        },
    );
    m.mode = "AC+DC V".into();
    m.range_label = "22V".into();
    m.main_label = Some(MainLabel::Dc);
    let aux = |label: &'static str, secs| AuxValue {
        label: label.into(),
        value: MeasuredValue::Normal(0.5),
        unit: "".into(),
        display_raw: Some("0.500".to_string()),
        elapsed_secs: secs,
    };
    m.aux_values = vec![aux("AC", None), aux("Max", Some(Elapsed::At(3)))];
    m
}

/// A language whose files translate a few of the library's labels, as
/// a translator's `lib.ftl` and `lib-names.ftl` would.
fn french() -> std::sync::Arc<dmm_shared::l10n::Localizer> {
    use dmm_shared::l10n::{Language, Localizer, Options, Resource};
    static FRENCH: Language = Language {
        id: "fr",
        native_name: "Français",
        reviewed: true,
    };
    let lib = Resource {
        locale: "fr",
        path: "lib.ftl",
        source: "mode-v-dc = V CC\nqualifier-mode-rel = { $mode } RÉL\n\
                 aux-max = Maxi\nkey-current = COURANT\n",
    };
    let names = Resource {
        locale: "fr",
        path: "lib-names.ftl",
        source: "flag-hold = MAINTIEN\nmain-label-dc = CC\n",
    };
    let resources = [crate::l10n::english_resources(), vec![lib, names]].concat();
    std::sync::Arc::new(Localizer::new(&FRENCH, &resources, &Options::default()))
}

/// The late-readings notice ends with where to report it on a link the
/// tool has no fix for, and leaves that line out where it has one.
#[test]
fn the_late_readings_notice_asks_for_a_report_only_when_it_should() {
    let report_line = "Please report it through Help & Feedback in the top bar, \
                       naming the meter and the operating system.";
    for report in [true, false] {
        let mut app = App::from_settings(
            Settings {
                auto_connect: false,
                ..Settings::default()
            },
            dmm_lib::Clock::real(),
        );
        with_readings(&mut app);
        app.connection.late_readings = Some(dmm_lib::transport::LateReadings {
            adapter: false,
            report,
            ..dmm_lib::transport::LateReadings::plain()
        });
        let texts = drawn_texts(&last_frame(&mut app));
        assert!(
            texts
                .iter()
                .any(|t| t.starts_with("A reading sometimes arrives")),
            "no advice in {texts:#?}"
        );
        assert_eq!(texts.contains(report_line), report, "{texts:#?}");
    }
}

/// The capture ask is drawn under the reading in both themes, and with
/// the panels hidden, where the reading is the whole window: what a
/// capture is for, the command and the guide's link. Its close button
/// ends it for that meter, in the settings the next session reads.
#[test]
fn the_capture_ask_is_drawn_until_dismissed() {
    let ut8803 = registry::find_device("ut8803").expect("a registry id");
    for (theme, panels) in [
        (ThemeMode::Dark, true),
        (ThemeMode::Light, true),
        (ThemeMode::Dark, false),
    ] {
        let mut settings = Settings {
            auto_connect: false,
            // On a release version, What's New would cover the ask.
            last_seen_version: Some(env!("CARGO_PKG_VERSION").to_string()),
            theme,
            ..Settings::default()
        };
        settings.set_shown(Panel::Graph, panels);
        settings.set_shown(Panel::Recording, panels);
        let mut app = App::from_settings(settings, dmm_lib::Clock::real());
        with_readings(&mut app);
        app.settings.capture_asks.insert(
            ut8803.id.to_string(),
            crate::settings::CaptureAsk {
                first_used: jiff::Timestamp::UNIX_EPOCH,
                dismissed: false,
            },
        );
        app.connection.meter = Some(ConnectedMeter {
            stability: dmm_lib::protocol::Stability::Experimental,
            ..ConnectedMeter::test_fixture(Some(ut8803.id))
        });
        app.connection.capture_ask = Some(ut8803.listing());

        let texts = drawn_texts(&last_frame(&mut app));
        let case = format!("{theme:?}, panels {panels}: {texts:#?}");
        assert!(texts.contains("Help verify this meter"), "{case}");
        assert!(
            texts.iter().any(|t| t.starts_with(
                "UNI-T UT8803 support is experimental (unverified against real \
                 hardware). A guided capture from yours is the most valuable"
            )),
            "{case}"
        );
        assert!(texts.contains("dmm-cli --device ut8803 capture"), "{case}");
        assert!(texts.contains("How to capture \u{2197}"), "{case}");

        // A toast has a close button of the same name.
        app.toasts.clear();
        let close: &Click = &|_, out| {
            node_centre(out, |l| l == "Dismiss notification")
                .map(|pos| (pos, egui::PointerButton::Primary))
        };
        let texts = drawn_texts(&frame_after_clicks(&mut app, &[close]));
        assert!(!texts.contains("Help verify this meter"), "{theme:?}");
        assert!(app.settings.capture_asks[ut8803.id].dismissed);
        assert!(app.connection.capture_ask.is_none());
    }
}

/// An overload in another decade ("OL MΩ" after kΩ readings) leaves the
/// statistics in kΩ, and the panel says so: their caption is the unit
/// they are held in, not the one the latest frame names.
#[test]
fn the_statistics_keep_their_unit_through_an_overload() {
    use dmm_lib::flags::StatusFlags;
    use dmm_lib::measurement::MeasuredValue;
    let mut app = App::from_settings(
        Settings {
            auto_connect: false,
            ..Settings::default()
        },
        dmm_lib::Clock::real(),
    );
    app.connection.state = ConnectionState::Connected;
    app.connection.meter = Some(ConnectedMeter::test_fixture(None));
    for (value, unit) in [
        (MeasuredValue::Normal(1.05), "k\u{3a9}"),
        (MeasuredValue::Overload, "M\u{3a9}"),
    ] {
        let mut m = Measurement::test_fixture(value, unit, StatusFlags::default());
        m.mode = "Ohm".into();
        app.deliver(connection::DmmMessage::Measurement(m));
    }
    let (nodes, _) = a11y(&last_frame(&mut app));
    let mut lines = nodes.iter().filter_map(|(_, n)| n.value());
    let min = lines.find(|said| said.starts_with("Min"));
    let min = min.expect("a line of Min");
    assert!(min.contains("1.0500 kilohms"), "{min}");
}

/// The library's labels are drawn in the app's language — a mode, one
/// the library composed around a qualifier, a flag, the main reading's
/// name, a sub-value, a key — while a trace hidden under its English
/// label in the settings stays hidden, and stays saved as it was.
#[test]
fn library_labels_are_drawn_in_the_apps_language() {
    use dmm_lib::flags::StatusFlags;
    use dmm_lib::measurement::{AuxValue, MainLabel, MeasuredValue};
    use dmm_lib::protocol::{MeterKey, MeterKeys};
    const CURRENT: &[MeterKey] = &[MeterKey {
        command: "zero",
        label: "Current",
        in_words: true,
        hover: None,
        applies: |_| true,
    }];
    let mut settings = Settings {
        auto_connect: false,
        ..Settings::default()
    };
    settings.hidden_series.insert("Max".to_string());
    // Its Max is a word of its own, the same in both.
    settings.set_shown(Panel::Statistics, false);
    let mut app = App::from_settings(settings, dmm_lib::Clock::real());
    app.l10n = french();
    app.connection.state = ConnectionState::Connected;
    app.connection.meter = Some(ConnectedMeter {
        supported_commands: vec!["hold", "zero"],
        meter_keys: MeterKeys {
            context: CURRENT,
            ..MeterKeys::NONE
        },
        ..ConnectedMeter::test_fixture(None)
    });
    let mut m = Measurement::test_fixture(
        MeasuredValue::Normal(1.234),
        "V",
        StatusFlags {
            hold: true,
            ..StatusFlags::default()
        },
    );
    m.mode = "V DC REL".into();
    m.range_label = "6V".into();
    m.main_label = Some(MainLabel::Dc);
    m.aux_values = vec![AuxValue {
        label: "Max".into(),
        value: MeasuredValue::Normal(9.876),
        unit: "".into(),
        display_raw: Some(" 9.876".to_string()),
        elapsed_secs: None,
    }];
    app.deliver(connection::DmmMessage::Measurement(m));

    let out = last_frame(&mut app);
    let texts = drawn_texts(&out);
    for drawn in ["V CC RÉL", "MAINTIEN", "Maxi", "COURANT", "6V"] {
        assert!(texts.contains(drawn), "no {drawn:?} in {texts:#?}");
    }
    assert!(
        texts.iter().any(|t| t.starts_with("CC ")),
        "no main reading named CC in {texts:#?}"
    );
    // HOLD stays: the remote button is the app's own key symbol.
    for english in ["V DC REL", "Max", "Current", "DC"] {
        assert!(!texts.contains(english), "{english:?} drawn in {texts:#?}");
    }
    let chip = a11y(&out)
        .0
        .into_iter()
        .find(|(_, n)| n.label() == Some("Show Maxi trace"))
        .map(|(_, n)| n.toggled())
        .expect("a Show: chip for the sub-value");
    assert_eq!(chip, Some(egui::accesskit::Toggled::False));
    assert_eq!(
        app.settings.hidden_series,
        std::collections::BTreeSet::from(["Max".to_string()])
    );
}

pub(super) fn choice_id_of(mode: MockMode) -> u16 {
    (0..u16::MAX)
        .find(|&id| MockMode::from_choice_id(id) == Some(mode))
        .expect("every mock mode has a choice id")
}

/// A change made outside the Settings panel is saved too, with no call
/// of its own: the end of the frame finds it.
#[test]
fn a_change_anywhere_is_owed_a_save() {
    let mut app = app("mock", "temp2");
    assert!(!app.settings_save_owed(), "as loaded");
    app.zoom_in();
    assert!(app.settings_save_owed(), "a zoom shortcut");
    app.select(Setting::Mode, choice_id_of(MockMode::TempDiff));
    assert!(app.settings_save_owed(), "a mock re-pin");
    app.select(Setting::Mode, choice_id_of(MockMode::TempDiff));
    assert!(!app.settings_save_owed(), "the same pick again");
}

/// `--no-bluetooth` is one session's answer: no scanning
/// here, and the saved value is what [`Settings::save`] writes back.
#[test]
fn the_bluetooth_flag_does_not_reach_the_settings_file() {
    let settings = Settings {
        auto_connect: false,
        ..Settings::default()
    };
    assert!(settings.shared.bluetooth, "probing is on by default");
    let app = App::from_cli(
        settings,
        crate::CliOverrides {
            no_bluetooth: true,
            ..crate::CliOverrides::none()
        },
    );
    assert!(!app.settings.shared.bluetooth, "this session skips it");
    assert_eq!(app.settings.overrides.bluetooth, Some(true));
}

/// `--theme` picks a named theme or a mode for one session. A mode sets
/// a saved named theme aside, since the theme would otherwise win; both
/// saved values are kept for [`Settings::save`] to write back.
#[test]
fn the_theme_flag_does_not_reach_the_settings_file() {
    let session = |saved: Option<&str>, flag: ThemeChoice| {
        let settings = Settings {
            auto_connect: false,
            theme: ThemeMode::Light,
            named_theme: saved.map(str::to_string),
            ..Settings::default()
        };
        App::from_cli(
            settings,
            crate::CliOverrides {
                theme: Some(flag),
                ..crate::CliOverrides::none()
            },
        )
    };

    let app = session(None, ThemeChoice::Named("Midnight".to_string()));
    assert_eq!(app.settings.active_theme().unwrap().name, "Midnight");
    assert_eq!(app.settings.overrides.theme, Some((ThemeMode::Light, None)));

    let app = session(Some("Desert"), ThemeChoice::Mode(ThemeMode::Dark));
    assert_eq!(app.settings.theme, ThemeMode::Dark);
    assert_eq!(app.settings.active_theme(), None);
    assert_eq!(
        app.settings.overrides.theme,
        Some((ThemeMode::Light, Some("Desert".to_string())))
    );
}

/// `--replay` runs the session as the meter the recording came from —
/// for this session only. The meter the user picked is kept in
/// `overrides`, which is what [`Settings::save`] writes back, so a
/// playback cannot leave a device behind in the settings file.
#[test]
fn a_replay_device_never_reaches_the_saved_settings() {
    let replay = dmm_lib::replay::Replay::parse(
        "# dmm-replay 1\n\
         # device: ut61eplus\n\
         # recorded: 2026-09-16T10:22:31.123+02:00\n\
         0 02 30 20 31 2E 36 31 30 39 03 02 30 30 30\n",
    )
    .expect("a well-formed recording");
    let mut settings = Settings {
        // No acquisition thread: this is about the settings only.
        auto_connect: false,
        ..Settings::default()
    };
    settings.shared.device_family = "mock".to_string();

    let app = App::from_cli(
        settings,
        crate::CliOverrides {
            // What `parse_args` resolves a `--replay` file to.
            device: Some(replay.device.id.to_string()),
            replay: Some(crate::ReplaySource {
                replay: Arc::new(replay),
                path: std::path::PathBuf::from("dcv-steps.replay"),
                draws_keys: false,
                asks_capture: false,
                recorded: std::time::SystemTime::UNIX_EPOCH,
            }),
            ..crate::CliOverrides::none()
        },
    );

    assert_eq!(app.settings.shared.device_family, "ut61eplus");
    assert_eq!(
        app.settings.overrides.device_family.as_deref(),
        Some("mock"),
        "the saved device is the one Settings::save puts back"
    );
    assert!(
        app.source.replay.is_some(),
        "the session plays the recording"
    );
}

/// The distinctive sentence out of the "No response from meter" body —
/// the steps the big meter has no room to draw.
const BODY_PHRASE: &str = "enable data transmission";

/// An app with a meter selected, no reading, and the acquisition thread
/// reporting silence: the state the readout's placeholder speaks for.
fn stalled_app(mode: BigMeterMode) -> App {
    let mut settings = Settings {
        // No acquisition thread: the failure is set by hand.
        auto_connect: false,
        ..Settings::default()
    };
    settings.shared.device_family = "ut61eplus".to_string();
    let mut app = App::from_settings(settings, dmm_lib::Clock::real());
    app.big_meter_mode = mode;
    app.connection.last_error = Some(ConnectionIssue::of(dmm_lib::error::Error::Timeout));
    app
}

/// Run `draw` in a `w` x `h` window and return the last frame's
/// accessibility nodes. Several frames, because the big meter's fit
/// re-measures itself from the one before.
fn frame_nodes(
    app: &mut App,
    w: f32,
    h: f32,
    draw: impl FnMut(&mut App, &mut egui::Ui),
) -> Vec<(NodeId, Node)> {
    let ctx = crate::app::styled_context();
    ctx.enable_accesskit();
    frame_nodes_on(&ctx, app, w, h, draw)
}

/// [`frame_nodes`] on a context the caller keeps, for a window followed
/// from one state to the next.
fn frame_nodes_on(
    ctx: &egui::Context,
    app: &mut App,
    w: f32,
    h: f32,
    mut draw: impl FnMut(&mut App, &mut egui::Ui),
) -> Vec<(NodeId, Node)> {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
    let mut nodes = Vec::new();
    for _ in 0..6 {
        let out = headless_frame(ctx, Some(screen), None, vec![], |ui| draw(app, ui));
        nodes = a11y(&out).0;
    }
    nodes
}

/// The window of an app showing the meter alone, as a frame draws it.
fn meter_nodes(app: &mut App, w: f32, h: f32) -> Vec<(NodeId, Node)> {
    frame_nodes(app, w, h, |app, ui| {
        let ctx = ui.ctx().clone();
        app.show_window(ui, &ctx);
    })
}

/// [`meter_nodes`] on a context the caller keeps.
fn meter_nodes_on(ctx: &egui::Context, app: &mut App, w: f32, h: f32) -> Vec<(NodeId, Node)> {
    frame_nodes_on(ctx, app, w, h, |app, ui| {
        let ctx = ui.ctx().clone();
        app.show_window(ui, &ctx);
    })
}

/// A window too narrow for the top bar's first row, as a phone's is at
/// a large zoom: the status takes a row of its own, and the settings
/// button stays inside the window, not out past the edge the first row
/// ran over.
#[test]
fn a_top_bar_wider_than_the_window_stays_inside_it() {
    let mut app = crate::app::test_support::test_app();
    app.settings.shared.device_family = "ut161b".to_string();
    let width = 280.0;
    let nodes = frame_nodes(&mut app, width, 400.0, |app, ui| {
        egui::Panel::top("top_bar").show(ui, |ui| app.show_top_bar(ui));
    });
    for text in ["Settings", "EXPERIMENTAL", "Disconnected"] {
        let rect = crate::app::test_support::node_rect(&nodes, |n| node_text(n) == Some(text))
            .unwrap_or_else(|| panic!("no {text:?} on the bar"));
        assert!(
            rect.left() >= 0.0 && rect.right() <= width,
            "{text:?} at {rect:?} is outside the {width} pt window"
        );
    }
}

/// The frame in which the top bar gets higher, for a row more or for the
/// settings under it, is painted down to where the panels start: no strip
/// without a background flashes between them.
#[test]
fn a_top_bar_that_grows_is_painted_whole() {
    let window = |app: &mut App, ui: &mut egui::Ui| {
        let ctx = ui.ctx().clone();
        app.show_window(ui, &ctx)
    };
    let mut run = AppRun::new(app("mock", "dcv"), egui::vec2(900.0, 600.0), window);
    let painted_to = |run: &AppRun<f32>| {
        let shapes = run.out.shapes.iter();
        let backgrounds = shapes.filter_map(|shape| match &shape.shape {
            egui::Shape::Rect(rect) if rect.rect.min == egui::Pos2::ZERO => {
                Some(rect.rect.intersect(shape.clip_rect).bottom())
            }
            _ => None,
        });
        // The line under the bar is drawn past its background.
        backgrounds.fold(0.0, f32::max) + 1.0
    };
    run.settle();
    let one_row = *run.drawn();

    let mut grown = 0;
    for width in (280..900).rev().step_by(5) {
        let before = *run.drawn();
        run.size.x = width as f32;
        run.frame(vec![]);
        grown += usize::from(*run.drawn() > before);
        assert_eq!(painted_to(&run), *run.drawn(), "{width} wide");
    }
    assert!(grown > 0, "a row more somewhere");

    run.size.x = 900.0;
    run.settle();
    assert_eq!(*run.drawn(), one_row);
    run.app.settings_open = true;
    run.frame(vec![]);
    assert!(*run.drawn() > one_row, "the settings are open");
    assert_eq!(painted_to(&run), *run.drawn(), "with the settings");

    // Only what grew is drawn twice.
    run.settle();
    let passes = run.ctx.cumulative_pass_nr();
    run.frames(3);
    assert_eq!(run.ctx.cumulative_pass_nr() - passes, 3);
}

/// A window at its minimum width is the first row's width and the
/// margins, less the fraction of a point the size is rounded by: the
/// status stays on the row with the buttons.
#[test]
fn a_window_at_its_minimum_width_keeps_the_status_on_the_first_row() {
    let mut app = crate::app::test_support::test_app();
    let ctx = crate::app::styled_context();
    ctx.enable_accesskit();
    let frames = |app: &mut App, width: f32| {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 400.0));
        let mut nodes = Vec::new();
        for _ in 0..6 {
            let out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                egui::Panel::top("top_bar").show(ui, |ui| app.show_top_bar(ui));
            });
            nodes = a11y(&out).0;
        }
        nodes
    };
    frames(&mut app, 900.0);
    let width = app.bar.min_width() - 0.4;
    let nodes = frames(&mut app, width);
    let rect = |text: &str| {
        crate::app::test_support::node_rect(&nodes, |n| node_text(n) == Some(text))
            .unwrap_or_else(|| panic!("no {text:?} on the bar"))
    };
    let (button, status) = (rect("Connect"), rect("Disconnected"));
    assert!(
        status.top() < button.bottom(),
        "the status at {status:?} is below the button at {button:?}"
    );
}

/// A window too narrow for the first row, with room for the status
/// beside the settings button: the two share the second row, the
/// status at its start and the button at its end.
#[test]
fn a_status_off_the_first_row_shares_the_right_groups_row() {
    let mut app = crate::app::test_support::connected_to("ut181a");
    let ctx = crate::app::styled_context();
    ctx.enable_accesskit();
    let frames = |app: &mut App, width: f32| {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 400.0));
        let mut nodes = Vec::new();
        for _ in 0..6 {
            let out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                egui::Panel::top("top_bar").show(ui, |ui| app.show_top_bar(ui));
            });
            nodes = a11y(&out).0;
        }
        nodes
    };
    frames(&mut app, 900.0);
    let width = app.bar.min_width() - 30.0;
    let nodes = frames(&mut app, width);
    let rect = |text: &str| {
        crate::app::test_support::node_rect(&nodes, |n| node_text(n) == Some(text))
            .unwrap_or_else(|| panic!("no {text:?} on the bar"))
    };
    let (button, status, settings) = (rect("Disconnect"), rect("Connected"), rect("Settings"));
    assert!(
        status.top() > button.bottom(),
        "the status left the first row"
    );
    assert!(
        (status.center().y - settings.center().y).abs() < status.height(),
        "the status at {status:?} and Settings at {settings:?} are on two rows"
    );
    assert!(status.right() <= settings.left() && settings.right() <= width);
}

/// The text AccessKit reports for a node: a plain label carries it as the
/// node's value, a button or a link as its label.
fn node_text(node: &Node) -> Option<&str> {
    node.value().or_else(|| node.label())
}

fn shows_text(nodes: &[(NodeId, Node)], needle: &str) -> bool {
    nodes
        .iter()
        .any(|(_, n)| node_text(n).is_some_and(|t| t.contains(needle)))
}

/// Where the first node whose text contains `needle` was drawn.
fn text_bounds(nodes: &[(NodeId, Node)], needle: &str) -> Option<egui::Rect> {
    let (_, node) = nodes
        .iter()
        .find(|(_, n)| node_text(n).is_some_and(|t| t.contains(needle)))?;
    Some(to_rect(node.bounds().expect("a drawn label has bounds")))
}

/// The big meter fills the window with the reading, so the connection
/// help drawn under it used to overflow the bottom edge or miss the
/// window entirely. The issue now takes the reading's place: the title is
/// on screen whatever shape the window is, the steps are not drawn there
/// at all, and a hint line says how to get them back.
/// A 3:2 window stacks the title under the dashes; a strip lays them out
/// side by side.
#[test]
fn the_notice_stacks_unless_the_window_is_a_strip() {
    let placed = |w: f32, h: f32| {
        let mut app = stalled_app(BigMeterMode::Full);
        let nodes = meter_nodes(&mut app, w, h);
        let bars = text_bounds(&nodes, crate::NO_DATA).expect("the dashes are drawn");
        // All of it: the sentence for screen readers, which spans the
        // dashes too, goes on.
        let title = label_exact(&nodes, "No response from meter");
        (bars, title.expect("the title is drawn"))
    };

    let (bars, title) = placed(1920.0, 1280.0);
    assert!(
        title.top() >= bars.bottom(),
        "3:2 window: the title {title:?} should sit under the dashes {bars:?}"
    );

    let (bars, title) = placed(1920.0, 435.0);
    assert!(
        title.left() >= bars.right(),
        "strip window: the title {title:?} should sit beside the dashes {bars:?}"
    );
}

/// Bounds of the plain label whose text is exactly `text`: the live
/// region's sentence and the top bar's longer strings never match.
fn label_exact(nodes: &[(NodeId, Node)], text: &str) -> Option<egui::Rect> {
    let (_, node) = nodes.iter().find(|(_, n)| n.value() == Some(text))?;
    Some(to_rect(node.bounds().expect("a drawn label has bounds")))
}

/// A T2-T1 difference with T1 and T2, or a UT181A's MIN/MAX and Raw, in a
/// wide, short minimal-mode window. Through the real fit loop the
/// sub-values settle where they cost the value least height: beside it,
/// before the mode line, or two and more to a line under it. Either way the
/// row's far end — the AUTO badge — stays inside the window.
#[test]
fn a_wide_minimal_window_spends_little_height_on_the_sub_values() {
    use dmm_lib::flags::StatusFlags;
    use dmm_lib::measurement::{AuxValue, MeasuredValue, Measurement};
    let row = |label: &'static str, digits: &str| AuxValue {
        label: label.into(),
        value: MeasuredValue::Normal(digits.trim().parse().unwrap_or(0.0)),
        unit: "".into(),
        display_raw: Some(digits.to_string()),
        elapsed_secs: None,
    };
    let cases = [
        vec![row("T1", "20.500"), row("T2", "22.382")],
        vec![
            row("Max", "24.117"),
            row("Average", "22.050"),
            row("Min", "20.003"),
            row("Raw", "21.996"),
        ],
    ];
    for (w, h) in [(1998.0, 275.0), (1200.0, 200.0)] {
        for rows in &cases {
            let case = format!("{} rows at {w}x{h}", rows.len());
            let mut app = App::from_settings(
                Settings {
                    auto_connect: false,
                    ..Settings::default()
                },
                dmm_lib::Clock::real(),
            );
            app.big_meter_mode = BigMeterMode::Minimal;
            let mut m = Measurement::test_fixture(
                MeasuredValue::Normal(1.8812),
                "\u{00B0}C",
                StatusFlags {
                    auto_range: true,
                    ..StatusFlags::default()
                },
            );
            m.display_raw = Some(" 1.8812".to_string());
            m.mode = "Temp \u{00B0}C T2-T1".into();
            m.aux_values = rows.clone();
            app.last_measurement = Some(m);

            let nodes = meter_nodes(&mut app, w, h);
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
            let find = |text: &str| {
                label_exact(&nodes, text).unwrap_or_else(|| panic!("{case}: no {text:?}"))
            };
            let value = find(" 1.8812");
            let first = find(rows[0].label.as_ref());
            let mode = find("Temp \u{00B0}C T2-T1");
            let auto = find("AUTO");
            let beside = value.right() < first.left() && first.right() < mode.left();
            let tops = rows.iter().map(|row| find(row.label.as_ref()).top() as i32);
            let lines = tops.collect::<std::collections::BTreeSet<_>>().len();
            let under = first.top() >= value.bottom() && lines * 2 <= rows.len();
            assert!(
                beside || under,
                "{case}: value {value:?}, sub-values from {first:?}, mode {mode:?}"
            );
            assert!(
                screen.contains_rect(auto),
                "{case}: AUTO {auto:?} hangs out of {screen:?}"
            );
        }
    }
}

/// A meter on its buttons in the big meter, `reading` on screen under
/// AUTO: a value's digits, its unit, the mode and the range.
fn big_meter_app(reading: [&'static str; 4]) -> App {
    let mut app = crate::app::test_support::connected_to("ut61eplus");
    app.big_meter_mode = BigMeterMode::Full;
    show_reading(&mut app, reading);
    app
}

/// Put `reading` on screen, as the meter's next frame would.
fn show_reading(app: &mut App, [digits, unit, mode, range]: [&'static str; 4]) {
    let m = app.last_measurement.as_mut().expect("a reading");
    m.flags.auto_range = true;
    m.display_raw = Some(digits.to_string());
    m.unit = unit.into();
    m.mode = mode.into();
    m.range_label = range.into();
}

/// Everything a frame drew that hangs out of `screen`, as text for a
/// failure message; empty when the window holds it all.
fn outside(nodes: &[(NodeId, Node)], screen: egui::Rect) -> Vec<String> {
    nodes
        .iter()
        .filter_map(|(_, n)| Some((n, to_rect(n.bounds()?))))
        .filter(|(_, rect)| !screen.expand(0.5).contains_rect(*rect))
        .map(|(n, rect)| format!("{:?} at {rect:?}", node_text(n).unwrap_or("?")))
        .collect()
}

/// A HOLD badge arriving wraps the mode line of a narrow window and
/// lengthens the row of a wide one, which must not push the buttons under
/// the bottom edge or the badges past the right one. The reading makes room
/// for it and keeps that size once HOLD is released: a badge that comes and
/// goes resizes it once.
#[test]
fn a_badge_arriving_after_the_fit_keeps_the_buttons_in_the_window() {
    for (w, h) in [(454.0, 300.0), (700.0, 300.0)] {
        let reading = [" 15.070", "\u{00B5}F", "Capacitance", "22\u{00B5}F"];
        let mut app = big_meter_app(reading);
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        let value_height = |nodes: &[(NodeId, Node)]| {
            label_exact(nodes, " 15.070")
                .expect("the value is drawn")
                .height()
        };

        let settled = meter_nodes_on(&ctx, &mut app, w, h);
        assert_eq!(outside(&settled, screen), [""; 0], "{w}x{h}: settled");
        assert!(label_exact(&settled, "HOLD").is_none(), "no badge yet");

        app.last_measurement.as_mut().unwrap().flags.hold = true;
        let held = meter_nodes_on(&ctx, &mut app, w, h);
        assert!(label_exact(&held, "HOLD").is_some(), "the badge is drawn");
        assert_eq!(outside(&held, screen), [""; 0], "{w}x{h}: with HOLD");

        app.last_measurement.as_mut().unwrap().flags.hold = false;
        let released = meter_nodes_on(&ctx, &mut app, w, h);
        assert_eq!(
            value_height(&released),
            value_height(&held),
            "{w}x{h}: HOLD released"
        );
    }
}

/// A resistance auto-ranging from \u{03A9} to k\u{03A9} keeps its mode and
/// gains a character at the value's size. The reading shrinks for it, and the
/// unit stays inside the window's right edge.
#[test]
fn a_reading_that_outgrows_the_fit_stays_in_the_window() {
    for (w, h) in [(400.0, 400.0), (600.0, 400.0)] {
        let mut app = big_meter_app([" 118.26", "\u{03A9}", "\u{03A9}", "220\u{03A9}"]);
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));

        let settled = meter_nodes_on(&ctx, &mut app, w, h);
        assert_eq!(outside(&settled, screen), [""; 0], "{w}x{h}: settled");

        show_reading(
            &mut app,
            [" 1.1826", "k\u{03A9}", "\u{03A9}", "2.2k\u{03A9}"],
        );
        let ranged = meter_nodes_on(&ctx, &mut app, w, h);
        assert_eq!(outside(&ranged, screen), [""; 0], "{w}x{h}: in k\u{03A9}");
    }
}

/// The big meter on AC V with `frequency` and `period` under the
/// reading, each its digits and unit.
fn ac_volts_with(frequency: [&'static str; 2], period: [&'static str; 2]) -> App {
    let mut app = big_meter_app([" 118.16", "V", "AC V Hz", "220V"]);
    show_sub_values(&mut app, frequency, period);
    app
}

/// Put `frequency` and `period` under the reading, as the meter's next
/// frame would.
fn show_sub_values(app: &mut App, frequency: [&'static str; 2], period: [&'static str; 2]) {
    use dmm_lib::measurement::{AuxValue, MeasuredValue};
    let row = |label: &'static str, [digits, unit]: [&'static str; 2]| AuxValue {
        label: label.into(),
        value: MeasuredValue::Normal(digits.trim().parse().unwrap_or(0.0)),
        unit: unit.into(),
        display_raw: Some(digits.to_string()),
        elapsed_secs: None,
    };
    app.last_measurement.as_mut().expect("a reading").aux_values =
        vec![row("Frequency", frequency), row("Period", period)];
}

/// Make `app`'s meter one that lists its modes and its rungs, as the
/// simulated one does, so both readouts are dropdowns in every layout;
/// on HOLD in the first of `ranges`.
fn list_choices(app: &mut App, modes: [&'static str; 2], ranges: [&'static str; 2]) {
    use dmm_lib::protocol::{Choice, Setting};
    let listed = |labels: &[&'static str]| -> Vec<Choice> {
        let choice = |(id, label): (usize, &&'static str)| Choice {
            id: id as u16,
            label: (*label).into(),
            current: id == 0,
        };
        labels.iter().enumerate().map(choice).collect()
    };
    let choices = &mut app.connection.choices;
    choices.set(Setting::Mode, listed(&modes));
    choices.set(Setting::Range, listed(&["Auto", ranges[0], ranges[1]]));
    let m = app.last_measurement.as_mut().expect("a reading");
    m.flags.hold = true;
    m.range_label = ranges[0].into();
}

/// A meter stepping up a range keeps its mode and its badges, and its
/// range gains a character on the mode line: 22 V to 220 V. Where the line
/// was as wide as the window, its last badge stays inside the right edge.
#[test]
fn a_range_gaining_a_character_keeps_the_mode_line_in_the_window() {
    // A reading, the modes its meter lists and the two ranges.
    type Reading = (fn() -> App, [&'static str; 2], [&'static str; 2]);
    let capacitance: Reading = (
        || big_meter_app([" 15.070", "\u{00B5}F", "Capacitance", "22\u{00B5}F"]),
        ["Capacitance", "Diode"],
        ["22\u{00B5}F", "220\u{00B5}F"],
    );
    let ac_volts: Reading = (
        || ac_volts_with(["59.951", "Hz"], ["16.680", "ms"]),
        ["AC V Hz", "AC V"],
        ["22V", "220V"],
    );
    for ((make, modes, [range, next]), mode, w, h) in [
        (capacitance, BigMeterMode::Full, 1390.0, 304.0),
        (capacitance, BigMeterMode::Minimal, 1390.0, 157.0),
        (ac_volts, BigMeterMode::Full, 1269.0, 206.0),
    ] {
        let case = format!("{mode:?} at {w}x{h}, {range} to {next}");
        let mut app = make();
        app.big_meter_mode = mode;
        list_choices(&mut app, modes, [range, next]);
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));

        let settled = meter_nodes_on(&ctx, &mut app, w, h);
        assert_eq!(outside(&settled, screen), [""; 0], "{case}: settled");

        app.last_measurement
            .as_mut()
            .expect("a reading")
            .range_label = next.into();
        let ranged = meter_nodes_on(&ctx, &mut app, w, h);
        assert!(shows_text(&ranged, next), "{case}: the range is drawn");
        assert_eq!(outside(&ranged, screen), [""; 0], "{case}: ranged");
    }
}

/// A meter ranging itself between mV and V, with the range's name
/// changing too: in every layout the digits stay where they are, and
/// what is beside or under them moves once, when the longer unit first
/// shows, and never again. The big meter shrinks once with it. A resize
/// in between loses none of the unit's room; another mode or another
/// meter starts over.
#[test]
fn a_unit_changing_back_and_forth_moves_the_reading_once() {
    use crate::settings::Density;
    use dmm_lib::measurement::{AuxValue, MeasuredValue};
    const V: [&str; 4] = [" 1.1826", "V", "AC V", "2.2V"];
    const MV: [&str; 4] = [" 1.1826", "mV", "AC V", "220mV"];
    const OTHER_MODE: [&str; 4] = [" 1.1826", "V", "DC V", "2.2V"];
    /// Where the digits, the mode and the first sub-value are, each with
    /// its text's size, and the unit as drawn.
    type Places = (Vec<[f32; 3]>, String);
    // Five frames of `shown`, the last one settled.
    let window = |app: &mut App, ctx: &egui::Context, (w, h): (f32, f32), shown, rows| {
        show_reading(app, shown);
        app.last_measurement.as_mut().expect("a reading").aux_values = (1..=rows)
            .map(|i| AuxValue {
                label: format!("Sub {i}").into(),
                value: MeasuredValue::Normal(1.025),
                unit: "".into(),
                display_raw: Some("1.025".into()),
                elapsed_secs: None,
            })
            .collect();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        let mut frame = || {
            headless_frame(ctx, Some(screen), None, vec![], |ui| {
                let ctx = ui.ctx().clone();
                app.show_window(ui, &ctx);
            })
        };
        for _ in 0..4 {
            frame();
        }
        let out = frame();
        let texts = crate::app::test_support::drawn_texts(&out);
        let places: Vec<[f32; 3]> = [shown[0], shown[2], "Sub 1"]
            .iter()
            .filter_map(|want| texts.iter().find(|t| t.galley.text() == *want))
            .map(|t| {
                let size = t.galley.job.sections[0].format.font_id.size;
                [t.pos.x, t.pos.y, size]
            })
            .collect();
        let digits = texts.iter().position(|t| t.galley.text() == shown[0]);
        let unit = &texts[digits.expect("the digits are drawn") + 1];
        (places, unit.galley.text().to_owned())
    };
    let (mut moved, mut shrunk) = (0, 0);
    for (view, w, h) in [
        (BigMeterMode::Off, 462.0, 860.0),
        (BigMeterMode::Off, 780.0, 360.0),
        (BigMeterMode::Off, 1280.0, 800.0),
        (BigMeterMode::Full, 480.0, 364.0),
        (BigMeterMode::Full, 780.0, 360.0),
        (BigMeterMode::Full, 1288.0, 182.0),
        (BigMeterMode::Minimal, 800.0, 360.0),
        (BigMeterMode::Minimal, 1288.0, 182.0),
    ] {
        let big = view != BigMeterMode::Off;
        let same = |(a, _): &Places, (b, _): &Places| {
            let mut pairs = a.iter().flatten().zip(b.iter().flatten());
            a.len() == b.len() && pairs.all(|(a, b)| (a - b).abs() <= 0.1)
        };
        for (rows, density, listed) in [
            (0, Density::Compact, false),
            (1, Density::Touch, true),
            (3, Density::Compact, false),
            (15, Density::Compact, true),
        ] {
            let case = format!("{view:?} {w}x{h}, {rows} rows, {density:?}, listed {listed}");
            let mut app = big_meter_app(V);
            app.big_meter_mode = view;
            app.capture.meter_id = Some("ut61eplus");
            if listed {
                list_choices(&mut app, ["AC V", "DC V"], ["2.2V", "220mV"]);
            }
            let ctx = crate::app::styled_context();
            crate::app::appearance::install_styles(&ctx, density, 1.0);
            let start = window(&mut app, &ctx, (w, h), V, rows);
            assert_eq!(start.0.len(), 2 + usize::from(rows > 0), "{case}");
            assert_eq!(start.1, "V", "{case}: room for a unit not seen");
            let first = window(&mut app, &ctx, (w, h), MV, rows);
            for flip in 0..2 {
                let shown = if flip % 2 == 0 { V } else { MV };
                let now = window(&mut app, &ctx, (w, h), shown, rows);
                assert!(same(&now, &first), "{case}, flip {flip}: {first:?} {now:?}");
            }
            let (digits, before) = (first.0[0], start.0[0]);
            assert_eq!(digits[0], before[0], "{case}: the digits moved");
            assert!(big || digits == before, "{case}: {before:?} to {digits:?}");
            moved += usize::from(first.0[1][0] > start.0[1][0] + 5.0);
            shrunk += usize::from(digits[2] < before[2] - 1.0);

            let resized = window(&mut app, &ctx, (w + 45.0, h + 30.0), V, rows);
            let back = window(&mut app, &ctx, (w, h), V, rows);
            assert_eq!(resized.1, "V", "{case}: resized");
            // The room is held in the layout, not in the text.
            assert!(same(&back, &first), "{case}: {first:?} {back:?}");

            let other_mode = window(&mut app, &ctx, (w, h), OTHER_MODE, rows);
            assert_eq!(other_mode.1, "V", "{case}: another mode");
            let again = window(&mut app, &ctx, (w, h), V, rows);
            assert_eq!(again.1, "V", "{case}: the mode again");
            assert!(same(&again, &start), "{case}: {start:?} {again:?}");

            assert_eq!(window(&mut app, &ctx, (w, h), MV, rows).1, "mV", "{case}");
            app.capture.meter_id = Some("ut181a");
            let other_meter = window(&mut app, &ctx, (w, h), V, rows);
            assert_eq!(other_meter.1, "V", "{case}: another meter");
        }
    }
    assert!(moved > 5 && shrunk > 5, "{moved} moved, {shrunk} shrunk");
}

/// The size of the value's digits in the big meter as last drawn, and the
/// place of all that is.
fn drawn_big(ctx: &egui::Context, app: &mut App, w: f32, h: f32) -> (f32, Vec<egui::Rect>) {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
    let out = headless_frame(ctx, Some(screen), None, vec![], |ui| {
        let ctx = ui.ctx().clone();
        app.show_window(ui, &ctx);
    });
    let texts = crate::app::test_support::drawn_texts(&out);
    let sizes = texts
        .iter()
        .map(|t| t.galley.job.sections[0].format.font_id.size);
    let places = texts
        .iter()
        .map(|t| t.galley.rect.translate(t.pos.to_vec2()));
    // The top bar settles by itself.
    let below = places.filter(|rect| rect.top() > 42.0);
    (sizes.fold(0.0, f32::max), below.collect())
}

/// AC V with its frequency and period beside the reading, the frequency
/// falling under 1 kHz: a sub-value that loses a character keeps its room,
/// and the reading its size.
#[test]
fn a_sub_value_losing_a_character_leaves_the_reading_alone() {
    for (w, h) in [(1200.0, 190.0), (1998.0, 275.0)] {
        let mut app = ac_volts_with(["1.0234", "kHz"], ["0.9771", "ms"]);
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let nodes = meter_nodes_on(&ctx, &mut app, w, h);
        let (value, grid) = (
            label_exact(&nodes, " 118.16").expect("the value is drawn"),
            label_exact(&nodes, "Frequency").expect("the sub-values are drawn"),
        );
        assert!(
            grid.left() > value.right(),
            "{w}x{h}: not the beside layout"
        );
        let (settled, _) = drawn_big(&ctx, &mut app, w, h);

        show_sub_values(&mut app, ["999.51", "Hz"], ["1.0005", "ms"]);
        let (now, _) = drawn_big(&ctx, &mut app, w, h);
        assert_eq!(now, settled, "{w}x{h}: a narrower sub-value resized it");
    }
}

/// The button of a small window stands beside the mode line, not on a line
/// of its own that the digits would be smaller for.
#[test]
fn the_digits_fill_a_small_minimal_window() {
    let mut app = big_meter_app(["108.51", "mA", "DC mA", "220mA"]);
    app.big_meter_mode = BigMeterMode::Minimal;
    let ctx = crate::app::styled_context();
    let mut size = 0.0;
    for _ in 0..3 {
        size = drawn_big(&ctx, &mut app, 210.0, 85.0).0;
    }
    let digit = |ui: &egui::Ui| {
        let font = egui::FontId::monospace(size);
        ui.fonts_mut(|fonts| fonts.glyph_width(&font, '0'))
    };
    let mut wide = 0.0;
    headless_frame(&ctx, None, None, vec![], |ui| wide = digit(ui));
    // Seven digits with the sign and two of the unit, but for the margins.
    assert!(9.0 * wide > 0.94 * 210.0, "{size}: {wide}");
}

/// The first frame at a new size is laid out as every one after it.
#[test]
fn the_big_meter_is_settled_from_the_first_frame() {
    let mut app = ac_volts_with(["59.951", "Hz"], ["16.680", "ms"]);
    app.big_meter_mode = BigMeterMode::Off;
    app.settings.set_shown(Panel::Graph, false);
    app.settings.set_shown(Panel::Recording, false);
    let ctx = crate::app::styled_context();
    for (w, h) in [
        (459.0, 224.0),
        (512.0, 224.0),
        (565.0, 224.0),
        (830.0, 224.0),
        (936.0, 261.0),
    ] {
        let first = drawn_big(&ctx, &mut app, w, h);
        for n in 1..5 {
            assert_eq!(drawn_big(&ctx, &mut app, w, h), first, "{w}x{h}: frame {n}");
        }
    }
}

/// With both panels hidden the reading is drawn alone and fitted to the
/// window, with the connection help, specs and statistics under it. A
/// meter going quiet adds the help to a window already full, which must
/// not push the statistics under the bottom edge: the reading shrinks to
/// make room for the help, and grows back when readings do come.
#[test]
fn help_arriving_under_the_meter_alone_keeps_the_statistics_in_the_window() {
    let (w, h) = (1000.0, 540.0);
    let reading = [" 15.070", "\u{00B5}F", "Capacitance", "22\u{00B5}F"];
    let mut app = crate::app::test_support::connected_to("ut61eplus");
    app.settings.shared.device_family = "ut61eplus".to_string();
    app.settings.set_shown(Panel::Graph, false);
    app.settings.set_shown(Panel::Recording, false);
    show_reading(&mut app, reading);
    let ctx = crate::app::styled_context();
    ctx.enable_accesskit();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
    let value_height = |nodes: &[(NodeId, Node)]| {
        label_exact(nodes, " 15.070")
            .expect("the value is drawn")
            .height()
    };
    let statistics = |nodes: &[(NodeId, Node)]| {
        // The heading's line, a row, and the last row.
        ["Statistics", "Mean", "\u{03C3}"].map(|row| {
            text_bounds(nodes, row).unwrap_or_else(|| panic!("no {row:?} statistics line"))
        })
    };

    let settled = meter_nodes_on(&ctx, &mut app, w, h);
    assert_eq!(outside(&settled, screen), [""; 0], "settled");
    statistics(&settled);

    app.connection.last_error = Some(ConnectionIssue::of(dmm_lib::error::Error::Timeout));
    let stalled = meter_nodes_on(&ctx, &mut app, w, h);
    assert!(shows_text(&stalled, BODY_PHRASE), "the help is drawn");
    for row in statistics(&stalled) {
        assert!(
            screen.contains_rect(row),
            "with the help: a statistics line at {row:?} hangs out of {screen:?}"
        );
    }
    assert_eq!(outside(&stalled, screen), [""; 0], "with the help");
    assert!(
        value_height(&stalled) < value_height(&settled),
        "the reading made no room for the help"
    );

    app.connection.last_error = None;
    let cleared = meter_nodes_on(&ctx, &mut app, w, h);
    assert!(!shows_text(&cleared, BODY_PHRASE), "the help is gone");
    let (back, before) = (value_height(&cleared), value_height(&settled));
    assert!(
        (back - before).abs() <= 2.0,
        "the reading came back {back} pt tall, from {before}"
    );
}

/// The big meter with a reading on screen and the link failing under it.
/// The notice used to reach the screen only in place of a reading, so a
/// reading already there stayed, with nothing to say it was no longer the
/// meter's. Its title now takes a line under the reading, fitted with
/// it: the line and the buttons stay in the window, at every shape and
/// with the longest title, and the reading keeps the size it was given
/// beside the line once readings come back.
#[test]
fn the_big_meter_names_the_connection_issue_under_a_reading() {
    use dmm_lib::error::Error;
    let issues = [
        (Error::Timeout, "No response from meter"),
        (
            Error::ChecksumMismatch {
                expected: 0x01a3,
                actual: 0x0003,
            },
            "Meter sent data that could not be read",
        ),
    ];
    for mode in [BigMeterMode::Full, BigMeterMode::Minimal] {
        for (w, h) in [(1000.0, 540.0), (454.0, 300.0), (1200.0, 190.0)] {
            for (error, title) in &issues {
                let case = format!("{mode:?} at {w}x{h}, {title:?}");
                let mut app = ac_volts_with(["59.951", "Hz"], ["16.680", "ms"]);
                app.big_meter_mode = mode;
                let ctx = crate::app::styled_context();
                ctx.enable_accesskit();
                let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
                let value = |nodes: &[(NodeId, Node)]| {
                    label_exact(nodes, " 118.16").expect("the value is drawn")
                };

                let settled = meter_nodes_on(&ctx, &mut app, w, h);
                assert_eq!(outside(&settled, screen), [""; 0], "{case}: settled");
                assert!(label_exact(&settled, title).is_none(), "no notice yet");

                let issue = match error {
                    Error::Timeout => Error::Timeout,
                    _ => Error::ChecksumMismatch {
                        expected: 0x01a3,
                        actual: 0x0003,
                    },
                };
                app.connection.last_error = Some(ConnectionIssue::of(issue));
                let failing = meter_nodes_on(&ctx, &mut app, w, h);
                let line = label_exact(&failing, title)
                    .unwrap_or_else(|| panic!("{case}: nothing names the issue"));
                assert!(
                    screen.contains_rect(line),
                    "{case}: the notice at {line:?} hangs out of {screen:?}"
                );
                // Under the mode line in the strip, where there is room for it
                // right of the value.
                let under = line.top() >= value(&failing).bottom() - 0.5;
                let mode_line = label_exact(&failing, "AC V Hz").expect("the mode");
                let beside =
                    line.left() > value(&failing).right() && line.top() >= mode_line.bottom() - 0.5;
                assert!(
                    under || beside && h < 200.0,
                    "{case}: the notice at {line:?} is not under the reading or the mode"
                );
                assert_eq!(outside(&failing, screen), [""; 0], "{case}: failing");
                if mode == BigMeterMode::Full {
                    let button = text_bounds(&failing, "HOLD").expect("the buttons");
                    assert!(
                        button.top() >= line.bottom() - 0.5,
                        "{case}: the notice at {line:?} is not above the buttons"
                    );
                }

                app.connection.last_error = None;
                let cleared = meter_nodes_on(&ctx, &mut app, w, h);
                assert!(label_exact(&cleared, title).is_none(), "{case}: cleared");
                assert_eq!(
                    value(&cleared).height(),
                    value(&failing).height(),
                    "{case}: the reading changed size as the line went"
                );
            }
        }
    }
}

/// A notice that comes and goes under the big meter's reading: a meter
/// missing two reads now and then, a reconnect, the gaps of a recording.
/// The reading used to be fitted with the line as it came and without
/// it as it went, shrinking and growing back each time. The line's room
/// is kept once it has shown, so the reading changes size once, however
/// often the notice returns and whichever it is; a resize fits the
/// reading afresh, and without a line gives the room back.
#[test]
fn a_notice_that_comes_and_goes_resizes_the_big_meter_once() {
    use dmm_lib::error::Error;
    for mode in [BigMeterMode::Full, BigMeterMode::Minimal] {
        for (w, h) in [(1000.0, 540.0), (454.0, 240.0)] {
            let case = format!("{mode:?} at {w}x{h}");
            let mut app = ac_volts_with(["59.951", "Hz"], ["16.680", "ms"]);
            app.big_meter_mode = mode;
            let ctx = crate::app::styled_context();
            ctx.enable_accesskit();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
            let height = |app: &mut App, (w, h): (f32, f32)| {
                let nodes = meter_nodes_on(&ctx, app, w, h);
                if (w, h) == screen.size().into() {
                    assert_eq!(outside(&nodes, screen), [""; 0], "{case}");
                }
                label_exact(&nodes, " 118.16")
                    .expect("the value is drawn")
                    .height()
            };
            let alone = height(&mut app, (w, h));

            app.connection.last_error = Some(ConnectionIssue::of(Error::Timeout));
            let with_line = height(&mut app, (w, h));
            // The small window has room for a short one after the mode line.
            assert!(
                with_line < alone || w < 500.0 && with_line == alone,
                "{case}: the reading made no room for the line: {alone} to {with_line}"
            );
            let checksum = Error::ChecksumMismatch {
                expected: 0x01a3,
                actual: 0x0003,
            };
            let mut sizes = vec![alone, with_line];
            for issue in [
                None,
                Some(Error::Timeout),
                None,
                Some(checksum),
                None,
                Some(Error::Timeout),
                None,
            ] {
                app.connection.last_error = issue.map(ConnectionIssue::of);
                sizes.push(height(&mut app, (w, h)));
            }
            sizes.dedup();
            assert!(sizes.len() == 2, "{case}: {sizes:?}");

            height(&mut app, (w + 40.0, h + 20.0));
            let resized = height(&mut app, (w, h));
            assert!(
                (resized - alone).abs() <= 2.0,
                "{case}: a resize left the reading {resized} pt tall, from {alone}"
            );
        }
    }
}

/// In a wide, low window the notice goes under the mode line, and the value
/// keeps the size it had: on a line under it all it would shrink it. A title
/// too wide for that place has the line, and one that follows it stays there.
#[test]
fn a_notice_beside_the_reading_leaves_it_its_size() {
    use dmm_lib::error::Error;
    const VALUE: &str = "   3.28";
    for (w, h) in [(1219.0, 182.0), (813.0, 121.0)] {
        let case = format!("{w}x{h}");
        let mut app = big_meter_app(["3.28", "mV", "AC mV", "220mV"]);
        app.big_meter_mode = BigMeterMode::Minimal;
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let bounds = |app: &mut App, text: &str| {
            let nodes = meter_nodes_on(&ctx, app, w, h);
            label_exact(&nodes, text).unwrap_or_else(|| panic!("{case}: no {text:?}"))
        };
        let alone = bounds(&mut app, VALUE).height();

        app.connection.state = ConnectionState::Reconnecting;
        let line = bounds(&mut app, "Reconnecting...");
        let value = bounds(&mut app, VALUE);
        assert_eq!(value.height(), alone, "{case}: the value shrank");
        assert!(line.left() > value.right(), "{case}: {line:?}, {value:?}");
        assert!(line.top() >= bounds(&mut app, "AC mV").bottom(), "{case}");

        app.connection.state = ConnectionState::Connected;
        assert_eq!(bounds(&mut app, VALUE).height(), alone, "{case}: gone");

        // Wider than the window has room for beside the value.
        app.connection.last_error = Some(ConnectionIssue::of(Error::ChecksumMismatch {
            expected: 0x01a3,
            actual: 0x0003,
        }));
        let line = bounds(&mut app, "Meter sent data that could not be read");
        let value = bounds(&mut app, VALUE);
        assert!(line.top() >= value.bottom() - 0.5, "{case}: {line:?}");

        app.connection.last_error = Some(ConnectionIssue::of(Error::Timeout));
        assert_eq!(
            bounds(&mut app, VALUE).height(),
            value.height(),
            "{case}: a shorter title after it"
        );

        // In another window the long one is forgotten.
        app.connection.last_error = None;
        app.connection.state = ConnectionState::Reconnecting;
        let nodes = meter_nodes_on(&ctx, &mut app, w + 5.0, h);
        let value = label_exact(&nodes, VALUE).expect("the value");
        assert!(value.height() >= alone, "{case}: {value:?} once resized");
    }
}

/// The notice goes after the mode line while there is room, and nothing
/// moves for it: in a strip, where that is right of the value, and under it.
#[test]
fn a_notice_after_the_mode_line_moves_nothing() {
    for (w, h, stacked) in [(1288.0, 70.0, false), (686.0, 171.0, true)] {
        notice_after_the_mode_line(w, h, stacked);
    }
}

fn notice_after_the_mode_line(w: f32, h: f32, stacked: bool) {
    const VALUE: &str = "   3.28";
    let mut app = big_meter_app(["3.28", "mV", "AC mV", "220mV"]);
    app.big_meter_mode = BigMeterMode::Minimal;
    let m = app.last_measurement.as_mut().expect("a reading");
    m.flags.auto_range = false;
    let ctx = crate::app::styled_context();
    ctx.enable_accesskit();
    let bounds = |app: &mut App, text: &str| {
        let nodes = meter_nodes_on(&ctx, app, w, h);
        label_exact(&nodes, text).unwrap_or_else(|| panic!("no {text:?}"))
    };
    let alone = bounds(&mut app, VALUE);
    let mode = bounds(&mut app, "AC mV");
    assert_eq!(mode.top() >= alone.bottom() - 0.5, stacked);

    app.connection.state = ConnectionState::Reconnecting;
    let line = bounds(&mut app, "Reconnecting...");
    assert_eq!(bounds(&mut app, VALUE), alone, "the value moved");
    let now = bounds(&mut app, "AC mV");
    assert_eq!(now.left_center(), mode.left_center(), "the mode moved");
    assert!(line.left() > mode.right(), "{line:?}, {mode:?}");
    assert!(
        (line.center().y - mode.center().y).abs() < 1.5,
        "{line:?}, {mode:?}"
    );
}

/// A range step makes the mode line a character longer, and the meter's next
/// reading can be seconds away on a slow range. Whenever the window goes
/// idle, the frame it holds is inside it.
#[test]
fn the_frame_left_on_screen_after_a_range_step_is_in_the_window() {
    for (mode, w, h) in [
        (BigMeterMode::Full, 1390.0, 304.0),
        (BigMeterMode::Minimal, 1390.0, 157.0),
    ] {
        let case = format!("{mode:?} at {w}x{h}");
        let mut app = big_meter_app([" 15.070", "\u{00B5}F", "Capacitance", "22\u{00B5}F"]);
        app.big_meter_mode = mode;
        list_choices(
            &mut app,
            ["Capacitance", "Diode"],
            ["22\u{00B5}F", "220\u{00B5}F"],
        );
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        meter_nodes_on(&ctx, &mut app, w, h);

        app.last_measurement
            .as_mut()
            .expect("a reading")
            .range_label = "220\u{00B5}F".into();
        let mut frames = 0;
        let idle = loop {
            let out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                let ctx = ui.ctx().clone();
                app.show_window(ui, &ctx);
            });
            frames += 1;
            let repaint = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            if repaint > std::time::Duration::from_millis(100) {
                break a11y(&out).0;
            }
            assert!(frames < 12, "{case}: the window never went idle");
        };
        assert!(shows_text(&idle, "220\u{00B5}F"), "{case}: the range");
        assert_eq!(
            outside(&idle, screen),
            [""; 0],
            "{case}: idle after {frames} frames"
        );
    }
}

/// Clear takes the reading off the screen and leaves the meter read.
/// With no reading to keep still, the first missed read is waited for
/// in the placeholder, which used to say "No reading" for a timeout
/// first; in the big meter and with the meter alone.
#[test]
fn a_missed_read_with_no_reading_on_screen_is_waited_for_at_once() {
    for mode in [BigMeterMode::Full, BigMeterMode::Minimal, BigMeterMode::Off] {
        let mut app = big_meter_app([" 15.070", "\u{00B5}F", "Capacitance", "22\u{00B5}F"]);
        app.big_meter_mode = mode;
        app.settings.set_shown(Panel::Graph, false);
        app.settings.set_shown(Panel::Recording, false);
        app.connection.has_read = true;
        app.clear_session();
        assert!(app.connection.has_read, "Clear forgot the meter answered");

        app.connection.waiting_timeouts = 1;
        let nodes = meter_nodes(&mut app, 1000.0, 540.0);
        assert!(
            shows_text(&nodes, "Waiting for meter"),
            "{mode:?}: the first missed read says nothing"
        );
    }
}

/// One missed read draws no line under the big meter's reading, which
/// would shrink it and grow it back at every slow range change; the
/// second in a row does.
#[test]
fn one_missed_read_draws_no_line_under_the_big_meter() {
    for mode in [BigMeterMode::Full, BigMeterMode::Minimal] {
        let (w, h) = (1000.0, 540.0);
        let mut app = big_meter_app([" 15.070", "\u{00B5}F", "Capacitance", "22\u{00B5}F"]);
        app.big_meter_mode = mode;
        app.connection.has_read = true;
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let settled = meter_nodes_on(&ctx, &mut app, w, h);
        let value = |nodes: &[(NodeId, Node)]| label_exact(nodes, " 15.070").expect("a value");

        app.connection.waiting_timeouts = 1;
        let missed = meter_nodes_on(&ctx, &mut app, w, h);
        assert!(
            !shows_text(&missed, "Waiting for meter"),
            "{mode:?}: one missed read is on screen"
        );
        assert_eq!(
            value(&missed),
            value(&settled),
            "{mode:?}: the reading moved"
        );

        app.connection.waiting_timeouts = 2;
        let waiting = meter_nodes_on(&ctx, &mut app, w, h);
        assert!(
            shows_text(&waiting, "Waiting for meter"),
            "{mode:?}: a second missed read says nothing"
        );
    }
}

/// A meter that misses one read is waited for under the reading's own
/// size. With both panels hidden, a notice drawn after a single read timeout
/// would shrink the reading and all under it, and the next reading grow them
/// back. The meter alone takes the notice from the second read missed in a
/// row, and the statistics stay in the window; a meter that has yet to answer
/// is waited for from the first, with no reading to keep still.
#[test]
fn one_missed_read_leaves_the_reading_alone_at_its_size() {
    for (w, h) in [(1000.0, 540.0), (600.0, 400.0)] {
        let mut app = crate::app::test_support::connected_to("ut61eplus");
        app.settings.set_shown(Panel::Graph, false);
        app.settings.set_shown(Panel::Recording, false);
        app.connection.has_read = true;
        show_reading(
            &mut app,
            [" 15.070", "\u{00B5}F", "Capacitance", "22\u{00B5}F"],
        );
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        meter_nodes_on(&ctx, &mut app, w, h);
        let frame = |app: &mut App| {
            headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                let ctx = ui.ctx().clone();
                app.show_window(ui, &ctx);
            })
        };
        // Where the reading and the last line under it were drawn.
        let placed = |out: &egui::FullOutput| {
            let (nodes, _) = a11y(out);
            [" 15.070", "\u{03C3}"]
                .map(|text| text_bounds(&nodes, text).unwrap_or_else(|| panic!("no {text:?}")))
        };
        let settled = placed(&frame(&mut app));

        app.connection.waiting_timeouts = 1;
        for n in 0..6 {
            let out = frame(&mut app);
            assert_eq!(
                placed(&out),
                settled,
                "{w}x{h}: frame {n} after one missed read moved the window"
            );
            let repaint = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            assert!(
                repaint > std::time::Duration::from_millis(100),
                "{w}x{h}: frame {n} asked for another in {repaint:?}"
            );
        }

        app.connection.waiting_timeouts = 2;
        let waiting = meter_nodes_on(&ctx, &mut app, w, h);
        assert!(shows_text(&waiting, "Waiting for meter"), "the notice");
        assert_eq!(outside(&waiting, screen), [""; 0], "{w}x{h}: waiting");

        app.connection.waiting_timeouts = 0;
        meter_nodes_on(&ctx, &mut app, w, h);
        app.connection.has_read = false;
        app.connection.waiting_timeouts = 1;
        let unanswered = meter_nodes_on(&ctx, &mut app, w, h);
        assert!(
            shows_text(&unanswered, "Waiting for meter"),
            "{w}x{h}: a meter that never answered is waited for unseen"
        );
    }
}

/// The waiting notice's dots move at every timeout, and the reading keeps
/// its size through them and the app idles.
#[test]
fn the_waiting_dots_leave_the_reading_alone() {
    let (w, h) = (1000.0, 540.0);
    let mut app = crate::app::test_support::connected_to("ut61eplus");
    app.settings.set_shown(Panel::Graph, false);
    app.settings.set_shown(Panel::Recording, false);
    show_reading(&mut app, [" 118.26", "\u{03A9}", "\u{03A9}", "220\u{03A9}"]);
    let ctx = crate::app::styled_context();
    ctx.enable_accesskit();
    app.connection.waiting_timeouts = 1;
    let nodes = meter_nodes_on(&ctx, &mut app, w, h);
    assert!(shows_text(&nodes, "Waiting for meter"), "the notice");
    let (settled, _) = drawn_big(&ctx, &mut app, w, h);

    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
    for timeouts in 2..=9 {
        app.connection.waiting_timeouts = timeouts;
        let out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
            let ctx = ui.ctx().clone();
            app.show_window(ui, &ctx);
        });
        let (size, _) = drawn_big(&ctx, &mut app, w, h);
        assert_eq!(size, settled, "timeout {timeouts} resized the reading");
        let repaint = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        assert!(
            repaint > std::time::Duration::from_millis(100),
            "timeout {timeouts}: the frame asked for another in {repaint:?}"
        );
    }
}

/// Where a frame drew every node that has bounds: what a still window
/// must repeat from one frame to the next.
fn drawn(out: &egui::FullOutput) -> Vec<(NodeId, egui::Rect)> {
    let (nodes, _) = a11y(out);
    nodes
        .iter()
        .filter_map(|(id, n)| Some((*id, to_rect(n.bounds()?))))
        .collect()
}

/// The big meter on a reading with a frequency and a period under it, as
/// AC V shows them.
fn with_two_sub_values() -> App {
    use dmm_lib::measurement::{AuxValue, MeasuredValue};
    let row = |label: &'static str, digits: &str, unit: &'static str| AuxValue {
        label: label.into(),
        value: MeasuredValue::Normal(digits.trim().parse().unwrap_or(0.0)),
        unit: unit.into(),
        display_raw: Some(digits.to_string()),
        elapsed_secs: None,
    };
    let mut app = big_meter_app([" 118.16", "V", "AC V Hz", "220V"]);
    app.last_measurement.as_mut().expect("a reading").aux_values = vec![
        row("Frequency", "59.951", "Hz"),
        row("Period", "16.680", "ms"),
    ];
    app
}

/// Resize one window through `sizes` and hold it at each: after the first
/// frames, every further one must draw what the one before drew and ask for
/// no other. Returns the sizes that kept moving.
fn sizes_that_never_settle(app: &mut App, sizes: impl Iterator<Item = (u16, u16)>) -> Vec<String> {
    let ctx = crate::app::styled_context();
    ctx.enable_accesskit();
    let mut moving = Vec::new();
    for (w, h) in sizes {
        let screen =
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(f32::from(w), f32::from(h)));
        let mut frame = || {
            headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                let ctx = ui.ctx().clone();
                app.show_window(ui, &ctx);
            })
        };
        // The frames egui's own state, such as a scroll bar, takes to follow
        // the new size.
        for _ in 0..12 {
            frame();
        }
        let mut last = drawn(&frame());
        for n in 0..4 {
            let out = frame();
            let now = drawn(&out);
            let repaint = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            if now != last || repaint < std::time::Duration::from_millis(100) {
                moving.push(format!(
                    "{w}x{h}: frame {n} {}, next frame in {repaint:?}, asked by {:?}",
                    if now == last { "still" } else { "moved" },
                    ctx.repaint_causes()
                ));
                break;
            }
            last = now;
        }
    }
    moving
}

/// The reported window: AC V with its frequency and period under the
/// reading, the big meter 746 x 193, reached by a resize. The reading's
/// size was worked out from the size drawn the frame before, and here
/// that had no size it came back to: it changed every frame, for ever,
/// and each frame's new grid asked for the next. A band of sizes around
/// it, walked both ways as a dragged edge does.
#[test]
fn the_big_meter_with_sub_values_settles_at_every_size() {
    let mut app = with_two_sub_values();
    let band = (190..=198).step_by(2).flat_map(|h| {
        let widths: Vec<u16> = if h % 4 == 0 {
            (736..=756).collect()
        } else {
            (736..=756).rev().collect()
        };
        widths.into_iter().map(move |w| (w, h))
    });
    let walk = [(1200, 190), (746, 190), (746, 193)]
        .into_iter()
        .chain(band);
    let moving = sizes_that_never_settle(&mut app, walk);
    assert!(moving.is_empty(), "never settled:\n{}", moving.join("\n"));
}

#[test]
fn the_big_meter_puts_the_connection_issue_in_the_readout() {
    for mode in [BigMeterMode::Full, BigMeterMode::Minimal] {
        for (w, h) in [(1920.0, 1280.0), (1920.0, 435.0), (400.0, 300.0)] {
            let case = format!("{mode:?} at {w}x{h}");
            let mut app = stalled_app(mode);
            let nodes = meter_nodes(&mut app, w, h);
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));

            let title = text_bounds(&nodes, "No response from meter")
                .unwrap_or_else(|| panic!("{case}: the issue never reached the readout"));
            assert!(
                screen.contains_rect(title),
                "{case}: the title {title:?} hangs out of {screen:?}"
            );
            assert!(
                !shows_text(&nodes, BODY_PHRASE),
                "{case}: the steps were drawn under a window-filling reading"
            );
            let hint = text_bounds(&nodes, "for details")
                .unwrap_or_else(|| panic!("{case}: nothing says how to reach the steps"));
            assert!(
                screen.contains_rect(hint),
                "{case}: the hint {hint:?} hangs out of {screen:?}"
            );
        }
    }
}

/// With the big meter off, the readout and the help below it are exactly
/// what they always were — the placeholder says "No reading" and the
/// steps are on screen, not hidden behind a hover. Both layouts that keep
/// the help: the reading column, and the meter-only branch the hidden
/// panels also lead to.
#[test]
fn the_normal_layout_still_draws_the_whole_help() {
    let mut app = stalled_app(BigMeterMode::Off);
    let column = frame_nodes(&mut app, 1000.0, 700.0, |app, ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            app.show_column(ui, 0, crate::app::test_support::SIDE_COLUMN);
        });
    });

    // The case the meter-only branch also serves: both panels hidden.
    app.settings.set_shown(Panel::Graph, false);
    app.settings.set_shown(Panel::Recording, false);
    let meter = meter_nodes(&mut app, 1000.0, 700.0);

    for (name, nodes) in [("the reading column", column), ("the big meter off", meter)] {
        assert!(
            shows_text(&nodes, "No reading"),
            "{name}: the readout stopped saying \"No reading\""
        );
        assert!(
            shows_text(&nodes, "No response from meter"),
            "{name}: the help lost its title"
        );
        assert!(
            shows_text(&nodes, BODY_PHRASE),
            "{name}: the help lost its steps"
        );
    }
}

/// Settings' **Shortcuts** row opens the help on its editor, and the
/// row's button has the focus again once Esc closes it.
#[test]
fn the_settings_row_opens_the_shortcut_editor_and_gets_focus_back() {
    const BUTTON: &str = "Customize keyboard shortcuts";
    // No connect attempt: its outcome would change the screen between
    // the frame the click is aimed on and the click. On a release
    // version, What's New would open over Settings and take the click.
    let settings = Settings {
        auto_connect: false,
        last_seen_version: Some(env!("CARGO_PKG_VERSION").to_string()),
        ..Settings::default()
    };
    let mut app = App::from_settings(settings, dmm_lib::Clock::real());
    app.settings_open = true;
    let ctx = crate::app::styled_context();
    ctx.enable_accesskit();
    let mut frame = eframe::Frame::_new_kittest();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1000.0));
    let mut run = |app: &mut App, events: Vec<egui::Event>| {
        headless_frame(&ctx, Some(screen), None, events, |ui| {
            eframe::App::ui(app, ui, &mut frame)
        })
    };
    let settle =
        |app: &mut App, run: &mut dyn FnMut(&mut App, Vec<egui::Event>) -> egui::FullOutput| {
            let mut out = run(app, vec![]);
            for _ in 0..4 {
                out = run(app, vec![]);
            }
            out
        };
    let focused = |out: &egui::FullOutput| {
        let (nodes, focus) = a11y(out);
        let focus = focus?;
        nodes
            .into_iter()
            .find(|(id, _)| *id == focus)
            .and_then(|(_, n)| n.label().map(str::to_string))
    };

    let out = settle(&mut app, &mut run);
    let at = node_centre(&out, |l| l == BUTTON).expect("the Shortcuts row");
    for events in click_frames(at, egui::PointerButton::Primary) {
        run(&mut app, events);
    }
    let out = settle(&mut app, &mut run);
    assert!(
        app.shortcut_help.open && app.shortcut_help.editor.is_some(),
        "the editor is open"
    );
    assert_eq!(focused(&out).as_deref(), Some("Done"));

    run(
        &mut app,
        crate::app::test_support::key_tap(egui::Key::Escape),
    );
    let out = settle(&mut app, &mut run);
    assert!(!app.shortcut_help.open, "Esc closed the help");
    assert_eq!(focused(&out).as_deref(), Some(BUTTON));
}

/// Settings closed by its key from one of its rows gives the focus
/// back to what had it when Settings opened, or to the gear when
/// nothing had; a click on a row is not needed to lose it.
#[test]
fn settings_closed_by_its_key_gives_the_focus_back() {
    use crate::app::test_support::{key_tap, key_tap_with};
    let ctx = crate::app::styled_context();
    ctx.enable_accesskit();
    let mut frame = eframe::Frame::_new_kittest();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1000.0));
    let focused = |out: &egui::FullOutput| {
        let (nodes, focus) = a11y(out);
        let focus = focus?;
        nodes
            .into_iter()
            .find(|(id, _)| *id == focus)
            .and_then(|(_, n)| n.label().map(str::to_string))
    };
    let ctrl_comma = || key_tap_with(egui::Key::Comma, egui::Modifiers::COMMAND);
    for tab_first in [true, false] {
        // No connect attempt: one still running when Tab lands shows
        // Cancel, and the same button reads Connect once it fails.
        let settings = Settings {
            auto_connect: false,
            ..Settings::default()
        };
        let mut app = App::from_settings(settings, dmm_lib::Clock::real());
        let mut run = |app: &mut App, events: Vec<egui::Event>| {
            let mut out = headless_frame(&ctx, Some(screen), None, events, |ui| {
                eframe::App::ui(app, ui, &mut frame)
            });
            for _ in 0..3 {
                out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                    eframe::App::ui(app, ui, &mut frame)
                });
            }
            out
        };
        ctx.memory_mut(|m| m.stop_text_input());
        let mut out = run(&mut app, vec![]);
        if tab_first {
            out = run(&mut app, key_tap(egui::Key::Tab));
        }
        let before = focused(&out);
        assert_eq!(before.is_some(), tab_first);
        run(&mut app, ctrl_comma());
        assert!(app.settings_open);
        let mut tabs = 0;
        while focused(&out).as_deref() != Some("Compact") {
            tabs += 1;
            assert!(tabs < 80, "Tab never reached the Density row");
            out = run(&mut app, key_tap(egui::Key::Tab));
        }
        let out = run(&mut app, ctrl_comma());
        assert!(!app.settings_open);
        let expected = before.unwrap_or_else(|| "Settings".to_string());
        assert_eq!(focused(&out), Some(expected), "tab first: {tab_first}");
    }
}

/// Esc closes Settings, but a list open in it, a text field and a
/// dialog over it take the key first, and Android's Back is the same
/// key.
#[test]
fn esc_closes_settings_after_what_is_nearer() {
    use crate::app::test_support::key_tap;
    let ctx = crate::app::styled_context();
    ctx.enable_accesskit();
    let mut frame = eframe::Frame::_new_kittest();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1000.0));
    let settings = Settings {
        auto_connect: false,
        ..Settings::default()
    };
    let mut app = App::from_settings(settings, dmm_lib::Clock::real());
    let mut run = |app: &mut App, events: Vec<egui::Event>| {
        headless_frame(&ctx, Some(screen), None, events, |ui| {
            eframe::App::ui(app, ui, &mut frame)
        });
        headless_frame(&ctx, Some(screen), None, vec![], |ui| {
            eframe::App::ui(app, ui, &mut frame)
        })
    };
    let gear_open = |out: &egui::FullOutput| {
        let (nodes, _) = a11y(out);
        nodes
            .iter()
            .find(|(_, n)| n.label() == Some("Settings"))
            .and_then(|(_, n)| n.is_expanded())
    };
    let esc = || key_tap(egui::Key::Escape);
    assert_eq!(gear_open(&run(&mut app, vec![])), Some(false));
    app.settings_open = true;
    assert_eq!(gear_open(&run(&mut app, vec![])), Some(true));

    let list = egui::Id::unique("a list open in the panel");
    egui::Popup::open_id(&ctx, list);
    run(&mut app, esc());
    assert!(app.settings_open, "Esc was the open list's");
    egui::Popup::close_all(&ctx);

    app.typing_last_frame = true;
    run(&mut app, esc());
    assert!(app.settings_open, "Esc was the text field's");

    app.shortcut_help.open = true;
    run(&mut app, vec![]);
    run(&mut app, esc());
    assert!(!app.shortcut_help.open && app.settings_open);
    run(&mut app, vec![]);

    // The edge swipe that is Back: a touch that ends without a release.
    let at = egui::pos2(2.0, 500.0);
    let press = egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    };
    run(&mut app, vec![egui::Event::PointerMoved(at), press]);
    run(&mut app, esc());
    assert!(app.settings_open, "Esc was the drag's");
    run(&mut app, vec![egui::Event::PointerGone]);

    let mut back = key_tap(egui::Key::BrowserBack);
    run(&mut app, back.clone());
    assert!(app.settings_open, "a desktop's browser key is no Esc");
    assert!(settings_focus::back_as_escape(&mut back, &mut false));
    app.back_pressed = true;
    run(&mut app, back);
    assert!(!app.settings_open && !app.back_pressed);
}

/// Esc closing Settings gives the focus back from one of its rows and
/// to the gear that had it, and to nothing else: Space would press the
/// gear. A held Esc's repeats close nothing.
#[test]
fn esc_returns_only_the_focus_settings_had() {
    use crate::app::test_support::key_tap;
    let ctx = crate::app::styled_context();
    ctx.enable_accesskit();
    let mut frame = eframe::Frame::_new_kittest();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1000.0));
    let settings = Settings {
        auto_connect: false,
        ..Settings::default()
    };
    let mut app = App::from_settings(settings, dmm_lib::Clock::real());
    let mut run = |app: &mut App, events: Vec<egui::Event>| {
        let mut out = headless_frame(&ctx, Some(screen), None, events, |ui| {
            eframe::App::ui(app, ui, &mut frame)
        });
        for _ in 0..3 {
            out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                eframe::App::ui(app, ui, &mut frame)
            });
        }
        out
    };
    for (on, after) in [
        (Some("Compact"), Some("Settings")),
        (Some("Settings"), Some("Settings")),
        (Some("Connect"), None),
        (None, None),
    ] {
        app.settings_open = true;
        app.settings_focus = SettingsFocus::default();
        ctx.memory_mut(|m| m.stop_text_input());
        let mut out = run(&mut app, vec![]);
        let mut tabs = 0;
        while on.is_some() && focused_label(&out).as_deref() != on {
            tabs += 1;
            assert!(tabs < 120, "Tab never reached {on:?}");
            out = run(&mut app, key_tap(egui::Key::Tab));
        }
        // egui tells a repeat by the key being down already.
        let press = key_tap(egui::Key::Escape).remove(0);
        let out = run(&mut app, vec![press.clone()]);
        assert!(!app.settings_open, "{on:?}");
        assert_eq!(focused_label(&out).as_deref(), after, "from {on:?}");
        app.settings_open = true;
        run(&mut app, vec![press]);
        assert!(app.settings_open, "a repeat closed it");
        run(&mut app, key_tap(egui::Key::Escape).split_off(1));
    }
}

/// The label of the AccessKit node with the focus.
fn focused_label(out: &egui::FullOutput) -> Option<String> {
    let (nodes, focus) = a11y(out);
    let focus = focus?;
    nodes
        .into_iter()
        .find(|(id, _)| *id == focus)
        .and_then(|(_, n)| n.label().map(str::to_string))
}

/// Back leaves the app once it has nothing to close; Esc never does.
#[test]
fn back_leaves_the_app_when_nothing_is_open() {
    use crate::app::test_support::key_tap;
    let ctx = crate::app::styled_context();
    let mut app = App::from_settings(Settings::default(), dmm_lib::Clock::real());
    let leaves = |app: &mut App, back: bool| {
        app.back_pressed = back;
        let mut leave = false;
        headless_frame(&ctx, None, None, key_tap(egui::Key::Escape), |ui| {
            leave |= app.handle_escape(ui.ctx());
        });
        leave
    };
    assert!(leaves(&mut app, true));
    assert!(!leaves(&mut app, false), "Esc");
    app.settings_open = true;
    assert!(!leaves(&mut app, true), "it closed Settings");
    assert!(!app.settings_open);
    app.typing_last_frame = true;
    assert!(!leaves(&mut app, true), "it left the text field");
}

/// Back acts when it is let go, once however long it was held, and not
/// when the window lost the focus under the press.
#[test]
fn back_acts_on_its_release() {
    use crate::app::test_support::key_tap;
    let tap = key_tap(egui::Key::BrowserBack);
    let (press, release) = (&tap[0], &tap[1]);
    let mut down = false;
    let mut back = |events: &[&egui::Event]| {
        let mut events: Vec<_> = events.iter().copied().cloned().collect();
        let back = settings_focus::back_as_escape(&mut events, &mut down);
        (back, events.len())
    };
    assert_eq!(back(&[press]), (false, 0));
    assert_eq!(back(&[press, press]), (false, 0), "repeats");
    assert_eq!(back(&[release]), (true, 2), "Esc down and up");
    assert_eq!(back(&[release]), (false, 0), "no press of ours");
    let unfocused = egui::Event::WindowFocused(false);
    assert_eq!(back(&[press, &unfocused, release]), (false, 1));
}

/// `--mock-mode` saves the mode's label for the session, which the
/// Settings row matches on, whatever alias was typed, and keeps the
/// file's own value to save back.
#[test]
fn a_mock_mode_alias_is_kept_as_its_label() {
    let mode: dmm_lib::mock::MockMode = "temp_dual".parse().unwrap();
    let mut settings = Settings::default();
    settings.shared.mock_mode = "saved".to_string();
    let app = App::from_cli(
        settings,
        crate::CliOverrides {
            mock_mode: Some(mode),
            ..crate::CliOverrides::none()
        },
    );
    assert_eq!(app.settings.shared.mock_mode, mode.label());
    assert_ne!(mode.label(), "temp_dual", "an alias, not the label");
    assert_eq!(app.settings.overrides.mock_mode.as_deref(), Some("saved"));
}

/// The viewport commands the first frame of an app on `settings`
/// sends, and the app after it. On the simulated meter, so an
/// auto-connect opens no cable, and with What's New already seen.
fn first_frame(
    settings: Settings,
    cli: crate::CliOverrides,
    on_wayland: bool,
) -> (Vec<egui::ViewportCommand>, App) {
    let settings = Settings {
        last_seen_version: Some(env!("CARGO_PKG_VERSION").to_string()),
        ..settings
    };
    let mut app = App::from_cli(settings, cli);
    app.settings.shared.device_family = "mock".to_string();
    app.on_wayland = on_wayland;
    let ctx = crate::app::styled_context();
    let out = crate::app::test_support::headless_run(&ctx, Default::default(), |ui| {
        app.on_first_frame(ui.ctx());
    });
    let commands = out
        .viewport_output
        .get(&egui::ViewportId::ROOT)
        .map(|v| v.commands.clone())
        .unwrap_or_default();
    (commands, app)
}

/// The window is put on top and maximized as the settings say, on top
/// only where the system lets an app ask.
#[test]
fn the_first_frame_restores_the_window() {
    let no_connect = Settings {
        auto_connect: false,
        ..Settings::default()
    };
    let on_top = egui::ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop);
    let maximized = egui::ViewportCommand::Maximized(true);
    let (plain, _) = first_frame(no_connect.clone(), crate::CliOverrides::none(), false);
    assert!(
        !plain.contains(&on_top) && !plain.contains(&maximized),
        "{plain:?}"
    );

    let both = Settings {
        always_on_top: true,
        window_maximized: true,
        ..no_connect
    };
    let (x11, _) = first_frame(both.clone(), crate::CliOverrides::none(), false);
    assert!(x11.contains(&on_top) && x11.contains(&maximized), "{x11:?}");
    let (wayland, _) = first_frame(both, crate::CliOverrides::none(), true);
    assert!(!wayland.contains(&on_top), "{wayland:?}");
    assert!(wayland.contains(&maximized), "{wayland:?}");
}

/// `--import` makes the file the session: no meter is opened beside
/// it, even with auto-connect on. Without it, auto-connect connects.
#[test]
fn an_import_on_the_command_line_beats_auto_connect() {
    let dir = tempfile::tempdir().unwrap();
    let import = crate::CliOverrides {
        import: Some(dir.path().join("bench.csv")),
        ..crate::CliOverrides::none()
    };
    let (_, app) = first_frame(Settings::default(), import, false);
    assert!(app.settings.auto_connect);
    assert!(app.source.import_job.is_some());
    assert!(app.source.cli_import.is_none(), "taken");
    assert_eq!(app.connection.state, ConnectionState::Disconnected);

    let (_, mut app) = first_frame(Settings::default(), crate::CliOverrides::none(), false);
    assert!(app.source.import_job.is_none());
    assert_ne!(app.connection.state, ConnectionState::Disconnected);
    app.disconnect();
}

/// The tests' contexts draw letters without hinting: no text is another size
/// for it.
#[test]
fn hinting_moves_no_text() {
    let sizes = |hinted: bool| {
        let ctx = styled_context();
        ctx.all_styles_mut(|style| style.visuals.text_options.font_hinting = hinted);
        let mut sizes = Vec::new();
        headless_frame(&ctx, None, None, vec![], |ui| {
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                for size in 110..400 {
                    let font = egui::FontId::new(size as f32 / 10.0, family.clone());
                    let text = "Min 0.4567 mV \u{2126} Wj".to_owned();
                    let color = egui::Color32::WHITE;
                    let galley = ui.fonts_mut(|f| f.layout_no_wrap(text, font, color));
                    sizes.push(galley.rect);
                }
            }
        });
        sizes
    };
    assert_eq!(sizes(true), sizes(false));
}
