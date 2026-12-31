use super::*;
use crate::app::connection::DmmMessage;
use crate::app::test_support::connected_to;
use crate::layout::show_across;
use dmm_lib::measurement::{MeasuredValue, Measurement};

/// The count moves under the buttons whole where it fits a line, and
/// folds within a column too narrow for it rather than running past
/// its edge.
#[test]
fn the_count_stays_whole_or_inside_its_column() {
    let ctx = crate::app::styled_context();
    for (width, lines, full) in [
        (400.0, 1, false),
        (150.0, 2, false),
        (62.0, 6, false),
        (150.0, 2, true),
        (62.0, 4, true),
    ] {
        let mut app = connected_to("mock");
        app.toggle_recording();
        if full {
            app.capture.recording.set_max_samples(0);
        }
        let mut drawn = egui::Rect::NOTHING;
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 300.0));
        crate::app::test_support::headless_frame(&ctx, Some(screen), None, vec![], |ui| {
            let bar = app.recording_bar(&app.cx(ui));
            show_across(&mut app, ui, "bar", &bar);
            drawn = ui.min_rect();
        });
        assert!(
            drawn.right() <= width + 1.0,
            "at {width}: past the edge, {drawn:?}"
        );
        let row = crate::app::appearance::ROW_HEIGHT;
        let rows = (drawn.height() / row).floor() as i32;
        assert!(rows >= lines, "at {width}: {rows} rows");
    }
}
use crate::app::test_support::{
    a11y, click_frames, finger_down, finger_up, focused_rect, headless_frame, key_tap,
    key_tap_with, node_rect, primary_button, test_app, to_rect,
};
use eframe::egui::{Key, Modifiers, Pos2, Rect, vec2};
use std::time::Instant;

/// What the empty graph is told of its readings: a meter to connect,
/// readings due, or neither while paused, at a recording's end and in
/// a recording's session with nothing playing.
#[test]
fn the_graph_is_told_whether_readings_are_due() {
    use crate::app::ConnectionState::{Connected, Connecting, Disconnected, Reconnecting};
    let mut app = test_app();
    assert_eq!(app.connection.state, Disconnected);
    assert_eq!(app.graph_feed(), Feed::NoMeter);
    for state in [Connecting, Connected, Reconnecting] {
        app.connection.state = state;
        assert_eq!(app.graph_feed(), Feed::Expected);
    }
    app.connection.paused = true;
    assert_eq!(app.graph_feed(), Feed::Held);
    app.connection.paused = false;
    app.connection.ended = true;
    assert_eq!(app.graph_feed(), Feed::Held);

    let mut replay = test_app();
    replay.source.replay = Some(crate::ReplaySource::fixture());
    assert_eq!(replay.graph_feed(), Feed::Held);
    replay.connection.state = Connected;
    assert_eq!(replay.graph_feed(), Feed::Expected);

    // A file on its way in is readings due, with no meter connected.
    let mut importing = test_app();
    let ctx = crate::app::styled_context();
    importing.import_file(&ctx, std::path::PathBuf::from("no-such-file.csv"));
    assert_eq!(importing.connection.state, Disconnected);
    assert!(importing.source.import_job.is_some());
    assert_eq!(importing.graph_feed(), Feed::Expected);
}

/// A histogram band under the minimap raises the graph's least height by
/// its own, so a short column scrolls rather than squash it, but not by a
/// height dragged larger; a strip beside the plot leaves it alone.
#[test]
fn a_histogram_band_raises_the_graphs_least_height() {
    let ctx = crate::app::styled_context();
    let mut app = test_app();
    let least = |app: &mut App, width| {
        let mut least = 0.0;
        crate::app::test_support::headless_frame(&ctx, None, None, vec![], |ui| {
            least = app.graph_panel(ui, width).1;
        });
        least
    };
    let without = [400.0, 2000.0].map(|width| least(&mut app, width));
    app.graph.show_histogram = true;
    app.graph.histogram_sizes.1 = 400.0;
    let band = least(&mut app, 400.0) - without[0];
    let lowest = crate::graph::histogram::MIN_BAND_HEIGHT;
    assert!((lowest..2.0 * lowest).contains(&band), "{band}");
    assert_eq!(least(&mut app, 2000.0), without[1], "beside the plot");
}

/// The digits the graph's menu offers to copy are the meter's, for the
/// series plotted, as Export… writes them.
#[test]
fn the_menu_copies_the_meters_digits() {
    use dmm_lib::flags::StatusFlags;
    use dmm_lib::measurement::{AuxValue, MeasuredValue, Measurement};
    let mut app = test_app();
    let at = Instant::now();
    let mut m =
        Measurement::test_fixture(MeasuredValue::Normal(1.234), "V", StatusFlags::default());
    m.timestamp = at;
    m.aux_values = vec![AuxValue {
        label: "Max".into(),
        value: MeasuredValue::Normal(9.876),
        unit: "".into(),
        display_raw: Some(" 9.876".to_string()),
        elapsed_secs: None,
    }];
    app.deliver(super::super::connection::DmmMessage::Measurement(m));
    let recording = &app.capture.recording;
    assert_eq!(
        reading_digits(recording, at, None).as_deref(),
        Some("5.678 V"),
        "the fixture's digits, in the reading's unit"
    );
    assert_eq!(
        reading_digits(recording, at, Some("Max")).as_deref(),
        Some("9.876 V"),
        "a sub-value without a unit of its own is in the reading's"
    );
    assert_eq!(reading_digits(recording, at, Some("Min")), None);
    let mut absent =
        Measurement::test_fixture(MeasuredValue::Normal(2.5), "V", StatusFlags::default());
    absent.timestamp = at + std::time::Duration::from_millis(500);
    absent.aux_values = vec![AuxValue {
        label: "Max".into(),
        value: MeasuredValue::Absent,
        unit: "".into(),
        display_raw: None,
        elapsed_secs: None,
    }];
    let absent_at = absent.timestamp;
    app.deliver(super::super::connection::DmmMessage::Measurement(absent));
    let recording = &app.capture.recording;
    assert_eq!(
        reading_digits(recording, absent_at, Some("Max")),
        None,
        "no digits, so not a bare unit either"
    );
    let later = at + std::time::Duration::from_secs(1);
    assert_eq!(reading_digits(recording, later, None), None);

    app.graph.request(MenuAction::Copy("5.678".to_string()));
    let ctx = crate::app::styled_context();
    let out = headless_frame(&ctx, None, None, vec![], |ui| {
        app.take_graph_actions(ui.ctx());
    });
    let copied = out.platform_output.commands.iter().find_map(|c| match c {
        egui::OutputCommand::CopyText(text) => Some(text.as_str()),
        _ => None,
    });
    assert_eq!(copied, Some("5.678"));
    assert_eq!(
        app.toasts.latest().map(|t| t.message.as_str()),
        Some("Copied 5.678")
    );
}

/// An app reading a `meter`, or a file that names none, on `settings`.
fn reading_app(meter: Option<&'static str>, settings: crate::settings::Settings) -> App {
    let mut app = connected_to("ut181a");
    app.settings = settings;
    app.capture.meter_id = meter;
    app
}

/// Two readings in `mode` with the sub-values `labels`; what the graph
/// draws beside the main one.
fn read(app: &mut App, mode: &'static str, labels: &[&'static str]) -> Vec<String> {
    for _ in 0..2 {
        let mut m = Measurement::test_fixture(
            MeasuredValue::Normal(1.0),
            "V",
            dmm_lib::flags::StatusFlags::default(),
        );
        m.mode = mode.into();
        m.aux_values = labels
            .iter()
            .map(|&label| dmm_lib::measurement::AuxValue {
                label: label.into(),
                value: MeasuredValue::Normal(2.0),
                unit: "V".into(),
                display_raw: None,
                elapsed_secs: None,
            })
            .collect();
        app.deliver(DmmMessage::Measurement(m));
    }
    app.graph.drawn_lines()
}

fn click_line(app: &mut App, label: &str) {
    app.graph.click_overlay_chip(label.to_owned());
    app.take_graph_actions(&crate::app::styled_context());
}

/// The settings as the next start reads them.
fn restarted(app: &App) -> crate::settings::Settings {
    let saved = serde_json::to_string(&app.settings).expect("settings are JSON");
    serde_json::from_str(&saved).expect("and read back")
}

/// The lines chosen are kept for the meter and mode they were chosen in,
/// through a restart, and nowhere else. A mode name two sets of values
/// share keeps a choice for each.
#[test]
fn the_lines_chosen_are_kept_per_meter_and_mode() {
    const PAIR: [&str; 2] = ["Frequency", "Period"];
    const EXTREMES: [&str; 3] = ["Max", "Average", "Min"];
    let mut app = reading_app(Some("ut181a"), Default::default());
    assert_eq!(read(&mut app, "V AC", &PAIR), PAIR);
    let kept = |app: &App| app.settings.meters.traces("ut181a", "V AC").clone();
    assert!(kept(&app).is_empty(), "automatic");
    click_line(&mut app, "Period");
    assert!(!kept(&app)["Period"]);
    assert!(kept(&app)["Frequency"]);
    assert_eq!(read(&mut app, "V AC", &PAIR), ["Frequency"]);
    assert_eq!(read(&mut app, "V DC", &PAIR), PAIR, "another mode");

    let mut app = reading_app(Some("ut181a"), restarted(&app));
    assert_eq!(read(&mut app, "V AC", &EXTREMES), EXTREMES);
    click_line(&mut app, "Average");
    let mut app = reading_app(Some("ut181a"), restarted(&app));
    assert_eq!(read(&mut app, "V AC", &EXTREMES), ["Max", "Min"]);
    let mut app = reading_app(Some("ut181a"), restarted(&app));
    assert_eq!(read(&mut app, "V AC", &PAIR), ["Frequency"]);

    let settings = restarted(&app);
    let mut app = reading_app(Some("ut61eplus"), settings);
    assert_eq!(read(&mut app, "V AC", &PAIR), PAIR, "another meter");
}

/// Readings of no known meter keep a choice while the app runs.
#[test]
fn the_lines_of_an_unknown_meter_are_not_saved() {
    let mut app = reading_app(None, Default::default());
    read(&mut app, "V DC", &["AC", "Hz"]);
    click_line(&mut app, "AC");
    assert_eq!(read(&mut app, "V AC", &["AC", "Hz"]), ["AC", "Hz"]);
    assert_eq!(read(&mut app, "V DC", &["AC", "Hz"]), ["Hz"]);
    let mut app = reading_app(None, restarted(&app));
    assert_eq!(read(&mut app, "V DC", &["AC", "Hz"]), ["AC", "Hz"]);
}

/// A trace an earlier version hid starts hidden in every mode, until one
/// is chosen there: the old list itself is neither added to nor cut.
#[test]
fn a_trace_hidden_by_an_earlier_version_starts_hidden() {
    let old = r#"{"hidden_series":["Period"]}"#;
    let settings: crate::settings::Settings = serde_json::from_str(old).expect("reads");
    let mut app = reading_app(Some("ut181a"), settings);
    let labels = ["Frequency", "Period"];
    assert_eq!(read(&mut app, "V AC", &labels), ["Frequency"]);
    click_line(&mut app, "Period");
    assert_eq!(read(&mut app, "V AC", &labels), labels);
    assert_eq!(read(&mut app, "mV AC", &labels), ["Frequency"]);
    click_line(&mut app, "Frequency");
    let mut app = reading_app(Some("ut181a"), restarted(&app));
    assert!(app.settings.hidden_series.iter().eq(["Period"]));
    assert_eq!(read(&mut app, "V AC", &labels), labels);
    assert!(read(&mut app, "mV AC", &labels).is_empty());
}

/// The recording row in a headless window, driven a frame at a time.
struct MenuRun {
    app: App,
    ctx: egui::Context,
    seconds: f64,
    /// The AccessKit tree the last frame produced, and the node it named
    /// as focused. Rects are read from here rather than from
    /// `Context::read_response`: that one answers from the pass state
    /// egui swaps out at the end of a frame, so between frames it hands
    /// back the rect from two frames ago, and it surrenders the focus of
    /// the widget it is asked about when a click landed elsewhere the
    /// same frame (`Context::get_response`).
    tree: Vec<(egui::accesskit::NodeId, egui::accesskit::Node)>,
    focus: Option<egui::accesskit::NodeId>,
    /// The window's width.
    width: f32,
}

impl MenuRun {
    fn new() -> Self {
        let mut app = test_app();
        // A meter's readings, so the Replay… entry is enabled.
        app.capture.history_layout.device_id = Some("ut61eplus");
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        Self {
            app,
            ctx,
            seconds: 0.0,
            tree: Vec::new(),
            focus: None,
            width: 800.0,
        }
    }

    /// One frame; keeps the AccessKit tree it produced.
    fn frame(&mut self, secs: f64, events: Vec<egui::Event>) {
        self.seconds += secs;
        let app = &mut self.app;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(self.width, 400.0));
        let out = headless_frame(&self.ctx, Some(screen), Some(self.seconds), events, |ui| {
            let ctx = ui.ctx().clone();
            app.handle_keyboard_shortcuts(&ctx);
            // The row is drawn inside the page scroller, which reads
            // the focused widget back to bring it into view — and that
            // read is what takes the focus off a menu entry the
            // opening click landed outside of.
            egui::ScrollArea::vertical().show(ui, |ui| {
                let node = app.recording(ui);
                let area = ui.available_rect_before_wrap();
                crate::layout::show(app, ui, area, "test", &node);
                crate::a11y::scroll_to_focus(ui);
            });
            let ctx = ui.ctx().clone();
            app.show_discard_confirmation(&ctx);
        });
        if out.platform_output.accesskit_update.is_some() {
            (self.tree, self.focus) = a11y(&out);
        }
    }

    /// Move, press and release on successive frames, as a mouse does.
    fn click(&mut self, pos: Pos2) {
        let [moved, pressed, released] = click_frames(pos, egui::PointerButton::Primary);
        self.frame(1.0, moved);
        self.frame(1.0, pressed);
        self.frame(0.1, released);
        self.frame(1.0, vec![]);
    }

    /// A key pressed and released within one frame, then a settling frame.
    fn key(&mut self, key: Key) {
        self.frame(1.0, key_tap(key));
        self.frame(1.0, vec![]);
    }

    /// Where the widget AccessKit labels `label` was drawn last frame.
    fn node_rect(&self, label: &str) -> Rect {
        node_rect(&self.tree, |n| n.label() == Some(label))
            .unwrap_or_else(|| panic!("no {label:?} widget in the row"))
    }

    /// Whether a widget AccessKit labels `label` was drawn last frame.
    fn shows_widget(&self, label: &str) -> bool {
        self.tree.iter().any(|(_, n)| n.label() == Some(label))
    }

    /// Whether a label reading `text` was drawn last frame.
    fn shows_text(&self, text: &str) -> bool {
        self.tree.iter().any(|(_, n)| n.value() == Some(text))
    }

    /// Where the widget holding the keyboard focus was drawn last frame.
    ///
    /// The tree's root carries no bounds, and that is what an unfocused
    /// frame names, so nothing focused reads as `None`.
    fn focused_rect(&self) -> Option<Rect> {
        focused_rect(&self.tree, self.focus)
    }
}

/// The menu's keyboard contract — the readout lists' — end to end:
/// focus lands on CSV… as the arrow opens it, Down walks it through
/// JSON… to Replay…, and Esc closes the menu with the focus back on the
/// arrow.
#[test]
fn the_export_menu_is_keyboard_reachable() {
    let mut run = MenuRun::new();
    run.frame(1.0, vec![]);
    run.frame(1.0, vec![]);
    let arrow = run.node_rect("Export file type");

    run.click(arrow.center());
    let csv = run.focused_rect().expect("the first entry takes the focus");
    assert!(csv.top() >= arrow.bottom(), "focus is in the menu: {csv:?}");

    let mut above = csv;
    for entry in ["JSON\u{2026}", "Replay\u{2026}"] {
        run.key(Key::ArrowDown);
        let focused = run
            .focused_rect()
            .expect("Down keeps the focus in the menu");
        assert!(focused.top() >= above.bottom(), "Down moved to {entry}");
        above = focused;
    }
    // And back up the way it came.
    run.key(Key::ArrowUp);
    let back_up = run.focused_rect().expect("Up keeps the focus in the menu");
    assert!(back_up.bottom() <= above.top(), "Up moved to JSON\u{2026}");

    run.key(Key::Escape);
    let back = run.focused_rect().expect("Esc leaves the focus somewhere");
    assert!(
        (back.center() - arrow.center()).length() < 1.0,
        "Esc returned the focus to the arrow, not {back:?}"
    );
    assert!(!egui::Popup::is_any_open(&run.ctx), "Esc closed the menu");
}

/// Enter on the arrow opens the menu and lands on the first entry without
/// picking it: egui reads a pressed Enter on a focused button as a click,
/// and the entry takes the focus in that same frame.
#[test]
fn enter_opens_the_menu_without_picking_an_entry() {
    let mut run = MenuRun::new();
    run.frame(1.0, vec![]);
    run.frame(1.0, vec![]);
    let arrow = run.node_rect("Export file type");

    // Import…, Record, Mark, Export… and then the arrow.
    for _ in 0..5 {
        run.key(Key::Tab);
    }
    let focused = run.focused_rect().expect("Tab reached the arrow");
    assert!(
        (focused.center() - arrow.center()).length() < 1.0,
        "Tab stopped on the arrow, not {focused:?}"
    );

    run.key(Key::Enter);
    let csv = run.focused_rect().expect("the first entry takes the focus");
    assert!(csv.top() >= arrow.bottom(), "focus is in the menu: {csv:?}");
    // Picking CSV… on an empty buffer reports it; nothing was picked.
    assert!(
        run.app.toasts.is_empty(),
        "Enter did not pick the first entry"
    );
}

/// A click elsewhere closes the menu and keeps the focus it landed on, a
/// note's here, rather than give it back to the arrow.
#[test]
fn a_click_that_closes_the_export_menu_keeps_its_focus() {
    let mut run = run_with_markers(300, &[295], true);
    let arrow = run.node_rect("Export file type");
    let note = run.node_rect("Note for marker 1");
    run.click(arrow.center());
    assert!(egui::Popup::is_any_open(&run.ctx), "the menu opened");
    run.click(note.center());
    assert!(!egui::Popup::is_any_open(&run.ctx), "the click closed it");
    assert_eq!(focused_label(&run).as_deref(), Some("Note for marker 1"));
}

/// With no wire format to write, Replay… is disabled and Down stops at
/// JSON… rather than stranding the focus on an entry that cannot take it.
#[test]
fn down_skips_a_disabled_entry() {
    let mut run = MenuRun::new();
    // The mock's readings: there are samples, and none has a frame.
    run.app.capture.history_layout.device_id = None;
    run.app.capture.recording.push(
        &dmm_lib::measurement::Measurement::test_fixture(
            dmm_lib::measurement::MeasuredValue::Normal(1.0),
            "V",
            dmm_lib::flags::StatusFlags::default(),
        ),
        0,
    );
    run.frame(1.0, vec![]);
    run.frame(1.0, vec![]);
    let arrow = run.node_rect("Export file type");

    run.click(arrow.center());
    run.key(Key::ArrowDown);
    let json = run
        .focused_rect()
        .expect("Down keeps the focus in the menu");
    run.key(Key::ArrowDown);
    let after = run
        .focused_rect()
        .expect("Down keeps the focus in the menu");
    assert_eq!(after, json, "Down stayed on JSON…");
}

/// The marked-readings entries sit under Replay…, greyed out until a
/// marker is on what Export… saves; Down then reaches them.
#[test]
fn the_marked_readings_entries_need_a_marker() {
    let mut run = MenuRun::new();
    let reading = dmm_lib::measurement::Measurement::test_fixture(
        dmm_lib::measurement::MeasuredValue::Normal(1.0),
        "V",
        dmm_lib::flags::StatusFlags::default(),
    );
    let mut reading = reading;
    reading.raw_payload = vec![0x02];
    run.app.capture.recording.push(&reading, 0);
    run.frame(1.0, vec![]);
    run.frame(1.0, vec![]);
    let arrow = run.node_rect("Export file type");

    run.click(arrow.center());
    assert!(run.shows_widget("Marked readings, CSV\u{2026}"));
    assert!(run.shows_widget("Marked readings, JSON\u{2026}"));
    run.key(Key::ArrowDown);
    run.key(Key::ArrowDown);
    let replay = run.focused_rect().expect("Down reached Replay…");
    run.key(Key::ArrowDown);
    assert_eq!(
        run.focused_rect(),
        Some(replay),
        "greyed out, the marked entries are no stop"
    );
    run.key(Key::Escape);

    run.app
        .markers
        .add(
            reading.timestamp,
            std::time::SystemTime::now(),
            "1.0 V".into(),
        )
        .expect("a new marker");
    run.frame(1.0, vec![]);
    run.click(arrow.center());
    for _ in 0..3 {
        run.key(Key::ArrowDown);
    }
    let marked_csv = run
        .focused_rect()
        .expect("Down reached the marked CSV entry");
    assert!(
        marked_csv.top() >= replay.bottom(),
        "below Replay…: {marked_csv:?}"
    );
}

/// An empty buffer names no meter yet, which is no reason to call its
/// frames missing: Replay… stays enabled, and its click says there is
/// nothing to save.
#[test]
fn an_empty_buffer_leaves_replay_enabled() {
    let mut run = MenuRun::new();
    run.app.capture.history_layout.device_id = None;
    run.frame(1.0, vec![]);
    run.frame(1.0, vec![]);
    let arrow = run.node_rect("Export file type");

    run.click(arrow.center());
    run.key(Key::ArrowDown);
    let json = run
        .focused_rect()
        .expect("Down keeps the focus in the menu");
    run.key(Key::ArrowDown);
    let after = run
        .focused_rect()
        .expect("Down keeps the focus in the menu");
    assert_ne!(after, json, "Down moved on to Replay…");
    assert!(matches!(
        run.app.prepare_export(ExportFormat::Replay),
        Err(ExportError::NoReadings | ExportError::NotConnected)
    ));
}

/// The arrow draws from the bundled fonts, not as a box.
#[test]
fn the_menu_arrow_has_a_glyph() {
    crate::app::test_support::assert_glyphs_drawn(
        egui::FontId::proportional(14.0),
        &[EXPORT_MENU_ARROW],
    );
}

/// A 1.234 V reading, as the drain hands the buffer one.
fn reading() -> dmm_lib::measurement::Measurement {
    dmm_lib::measurement::Measurement::test_fixture(
        dmm_lib::measurement::MeasuredValue::Normal(1.234),
        "V",
        dmm_lib::flags::StatusFlags::default(),
    )
}

/// The line naming what Export… saves shows only while the graph's
/// samples are what it would save; a recording shows its count and log.
#[test]
fn the_hint_shows_only_while_export_saves_the_graph() {
    let mut run = MenuRun::new();
    run.frame(1.0, vec![]);
    assert!(
        !run.tree
            .iter()
            .any(|(_, n)| n.value().is_some_and(|v| v.starts_with("No recording"))),
        "nothing to save, nothing to say"
    );

    for _ in 0..3 {
        run.app.capture.recording.push(&reading(), 0);
    }
    run.frame(1.0, vec![]);
    let l10n = crate::l10n::english();
    assert!(
        run.shows_text(&history_hint(&l10n, 3)),
        "{:?}",
        history_hint(&l10n, 3)
    );
    assert!(
        !run.shows_text("3 samples"),
        "the history has no counter of its own"
    );

    run.app.toggle_recording();
    run.app.capture.recording.push(&reading(), 0);
    run.app.toggle_recording();
    run.frame(1.0, vec![]);
    assert!(!run.shows_text(&history_hint(&l10n, 1)));
    assert!(run.shows_text("1 sample"));
}

/// The Mark button is the `N` key for a finger: it marks the reading on
/// screen, and with no reading yet a click marks nothing and says so.
#[test]
fn the_mark_button_marks_the_reading_on_screen() {
    let mut run = MenuRun::new();
    run.frame(1.0, vec![]);
    let mark = run.node_rect("Mark").center();
    run.click(mark);
    assert!(run.app.markers.is_empty(), "no reading, nothing to mark");
    assert_eq!(
        run.app.toasts.latest().map(|t| t.message.as_str()),
        Some("No reading to mark yet")
    );

    run.app
        .deliver(crate::app::connection::DmmMessage::Measurement(reading()));
    run.frame(1.0, vec![]);
    let mark = run.node_rect("Mark").center();
    run.click(mark);
    assert_eq!(run.app.markers.iter().count(), 1);
}

#[test]
fn the_hint_counts_one_sample_as_one() {
    let l10n = crate::l10n::english();
    assert_eq!(
        history_hint(&l10n, 1),
        "No recording. \"Export\u{2026}\" saves 1 sample from the graph. \
         \"Record\" captures across mode changes."
    );
    assert!(
        history_hint(&l10n, 1234)
            .starts_with("No recording. \"Export\u{2026}\" saves 1234 samples from"),
        "{}",
        history_hint(&l10n, 1234)
    );
}

/// The hover text names what the buttons save.
#[test]
fn the_export_tooltips_follow_the_buffer() {
    let ctx = crate::app::styled_context();
    let l10n = crate::l10n::english();
    let (label, arrow) =
        export_tooltips(&Keymap::defaults(false), &l10n, &ctx, BufferRole::History);
    assert!(label.contains("from the graph") && arrow.contains("from the graph"));
    let (label, arrow) =
        export_tooltips(&Keymap::defaults(false), &l10n, &ctx, BufferRole::Recording);
    assert!(label.contains("the recording") && arrow.contains("the recording"));
}

/// A stopped recording of `samples` readings, drawn once.
fn run_with_stopped_recording(samples: usize) -> MenuRun {
    let mut run = MenuRun::new();
    run.app.toggle_recording();
    for _ in 0..samples {
        run.app.capture.recording.push(&reading(), 0);
    }
    run.app.toggle_recording();
    run.frame(1.0, vec![]);
    run.frame(1.0, vec![]);
    run
}

/// A pass in which the window is asked to close, as eframe runs one for
/// a minimized or covered window: `App::logic` alone. What it asked of
/// the window.
fn close_frame(run: &mut MenuRun) -> Vec<egui::ViewportCommand> {
    let mut raw = egui::RawInput::default();
    raw.viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .events
        .push(egui::ViewportEvent::Close);
    let app = &mut run.app;
    let mut frame = eframe::Frame::_new_kittest();
    let out = run
        .ctx
        .run_logic(&raw, |ctx| eframe::App::logic(app, ctx, &mut frame));
    out.viewport_commands
        .get(&egui::ViewportId::ROOT)
        .cloned()
        .unwrap_or_default()
}

/// Closing the window with an unexported recording is held, the window
/// brought forward and the prompt shown; a close asked again is held too.
/// Cancel keeps the window; Discard and quit lets the next close through,
/// once.
#[test]
fn closing_with_an_unexported_recording_asks_first() {
    let mut run = run_with_stopped_recording(3);
    let held = close_frame(&mut run);
    assert!(
        held.contains(&egui::ViewportCommand::CancelClose),
        "{held:?}"
    );
    assert!(
        held.contains(&egui::ViewportCommand::Minimized(false)),
        "{held:?}"
    );
    // The modal is laid out on its first frame and shown on the next.
    run.frame(0.1, vec![]);
    run.frame(0.1, vec![]);
    assert!(run.shows_widget("Discard and quit"));
    assert!(close_frame(&mut run).contains(&egui::ViewportCommand::CancelClose));

    run.frame(0.1, vec![]);
    run.click(run.node_rect("Cancel").center());
    assert_eq!(run.app.recording_panel.pending_discard, None);

    assert!(close_frame(&mut run).contains(&egui::ViewportCommand::CancelClose));
    run.frame(0.1, vec![]);
    run.frame(0.1, vec![]);
    run.click(run.node_rect("Discard and quit").center());
    assert!(run.app.recording_panel.quitting);
    assert!(
        !close_frame(&mut run).contains(&egui::ViewportCommand::CancelClose),
        "the close it asked for goes through"
    );
    assert!(!run.app.recording_panel.quitting, "once");
}

/// A close while another prompt is up is held and leaves that prompt to
/// be answered: a picked file still waits to be imported.
#[test]
fn a_close_over_another_prompt_keeps_it() {
    let mut run = run_with_stopped_recording(3);
    run.app.toggle_recording();
    assert_eq!(
        run.app.recording_panel.pending_discard,
        Some(DiscardFor::Record)
    );
    assert!(close_frame(&mut run).contains(&egui::ViewportCommand::CancelClose));
    assert_eq!(
        run.app.recording_panel.pending_discard,
        Some(DiscardFor::Record)
    );
}

/// The go-ahead lasts one pass: a close the system never delivered
/// leaves the next one asked about.
#[test]
fn a_quit_whose_close_never_came_asks_again() {
    let mut run = run_with_stopped_recording(3);
    close_frame(&mut run);
    run.frame(0.1, vec![]);
    run.frame(0.1, vec![]);
    run.click(run.node_rect("Discard and quit").center());
    let app = &mut run.app;
    let mut frame = eframe::Frame::_new_kittest();
    let _ = run.ctx.run_logic(&egui::RawInput::default(), |ctx| {
        eframe::App::logic(app, ctx, &mut frame)
    });
    run.app.capture.recording.push(&reading(), 0);
    assert!(close_frame(&mut run).contains(&egui::ViewportCommand::CancelClose));
}

/// An export landing while the quit prompt is up leaves nothing to lose:
/// the prompt goes, and the window stays until closed again.
#[test]
fn an_export_under_the_quit_prompt_does_not_quit() {
    let mut run = run_with_stopped_recording(3);
    close_frame(&mut run);
    let recording = &mut run.app.capture.recording;
    recording.mark_exported(recording.epoch(), 3, Default::default());
    run.frame(0.1, vec![]);
    assert_eq!(run.app.recording_panel.pending_discard, None);
    assert!(!run.app.recording_panel.quitting);
}

/// With nothing a file doesn't hold, the window closes unasked.
#[test]
fn closing_with_everything_exported_asks_nothing() {
    let mut run = MenuRun::new();
    run.app.capture.recording.push(&reading(), 0);
    run.frame(1.0, vec![]);
    assert!(
        close_frame(&mut run).is_empty(),
        "the graph's history is not asked about"
    );
    assert_eq!(run.app.recording_panel.pending_discard, None);
}

/// Discard is offered only for a recording that has stopped and holds
/// something: the history is the graph's, and a running recording is
/// stopped first.
#[test]
fn discard_shows_only_for_a_stopped_recording() {
    let mut run = MenuRun::new();
    run.app.capture.recording.push(&reading(), 0);
    run.frame(1.0, vec![]);
    assert!(!run.shows_widget("Discard"), "not for the history");

    run.app.toggle_recording();
    run.app.capture.recording.push(&reading(), 0);
    run.frame(1.0, vec![]);
    assert!(!run.shows_widget("Discard"), "not while recording");

    run.app.toggle_recording();
    run.frame(1.0, vec![]);
    assert!(run.shows_widget("Discard"));
}

/// Discarding samples that reached no file and have left the graph asks
/// first, as Record does; Cancel keeps them.
#[test]
fn discarding_an_unexported_recording_asks_first() {
    let mut run = run_with_stopped_recording(2);
    // Cleared since, so the graph no longer holds them.
    run.app.clear_session();
    run.click(run.node_rect("Discard").center());
    assert!(
        run.shows_text("Discarding the recording will lose 2 samples that have left the graph."),
        "the prompt says what is lost"
    );
    run.click(run.node_rect("Cancel").center());
    assert!(!run.shows_widget("Discard recording"), "the prompt closed");
    assert_eq!(
        run.app.capture.recording.recording_samples().len(),
        2,
        "Cancel keeps them"
    );

    run.click(run.node_rect("Discard").center());
    run.click(run.node_rect("Discard recording").center());
    assert_eq!(run.app.capture.recording.role(), BufferRole::History);
    assert_eq!(run.app.capture.recording.export_samples().len(), 0);
    assert_eq!(
        run.app.toasts.latest().map(|t| t.message.as_str()),
        Some("Recording discarded")
    );
    assert!(!run.shows_widget("Discard"), "nothing left to discard");
}

/// A recording the graph still holds goes without a prompt: Export…
/// saves its samples as the graph's, and the toast says so.
#[test]
fn discarding_a_recording_the_graph_holds_does_not_ask() {
    let mut run = run_with_stopped_recording(2);
    run.click(run.node_rect("Discard").center());
    assert!(!run.shows_widget("Discard recording"), "no prompt");
    assert_eq!(run.app.capture.recording.role(), BufferRole::History);
    assert_eq!(run.app.capture.recording.export_samples().len(), 2);
    assert_eq!(
        run.app.toasts.latest().map(|t| t.message.as_str()),
        Some("Recording discarded. \"Export\u{2026}\" saves the graph's 2 samples.")
    );
}

/// A file of the marked readings landing while the prompt is up answers
/// it when only markers were at risk; with samples no file holds, the
/// prompt stays and asks about those alone.
#[test]
fn a_marked_export_answers_the_prompt_for_the_markers() {
    for samples_saved in [true, false] {
        let mut run = run_with_stopped_recording(2);
        let epoch = run.app.capture.recording.epoch();
        if samples_saved {
            let recording = &mut run.app.capture.recording;
            recording.mark_exported(epoch, 2, Default::default());
        }
        mark_newest(&mut run);
        run.app.clear_session();
        run.click(run.node_rect("Discard").center());
        assert!(run.shows_widget("Discard recording"), "no prompt");

        let marked = run.app.capture.recording.marked(run.app.markers.iter());
        let keys = Recording::marker_keys(&marked);
        let recording = &mut run.app.capture.recording;
        recording.mark_markers_exported(epoch, keys);
        run.frame(0.1, vec![]);
        if samples_saved {
            assert_eq!(run.app.recording_panel.pending_discard, None);
        } else {
            assert!(run.shows_text(
                "Discarding the recording will lose 2 samples that have left the graph."
            ));
        }
    }
}

/// An entry of the menu names the key its export was given, after what
/// it saves, and an entry with none names none.
#[test]
fn the_export_menu_names_the_keys() {
    let mut run = MenuRun::new();
    run.app.settings.keybindings = [("export_json".to_owned(), vec!["Ctrl+J".to_owned()])].into();
    run.frame(1.0, vec![]);
    run.frame(1.0, vec![]);
    run.click(run.node_rect("Export file type").center());
    let hover = |label: &str| {
        run.tree
            .iter()
            .find(|(_, n)| n.label() == Some(label))
            .and_then(|(_, n)| n.description())
            .unwrap_or_else(|| panic!("{label} has no hover"))
    };
    assert_eq!(hover("CSV\u{2026}"), "One row per reading (Ctrl+E)");
    assert!(hover("JSON\u{2026}").ends_with("prints (Ctrl+J)"));
    assert_eq!(
        hover("Replay\u{2026}"),
        "A file dmm-gui --replay plays back as the meter"
    );
}

/// A recording already saved goes without a prompt, whatever the graph
/// holds.
#[test]
fn discarding_an_exported_recording_does_not_ask() {
    let mut run = run_with_stopped_recording(2);
    run.app.clear_session();
    let epoch = run.app.capture.recording.epoch();
    run.app
        .capture
        .recording
        .mark_exported(epoch, 2, Default::default());
    run.click(run.node_rect("Discard").center());
    assert!(!run.shows_widget("Discard recording"), "no prompt");
    assert_eq!(run.app.capture.recording.role(), BufferRole::History);
}

/// Mark the newest buffered sample, as `N` does with it on screen.
fn mark_newest(run: &mut MenuRun) {
    run.app.last_measurement = run
        .app
        .capture
        .recording
        .export_samples()
        .last()
        .map(|s| s.measurement.clone());
    run.app.add_marker(false);
    run.frame(1.0, vec![]);
}

/// A saved recording whose markers changed since, on readings that have
/// left the graph, still asks, and says the markers are what it would
/// lose.
#[test]
fn discarding_unsaved_markers_asks_first() {
    let mut run = run_with_stopped_recording(2);
    let epoch = run.app.capture.recording.epoch();
    run.app
        .capture
        .recording
        .mark_exported(epoch, 2, Default::default());
    mark_newest(&mut run);
    run.app.clear_session();
    run.click(run.node_rect("Discard").center());
    assert!(run.shows_text("Discard unexported markers?"));
    assert!(run.shows_text(
        "Discarding the recording will lose unsaved changes to 1 marker on readings that \
         have left the graph."
    ));
    run.click(run.node_rect("Discard recording").center());
    assert_eq!(run.app.capture.recording.role(), BufferRole::History);
}

/// The × at the end of a marker's row deletes that marker.
#[test]
fn the_cross_deletes_a_marker() {
    let mut run = run_with_stopped_recording(1);
    mark_newest(&mut run);
    assert!(run.shows_widget("Note for marker 1"));
    run.click(run.node_rect("Delete marker 1").center());
    assert!(run.app.markers.is_empty());
    assert!(!run.shows_widget("Note for marker 1"));
}

#[test]
fn the_prompt_names_samples_and_markers_together() {
    let l10n = crate::l10n::english();
    assert_eq!(
        discard_prompt(&l10n, DiscardFor::Record, 94, 2),
        (
            "Discard unexported samples?".to_string(),
            "Starting a new recording will discard 94 unexported samples and unsaved \
             changes to 2 markers. Markers stay on the graph while it holds their readings."
                .to_string()
        )
    );
    assert_eq!(
        discard_prompt(&l10n, DiscardFor::Discard, 94, 2).1,
        "Discarding the recording will lose 94 samples that have left the graph, and \
         unsaved changes to 2 markers on them."
    );
}

/// The prompt's text as it was worded before it moved to Fluent: what the
/// English messages are checked against.
fn discard_prompt_before(
    action: DiscardFor,
    samples: usize,
    markers: usize,
) -> (&'static str, String) {
    let changes = format!(
        "unsaved changes to {markers} {}",
        if markers == 1 { "marker" } else { "markers" }
    );
    let samples_noun = noun(samples);
    let text = match action {
        DiscardFor::Record => {
            let lost = match (samples, markers) {
                (0, _) => changes,
                (n, 0) => format!("{n} unexported {samples_noun}"),
                (n, _) => format!("{n} unexported {samples_noun} and {changes}"),
            };
            // Only the recording goes: its markers stay while the graph
            // holds their readings, and Export… saves them once it is
            // discarded.
            let stay = if markers > 0 {
                " Markers stay on the graph while it holds their readings."
            } else {
                ""
            };
            format!("Starting a new recording will discard {lost}.{stay}")
        }
        DiscardFor::Import => {
            let lost = match (samples, markers) {
                (0, _) => changes,
                (n, 0) => format!("{n} unexported {samples_noun}"),
                (n, _) => format!("{n} unexported {samples_noun} and {changes}"),
            };
            format!("Importing replaces this session and will discard {lost}.")
        }
        DiscardFor::Connect => {
            let lost = match (samples, markers) {
                (0, _) => changes,
                (n, 0) => format!("{n} unexported {samples_noun}"),
                (n, _) => format!("{n} unexported {samples_noun} and {changes}"),
            };
            format!("Connecting ends the imported session and will discard {lost}.")
        }
        DiscardFor::Quit => {
            let lost = match (samples, markers) {
                (0, _) => changes,
                (n, 0) => format!("{n} unexported {samples_noun}"),
                (n, _) => format!("{n} unexported {samples_noun} and {changes}"),
            };
            format!("Quitting will discard {lost}.")
        }
        DiscardFor::Discard => {
            let lost = match (samples, markers) {
                (0, _) => format!("{changes} on readings that have left the graph"),
                (n, 0) => format!("{n} {samples_noun} that have left the graph"),
                (n, _) => {
                    format!("{n} {samples_noun} that have left the graph, and {changes} on them")
                }
            };
            format!("Discarding the recording will lose {lost}.")
        }
    };
    let heading = if samples == 0 {
        "Discard unexported markers?"
    } else {
        "Discard unexported samples?"
    };
    (heading, text)
}

fn noun(n: usize) -> &'static str {
    if n == 1 { "sample" } else { "samples" }
}

/// Every variant of the prompt reads in English as it did when the code
/// glued it together, but for one sample in the Discard prompt, which
/// now "has" left the graph, with markers "on it".
#[test]
fn every_prompt_reads_as_before() {
    let l10n = crate::l10n::english();
    for action in [
        DiscardFor::Record,
        DiscardFor::Discard,
        DiscardFor::Import,
        DiscardFor::Connect,
        DiscardFor::Quit,
    ] {
        for samples in [0, 1, 2, 94] {
            for markers in [0, 1, 2, 7] {
                if (samples, markers) == (0, 0) {
                    continue;
                }
                let (heading, text) = discard_prompt_before(action, samples, markers);
                let text = if samples == 1 {
                    text.replace("1 sample that have", "1 sample that has")
                        .replace(" on them.", " on it.")
                } else {
                    text
                };
                assert_eq!(
                    discard_prompt(&l10n, action, samples, markers),
                    (heading.to_string(), text),
                    "{action:?}, {samples} samples, {markers} markers"
                );
            }
        }
    }
}

/// Three minutes of readings a second apart, on the graph and in the
/// buffer — a recording with `record` — and a marker on the one at
/// `marked` seconds, out of the default one-minute window.
fn run_with_a_marker_at(marked: u64, record: bool) -> MenuRun {
    run_with_markers(181, &[marked], record)
}

/// `count` readings a second apart, on the graph and in the buffer — a
/// recording with `record` — with a marker on those at `marked` seconds.
fn run_with_markers(count: u64, marked: &[u64], record: bool) -> MenuRun {
    let mut run = MenuRun::new();
    if record {
        run.app.toggle_recording();
    }
    let t0 = Instant::now();
    for i in 0..count {
        push_reading(&mut run, t0 + std::time::Duration::from_secs(i));
        if marked.contains(&i) {
            run.app.add_marker(false);
        }
    }
    run.frame(1.0, vec![]);
    run.frame(1.0, vec![]);
    run
}

/// A reading taken at `at`, on the graph, in the buffer and on screen.
fn push_reading(run: &mut MenuRun, at: Instant) {
    let mut m = reading();
    m.timestamp = at;
    m.wall_time = run.app.clock.wall_time_for(at);
    run.app.graph.push(1.234, m.timestamp, "DC V", "V", None);
    run.app.capture.recording.push(&m, 0);
    run.app.last_measurement = Some(m);
}

/// Whether the log drew the row of the sample taken at `at`.
fn shows_sample(run: &MenuRun, at: Instant) -> bool {
    let sample = run
        .app
        .capture
        .recording
        .sample_at(at)
        .expect("a buffered sample");
    let time = dmm_shared::wall_time::local(sample.wall_time)
        .strftime("%H:%M:%S%.3f")
        .to_string();
    run.tree
        .iter()
        .any(|(_, n)| n.value().is_some_and(|v| v.starts_with(&time)))
}

/// The label of the widget holding the keyboard focus.
fn focused_label(run: &MenuRun) -> Option<String> {
    let focus = run.focus?;
    run.tree
        .iter()
        .find(|(id, _)| *id == focus)
        .and_then(|(_, n)| n.label().map(str::to_string))
}

/// The log holds the whole recording, not only its last rows: Tab
/// reaches a marker far above the ones in view and brings it, with the
/// samples around it, into view.
#[test]
fn tab_reaches_a_marker_at_the_start_of_a_long_recording() {
    let mut run = run_with_markers(2_000, &[10], true);
    let t0 = run
        .app
        .capture
        .recording
        .recording_samples()
        .next()
        .expect("samples")
        .measurement
        .timestamp;
    let at = |i: u64| t0 + std::time::Duration::from_secs(i);
    assert!(shows_sample(&run, at(1_999)), "following the newest row");
    assert!(!shows_sample(&run, at(9)), "the start is out of view");
    for _ in 0..10 {
        if focused_label(&run).as_deref() == Some("Show marker 1 on the graph") {
            break;
        }
        run.key(Key::Tab);
    }
    assert_eq!(
        focused_label(&run).as_deref(),
        Some("Show marker 1 on the graph")
    );
    run.frame(1.0, vec![]);
    run.frame(1.0, vec![]);
    assert!(shows_sample(&run, at(9)), "the rows around it are drawn");
    let tag = run.node_rect("Show marker 1 on the graph");
    assert!(
        tag.top() >= 0.0 && tag.bottom() <= 400.0,
        "in view: {tag:?}"
    );
}

/// Readings that arrive together are all drawn in the frame they arrive
/// in, while the log follows its newest row — and so are the rows on
/// screen, which that frame still shows before it moves down to them.
#[test]
fn the_newest_rows_are_drawn_as_they_arrive() {
    let mut run = run_with_markers(300, &[], true);
    let times: Vec<Instant> = run
        .app
        .capture
        .recording
        .recording_samples()
        .map(|s| s.measurement.timestamp)
        .collect();
    let on_screen: Vec<Instant> = times
        .iter()
        .copied()
        .filter(|&at| shows_sample(&run, at))
        .collect();
    let last = *times.last().expect("samples");
    let new: Vec<Instant> = (1..=3)
        .map(|i| last + std::time::Duration::from_secs(i))
        .collect();
    for &at in &new {
        push_reading(&mut run, at);
    }
    run.frame(1.0, vec![]);
    for at in new {
        assert!(shows_sample(&run, at));
    }
    // The first is the row of margin above the view.
    for &at in &on_screen[1..] {
        assert!(shows_sample(&run, at), "a row on screen went blank");
    }
}

/// Readings that came in while the log wasn't drawn — big meter mode, or
/// the panel off — cost the frame it comes back in a screenful of rows,
/// not one row each.
#[test]
fn readings_that_arrive_unseen_cost_a_screenful() {
    let mut run = run_with_markers(300, &[], true);
    let last = run
        .app
        .capture
        .recording
        .recording_samples()
        .last()
        .expect("samples");
    let last = last.measurement.timestamp;
    for i in 1..=2_000 {
        push_reading(&mut run, last + std::time::Duration::from_secs(i));
    }
    run.frame(1.0, vec![]);
    let rows = run
        .tree
        .iter()
        .filter(|(_, n)| n.value().is_some_and(|v| v.contains(" V")))
        .count();
    assert!(rows < 100, "{rows} rows drawn");
    let newest = run
        .app
        .capture
        .recording
        .recording_samples()
        .last()
        .expect("samples");
    assert!(shows_sample(&run, newest.measurement.timestamp));
}

/// A marker's × keeps the focus while the log scrolls under it: its row
/// keeps its id whichever rows are drawn before it.
#[test]
fn a_focused_cross_keeps_the_focus_as_the_log_scrolls() {
    let mut run = run_with_markers(300, &[290], true);
    for _ in 0..12 {
        if focused_label(&run).as_deref() == Some("Delete marker 1") {
            break;
        }
        run.key(Key::Tab);
    }
    assert_eq!(focused_label(&run).as_deref(), Some("Delete marker 1"));
    let over_log = run.node_rect("Note for marker 1").center();
    for delta in [-4.0, 4.0] {
        for _ in 0..30 {
            let wheel = egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, delta),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: Modifiers::NONE,
            };
            run.frame(0.1, vec![egui::Event::PointerMoved(over_log), wheel]);
        }
        assert_eq!(focused_label(&run).as_deref(), Some("Delete marker 1"));
    }
}

/// A marked row is as tall as any other: its number, note and × are sized
/// to the log's line, so the rows keep one pitch.
#[test]
fn a_marked_row_keeps_the_log_line_pitch() {
    let run = run_with_a_marker_at(178, true);
    let mut tops: Vec<f32> = run
        .tree
        .iter()
        .filter(|(_, n)| n.value().is_some_and(|v| v.contains(" V")))
        .filter_map(|(_, n)| n.bounds())
        .map(|b| to_rect(b).top())
        .collect();
    tops.sort_by(f32::total_cmp);
    tops.dedup();
    assert!(tops.len() > 5, "the log shows rows: {tops:?}");
    let pitch = tops[1] - tops[0];
    for pair in tops.windows(2) {
        assert!(
            (pair[1] - pair[0] - pitch).abs() < 0.5,
            "rows {pitch} apart, not {}: {tops:?}",
            pair[1] - pair[0]
        );
    }
}

/// In a log too narrow for a reading's line, the line is cut short
/// rather than wrapped into the row below.
#[test]
fn a_narrow_log_keeps_one_line_per_row() {
    let mut run = MenuRun::new();
    run.app.toggle_recording();
    let t0 = Instant::now();
    for i in 0..50 {
        let mut m = reading();
        m.timestamp = t0 + std::time::Duration::from_secs(i);
        m.wall_time = run.app.clock.wall_time_for(m.timestamp);
        // Sub-values long enough to need three lines at this width.
        m.aux_values = ["Max", "Min", "Average", "Peak Max", "Peak Min"]
            .into_iter()
            .map(|label| dmm_lib::measurement::AuxValue {
                label: label.into(),
                value: dmm_lib::measurement::MeasuredValue::Normal(1.234),
                unit: "".into(),
                display_raw: Some("1.234".into()),
                elapsed_secs: None,
            })
            .collect();
        run.app.capture.recording.push(&m, 0);
    }
    run.width = 300.0;
    run.frame(1.0, vec![]);
    run.frame(1.0, vec![]);
    let mut rows: Vec<Rect> = run
        .tree
        .iter()
        .filter(|(_, n)| n.value().is_some_and(|v| v.contains(':')))
        .filter_map(|(_, n)| n.bounds())
        .map(to_rect)
        .collect();
    rows.sort_by(|a, b| a.top().total_cmp(&b.top()));
    // A label and its text run share a rect.
    rows.dedup();
    assert!(rows.len() > 3, "{rows:?}");
    for pair in rows.windows(2) {
        assert!(pair[0].bottom() <= pair[1].top(), "rows overlap: {pair:?}");
    }
}

/// The marker column lines up on every row: a marker placed before
/// Record, whose row says so, and one on a recorded sample.
#[test]
fn the_marker_column_lines_up() {
    let mut run = MenuRun::new();
    let t0 = Instant::now();
    let mark = |run: &mut MenuRun, i: u64| {
        let mut m = reading();
        m.timestamp = t0 + std::time::Duration::from_secs(i);
        m.wall_time = run.app.clock.wall_time_for(m.timestamp);
        run.app.graph.push(1.234, m.timestamp, "DC V", "V", None);
        run.app.capture.recording.push(&m, 0);
        if i % 4 == 2 {
            run.app.last_measurement = Some(m);
            run.app.add_marker(false);
        }
    };
    for i in 0..4 {
        mark(&mut run, i);
    }
    run.app.toggle_recording();
    for i in 4..8 {
        mark(&mut run, i);
    }
    run.frame(1.0, vec![]);
    run.frame(1.0, vec![]);
    for what in ["Note for marker {}", "Delete marker {}"] {
        let [before, recorded] = [1, 2].map(|n| run.node_rect(&what.replace("{}", &n.to_string())));
        assert!(
            (before.left() - recorded.left()).abs() < 0.5,
            "{what}: {before:?} and {recorded:?}"
        );
    }
    assert!(run.shows_text("not in the recording"), "marker 1 says so");
    // And the × stays clear of the floating scroll bar at the right.
    let bar = egui::Style::default().spacing.scroll.bar_width;
    let cross = run.node_rect("Delete marker 1");
    assert!(cross.right() + bar <= 800.0, "{cross:?}");
}

/// In a narrow log a marker's row is two lines, whatever it says of its
/// reading: the reading with its tag beside it, then the controls, none
/// of them reaching into the row below.
#[test]
fn a_narrow_marker_row_keeps_its_tag_on_the_reading_line() {
    let mut run = MenuRun::new();
    let t0 = Instant::now();
    // Two markers before Record, whose rows say so.
    for i in 0..4 {
        let mut m = reading();
        m.timestamp = t0 + std::time::Duration::from_secs(i);
        m.wall_time = run.app.clock.wall_time_for(m.timestamp);
        run.app.graph.push(1.234, m.timestamp, "DC V", "V", None);
        run.app.last_measurement = Some(m);
        if i % 2 == 1 {
            run.app.add_marker(false);
        }
    }
    run.app.toggle_recording();
    run.width = 400.0;
    run.frame(1.0, vec![]);
    run.frame(1.0, vec![]);

    let rects = |pred: &dyn Fn(&egui::accesskit::Node) -> bool| -> Vec<Rect> {
        let mut rects: Vec<Rect> = run
            .tree
            .iter()
            .filter(|(_, n)| pred(n))
            .filter_map(|(_, n)| n.bounds())
            .map(to_rect)
            .collect();
        rects.sort_by(|a, b| a.top().total_cmp(&b.top()));
        // A label and its text run share a line.
        rects.dedup_by(|a, b| a.top() == b.top());
        rects
    };
    let readings = rects(&|n| n.value().is_some_and(|v| v.contains(':')));
    let tags = rects(&|n| n.value() == Some("not in the recording"));
    let notes = [1, 2].map(|n| run.node_rect(&format!("Note for marker {n}")));
    assert_eq!(
        (readings.len(), tags.len()),
        (2, 2),
        "{readings:?} {tags:?}"
    );
    for i in 0..2 {
        assert!(
            readings[i].y_range().contains(tags[i].center().y),
            "the tag beside its reading: {:?} and {:?}",
            readings[i],
            tags[i]
        );
        assert!(
            readings[i].bottom() <= notes[i].top(),
            "the controls under the reading: {:?} and {:?}",
            readings[i],
            notes[i]
        );
    }
    assert!(
        notes[0].bottom() <= readings[1].top(),
        "the first row clear of the second: {:?} and {:?}",
        notes[0],
        readings[1]
    );
}

/// Where the log drew the row of the sample taken at `at`.
fn sample_rect(run: &MenuRun, at: Instant) -> Rect {
    let sample = run
        .app
        .capture
        .recording
        .sample_at(at)
        .expect("a buffered sample");
    let time = dmm_shared::wall_time::local(sample.wall_time)
        .strftime("%H:%M:%S%.3f")
        .to_string();
    node_rect(&run.tree, |n| {
        n.value().is_some_and(|v| v.starts_with(&time))
    })
    .expect("the row is drawn")
}

/// Hovering a sample's row offers a marker; clicking it marks that
/// sample and puts the cursor in its note.
#[test]
fn a_hovered_row_offers_a_marker() {
    let mut run = run_with_markers(300, &[], true);
    let sample = run
        .app
        .capture
        .recording
        .recording_samples()
        .nth(295)
        .expect("samples");
    let at = sample.measurement.timestamp;
    let time = dmm_shared::wall_time::local(sample.wall_time)
        .strftime("%H:%M:%S%.3f")
        .to_string();
    let add = format!("Add a marker at {time}");
    assert!(!run.shows_widget(&add), "only on a hovered row");
    let row = sample_rect(&run, at);
    run.frame(1.0, vec![egui::Event::PointerMoved(row.center())]);
    run.frame(1.0, vec![egui::Event::PointerMoved(row.center())]);
    let plus = run.node_rect(&add);
    run.click(plus.center());
    let marker = run.app.markers.iter().next().expect("a marker");
    assert_eq!(marker.at, at, "on the row clicked");
    assert_eq!(focused_label(&run).as_deref(), Some("Note for marker 1"));
}

/// A marked row has its marker's tag, and offers no other.
#[test]
fn a_marked_row_offers_no_marker() {
    let mut run = run_with_markers(300, &[295], true);
    let sample = run
        .app
        .capture
        .recording
        .recording_samples()
        .nth(295)
        .expect("samples");
    let (at, time) = (
        sample.measurement.timestamp,
        dmm_shared::wall_time::local(sample.wall_time)
            .strftime("%H:%M:%S%.3f")
            .to_string(),
    );
    let row = sample_rect(&run, at);
    run.frame(1.0, vec![egui::Event::PointerMoved(row.center())]);
    run.frame(1.0, vec![egui::Event::PointerMoved(row.center())]);
    assert!(!run.shows_widget(&format!("Add a marker at {time}")));
}

/// Sample `n` of `run`'s recording: when it was taken, and the name of
/// the tag that marks it.
fn row_at(run: &MenuRun, n: usize) -> (Instant, String) {
    let sample = run
        .app
        .capture
        .recording
        .recording_samples()
        .nth(n)
        .expect("samples");
    let time = dmm_shared::wall_time::local(sample.wall_time)
        .strftime("%H:%M:%S%.3f")
        .to_string();
    (
        sample.measurement.timestamp,
        format!("Add a marker at {time}"),
    )
}

/// A finger put down at `pos` and lifted, then a frame to settle.
fn tap(run: &mut MenuRun, pos: Pos2) {
    run.frame(0.05, finger_down(pos));
    run.frame(0.05, finger_up(pos));
    run.frame(0.05, vec![]);
}

/// A finger has no hover to bring a row's tag up: its tap selects the
/// row, which keeps the tag, and a second tap marks it and puts the
/// cursor in its note.
#[test]
fn a_tapped_row_keeps_its_tag_and_a_second_tap_marks_it() {
    let mut run = run_with_markers(300, &[], true);
    let (at, add) = row_at(&run, 295);
    let row = sample_rect(&run, at);
    tap(&mut run, row.center());
    assert!(
        run.shows_widget(&add),
        "the tag stays once the finger lifts"
    );
    assert!(run.app.markers.is_empty(), "the first tap only selects");
    let row = sample_rect(&run, at);
    tap(&mut run, row.center());
    let marker = run.app.markers.iter().next().expect("a marker");
    assert_eq!(marker.at, at, "on the row tapped");
    assert_eq!(focused_label(&run).as_deref(), Some("Note for marker 1"));
}

/// A mouse's click on a row's line is the text's: it selects nothing,
/// and the tag shows only under the pointer, as before.
#[test]
fn a_clicked_row_is_not_selected() {
    let mut run = run_with_markers(300, &[], true);
    let (at, add) = row_at(&run, 295);
    run.click(sample_rect(&run, at).center());
    assert!(run.shows_widget(&add), "under the pointer");
    run.frame(1.0, vec![egui::Event::PointerGone]);
    run.frame(1.0, vec![]);
    assert!(!run.shows_widget(&add), "gone with the pointer");
    assert!(run.app.markers.is_empty());
}

/// A long press on a row opens a menu above the finger whose entry marks
/// the row; a right-click opens it too, and Escape closes it, leaving
/// nothing selected.
#[test]
fn a_long_press_or_a_right_click_opens_a_row_menu() {
    let mut run = run_with_markers(300, &[], true);
    let (at, _) = row_at(&run, 295);
    let row = sample_rect(&run, at).center();
    run.frame(0.05, finger_down(row));
    for _ in 0..10 {
        run.frame(0.1, vec![]);
    }
    run.frame(0.05, finger_up(row));
    run.frame(0.05, vec![]);
    let time = row_at(&run, 295).1.replace("Add a marker at ", "");
    let mark = format!("Mark the reading at {time}");
    let entry = run.node_rect(&mark);
    assert!(entry.bottom() <= row.y, "above the finger");
    assert_eq!(focused_label(&run).as_deref(), Some(mark.as_str()));
    assert!(
        run.app.markers.is_empty(),
        "a long press only opens the menu"
    );
    tap(&mut run, entry.center());
    let marker = run.app.markers.iter().next().expect("a marker");
    assert_eq!(marker.at, at, "on the row pressed");

    let mut run = run_with_markers(300, &[], true);
    let (at, add) = row_at(&run, 295);
    let time = add.replace("Add a marker at ", "");
    let row = sample_rect(&run, at).center();
    let [moved, pressed, released] = click_frames(row, egui::PointerButton::Secondary);
    run.frame(1.0, moved);
    run.frame(1.0, pressed);
    run.frame(0.1, released);
    run.frame(1.0, vec![]);
    let mark = format!("Mark the reading at {time}");
    assert!(run.shows_widget(&mark), "open from a right-click");
    assert_eq!(focused_label(&run).as_deref(), Some(mark.as_str()));
    run.key(Key::Escape);
    assert!(!run.shows_widget(&mark), "closed by Escape");
    assert_eq!(run.app.marker_list.selected(), None);
    assert!(run.app.markers.is_empty());
}

/// A long press held on a row for its menu.
fn long_press(run: &mut MenuRun, pos: Pos2) {
    run.frame(0.05, finger_down(pos));
    for _ in 0..10 {
        run.frame(0.1, vec![]);
    }
    run.frame(0.05, finger_up(pos));
    run.frame(0.05, vec![]);
}

/// A tap on the row whose menu is open closes the menu, marking nothing.
#[test]
fn a_tap_on_a_menus_row_only_closes_it() {
    let mut run = run_with_markers(300, &[], true);
    let (at, add) = row_at(&run, 295);
    let mark = format!(
        "Mark the reading at {}",
        add.replace("Add a marker at ", "")
    );
    let row = sample_rect(&run, at).center();
    long_press(&mut run, row);
    assert!(run.shows_widget(&mark), "open");
    tap(&mut run, row);
    assert!(!run.shows_widget(&mark), "closed");
    assert!(run.app.markers.is_empty(), "nothing marked");
    assert_eq!(run.app.marker_list.selected(), None);
}

/// A second row's menu, opened while the first one's is, selects the
/// second row.
#[test]
fn a_second_rows_menu_selects_its_row() {
    let mut run = run_with_markers(300, &[], true);
    let (first, _) = row_at(&run, 290);
    let (second, _) = row_at(&run, 295);
    let right_click = |run: &mut MenuRun, pos| {
        let [moved, pressed, released] = click_frames(pos, egui::PointerButton::Secondary);
        run.frame(1.0, moved);
        run.frame(1.0, pressed);
        run.frame(0.1, released);
        run.frame(1.0, vec![]);
    };
    let pos = sample_rect(&run, first).center();
    right_click(&mut run, pos);
    assert_eq!(run.app.marker_list.selected(), Some(first));
    let pos = sample_rect(&run, second).center();
    right_click(&mut run, pos);
    assert_eq!(run.app.marker_list.selected(), Some(second));
}

/// A finger's drag of the log while it is on its way back to its newest
/// row, after a note, leaves it where the finger left it.
#[test]
fn a_drag_after_a_note_stays_where_it_was_dragged() {
    let mut run = run_with_markers(300, &[], true);
    let (at, _) = row_at(&run, 295);
    let row = sample_rect(&run, at);
    tap(&mut run, row.center());
    tap(&mut run, row.center());
    assert_eq!(focused_label(&run).as_deref(), Some("Note for marker 1"));
    let t0 = run
        .app
        .last_measurement
        .as_ref()
        .expect("a reading")
        .timestamp;
    for i in 1..=10 {
        push_reading(&mut run, t0 + std::time::Duration::from_secs(i));
        run.frame(0.1, vec![]);
    }
    // A reading every frame from here, as a phone draws one a reading:
    // the log stays short of its end, on its way back, as a finger
    // drags it down to earlier rows.
    let mut next = 11;
    let mut frame = |run: &mut MenuRun, events| {
        push_reading(run, t0 + std::time::Duration::from_secs(next));
        next += 1;
        run.frame(0.05, events);
    };
    frame(&mut run, key_tap(Key::Enter));
    let start = row.center();
    frame(&mut run, finger_down(start));
    for step in 1..=10 {
        let pos = start + vec2(0.0, 12.0 * step as f32);
        frame(
            &mut run,
            vec![
                egui::Event::Touch {
                    device_id: egui::TouchDeviceId(0),
                    id: egui::TouchId(0),
                    phase: egui::TouchPhase::Move,
                    pos,
                    force: None,
                },
                egui::Event::PointerMoved(pos),
            ],
        );
    }
    run.frame(0.05, finger_up(start + vec2(0.0, 120.0)));
    for _ in 0..20 {
        run.frame(0.05, vec![]);
    }
    assert!(!run.app.marker_list.following(), "where the finger left it");
}

/// A row tapped while a note is being written stays under the finger:
/// the log's return to its newest row, owed as the note ends, waits for
/// the selection's end.
#[test]
fn a_row_tapped_from_a_note_stays_put() {
    let mut run = run_with_markers(300, &[], true);
    let (at, _) = row_at(&run, 295);
    let row = sample_rect(&run, at);
    tap(&mut run, row.center());
    tap(&mut run, row.center());
    assert_eq!(focused_label(&run).as_deref(), Some("Note for marker 1"));
    let t0 = run
        .app
        .last_measurement
        .as_ref()
        .expect("a reading")
        .timestamp;
    let mut next = 0;
    let mut readings = |run: &mut MenuRun, count| {
        for _ in 0..count {
            next += 1;
            push_reading(run, t0 + std::time::Duration::from_secs(next));
            run.frame(0.1, vec![]);
        }
    };
    readings(&mut run, 5);
    let (other, _) = row_at(&run, 290);
    let pos = sample_rect(&run, other).center();
    tap(&mut run, pos);
    assert_eq!(run.app.marker_list.selected(), Some(other));
    readings(&mut run, 10);
    assert!(shows_sample(&run, other), "the selected row still in view");
    assert!(!run.app.marker_list.following(), "held");
    let elsewhere = Pos2::new(run.width - 4.0, 4.0);
    tap(&mut run, elsewhere);
    assert_eq!(run.app.marker_list.selected(), None, "ended by the tap");
    readings(&mut run, 3);
    assert!(run.app.marker_list.following(), "following again");
}

/// The log holds still under a selected row while readings arrive, and
/// follows the newest ones again once a tap elsewhere ends the selection.
#[test]
fn the_log_holds_still_under_a_selected_row() {
    let mut run = run_with_markers(300, &[], true);
    let (at, _) = row_at(&run, 295);
    assert!(run.app.marker_list.following(), "following before");
    let row = sample_rect(&run, at);
    tap(&mut run, row.center());
    let t0 = run
        .app
        .last_measurement
        .as_ref()
        .expect("a reading")
        .timestamp;
    for i in 1..=20 {
        push_reading(&mut run, t0 + std::time::Duration::from_secs(i));
        run.frame(0.1, vec![]);
    }
    assert!(!run.app.marker_list.following(), "held");
    assert!(
        run.shows_widget(&row_at(&run, 295).1),
        "the row still in view"
    );
    let elsewhere = Pos2::new(run.width - 4.0, 4.0);
    tap(&mut run, elsewhere);
    assert_eq!(run.app.marker_list.selected(), None, "ended by the tap");
    run.frame(0.1, vec![]);
    run.frame(0.1, vec![]);
    assert!(run.app.marker_list.following(), "following again");
}

/// A finger's press holds the log still: readings arriving while it is
/// down slide no other row under it, so the row selected is the one it
/// pressed, where it pressed it.
#[test]
fn a_pressed_row_stays_under_the_finger() {
    let mut run = run_with_markers(300, &[], true);
    let (at, _) = row_at(&run, 295);
    let row = sample_rect(&run, at);
    let t0 = run
        .app
        .last_measurement
        .as_ref()
        .expect("a reading")
        .timestamp;
    run.frame(0.05, finger_down(row.center()));
    for i in 1..=3 {
        push_reading(&mut run, t0 + std::time::Duration::from_secs(i));
        run.frame(0.05, vec![]);
    }
    run.frame(0.05, finger_up(row.center()));
    run.frame(0.05, vec![]);
    assert_eq!(run.app.marker_list.selected(), Some(at));
    assert_eq!(sample_rect(&run, at), row, "still under the finger");
}

/// A quick tap, down and up within one frame as a phone can report it,
/// holds the log where it was on screen: the row tapped stays under the
/// finger for the second tap, though the frame on screen had taken a
/// reading the log had yet to move on to.
#[test]
fn a_quick_tap_leaves_its_row_under_the_finger() {
    let mut run = run_with_markers(300, &[], true);
    let (at, _) = row_at(&run, 295);
    let t0 = run
        .app
        .last_measurement
        .as_ref()
        .expect("a reading")
        .timestamp;
    // The frame on screen as the finger lands took a reading: it was
    // drawn before the log moved on to its newest row.
    push_reading(&mut run, t0 + std::time::Duration::from_secs(1));
    run.frame(0.05, vec![]);
    let row = sample_rect(&run, at);
    let mut both = finger_down(row.center());
    both.extend(finger_up(row.center()));
    run.frame(0.05, both);
    run.frame(0.05, vec![]);
    assert_eq!(run.app.marker_list.selected(), Some(at));
    assert_eq!(sample_rect(&run, at), row, "still under the finger");
}

/// A selected row marked by a second tap hands its hold to the note's
/// edit: the log stays still while the note is written, and follows the
/// newest readings again once it is done.
#[test]
fn the_log_follows_again_after_a_tapped_rows_note() {
    let mut run = run_with_markers(300, &[], true);
    let (at, _) = row_at(&run, 295);
    let row = sample_rect(&run, at);
    let t0 = run
        .app
        .last_measurement
        .as_ref()
        .expect("a reading")
        .timestamp;
    // A finger seen before, as on a phone: the line's text then gives a
    // finger's drag to the log, to scroll it.
    let elsewhere = Pos2::new(run.width - 4.0, 4.0);
    tap(&mut run, elsewhere);
    // A reading arrives while the finger is down: the press starts a
    // drag of the log, which stops it following before the tap is one.
    run.frame(0.05, finger_down(row.center()));
    push_reading(&mut run, t0 + std::time::Duration::from_millis(500));
    run.frame(0.05, vec![]);
    run.frame(0.05, finger_up(row.center()));
    run.frame(0.05, vec![]);
    let mut next = 1;
    let mut readings = |run: &mut MenuRun, n: u64| {
        for _ in 0..n {
            push_reading(run, t0 + std::time::Duration::from_secs(next));
            next += 1;
            run.frame(0.1, vec![]);
        }
    };
    readings(&mut run, 10);
    let row = sample_rect(&run, at);
    tap(&mut run, row.center());
    assert_eq!(focused_label(&run).as_deref(), Some("Note for marker 1"));
    readings(&mut run, 10);
    assert!(
        !run.app.marker_list.following(),
        "held while the note is written"
    );
    run.key(Key::Enter);
    readings(&mut run, 3);
    assert!(run.app.marker_list.following(), "following again");
}

/// N places no marker under the discard prompt: the prompt would be
/// asking about something that changed behind it.
#[test]
fn n_waits_for_the_discard_prompt() {
    let mut run = run_with_stopped_recording(2);
    // Cleared since, so Discard has samples to ask about.
    run.app.clear_session();
    run.app.last_measurement = run
        .app
        .capture
        .recording
        .export_samples()
        .last()
        .map(|s| s.measurement.clone());
    run.click(run.node_rect("Discard").center());
    assert!(run.shows_widget("Discard recording"), "the prompt is up");
    run.key(Key::N);
    assert!(run.app.markers.is_empty());
}

/// The keys that act on the session wait for the discard prompt too:
/// Ctrl+R would swap its question for Record's, Ctrl+L clear behind it.
#[test]
fn session_keys_wait_for_the_discard_prompt() {
    let mut run = run_with_stopped_recording(2);
    // Cleared since, so Discard has samples to ask about.
    run.app.clear_session();
    run.app.connection.state = crate::app::ConnectionState::Connected;
    run.click(run.node_rect("Discard").center());
    assert_eq!(
        run.app.recording_panel.pending_discard,
        Some(DiscardFor::Discard)
    );
    for key in [Key::R, Key::L, Key::O] {
        run.frame(1.0, key_tap_with(key, egui::Modifiers::COMMAND));
        run.frame(1.0, vec![]);
        assert_eq!(
            run.app.recording_panel.pending_discard,
            Some(DiscardFor::Discard),
            "{key:?}"
        );
        assert_eq!(
            run.app.connection.state,
            crate::app::ConnectionState::Connected,
            "{key:?}"
        );
    }
    assert!(!run.app.capture.recording.is_active());
    assert_eq!(run.app.capture.recording.recording_samples().len(), 2);
}

/// The marker's number is a button: pressing it brings the marker into
/// view.
#[test]
fn the_number_shows_its_marker_on_the_graph() {
    let mut run = run_with_a_marker_at(20, false);
    assert!(!run.app.graph.is_view_zoomed(), "live");
    run.click(run.node_rect("Show marker 1 on the graph").center());
    assert!(run.app.graph.is_view_zoomed(), "scrolled back to it");
}

/// Tab walks through a row, the number and the note included, without
/// moving the graph.
#[test]
fn tabbing_through_a_row_leaves_the_graph_alone() {
    let mut run = run_with_a_marker_at(20, false);
    let number = run.node_rect("Show marker 1 on the graph");
    let note = run.node_rect("Note for marker 1");
    let mut stops = Vec::new();
    for _ in 0..7 {
        run.key(Key::Tab);
        if let Some(r) = run.focused_rect() {
            stops.push(r.center());
        }
    }
    assert!(stops.iter().any(|p| (*p - number.center()).length() < 1.0));
    assert!(stops.iter().any(|p| (*p - note.center()).length() < 1.0));
    assert!(!run.app.graph.is_view_zoomed(), "tabbing moves nothing");
}

/// Clicking into a note brings its marker into view; the keystrokes
/// after leave the view to the user.
#[test]
fn clicking_a_note_shows_its_marker_once() {
    let mut run = run_with_a_marker_at(20, false);
    run.click(run.node_rect("Note for marker 1").center());
    assert!(run.app.graph.is_view_zoomed());
    run.app.graph.reset_view();
    run.frame(1.0, vec![egui::Event::Text("fan".into())]);
    assert!(
        !run.app.graph.is_view_zoomed(),
        "back in live, and left there"
    );
}

/// Ctrl+R and N in one frame: the prompt Ctrl+R asks for is not on
/// screen yet, and N still waits for it.
#[test]
fn n_waits_for_a_prompt_asked_for_in_the_same_frame() {
    let mut run = run_with_stopped_recording(2);
    // Ctrl+R only answers while connected.
    run.app.connection.state = crate::app::ConnectionState::Connected;
    run.app.last_measurement = run
        .app
        .capture
        .recording
        .export_samples()
        .last()
        .map(|s| s.measurement.clone());
    let press = |key, modifiers| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    run.frame(
        1.0,
        vec![
            press(Key::R, Modifiers::COMMAND),
            press(Key::N, Modifiers::NONE),
        ],
    );
    assert!(run.app.recording_panel.pending_discard.is_some());
    assert!(run.app.markers.is_empty());
}

/// A recording keeps a marker the graph has dropped: its row says so, and
/// its number, with nothing to show, is greyed.
#[test]
fn a_marker_off_the_graph_says_so() {
    let mut run = run_with_a_marker_at(20, true);
    assert!(!run.shows_text("not on the graph"));
    run.app.graph.clear();
    run.frame(1.0, vec![]);
    run.frame(1.0, vec![]);
    assert!(run.shows_text("not on the graph"));
    let show = run
        .tree
        .iter()
        .find(|(_, n)| n.label() == Some("Show marker 1 on the graph"))
        .map(|(_, n)| n.is_disabled());
    assert_eq!(show, Some(true), "nowhere left to show it");
}

/// Record over an unexported recording still asks in its own words.
#[test]
fn recording_over_an_unexported_recording_still_asks() {
    let mut run = run_with_stopped_recording(1);
    run.click(run.node_rect("\u{25CF} Record").center());
    assert!(run.shows_text("Starting a new recording will discard 1 unexported sample."));
    run.click(run.node_rect("Discard and record").center());
    assert!(run.app.capture.recording.is_active());
    assert_eq!(run.app.capture.recording.recording_samples().len(), 0);
}

/// A frame of a live log, a 60th of a second long, with a reading every
/// sixth: a meter sending ten a second, at a display's frame rate.
fn live_frame(run: &mut MenuRun, frame: &mut u64, t0: Instant, events: Vec<egui::Event>) {
    *frame += 1;
    if frame.is_multiple_of(6) {
        push_reading(run, t0 + std::time::Duration::from_millis(*frame * 100));
    }
    run.frame(1.0 / 60.0, events);
}

/// A live log, following, a second after its newest reading.
fn live_log() -> (MenuRun, Instant) {
    let run = run_with_markers(300, &[], true);
    let t0 = run
        .app
        .last_measurement
        .as_ref()
        .expect("a reading")
        .timestamp
        + std::time::Duration::from_secs(1);
    (run, t0)
}

/// Wheeled back down to its end, a live log follows its newest rows
/// again: the end of each wheel step, which egui spreads over the next
/// frames, leaves it there as readings arrive.
#[test]
fn a_log_wheeled_back_to_its_end_follows_again() {
    for source in [
        egui::MouseWheelSource::Wheel,
        egui::MouseWheelSource::Trackpad,
    ] {
        let (mut run, t0) = live_log();
        let mut n = 0;
        let (at, _) = row_at(&run, 295);
        let over = sample_rect(&run, at).center();
        let hover = || vec![egui::Event::PointerMoved(over)];
        let wheel = |dy| {
            vec![
                egui::Event::PointerMoved(over),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: vec2(0.0, dy),
                    phase: egui::TouchPhase::Move,
                    source,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        let steps = |run: &mut MenuRun, n: &mut u64, count, dy| {
            for _ in 0..count {
                live_frame(run, n, t0, wheel(dy));
                for _ in 0..5 {
                    live_frame(run, n, t0, hover());
                }
            }
            for _ in 0..60 {
                live_frame(run, n, t0, hover());
            }
        };
        steps(&mut run, &mut n, 5, 3.0);
        assert!(!run.app.marker_list.following(), "{source:?}: scrolled up");
        steps(&mut run, &mut n, 15, -3.0);
        for i in 0..60 {
            live_frame(&mut run, &mut n, t0, hover());
            assert!(
                run.app.marker_list.following(),
                "{source:?}: following again, frame {i}"
            );
        }
    }
}

/// Flung back down to its end, a live log follows its newest rows
/// again, rather than springing back off an end that moved on.
#[test]
fn a_log_flung_back_to_its_end_follows_again() {
    let (mut run, t0) = live_log();
    let mut n = 0;
    let (at, _) = row_at(&run, 295);
    let start = sample_rect(&run, at).center();
    let fling = |run: &mut MenuRun, n: &mut u64, from: Pos2, dy: f32| {
        live_frame(run, n, t0, finger_down(from));
        for step in 1..=8 {
            let pos = from + vec2(0.0, dy * step as f32 / 8.0);
            let moved = egui::Event::Touch {
                device_id: egui::TouchDeviceId(0),
                id: egui::TouchId(0),
                phase: egui::TouchPhase::Move,
                pos,
                force: None,
            };
            live_frame(run, n, t0, vec![moved, egui::Event::PointerMoved(pos)]);
        }
        live_frame(run, n, t0, finger_up(from + vec2(0.0, dy)));
        for _ in 0..60 {
            live_frame(run, n, t0, vec![]);
        }
    };
    // A tap first: until egui has seen a touch screen, a finger's drag
    // on a row's text selects it rather than scrolling the log.
    let corner = Pos2::new(run.width - 4.0, 4.0);
    live_frame(&mut run, &mut n, t0, finger_down(corner));
    live_frame(&mut run, &mut n, t0, finger_up(corner));
    fling(&mut run, &mut n, start - vec2(0.0, 100.0), 100.0);
    assert!(!run.app.marker_list.following(), "scrolled up");
    for _ in 0..4 {
        fling(&mut run, &mut n, start, -150.0);
    }
    for i in 0..60 {
        live_frame(&mut run, &mut n, t0, vec![]);
        assert!(
            run.app.marker_list.following(),
            "following again, frame {i}"
        );
    }
}

/// A mouse click on a row's tag marks that row in a live log, however a
/// reading's arrival falls between the button going down and up: the
/// press holds the log still.
#[test]
fn a_tag_clicked_in_a_live_log_marks_its_row() {
    for phase in 0..6 {
        let (mut run, t0) = live_log();
        let mut n = phase;
        let (at, _) = row_at(&run, 290);
        let over = sample_rect(&run, at).center();
        for _ in 0..12 {
            live_frame(&mut run, &mut n, t0, vec![egui::Event::PointerMoved(over)]);
        }
        // The tag of whichever row is under the pointer by now.
        let (add, tag) = run
            .tree
            .iter()
            .find_map(|(_, node)| {
                let label = node.label().filter(|l| l.starts_with("Add a marker at"))?;
                Some((label.to_string(), to_rect(node.bounds()?).center()))
            })
            .expect("a hovered row's tag");
        let [moved, pressed, released] = click_frames(tag, egui::PointerButton::Primary);
        live_frame(&mut run, &mut n, t0, moved);
        live_frame(&mut run, &mut n, t0, pressed);
        for _ in 0..6 {
            live_frame(&mut run, &mut n, t0, vec![]);
        }
        live_frame(&mut run, &mut n, t0, released);
        live_frame(&mut run, &mut n, t0, vec![]);
        let marker = run.app.markers.iter().next();
        let time = add.replace("Add a marker at ", "");
        assert!(marker.is_some(), "phase {phase}: {time} marked");
    }
}

/// A mouse button held on a live log, too long for a click, or dragged
/// across a row's text, lets the log follow its newest rows again as it
/// comes up.
#[test]
fn a_long_mouse_press_on_a_live_log_follows_again_as_it_lifts() {
    for drag in [0.0, 60.0] {
        let (mut run, t0) = live_log();
        let mut n = 0;
        let (at, _) = row_at(&run, 295);
        let row = sample_rect(&run, at).left_center() + vec2(20.0, 0.0);
        live_frame(&mut run, &mut n, t0, vec![egui::Event::PointerMoved(row)]);
        live_frame(&mut run, &mut n, t0, vec![primary_button(row, true)]);
        for step in 1..=90 {
            let pos = row + vec2(drag * step as f32 / 90.0, 0.0);
            live_frame(&mut run, &mut n, t0, vec![egui::Event::PointerMoved(pos)]);
        }
        assert!(!run.app.marker_list.following(), "held under the press");
        live_frame(
            &mut run,
            &mut n,
            t0,
            vec![primary_button(row + vec2(drag, 0.0), false)],
        );
        for _ in 0..30 {
            live_frame(&mut run, &mut n, t0, vec![]);
        }
        assert!(
            run.app.marker_list.following(),
            "following again after a {drag} pt drag"
        );
    }
}

/// Frames of a live log with nothing pressed.
fn live_frames(run: &mut MenuRun, frame: &mut u64, t0: Instant, count: u32) {
    for _ in 0..count {
        live_frame(run, frame, t0, vec![]);
    }
}

/// A quick tap on a live log, or off it.
fn live_tap(run: &mut MenuRun, frame: &mut u64, t0: Instant, pos: Pos2) {
    live_frame(run, frame, t0, finger_down(pos));
    live_frame(run, frame, t0, finger_up(pos));
    live_frame(run, frame, t0, vec![]);
}

/// A live log's rows dragged up or down by `dy`, by a finger that stops
/// before it lifts, so nothing is flung.
fn live_drag(run: &mut MenuRun, frame: &mut u64, t0: Instant, from: Pos2, dy: f32) {
    live_frame(run, frame, t0, finger_down(from));
    let mut pos = from;
    for step in 1..=10 {
        pos.y = from.y + dy * step as f32 / 10.0;
        live_frame(run, frame, t0, finger_moved(pos));
    }
    for _ in 0..20 {
        live_frame(run, frame, t0, finger_moved(pos));
    }
    live_frame(run, frame, t0, finger_up(pos));
}

/// A finger down on the screen, moved to `pos`.
fn finger_moved(pos: Pos2) -> Vec<egui::Event> {
    let moved = egui::Event::Touch {
        device_id: egui::TouchDeviceId(0),
        id: egui::TouchId(0),
        phase: egui::TouchPhase::Move,
        pos,
        force: None,
    };
    vec![moved, egui::Event::PointerMoved(pos)]
}

/// A live log a finger has been on, following its newest row or, with
/// `away`, dragged up from it; a frame count, the time of its frames, and a
/// row in the middle of its view.
fn touched_log(away: bool) -> (MenuRun, u64, Instant, Instant) {
    let (mut run, t0) = live_log();
    let mut n = 0;
    // Until egui has seen a touch screen, a finger's drag on a row's text
    // selects it rather than scrolling the log.
    live_tap(&mut run, &mut n, t0, Pos2::new(796.0, 4.0));
    if away {
        let over = sample_rect(&run, row_at(&run, 290).0).center();
        live_drag(&mut run, &mut n, t0, over, 150.0);
        live_frames(&mut run, &mut n, t0, 60);
    }
    assert_eq!(run.app.marker_list.following(), !away, "to begin with");
    let recorded = run.app.capture.recording.recording_samples();
    let middle = recorded
        .map(|s| s.measurement.timestamp)
        .filter(|&at| shows_sample(&run, at))
        .collect::<Vec<_>>();
    let row = middle[middle.len() / 2];
    (run, n, t0, row)
}

/// Whatever holds a live log still, a press, a selection or a note, holds
/// the rows where they are; as it ends the log follows its newest row again
/// if it did before, and stays where it is if the user had scrolled away.
#[test]
fn a_hold_ends_as_it_began() {
    let mut failures = Vec::new();
    for hold in [
        "press",
        "press, lifted off the log",
        "selection",
        "selection, cleared",
        "menu",
        "note",
        "note, Esc",
        "note, wheeled",
        "selection, then a note",
        "note, then a selection",
    ] {
        for away in [false, true] {
            // A press ends alike however a reading's arrival falls as it lifts.
            let phases = if hold.starts_with("press") { 6 } else { 1 };
            for phase in 0..phases {
                if let Err(e) = held_log(hold, away, phase) {
                    failures.push(format!("{hold}, scrolled away {away}, phase {phase}: {e}"));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// One case of [`a_hold_ends_as_it_began`].
fn held_log(hold: &str, away: bool, phase: u32) -> Result<(), String> {
    let elsewhere = Pos2::new(796.0, 4.0);
    let (mut run, mut n, t0, at) = touched_log(away);
    let row = sample_rect(&run, at).center();
    let (run, n) = (&mut run, &mut n);
    let selected = |run: &MenuRun| run.app.marker_list.selected();
    if hold.starts_with("press") {
        let over = || vec![egui::Event::PointerMoved(row)];
        (0..12).for_each(|_| live_frame(run, n, t0, over()));
        live_frame(run, n, t0, vec![primary_button(row, true)]);
    } else if hold == "menu" {
        for events in click_frames(row, egui::PointerButton::Secondary) {
            live_frame(run, n, t0, events);
        }
    } else {
        live_tap(run, n, t0, row);
        assert_eq!(selected(run), Some(at), "{hold}");
    }
    if hold == "selection, then a note" {
        live_frames(run, n, t0, 60);
    }
    if hold.contains("note") {
        live_tap(run, n, t0, row);
        assert!(run.app.marker_list.editing.is_some(), "{hold}");
    }
    if hold == "note, then a selection" {
        live_frames(run, n, t0, 60);
        live_tap(run, n, t0, row - vec2(0.0, 40.0));
        assert!(selected(run).is_some_and(|other| other != at), "{hold}");
    }
    let held = sample_rect(run, at);
    live_frames(run, n, t0, 60 + phase);
    if run.app.marker_list.following() || sample_rect(run, at) != held {
        return Err("not held still".into());
    }
    let wheeled = hold == "note, wheeled";
    if wheeled {
        let wheel = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0.0, 3.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        };
        live_frame(run, n, t0, vec![egui::Event::PointerMoved(row), wheel]);
        live_frames(run, n, t0, 30);
        assert_ne!(sample_rect(run, at), held, "{hold}");
    }
    match hold {
        "press" => live_frame(run, n, t0, vec![primary_button(row, false)]),
        "press, lifted off the log" => {
            // Past the window's side, level with the row: no drag of the log.
            let aside = Pos2::new(850.0, row.y);
            let lifted = primary_button(aside, false);
            live_frame(run, n, t0, vec![egui::Event::PointerMoved(aside), lifted]);
        }
        "menu" | "note, Esc" => live_frame(run, n, t0, key_tap(Key::Escape)),
        "note" | "note, wheeled" | "selection, then a note" => {
            live_frame(run, n, t0, key_tap(Key::Enter));
        }
        _ => {
            if hold == "selection, cleared" {
                // Clear leaves a recording alone, and its log with it.
                run.app.clear_session();
            }
            live_tap(run, n, t0, elsewhere);
        }
    }
    live_frames(run, n, t0, 60);
    if run.app.marker_list.following() == away {
        return Err(format!("following {} once it ended", !away));
    }
    if away && !wheeled && sample_rect(run, at) != held {
        return Err("moved once it ended".into());
    }
    Ok(())
}

/// A drag of a log that a selection or a note holds is a look around: as
/// the hold ends, the log follows its newest row again.
#[test]
fn a_drag_during_a_hold_ends_with_it() {
    for note in [false, true] {
        let (mut run, mut n, t0, at) = touched_log(false);
        let row = sample_rect(&run, at).center();
        live_tap(&mut run, &mut n, t0, row);
        if note {
            live_tap(&mut run, &mut n, t0, row);
        }
        let held = sample_rect(&run, at);
        live_drag(&mut run, &mut n, t0, row, 60.0);
        live_frames(&mut run, &mut n, t0, 30);
        assert_ne!(sample_rect(&run, at), held, "note {note}: dragged");
        assert!(!run.app.marker_list.following(), "note {note}: held");
        if note {
            assert!(run.app.marker_list.editing.is_some());
            live_frame(&mut run, &mut n, t0, key_tap(Key::Enter));
        } else {
            assert_eq!(run.app.marker_list.selected(), Some(at));
            live_tap(&mut run, &mut n, t0, Pos2::new(796.0, 4.0));
        }
        live_frames(&mut run, &mut n, t0, 60);
        assert!(run.app.marker_list.following(), "note {note}: ended");
    }
}

/// A log scrolled back to its end while a selection or a note holds it
/// follows from there once the hold ends, however many readings came since.
#[test]
fn a_log_scrolled_to_its_end_during_a_hold_follows_after_it() {
    for hold in ["selection", "note", "note, then a selection"] {
        let (mut run, mut n, t0, at) = touched_log(true);
        let row = sample_rect(&run, at).center();
        live_tap(&mut run, &mut n, t0, row);
        if hold.starts_with("note") {
            live_tap(&mut run, &mut n, t0, row);
        }
        live_drag(&mut run, &mut n, t0, row, -700.0);
        if hold == "note, then a selection" {
            live_tap(&mut run, &mut n, t0, row);
        }
        live_frames(&mut run, &mut n, t0, 60);
        assert!(!run.app.marker_list.following(), "{hold}: held");
        if hold == "note" {
            live_frame(&mut run, &mut n, t0, key_tap(Key::Enter));
        } else {
            live_tap(&mut run, &mut n, t0, Pos2::new(796.0, 4.0));
        }
        live_frames(&mut run, &mut n, t0, 60);
        assert!(run.app.marker_list.following(), "{hold}: ended");
    }
}

/// A drag that takes a row and its open menu out of view closes the menu and
/// leaves the log where it was dragged to, wherever the finger lifts.
#[test]
fn a_drag_that_closes_a_rows_menu_leaves_the_log_there() {
    for aside in [0.0, 600.0] {
        let (mut run, mut n, t0, at) = touched_log(false);
        let row = sample_rect(&run, at).center();
        for events in click_frames(row, egui::PointerButton::Secondary) {
            live_frame(&mut run, &mut n, t0, events);
        }
        live_frames(&mut run, &mut n, t0, 12);
        assert_eq!(run.app.marker_list.selected(), Some(at), "{aside}");
        let start = row - vec2(0.0, 40.0);
        live_frame(&mut run, &mut n, t0, finger_down(start));
        let mut to = start;
        while shows_sample(&run, at) {
            to.y += 8.0;
            assert!(to.y < start.y + 600.0, "{aside}: never out of view");
            live_frame(&mut run, &mut n, t0, finger_moved(to));
        }
        to.x += aside;
        live_frame(&mut run, &mut n, t0, finger_moved(to));
        live_frame(&mut run, &mut n, t0, finger_up(to));
        live_frames(&mut run, &mut n, t0, 90);
        assert_eq!(run.app.marker_list.selected(), None, "{aside}: menu closed");
        assert!(!run.app.marker_list.following(), "{aside}: back to the end");
        assert!(!shows_sample(&run, at), "{aside}: where it was dragged to");
    }
}

/// A new recording takes the selected row or the note's marker with it, and
/// its log follows from the start.
#[test]
fn a_new_recording_follows_whatever_held_the_last() {
    for note in [false, true] {
        for away in [false, true] {
            let case = format!("note {note}, scrolled away {away}");
            let (mut run, mut n, t0, at) = touched_log(away);
            let row = sample_rect(&run, at).center();
            live_tap(&mut run, &mut n, t0, row);
            if note {
                live_tap(&mut run, &mut n, t0, row);
            }
            live_frames(&mut run, &mut n, t0, 30);
            run.app.clear_session();
            // Stopped, then started afresh.
            run.app.apply_recording_toggle();
            run.app.apply_recording_toggle();
            run.app.trim_markers();
            live_frames(&mut run, &mut n, t0, 600);
            assert_eq!(run.app.marker_list.selected(), None, "{case}");
            assert!(run.app.marker_list.editing.is_none(), "{case}");
            assert!(run.app.marker_list.following(), "{case}");
        }
    }
}
