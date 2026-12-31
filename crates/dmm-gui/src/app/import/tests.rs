use super::tests_support::{file, import};
use super::*;
use crate::app::connection_issue::ConnectionIssue;
use crate::app::test_support::test_app;
use dmm_lib::measurement::MeasuredValue;

/// A library error stays whole until the toast words it, so the log
/// line is its English whatever the GUI's language.
#[test]
fn a_library_error_is_worded_only_for_the_toast() {
    let e = ImportError::Read(
        PathBuf::from("x.dmmreplay"),
        Unreadable::Library(dmm_lib::error::Error::Timeout),
    );
    assert_eq!(e.to_string(), "x.dmmreplay: timeout waiting for response");
    assert_eq!(
        e.text(&crate::l10n::english()),
        "Import failed: x.dmmreplay: timeout waiting for response"
    );
    let options = dmm_shared::l10n::Options {
        pseudo: true,
        ..Default::default()
    };
    let pseudo = Localizer::new(
        &dmm_shared::l10n::EN_US,
        &crate::l10n::resources(),
        &options,
    );
    assert!(!e.text(&pseudo).contains("timeout waiting"));
}

/// Three readings, a dial turn from DC V to Ω on the third, a marker on
/// the second.
const CSV: &str = "\
# device: UT61E+
timestamp,mode,value,unit,range,flags,marker,note
2026-09-02T10:00:00+00:00,DC V,1.6109,V,2.2V,AUTO,,
2026-09-02T10:00:00.100+00:00,DC V,1.6110,V,2.2V,AUTO,3,\"load on, 2.2 ohm\"
2026-09-02T10:00:00.200+00:00,\u{3a9},80.45,k\u{3a9},220k\u{3a9},AUTO,,
";

/// Every reading goes into the recording, a dial turn inside the file
/// included, with its marker under its own number; the recording counts
/// as saved, and the session names the file.
#[test]
fn a_csv_import_fills_a_saved_recording() {
    let mut app = test_app();
    let path = file("three.csv", CSV);
    import(&mut app, path.clone());
    assert_eq!(app.capture.recording.export_samples().len(), 3);
    assert_eq!(app.capture.recording.unexported_count(), 0);
    assert_eq!(app.capture.recording.unsaved_marker_count(&app.markers), 0);
    let marker = app.markers.iter().next().expect("the file's marker");
    assert_eq!(
        (marker.number, marker.note.as_str()),
        (3, "load on, 2.2 ohm")
    );
    assert_eq!(
        app.capture.recording_layout.device.as_deref(),
        Some("UT61E+")
    );
    assert_eq!(app.source.imported.as_ref().map(|f| f.readings), Some(3));
    assert!(!app.graph.live, "the whole file, not the newest reading");
    let _ = std::fs::remove_file(path);
}

/// An alarm set before the import judges the file's readings as the
/// live ones: the crossing adds its note to the file's marker on it.
#[test]
fn an_import_is_judged_by_the_alarm() {
    let mut app = test_app();
    let limits = dmm_lib::alarm::Limits::check(None, Some(1.61095)).unwrap();
    app.set_limits(limits, dmm_lib::alarm::Hysteresis::Auto);
    let path = file("alarm.csv", CSV);
    import(&mut app, path.clone());
    let marker = app.markers.iter().next().expect("the file's marker");
    assert_eq!(
        (marker.number, marker.note.as_str()),
        (3, "load on, 2.2 ohm; Above high limit 1.61095 V")
    );
    assert_eq!(app.alarm.as_ref().map(|a| a.high_count), Some(1));
    let _ = std::fs::remove_file(path);
}

/// Written under a ×1000 kV scale: the meter's volts ride along as Raw.
const KV_CSV: &str = "\
# device: UNI-T UT61E+
timestamp,mode,value,unit,range,flags,aux1_label,aux1_value,aux1_unit
2026-09-17T12:42:50.783+02:00,DC V,4000,kV,22V,AUTO,Raw,4.000,V
2026-09-17T12:42:50.879+02:00,DC V,5500,kV,22V,AUTO,Raw,5.500,V
";

/// A file written under a ×1000 kV scale: its readings carry the meter's
/// volts as Raw, so limits typed in kV mean kV, as they did live.
#[test]
fn a_scaled_files_readings_are_judged_in_the_unit_they_show() {
    let mut app = test_app();
    let limits = dmm_lib::alarm::Limits::check(None, Some(4500.0)).unwrap();
    app.set_limits(limits, dmm_lib::alarm::Hysteresis::Auto);
    let path = file("kv.csv", KV_CSV);
    import(&mut app, path.clone());
    assert_eq!(app.alarm_limit_unit(), dmm_lib::alarm::LimitUnit::Shown);
    let marker = app.markers.iter().next().expect("the breach's marker");
    assert_eq!(marker.note, "Above high limit 4500 kV");
    assert_eq!(app.alarm.as_ref().map(|a| a.high_count), Some(1));
    let _ = std::fs::remove_file(path);
}

/// An alarm bound to the last session's volts, carried into a file in
/// kV, goes off: the same limits would mean a thousand times more. A
/// caution says so, in place of the word that the alarm was on and under
/// the result; a file in the same unit keeps the alarm on.
#[test]
fn an_import_in_another_unit_turns_the_alarm_off() {
    let mut app = test_app();
    let limits = dmm_lib::alarm::Limits::check(None, Some(5.0)).unwrap();
    app.set_limits(limits, dmm_lib::alarm::Hysteresis::Auto);
    let volts = Measurement::test_fixture(
        dmm_lib::measurement::MeasuredValue::Normal(1.0),
        "V",
        dmm_lib::flags::StatusFlags::default(),
    );
    assert!(app.check_alarm(&volts).is_none());
    let path = file("kv-off.csv", KV_CSV);
    import(&mut app, path.clone());
    assert!(app.alarm.is_none());
    let said = app.toasts.messages();
    assert_eq!(said.len(), 2, "{said:?}");
    assert_eq!(
        said[0],
        "Readings in kV \u{2014} alarm off; set its limits again in the new unit"
    );
    assert!(said[1].starts_with("Imported "), "{said:?}");
    let _ = std::fs::remove_file(path);

    app.set_limits(limits, dmm_lib::alarm::Hysteresis::Auto);
    assert!(app.check_alarm(&volts).is_none());
    let path = file("volts.csv", CSV);
    import(&mut app, path.clone());
    assert!(app.alarm.is_some(), "volts again: the alarm stays on");
    let _ = std::fs::remove_file(path);
}

/// The file holds what was shown, scaled or not: a transform in force is
/// not applied again. And the meter the file names is not saved as the
/// user's.
#[test]
fn an_import_applies_no_transform_and_saves_no_device() {
    let mut app = test_app();
    let family = app.settings.shared.device_family.clone();
    app.transform = dmm_lib::transform::Transform::linear(2.0, 0.0, None);
    let path = file("scaled.csv", CSV);
    import(&mut app, path.clone());
    // Nor does the alarm judge the file's readings, or draw its limits,
    // as scaled.
    assert_eq!(app.alarm_limit_unit(), dmm_lib::alarm::LimitUnit::Base);
    let first = app
        .capture
        .recording
        .export_samples()
        .next()
        .expect("a sample");
    assert!(
        matches!(first.measurement.value, dmm_lib::measurement::MeasuredValue::Normal(v) if v == 1.6109)
    );
    assert_eq!(app.settings.shared.device_family, family);
    let _ = std::fs::remove_file(path);
}

/// A meter's readings never join a file's: the next Connect starts the
/// session over.
#[test]
fn a_connect_after_an_import_starts_afresh() {
    let mut app = test_app();
    // The mock: Auto-detect would probe the machine's USB and Bluetooth
    // from a thread that outlives the test.
    app.settings.shared.device_family = "mock".to_string();
    let path = file("then-connect.csv", CSV);
    import(&mut app, path.clone());
    app.connect(&crate::app::styled_context());
    app.disconnect();
    assert!(app.source.imported.is_none());
    assert!(app.markers.is_empty());
    assert_eq!(app.capture.recording.export_samples().len(), 0);
    let _ = std::fs::remove_file(path);
}

/// A file imported after a failed connect stands in for the meter: the
/// troubleshooting notice goes with it.
#[test]
fn an_import_drops_the_connection_notice() {
    let mut app = test_app();
    app.connection.last_error = Some(ConnectionIssue::of(
        dmm_lib::error::Error::NoTransportFound {
            cables: Vec::new(),
            bluetooth_searched: true,
        },
    ));
    assert!(app.connection_notice().is_some());
    let path = file("after-failure.csv", CSV);
    import(&mut app, path.clone());
    assert!(app.connection_notice().is_none());
    let _ = std::fs::remove_file(path);
}

/// A file longer than the Buffer size keeps its first readings, as a
/// recording fills, and says what was left out.
#[test]
fn an_oversized_file_keeps_its_first_readings() {
    let mut app = test_app();
    app.capture.recording.set_max_samples(2);
    let path = file("oversized.csv", CSV);
    import(&mut app, path.clone());
    assert_eq!(app.capture.recording.export_samples().len(), 2);
    let toast = app
        .toasts
        .latest()
        .map(|t| t.message.clone())
        .unwrap_or_default();
    assert!(
        toast.contains("first 2 readings") && toast.contains("1 reading past"),
        "{toast}"
    );
    let _ = std::fs::remove_file(path);
}

/// The loader keeps no more of a file than the Buffer size, however
/// long the file, and counts what it left out.
#[test]
fn the_loader_keeps_no_more_than_the_buffer() {
    let mut app = test_app();
    app.settings.max_samples = 2;
    app.capture.recording.set_max_samples(2);
    let path = file("bounded.csv", CSV);
    import(&mut app, path.clone());
    assert_eq!(app.capture.recording.export_samples().len(), 2);
    let toast = app
        .toasts
        .latest()
        .map(|t| t.message.clone())
        .unwrap_or_default();
    assert!(toast.contains("1 reading past"), "{toast}");
    let loaded = load(&path, Instant::now(), 2).expect("loads");
    assert_eq!((loaded.readings.len(), loaded.left_out), (2, 1));
    let _ = std::fs::remove_file(path);
}

/// One chunk per frame: a large file fills in over frames.
#[test]
fn a_large_file_goes_in_a_chunk_per_frame() {
    let mut text = String::from("timestamp,mode,value,unit,range,flags\n");
    for i in 0..CHUNK + 5 {
        text.push_str(&format!(
            "2026-09-02T10:{:02}:{:02}.{:03}+00:00,DC V,1.0,V,2.2V,\n",
            i / 60_000,
            (i / 1000) % 60,
            i % 1000
        ));
    }
    let mut app = test_app();
    let path = file("large.csv", &text);
    let ctx = crate::app::styled_context();
    app.import_file(&ctx, path.clone());
    while matches!(app.source.import_job, Some(ImportJob::Loading(..))) {
        app.step_import(&ctx);
        std::thread::sleep(Duration::from_millis(1));
    }
    app.step_import(&ctx);
    assert_eq!(app.capture.recording.export_samples().len(), CHUNK);
    app.step_import(&ctx);
    assert!(app.source.import_job.is_none());
    assert_eq!(app.capture.recording.export_samples().len(), CHUNK + 5);
    let _ = std::fs::remove_file(path);
}

/// JSON reads the same way, and a replay decodes through its family's
/// parser with its markers on their readings.
#[test]
fn json_and_replay_files_import_too() {
    let mut app = test_app();
    let json = "{\"_metadata\":{\"device\":\"UT61E+\"}}\n\
        {\"timestamp\":\"2026-09-02T10:00:00+00:00\",\"mode\":\"DC V\",\"value\":1.6109,\"unit\":\"V\",\"range\":\"2.2V\",\"display_raw\":\"1.6109\",\"progress\":null,\"experimental\":false,\"flags\":{},\"marker\":1,\"note\":\"\"}\n";
    let path = file("one.json", json);
    import(&mut app, path.clone());
    assert_eq!(app.capture.recording.export_samples().len(), 1);
    assert_eq!(app.markers.iter().next().map(|m| m.number), Some(1));
    let _ = std::fs::remove_file(path);

    let replay = "# dmm-replay 1\n# device: ut61eplus\n# recorded: 2026-09-02T10:00:00Z\n\
        0 02 30 20 31 2E 36 31 30 39 03 02 30 30 30\n\
        100 02 30 2D 30 2E 35 31 33 37 01 00 30 30 31\n# marker: 50 4 between\n";
    let path = file("two.replay", replay);
    import(&mut app, path.clone());
    assert_eq!(app.capture.recording.export_samples().len(), 2);
    assert_eq!(app.capture.recording_layout.device_id, Some("ut61eplus"));
    let marker = app.markers.iter().next().expect("the replay's marker");
    assert_eq!(marker.number, 4);
    let second = app
        .capture
        .recording
        .export_samples()
        .nth(1)
        .expect("two samples");
    assert_eq!(
        marker.at, second.measurement.timestamp,
        "at or after its offset"
    );
    let _ = std::fs::remove_file(path);
}

/// A saved view is put back once the readings are in: its window,
/// overlays and cursors, times counted from the file's first reading.
#[test]
fn an_import_puts_the_saved_view_back() {
    let mut app = test_app();
    let json = "{\"_metadata\":{\"device\":\"UT61E+\",\"view\":{\"window\":0.1,\"start\":0.05,\"mean\":true,\"cursors\":{\"a\":0.1}}}}\n\
        {\"timestamp\":\"2026-09-02T10:00:00+00:00\",\"mode\":\"DC V\",\"value\":1.0,\"unit\":\"V\",\"range\":\"2.2V\",\"flags\":{}}\n\
        {\"timestamp\":\"2026-09-02T10:00:00.100+00:00\",\"mode\":\"DC V\",\"value\":2.0,\"unit\":\"V\",\"range\":\"2.2V\",\"flags\":{}}\n\
        {\"timestamp\":\"2026-09-02T10:00:00.200+00:00\",\"mode\":\"DC V\",\"value\":3.0,\"unit\":\"V\",\"range\":\"2.2V\",\"flags\":{}}\n";
    let path = file("viewed.json", json);
    import(&mut app, path.clone());
    assert!(app.graph.show_mean);
    assert!(!app.graph.live);
    assert!((app.graph.time_window_secs - 0.1).abs() < 1e-9);
    let _ = std::fs::remove_file(path);
}

/// A file logged every 10 s draws as a line: its spacing is what gaps
/// are judged by, whatever the Sample interval is set to meanwhile.
#[test]
fn a_files_spacing_outlasts_a_sample_interval_change() {
    let mut app = test_app();
    let csv = "timestamp,mode,value,unit,range,flags\n\
        2026-09-02T10:00:00+00:00,DC V,1.0,V,2.2V,\n\
        2026-09-02T10:00:10+00:00,DC V,1.0,V,2.2V,\n\
        2026-09-02T10:00:20+00:00,DC V,1.0,V,2.2V,\n";
    let path = file("slow.csv", csv);
    import(&mut app, path.clone());
    app.settings.sample_interval_ms = 500;
    app.apply_sample_interval();
    assert_eq!(app.gap_interval_ms(500), 10_000);
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_file_that_does_not_read_says_why() {
    let mut app = test_app();
    let path = file("broken.csv", "timestamp,mode\nnot a time,DC V\n");
    import(&mut app, path.clone());
    let toast = app
        .toasts
        .latest()
        .map(|t| t.message.clone())
        .unwrap_or_default();
    assert!(toast.starts_with("Import failed:"), "{toast}");
    assert!(app.source.imported.is_none());
    let _ = std::fs::remove_file(path);
}

/// The remembered folder wins while it is there; a missing or relative
/// one falls back to Documents, or to the system's own choice.
#[test]
fn a_dialog_opens_in_the_last_folder_else_documents() {
    let here = std::env::temp_dir();
    assert_eq!(dialog_folder(Some(&here)), Some(here.clone()));
    let documents = directories::UserDirs::new()
        .and_then(|d| d.document_dir().map(Path::to_path_buf))
        .filter(|d| d.is_dir());
    assert_eq!(dialog_folder(None), documents);
    let gone = here.join(format!("dmm-gui-gone-{}", std::process::id()));
    assert_eq!(dialog_folder(Some(&gone)), documents);
    assert_eq!(dialog_folder(Some(Path::new("."))), documents);
}

/// A picked file's folder is kept and saved; the same folder again
/// asks for no save.
#[test]
fn a_picked_file_s_folder_is_remembered() {
    let mut app = test_app();
    app.remember_folder(Path::new("/data/bench/a.csv"));
    assert_eq!(
        app.settings.last_folder.as_deref(),
        Some(Path::new("/data/bench"))
    );
    assert!(app.settings_save_owed(), "saved");
    app.remember_folder(Path::new("/data/bench/b.json"));
    assert!(!app.settings_save_owed(), "unchanged");
    app.remember_folder(Path::new("bare.csv"));
    assert_eq!(
        app.settings.last_folder.as_deref(),
        Some(Path::new("/data/bench"))
    );
}

/// The toast an import of `text`, in a file named `name`, ends on, and
/// the app after it.
fn import_text(name: &str, text: &str) -> (App, PathBuf, Option<(String, bool)>) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(name);
    std::fs::write(&path, text).unwrap();
    let mut app = test_app();
    import(&mut app, path.clone());
    let toast = app
        .toasts
        .latest()
        .map(|t| (t.message.clone(), t.is_error()));
    (app, path, toast)
}

/// A file that holds no readings says so, and starts no recording.
#[test]
fn a_file_without_readings_imports_nothing() {
    let (app, _, toast) = import_text("empty.csv", "timestamp,mode,value,unit,range,flags\n");
    assert_eq!(
        toast,
        Some(("empty.csv holds no readings".to_string(), false))
    );
    assert_eq!(app.capture.recording.export_samples().len(), 0);
    assert_eq!(app.capture.recording_layout.device_id, None);
    assert!(app.source.imported.is_none());
}

/// The lines of a file are its own first ones, whatever another with the
/// same mode had: also one with some of the same sub-values.
#[test]
fn a_second_file_starts_with_its_own_lines() {
    let csv = |labels: [&str; 5]| {
        let columns = |i| format!(",aux{i}_label,aux{i}_value,aux{i}_unit");
        let columns: String = (1..=5).map(columns).collect();
        let aux = labels.map(|label| format!(",{label},1.0,V")).concat();
        let reading = |s| format!("2026-08-28T10:00:{s:02}Z,DC V,5.0,V,22V,{aux}\n");
        let readings: String = (0..10).map(reading).collect();
        format!("timestamp,mode,value,unit,range,flags{columns}\n{readings}")
    };
    let (mut app, ..) = import_text("first.csv", &csv(["A", "B", "C", "D", "E"]));
    assert!(["A", "B", "C", "D"].iter().all(|l| app.graph.line_drawn(l)));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("second.csv");
    std::fs::write(&path, csv(["F", "G", "H", "I", "A"])).unwrap();
    import(&mut app, path);
    assert!(["F", "G", "H", "I"].iter().all(|l| app.graph.line_drawn(l)));
    assert!(!app.graph.line_drawn("A"));
}

/// A replay frame its family refuses is one reading fewer, as it was
/// live, and the frames around it still import.
#[test]
fn a_replay_frame_that_does_not_decode_is_left_out() {
    let replay = "# dmm-replay 1\n# device: ut61eplus\n# recorded: 2026-09-02T10:00:00Z\n\
        0 02 30 20 31 2E 36 31 30 39 03 02 30 30 30\n\
        50 FF FF FF\n\
        100 02 30 2D 30 2E 35 31 33 37 01 00 30 30 31\n";
    let (app, _, _) = import_text("three.replay", replay);
    assert_eq!(app.capture.recording.export_samples().len(), 2);
    assert!(app.source.imported.is_some());
}

/// A meter that went quiet mid-recording plays back as timeouts: the
/// readings either side of the gap still import, at their offsets.
#[test]
fn a_gap_in_a_replay_keeps_the_readings_around_it() {
    let replay = "# dmm-replay 1\n# device: ut61eplus\n# recorded: 2026-09-02T10:00:00Z\n\
        0 02 30 20 31 2E 36 31 30 39 03 02 30 30 30\n\
        3000 02 30 2D 30 2E 35 31 33 37 01 00 30 30 31\n";
    let (app, _, _) = import_text("gap.replay", replay);
    let samples: Vec<_> = app.capture.recording.export_samples().collect();
    assert_eq!(samples.len(), 2);
    let apart = samples[1]
        .measurement
        .timestamp
        .saturating_duration_since(samples[0].measurement.timestamp);
    assert_eq!(apart, Duration::from_secs(3));
}

/// A replay of a meter this build doesn't know fails with the file's
/// path and why.
#[test]
fn a_replay_of_an_unknown_meter_fails_to_import() {
    let replay = "# dmm-replay 1\n# device: nosuch\n# recorded: 2026-09-02T10:00:00Z\n";
    let (app, path, toast) = import_text("nosuch.replay", replay);
    let (message, is_error) = toast.expect("a toast");
    assert!(is_error);
    let prefix = format!("Import failed: {}: ", path.display());
    assert!(message.starts_with(&prefix), "{message}");
    assert!(message.len() > prefix.len(), "a reason: {message}");
    assert!(app.source.imported.is_none());
}

/// An open dialog that failed, or a loader that did, says so.
#[test]
fn a_failed_dialog_or_loader_says_so() {
    let ctx = crate::app::styled_context();
    let mut app = test_app();
    let (tx, dialog) = Task::by_hand();
    tx.send(Err("no portal".to_string())).unwrap();
    app.source.import_dialog = Some(dialog);
    app.poll_import_dialog(&ctx);
    assert!(app.source.import_dialog.is_none());
    assert!(app.source.import_job.is_none());
    let toast = app.toasts.latest().unwrap();
    assert_eq!(
        (toast.message.as_str(), toast.is_error()),
        ("Import failed", true)
    );

    let path = PathBuf::from("bench.csv");
    let (tx, loader) = Task::by_hand();
    tx.send(Err("boom".to_string())).unwrap();
    app.source.import_job = Some(ImportJob::Loading(path, loader));
    app.step_import(&ctx);
    assert!(app.source.import_job.is_none());
    let toast = app.toasts.latest().unwrap();
    assert_eq!(
        (toast.message.as_str(), toast.is_error()),
        ("Import failed: bench.csv: the import failed", true)
    );
}

/// The open dialog's answer moves the folder, whatever the import
/// makes of the file.
#[test]
fn the_open_dialog_s_answer_is_remembered() {
    let mut app = test_app();
    let dir = std::env::temp_dir().join(format!("dmm-gui-folder-{}", std::process::id()));
    let (tx, dialog) = Task::by_hand();
    tx.send(Ok(Some(dir.join("x.json"))))
        .expect("the app listens");
    app.source.import_dialog = Some(dialog);
    app.poll_import_dialog(&crate::app::styled_context());
    assert_eq!(app.settings.last_folder, Some(dir));
    app.source.import_job = None;
}

/// An import replaces the session: with unexported samples it asks
/// first and waits, with nothing to lose it goes straight ahead.
#[test]
fn an_import_over_unexported_samples_asks_first() {
    let mut app = test_app();
    let path = file("ask.csv", CSV);

    app.request_import(&crate::app::styled_context(), path.clone());
    assert!(
        app.source.import_job.is_some(),
        "nothing to lose: imported at once"
    );
    app.source.import_job = None;

    app.capture.recording.toggle(Instant::now());
    let m = Measurement::test_fixture(
        MeasuredValue::Normal(1.0),
        "V",
        dmm_lib::flags::StatusFlags::default(),
    );
    app.capture.recording.push(&m, 0);
    app.request_import(&crate::app::styled_context(), path.clone());
    assert!(app.source.import_job.is_none(), "waits for the answer");
    assert!(!app.recording_panel_idle(), "the prompt is up");
    let _ = std::fs::remove_file(path);
}

/// The file's marker numbers go with the file: a meter's session after
/// it numbers its markers from 1 again.
#[test]
fn a_live_session_after_an_import_numbers_its_markers_from_one() {
    let mut app = test_app();
    app.settings.shared.device_family = "mock".to_string();
    let path = file("numbers.csv", CSV);
    import(&mut app, path.clone());
    app.connect(&crate::app::styled_context());
    app.disconnect_and_wait();
    app.deliver(crate::app::connection::DmmMessage::Connected(
        crate::app::connection::ConnectedMeter::test_fixture(Some("mock")),
    ));
    let mut m = Measurement::test_fixture(
        MeasuredValue::Normal(1.0),
        "V",
        dmm_lib::flags::StatusFlags::default(),
    );
    m.timestamp = app.clock.now();
    app.deliver(crate::app::connection::DmmMessage::Measurement(m));
    app.add_marker(false);
    let numbers: Vec<u32> = app.markers.iter().map(|m| m.number).collect();
    assert_eq!(numbers, [1]);
    let _ = std::fs::remove_file(path);
}

/// Connect after an import asks first once markers were added to the
/// imported session, and goes straight ahead when nothing changed.
#[test]
fn a_connect_over_new_markers_asks_first() {
    let mut app = test_app();
    let path = file("connect.csv", CSV);
    import(&mut app, path.clone());
    app.add_marker(false);
    app.request_connect(&crate::app::styled_context());
    assert!(!app.recording_panel_idle(), "the prompt is up");
    assert!(
        app.source.imported.is_some(),
        "the session waits for the answer"
    );
    let _ = std::fs::remove_file(path);
}
