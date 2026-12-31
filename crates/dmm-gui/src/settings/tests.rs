use super::*;

/// A key a newer build wrote survives this build's save, written once;
/// the shared keys and this build's own still land in their fields.
#[test]
fn a_save_keeps_the_keys_a_newer_build_wrote() {
    let s: Settings = serde_json::from_str(
        r#"{"theme":"Light","device_family":"ut61eplus","future_key":{"a":1}}"#,
    )
    .unwrap();
    assert_eq!(s.theme, ThemeMode::Light);
    assert_eq!(s.shared.device_family, "ut61eplus");
    assert_eq!(s.unknown.keys().collect::<Vec<_>>(), ["future_key"]);

    let saved = s.file_contents().unwrap();
    let back: serde_json::Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(back["future_key"], serde_json::json!({"a": 1}));
    assert_eq!(saved.matches("\"theme\"").count(), 1, "{saved}");
    assert_eq!(saved.matches("\"device_family\"").count(), 1, "{saved}");
}

/// A file that can't be parsed, as JSON or as these settings, loads as
/// the defaults with the problem reported, and once kept is copied to
/// `.bad` beside itself, byte for byte, over an older copy, the original
/// left in place.
#[test]
fn a_broken_settings_file_is_kept_as_bad() {
    for (name, contents) in [
        ("json", r#"{"theme": "Light","#),
        ("enum", r#"{"theme": "Sepia", "show_graph": false}"#),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let bad = dir.path().join("settings.json.bad");
        std::fs::write(&bad, "an older copy").unwrap();
        std::fs::write(&path, contents).unwrap();
        let (s, unreadable) = Settings::read(&path);
        assert_eq!(
            std::fs::read_to_string(&bad).unwrap(),
            "an older copy",
            "{name}: copied before it was kept"
        );
        assert_eq!(
            unreadable.map(Unreadable::keep),
            Some(LoadProblem {
                path: path.clone(),
                kept: Some(bad.clone()),
            }),
            "{name}"
        );
        assert_eq!(s.theme, ThemeMode::Dark, "{name}: not the defaults");
        assert!(s.shows(Panel::Graph), "{name}: not the defaults");
        assert_eq!(std::fs::read_to_string(&bad).unwrap(), contents, "{name}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), contents, "{name}");
    }
}

/// A file that isn't UTF-8 fails to read as text, and is kept as `.bad`
/// all the same, byte for byte, the original left in place.
#[test]
fn a_settings_file_that_is_not_text_is_kept_as_bad() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let bad = dir.path().join("settings.json.bad");
    let contents = b"{\"theme\": \"\xff\"}";
    std::fs::write(&path, contents).unwrap();
    let (s, unreadable) = Settings::read(&path);
    assert!(!bad.exists(), "copied before it was kept");
    assert_eq!(
        unreadable.map(Unreadable::keep),
        Some(LoadProblem {
            path: path.clone(),
            kept: Some(bad.clone()),
        })
    );
    assert_eq!(s.theme, ThemeMode::Dark, "not the defaults");
    assert_eq!(std::fs::read(&bad).unwrap(), contents);
    assert_eq!(std::fs::read(&path).unwrap(), contents);
}

/// A file that is there but can't be read is reported, with no copy.
#[test]
fn an_unreadable_settings_file_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    // A folder in the file's place: it exists, and reading it fails.
    let path = dir.path().join("settings.json");
    std::fs::create_dir(&path).unwrap();
    let (_, unreadable) = Settings::read(&path);
    assert_eq!(
        unreadable.map(Unreadable::keep),
        Some(LoadProblem {
            path: path.clone(),
            kept: None,
        })
    );
    assert!(!dir.path().join("settings.json.bad").exists());
}

/// A good file, or none, is no problem and leaves no copy.
#[test]
fn a_good_or_missing_settings_file_is_no_problem() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let (s, unreadable) = Settings::read(&path);
    assert!(unreadable.is_none(), "missing");
    assert_eq!(s.theme, ThemeMode::Dark, "missing: not the defaults");
    std::fs::write(&path, r#"{"theme": "Light"}"#).unwrap();
    let (s, unreadable) = Settings::read(&path);
    assert!(unreadable.is_none(), "valid");
    assert_eq!(s.theme, ThemeMode::Light, "valid: not read");
    assert!(!dir.path().join("settings.json.bad").exists());
}

/// What loading adds to the file's values: a file that saved no meter
/// detects one, an id saved stays as written even where this build
/// knows no such meter, and a value out of range is pulled back in.
#[test]
fn loading_detects_an_unsaved_meter_and_pulls_values_in_range() {
    use dmm_lib::protocol::registry::AUTO_DEVICE_ID;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    std::fs::write(&path, r#"{"max_samples": 5, "device_family": ""}"#).unwrap();
    let (s, unreadable) = Settings::load_from(Some(&path));
    assert!(unreadable.is_none());
    assert_eq!(s.max_samples, MIN_MAX_SAMPLES);
    assert_eq!(s.shared.device_family, AUTO_DEVICE_ID);

    for saved in ["ut61eplus", "a-meter-from-a-later-build"] {
        let contents = format!(r#"{{"device_family": "{saved}"}}"#);
        std::fs::write(&path, contents).unwrap();
        let (s, _) = Settings::load_from(Some(&path));
        assert_eq!(s.shared.device_family, saved);
    }

    let (s, unreadable) = Settings::load_from(None);
    assert!(unreadable.is_none());
    assert_eq!(s.shared.device_family, AUTO_DEVICE_ID, "no file");
    assert_eq!(s.max_samples, DEFAULT_MAX_SAMPLES);
}

/// The suite never reads or writes the settings file of whoever runs it,
/// nor the files beside it, which are found from it.
#[test]
fn the_suite_never_reaches_the_users_files() {
    assert_eq!(settings_file(), None);
    assert_eq!(crate::theme::named::user_dir(), None);
}

/// A drag that keeps changing the colour saves once, half a second
/// after it stops. Explicit instants: nothing here touches the real
/// settings file.
#[test]
fn a_colour_drag_saves_once_after_it_settles() {
    let ms = Duration::from_millis;
    let t0 = Instant::now();
    let mut s = Settings::default();
    let mut save = DeferredSave::new(&s);
    save.check(&s, t0);
    assert_eq!(save.poll(t0), SaveDue::Idle, "nothing changed");
    s.color_overrides.dark.accent = Some(HexColor(Color32::from_rgb(1, 2, 3)));
    save.check(&s, t0);
    assert_eq!(save.poll(t0 + ms(200)), SaveDue::Wait(ms(300)));
    save.check(&s, t0 + ms(300));
    assert_eq!(save.poll(t0 + ms(300)), SaveDue::Wait(ms(200)), "unchanged");
    s.color_overrides.dark.accent = Some(HexColor(Color32::from_rgb(4, 5, 6)));
    save.check(&s, t0 + ms(400));
    assert_eq!(save.poll(t0 + ms(600)), SaveDue::Wait(ms(300)));
    assert_eq!(save.poll(t0 + ms(900)), SaveDue::Now, "exactly due");
    save.check(&s, t0 + ms(1000));
    assert_eq!(save.poll(t0 + ms(1000)), SaveDue::Idle);
}

/// Quitting mid-delay still owes the save, once.
#[test]
fn a_pending_save_is_taken_once() {
    let mut s = Settings::default();
    let mut save = DeferredSave::new(&s);
    assert!(!save.take_pending());
    s.zoom_pct = 150;
    save.check(&s, Instant::now());
    assert!(save.take_pending());
    assert!(!save.take_pending());
}

/// Any field the file holds is saved when it changes, with no call
/// from the control that changed it; a CLI override is not, until a
/// choice clears it.
#[test]
fn a_change_to_the_file_is_owed_a_save() {
    let owed = |save: &mut DeferredSave, s: &Settings| {
        save.check(s, Instant::now());
        save.take_pending()
    };
    let mut s = Settings::default();
    let mut save = DeferredSave::new(&s);
    s.set_shown(Panel::Statistics, false);
    assert!(owed(&mut save, &s), "a top-level field");
    s.shared.language = "fr".to_string();
    assert!(owed(&mut save, &s), "a shared field");
    s.hidden_series.insert("Max".to_string());
    assert!(owed(&mut save, &s), "a collection");
    assert!(!owed(&mut save, &s), "saved, then unchanged");

    s.overrides.mock_mode = Some(s.shared.mock_mode.clone());
    s.shared.mock_mode = "dcv".to_string();
    assert!(!owed(&mut save, &s), "under a flag: the file keeps its own");
    s.overrides.mock_mode = None;
    assert!(owed(&mut save, &s), "picked: the file takes it");
    s.load_problem = Some(LoadProblem {
        path: PathBuf::new(),
        kept: None,
    });
    assert!(!owed(&mut save, &s), "not in the file");
}

/// Every field is on unless the user turned it off, including one a
/// later release adds to the panel.
#[test]
fn a_missing_spec_field_is_shown() {
    let s: Settings = serde_json::from_str(r#"{"spec_fields":{"notes":false}}"#).unwrap();
    assert_eq!(
        s.spec_fields,
        SpecFields {
            notes: false,
            ..SpecFields::default()
        }
    );
}

/// A capture is asked for three days after the meter's first reading,
/// never once dismissed, and a clock set back only delays it.
#[test]
fn a_capture_is_asked_for_after_three_days() {
    let first_used: jiff::Timestamp = "2026-11-01T08:15:02Z".parse().unwrap();
    let after = |hours| first_used + jiff::SignedDuration::from_hours(hours);
    let ask = CaptureAsk {
        first_used,
        dismissed: false,
    };
    assert!(!ask.is_due(after(71)));
    assert!(ask.is_due(after(72)));
    assert!(!ask.is_due(after(-100)), "the clock was set back");
    let dismissed = CaptureAsk {
        dismissed: true,
        ..ask
    };
    assert!(!dismissed.is_due(after(1000)));
}

/// The meters read are kept by id with the time of the first reading; a
/// file from before has none, and none writes nothing.
#[test]
fn the_capture_asks_round_trip() {
    let old: Settings = serde_json::from_str(r#"{"theme":"Light"}"#).unwrap();
    assert!(old.capture_asks.is_empty());
    let json = serde_json::to_string(&old).unwrap();
    assert!(!json.contains("capture_asks"), "{json}");

    let json = r#"{"capture_asks":{"ut8803":{"first_used":"2026-11-01T08:15:02Z"}}}"#;
    let s: Settings = serde_json::from_str(json).unwrap();
    let ask = &s.capture_asks["ut8803"];
    assert!(!ask.dismissed);
    let again: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(again.capture_asks, s.capture_asks);
}

/// A file from before hidden traces were remembered hides none, and an
/// empty set writes nothing. Nor did it choose solid lines.
#[test]
fn no_hidden_traces_by_default() {
    let s: Settings = serde_json::from_str(r#"{"theme":"Light"}"#).unwrap();
    assert!(s.hidden_series.is_empty());
    assert_eq!(s.graph_lines, GraphLines::Patterned);
    let json = serde_json::to_string(&Settings::default()).unwrap();
    assert!(!json.contains("hidden_series"), "{json}");
}

/// Until the user picks, Touch on Android and Compact elsewhere; a pick
/// holds on either.
#[test]
fn density_follows_the_platform_until_picked() {
    let mut s = Settings::default();
    let platform = if cfg!(target_os = "android") {
        Density::Touch
    } else {
        Density::Compact
    };
    assert_eq!(s.density(), platform);
    for picked in [Density::Compact, Density::Touch] {
        s.density = Some(picked);
        assert_eq!(s.density(), picked);
    }
}

#[test]
fn default_settings() {
    let s = Settings::default();
    assert!(Panel::ALL.into_iter().all(|p| s.shows(p)));
    assert!(s.specs_expanded());
    assert!(s.query_device_name);
    assert_eq!(s.theme, ThemeMode::Dark);
}

/// A fresh install names no meter: the device it opens is the one that
/// answers, not the family whose tables happen to be the fallback.
#[test]
fn the_default_device_is_auto_detect() {
    assert_eq!(
        Settings::default().shared.device_family,
        dmm_lib::protocol::registry::AUTO_DEVICE_ID
    );
    // And a config file written before the field existed lands there too,
    // rather than on a model the user never picked.
    let s: Settings = serde_json::from_str(r#"{"theme":"Light"}"#).unwrap();
    let pick = dmm_shared::session::resolve_device(None, Some(&s.shared)).unwrap();
    assert_eq!(pick.id(), dmm_lib::protocol::registry::AUTO_DEVICE_ID);
}

#[test]
fn shared_field_serializes_at_top_level() {
    // Guardrail against accidental #[serde(flatten)] removal: the
    // on-disk JSON must keep `device_family` as a top-level field so
    // dmm-cli's SharedSettings deserialize continues to work.
    let s = Settings::default();
    let json = serde_json::to_string(&s).unwrap();
    assert!(
        json.contains("\"device_family\":"),
        "device_family must be a top-level field, got: {json}"
    );
    assert!(
        !json.contains("\"shared\":"),
        "shared substruct should be flattened away, got: {json}"
    );
}

#[test]
fn shared_settings_crate_can_read_gui_written_json() {
    // The core of the shared-schema contract: a JSON blob written by
    // the GUI must deserialize cleanly into dmm_shared::SharedSettings
    // with the correct device_family. If the contract drifts, this test
    // fails loudly instead of the CLI silently falling through to the
    // default device.
    let s = Settings {
        shared: SharedSettings {
            device_family: "vc880".to_string(),
            ..SharedSettings::default()
        },
        ..Default::default()
    };
    let json = serde_json::to_string(&s).unwrap();
    let shared: dmm_shared::SharedSettings = serde_json::from_str(&json).unwrap();
    assert_eq!(shared.device_family, "vc880");
}

/// The other way round: a file `dmm-cli config` made, holding only the
/// shared keys that were set, loads with its values and the defaults.
#[test]
fn a_file_dmm_cli_wrote_loads() {
    let json = r#"{
            "device_family": "ut61eplus",
            "bluetooth": false,
            "bluetooth_device": {
                "selector": "12:34:56:78:9A:BC",
                "name": "12:34:56:78:9A:BC",
                "report_asked": false
            }
        }"#;
    let s: Settings = serde_json::from_str(json).unwrap();
    assert_eq!(s.shared.device_family, "ut61eplus");
    assert!(!s.shared.bluetooth);
    let device = s.shared.bluetooth_device.expect("the device chosen");
    assert_eq!(device.selector, "12:34:56:78:9A:BC");
    assert_eq!(s.theme, Settings::default().theme);
}

/// A file written before shortcuts could be changed has no
/// `keybindings`, and one that never changed a key gets none written.
#[test]
fn keybindings_are_only_in_a_file_that_changed_one() {
    let old: Settings = serde_json::from_str(r#"{"theme":"Light"}"#).unwrap();
    assert!(old.keybindings.is_empty());
    let saved = old.file_contents().unwrap();
    assert!(!saved.contains("keybindings"), "{saved}");

    // An empty list is a choice — no key — and is kept as one.
    let unbound: Settings = serde_json::from_str(r#"{"keybindings":{"connect":[]}}"#).unwrap();
    assert_eq!(unbound.keybindings["connect"], Vec::<String>::new());
    let saved: serde_json::Value = serde_json::from_str(&unbound.file_contents().unwrap()).unwrap();
    assert_eq!(saved["keybindings"], serde_json::json!({"connect": []}));
}

#[test]
fn settings_roundtrip() {
    let mut s = Settings {
        shared: SharedSettings {
            device_family: "ut8803".to_string(),
            bluetooth: false,
            mock_mode: "dcv".to_string(),
            language: "fr".to_string(),
            bluetooth_device: Some(dmm_shared::BluetoothDevice {
                selector: "12:34:56:78:9A:BC".to_string(),
                name: "CM2100B".to_string(),
                report_asked: true,
            }),
        },
        theme: ThemeMode::Light,
        named_theme: Some("Desert".to_string()),
        spec_fields: SpecFields {
            notes: false,
            ..SpecFields::default()
        },
        query_device_name: false,
        auto_connect: false,
        always_on_top: true,
        hide_decorations: true,
        full_screen: true,
        zoom_pct: 150,
        density: Some(Density::Touch),
        sample_interval_ms: 500,
        max_samples: 2_000_000,
        color_preset: ColorPreset::HighContrast,
        color_overrides: ColorOverrides::default(),
        graph_lines: GraphLines::Solid,
        layouts: layouts::Layouts::default(),
        last_seen_version: Some("0.3.0".to_string()),
        check_for_updates: false,
        announce_interval_secs: None,
        announce_only_focused: true,
        last_folder: Some(PathBuf::from("/data/bench")),
        window_size: Some([1300.0, 900.0]),
        window_maximized: true,
        histogram_width: 120.0,
        histogram_height: 70.0,
        hidden_series: BTreeSet::from(["Period".to_string()]),
        capture_asks: BTreeMap::from([(
            "ut8803".to_string(),
            CaptureAsk {
                first_used: jiff::Timestamp::UNIX_EPOCH,
                dismissed: true,
            },
        )]),
        meters: {
            let mut meters = Meters::default();
            meters.set_pins("ut181a", "V DC", [("Max", true), ("Min", false)]);
            meters
        },
        keybindings: BTreeMap::from([
            ("pause".to_string(), vec!["F14".to_string()]),
            ("connect".to_string(), Vec::new()),
        ]),
        overrides: Overrides::default(),
        user_themes: Arc::default(),
        load_problem: None,
        unknown_saved_device: None,
        unknown: serde_json::Map::from_iter([("future".to_string(), serde_json::json!(1))]),
    };
    for panel in [Panel::Graph, Panel::Recording, Panel::Specifications] {
        s.set_shown(panel, false);
    }
    s.set_specs_expanded(false);
    s.set_side_column_width(300.0);
    s.set_recording_heights(200.0);
    let json = serde_json::to_string(&s).unwrap();
    let deserialized: Settings = serde_json::from_str(&json).unwrap();
    // Every field this build writes is one it reads back as its own.
    assert_eq!(deserialized.unknown, s.unknown);
    assert_eq!(deserialized.hidden_series, s.hidden_series);
    assert_eq!(deserialized.capture_asks, s.capture_asks);
    assert_eq!(deserialized.meters, s.meters);
    assert_eq!(deserialized.keybindings, s.keybindings);
    assert_eq!(deserialized.graph_lines, GraphLines::Solid);
    assert_eq!(deserialized.density, Some(Density::Touch));
    assert_eq!(deserialized.theme, ThemeMode::Light);
    assert_eq!(deserialized.named_theme.as_deref(), Some("Desert"));
    assert!(!deserialized.shows(Panel::Graph));
    assert!(deserialized.shows(Panel::Statistics));
    assert!(!deserialized.shows(Panel::Recording));
    assert!(!deserialized.shows(Panel::Specifications));
    assert!(!deserialized.specs_expanded());
    assert!(!deserialized.spec_fields.notes);
    assert!(deserialized.spec_fields.input_impedance);
    assert_eq!(
        deserialized.shared.bluetooth_device,
        s.shared.bluetooth_device
    );
    // A choice written by hand with a key missing still loads.
    let partial: Settings =
        serde_json::from_str(r#"{"bluetooth_device": {"selector": "12:34:56:78:9A:BC"}}"#).unwrap();
    assert_eq!(partial.shared.bluetooth_device.unwrap().name, "");
    assert!(deserialized.shared.bluetooth_device.is_some());
    assert!(deserialized.always_on_top);
    assert!(deserialized.hide_decorations);
    assert!(deserialized.full_screen);
    assert_eq!(deserialized.zoom_pct, 150);
    assert_eq!(deserialized.sample_interval_ms, 500);
    assert_eq!(deserialized.max_samples, 2_000_000);
    assert_eq!(deserialized.color_preset, ColorPreset::HighContrast);
    assert_eq!(deserialized.shared.device_family, "ut8803");
    assert!(!deserialized.shared.bluetooth);
    assert_eq!(deserialized.shared.language, "fr");
    assert!(!deserialized.check_for_updates);
    assert_eq!(deserialized.announce_interval_secs, None, "Never survives");
    assert!(deserialized.announce_only_focused);
    assert_eq!(
        deserialized.last_folder.as_deref(),
        Some(std::path::Path::new("/data/bench"))
    );
    assert_eq!(deserialized.window_size, Some([1300.0, 900.0]));
    assert!(deserialized.window_maximized);
    assert_eq!(deserialized.side_column_width(), 300.0);
    assert_eq!(deserialized.recording_height(), 200.0);
    assert_eq!(deserialized.layouts, s.layouts);
    assert_eq!(deserialized.histogram_width, 120.0);
    assert_eq!(deserialized.histogram_height, 70.0);
}

#[test]
fn settings_deserialize_from_partial_json() {
    // Missing fields should get defaults via #[serde(default)]
    let json = r#"{"theme":"Light"}"#;
    let s: Settings = serde_json::from_str(json).unwrap();
    assert_eq!(s.theme, ThemeMode::Light);
    // All other fields should have default values
    assert!(s.shows(Panel::Graph));
    assert!(s.auto_connect);
    // A config file written before the Specifications panel could fold
    // opens it unfolded, as it always showed.
    assert!(s.specs_expanded());
    assert_eq!(s.spec_fields, SpecFields::default());
    assert_eq!(s.zoom_pct, 100);
    // One written before Density existed never picked one: the
    // platform's default applies.
    assert_eq!(s.density, None);
    assert_eq!(s.sample_interval_ms, 0);
    // One written before readings were paced announces every 5 s, not
    // never (a missing field is not a `null`).
    assert_eq!(s.announce_interval_secs, Some(5));
    assert!(!s.announce_only_focused);
    // A config file written before the buffer became configurable must
    // land on the default bound, not on zero.
    assert_eq!(s.max_samples, DEFAULT_MAX_SAMPLES);
    // Color fields default correctly
    assert_eq!(s.named_theme, None);
    assert_eq!(s.color_preset, ColorPreset::Default);
    assert_eq!(s.color_overrides, ColorOverrides::default());
    // New optional fields default to None
    assert!(s.last_seen_version.is_none());
    assert!(s.last_folder.is_none());
    // A config file written before update checks existed has them on,
    // as a fresh install does.
    assert!(s.check_for_updates);
    // A config file written before the layout was kept opens at the
    // default layout, not at zero-sized panels.
    assert_eq!(s.window_size, None);
    assert!(!s.window_maximized);
    assert_eq!(s.layouts, layouts::Layouts::default());
}

/// A file an older build wrote has no layouts: its panel choices carry
/// over to every layout, and its keys stay in the file for that build.
#[test]
fn an_older_files_panel_choices_seed_the_layouts() {
    let json = r#"{"show_graph": false, "show_stats": false, "specs_expanded": false,
            "reading_panel_width": 320, "recording_height": 200}"#;
    let mut s: Settings = serde_json::from_str(json).unwrap();
    s.sanitize();
    for layout in s.layouts.all() {
        assert!(!layout.shows(Panel::Graph));
        assert!(!layout.shows(Panel::Statistics));
        assert!(layout.shows(Panel::Recording), "not in the file");
        assert!(!layout.specs_expanded);
        // The reading's column where it has one, and no other.
        let default = layouts::Layout::default_for(layout.columns());
        assert_eq!(layout.column_widths[1..], default.column_widths[1..]);
        let reading = if layout.columns() > 1 {
            320.0
        } else {
            default.column_widths[0]
        };
        assert_eq!(layout.column_widths[0], reading);
        assert_eq!(layout.recording_height, 200.0);
    }
    let written = serde_json::to_value(&s).unwrap();
    assert_eq!(written["show_graph"], false);
    assert_eq!(written["reading_panel_width"], 320);
    assert_eq!(written["layouts"]["columns"][1]["hidden"][0], "statistics");
    assert!(written["layouts"]["columns"][1].get("panels").is_none());

    // Once the file has layouts, the old keys beside them say nothing:
    // the panel shown again since stays shown.
    s.set_shown(Panel::Graph, true);
    let json = serde_json::to_string(&s).unwrap();
    let mut again: Settings = serde_json::from_str(&json).unwrap();
    again.sanitize();
    assert!(again.shows(Panel::Graph));
    assert_eq!(again.layouts, s.layouts);
}

/// Layouts that cannot be read at all cost the layouts, not the file.
#[test]
fn unreadable_layouts_fall_back_to_the_defaults() {
    for layouts in [
        r#""wide""#,
        "7",
        r#"{"columns": 3}"#,
        r#"{"two_from": "x"}"#,
    ] {
        let json = format!(r#"{{"theme": "Light", "show_stats": false, "layouts": {layouts}}}"#);
        let mut s: Settings = serde_json::from_str(&json).unwrap();
        s.sanitize();
        assert_eq!(s.theme, ThemeMode::Light, "{layouts}");
        assert!(!s.shows(Panel::Statistics), "{layouts}: from the old key");
        assert!(s.shows(Panel::Graph), "{layouts}");
    }
}

/// A hand-edited layout lands on sizes the window and panels can take.
#[test]
fn a_hand_edited_layout_is_pulled_back_in() {
    let mut s: Settings = serde_json::from_str(
        r#"{"window_size":[50,40],"reading_panel_width":9000,"recording_height":-5}"#,
    )
    .unwrap();
    s.sanitize();
    assert_eq!(s.window_size, None, "below the smallest window");
    assert_eq!(s.side_column_width(), SIDE_PANEL_MAX_WIDTH);
    assert_eq!(s.recording_height(), MIN_RECORDING_HEIGHT);
    let mut s: Settings =
        serde_json::from_str(r#"{"window_size":[5000,3000],"reading_panel_width":10}"#).unwrap();
    s.sanitize();
    assert_eq!(s.window_size, Some([5000.0, 3000.0]), "eframe clamps it");
    assert_eq!(s.side_column_width(), SIDE_PANEL_MIN_WIDTH);
    let mut s: Settings =
        serde_json::from_str(r#"{"histogram_width":0,"histogram_height":-5}"#).unwrap();
    s.sanitize();
    assert_eq!(s.histogram_width, histogram::MIN_STRIP_WIDTH);
    assert_eq!(s.histogram_height, histogram::MIN_BAND_HEIGHT);
}

/// The settings row only offers sane sizes, but the file is editable by
/// hand and a two-digit bound would look like a broken graph.
#[test]
fn a_hand_edited_buffer_size_is_floored() {
    let mut s: Settings = serde_json::from_str(r#"{"max_samples":5}"#).unwrap();
    assert_eq!(s.max_samples, 5, "serde takes the file at its word");
    s.sanitize();
    assert_eq!(s.max_samples, MIN_MAX_SAMPLES);
}

/// The other end of the same problem: a slipped digit asking for a buffer
/// no machine holds would fill memory until the process is killed.
#[test]
fn a_hand_edited_buffer_size_is_capped() {
    let mut s: Settings = serde_json::from_str(r#"{"max_samples":100000000000}"#).unwrap();
    s.sanitize();
    assert_eq!(s.max_samples, MAX_MAX_SAMPLES);
    // A size beyond the chips but within reason is left alone.
    let mut s: Settings = serde_json::from_str(r#"{"max_samples":8000000}"#).unwrap();
    s.sanitize();
    assert_eq!(s.max_samples, 8_000_000);
}

#[test]
fn sample_counts_read_as_the_chips_label_them() {
    assert_eq!(format_sample_count(999), "999");
    assert_eq!(format_sample_count(1_000), "1K");
    assert_eq!(format_sample_count(100_000), "100K");
    assert_eq!(format_sample_count(500_000), "500K");
    assert_eq!(format_sample_count(1_000_000), "1M");
    assert_eq!(format_sample_count(1_500_000), "1.5M");
    assert_eq!(format_sample_count(5_000_000), "5M");
}

/// Both copies of the stream are counted, and the recording's share grows
/// with the meter's sub-values: 500K × (48 + 340 + 4 × 140) bytes.
#[test]
fn memory_estimate_counts_graph_and_recording() {
    assert_eq!(buffer_memory_estimate(500_000, 0, 4), "\u{2248}474 MB");
}

#[test]
fn hex_color_roundtrip_rgb() {
    let color = HexColor(Color32::from_rgb(0xFF, 0x88, 0x00));
    let json = serde_json::to_string(&color).unwrap();
    assert_eq!(json, r##""#FF8800""##);
    let parsed: HexColor = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, color);
}

#[test]
fn hex_color_roundtrip_rgba() {
    let color = HexColor(Color32::from_rgba_premultiplied(0x64, 0xC8, 0xFF, 0x80));
    let json = serde_json::to_string(&color).unwrap();
    assert_eq!(json, r##""#64C8FF80""##);
    let parsed: HexColor = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, color);
}

#[test]
fn hex_color_lowercase_accepted() {
    let parsed: HexColor = serde_json::from_str(r##""#ff8800""##).unwrap();
    assert_eq!(parsed.0, Color32::from_rgb(0xFF, 0x88, 0x00));
}

#[test]
fn hex_color_invalid_no_hash() {
    let result: Result<HexColor, _> = serde_json::from_str(r#""FF8800""#);
    assert!(result.is_err());
}

#[test]
fn hex_color_invalid_length() {
    let result: Result<HexColor, _> = serde_json::from_str(r##""#FFF""##);
    assert!(result.is_err());
}

/// A multi-byte character can make the string six *bytes* long while being
/// shorter in characters; slicing it by byte index used to panic.
#[test]
fn hex_color_non_ascii_errors_instead_of_panicking() {
    for json in [r##""#€345""##, r##""#€€""##, r##""#ÿÿÿÿ""##] {
        let result: Result<HexColor, _> = serde_json::from_str(json);
        assert!(result.is_err(), "{json} should be rejected");
    }
}

#[test]
fn hex_color_rejects_signed_digits() {
    let result: Result<HexColor, _> = serde_json::from_str(r##""#+1+2+3""##);
    assert!(result.is_err());
}

/// A bad color value must surface as a deserialization error so `load()`
/// can fall back to defaults, rather than unwinding out of serde.
#[test]
fn settings_with_invalid_color_errors_rather_than_panicking() {
    let json = r##"{"color_overrides":{"dark":{"graph_line":"#€345"}}}"##;
    let parsed: Result<Settings, _> = serde_json::from_str(json);
    assert!(parsed.is_err());
}

#[test]
fn color_overrides_json_roundtrip() {
    let mut overrides = ColorOverrides::default();
    overrides.dark.graph_line = Some(HexColor(Color32::from_rgb(100, 200, 255)));
    overrides.light.status_ok = Some(HexColor(Color32::from_rgb(0, 150, 50)));
    // Nothing written for the named themes until one is tweaked.
    assert!(!serde_json::to_string(&overrides).unwrap().contains("named"));
    overrides.named.insert(
        "Midnight".to_string(),
        PaletteOverrides {
            accent: Some(HexColor(Color32::from_rgb(1, 2, 3))),
            ..Default::default()
        },
    );

    let json = serde_json::to_string_pretty(&overrides).unwrap();
    let parsed: ColorOverrides = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, overrides);
    assert_eq!(
        parsed.dark.graph_line,
        Some(HexColor(Color32::from_rgb(100, 200, 255)))
    );
    assert!(parsed.dark.graph_gap.is_none());
    assert_eq!(
        parsed.light.status_ok,
        Some(HexColor(Color32::from_rgb(0, 150, 50)))
    );
}

/// A named theme brings its own mode, the fallback should its file go;
/// a mode sets the named theme aside; either releases a `--theme` pin.
#[test]
fn a_picked_theme_brings_its_mode_and_releases_the_flag() {
    let mut s = Settings::default();
    s.overrides.theme = Some((ThemeMode::Dark, None));
    // A light built-in, picked while the file's mode is Dark.
    let light = named::builtin()
        .iter()
        .find(|t| !t.dark)
        .expect("a light built-in")
        .name
        .clone();
    s.pick_theme(ThemeChoice::Named(light.clone()));
    assert_eq!(s.theme, ThemeMode::Light);
    assert_eq!(s.named_theme.as_deref(), Some(light.as_str()));
    assert!(!s.overrides.has_theme());
    // A mode sets the named theme aside.
    s.overrides.theme = Some((ThemeMode::Light, Some(light)));
    s.pick_theme(ThemeChoice::Mode(ThemeMode::System));
    assert_eq!(
        (s.theme, s.named_theme.as_deref()),
        (ThemeMode::System, None)
    );
    assert!(!s.overrides.has_theme());
}

/// A named theme draws over the Default preset whatever the Colors row
/// says, with the user's tweaks to it on top; the dark/light overrides
/// are the presets' and stay out of it. A name no theme answers to
/// falls back to the mode and preset.
#[test]
fn a_named_theme_draws_its_colours_with_its_tweaks_over_them() {
    let midnight = crate::theme::named::find("Midnight", &[]).unwrap();
    let tweak = Color32::from_rgb(0x12, 0x34, 0x56);
    let mut s = Settings {
        theme: ThemeMode::Light,
        named_theme: Some("Midnight".to_string()),
        color_preset: ColorPreset::HighContrast,
        ..Settings::default()
    };
    s.color_overrides.dark.text = Some(HexColor(Color32::RED));
    s.color_overrides.named.insert(
        "Midnight".to_string(),
        PaletteOverrides {
            accent: Some(HexColor(tweak)),
            ..Default::default()
        },
    );

    assert!(midnight.dark);
    let tc = s.theme_colors(true);
    assert_eq!(Some(HexColor(tc.background())), midnight.colors.background);
    assert_eq!(Some(HexColor(tc.text())), midnight.colors.text);
    assert_eq!(tc.accent(), tweak);
    let plain = s.uncustomized_colors(true);
    assert_eq!(Some(HexColor(plain.accent())), midnight.colors.accent);

    s.named_theme = Some("Gone".to_string());
    assert_eq!(s.active_theme(), None);
    let tc = s.theme_colors(false);
    let preset = ThemeColors::new(
        false,
        ColorPreset::HighContrast,
        &PaletteOverrides::default(),
    );
    assert_eq!(tc.background(), preset.background());
}

/// Changes kept for a theme stay with it whichever spelling of its name
/// is in use: a user file "MIDNIGHT" that takes Midnight's place keeps
/// what was changed on Midnight, and storing them again leaves one entry.
#[test]
fn a_themes_changes_follow_it_across_spellings_of_its_name() {
    let tweak = PaletteOverrides {
        accent: Some(HexColor(Color32::from_rgb(1, 2, 3))),
        ..Default::default()
    };
    let mut overrides = ColorOverrides::default();
    overrides.set_for_theme("Midnight", tweak);
    assert_eq!(overrides.for_theme("MIDNIGHT"), Some(&tweak));
    overrides.set_for_theme("MIDNIGHT", tweak);
    assert_eq!(overrides.named.len(), 1);
    overrides.set_for_theme("midnight", PaletteOverrides::default());
    assert!(overrides.named.is_empty());
}

#[test]
fn settings_with_color_preset_json() {
    let json = r#"{"color_preset":"HighContrast"}"#;
    let s: Settings = serde_json::from_str(json).unwrap();
    assert_eq!(s.color_preset, ColorPreset::HighContrast);
    assert_eq!(s.color_overrides, ColorOverrides::default());
}
