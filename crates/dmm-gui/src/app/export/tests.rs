/// A desktop names the file it was told to write; a phone, which was
/// told nothing, says where the file went.
#[test]
fn an_export_nobody_placed_names_its_folder() {
    let root = Path::new("/storage/emulated/0");
    let path = root.join("Documents/dmm-tools/measurements-ut61eplus-dcv.csv");
    assert_eq!(exported_as(&path, None), "measurements-ut61eplus-dcv.csv");
    assert_eq!(
        exported_as(&path, Some(root)),
        "Documents/dmm-tools/measurements-ut61eplus-dcv.csv"
    );
    // The application's own folder, where Documents is closed to it.
    let own = root.join("Android/data/app/files/a.csv");
    assert_eq!(
        exported_as(&own, Some(root)),
        "Android/data/app/files/a.csv"
    );
    assert_eq!(
        exported_as(Path::new("/elsewhere/a.csv"), Some(root)),
        "a.csv"
    );
}

use super::*;
use crate::app::connection::ConnectedMeter;
use crate::app::test_support::test_app;
use crate::settings::Settings;
use dmm_lib::measurement::{AuxValue, MeasuredValue, Measurement};
use std::collections::VecDeque;
use std::time::Instant;

/// A 1.234 V reading carrying `aux` sub-values of its own.
fn measurement(aux: usize) -> Measurement {
    let mut m = dmm_lib::protocol::make_test_measurement(0x02, 0x01, b"  1.234", (0, 0), (0, 0, 0));
    m.aux_values = (0..aux)
        .map(|i| AuxValue {
            label: format!("sub{i}").into(),
            value: MeasuredValue::Normal(i as f64),
            unit: "V".into(),
            display_raw: Some(format!("{i}")),
            elapsed_secs: None,
        })
        .collect();
    m
}

/// An app whose profile declared `aux_slots` sub-value slots and reserved
/// `extra_slots` trailing ones, holding one buffered sample per entry of
/// `aux_counts`.
fn app_holding(aux_slots: usize, extra_slots: usize, aux_counts: &[usize]) -> App {
    let mut app = test_app();
    app.capture.recording_layout.aux_slots = aux_slots;
    app.capture.recording_layout.extra_slots = extra_slots;
    app.capture.recording.toggle(std::time::Instant::now());
    for &aux in aux_counts {
        app.capture
            .recording
            .push(&measurement(aux), extra_slots.min(aux));
    }
    app
}

/// Readings `i` seconds after `t0`, pushed as a frame drains them.
fn push_at(app: &mut App, t0: Instant, seconds: std::ops::Range<u64>) -> Vec<Instant> {
    seconds
        .map(|i| {
            let mut m = measurement(0);
            m.timestamp = t0 + std::time::Duration::from_secs(i);
            app.capture.recording.push(&m, 0);
            m.timestamp
        })
        .collect()
}

/// Discard leaves the recording's readings to the history, and Export…
/// saves them with the ones before, markers included.
#[test]
fn export_after_discard_saves_the_graphs_readings_and_markers() {
    let mut app = test_app();
    let t0 = Instant::now();
    let before = push_at(&mut app, t0, 0..2);
    app.markers
        .add(before[1], SystemTime::now(), "1.234 V".into())
        .expect("a new marker");
    app.capture.recording.toggle(t0);
    push_at(&mut app, t0, 2..4);
    app.capture.recording.toggle(t0);
    app.capture.recording.discard();

    let prepared = app
        .prepare_export(ExportFormat::Csv(Rows::All))
        .expect("samples");
    assert_eq!(prepared.sample_count, 4);
    assert!(prepared.mark.is_none(), "the history marks nothing saved");
    let bytes = prepared
        .render(app.capture.recording.export_samples())
        .expect("rendering the history");
    let text = String::from_utf8(bytes).expect("CSV is UTF-8");
    let mut lines = text.lines().skip(1);
    assert!(lines.next().expect("a header").ends_with(",marker,note"));
    assert_eq!(lines.filter(|l| l.ends_with(",1,")).count(), 1, "{text}");
}

/// A recording of four readings, `marks` of them marked, the first with
/// a note; the readings' times.
fn recording_marked(marks: &[usize]) -> (App, Vec<Instant>) {
    let mut app = test_app();
    let t0 = Instant::now();
    app.capture.recording.toggle(t0);
    let at = push_at(&mut app, t0, 0..4);
    for (n, &i) in marks.iter().enumerate() {
        let note = if n == 0 { "load on" } else { "" };
        app.markers
            .add_noted(at[i], SystemTime::now(), "1.234 V".into(), note);
    }
    (app, at)
}

/// The data rows of a rendered CSV.
fn csv_rows(app: &App, prepared: &ExportRequest) -> Vec<String> {
    let bytes = prepared
        .render(app.capture.recording.export_samples())
        .expect("rendering the recording");
    let text = String::from_utf8(bytes).expect("CSV is UTF-8");
    text.lines().skip(2).map(str::to_string).collect()
}

/// A marked-readings file holds the readings a marker is on, one row
/// each, with the columns of a full one; its name ends in `-marked`, and
/// the toast counts its rows, not the samples read.
#[test]
fn a_marked_readings_csv_holds_the_marked_readings_alone() {
    let (app, _) = recording_marked(&[1, 3]);
    let prepared = app
        .prepare_export(ExportFormat::Csv(Rows::Marked))
        .expect("marked readings to write");
    assert_eq!(prepared.sample_count, 4, "every sample is pinned");
    assert_eq!(prepared.row_count, 2);
    assert!(
        prepared.default_name.ends_with("-marked.csv"),
        "{}",
        prepared.default_name
    );
    let rows = csv_rows(&app, &prepared);
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(rows[0].ends_with(",1,load on"), "{}", rows[0]);
    assert!(rows[1].ends_with(",2,"), "{}", rows[1]);

    let full = app
        .prepare_export(ExportFormat::Csv(Rows::All))
        .expect("samples to write");
    assert_eq!(full.row_count, 4);
    assert_eq!(csv_rows(&app, &full).len(), 4);
}

/// Two readings can share a time: a replay file keeps milliseconds, and
/// Bluetooth can hand over two frames inside one. The marker stands for
/// that time, so both are rows and the toast counts both; the first
/// carries the number and note, as in a full export.
#[test]
fn a_marked_readings_csv_keeps_every_reading_at_the_marked_time() {
    let (mut app, at) = recording_marked(&[3]);
    let mut twin = measurement(0);
    twin.timestamp = at[3];
    app.capture.recording.push(&twin, 0);
    let prepared = app
        .prepare_export(ExportFormat::Csv(Rows::Marked))
        .expect("a marked reading to write");
    let rows = csv_rows(&app, &prepared);
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(prepared.row_count, 2);
    assert!(rows[0].ends_with(",1,load on"), "{}", rows[0]);
    assert!(rows[1].ends_with(",,"), "{}", rows[1]);

    let full = app
        .prepare_export(ExportFormat::Csv(Rows::All))
        .expect("samples to write");
    assert!(csv_rows(&app, &full).ends_with(&rows), "the same two rows");
}

/// The JSON file holds the marked readings and no graph view: the view's
/// times count from the file's first reading, which is another here.
#[test]
fn a_marked_readings_json_keeps_no_view() {
    let (app, _) = recording_marked(&[2]);
    let full = app
        .prepare_export(ExportFormat::Json(Rows::All))
        .expect("samples to write");
    assert!(full.view.is_some(), "a full file keeps the view");
    let prepared = app
        .prepare_export(ExportFormat::Json(Rows::Marked))
        .expect("a marked reading to write");
    assert!(prepared.view.is_none());
    let bytes = prepared
        .render(app.capture.recording.export_samples())
        .expect("rendering the recording");
    let text = String::from_utf8(bytes).expect("JSON is UTF-8");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "metadata and one reading: {text}");
    assert!(!lines[0].contains("\"view\""), "{}", lines[0]);
    assert!(lines[1].contains("\"marker\":1"), "{}", lines[1]);
}

/// The name is the marked readings': the mode they stayed in, though the
/// recording crossed another, as `dmm-cli read --marked-only -o` names it.
#[test]
fn a_marked_readings_file_is_named_after_its_own_rows() {
    let mut app = test_app();
    let t0 = Instant::now();
    app.capture.recording.toggle(t0);
    let mut at = Vec::new();
    for i in 0..4 {
        let mut m = measurement(0);
        m.timestamp = t0 + std::time::Duration::from_secs(i);
        if i >= 2 {
            m.mode = "AC V".into();
        }
        app.capture.recording.push(&m, 0);
        at.push(m.timestamp);
    }
    for &i in &[2, 3] {
        app.markers
            .add(at[i], SystemTime::now(), "1.234 V".into())
            .expect("a new marker");
    }
    let full = app
        .prepare_export(ExportFormat::Csv(Rows::All))
        .expect("samples");
    assert!(!full.default_name.contains("AC-V"), "{}", full.default_name);
    let marked = app
        .prepare_export(ExportFormat::Csv(Rows::Marked))
        .expect("marked readings");
    assert!(
        marked.default_name.contains("-AC-V-") && marked.default_name.ends_with("-marked.csv"),
        "{}",
        marked.default_name
    );
}

/// Nothing marked, nothing to write: refused before the dialog, with the
/// text the greyed entries hover with.
#[test]
fn a_marked_readings_export_needs_a_marker() {
    let (app, _) = recording_marked(&[]);
    assert!(matches!(
        app.prepare_export(ExportFormat::Csv(Rows::Marked)),
        Err(ExportError::NoMarkers)
    ));
    assert!(matches!(
        app.prepare_export(ExportFormat::Json(Rows::Marked)),
        Err(ExportError::NoMarkers)
    ));
}

/// A marked-readings file saves the markers, not the samples between
/// them: starting over still asks about those, not about the markers.
/// After a full export, it leaves what that one saved as it was.
#[test]
fn a_marked_readings_export_saves_the_markers_alone() {
    let (mut app, _) = recording_marked(&[1, 3]);
    let prepared = app
        .prepare_export(ExportFormat::Csv(Rows::Marked))
        .expect("marked readings");
    let outcome = export_outcome(
        Path::new("out-marked.csv"),
        Ok(()),
        (prepared.row_count, prepared.sample_count),
        prepared.mark,
    );
    deliver_outcome(&mut app, outcome);
    assert_eq!(app.capture.recording.unexported_count(), 4);
    assert_eq!(app.capture.recording.unsaved_marker_count(&app.markers), 0);

    let (mut app, _) = recording_marked(&[1]);
    let full = app
        .prepare_export(ExportFormat::Csv(Rows::All))
        .expect("samples");
    let outcome = export_outcome(
        Path::new("out.csv"),
        Ok(()),
        (full.row_count, full.sample_count),
        full.mark,
    );
    deliver_outcome(&mut app, outcome);
    assert_eq!(app.capture.recording.unexported_count(), 0);
    let marked = app
        .prepare_export(ExportFormat::Csv(Rows::Marked))
        .expect("marked readings");
    let outcome = export_outcome(
        Path::new("out-marked.csv"),
        Ok(()),
        (marked.row_count, marked.sample_count),
        marked.mark,
    );
    deliver_outcome(&mut app, outcome);
    assert_eq!(app.capture.recording.unexported_count(), 0);
}

/// With nothing recorded, the graph's marked readings export too, and
/// nothing is marked saved: the history asks nothing before it drops.
#[test]
fn the_graphs_marked_readings_export_without_a_recording() {
    let mut app = test_app();
    let at = push_at(&mut app, Instant::now(), 0..3);
    app.markers
        .add(at[1], SystemTime::now(), "1.234 V".into())
        .expect("a new marker");
    let prepared = app
        .prepare_export(ExportFormat::Csv(Rows::Marked))
        .expect("the graph's marked reading");
    assert!(prepared.mark.is_none());
    assert_eq!(csv_rows(&app, &prepared).len(), 1);
}

/// A stopped recording is what Export… saves, not the readings the
/// history took after it.
#[test]
fn a_stopped_recording_exports_only_itself() {
    let mut app = test_app();
    let t0 = Instant::now();
    push_at(&mut app, t0, 0..3);
    app.capture.recording.toggle(t0);
    push_at(&mut app, t0, 3..5);
    app.capture.recording.toggle(t0);
    push_at(&mut app, t0, 5..8);
    let prepared = app
        .prepare_export(ExportFormat::Csv(Rows::All))
        .expect("samples");
    assert_eq!(prepared.sample_count, 2);
}

/// The header and every row, as comma-separated cells.
fn exported(app: &App) -> Vec<Vec<String>> {
    let bytes = render_csv(
        app.capture.recording.export_samples(),
        &[],
        Rows::All,
        "mock",
        app.csv_layout(),
    )
    .expect("rendering the fixture buffer");
    String::from_utf8(bytes)
        .expect("CSV is UTF-8")
        .lines()
        .skip(1) // the provenance comment
        .map(|l| l.split(',').map(str::to_string).collect())
        .collect()
}

/// The column layout is fixed for the whole file: a sample with fewer
/// sub-values than the widest one has to pad, not shorten its row, or
/// every later column is read under the wrong heading.
#[test]
fn rows_line_up_with_the_header_across_0_1_and_2_sub_values() {
    let app = app_holding(0, 0, &[0, 1, 2]);
    let rows = exported(&app);
    let header = &rows[0];
    assert_eq!(
        header[6..],
        [
            "aux1_label",
            "aux1_value",
            "aux1_unit",
            "aux2_label",
            "aux2_value",
            "aux2_unit"
        ],
        "the widest buffered sample sets the slot count"
    );
    for (i, row) in rows.iter().enumerate().skip(1) {
        assert_eq!(row.len(), header.len(), "row {i} does not fill the header");
    }
    assert_eq!(rows[1][6..], ["", "", "", "", "", ""], "no sub-values");
    assert_eq!(
        rows[2][6..],
        ["sub0", "0", "V", "", "", ""],
        "one sub-value"
    );
    assert_eq!(
        rows[3][6..],
        ["sub0", "0", "V", "sub1", "1", "V"],
        "two sub-values"
    );
}

/// A meter that can send four sub-values keeps all four columns even
/// while it is sending fewer, so a file doesn't change shape with the
/// mode the meter happened to be in.
#[test]
fn the_profile_holds_its_columns_open_past_the_widest_sample() {
    let app = app_holding(4, 0, &[0, 1, 2]);
    let rows = exported(&app);
    assert_eq!(rows[0].len(), 6 + 4 * 3);
    assert_eq!(
        rows[3][6..],
        ["sub0", "0", "V", "sub1", "1", "V", "", "", "", "", "", ""]
    );
}

/// Each format opens the dialog on a name and a filter of its own, so
/// a user who keeps the default gets the file the menu promised.
#[test]
fn each_format_names_its_own_file() {
    let start = jiff::civil::date(2026, 9, 15)
        .at(14, 30, 5, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .and_then(SystemTime::try_from)
        .expect("a date in range");
    assert_eq!(
        ExportFormat::Csv(Rows::All).default_name("UT61E+", Some("DC V"), start),
        "measurements-UT61E+-DC-V-2026-09-15_14-30-05.csv"
    );
    assert_eq!(ExportFormat::Csv(Rows::All).extension(), "csv");
    assert_eq!(
        ExportFormat::Json(Rows::All).default_name("UT61E+", Some("DC V"), start),
        "measurements-UT61E+-DC-V-2026-09-15_14-30-05.json"
    );
    assert_eq!(ExportFormat::Json(Rows::All).extension(), "json");
    assert_eq!(
        ExportFormat::Replay.default_name("UT61E+", Some("DC V"), start),
        "measurements-UT61E+-DC-V-2026-09-15_14-30-05.replay"
    );
    assert_eq!(ExportFormat::Replay.extension(), "replay");
    // A recording with no one mode keeps meter and time, nothing between.
    assert_eq!(
        ExportFormat::Csv(Rows::All).default_name("UT61E+", None, start),
        "measurements-UT61E+-2026-09-15_14-30-05.csv"
    );
}

/// The mode names the file only while the whole recording stayed in it —
/// a buffer that crossed a function switch is no one mode's.
#[test]
fn the_mode_names_the_file_only_while_the_buffer_holds_one() {
    let app = app_holding(0, 0, &[0, 0, 0]);
    let mut samples: VecDeque<Sample> = app.capture.recording.export_samples().cloned().collect();
    assert_eq!(single_mode(samples.iter()), Some("DC V"));
    // Only the middle one: the run went back to DC V, and still left it.
    samples[1].measurement.mode = "AC V".into();
    assert_eq!(single_mode(samples.iter()), None);
}

/// A no-reading word between two readings of one mode is no switch.
#[test]
fn a_no_reading_leaves_the_mode_in_the_name() {
    let app = app_holding(0, 0, &[0, 0, 0]);
    let mut samples: VecDeque<Sample> = app.capture.recording.export_samples().cloned().collect();
    let idle = &mut samples[1].measurement;
    idle.mode = "Auto".into();
    idle.value = MeasuredValue::NoReading("Auto");
    assert_eq!(single_mode(samples.iter()), Some("DC V"));
}

/// Record works with nothing connected, and `disconnect()` puts the
/// stability back to Verified — so a recording started before the meter
/// answered exported a UT181A's readings as a verified protocol. Its
/// first sample names the meter instead.
#[test]
fn a_recording_started_before_the_meter_answered_is_still_experimental() {
    use crate::app::connection::DmmMessage;
    use dmm_lib::protocol::Stability;

    // A named meter, so the Connected message below cannot reach the
    // detected-device save and write the real config file.
    let mut settings = Settings::default();
    settings.shared.device_family = "ut181a".to_string();
    let mut app = App::from_settings(settings, dmm_lib::Clock::real());

    app.toggle_recording();
    assert_eq!(
        app.capture.recording_layout.device, None,
        "nothing was connected to take a meter from"
    );

    // The meter answers, on a protocol no report has confirmed.
    app.deliver(DmmMessage::Connected(ConnectedMeter {
        name: Some("UT181A".to_string()),
        stability: Stability::Experimental,
        link: Some(dmm_lib::transport::Link::UsbCable),
        ..ConnectedMeter::test_fixture(Some("ut181a"))
    }));
    assert_eq!(
        app.capture.recording_layout.device, None,
        "named at its first sample, not at the hello"
    );
    app.deliver(DmmMessage::Measurement(measurement(0)));

    let ut181a = dmm_lib::protocol::registry::find_device("ut181a").expect("registry");
    let layout = &app.capture.recording_layout;
    assert_eq!(layout.device.as_deref(), Some(ut181a.display_name()));
    assert_eq!(layout.device_id, Some("ut181a"));
    assert_eq!(layout.link, Some(dmm_lib::transport::Link::UsbCable));
    assert!(layout.experimental);
    assert!(app.experimental(), "the recording ran against that meter");
    let json = String::from_utf8(
        render_json(
            app.capture.recording.export_samples(),
            &[],
            Rows::All,
            "UNI-T UT181A",
            app.experimental(),
            None,
        )
        .unwrap(),
    )
    .unwrap();
    let readings: Vec<&str> = json.lines().skip(1).collect();
    assert!(!readings.is_empty(), "got {json}");
    assert!(
        readings.iter().all(|l| l.contains("\"experimental\":true")),
        "got {json}"
    );

    // And it survives the cable coming out, which is why it is latched.
    app.disconnect();
    assert!(app.experimental(), "the samples are still that meter's");
}

/// Nothing buffered: no dialog, and a toast saying what to do instead.
#[test]
fn an_empty_buffer_prepares_no_export() {
    let mut app = test_app();
    let message = |app: &App| match app.prepare_export(ExportFormat::Csv(Rows::All)) {
        Ok(_) => panic!("an empty buffer has nothing to write"),
        Err(why) => why.text(&crate::l10n::english()),
    };
    assert_eq!(
        message(&app),
        "Nothing to export \u{2014} connect a meter first"
    );
    app.connection.state = crate::app::ConnectionState::Connected;
    assert_eq!(message(&app), "Nothing to export \u{2014} no readings yet");
    app.capture.recording.toggle(Instant::now());
    assert_eq!(
        message(&app),
        "Nothing to export \u{2014} the recording has no samples yet"
    );
}

/// With nothing recorded, Export… saves the history the buffer holds —
/// and marks nothing, so a recording started while its dialog is open
/// still asks before it is discarded.
#[test]
fn a_history_export_saves_the_buffer_and_marks_nothing() {
    let mut app = test_app();
    for _ in 0..3 {
        app.capture.recording.push(&measurement(0), 0);
    }
    let prepared = app
        .prepare_export(ExportFormat::Csv(Rows::All))
        .expect("the history");
    assert_eq!(prepared.sample_count, 3);
    assert_eq!(prepared.mark, None);
    assert_eq!(
        prepared
            .render(app.capture.recording.export_samples())
            .expect("rendering the history"),
        render_csv(
            app.capture.recording.export_samples(),
            &[],
            Rows::All,
            UNKNOWN_DEVICE,
            app.csv_layout()
        )
        .expect("rendering the history")
    );

    app.capture.recording.toggle(Instant::now());
    for _ in 0..3 {
        app.capture.recording.push(&measurement(0), 0);
    }
    let outcome = export_outcome(
        Path::new("out.csv"),
        Ok(()),
        (prepared.row_count, prepared.sample_count),
        prepared.mark,
    );
    deliver_outcome(&mut app, outcome);
    assert_eq!(app.capture.recording.unexported_count(), 3);
    assert_eq!(
        app.toasts.latest().map(|t| t.message.as_str()),
        Some("Exported 3 samples to out.csv"),
        "the user still hears the file was written"
    );
}

/// The prepared file is the buffer as the renderer writes it, named after
/// its first sample.
#[test]
fn a_prepared_export_renders_the_buffer() {
    let app = app_holding(0, 0, &[0, 0, 0]);
    let prepared = app
        .prepare_export(ExportFormat::Csv(Rows::All))
        .expect("three samples to write");
    assert_eq!(prepared.sample_count, 3);
    assert_eq!(
        prepared.mark,
        Some(SavedMark {
            epoch: app.capture.recording.epoch(),
            markers: Recording::marker_keys(&app.capture.recording.marked(app.markers.iter())),
            samples: true,
        })
    );
    // Nothing named a meter, so the file says so.
    assert!(
        prepared
            .default_name
            .starts_with("measurements-unknown-DC-V-"),
        "{}",
        prepared.default_name
    );
    assert!(prepared.default_name.ends_with(".csv"));
    let rendered = render_csv(
        app.capture.recording.export_samples(),
        &[],
        Rows::All,
        UNKNOWN_DEVICE,
        app.csv_layout(),
    )
    .expect("rendering the fixture buffer");
    assert_eq!(
        prepared.render(app.capture.recording.export_samples()),
        Ok(rendered)
    );
}

/// A re-export writes the query its recording was taken under, from the
/// file's own `# query:` line; a live recording writes today's poll.
#[test]
fn a_replay_export_keeps_the_recording_query() {
    let header = |query: Option<&str>| {
        let mut app = app_holding(0, 0, &[0, 0]);
        app.capture.recording_layout.device_id = Some("opendm40");
        app.capture.recording_layout.query = query.map(str::to_string);
        let prepared = app.prepare_export(ExportFormat::Replay).expect("frames");
        let text = String::from_utf8(
            prepared
                .render(app.capture.recording.export_samples())
                .expect("a replay"),
        )
        .expect("text");
        text.lines()
            .find(|l| l.starts_with("# query:"))
            .map(str::to_string)
            .expect("a query line")
    };
    assert_eq!(header(Some("READ?;CONF?")), "# query: READ?;CONF?");
    let live = header(None);
    assert!(live.contains("POW:VOLT:RANG?"), "{live}");
}

/// A replay file saves the markers as CSV and JSON do, and writes them.
#[test]
fn a_replay_export_keeps_the_markers() {
    let mut app = app_holding(0, 0, &[0, 0]);
    app.capture.recording_layout.device_id = Some("ut61eplus");
    app.last_measurement = app
        .capture
        .recording
        .export_samples()
        .last()
        .map(|s| s.measurement.clone());
    app.add_marker(false);
    let prepared = app.prepare_export(ExportFormat::Replay).expect("frames");
    assert_eq!(
        prepared.mark.clone().map(|m| m.markers),
        Some(Recording::marker_keys(
            &app.capture.recording.marked(app.markers.iter())
        ))
    );
    let text = String::from_utf8(
        prepared
            .render(app.capture.recording.export_samples())
            .expect("a replay"),
    )
    .expect("text");
    let replay = dmm_lib::replay::Replay::parse(&text).expect("a replay file");
    assert_eq!(replay.markers.len(), 1);
    assert_eq!(replay.markers[0].number, 1);
}

/// Hand `outcome` to the app the way the writer thread does.
fn deliver_outcome(app: &mut App, outcome: ExportOutcome) {
    let (tx, writer) = Task::by_hand();
    tx.send(Ok(outcome)).expect("the channel is open");
    app.export = Some(PendingExport::Writing(writer));
    app.poll_export(&crate::app::styled_context());
}

/// Take the click as Export… does, with a save dialog answered through
/// the sender handed back.
fn begin(
    app: &mut App,
    format: ExportFormat,
) -> Result<std::sync::mpsc::Sender<Result<Option<PathBuf>, String>>, ExportError> {
    let (tx, dialog) = Task::by_hand();
    app.begin_export(format, |_| dialog).map(|()| tx)
}

/// The request of the export waiting on its dialog, taken out of the
/// app as `poll_export` does when a path comes back.
fn take_request(app: &mut App) -> ExportRequest {
    match app.export.take() {
        Some(PendingExport::Choosing { request, .. }) => *request,
        _ => panic!("no export waiting on its dialog"),
    }
}

/// A global key exports with the window minimized, when `logic` runs and
/// `ui` does not: the file is written there and then, not once the
/// window is back. Nor is the answer left for a later pass when it comes
/// right after the last frame drawn: there may be none.
#[test]
fn an_export_is_written_while_the_window_is_hidden() {
    let ctx = crate::app::styled_context();
    let mut app = app_holding(0, 0, &[0, 0]);
    let dir = tempfile::tempdir().expect("a folder");
    let path = dir.path().join("hidden.csv");
    let dialog = begin(&mut app, ExportFormat::Csv(Rows::All)).expect("two samples");
    dialog.send(Ok(Some(path.clone()))).expect("the dialog");

    app.ui_ran = true;
    app.logic_pass(&ctx);
    assert!(matches!(app.export, Some(PendingExport::Writing(_))));
    assert!(!app.capture.recording.is_pinned());
    let deadline = Instant::now() + std::time::Duration::from_secs(10);
    while app.export.is_some() && Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(1));
        app.logic_pass(&ctx);
    }
    assert!(app.export.is_none(), "the write was never picked up");
    assert!(path.exists());
}

/// The file holds the samples and markers of the click, whatever the
/// buffer went through while the dialog was open.
#[test]
fn an_export_writes_the_samples_at_the_click() {
    let mut app = app_holding(0, 0, &[0, 0, 0]);
    let expected = render_csv(
        app.capture.recording.export_samples(),
        &[],
        Rows::All,
        UNKNOWN_DEVICE,
        app.csv_layout(),
    )
    .expect("rendering the fixture buffer");
    begin(&mut app, ExportFormat::Csv(Rows::All)).expect("three samples");
    assert!(app.capture.recording.is_pinned());

    let t0 = Instant::now();
    push_at(&mut app, t0, 10..12);
    app.last_measurement = app
        .capture
        .recording
        .export_samples()
        .last()
        .map(|s| s.measurement.clone());
    app.add_marker(false);
    app.capture.recording.toggle(Instant::now()); // stop
    app.capture.recording.discard();

    let request = take_request(&mut app);
    assert_eq!(app.render_pinned(&request), Ok(expected));
    assert!(!app.capture.recording.is_pinned());
    assert_ne!(
        request.mark.map(|m| m.epoch),
        Some(app.capture.recording.epoch()),
        "the discarded recording's export marks nothing"
    );

    // A marker placed before the click keeps the note it had then.
    let mut app = app_holding(0, 0, &[0, 0]);
    app.last_measurement = app
        .capture
        .recording
        .export_samples()
        .last()
        .map(|s| s.measurement.clone());
    app.add_marker(false);
    let marked = app.capture.recording.marked(app.markers.iter());
    let first = app
        .capture
        .recording
        .export_samples()
        .next()
        .expect("a sample");
    let view = serde_json::to_string(&app.graph.view_state(first.measurement.timestamp)).ok();
    let expected = render_json(
        app.capture.recording.export_samples(),
        &marked,
        Rows::All,
        UNKNOWN_DEVICE,
        app.experimental(),
        view.as_deref(),
    )
    .expect("rendering the fixture buffer");
    begin(&mut app, ExportFormat::Json(Rows::All)).expect("two samples");
    for m in app.markers.iter_mut() {
        m.note = "written after the click".into();
    }
    let request = take_request(&mut app);
    let bytes = app.render_pinned(&request).expect("the pinned samples");
    assert_eq!(bytes, expected);
    assert!(
        !String::from_utf8(bytes)
            .unwrap()
            .contains("after the click")
    );
}

/// A second Export… while one waits on its dialog is refused, and the
/// first keeps its samples.
#[test]
fn a_second_export_waits_for_the_first() {
    let mut app = app_holding(0, 0, &[0, 0]);
    begin(&mut app, ExportFormat::Csv(Rows::All)).expect("two samples");
    assert_eq!(
        begin(&mut app, ExportFormat::Json(Rows::All)).map(|_| ()),
        Err(ExportError::InProgress)
    );
    assert!(matches!(app.export, Some(PendingExport::Choosing { .. })));
    assert!(app.capture.recording.is_pinned());
}

/// A dialog dismissed, panicked or gone lets the samples go, so the
/// next Export… opens one.
#[test]
fn a_dismissed_or_failed_dialog_releases_the_pin() {
    let mut app = app_holding(0, 0, &[0, 0]);
    let ctx = crate::app::styled_context();

    let tx = begin(&mut app, ExportFormat::Csv(Rows::All)).expect("two samples");
    tx.send(Ok(None)).expect("the app listens");
    app.poll_export(&ctx);
    assert!(!app.capture.recording.is_pinned());
    assert!(app.export.is_none());
    assert!(app.toasts.is_empty(), "a cancel needs no toast");
    assert!(
        app.settings.last_folder.is_none(),
        "a cancel picks no folder"
    );

    let tx = begin(&mut app, ExportFormat::Csv(Rows::All)).expect("two samples");
    tx.send(Err("boom".into())).expect("the app listens");
    app.poll_export(&ctx);
    assert!(!app.capture.recording.is_pinned());
    assert_eq!(
        app.toasts.take_latest().map(|t| {
            let is_error = t.is_error();
            (t.message, is_error)
        }),
        Some(("Export failed: boom".to_string(), true))
    );

    let tx = begin(&mut app, ExportFormat::Csv(Rows::All)).expect("two samples");
    drop(tx);
    app.poll_export(&ctx);
    assert!(!app.capture.recording.is_pinned());
    assert!(app.export.is_none());
    assert!(app.toasts.latest().is_some_and(|t| t.is_error()));
}

/// A writer gone without an answer ends the export with an error, so
/// the next Export… is not refused as one still in progress.
#[test]
fn a_writer_gone_without_an_answer_ends_the_export() {
    let mut app = app_holding(0, 0, &[0, 0]);
    let (tx, writer) = Task::<ExportOutcome>::by_hand();
    drop(tx);
    app.export = Some(PendingExport::Writing(writer));
    app.poll_export(&crate::app::styled_context());
    assert!(app.export.is_none());
    assert!(app.toasts.take_latest().is_some_and(|t| t.is_error()));
    assert!(begin(&mut app, ExportFormat::Csv(Rows::All)).is_ok());
}

/// A replay file's `# model:` is the name the meter gave, as `dmm-cli`
/// writes it, and no line when it gave none; an imported replay keeps
/// its line when exported again.
#[test]
fn a_replay_file_names_the_meter_as_it_named_itself() {
    use crate::app::connection::DmmMessage;
    let replay_of = |name: Option<&str>| {
        let mut settings = Settings::default();
        settings.shared.device_family = "ut61eplus".to_string();
        let mut app = App::from_settings(settings, dmm_lib::Clock::real());
        app.deliver(DmmMessage::Connected(ConnectedMeter {
            name: name.map(str::to_string),
            ..ConnectedMeter::test_fixture(Some("ut61eplus"))
        }));
        app.deliver(DmmMessage::Measurement(measurement(0)));
        let prepared = app.prepare_export(ExportFormat::Replay).expect("frames");
        String::from_utf8(
            prepared
                .render(app.capture.recording.export_samples())
                .expect("a replay"),
        )
        .expect("text")
    };
    let named = replay_of(Some("UT61E+"));
    let model = |text: &str| {
        dmm_lib::replay::Replay::parse(text)
            .expect("a replay")
            .model
    };
    assert_eq!(model(&named).as_deref(), Some("UT61E+"));
    assert_eq!(model(&replay_of(None)), None);

    let path = super::super::import::tests_support::file("model.replay", &named);
    let mut app = crate::app::test_support::test_app();
    super::super::import::tests_support::import(&mut app, path.clone());
    let again = app.prepare_export(ExportFormat::Replay).expect("frames");
    let text = String::from_utf8(
        again
            .render(app.capture.recording.export_samples())
            .expect("a replay"),
    )
    .expect("text");
    assert_eq!(model(&text).as_deref(), Some("UT61E+"));
    let _ = std::fs::remove_file(path);
}

/// A replay of samples with no meter frame is refused at the click, not
/// after the user picked a path.
#[test]
fn a_replay_of_frameless_samples_is_refused_at_the_click() {
    let mut app = app_holding(0, 0, &[0]);
    app.capture.recording_layout.device_id = Some("ut61eplus");
    let mut frameless = measurement(0);
    frameless.raw_payload.clear();
    app.capture.recording.push(&frameless, 0);
    assert_eq!(
        app.prepare_export(ExportFormat::Replay).map(|_| ()),
        Err(ExportError::NoWireFormat)
    );
    assert!(begin(&mut app, ExportFormat::Replay).is_err());
    assert!(!app.capture.recording.is_pinned());
}

/// A path from the dialog is written off the window's thread: the file
/// holds the samples, which then count as saved, and its folder is where
/// the next dialog opens.
#[test]
fn a_path_from_the_dialog_is_written_and_its_samples_saved() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bench.csv");
    let mut app = app_holding(0, 0, &[0, 0, 0]);
    let expected = render_csv(
        app.capture.recording.export_samples(),
        &[],
        Rows::All,
        UNKNOWN_DEVICE,
        app.csv_layout(),
    )
    .expect("rendering the fixture buffer");
    let tx = begin(&mut app, ExportFormat::Csv(Rows::All)).expect("three samples");
    tx.send(Ok(Some(path.clone()))).unwrap();
    let ctx = crate::app::styled_context();
    app.poll_export(&ctx);
    assert!(matches!(app.export, Some(PendingExport::Writing(_))));
    assert!(!app.capture.recording.is_pinned());
    for _ in 0..10_000 {
        if app.export.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
        app.poll_export(&ctx);
    }
    assert!(app.export.is_none(), "the write never ended");

    assert_eq!(std::fs::read(&path).unwrap(), expected);
    assert_eq!(app.capture.recording.unexported_count(), 0);
    assert_eq!(app.settings.last_folder.as_deref(), Some(dir.path()));
    assert_eq!(
        app.toasts
            .latest()
            .map(|t| (t.message.as_str(), t.is_error())),
        Some(("Exported 3 samples to bench.csv", false))
    );
}

/// Each refusal and failure says what it is about.
#[test]
fn every_export_error_says_what_went_wrong() {
    let l = crate::l10n::english();
    for (error, text) in [
        (
            ExportError::NothingRecorded,
            "Nothing to export — the recording has no samples yet",
        ),
        (
            ExportError::NotConnected,
            "Nothing to export — connect a meter first",
        ),
        (
            ExportError::NoReadings,
            "Nothing to export — no readings yet",
        ),
        (
            ExportError::NoWireFormat,
            "The mock has no wire format to export; connect a real meter",
        ),
        (
            ExportError::InProgress,
            "An export is already in progress — finish it first",
        ),
        (
            ExportError::Failed(Failure::Said("disk full".to_string())),
            "Export failed: disk full",
        ),
        (
            ExportError::Failed(Failure::SamplesChanged),
            "Export failed: the samples changed while the save dialog was open",
        ),
    ] {
        assert_eq!(error.text(&l), text);
    }
}

/// A written file marks what it holds, so Record doesn't ask about it.
#[test]
fn a_finished_export_marks_its_samples_saved() {
    let mut app = app_holding(0, 0, &[0, 0, 0]);
    let prepared = app
        .prepare_export(ExportFormat::Csv(Rows::All))
        .expect("samples");
    let outcome = export_outcome(
        Path::new("out.csv"),
        Ok(()),
        (prepared.row_count, prepared.sample_count),
        prepared.mark,
    );
    deliver_outcome(&mut app, outcome);
    assert_eq!(app.capture.recording.unexported_count(), 0);
    assert_eq!(
        app.toasts
            .latest()
            .map(|t| (t.message.as_str(), t.is_error())),
        Some(("Exported 3 samples to out.csv", false))
    );
}

/// The save dialog leaves the window live, so a new recording can start
/// before the file is written. That file holds the old samples: the new
/// ones must still count as unexported, or Record discards them unasked.
#[test]
fn a_finished_export_does_not_mark_a_recording_started_after_it() {
    let mut app = app_holding(0, 0, &[0, 0, 0]);
    let prepared = app
        .prepare_export(ExportFormat::Csv(Rows::All))
        .expect("samples");
    app.capture.recording.toggle(Instant::now()); // stop
    app.capture.recording.toggle(Instant::now()); // a new recording
    app.capture.recording.push(&measurement(0), 0);
    let outcome = export_outcome(
        Path::new("out.csv"),
        Ok(()),
        (prepared.row_count, prepared.sample_count),
        prepared.mark,
    );
    deliver_outcome(&mut app, outcome);
    assert_eq!(app.capture.recording.unexported_count(), 1);
}

/// A failed write marks nothing and says why.
#[test]
fn a_failed_export_marks_nothing() {
    let mut app = app_holding(0, 0, &[0, 0]);
    let prepared = app
        .prepare_export(ExportFormat::Csv(Rows::All))
        .expect("samples");
    let outcome = export_outcome(
        Path::new("out.csv"),
        Err(std::io::Error::other("disk full")),
        (prepared.row_count, prepared.sample_count),
        prepared.mark,
    );
    deliver_outcome(&mut app, outcome);
    assert_eq!(app.capture.recording.unexported_count(), 2);
    assert_eq!(
        app.toasts
            .latest()
            .map(|t| (t.message.as_str(), t.is_error())),
        Some(("Export failed: disk full", true))
    );
}

/// A transform's appended sub-value gets the trailing group, and comes
/// off the floor the buffered samples set rather than widening the
/// meter's own group as well.
#[test]
fn an_appended_sub_value_takes_the_trailing_group_not_a_second_one() {
    let app = app_holding(0, 1, &[0, 1, 2]);
    let rows = exported(&app);
    assert_eq!(
        rows[0].len(),
        6 + 2 * 3,
        "one group for the meter, one for the appended value"
    );
    // The two-sub-value sample carries one of its own plus the appended
    // one, which is pinned to the trailing group.
    assert_eq!(rows[3][6..], ["sub0", "0", "V", "sub1", "1", "V"]);
    // The one-sub-value sample's is the appended one, so the meter's
    // group stays empty rather than claiming it.
    assert_eq!(rows[2][6..], ["", "", "", "sub0", "0", "V"]);
}

/// An imported CSV written with a scale on part-way exports again with
/// its columns where they were: `Raw` stays in the trailing group, on
/// the AC row beside Frequency and Period as on the DC row alone.
#[test]
fn an_imported_csv_exports_with_raw_in_its_own_column() {
    const CSV: &str = "\
# device: UT181A
timestamp,mode,value,unit,range,flags,aux1_label,aux1_value,aux1_unit,aux2_label,aux2_value,aux2_unit,aux3_label,aux3_value,aux3_unit
2026-09-02T10:00:00+00:00,DC V,1.6109,V,2.2V,AUTO,,,,,,,,,
2026-09-02T10:00:00.100+00:00,AC V,0.5137,A,2.2V,AUTO,Frequency,50.01,Hz,Period,20.00,ms,Raw,51.37,mV
2026-09-02T10:00:00.200+00:00,DC V,0.1611,A,2.2V,AUTO,,,,,,,Raw,16.11,mV
";
    use crate::app::import::tests_support::{file, import};
    let path = file("export-scaled.csv", CSV);
    let mut app = test_app();
    import(&mut app, path.clone());
    let _ = std::fs::remove_file(path);
    // Every cell but the timestamp, which is written in local time.
    let past_timestamp = |row: &[String]| row[1..].to_vec();
    let original: Vec<Vec<String>> = CSV
        .lines()
        .skip(1)
        .map(|l| l.split(',').map(str::to_string).collect())
        .collect();
    let rows = exported(&app);
    assert_eq!(rows.len(), original.len());
    assert_eq!(rows[0], original[0], "the header");
    for (row, want) in rows.iter().zip(&original).skip(1) {
        assert_eq!(past_timestamp(row), past_timestamp(want));
    }
}

/// One sample is counted as one.
#[test]
fn a_one_sample_export_says_sample() {
    let mut app = app_holding(0, 0, &[0]);
    let prepared = app
        .prepare_export(ExportFormat::Csv(Rows::All))
        .expect("samples");
    let outcome = export_outcome(
        Path::new("out.csv"),
        Ok(()),
        (prepared.row_count, prepared.sample_count),
        prepared.mark,
    );
    deliver_outcome(&mut app, outcome);
    assert_eq!(
        app.toasts.latest().map(|t| t.message.as_str()),
        Some("Exported 1 sample to out.csv")
    );
}
