use super::*;
use crate::app::test_support::{headless_frame, numbers, primary_button, send, test_app};
use dmm_lib::flags::StatusFlags;
use dmm_lib::measurement::{MeasuredValue, Measurement};
use eframe::egui::{Event, Modifiers, Pos2, Rect, vec2};
use std::time::Duration;

/// The log draws the rows in view, so a frame costs no more for a
/// longer recording.
#[test]
#[ignore = "timing-sensitive; run with --release"]
fn a_log_frame_costs_the_same_however_long_the_recording() {
    fn measure(samples: u64) -> Duration {
        let mut app = test_app();
        app.capture.recording.set_max_samples(samples as usize);
        app.toggle_recording();
        let t0 = Instant::now();
        let mut m =
            Measurement::test_fixture(MeasuredValue::Normal(1.234), "V", StatusFlags::default());
        for i in 0..samples {
            m.timestamp = t0 + Duration::from_millis(i * 10);
            app.capture.recording.push(&m, 0);
        }
        let ctx = crate::app::styled_context();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 400.0));
        let frame = |app: &mut App| {
            headless_frame(&ctx, Some(screen), None, vec![], |ui| app.show_log(ui));
        };
        for _ in 0..3 {
            frame(&mut app);
        }
        let start = Instant::now();
        for _ in 0..50 {
            frame(&mut app);
        }
        start.elapsed()
    }

    let short = measure(5_000);
    let long = measure(500_000);
    let ratio = long.as_secs_f64() / short.as_secs_f64().max(1e-9);
    println!("5K: {short:?}, 500K: {long:?}, ratio {ratio:.2}x");
    assert!(ratio < 2.0, "a log frame's cost grew with the recording");
}

/// The Markers list in a headless window, with the app's shortcuts
/// handled first, as a frame does.
struct Run {
    app: App,
    ctx: egui::Context,
    seconds: f64,
    /// Seconds between frames.
    step: f64,
    /// What the last frame drew.
    shapes: Vec<egui::epaint::ClippedShape>,
}

impl Run {
    fn new() -> Self {
        let mut app = test_app();
        send(&mut app, "DC V", Instant::now());
        Self {
            app,
            ctx: crate::app::styled_context(),
            seconds: 0.0,
            step: 1.0,
            shapes: Vec::new(),
        }
    }

    /// One frame; every key pressed in it is released at its end, as a
    /// tap is.
    fn frame(&mut self, mut events: Vec<Event>) {
        let released: Vec<Event> = events
            .iter()
            .filter_map(|e| match e {
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => Some(Event::Key {
                    key: *key,
                    physical_key: None,
                    pressed: false,
                    repeat: false,
                    modifiers: *modifiers,
                }),
                _ => None,
            })
            .collect();
        events.extend(released);
        self.frame_held(events);
    }

    /// One frame, the keys pressed in it left held down.
    fn frame_held(&mut self, events: Vec<Event>) {
        self.seconds += self.step;
        let app = &mut self.app;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 400.0));
        let out = headless_frame(&self.ctx, Some(screen), Some(self.seconds), events, |ui| {
            let ctx = ui.ctx().clone();
            app.handle_keyboard_shortcuts(&ctx);
            app.show_log(ui);
        });
        self.shapes = out.shapes;
    }

    /// A new reading, one second after the last.
    fn reading(&mut self) {
        let last = self.app.last_measurement.as_ref().map(|m| m.timestamp);
        send(
            &mut self.app,
            "DC V",
            last.unwrap_or_else(Instant::now) + Duration::from_secs(1),
        );
    }

    fn note_focused(&self) -> Option<u32> {
        let focused = self.ctx.memory(|m| m.focused())?;
        self.app
            .markers
            .iter()
            .find(|m| egui::Id::unique(("marker_note", m.at)) == focused)
            .map(|m| m.number)
    }

    fn note(&self, number: u32) -> &str {
        &self.app.markers.get(number).expect("the marker").note
    }
}

fn key(key: Key, modifiers: Modifiers, repeat: bool) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat,
        modifiers,
    }
}

fn text(s: &str) -> Event {
    Event::Text(s.to_string())
}

/// N places a marker and leaves the keyboard where it was; a held N
/// places one.
#[test]
fn n_adds_a_marker_without_taking_the_focus() {
    let mut run = Run::new();
    run.frame_held(vec![key(Key::N, Modifiers::NONE, false), text("n")]);
    run.frame_held(vec![]);
    assert_eq!(numbers(&run.app), [1]);
    assert_eq!(run.note_focused(), None);

    // Still held: egui reports the next press as a repeat.
    run.reading();
    run.frame_held(vec![key(Key::N, Modifiers::NONE, true), text("n")]);
    assert_eq!(numbers(&run.app), [1], "a repeat is not a press");
}

/// A note opened by a click — a marker's flag on the graph — keeps the
/// focus: the click landed outside the note, which egui answers by
/// taking the focus back the frame the note asks for it.
#[test]
fn a_note_opened_by_a_click_keeps_the_focus() {
    let mut run = Run::new();
    run.frame(vec![key(Key::N, Modifiers::NONE, false), text("n")]);
    let at = Pos2::new(790.0, 390.0);
    let button = |pressed| primary_button(at, pressed);
    // The click lands as the note is asked for: a flag's click is
    // answered in the frame it is read, before the log is drawn.
    run.app.open_marker_note(1);
    run.frame_held(vec![Event::PointerMoved(at), button(true), button(false)]);
    run.frame(vec![]);
    assert_eq!(run.note_focused(), Some(1));
    run.frame(vec![text("load on")]);
    assert_eq!(run.note(1), "load on");
}

/// Ctrl+N, a note, Enter: the note is kept and the keys are the app's
/// again, so the next N places the next marker.
#[test]
fn ctrl_n_then_typing_then_enter_writes_the_note() {
    let mut run = Run::new();
    run.frame(vec![key(Key::N, Modifiers::COMMAND, false)]);
    run.frame(vec![]);
    assert_eq!(run.note_focused(), Some(1));

    // N inside a note is a letter.
    run.frame(vec![
        text("load o"),
        key(Key::N, Modifiers::NONE, false),
        text("n"),
    ]);
    assert_eq!(numbers(&run.app), [1]);
    assert_eq!(run.note(1), "load on");

    run.frame(vec![key(Key::Enter, Modifiers::NONE, false)]);
    run.frame(vec![]);
    assert_eq!(run.note_focused(), None);
    assert_eq!(run.note(1), "load on");

    run.reading();
    run.frame(vec![key(Key::N, Modifiers::NONE, false), text("n")]);
    assert_eq!(numbers(&run.app), [1, 2]);
}

/// A marker trimmed away while its note is being written ends the edit,
/// and the log follows its newest row again as it did before.
#[test]
fn a_marker_trimmed_mid_edit_ends_the_edit() {
    let mut run = Run::new();
    run.frame(vec![key(Key::N, Modifiers::COMMAND, false)]);
    run.frame(vec![]);
    assert_eq!(run.note_focused(), Some(1));
    assert!(run.app.marker_list.editing.is_some());
    run.app.graph.clear();
    run.app.capture.recording.clear_history();
    run.app.trim_markers();
    run.frame(vec![]);
    assert!(run.app.marker_list.editing.is_none());
}

/// It ends as well where it was the last marker and there is no log left
/// to draw.
#[test]
fn the_last_marker_trimmed_mid_edit_ends_the_edit() {
    let mut run = Run::new();
    run.frame(vec![key(Key::N, Modifiers::COMMAND, false)]);
    run.frame(vec![]);
    assert!(run.app.marker_list.editing.is_some());
    run.app.graph.clear();
    run.app.capture.recording.clear_history();
    run.app.trim_markers();
    assert!(!run.app.has_log());
    assert!(run.app.marker_list.editing.is_none());
}

/// Esc leaves the note as it was before editing began.
#[test]
fn esc_puts_the_note_back() {
    let mut run = Run::new();
    run.frame(vec![key(Key::N, Modifiers::COMMAND, false)]);
    run.frame(vec![]);
    run.frame(vec![text("fan on")]);
    run.frame(vec![key(Key::Enter, Modifiers::NONE, false)]);

    run.app.marker_list.focus = Some(1);
    run.frame(vec![]);
    run.frame(vec![]);
    assert_eq!(run.note_focused(), Some(1));
    run.frame(vec![text(" and off")]);
    assert_eq!(run.note(1), "fan on and off");
    run.frame(vec![key(Key::Escape, Modifiers::NONE, false)]);
    run.frame(vec![]);
    assert_eq!(run.note_focused(), None);
    assert_eq!(run.note(1), "fan on");
}

/// Numbers start over once the list empties, but a note's undo
/// history stays with its own marker: undo in the new marker 1's note
/// brings back nothing of the old one's.
#[test]
fn a_renumbered_marker_starts_with_a_clean_note() {
    let mut run = Run::new();
    run.frame(vec![key(Key::N, Modifiers::COMMAND, false)]);
    run.frame(vec![]);
    run.frame(vec![text("fan on")]);
    run.frame(vec![key(Key::Enter, Modifiers::NONE, false)]);
    run.app.clear_session();
    run.app.trim_markers();
    assert!(run.app.markers.is_empty());

    run.reading();
    run.frame(vec![key(Key::N, Modifiers::COMMAND, false)]);
    run.frame(vec![]);
    assert_eq!(run.note_focused(), Some(1));
    run.frame(vec![key(Key::Z, Modifiers::COMMAND, false)]);
    run.frame(vec![]);
    assert_eq!(run.note(1), "");
}

/// Ctrl+N from inside one note moves on to a new marker's.
#[test]
fn ctrl_n_moves_from_one_note_to_the_next() {
    let mut run = Run::new();
    run.frame(vec![key(Key::N, Modifiers::COMMAND, false)]);
    run.frame(vec![]);
    run.frame(vec![text("load on")]);
    run.reading();
    run.frame(vec![key(Key::N, Modifiers::COMMAND, false)]);
    run.frame(vec![]);
    assert_eq!(run.note_focused(), Some(2));
    assert_eq!(run.note(1), "load on");
}

/// A note being edited holds the log still, so readings arriving don't
/// push its row away; once the edit ends, the log follows the newest
/// readings again.
#[test]
fn the_log_holds_still_while_a_note_is_edited() {
    let mut run = Run::new();
    let now = run.app.clock.now();
    run.app.capture.recording.toggle(now);
    for _ in 0..40 {
        run.reading();
    }
    run.frame(vec![]);
    run.frame(vec![]);
    assert!(run.app.marker_list.following, "following before");
    run.frame(vec![key(Key::N, Modifiers::COMMAND, false)]);
    run.frame(vec![]);
    assert_eq!(run.note_focused(), Some(1));
    for _ in 0..20 {
        run.reading();
        run.frame(vec![]);
    }
    assert!(
        !run.app.marker_list.following,
        "held while the note is edited"
    );
    run.frame(vec![key(Key::Enter, Modifiers::NONE, false)]);
    assert_eq!(run.note_focused(), None);
    // At a screen's frame rate, a reading every 6 frames: the log stays
    // with the newest row.
    run.step = 1.0 / 60.0;
    for i in 0..300 {
        if i % 6 == 0 {
            run.reading();
        }
        run.frame(vec![]);
        assert!(
            i < 2 || run.app.marker_list.following,
            "following again, frame {i}"
        );
    }
}

/// A note asked for again while it has the focus — its flag clicked
/// after the log was scrolled away from it — is brought back into view.
#[test]
fn a_focused_note_asked_for_again_comes_back_into_view() {
    let mut run = Run::new();
    let now = run.app.clock.now();
    run.app.capture.recording.toggle(now);
    for _ in 0..60 {
        run.reading();
    }
    let at = run
        .app
        .capture
        .recording
        .recording_samples()
        .nth(5)
        .expect("samples")
        .measurement
        .timestamp;
    let number = run
        .app
        .markers
        .add(at, std::time::SystemTime::now(), "1.234 V".into())
        .expect("a new marker");
    let shown = |run: &Run| {
        let id = egui::Id::unique(("marker_note", at));
        run.ctx
            .viewport(|v| v.this_pass.widgets.get(id).copied())
            .is_some_and(|w| w.interact_rect.height() >= w.rect.height() - 0.5)
    };
    // The log at its newest rows, far below the marker.
    run.frame(vec![]);
    run.frame(vec![]);
    run.app.open_marker_note(number);
    for _ in 0..10 {
        run.frame(vec![]);
    }
    assert_eq!(run.note_focused(), Some(number));
    assert!(shown(&run), "in view as it takes the focus");
    // Wheeled on to the newest rows, the note keeping the focus.
    let over = run.app.marker_list.view.expect("the log drawn").center();
    for _ in 0..10 {
        run.frame(vec![
            Event::PointerMoved(over),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Page,
                delta: egui::vec2(0.0, -1.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
    }
    for _ in 0..10 {
        run.frame(vec![]);
    }
    assert_eq!(run.note_focused(), Some(number), "still focused");
    assert!(!shown(&run), "scrolled away");
    run.app.open_marker_note(number);
    for _ in 0..10 {
        run.frame(vec![]);
    }
    assert!(shown(&run), "back in view");
}

/// A log of 60 readings, every one marked, at its newest rows; with
/// `every_row`, read by a screen reader, for which each row is drawn.
fn marked_log(every_row: bool) -> Run {
    let mut run = Run::new();
    if every_row {
        run.ctx.enable_accesskit();
    }
    let now = run.app.clock.now();
    run.app.capture.recording.toggle(now);
    for _ in 0..60 {
        run.reading();
        let at = run.app.last_measurement.as_ref().expect("sent").timestamp;
        run.app
            .markers
            .add(at, std::time::SystemTime::now(), "1.234 V".into())
            .expect("a new marker");
    }
    for _ in 0..3 {
        run.frame(vec![]);
    }
    run
}

/// The markers whose note was drawn, in view or not.
fn notes_drawn(run: &Run) -> Vec<u32> {
    let drawn = |m: &&Marker| {
        let id = egui::Id::unique(("marker_note", m.at));
        // The frame just drawn: egui swaps the two as a pass ends.
        run.ctx.viewport(|v| v.prev_pass.widgets.contains(id))
    };
    let markers = &run.app.markers;
    markers.iter().filter(drawn).map(|m| m.number).collect()
}

/// A row out of sight is drawn only where something reaches it: a screen
/// reader, a key that moves the focus, or the focus itself.
#[test]
fn only_rows_in_reach_are_drawn() {
    assert_eq!(notes_drawn(&marked_log(true)).len(), 60);
    let mut run = marked_log(false);
    let in_view = notes_drawn(&run);
    assert!(in_view.len() < 40, "{in_view:?}");
    assert_eq!(in_view.last(), Some(&60));
    run.frame(vec![key(Key::Tab, Modifiers::NONE, false)]);
    assert_eq!(notes_drawn(&run).len(), 60, "Tab reaches every row");
    run.frame(vec![]);
    run.frame(vec![]);
    assert!(notes_drawn(&run).len() < 40);
}

/// Leaving out the rows out of sight changes nothing in sight, wherever
/// the log is scrolled to.
#[test]
fn the_rows_in_view_are_drawn_the_same_without_the_others() {
    let in_sight = |run: &Run| -> Vec<String> {
        run.shapes
            .iter()
            .filter(|s| s.shape.visual_bounding_rect().intersects(s.clip_rect))
            .map(|s| format!("{s:?}"))
            .collect()
    };
    let mut run = marked_log(false);
    let over = run.app.marker_list.view.expect("the log drawn").center();
    for page in 0..4 {
        let few = in_sight(&run);
        let drawn = run.shapes.len();
        run.ctx.enable_accesskit();
        run.frame(vec![]);
        assert!(run.shapes.len() > drawn, "page {page}: every row drawn");
        assert_eq!(in_sight(&run), few, "page {page}");
        run.ctx.disable_accesskit();
        run.frame(vec![
            Event::PointerMoved(over),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(0.0, 7.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: Modifiers::NONE,
            },
        ]);
        for _ in 0..8 {
            run.frame(vec![]);
        }
    }
}

/// The marker and the control holding the focus.
fn control_focused(run: &Run) -> Option<(u32, &'static str)> {
    let focused = run.ctx.memory(|m| m.focused())?;
    run.app.markers.iter().find_map(|m| {
        ["marker_tag", "marker_note"]
            .into_iter()
            .find(|what| egui::Id::unique((*what, m.at)) == focused)
            .map(|what| (m.number, what))
    })
}

/// Shift+Tab with nothing focused goes to the window's last control, the
/// last marker's ×, wherever the log is scrolled to.
#[test]
fn shift_tab_into_the_log_lands_on_the_last_marker() {
    for every_row in [true, false] {
        let mut run = marked_log(every_row);
        let over = run.app.marker_list.view.expect("the log drawn").center();
        for _ in 0..10 {
            run.frame(vec![
                Event::PointerMoved(over),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Page,
                    delta: egui::vec2(0.0, 1.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        run.frame(vec![key(Key::Tab, Modifiers::SHIFT, false)]);
        run.frame(vec![]);
        let landed = run.app.marker_list.focused;
        assert_eq!(landed, Some(60), "every row drawn: {every_row}");
    }
}

/// The log wheeled away from the focused control, which keeps the focus
/// and hands it on as it does with every row drawn: to the next, the one
/// before, and by an arrow.
#[test]
fn the_focus_moves_on_from_a_row_out_of_sight() {
    let wheel = |run: &mut Run, pages: f32| {
        let over = run.app.marker_list.view.expect("the log drawn").center();
        for _ in 0..10 {
            run.frame(vec![
                Event::PointerMoved(over),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Page,
                    delta: egui::vec2(0.0, pages),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        for _ in 0..5 {
            run.frame(vec![]);
        }
    };
    let after = |every_row: bool, what: &'static str, k: Key, modifiers: Modifiers| {
        let mut run = marked_log(every_row);
        wheel(&mut run, 1.0);
        let at = run.app.markers.get(3).expect("marked").at;
        let id = egui::Id::unique((what, at));
        run.ctx.memory_mut(|m| m.request_focus(id));
        run.frame(vec![]);
        wheel(&mut run, -1.0);
        assert_eq!(control_focused(&run), Some((3, what)), "kept");
        if !every_row {
            let drawn = notes_drawn(&run);
            assert!(!drawn.contains(&2) && !drawn.contains(&4), "{drawn:?}");
        }
        run.frame(vec![key(k, modifiers, false)]);
        for _ in 0..5 {
            run.frame(vec![]);
        }
        control_focused(&run)
    };
    let none = Modifiers::NONE;
    for what in ["marker_tag", "marker_note"] {
        for (k, modifiers) in [
            (Key::Tab, none),
            (Key::Tab, Modifiers::SHIFT),
            (Key::ArrowUp, none),
            (Key::ArrowDown, none),
        ] {
            let case = format!("{what}, {modifiers:?} {k:?}");
            let moved = after(false, what, k, modifiers);
            assert_eq!(moved, after(true, what, k, modifiers), "{case}");
        }
    }
    // Not all of them nowhere.
    assert_eq!(
        after(false, "marker_tag", Key::Tab, none),
        Some((3, "marker_note"))
    );
    assert_eq!(
        after(false, "marker_tag", Key::ArrowUp, none),
        Some((2, "marker_tag"))
    );
}

/// The phone's soft keyboard shortens the window under a focused note,
/// on a phone in portrait (the narrow layout, Touch density): the page
/// and the log bring the note back into view and keep it there. In a
/// window where the column scrolls under the keyboard and in a taller one
/// where the graph and the recording fit above it unscrolled, with
/// the recording panel at its default height or dragged taller, the note
/// on the newest reading or an older one, readings arriving or not.
#[test]
fn a_focused_note_stays_in_view_as_the_keyboard_opens() {
    let mut failures = Vec::new();
    for width in [457.0, 400.0] {
        for full in [940.0, 1140.0] {
            for recording_height in [120.0, 406.7] {
                for newest in [true, false] {
                    for live in [false, true] {
                        if let Err(e) =
                            note_with_keyboard(width, full, recording_height, newest, live)
                        {
                            let case = format!("{width} x {full}, recording {recording_height}");
                            failures.push(format!("{case}, newest {newest}, live {live}: {e}"));
                        }
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// One case of [`a_focused_note_stays_in_view_as_the_keyboard_opens`]:
/// a window `width` x `full` pt, as an S8+ in portrait is 457 x 940, the
/// keyboard taking 371 pt of it.
fn note_with_keyboard(
    width: f32,
    full: f32,
    recording_height: f32,
    newest: bool,
    live: bool,
) -> Result<(), String> {
    const KEYBOARD: f32 = 371.0;
    let mut settings = crate::settings::Settings {
        auto_connect: false,
        density: Some(crate::settings::Density::Touch),
        ..crate::settings::Settings::default()
    };
    settings.set_recording_heights(recording_height);
    let mut app = App::from_settings(settings, dmm_lib::Clock::real());
    let ctx = crate::app::styled_context();
    app.apply_density(&ctx);
    app.capture.recording.toggle(app.clock.now());
    let t0 = Instant::now();
    let mut sent = 0u64;
    let mut reading = |app: &mut App| {
        send(app, "DC V", t0 + Duration::from_millis(100 * sent));
        sent += 1;
    };
    for _ in 0..60 {
        reading(&mut app);
    }
    let row = if newest { 59 } else { 45 };
    let at = t0 + Duration::from_millis(100 * row);
    let number = app
        .markers
        .add(at, std::time::SystemTime::now(), "1.234 V".into())
        .expect("a new marker");
    app.marker_list.focus = Some(number);
    let note = egui::Id::unique(("marker_note", at));

    let mut time = 0.0;
    // The keyboard as a phone reports it: the window keeps its size and
    // the system's insets take its height off the bottom, the panels laid
    // out over what is left, as `App::ui` lays them.
    let mut frame = |app: &mut App, height: f32| {
        time += 1.0 / 60.0;
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, full))),
            time: Some(time),
            safe_area_insets: Some(egui::SafeAreaInsets(egui::epaint::MarginF32 {
                bottom: full - height,
                ..Default::default()
            })),
            ..Default::default()
        };
        crate::app::test_support::headless_run(&ctx, raw, |root| {
            let ctx = root.ctx().clone();
            // As `App::ui` decides on a phone.
            let settling = app.settle_after_resize(&ctx);
            crate::a11y::window_height_changed(&ctx, settling);
            let mut inset = root.new_child(egui::UiBuilder::new().max_rect(ctx.content_rect()));
            app.show_window(&mut inset, &ctx);
        });
    };
    // Where the note is, and whether all of it shows in a window
    // `height` tall.
    let shown = |height: f32| -> Result<(), String> {
        if ctx.memory(|m| m.focused()) != Some(note) {
            return Err("the note lost the focus".into());
        }
        let w = ctx
            .viewport(|v| v.this_pass.widgets.get(note).copied())
            .ok_or("the note wasn't drawn")?;
        let window = Rect::from_min_size(Pos2::ZERO, vec2(width, height));
        if !window.contains_rect(w.rect) || w.interact_rect.height() < w.rect.height() - 0.5 {
            return Err(format!(
                "the note at {:?} shows {:?} of it",
                w.rect, w.interact_rect
            ));
        }
        Ok(())
    };

    for i in 0..60 {
        if live && i % 6 == 0 {
            reading(&mut app);
        }
        frame(&mut app, full);
    }
    shown(full).map_err(|e| format!("before the keyboard, {e}"))?;
    // The keyboard comes up: the window's content is shorter at once.
    for i in 0..240 {
        if live && i % 6 == 0 {
            reading(&mut app);
        }
        frame(&mut app, full - KEYBOARD);
    }
    shown(full - KEYBOARD).map_err(|e| format!("with the keyboard, {e}"))
}
