//! Jumps to what the plot draws besides markers: gaps, overloads,
//! crossings and cursors. The marker keys' own tests are in `markers.rs`.

use super::jump::{Among, Target};
use super::*;
use crate::graph::cursors::Cursor;

/// A minute of readings a second apart with one of everything on it:
/// nothing arrives between 10 s and 12 s, the readings sit above the 2 V
/// reference line from 30 s to 34 s, the meter is over range at 45 s, and
/// cursor A is at 50 s. With it, a marker at 20 s.
fn eventful() -> (Graph, crate::markers::Markers) {
    let mut g = Graph::new();
    g.time_window_secs = 10.0;
    let t0 = Instant::now();
    let at = |secs: u64| t0 + Duration::from_secs(secs);
    for secs in 0..=60 {
        match secs {
            11 => g.push_data_loss(),
            45 => push_overload(&mut g, at(secs), "DC V", "V"),
            30..=34 => g.push(3.0, at(secs), "DC V", "V", None),
            _ => g.push(1.0, at(secs), "DC V", "V", None),
        }
    }
    g.ref_lines.set(&[2.0], "V");
    g.show_ref_line = true;
    g.show_crossings = true;
    g.cursors.active = true;
    g.cursors.a = Some(50.0);
    (g, marked(&[at(20)]))
}

fn jump(g: &mut Graph, markers: &crate::markers::Markers, action: GraphAction) -> Option<Target> {
    g.landed = None;
    g.press(action);
    g.act_on_presses(markers);
    g.landed_on()
}

/// The landings of `action` pressed until it finds nothing further.
fn walk(g: &mut Graph, markers: &crate::markers::Markers, action: GraphAction) -> Vec<Target> {
    let mut landings = Vec::new();
    for _ in 0..20 {
        // Each press starts where the last one landed, as it does while
        // the view has not moved since.
        let before = g.landed;
        g.press(action);
        g.act_on_presses(markers);
        if g.take_no_further().is_some() {
            g.landed = before;
            break;
        }
        landings.extend(g.landed_on());
    }
    landings
}

const RISING: Target = Target::Crossing {
    level: 2.0,
    rising: true,
};
const FALLING: Target = Target::Crossing {
    level: 2.0,
    rising: false,
};

/// The key for any event takes everything the plot draws in time order,
/// one a press, both ways, and says when there is nothing further.
#[test]
fn the_event_keys_step_through_every_kind_in_time_order() {
    let (mut g, markers) = eventful();
    g.press(GraphAction::JumpToStart);
    g.act_on_presses(&markers);
    let forward = [
        Target::Gap(GapKind::NoData),
        Target::Marker(1),
        RISING,
        FALLING,
        Target::Gap(GapKind::Overload),
        Target::Cursor(Cursor::A),
    ];
    assert_eq!(walk(&mut g, &markers, GraphAction::NextEvent), forward);
    assert!(!g.live, "a landing never goes back to live");
    let mut back = forward[..5].to_vec();
    back.reverse();
    assert_eq!(walk(&mut g, &markers, GraphAction::PreviousEvent), back);

    g.press(GraphAction::PreviousEvent);
    g.act_on_presses(&markers);
    assert_eq!(
        g.take_no_further(),
        Some(NoFurther(Among::Shown, Direction::Previous))
    );
}

/// The keys for one kind pass over the others, and the minimap's record
/// of the gaps gives the same answer as the history does without it.
#[test]
fn a_key_for_one_kind_passes_over_the_others() {
    for with_minimap in [false, true] {
        let (mut g, markers) = eventful();
        if with_minimap {
            let tc = dark_colors();
            let ctx = crate::app::styled_context();
            headless_frame(&ctx, Some(gesture_screen()), None, vec![], |ui| {
                g.show(ui, &crate::l10n::english(), &tc, &markers, None, NO_DIGITS);
            });
            assert!(g.minimap_level.is_some(), "the strip was not drawn");
        }
        g.press(GraphAction::JumpToStart);
        g.act_on_presses(&markers);
        assert_eq!(
            walk(&mut g, &markers, GraphAction::NextBreak),
            [Target::Gap(GapKind::NoData), Target::Gap(GapKind::Overload)],
            "with the minimap: {with_minimap}"
        );
        assert_eq!(
            walk(&mut g, &markers, GraphAction::PreviousTrigger),
            [FALLING, RISING]
        );
        assert_eq!(walk(&mut g, &markers, GraphAction::NextTrigger), [FALLING]);
    }
}

/// From a live view "previous" is the last of the kind, as for markers.
#[test]
fn a_jump_from_live_lands_on_the_last_of_its_kind() {
    let (mut g, markers) = eventful();
    assert!(g.live);
    assert_eq!(
        jump(&mut g, &markers, GraphAction::PreviousTrigger),
        Some(FALLING)
    );
    let (mut g, markers) = eventful();
    assert_eq!(
        jump(&mut g, &markers, GraphAction::PreviousEvent),
        Some(Target::Cursor(Cursor::A))
    );
}

/// A marker on the reading that crossed the line: a press each, the marker
/// first, and back the same way.
#[test]
fn targets_at_one_time_take_a_press_each() {
    let (mut g, _) = eventful();
    // No reading at 11 s: the one at 30 s is the thirtieth.
    let at = g.history[29].time;
    let markers = marked(&[at]);
    g.press(GraphAction::JumpToStart);
    g.act_on_presses(&markers);
    let landings = walk(&mut g, &markers, GraphAction::NextEvent);
    assert_eq!(landings[1..3], [Target::Marker(1), RISING], "{landings:?}");
    let back = walk(&mut g, &markers, GraphAction::PreviousEvent);
    assert_eq!(back[2..4], [RISING, Target::Marker(1)], "{back:?}");
}

/// What is not drawn is not gone to: crossings while the reference lines
/// or their marks are off, a cursor while the cursors are off or it is not
/// placed, a stretch with no readings still open at the newest one. A key
/// for one of the first two does nothing at all, like the key that would
/// draw it.
#[test]
fn what_is_not_drawn_is_not_a_target() {
    let (mut g, markers) = eventful();
    g.show_crossings = false;
    assert_eq!(jump(&mut g, &markers, GraphAction::PreviousTrigger), None);
    assert_eq!(g.take_no_further(), None);
    assert!(g.live, "the view moved");

    assert_eq!(jump(&mut g, &markers, GraphAction::GoToCursorB), None);
    assert_eq!(
        jump(&mut g, &markers, GraphAction::GoToCursorA),
        Some(Target::Cursor(Cursor::A))
    );
    let (mut g, markers) = eventful();
    g.cursors.active = false;
    assert_eq!(jump(&mut g, &markers, GraphAction::GoToCursorA), None);
    assert_eq!(
        jump(&mut g, &markers, GraphAction::PreviousEvent),
        Some(Target::Gap(GapKind::Overload)),
        "the hidden cursor was a target, or the crossings' marks were"
    );

    g.push_data_loss();
    g.live = true;
    assert_eq!(
        jump(&mut g, &markers, GraphAction::PreviousBreak),
        Some(Target::Gap(GapKind::Overload)),
        "the open interruption was a target"
    );
}

/// A session that ends over range: the band is drawn as far as the
/// overload has got, and is gone to like one a reading closed.
#[test]
fn an_overload_still_running_is_a_target() {
    let (mut g, markers) = eventful();
    let end = g.history.back().expect("readings").time;
    for secs in 1..=5 {
        push_overload(&mut g, end + Duration::from_secs(secs), "DC V", "V");
    }
    assert_eq!(
        jump(&mut g, &markers, GraphAction::PreviousBreak),
        Some(Target::Gap(GapKind::Overload))
    );
    assert_eq!(
        walk(&mut g, &markers, GraphAction::PreviousBreak),
        [Target::Gap(GapKind::Overload), Target::Gap(GapKind::NoData)],
        "the earlier, closed band and the gap come after it"
    );
}
