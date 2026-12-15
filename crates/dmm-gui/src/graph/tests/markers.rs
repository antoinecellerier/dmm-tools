//! Markers on the plot.

use super::*;

/// The export history is cut to this, so it has to move exactly when the
/// graph's oldest point does: on a restart, on eviction and on Clear, and
/// not on an over-range reading, which adds no point.
#[test]
fn first_point_time_follows_the_oldest_point() {
    let mut g = Graph::new();
    assert_eq!(g.first_point_time(), None);
    let t0 = Instant::now();
    let at = |ms: u64| t0 + Duration::from_millis(ms);

    g.push(1.0, at(0), "DC V", "V", None);
    g.push(1.0, at(1), "DC V", "V", None);
    assert_eq!(g.first_point_time(), Some(at(0)));

    g.push_break(at(2));
    assert_eq!(g.first_point_time(), Some(at(0)), "no point, no move");

    g.push(1.0, at(3), "AC V", "V", None);
    assert_eq!(g.first_point_time(), Some(at(3)), "a mode change restarts");

    g.push(1.0, at(4), "AC V", "V", None);
    g.push(1.0, at(5), "AC V", "V", None);
    g.set_max_points(2);
    assert_eq!(g.first_point_time(), Some(at(4)), "evicted with its point");

    g.clear();
    assert_eq!(g.first_point_time(), None);
}

/// Markers sit at their reading's time from the origin, and only those in
/// the window are asked for.
#[test]
fn markers_sit_at_their_readings_time() {
    let (g, t0) = graph_over(30);
    let markers = marked(&[t0 + Duration::from_secs(5), t0 + Duration::from_secs(20)]);
    let at = |x_min, x_max| -> Vec<(f64, u32)> {
        g.markers_between(&markers, x_min, x_max)
            .into_iter()
            .map(|(x, m)| (x, m.number))
            .collect()
    };
    assert_eq!(at(0.0, 30.0), [(5.0, 1), (20.0, 2)]);
    assert_eq!(at(10.0, 30.0), [(20.0, 2)]);
}

/// A restart moves the origin past the old trace: a marker on it is no
/// longer the graph's to draw, and after Clear nothing is.
#[test]
fn a_restarted_graph_shows_no_marker_from_before() {
    let (mut g, t0) = graph_over(10);
    let markers = marked(&[t0 + Duration::from_secs(5)]);
    assert!(g.holds(t0 + Duration::from_secs(5)));
    g.push(100.0, t0 + Duration::from_secs(11), "Ohm", "Ω", None);
    assert!(!g.holds(t0 + Duration::from_secs(5)));
    assert!(g.markers_between(&markers, 0.0, 1e6).is_empty());
    g.clear();
    assert!(g.markers_between(&markers, 0.0, 1e6).is_empty());
}

/// A marker out of view is brought to the middle of the window, which keeps
/// its width; one in view leaves the view alone; one at the newest reading
/// lands back in live.
#[test]
fn reveal_centres_a_marker_out_of_view() {
    let (mut g, t0) = graph_over(60);
    assert!(g.live);
    g.reveal(t0 + Duration::from_secs(55));
    assert!(g.live, "already in view");

    g.reveal(t0 + Duration::from_secs(20));
    assert!(!g.live);
    let (lo, hi) = g.view_bounds();
    assert_eq!((lo, hi), (15.0, 25.0));

    g.reveal(t0 + Duration::from_secs(22));
    assert_eq!(g.view_bounds(), (15.0, 25.0), "in view: nothing moves");

    g.reveal(t0 + Duration::from_secs(60));
    assert!(g.live, "the newest reading is the live edge");
}

/// A graph that no longer holds a reading has nowhere to show it.
#[test]
fn reveal_ignores_a_reading_the_graph_dropped() {
    let (mut g, t0) = graph_over(10);
    g.push(100.0, t0 + Duration::from_secs(11), "Ohm", "Ω", None);
    let before = (g.live, g.view_center);
    g.reveal(t0 + Duration::from_secs(5));
    assert_eq!((g.live, g.view_center), before);
}

/// A marker's flag takes a click, and the graph reports whose it was.
#[test]
fn clicking_a_flag_reports_its_marker() {
    let (mut g, t0) = graph_over(30);
    let markers = marked(&[t0 + Duration::from_secs(25)]);
    let tc = dark_colors();
    let ctx = crate::app::styled_context();
    ctx.enable_accesskit();
    // One frame; where the flag labelled for marker 1 was drawn.
    let frame = |g: &mut Graph, events: Vec<egui::Event>| {
        let out = headless_frame(&ctx, Some(gesture_screen()), None, events, |ui| {
            g.show_main(ui, &crate::l10n::english(), &tc, &markers, None, NO_DIGITS)
        });
        node_rect(&a11y(&out).0, |n| {
            n.label() == Some("Write marker 1's note")
        })
        .map(|r| r.center())
    };
    // The axes settle on the first frame, and the flag with them.
    frame(&mut g, vec![]);
    let at = frame(&mut g, vec![]).expect("the flag is drawn and labelled");
    for events in click_frames(at, egui::PointerButton::Primary) {
        frame(&mut g, events);
    }
    assert_eq!(g.take_clicked_marker(), Some(1));
    assert!(
        g.cursors.a.is_none(),
        "the click is the flag's, not the plot's"
    );
}

/// The marker keys as the app hands them over: pressed, then acted on when
/// the graph is next drawn.
fn jump(g: &mut Graph, markers: &crate::markers::Markers, action: GraphAction) {
    g.press(action);
    g.act_on_presses(markers);
}

/// From a live view, "previous" is the last marker, one at the newest
/// reading included, and "next" has nowhere to go; a landing leaves live
/// with the marker in a window as wide as before: in its middle, or as
/// near it as the data's end allows.
#[test]
fn a_jump_from_live_lands_on_the_last_marker() {
    let (mut g, t0) = graph_over(60);
    let at = |secs| t0 + Duration::from_secs(secs);
    let markers = marked(&[at(20), at(40), at(60)]);

    jump(&mut g, &markers, GraphAction::NextMarker);
    assert!(g.live, "nothing after the newest reading: the view stays");
    assert_eq!(
        g.take_no_further(),
        Some(NoFurther(jump::Among::Markers, Direction::Next))
    );
    assert_eq!(g.landed_on(), None);

    jump(&mut g, &markers, GraphAction::PreviousMarker);
    assert_eq!(g.landed_on(), Some(jump::Target::Marker(3)));
    assert!(!g.live, "a jump never lands back in live");
    assert_eq!(g.view_bounds(), (50.0, 60.0));
    assert_eq!(g.take_no_further(), None);

    jump(&mut g, &markers, GraphAction::PreviousMarker);
    assert_eq!(g.landed_on(), Some(jump::Target::Marker(2)));
    assert_eq!(g.view_bounds(), (35.0, 45.0));
}

/// Steps go marker to marker, both ways, and stop at the ends with the view
/// where it was. A marker too near the start to be centred on is stepped
/// past like any other: the count is from the landing, not from the view.
#[test]
fn jumps_step_through_the_markers_and_stop_at_the_ends() {
    let (mut g, t0) = graph_over(60);
    let at = |secs| t0 + Duration::from_secs(secs);
    let markers = marked(&[at(1), at(2), at(30)]);
    let mut landings = Vec::new();
    for _ in 0..4 {
        jump(&mut g, &markers, GraphAction::PreviousMarker);
        landings.push((g.landed_on(), g.view_bounds()));
    }
    let start = (0.0, 10.0);
    assert_eq!(
        landings,
        [
            (Some(jump::Target::Marker(3)), (25.0, 35.0)),
            (Some(jump::Target::Marker(2)), start),
            (Some(jump::Target::Marker(1)), start),
            (Some(jump::Target::Marker(1)), start),
        ]
    );
    assert_eq!(
        g.take_no_further(),
        Some(NoFurther(jump::Among::Markers, Direction::Previous))
    );

    jump(&mut g, &markers, GraphAction::NextMarker);
    assert_eq!(g.landed_on(), Some(jump::Target::Marker(2)));
    jump(&mut g, &markers, GraphAction::NextMarker);
    assert_eq!(g.landed_on(), Some(jump::Target::Marker(3)));
}

/// Once the user moves the view, the next jump is counted from the middle
/// of what they look at, not from the last landing.
#[test]
fn a_jump_after_scrolling_starts_from_the_view() {
    let (mut g, t0) = graph_over(60);
    let at = |secs| t0 + Duration::from_secs(secs);
    let markers = marked(&[at(10), at(30), at(50)]);
    jump(&mut g, &markers, GraphAction::PreviousMarker);
    assert_eq!(g.landed_on(), Some(jump::Target::Marker(3)));

    g.center_view_on(20.0);
    jump(&mut g, &markers, GraphAction::NextMarker);
    assert_eq!(g.landed_on(), Some(jump::Target::Marker(2)));
    g.center_view_on(20.0);
    jump(&mut g, &markers, GraphAction::PreviousMarker);
    assert_eq!(g.landed_on(), Some(jump::Target::Marker(1)));
}

/// A marker on a trace the graph no longer shows has no line to land on,
/// and an empty graph has no keys.
#[test]
fn a_jump_skips_markers_the_graph_dropped() {
    let (mut g, t0) = graph_over(10);
    let markers = marked(&[t0 + Duration::from_secs(5)]);
    g.push(100.0, t0 + Duration::from_secs(11), "Ohm", "Ω", None);
    jump(&mut g, &markers, GraphAction::PreviousMarker);
    assert_eq!(g.landed_on(), None);
    assert_eq!(
        g.take_no_further(),
        Some(NoFurther(jump::Among::Markers, Direction::Previous))
    );

    g.clear();
    jump(&mut g, &markers, GraphAction::PreviousMarker);
    assert_eq!(g.take_no_further(), None, "nothing drawn: the key is inert");
}

/// The marker a jump landed on is said to a screen reader while it is
/// picked out, with its note, and no longer once the emphasis has gone.
#[test]
fn a_landing_is_spoken_while_it_shows() {
    let (mut g, t0) = graph_over(30);
    let mut markers = marked(&[t0 + Duration::from_secs(25)]);
    markers.iter_mut().next().expect("one marker").note = "pump start".to_owned();
    let tc = dark_colors();
    let ctx = crate::app::styled_context();
    ctx.enable_accesskit();
    let spoken_at = |g: &mut Graph, time: f64| {
        let out = headless_frame(&ctx, Some(gesture_screen()), Some(time), vec![], |ui| {
            g.show_main(ui, &crate::l10n::english(), &tc, &markers, None, NO_DIGITS)
        });
        a11y(&out)
            .0
            .iter()
            .any(|(_, n)| n.value() == Some("Marker 1: pump start"))
    };
    assert!(!spoken_at(&mut g, 0.0));
    g.press(GraphAction::PreviousMarker);
    g.act_on_presses(&markers);
    assert!(spoken_at(&mut g, 1.0));
    assert!(spoken_at(&mut g, 2.0));
    assert!(!spoken_at(&mut g, 4.0), "faded out");
}
