use super::*;
use dmm_lib::measurement::{AuxValue, Elapsed, MeasuredValue};
use std::time::Duration;

/// A UT61E+ DC V reading on range 1 showing `display`, AUTO on.
fn make_measurement(display: &[u8; 7]) -> Measurement {
    dmm_lib::protocol::make_test_measurement(0x02, 0x01, display, (0, 0), (0, 0, 0))
}

/// The GUI's export never integrates — that is a CLI-only run mode.
fn layout(family_slots: usize, extra_slots: usize) -> CsvLayout {
    CsvLayout {
        family_slots,
        extra_slots,
        integral: false,
        markers: false,
    }
}

#[test]
fn recording_inactive_by_default() {
    let r = Recording::new();
    assert!(!r.is_active());
    assert_eq!(r.export_samples().len(), 0);
}

#[test]
fn recording_toggle_starts_and_stops() {
    let mut r = Recording::new();
    r.toggle(Instant::now());
    assert!(r.is_active());
    assert!(r.start_time.is_some());
    r.toggle(Instant::now());
    assert!(!r.is_active());
}

/// The panel counts session seconds, not real ones: on a scaled or
/// preseeded mock clock the duration has to match the samples it labels.
#[test]
fn duration_follows_the_instant_it_is_given() {
    let mut r = Recording::new();
    assert_eq!(r.duration_secs(Instant::now()), 0.0, "nothing recorded yet");

    let start = Instant::now();
    r.toggle(start);
    assert_eq!(r.duration_secs(start + Duration::from_secs(90)), 90.0);
    // A clock that went backwards reads as zero rather than panicking.
    assert_eq!(r.duration_secs(start - Duration::from_secs(1)), 0.0);
}

/// The history takes every sample, and keeps them through Record: the
/// recording is the samples from there on.
#[test]
fn record_keeps_the_history() {
    let mut r = Recording::new();
    let m = make_measurement(b"  1.234");
    assert_eq!(r.role(), BufferRole::History);
    r.push(&m, 0);
    r.push(&m, 0);
    assert_eq!(r.history_samples().len(), 2);
    assert_eq!(r.unexported_count(), 0, "the history never prompts");

    r.toggle(Instant::now()); // start
    assert_eq!(r.role(), BufferRole::Recording);
    assert_eq!(r.recording_samples().len(), 0);
    assert_eq!(r.history_samples().len(), 2, "the graph's, still");
    r.push(&m, 0);
    assert_eq!(r.recording_samples().len(), 1);
    assert_eq!(r.history_samples().len(), 3);
}

/// A stopped recording is kept as it is: later readings go to the
/// history only.
#[test]
fn a_stopped_recording_takes_no_samples() {
    let mut r = Recording::new();
    let m = make_measurement(b"  1.234");
    r.toggle(Instant::now()); // start
    r.push(&m, 0);
    r.toggle(Instant::now()); // stop
    assert_eq!(r.role(), BufferRole::Recording);
    assert!(!r.push(&m, 0));
    assert_eq!(r.recording_samples().len(), 1);
    assert_eq!(r.history_samples().len(), 2, "the history takes it");
}

/// A recording stopped before it captured anything has nothing to keep,
/// so Export… saves the history again.
#[test]
fn an_empty_recording_hands_the_buffer_back_to_the_history() {
    let mut r = Recording::new();
    let m = make_measurement(b"  1.234");
    r.toggle(Instant::now()); // start
    r.toggle(Instant::now()); // stop, nothing captured
    assert_eq!(r.role(), BufferRole::History);
    r.push(&m, 0);
    assert_eq!(r.export_samples().len(), 1);
}

/// The history drops its oldest sample at the bound, as the graph does;
/// a recording would stop there instead.
#[test]
fn the_history_drops_its_oldest_sample_at_the_bound() {
    let mut r = Recording::new();
    r.set_max_samples(3);
    let base = Instant::now();
    for i in 0..5 {
        let mut m = make_measurement(b"  1.234");
        m.timestamp = base + Duration::from_millis(i);
        assert!(!r.push(&m, 0), "the history never fills up");
    }
    let kept: Vec<Instant> = r
        .history_samples()
        .map(|s| s.measurement.timestamp)
        .collect();
    assert_eq!(
        kept,
        [2, 3, 4].map(|i| base + Duration::from_millis(i)),
        "the newest three"
    );
}

/// Lowering the bound under the history gives the samples up at once.
#[test]
fn lowering_the_bound_trims_the_history_now() {
    let mut r = Recording::new();
    let m = make_measurement(b"  1.234");
    for _ in 0..10 {
        r.push(&m, 0);
    }
    assert!(!r.set_max_samples(4), "no recording to stop");
    assert_eq!(r.history_samples().len(), 4);
    assert_eq!(r.store.len(), 4, "given up, not only hidden");
    assert!(!r.set_max_samples(100));
    assert_eq!(
        r.history_samples().len(),
        4,
        "raising it brings nothing back"
    );
}

/// The history holds what the graph does: a graph restarted on a reading
/// takes the samples before that reading with it, and keeps that one.
#[test]
fn trimming_keeps_the_reading_the_graph_restarted_on() {
    let mut r = Recording::new();
    let base = Instant::now();
    let mut wide = make_measurement(b"  1.234");
    wide.aux_values = vec![aux("Frequency", "50.01", "Hz")];
    for i in 0..4 {
        let mut m = if i == 0 {
            wide.clone()
        } else {
            make_measurement(b"  1.234")
        };
        m.timestamp = base + Duration::from_millis(i);
        r.push(&m, 0);
    }
    assert_eq!(r.max_aux_seen(), 1);
    r.trim_before(base + Duration::from_millis(2));
    assert_eq!(r.history_samples().len(), 2);
    assert_eq!(
        r.history_samples().next().map(|s| s.measurement.timestamp),
        Some(base + Duration::from_millis(2))
    );
    assert_eq!(r.max_aux_seen(), 0, "the widest sample went with the trim");
    r.trim_before(base + Duration::from_millis(10));
    assert_eq!(r.history_samples().len(), 0);
    assert!(r.store.is_empty(), "nothing else holds them");
}

/// Discarding a recording leaves its readings to the history, as long as
/// the graph holds them: Export… saves them from there.
#[test]
fn discarding_a_recording_keeps_its_readings_in_the_history() {
    let mut r = Recording::new();
    let m = make_measurement(b"  1.234");
    r.toggle(Instant::now());
    r.push(&m, 0);
    r.toggle(Instant::now()); // stop, one unexported sample kept
    let epoch = r.epoch();

    r.discard();
    assert_eq!(r.role(), BufferRole::History);
    assert!(!r.is_active());
    assert_eq!(r.export_samples().len(), 1, "the graph's, still");
    assert_eq!(r.unexported_count(), 0);
    assert_ne!(r.epoch(), epoch, "an export of it marks nothing now");
    r.push(&m, 0);
    assert_eq!(r.export_samples().len(), 2);
}

/// A recording outlives the graph's resets and its Clear.
#[test]
fn trimming_and_clearing_leave_a_recording_alone() {
    let mut r = Recording::new();
    let m = make_measurement(b"  1.234");
    r.toggle(Instant::now());
    r.push(&m, 0);
    r.trim_before(m.timestamp + Duration::from_secs(1));
    r.clear_history();
    assert_eq!(r.recording_samples().len(), 1);
    let epoch = r.epoch();

    r.toggle(Instant::now()); // stop, one sample kept
    r.clear_history();
    assert_eq!(r.recording_samples().len(), 1);
    assert_eq!(r.history_samples().len(), 0);
    assert_eq!(r.epoch(), epoch);
}

/// Clear drops the history, and with it the export's view of it.
#[test]
fn clearing_the_history_empties_it() {
    let mut r = Recording::new();
    let mut wide = make_measurement(b"  1.234");
    wide.aux_values = vec![aux("Frequency", "50.01", "Hz")];
    r.push(&wide, 0);
    r.clear_history();
    assert_eq!(r.history_samples().len(), 0);
    assert!(r.store.is_empty());
    assert_eq!(r.max_aux_seen(), 0);
}

/// `n` readings a millisecond apart from `base`, pushed.
fn push_at(r: &mut Recording, base: Instant, from: u64, n: u64) {
    for i in from..from + n {
        let mut m = make_measurement(b"  1.234");
        m.timestamp = base + Duration::from_millis(i);
        r.push(&m, 0);
    }
}

/// A graph restart mid-recording restarts the history; the recording
/// keeps its whole span, and the store holds both.
#[test]
fn a_restart_mid_recording_keeps_the_recording_whole() {
    let mut r = Recording::new();
    let base = Instant::now();
    push_at(&mut r, base, 0, 3);
    r.toggle(Instant::now());
    push_at(&mut r, base, 3, 4);
    r.trim_before(base + Duration::from_millis(5));
    assert_eq!(r.recording_samples().len(), 4);
    assert_eq!(r.history_samples().len(), 2);
    assert_eq!(r.store.len(), 4, "the pre-Record readings went");
}

/// Once the history leaves a stopped recording behind, the recording
/// moves out of the store, and the store holds the history only.
#[test]
fn a_stopped_recording_left_behind_moves_out() {
    let mut r = Recording::new();
    let base = Instant::now();
    r.toggle(Instant::now());
    push_at(&mut r, base, 0, 3);
    r.toggle(Instant::now()); // stop
    push_at(&mut r, base, 3, 3);
    r.trim_before(base + Duration::from_millis(4));
    assert!(matches!(r.span, Some(Span::Detached(_))));
    assert_eq!(r.recording_samples().len(), 3);
    assert_eq!(r.history_samples().len(), 2);
    assert_eq!(r.store.len(), 2, "the reading between went");
    assert!(r.holds(base + Duration::from_millis(1)));
    assert!(!r.holds(base + Duration::from_millis(3)));
    // Discarding it leaves the history as it was.
    r.discard();
    assert_eq!(r.export_samples().len(), 2);
}

/// Lowering the bound caps the history but keeps a stopped recording
/// whole.
#[test]
fn lowering_the_bound_keeps_a_stopped_recording_whole() {
    let mut r = Recording::new();
    let base = Instant::now();
    r.toggle(Instant::now());
    push_at(&mut r, base, 0, 100);
    r.toggle(Instant::now()); // stop
    push_at(&mut r, base, 100, 20);
    assert!(!r.set_max_samples(10), "nothing running to stop");
    assert_eq!(r.recording_samples().len(), 100);
    assert_eq!(r.history_samples().len(), 10);
    assert_eq!(r.store.len(), 10);
}

/// Discard loses only what the history no longer holds: samples the
/// graph still has stay for Export… to save as its readings.
#[test]
fn discard_loses_only_what_left_the_graph() {
    let mut r = Recording::new();
    let base = Instant::now();
    r.toggle(Instant::now());
    push_at(&mut r, base, 0, 5);
    r.toggle(Instant::now()); // stop
    let markers = Markers::default();
    assert_eq!(r.lost_on_discard(&markers), (0, 0), "the graph holds all");
    assert_eq!(r.unexported_count(), 5, "starting over would still ask");
    r.trim_before(base + Duration::from_millis(2));
    assert_eq!(r.lost_on_discard(&markers), (2, 0));
    r.mark_exported(r.epoch(), 1, Default::default());
    assert_eq!(
        r.lost_on_discard(&markers),
        (1, 0),
        "the first is in a file"
    );
    r.trim_before(base + Duration::from_millis(9));
    assert_eq!(r.lost_on_discard(&markers), (4, 0), "moved out, all left");
}

/// The history only ever starts later: a graph whose oldest point is
/// older than the history takes none of the cleared readings back.
#[test]
fn the_history_only_moves_forward() {
    let mut r = Recording::new();
    let base = Instant::now();
    push_at(&mut r, base, 0, 3);
    r.clear_history();
    push_at(&mut r, base, 3, 2);
    r.trim_before(base);
    assert_eq!(r.history_samples().len(), 2);
}

/// An export of a discarded recording, finishing after the next one
/// started, marks nothing of the new one.
#[test]
fn an_export_of_a_discarded_recording_marks_nothing() {
    let mut r = Recording::new();
    let base = Instant::now();
    r.toggle(Instant::now());
    push_at(&mut r, base, 0, 3);
    let exporting = r.epoch();
    r.toggle(Instant::now()); // stop
    r.discard();
    r.toggle(Instant::now());
    push_at(&mut r, base, 3, 2);
    r.mark_exported(exporting, 3, Default::default());
    assert_eq!(r.unexported_count(), 2);
}

/// A marked-readings export of a discarded recording saves no markers of
/// the one that took its place, and leaves the samples' count alone.
#[test]
fn a_marked_readings_export_of_another_recording_marks_nothing() {
    let mut r = Recording::new();
    let base = Instant::now();
    r.toggle(Instant::now());
    push_at(&mut r, base, 0, 3);
    let exporting = r.epoch();
    r.mark_markers_exported(r.epoch(), [7].into());
    assert_eq!(r.saved_markers, [7].into());
    assert_eq!(r.unexported_count(), 3, "the samples stay unexported");
    r.toggle(Instant::now()); // stop
    r.discard();
    r.toggle(Instant::now());
    r.mark_markers_exported(exporting, [8].into());
    assert!(r.saved_markers.is_empty(), "{:?}", r.saved_markers);
}

/// The pinned samples' timestamps, as milliseconds after `base`.
fn pinned_ms(r: &Recording, base: Instant) -> Vec<u64> {
    r.pinned_samples()
        .map(|s| (s.measurement.timestamp - base).as_millis() as u64)
        .collect()
}

/// A pinned history keeps its samples past the bound, moved out of the
/// store rather than holding the store open.
#[test]
fn a_pinned_history_outlives_the_bound() {
    let mut r = Recording::new();
    let base = Instant::now();
    r.set_max_samples(3);
    push_at(&mut r, base, 0, 3);
    assert_eq!(r.pin_export(), 3);
    push_at(&mut r, base, 3, 100);
    assert_eq!(pinned_ms(&r, base), [0, 1, 2]);
    assert!(matches!(r.pin, Some(ExportPin::Owned(_))));
    assert_eq!(r.store.len(), 3, "the store holds the history alone");
}

/// Clear restarts the history, not the export already asked for.
#[test]
fn a_pinned_history_survives_clear() {
    let mut r = Recording::new();
    let base = Instant::now();
    push_at(&mut r, base, 0, 3);
    r.pin_export();
    r.clear_history();
    assert_eq!(pinned_ms(&r, base), [0, 1, 2]);
    r.unpin_export();
    assert!(r.store.is_empty());
}

/// A new meter restarts the history past the pinned samples; they move
/// out and stay whole.
#[test]
fn a_pinned_history_survives_a_new_meter() {
    let mut r = Recording::new();
    let base = Instant::now();
    push_at(&mut r, base, 0, 3);
    r.pin_export();
    push_at(&mut r, base, 3, 2);
    r.trim_before(base + Duration::from_millis(4));
    assert_eq!(pinned_ms(&r, base), [0, 1, 2]);
    assert!(matches!(r.pin, Some(ExportPin::Owned(_))));
    assert_eq!(r.store.len(), 1);
}

/// A recording started after a history pin moves out without taking the
/// pinned samples with it.
#[test]
fn a_history_pin_survives_a_recording_moving_out() {
    let mut r = Recording::new();
    let base = Instant::now();
    push_at(&mut r, base, 0, 3);
    r.pin_export();
    r.toggle(Instant::now());
    push_at(&mut r, base, 3, 2);
    r.toggle(Instant::now()); // stop
    r.clear_history();
    assert!(matches!(r.span, Some(Span::Detached(_))));
    assert_eq!(pinned_ms(&r, base), [0, 1, 2]);
    let recorded: Vec<u64> = r
        .recording_samples()
        .map(|s| (s.measurement.timestamp - base).as_millis() as u64)
        .collect();
    assert_eq!(recorded, [3, 4]);
}

/// Discard hands a pinned recording to its export, in the store or
/// moved out, and leaves the history as it was.
#[test]
fn discard_hands_a_pinned_recording_to_the_export() {
    // In the store: the history still holds it.
    let mut r = Recording::new();
    let base = Instant::now();
    r.toggle(Instant::now());
    push_at(&mut r, base, 0, 3);
    r.toggle(Instant::now()); // stop
    r.pin_export();
    r.discard();
    assert_eq!(pinned_ms(&r, base), [0, 1, 2]);
    assert_eq!(r.history_samples().len(), 3);
    r.unpin_export();
    assert_eq!(r.store.len(), 3, "the history's, still");

    // Moved out, as the history left it behind.
    let mut r = Recording::new();
    r.toggle(Instant::now());
    push_at(&mut r, base, 0, 3);
    r.toggle(Instant::now()); // stop
    push_at(&mut r, base, 3, 3);
    r.trim_before(base + Duration::from_millis(4));
    assert!(matches!(r.span, Some(Span::Detached(_))));
    r.pin_export();
    r.discard();
    assert_eq!(pinned_ms(&r, base), [0, 1, 2]);
    assert_eq!(r.history_samples().len(), 2);
    r.unpin_export();
    assert_eq!(r.store.len(), 2);
}

/// A recording that ran on after the click is handed over as long as
/// it was then.
#[test]
fn a_detached_recording_is_handed_over_at_its_click_length() {
    let mut r = Recording::new();
    let base = Instant::now();
    r.toggle(Instant::now());
    push_at(&mut r, base, 0, 3);
    r.pin_export();
    push_at(&mut r, base, 3, 2);
    r.toggle(Instant::now()); // stop
    push_at(&mut r, base, 5, 1);
    r.trim_before(base + Duration::from_millis(5));
    assert!(matches!(r.span, Some(Span::Detached(_))));
    r.discard();
    assert_eq!(pinned_ms(&r, base), [0, 1, 2]);
}

/// Record again replaces the recording, not what the export pinned.
#[test]
fn record_again_keeps_the_click_time_recording() {
    let mut r = Recording::new();
    let base = Instant::now();
    r.toggle(Instant::now());
    push_at(&mut r, base, 0, 3);
    r.pin_export();
    push_at(&mut r, base, 3, 2);
    r.toggle(Instant::now()); // stop
    r.toggle(Instant::now()); // a new recording
    assert_eq!(pinned_ms(&r, base), [0, 1, 2]);
    assert_eq!(r.recording_samples().len(), 0);
}

/// Unpinning gives back what only the export held.
#[test]
fn unpinning_drops_what_nobody_holds() {
    let mut r = Recording::new();
    let base = Instant::now();
    push_at(&mut r, base, 0, 3);
    r.pin_export();
    push_at(&mut r, base, 3, 2);
    r.trim_before(base + Duration::from_millis(2));
    assert_eq!(r.store.len(), 5, "the pinned samples are still in it");
    r.unpin_export();
    assert!(!r.is_pinned());
    assert_eq!(r.store.len(), r.history_samples().len());
    assert_eq!(r.store.len(), 3);
}

#[test]
fn recording_toggle_clears_previous() {
    let mut r = Recording::new();
    r.toggle(Instant::now());
    let m = make_measurement(b"  1.234");
    r.push(&m, 0);
    r.push(&m, 0);
    assert_eq!(r.recording_samples().len(), 2);

    r.toggle(Instant::now()); // stop
    r.toggle(Instant::now()); // start again — should clear
    assert_eq!(r.recording_samples().len(), 0);
    assert_eq!(r.history_samples().len(), 2, "the graph's, still");
}

/// The Record button clears the buffer, so this is what decides whether
/// pressing it would destroy data that exists nowhere else.
#[test]
fn unexported_count_tracks_samples_since_the_last_export() {
    let mut r = Recording::new();
    let m = make_measurement(b"  1.234");

    assert_eq!(r.unexported_count(), 0, "empty buffer has nothing to lose");

    r.toggle(Instant::now());
    for _ in 0..3 {
        r.push(&m, 0);
    }
    assert_eq!(r.unexported_count(), 3);

    r.mark_exported(r.epoch(), 3, Default::default());
    assert_eq!(r.unexported_count(), 0);

    r.push(&m, 0);
    assert_eq!(r.unexported_count(), 1, "samples after an export count");
}

/// An export writes a snapshot; samples captured while it ran are not in
/// that file and must not be counted as saved.
#[test]
fn samples_arriving_during_an_export_stay_unexported() {
    let mut r = Recording::new();
    let m = make_measurement(b"  1.234");
    r.toggle(Instant::now());
    for _ in 0..5 {
        r.push(&m, 0);
    }
    // Export snapshots 5, two more arrive before it completes.
    r.push(&m, 0);
    r.push(&m, 0);
    r.mark_exported(r.epoch(), 5, Default::default());
    assert_eq!(r.unexported_count(), 2);
}

#[test]
fn starting_a_new_recording_resets_the_export_mark() {
    let mut r = Recording::new();
    let m = make_measurement(b"  1.234");
    r.toggle(Instant::now());
    r.push(&m, 0);
    r.mark_exported(r.epoch(), 1, Default::default());
    r.toggle(Instant::now()); // stop
    r.toggle(Instant::now()); // start again — buffer cleared
    assert_eq!(r.unexported_count(), 0);
    r.push(&m, 0);
    assert_eq!(r.unexported_count(), 1, "new samples are unexported again");
}

/// An export still open when the next recording started wrote the old
/// samples, not the new ones — marking them saved would let Record
/// discard them without asking.
#[test]
fn an_export_of_an_earlier_recording_marks_nothing() {
    let mut r = Recording::new();
    let m = make_measurement(b"  1.234");
    r.toggle(Instant::now());
    for _ in 0..3 {
        r.push(&m, 0);
    }
    let exporting = r.epoch();
    r.toggle(Instant::now()); // stop
    r.toggle(Instant::now()); // start again while the dialog is open
    assert_ne!(r.epoch(), exporting, "a new recording is a new epoch");
    for _ in 0..2 {
        r.push(&m, 0);
    }
    r.mark_exported(exporting, 3, Default::default());
    assert_eq!(r.unexported_count(), 2);
}

/// A stale count from a bigger previous buffer must not mask real data.
#[test]
fn export_mark_cannot_exceed_the_buffer() {
    let mut r = Recording::new();
    let m = make_measurement(b"  1.234");
    r.toggle(Instant::now());
    r.push(&m, 0);
    r.mark_exported(r.epoch(), 99, Default::default());
    assert_eq!(r.unexported_count(), 0);
    r.push(&m, 0);
    assert_eq!(r.unexported_count(), 1);
}

#[test]
fn recording_auto_stops_when_full() {
    let mut r = Recording::new();
    r.toggle(Instant::now());
    // A bound of its own, so the test doesn't buffer half a million
    // samples to prove the stop.
    r.set_max_samples(100);
    let m = make_measurement(b"  1.234");
    // Fill to one below capacity
    for _ in 0..99 {
        assert!(!r.push(&m, 0));
        assert!(r.is_active());
    }
    // The push that hits capacity should auto-stop and return true
    assert!(r.push(&m, 0));
    assert!(!r.is_active());
    assert_eq!(r.recording_samples().len(), 100);
    assert!(r.is_full());
}

#[test]
fn recording_push_after_auto_stop_is_noop() {
    let mut r = Recording::new();
    r.toggle(Instant::now());
    r.set_max_samples(100);
    let m = make_measurement(b"  1.234");
    for _ in 0..100 {
        r.push(&m, 0);
    }
    assert!(!r.is_active());
    // Further pushes should be no-ops
    assert!(!r.push(&m, 0));
    assert_eq!(r.recording_samples().len(), 100);
}

/// Lowering the Buffer size setting under a running recording ends it —
/// and keeps every sample it had already captured, which is the whole
/// point of a recording being separate from the graph's history.
#[test]
fn recording_lowering_the_cap_below_the_buffer_auto_stops() {
    let mut r = Recording::new();
    r.toggle(Instant::now());
    let m = make_measurement(b"  1.234");
    for _ in 0..50 {
        r.push(&m, 0);
    }
    assert!(
        r.set_max_samples(20),
        "the running capture had to be stopped"
    );
    assert!(!r.is_active());
    assert_eq!(
        r.recording_samples().len(),
        50,
        "captured samples are never discarded"
    );
    assert!(r.is_full());
}

#[test]
fn recording_raising_the_cap_keeps_it_running() {
    let mut r = Recording::new();
    r.toggle(Instant::now());
    r.set_max_samples(100);
    let m = make_measurement(b"  1.234");
    for _ in 0..50 {
        r.push(&m, 0);
    }
    assert!(!r.set_max_samples(1_000));
    assert!(r.is_active());
    assert!(!r.is_full());
    assert!(!r.push(&m, 0));
    assert_eq!(r.recording_samples().len(), 51);
}

#[test]
fn sample_from_measurement() {
    let m = make_measurement(b"  5.678");
    let s = Sample::from_measurement(&m, 0);
    assert_eq!(s.measurement.mode, "DC V");
    assert_eq!(s.measurement.value_display_str(), "5.678");
    assert_eq!(s.measurement.unit, "V");
}

/// The wire bytes are what a replay export writes, so a buffered sample
/// has to keep the frame it was decoded from.
#[test]
fn stored_samples_keep_the_meters_frame() {
    let m = make_measurement(b"  1.234");
    assert!(
        !m.raw_payload.is_empty(),
        "fixture should carry wire bytes to begin with"
    );
    let s = Sample::from_measurement(&m, 0);
    assert_eq!(s.measurement.raw_payload, m.raw_payload);
}

#[test]
fn render_csv_has_header_and_one_row_per_sample() {
    // Each sample its own time and digits, so a row written from
    // another sample, or with another time, shows.
    let wall = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_788_343_200);
    let samples: VecDeque<Sample> = [b"  5.678", b"  5.679", b" -0.012"]
        .iter()
        .zip(0u64..)
        .map(|(display, i)| {
            let mut m = make_measurement(display);
            m.wall_time = wall + Duration::from_millis(250 * i);
            Sample::from_measurement(&m, 0)
        })
        .collect();

    let bytes = render_csv(samples.iter(), &[], Rows::All, "UNI-T UT61E+", layout(0, 0)).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    let lines: Vec<&str> = text.lines().collect();

    assert_eq!(lines[0], "# device: UNI-T UT61E+");
    assert_eq!(lines[1], "timestamp,mode,value,unit,range,flags");
    assert_eq!(lines.len(), 5, "header + column row + 3 samples");
    for ((line, sample), value) in lines[2..]
        .iter()
        .zip(&samples)
        .zip(["5.678", "5.679", "-0.012"])
    {
        let ts = dmm_shared::export::timestamp(sample.wall_time);
        assert_eq!(*line, format!("{ts},DC V,{value},V,22V,AUTO"));
    }
}

#[test]
fn render_csv_of_an_empty_buffer_is_just_the_headers() {
    let bytes = render_csv(VecDeque::new().iter(), &[], Rows::All, "mock", layout(0, 0)).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    assert_eq!(text.lines().count(), 2);
}

/// A single-display export is the one file both binaries write, so its
/// header line is pinned to the same string the CLI asserts in
/// `csv_header_names_one_group_per_aux_slot` — renaming a column in one
/// exporter alone breaks a test.
#[test]
fn gui_and_cli_single_display_headers_agree() {
    let bytes = render_csv(VecDeque::new().iter(), &[], Rows::All, "mock", layout(0, 0)).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    assert_eq!(
        text.lines().nth(1).unwrap(),
        "timestamp,mode,value,unit,range,flags"
    );
}

/// Sub-value fixture in the shape the protocols produce: digits in
/// `display_raw`, unit left empty when it matches the main reading's.
fn aux(label: &'static str, display: &str, unit: &'static str) -> AuxValue {
    AuxValue {
        label: label.into(),
        value: MeasuredValue::Normal(display.trim().parse().unwrap_or(0.0)),
        unit: unit.into(),
        display_raw: Some(display.to_string()),
        elapsed_secs: None,
    }
}

/// The column layout is fixed for the whole file, so a reading with
/// fewer sub-values than the family can send has to leave the trailing
/// slots empty rather than shortening the row.
#[test]
fn render_csv_pads_missing_aux_slots() {
    let mut m = make_measurement(b"  5.678");
    m.aux_values = vec![
        aux("Frequency", "50.01", "Hz"),
        aux("Period", "20.00", "ms"),
    ];
    let s = Sample::from_measurement(&m, 0);

    let bytes = render_csv(
        VecDeque::from([s]).iter(),
        &[],
        Rows::All,
        "UNI-T UT181A",
        layout(4, 0),
    )
    .unwrap();
    let text = String::from_utf8(bytes).unwrap();
    let lines: Vec<&str> = text.lines().collect();

    assert_eq!(
        lines[1],
        "timestamp,mode,value,unit,range,flags,\
         aux1_label,aux1_value,aux1_unit,aux2_label,aux2_value,aux2_unit,\
         aux3_label,aux3_value,aux3_unit,aux4_label,aux4_value,aux4_unit"
    );
    assert!(
        lines[2].ends_with(",Frequency,50.01,Hz,Period,20.00,ms,,,,,,"),
        "got {:?}",
        lines[2]
    );
    assert_eq!(
        lines[1].split(',').count(),
        lines[2].split(',').count(),
        "every row must have as many fields as the header"
    );
}

/// Protocols leave a sub-value's unit empty when it measures the same
/// quantity as the main reading (MIN/MAX). The export has to fill it in,
/// or the column reads as unitless.
#[test]
fn render_csv_resolves_empty_aux_unit_to_main() {
    let mut m = make_measurement(b"  5.678");
    let mut max = aux("Max", "5.9010", "");
    max.elapsed_secs = Some(Elapsed::At(12));
    m.aux_values = vec![max];
    let s = Sample::from_measurement(&m, 0);

    let bytes = render_csv(
        VecDeque::from([s]).iter(),
        &[],
        Rows::All,
        "UNI-T UT181A",
        layout(1, 0),
    )
    .unwrap();
    let text = String::from_utf8(bytes).unwrap();
    let row = text.lines().nth(2).unwrap();
    assert!(row.ends_with(",Max,5.9010,V"), "got {row:?}");
}

/// A row carrying more sub-values than the declared slot count must be
/// truncated, not allowed to push extra fields past the header.
#[test]
fn render_csv_truncates_extra_aux_values() {
    let mut m = make_measurement(b"  5.678");
    m.aux_values = vec![
        aux("Frequency", "50.01", "Hz"),
        aux("Period", "20.00", "ms"),
    ];
    let s = Sample::from_measurement(&m, 0);

    let bytes = render_csv(
        VecDeque::from([s]).iter(),
        &[],
        Rows::All,
        "mock",
        layout(1, 0),
    )
    .unwrap();
    let text = String::from_utf8(bytes).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert!(
        lines[2].ends_with(",Frequency,50.01,Hz"),
        "got {:?}",
        lines[2]
    );
    assert_eq!(lines[1].split(',').count(), lines[2].split(',').count());
}

/// A transform's `Raw` is appended after whatever sub-values the meter
/// sent, so with a single shared slot count it slid between `aux1` and
/// `aux3` as the meter changed mode mid-file — three quantities in one
/// column. The trailing extra group pins it.
///
/// A row recorded before the scale was switched on carries no `Raw`, and
/// says so through its own `extra_aux`: its Frequency stays in `aux1`
/// rather than being mistaken for the appended sub-value and filed under
/// the `Raw` column.
#[test]
fn render_csv_pins_appended_sub_values_to_the_trailing_group() {
    // Recorded before the scale: the meter's Frequency, no Raw.
    let mut before = make_measurement(b"  5.678");
    before.aux_values = vec![aux("Frequency", "50.01", "Hz")];

    // Scale on, meter in a mode with no sub-values of its own.
    let mut bare = make_measurement(b"  5.678");
    bare.aux_values = vec![aux("Raw", "0.05678", "")];

    // Scale on, meter sending both of its sub-values.
    let mut wide = make_measurement(b"  5.678");
    wide.aux_values = vec![
        aux("Frequency", "50.01", "Hz"),
        aux("Period", "20.00", "ms"),
        aux("Raw", "0.05678", ""),
    ];

    let samples: VecDeque<Sample> = [(&before, 0), (&bare, 1), (&wide, 1)]
        .into_iter()
        .map(|(m, extra)| Sample::from_measurement(m, extra))
        .collect();

    let bytes = render_csv(samples.iter(), &[], Rows::All, "UNI-T UT181A", layout(2, 1)).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    let lines: Vec<&str> = text.lines().collect();

    assert_eq!(
        lines[1],
        "timestamp,mode,value,unit,range,flags,\
         aux1_label,aux1_value,aux1_unit,aux2_label,aux2_value,aux2_unit,\
         aux3_label,aux3_value,aux3_unit"
    );
    assert!(
        lines[2].ends_with(",Frequency,50.01,Hz,,,,,,"),
        "recorded before the scale — Frequency in aux1, Raw group empty: {:?}",
        lines[2]
    );
    assert!(
        lines[3].ends_with(",,,,,,,Raw,0.05678,V"),
        "no meter sub-values, Raw still third: {:?}",
        lines[3]
    );
    assert!(
        lines[4].ends_with(",Frequency,50.01,Hz,Period,20.00,ms,Raw,0.05678,V"),
        "two meter sub-values, Raw still third: {:?}",
        lines[4]
    );
    for row in &lines[2..] {
        assert_eq!(
            lines[1].split(',').count(),
            row.split(',').count(),
            "every row must have as many fields as the header"
        );
    }
}

/// The export sizes its columns from the device profile, but a capture
/// outlives the connection — this floor keeps an unplugged meter's
/// sub-values in the file, and must not leak into the next recording.
#[test]
fn max_aux_seen_tracks_the_widest_sample_and_resets_on_start() {
    let mut r = Recording::new();
    let plain = make_measurement(b"  1.234");
    let mut wide = make_measurement(b"  1.234");
    wide.aux_values = vec![
        aux("Frequency", "50.01", "Hz"),
        aux("Period", "20.00", "ms"),
    ];

    assert_eq!(r.max_aux_seen(), 0);
    r.toggle(Instant::now());
    r.push(&plain, 0);
    assert_eq!(r.max_aux_seen(), 0);
    r.push(&wide, 0);
    assert_eq!(r.max_aux_seen(), 2);
    r.push(&plain, 0);
    assert_eq!(r.max_aux_seen(), 2, "the widest sample wins, not the last");

    r.toggle(Instant::now()); // stop
    assert_eq!(r.max_aux_seen(), 2, "still exportable after stopping");
    r.toggle(Instant::now()); // start again — buffer cleared
    assert_eq!(r.max_aux_seen(), 0);
}

#[test]
fn a_sample_keeps_the_readings_wall_time() {
    let mut m = make_measurement(b"  1.000");
    m.wall_time = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_790_000_000);
    let s = Sample::from_measurement(&m, 0);
    assert_eq!(s.wall_time, m.wall_time);
}

/// Three frames 250 ms apart, as the buffer would hold them.
fn replay_samples() -> VecDeque<Sample> {
    let base = Instant::now();
    let wall = std::time::SystemTime::now();
    (0..3)
        .map(|i| {
            let mut m = make_measurement(b"  1.234");
            m.timestamp = base + Duration::from_millis(250 * i);
            m.wall_time = wall + Duration::from_millis(250 * i);
            Sample::from_measurement(&m, 0)
        })
        .collect()
}

/// What the GUI writes has to be what `--replay` reads, down to the date
/// format the binaries turn into a clock origin — the library keeps the
/// `# recorded:` line verbatim and never looks at it.
#[test]
fn render_replay_round_trips_through_the_parser() {
    let samples = replay_samples();
    let text = render_replay(
        samples.iter(),
        &[],
        "ut61eplus",
        Some("UT61E+"),
        Some(dmm_lib::transport::Link::Bluetooth),
        None,
        None,
    )
    .expect("frames with wire bytes");

    let replay = dmm_lib::replay::Replay::parse(&text).expect("a well-formed recording");
    assert_eq!(replay.device.id, "ut61eplus");
    assert_eq!(replay.model.as_deref(), Some("UT61E+"));
    // The link the session was on, so playing the file back says so too.
    assert_eq!(replay.link, Some(dmm_lib::transport::Link::Bluetooth));
    assert_eq!(replay.duration(), Duration::from_millis(500));
    dmm_shared::wall_time::parse(&replay.recorded)
        .expect("`# recorded:` is what --replay parses as a clock origin");

    // Offsets run from the first frame, whatever session time it landed
    // at, and carry the frame the meter actually sent.
    let lines: Vec<&str> = text.lines().filter(|l| !l.starts_with('#')).collect();
    assert_eq!(lines.len(), 3);
    assert!(
        lines[0].starts_with("0 02 31 20 20 31 2E 32 33 34"),
        "{:?}",
        lines[0]
    );
    assert!(lines[1].starts_with("250 "), "{:?}", lines[1]);
    assert!(lines[2].starts_with("500 "), "{:?}", lines[2]);
}

/// A replay export, byte for byte: header, view line, each frame at its
/// offset from the first and each marker after its frame.
#[test]
fn render_replay_writes_these_bytes() {
    let (samples, markers) = marked_samples();
    let marked: Vec<&Marker> = markers.iter().collect();
    let text = render_replay(
        samples.iter(),
        &marked,
        "ut61eplus",
        Some("UT61E+"),
        Some(dmm_lib::transport::Link::Bluetooth),
        None,
        Some("{\"window\":30.0}"),
    )
    .expect("frames");
    let recorded = dmm_shared::replay::recorded_text(samples[0].wall_time);
    let frame = "02 31 20 20 31 2E 32 33 34 00 00 30 30 30";
    assert_eq!(
        text,
        format!(
            "# dmm-replay 1\n\
             # device: ut61eplus\n\
             # recorded: {recorded}\n\
             # model: UT61E+\n\
             # link: Bluetooth\n\
             # view: {{\"window\":30.0}}\n\
             0 {frame}\n\
             250 {frame}\n\
             # marker: 250 4 load on, 2.2 \u{3a9}\n\
             500 {frame}\n\
             # marker: 500 7 \n"
        )
    );
}

/// The `# model:` line is optional, and a meter that never named itself
/// must not produce an empty one the parser would have to skip.
#[test]
fn render_replay_leaves_out_an_unknown_model() {
    let text = render_replay(
        replay_samples().iter(),
        &[],
        "ut61eplus",
        None,
        None,
        None,
        None,
    )
    .expect("frames");
    assert!(!text.contains("# model:"), "{text}");
    assert!(!text.contains("# link:"), "{text}");
    assert_eq!(
        dmm_lib::replay::Replay::parse(&text).expect("parses").model,
        None
    );
}

/// The mock synthesises its readings, so its samples carry no frame. A
/// file of empty sample lines would not parse back — refuse it here, where
/// the caller can still say so.
#[test]
fn render_replay_refuses_a_sample_without_a_frame() {
    let mut samples = replay_samples();
    samples[1].measurement.raw_payload = Vec::new();
    assert!(render_replay(samples.iter(), &[], "ut61eplus", None, None, None, None).is_none());
    assert!(
        render_replay(
            VecDeque::new().iter(),
            &[],
            "ut61eplus",
            None,
            None,
            None,
            None
        )
        .is_none()
    );
}

/// A replay file writes each marker after its sample, at that sample's
/// offset, and reads them back.
#[test]
fn render_replay_keeps_the_markers() {
    let (samples, markers) = marked_samples();
    let marked: Vec<&Marker> = markers.iter().collect();
    let text = render_replay(samples.iter(), &marked, "ut61eplus", None, None, None, None)
        .expect("frames");
    let replay = dmm_lib::replay::Replay::parse(&text).expect("parses");
    let saved: Vec<(u128, u32, &str)> = replay
        .markers
        .iter()
        .map(|m| (m.offset.as_millis(), m.number, m.note.as_str()))
        .collect();
    assert_eq!(saved, [(250, 4, "load on, 2.2 \u{3a9}"), (500, 7, "")]);
}

/// The layout of a file carrying markers.
fn marked_layout() -> CsvLayout {
    CsvLayout {
        markers: true,
        ..layout(0, 0)
    }
}

/// Markers on samples 2 and 3 of three, numbered 4 and 7.
fn marked_samples() -> (VecDeque<Sample>, Vec<Marker>) {
    let samples = replay_samples();
    let marker = |i: usize, number, note: &str| Marker {
        at: samples[i].measurement.timestamp,
        number,
        note: note.to_string(),
        wall_time: samples[i].wall_time,
        reading: String::new(),
    };
    let markers = vec![marker(1, 4, "load on, 2.2 \u{3a9}"), marker(2, 7, "")];
    (samples, markers)
}

/// The marker columns close the header; a marked row carries its number
/// and note (quoted, for the comma), an unmarked one leaves them empty.
#[test]
fn render_csv_writes_each_marker_on_its_sample() {
    let (samples, markers) = marked_samples();
    let marked: Vec<&Marker> = markers.iter().collect();
    let bytes = render_csv(
        samples.iter(),
        &marked,
        Rows::All,
        "UNI-T UT61E+",
        marked_layout(),
    )
    .unwrap();
    let text = String::from_utf8(bytes).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines[1],
        "timestamp,mode,value,unit,range,flags,marker,note"
    );
    assert!(lines[2].ends_with(",,"), "{:?}", lines[2]);
    assert!(
        lines[3].ends_with(",4,\"load on, 2.2 \u{3a9}\""),
        "{:?}",
        lines[3]
    );
    assert!(lines[4].ends_with(",7,"), "{:?}", lines[4]);
    let mut reader = csv::ReaderBuilder::new()
        .comment(Some(b'#'))
        .from_reader(text.as_bytes());
    let width = reader.headers().unwrap().len();
    for record in reader.records() {
        assert_eq!(
            record.unwrap().len(),
            width,
            "every row as wide as the header"
        );
    }
}

/// A marker on no sample of the file is skipped, not written onto the
/// next sample.
#[test]
fn a_marker_between_samples_lands_on_none() {
    let (samples, mut markers) = marked_samples();
    markers[0].at -= std::time::Duration::from_millis(1);
    let marked: Vec<&Marker> = markers.iter().collect();
    let bytes = render_csv(
        samples.iter(),
        &marked,
        Rows::All,
        "UNI-T UT61E+",
        marked_layout(),
    )
    .unwrap();
    let text = String::from_utf8(bytes).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[3].ends_with(",,"), "{:?}", lines[3]);
    assert!(lines[4].ends_with(",7,"), "{:?}", lines[4]);
}

#[test]
fn render_json_writes_each_marker_on_its_sample() {
    let (samples, markers) = marked_samples();
    let marked: Vec<&Marker> = markers.iter().collect();
    let bytes = render_json(
        samples.iter(),
        &marked,
        Rows::All,
        "UNI-T UT61E+",
        false,
        None,
    )
    .unwrap();
    let text = String::from_utf8(bytes).unwrap();
    let lines: Vec<serde_json::Value> = text
        .lines()
        .skip(1)
        .map(|l| serde_json::from_str(l).expect("a JSON object"))
        .collect();
    assert!(lines[0].get("marker").is_none());
    assert_eq!(lines[1]["marker"], 4);
    assert_eq!(lines[1]["note"], "load on, 2.2 \u{3a9}");
    assert_eq!(lines[2]["marker"], 7);
    assert_eq!(lines[2]["note"], "");
}

/// The buffer finds its samples by time, and `marked` keeps only the
/// markers on them.
#[test]
fn marked_keeps_the_markers_on_buffered_samples() {
    let (samples, mut markers) = marked_samples();
    let mut r = Recording::new();
    r.store = samples;
    r.history_start = Some(0);
    markers[1].at += std::time::Duration::from_secs(9);
    let marked: Vec<u32> = r.marked(markers.iter()).iter().map(|m| m.number).collect();
    assert_eq!(marked, [4]);
}

/// The export and `dmm-cli read --format json` cannot drift, because both
/// are these two calls into `dmm_shared::export` — so this checks the
/// document the GUI builds around them, not the objects themselves.
#[test]
fn render_json_is_the_metadata_line_and_one_object_per_sample() {
    let mut samples = replay_samples();
    samples.truncate(2);
    let view = Some(r#"{"window":30.0}"#);
    let bytes = render_json(samples.iter(), &[], Rows::All, "UNI-T UT61E+", true, view).unwrap();
    let text = String::from_utf8(bytes).unwrap();

    let mut expected = dmm_shared::export::metadata_line("UNI-T UT61E+", view).into_bytes();
    assert!(
        text.starts_with(r#"{"_metadata":{"device":"UNI-T UT61E+","view":{"window":30.0}}}"#),
        "{text}"
    );
    for s in &samples {
        expected.push(b'\n');
        dmm_shared::export::write_measurement_json(
            &mut expected,
            &s.measurement,
            &dmm_shared::export::timestamp(s.wall_time),
            true,
            None,
            None,
        )
        .unwrap();
    }
    expected.push(b'\n');
    assert_eq!(text.as_bytes(), expected);

    // And every line of it is a JSON object, as a script reading it
    // line by line expects.
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 3);
    for line in lines {
        let v: serde_json::Value = serde_json::from_str(line).expect("a JSON object per line");
        assert!(v.is_object(), "{line}");
    }
    assert!(lines_hold_the_reading(&text), "{text}");
}

/// A JSON export of a long buffer is rendered on the UI thread, as a CSV
/// one is, so it must cost about what a CSV one does — building a `Value`
/// tree per reading made it over ten times as slow.
#[test]
#[ignore = "timing-sensitive; run with --release"]
fn a_json_export_costs_about_what_a_csv_one_does() {
    let base = Instant::now();
    let samples: VecDeque<Sample> = (0..200_000u64)
        .map(|i| {
            let mut m = make_measurement(b"  1.234");
            m.timestamp = base + Duration::from_millis(100 * i);
            Sample::from_measurement(&m, 0)
        })
        .collect();

    let start = Instant::now();
    let csv = render_csv(samples.iter(), &[], Rows::All, "UNI-T UT61E+", layout(0, 0)).unwrap();
    let csv_time = start.elapsed();
    let start = Instant::now();
    let json = render_json(samples.iter(), &[], Rows::All, "UNI-T UT61E+", false, None).unwrap();
    let json_time = start.elapsed();

    let ratio = json_time.as_secs_f64() / csv_time.as_secs_f64().max(1e-9);
    println!(
        "200K samples: CSV {csv_time:?} ({} B), JSON {json_time:?} ({} B), ratio {ratio:.2}x",
        csv.len(),
        json.len()
    );
    assert!(ratio < 3.0, "a JSON export costs {ratio:.1}x a CSV one");
}

/// The fields a reader of the GUI's JSON would look for, on the line the
/// first sample wrote.
fn lines_hold_the_reading(text: &str) -> bool {
    let Some(first) = text.lines().nth(1) else {
        return false;
    };
    let v: serde_json::Value = serde_json::from_str(first).expect("a JSON object");
    v["mode"] == "DC V" && v["value"] == 1.234 && v["unit"] == "V" && v["experimental"] == true
}
