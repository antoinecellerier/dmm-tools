//! The drawn traces kept between frames (`traces.rs`). That a kept one is
//! never stale is checked in every other test too, on each frame that draws
//! the readings of the one before (`Graph::take_traces`).

use super::*;

/// Every way readings change is drawn in the next frame: what was kept
/// from the last one is worked out again.
#[test]
fn a_change_to_the_readings_is_drawn() {
    type Change = (&'static str, fn(&mut Graph, Instant));
    let changes: [Change; 7] = [
        ("a reading", |g, t| {
            g.push_sample(sample(Some(2.0), t, "DC V", "V"))
        }),
        ("a decade step", |g, t| {
            g.push_sample(sample(Some(900.0), t, "DC V", "mV"))
        }),
        ("an overload", |g, t| g.push_break(t)),
        ("a word", |g, t| g.push_no_reading(t)),
        ("a lost link", |g, _| g.push_data_loss()),
        ("a lower bound", |g, _| g.set_max_points(5)),
        ("a clear", |g, _| g.clear()),
    ];
    for (name, change) in changes {
        let ctx = crate::app::styled_context();
        let mut g = Graph::new();
        let t0 = Instant::now();
        for i in 0..20 {
            let t = t0 + Duration::from_millis(100 * i);
            g.push_sample(sample(Some(1.0 + i as f64), t, "DC V", "V"));
        }
        graph_frame(&mut g, &ctx, vec![]);
        let before = g.revision;
        change(&mut g, t0 + Duration::from_secs(2));
        assert!(g.revision > before, "{name}");
        graph_frame(&mut g, &ctx, vec![]);
        let kept = g.traces.take().expect("drawn");
        assert_eq!(kept.key.revision, g.revision, "{name}");
        assert_eq!(g.build_traces(kept.key.clone()), kept, "{name}");
    }
}

/// A frame over the readings of the last one — the pointer moving over a
/// paused meter or an imported file — doesn't go through them again,
/// however many are in view.
#[test]
#[ignore = "timing-sensitive; run with --release"]
fn a_still_frame_costs_the_same_however_many_readings_are_in_view() {
    fn measure(points: u64) -> Duration {
        let ctx = crate::app::styled_context();
        let mut g = Graph::new();
        let t0 = Instant::now();
        for i in 0..points {
            let t = t0 + Duration::from_millis(100 * i);
            g.push_sample(sample(Some((i as f64 * 1e-3).sin()), t, "DC V", "V"));
        }
        g.show_all();
        graph_frame(&mut g, &ctx, vec![]);
        graph_frame(&mut g, &ctx, vec![]);
        let start = Instant::now();
        for _ in 0..50 {
            graph_frame(&mut g, &ctx, vec![]);
        }
        start.elapsed()
    }
    let (short, long) = (measure(50_000), measure(500_000));
    let ratio = long.as_secs_f64() / short.as_secs_f64().max(1e-9);
    println!("50 frames: 50K in view {short:?}, 500K {long:?}, ratio {ratio:.2}x");
    assert!(ratio < 2.0, "a still frame's cost grew with its readings");
}
