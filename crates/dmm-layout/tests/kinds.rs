//! What each kind of node promises, on the smallest tree that shows it.
#![allow(clippy::unwrap_used, reason = "a test's helpers may panic")]
use dmm_layout::*;

/// So many ems wide, at a text size.
#[derive(Clone, Debug, PartialEq)]
struct T(f32, Len, Gives);
/// What it does in less room.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Gives {
    Nothing,
    Letters,
    Lines,
}
struct H;
impl Host<T> for H {
    fn measure(&mut self, t: &T) -> Measure {
        Measure {
            text: t.1,
            width: t.0,
            line: 1.0,
            ascent: 0.8,
            pad: Size { w: 0.0, h: 0.0 },
            high: 0.0,
            least: (t.2 != Gives::Nothing).then_some(1.0),
            folds: t.2 == Gives::Lines,
        }
    }
    fn folded(&mut self, t: &T, text: f32, w: f32) -> f32 {
        (t.0 * text / w).ceil() * text
    }
}
type N = Node<T>;
fn t(w: f32, text: f32) -> N {
    leaf(T(w, pt(text), Gives::Nothing))
}
/// A box, as a text one em wide per ten points.
fn boxed(w: f32, h: f32) -> N {
    leaf(T(w / h, pt(h), Gives::Nothing))
}
fn at(w: f32, h: f32) -> Rect {
    Rect {
        x: 0.0,
        y: 0.0,
        w,
        h,
    }
}
fn run<'t>(tree: &'t N, w: f32, h: f32, kept: &mut Kept) -> Layout<'t, T> {
    let l = solve(tree, at(w, h), 14.0, &mut H, kept);
    assert_eq!(l.fault, None);
    l
}
fn once<'t>(tree: &'t N, w: f32, h: f32) -> Layout<'t, T> {
    run(tree, w, h, &mut Kept::default())
}
fn x(l: &Layout<T>, name: &str) -> (f32, f32) {
    let p = l.place(name).unwrap();
    (p.x, p.y)
}

#[test]
fn a_row_gives_what_is_left_to_what_grows() {
    let tree = row(vec![
        boxed(20.0, 10.0).into(),
        boxed(10.0, 10.0).id("grows").grow(1.0).least(5.0),
        boxed(30.0, 10.0).id("last").into(),
    ])
    .gap(pt(5.0));
    let l = once(&tree, 200.0, 50.0);
    let grows = l.place("grows").unwrap();
    assert_eq!((grows.x, grows.w), (25.0, 140.0));
    assert_eq!(x(&l, "last"), (170.0, 20.0));
}

#[test]
fn a_sized_part_gives_way_down_to_its_least() {
    let tree = column(vec![
        nothing().id("top").grow(1.0).least(50.0),
        nothing().id("pane").sized(80.0, 20.0),
    ]);
    for (h, pane) in [
        (200.0, 80.0),
        (100.0, 50.0),
        (75.0, 25.0),
        (70.0, 20.0),
        (60.0, 20.0),
    ] {
        let l = solve(&tree, at(100.0, h), 14.0, &mut H, &mut Kept::default());
        assert_eq!(l.place("pane").unwrap().h, pane, "at {h}");
    }
}

/// Also where it is a part of something that gives way for it.
#[test]
fn a_sized_part_deeper_in_has_its_size_where_there_is_room() {
    let pane = || column(vec![boxed(10.0, 10.0).id("pane").sized(80.0, 20.0)]);
    let parts = [
        pane(),
        column(vec![pane().sized(50.0, 10.0)]),
        either("form", pane(), pane()),
        pane().within(T(0.0, pt(0.0), Gives::Nothing), Size::default()),
        row(vec![pane().into()]),
    ];
    for part in parts {
        let name = part.sketch();
        let tree = column(vec![part.into(), nothing().id("rest").grow(1.0)]);
        for (h, high) in [(200.0, 80.0), (80.0, 80.0), (20.0, 20.0)] {
            let l = once(&tree, 100.0, h);
            assert_eq!(l.place("pane").unwrap().h, high, "{name} in {h}");
            assert_eq!(l.place("rest").map_or(0.0, |r| r.h), h - high, "{name}");
        }
        let l = once(&tree, 100.0, f32::INFINITY);
        assert_eq!(l.place("pane").unwrap().h, 80.0, "{name}");
        assert_eq!(l.size.h, 80.0, "{name}");
    }
}

#[test]
fn a_page_scrolls_once_nothing_in_it_gives_way() {
    let tree = page(
        "page",
        column(vec![
            nothing().id("top").grow(1.0).least(50.0),
            nothing().id("pane").sized(80.0, 20.0),
        ]),
    );
    for (h, pane, all) in [(200.0, 80.0, 200.0), (75.0, 25.0, 75.0), (60.0, 20.0, 70.0)] {
        let l = solve(&tree, at(100.0, h), 14.0, &mut H, &mut Kept::default());
        assert_eq!(l.place("pane").unwrap().h, pane, "at {h}");
        let scrolled = l.events.iter().find_map(|e| match e {
            Event::Scroll { height, .. } => Some(*height),
            _ => None,
        });
        assert_eq!(scrolled, Some(all), "at {h}");
    }
}

#[test]
fn what_leads_an_item_is_not_at_the_start_of_a_line() {
    let tree = wrap_led(vec![
        (None, boxed(40.0, 10.0)),
        (Some(boxed(4.0, 10.0).id("rule")), boxed(40.0, 10.0).id("b")),
    ])
    .gap(pt(2.0))
    .line_gap(pt(3.0));
    let wide = once(&tree, 88.0, 50.0);
    assert_eq!(
        (x(&wide, "rule"), x(&wide, "b")),
        ((42.0, 0.0), (48.0, 0.0))
    );
    let narrow = once(&tree, 87.0, 50.0);
    assert_eq!((narrow.place("rule"), x(&narrow, "b")), (None, (0.0, 13.0)));
}

#[test]
fn a_flow_takes_the_fewest_rows_its_columns_fit_in() {
    let tree = flow(
        (0..5)
            .map(|i| vec![boxed(30.0, 10.0).id(i), boxed(20.0, 10.0)])
            .collect(),
    )
    .gaps(&[pt(2.0)], pt(6.0));
    let last = |w: f32| {
        let l = once(&tree, w, 60.0);
        let p = l.place(4).unwrap();
        (p.x, p.y)
    };
    assert_eq!(last(284.0), (232.0, 0.0));
    assert_eq!(last(283.0), (116.0, 0.0));
    assert_eq!(last(60.0), (0.0, 40.0));
}

/// Counts what it is asked to measure.
struct Counts(usize);
impl Host<T> for Counts {
    fn measure(&mut self, t: &T) -> Measure {
        self.0 += 1;
        H.measure(t)
    }
    fn folded(&mut self, t: &T, text: f32, w: f32) -> f32 {
        H.folded(t, text, w)
    }
}

/// `part` in each form of a choice.
fn in_both_forms(part: impl Fn() -> N) -> N {
    let with = |part: N| vec![part.into(), t(9.0, 10.0).into()];
    let beside = form("beside", row(with(part())));
    let under = form("under", column(with(part())));
    choice("ways", vec![beside, under])
}

fn with_a_choice() -> N {
    let long = row(vec![t(8.0, 10.0).into(), t(5.0, 10.0).into()]);
    let forms = vec![form("long", long), form("short", t(6.0, 10.0))];
    let words = choice("words", forms).rank(1);
    column(vec![words.into(), t(3.0, 10.0).into()])
}

#[test]
fn clones_are_measured_once_and_laid_out_like_any_other() {
    let part = with_a_choice();
    let (cloned, built) = (in_both_forms(|| part.clone()), in_both_forms(with_a_choice));
    for w in (40..300).step_by(10) {
        let (mut few, mut many) = (Counts(0), Counts(0));
        let kept = &mut Kept::default();
        let a = solve(&cloned, at(w as f32, 60.0), 14.0, &mut few, kept);
        let kept = &mut Kept::default();
        let b = solve(&built, at(w as f32, 60.0), 14.0, &mut many, kept);
        assert_eq!(format!("{:?}", a.events), format!("{:?}", b.events), "{w}");
        assert_eq!(a.found.form("ways"), b.found.form("ways"));
        assert_eq!((few.0, many.0), (6, 10));
    }
}

#[test]
fn a_held_width_keeps_the_room_of_the_widest_until_its_epoch_ends() {
    let mut kept = Kept::default();
    let mut after = |chars: f32, mode: &str| {
        let tree = row(vec![
            t(chars, 10.0).hold("value").into(),
            t(1.0, 10.0).id("unit").into(),
        ])
        .epoch(mode);
        run(&tree, 500.0, 20.0, &mut kept).place("unit").unwrap().x
    };
    assert_eq!(
        [
            after(5.0, "V"),
            after(7.0, "V"),
            after(4.0, "V"),
            after(4.0, "A")
        ],
        [50.0, 70.0, 70.0, 40.0]
    );
}

/// Two texts of which one has stopped at its floor: the room is that of what
/// was shown, at any text size.
#[test]
fn a_held_row_keeps_its_room_with_floors_in_it() {
    let mut kept = Kept::default();
    let mut after = |chars: f32, size: f32| {
        let pair = row(vec![
            leaf(T(chars, em(1.0, 11.0), Gives::Nothing)).into(),
            leaf(T(chars, em(0.4, 11.0), Gives::Nothing)).into(),
        ])
        .hold("pair");
        let tree = sized_text(
            pt(size),
            row(vec![pair.into(), t(1.0, 10.0).id("after").into()]),
        );
        run(&tree, 900.0, 100.0, &mut kept)
            .place("after")
            .unwrap()
            .x
    };
    let held = [after(10.0, 14.0), after(6.0, 14.0), after(6.0, 50.0)];
    // Each part's width is rounded up, and there may have been more of them.
    assert_eq!(held.map(f32::round), [250.0, 250.0, 700.0]);
}

/// The most of each, though the two were never shown together.
#[test]
fn room_for_others_is_kept_from_the_start() {
    let tree = row(vec![
        t(2.0, 10.0)
            .room_for(T(9.0, pt(10.0), Gives::Nothing))
            .into(),
        t(1.0, 10.0).id("after").into(),
    ]);
    assert_eq!(once(&tree, 500.0, 20.0).place("after").unwrap().x, 90.0);
}

/// The room held for a large text is not added to that of the small one, nor
/// taken for it.
#[test]
fn room_is_held_for_a_text_at_its_size() {
    let mut kept = Kept::default();
    let mut unit = |chars: f32, size: f32| {
        let tree = row(vec![
            t(chars, size).hold("value").into(),
            t(1.0, size).id("unit").into(),
        ]);
        let out = run(&tree, 500.0, 50.0, &mut kept);
        out.place("unit").unwrap().x
    };
    assert_eq!(unit(9.0, 20.0), 180.0);
    assert_eq!(unit(4.0, 10.0), 40.0);
    assert_eq!(unit(6.0, 10.0), 60.0);
    assert_eq!(unit(4.0, 20.0), 180.0);
    assert_eq!(unit(4.0, 10.0), 60.0);
}

/// A badge that comes and goes doesn't bring the one-line form back.
#[test]
fn a_form_waits_for_the_room_its_row_holds() {
    let mut kept = Kept::default();
    let mut shown = |badges: usize| {
        let parts = || (0..=badges).map(|_| t(4.0, 10.0)).collect::<Vec<_>>();
        let one = row(parts().into_iter().map(Into::into).collect());
        let tree = column(vec![
            choice(
                "line",
                vec![
                    form("one", one.hold("one")),
                    form("folded", wrap(parts()).hold("folded")),
                ],
            )
            .into(),
            t(1.0, 10.0).id("below").into(),
        ]);
        let out = run(&tree, 100.0, 200.0, &mut kept);
        (out.form("line").unwrap(), out.place("below").unwrap().y)
    };
    let quiet = shown(0);
    assert_eq!(quiet.0, "one");
    let lit = shown(2);
    assert_eq!(lit.0, "folded");
    assert_eq!(shown(0), lit);
    assert_eq!(shown(2), lit);
}

#[test]
fn a_new_window_size_lets_go_of_the_lines_held_and_not_of_widths() {
    let mut kept = Kept::default();
    let tree = |chars: f32, badges: usize| {
        let badges = (0..badges).map(|_| t(4.0, 10.0)).collect();
        column(vec![
            row(vec![
                t(chars, 10.0).hold("value").into(),
                t(1.0, 10.0).id("unit").into(),
            ])
            .into(),
            wrap(badges).hold("badges").into(),
            t(1.0, 10.0).id("below").into(),
        ])
    };
    let mut at = |chars, badges, w| {
        let tree = tree(chars, badges);
        let out = run(&tree, w, 200.0, &mut kept);
        let (unit, below) = (out.place("unit").unwrap(), out.place("below").unwrap());
        (unit.x, below.y)
    };
    let one_line = at(9.0, 1, 100.0).1;
    let two_lines = at(9.0, 3, 100.0).1;
    assert!(two_lines > one_line);
    assert_eq!(at(4.0, 1, 100.0), (90.0, two_lines));
    // What the value has needed, it needs in any window.
    assert_eq!(at(4.0, 1, 95.0), (90.0, one_line));
}

fn two(name: &'static str, rank: u8) -> N {
    choice(
        name,
        vec![
            form("large", boxed(20.0, 40.0)),
            form("small", boxed(20.0, 10.0)),
        ],
    )
    .rank(rank)
}

#[test]
fn the_more_important_gets_its_form_wherever_it_stands() {
    for flip in [false, true] {
        let mut items = vec![two("first", 0).into(), two("second", 1).into()];
        if flip {
            items.reverse();
        }
        let tree = column(items);
        let l = once(&tree, 100.0, 60.0);
        assert_eq!(
            (l.form("first"), l.form("second")),
            (Some("large"), Some("small"))
        );
    }
}

/// A choice in a form of a less important one still comes first, and what it
/// was refused is not taken by that one: a larger window never makes the
/// reading smaller again.
#[test]
fn rank_reaches_into_forms() {
    let size = |h: f32| column(vec![boxed(20.0, h).into(), two("rows", 0).into()]);
    let tree = choice(
        "size",
        vec![form("full", size(40.0)), form("short", size(20.0))],
    )
    .rank(1);
    let forms = |h: f32| {
        let l = once(&tree, 100.0, h);
        (l.form("rows").unwrap(), l.form("size").unwrap())
    };
    assert_eq!(
        [forms(30.0), forms(55.0), forms(65.0), forms(80.0)],
        [
            ("small", "short"),
            ("small", "short"),
            ("large", "short"),
            ("large", "full")
        ]
    );
}

/// The room one was refused is not given to those after it.
#[test]
fn what_one_was_refused_goes_to_no_other() {
    let third = choice(
        "third",
        vec![
            form("large", boxed(20.0, 25.0)),
            form("small", boxed(20.0, 10.0)),
        ],
    )
    .rank(1);
    let tree = column(vec![two("first", 0).into(), third.into()]);
    let l = once(&tree, 100.0, 45.0);
    assert_eq!(
        (l.form("first"), l.form("third")),
        (Some("small"), Some("small"))
    );
}

/// With more choices than can be gone through together, the ones that count
/// least stay in their narrowest form, and the least size still holds them.
#[test]
fn of_many_choices_the_last_stay_narrow() {
    let names = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"];
    let choices = names.iter().enumerate();
    let tree = column(choices.map(|(i, name)| two(name, i as u8).into()).collect());
    let least = least(&tree, 0.0, 14.0, &mut H, &Kept::default());
    let short = once(&tree, least.w, least.h);
    assert!(names.iter().all(|name| short.form(name) == Some("small")));
    let roomy = once(&tree, 1000.0, 1000.0);
    assert_eq!(roomy.form("a"), Some("large"));
    assert_eq!(roomy.form("l"), Some("small"));
}

/// Between two forms there is a band in which either stays.
#[test]
fn a_better_form_comes_back_with_room_to_spare() {
    let mut kept = Kept::default();
    let tree = two("one", 0);
    let forms: Vec<_> = [40.0, 39.0, 45.0, 51.0, 52.0, 45.0]
        .iter()
        .map(|h| run(&tree, 100.0, *h, &mut kept).form("one").unwrap())
        .collect();
    assert_eq!(
        forms,
        ["large", "small", "small", "small", "large", "large"]
    );
}

/// How good a choice is says nothing while it is hidden: the form that shows it
/// in a lesser one is still the better, however important it is.
#[test]
fn a_hidden_choice_counts_after_what_hides_it() {
    let full = form("full", two("line", 0));
    let tree = choice("panel", vec![full, form("short", boxed(20.0, 5.0))]).rank(1);
    let mut kept = Kept::default();
    let forms: Vec<_> = [9.0, 21.0, 22.0, 39.0, 40.0, 52.0, 10.0]
        .iter()
        .map(|h| {
            let l = run(&tree, 100.0, *h, &mut kept);
            (l.form("panel").unwrap(), l.form("line"))
        })
        .collect();
    let (large, small) = (("full", Some("large")), ("full", Some("small")));
    let short = ("short", None);
    assert_eq!(forms, [short, short, small, small, small, large, small]);
}

#[test]
fn a_fill_takes_the_arrangement_with_the_largest_text() {
    let (a, b) = (
        || leaf(T(4.0, em(1.0, 1.0), Gives::Nothing)),
        || leaf(T(4.0, em(1.0, 1.0), Gives::Nothing)),
    );
    let tree = fill(
        "big",
        5.0,
        500.0,
        vec![
            form("beside", row(vec![a().into(), b().into()])),
            form("under", column(vec![a().into(), b().into()])),
        ],
    );
    let wide = once(&tree, 400.0, 50.0);
    assert_eq!(
        (wide.form("big"), wide.scale("big").map(f32::round)),
        (Some("beside"), Some(50.0))
    );
    let tall = once(&tree, 200.0, 200.0);
    assert_eq!(
        (tall.form("big"), tall.scale("big").map(f32::round)),
        (Some("under"), Some(50.0))
    );
}

/// Of two with the text as large, the one with more of what scrolls in view;
/// one about as good as the one on screen doesn't take its place.
#[test]
fn a_fill_keeps_the_most_in_view() {
    let big = || leaf(T(4.0, em(1.0, 1.0), Gives::Nothing));
    let rows = || {
        let cells = (0..6).map(|_| vec![boxed(60.0, 10.0)]).collect();
        Item::from(scroll("rows", 0.0, 1, flow(cells)))
    };
    let tree = fill(
        "big",
        5.0,
        10.0,
        vec![
            form("over", column(vec![big().into(), rows()])),
            form("beside", row(vec![big().into(), rows()]).align(Align::Fill)),
        ],
    );
    let form = |w, h| once(&tree, w, h).form("big");
    // 3 rows of 6 beside it, 2 over it; then 2 of 3 over it, in two columns.
    assert_eq!(form(100.0, 30.0), Some("beside"));
    assert_eq!(form(130.0, 30.0), Some("over"));
    // All of them either way, and the text as large: the first.
    assert_eq!(form(100.0, 80.0), Some("over"));

    // A little more in view is no reason to change, half as much more is.
    let mut kept = Kept::default();
    let mut next = |h| run(&tree, 100.0, h, &mut kept).form("big");
    assert_eq!([next(80.0), next(65.0)], [Some("over"); 2]);
    assert_eq!(next(40.0), Some("beside"));
    assert_eq!(next(40.0), Some("beside"));
}

/// What stands in for something else is drawn whole, and costs no other its
/// form.
#[test]
fn what_is_weighed_as_less_scrolls() {
    let tree = page(
        "page",
        column(vec![
            boxed(20.0, 90.0).weighed_as(boxed(20.0, 10.0)).into(),
            two("other", 0).into(),
        ]),
    );
    let l = once(&tree, 100.0, 60.0);
    assert_eq!(l.form("other"), Some("large"));
    assert!(
        l.events
            .iter()
            .any(|e| matches!(e, Event::Scroll { height, .. } if *height == 130.0))
    );
}

#[test]
fn a_scroll_weighed_as_something_has_the_height_left() {
    let rows = || flow((0..6).map(|_| vec![boxed(80.0, 10.0)]).collect());
    let list = scroll("rows", 8.0, 1, rows()).weighed_as(boxed(80.0, 10.0));
    let tree = column(vec![list.into()]);
    let l = once(&tree, 88.0, 40.0);
    let heights = l.events.iter().filter_map(|e| match e {
        Event::Scroll { rect, .. } => Some(rect.h),
        _ => None,
    });
    assert_eq!(heights.collect::<Vec<_>>(), [40.0]);
}

#[test]
fn a_page_chooses_as_if_it_were_as_high_as_it_is_judged_at() {
    let tree = |judged: f32| page("page", two("one", 0)).judged_at(judged);
    assert_eq!(once(&tree(0.0), 100.0, 20.0).form("one"), Some("small"));
    assert_eq!(once(&tree(60.0), 100.0, 20.0).form("one"), Some("large"));
}

#[test]
fn a_part_that_scrolls_keeps_its_first_lines() {
    let rows = || flow((0..6).map(|_| vec![boxed(80.0, 10.0)]).collect());
    let tree = column(vec![
        boxed(80.0, 30.0).into(),
        scroll("rows", 8.0, 1, rows()).into(),
    ]);
    let l = least(&tree, 0.0, 14.0, &mut H, &Kept::default());
    assert_eq!((l.w, l.h), (88.0, 40.0));
    let l = once(&tree, 88.0, 40.0);
    let Some(Event::Scroll { rect, height, .. }) =
        l.events.iter().find(|e| matches!(e, Event::Scroll { .. }))
    else {
        panic!("it scrolls")
    };
    assert_eq!((rect.h, *height), (10.0, 60.0));
}

/// The height left over goes to it, and what it has no use for to the rest.
#[test]
fn a_part_that_scrolls_can_be_inside_a_row() {
    let rows = |n| flow((0..n).map(|_| vec![boxed(80.0, 10.0)]).collect());
    let tree = |n| {
        let pinned = column(vec![boxed(10.0, 10.0).into()]);
        let line = row(vec![scroll("rows", 8.0, 1, rows(n)).into(), pinned.into()]);
        let line = line.align(Align::Fill);
        let rest = boxed(80.0, 0.0).grow(0.001);
        column(vec![boxed(80.0, 30.0).into(), line.into(), rest])
    };
    let scrolled = |n, h| {
        let tree = tree(n);
        let l = once(&tree, 120.0, h);
        l.events.iter().find_map(|e| match e {
            Event::Scroll { rect, height, .. } => Some((rect.h.round(), *height)),
            _ => None,
        })
    };
    assert_eq!(scrolled(6, 60.0), Some((30.0, 60.0)));
    assert_eq!(scrolled(6, 90.0), Some((60.0, 60.0)));
    assert_eq!(scrolled(2, 200.0), Some((20.0, 20.0)));
}

/// Each row is entered before its cells and left after them, and goes from its
/// first cell to the end of its last, the empty ones left out.
#[test]
fn a_flow_s_rows_can_each_be_within_something() {
    let cells = |last: f32| vec![t(2.0, 10.0), t(3.0, 10.0), t(last, 10.0)];
    let tree = flow(vec![cells(0.0), cells(0.0)])
        .gaps(&[pt(5.0), pt(7.0)], pt(9.0))
        .rows_within(vec![
            T(0.0, pt(0.0), Gives::Nothing),
            T(0.0, pt(0.0), Gives::Nothing),
        ]);
    let row = |x: f32, y: f32| Rect {
        x,
        y,
        w: 55.0,
        h: 10.0,
    };
    // Under each other, then beside each other.
    for (w, second) in [(60.0, row(0.0, 10.0)), (200.0, row(64.0, 0.0))] {
        let out = once(&tree, w, 40.0);
        let (mut rows, mut leaves) = (vec![], vec![]);
        for event in &out.events {
            match event {
                Event::Enter { rect, .. } => {
                    (rows, leaves) = ([rows, vec![*rect]].concat(), vec![])
                }
                Event::Leaf { rect, .. } => leaves.push(*rect),
                Event::Leave => assert_eq!(leaves.len(), 2),
                _ => panic!("{event:?}"),
            }
        }
        assert_eq!(rows, [row(0.0, 0.0), second], "{w}");
    }
}

#[test]
fn what_is_within_is_entered_and_left() {
    let tree = t(2.0, 10.0).within(T(0.0, pt(0.0), Gives::Nothing), Size { w: 4.0, h: 4.0 });
    let l = once(&tree, 28.0, 18.0);
    assert!(matches!(
        l.events[..],
        [
            Event::Enter { .. },
            Event::Leaf {
                rect: Rect {
                    x: 4.0,
                    y: 4.0,
                    w: 20.0,
                    h: 10.0
                },
                ..
            },
            Event::Leave
        ]
    ));
}

#[test]
#[should_panic(expected = "two choices of rank 0")]
fn two_of_one_rank_are_a_mistake() {
    once(
        &column(vec![two("a", 0).into(), two("b", 0).into()]),
        100.0,
        100.0,
    );
}

#[test]
#[should_panic(expected = "\"none\" is empty, so \"short\" after it is never taken")]
fn a_form_after_an_empty_one_is_a_mistake() {
    let none = wrap(vec![nothing()]);
    let short = boxed(5.0, 10.0);
    choice::<T>(
        "words",
        vec![
            form("whole", boxed(50.0, 10.0)),
            form("none", none),
            form("short", short),
        ],
    );
}

/// Lines in two forms break another way, and have a name each.
#[test]
#[should_panic(expected = "holds something else")]
fn two_heights_under_one_name_are_a_mistake() {
    let lines = |words: usize| {
        let words = (0..words).map(|_| boxed(40.0, 10.0)).collect();
        wrap(words).hold("lines")
    };
    let forms = vec![form("full", lines(4)), form("short", lines(2))];
    once(&choice("words", forms), 100.0, 50.0);
}

/// Each form with what the place would need, the one taken in brackets.
#[test]
fn a_layout_can_say_why() {
    let shapes = |name| {
        vec![
            form("wide", boxed(90.0, 10.0).id(name)),
            form("high", boxed(40.0, 30.0).id(name)),
        ]
    };
    let tree = column(vec![
        boxed(20.0, 10.0).into(),
        choice("shape", shapes("a")).into(),
        by_width("other", shapes("b")).into(),
    ]);
    let why = |w| why(&tree, at(w, 70.0), 14.0, &mut H, &Kept::default());
    assert_eq!(
        why(100.0),
        [
            "in 100 x 70: [wide] 100 x 30 high 100 x 50",
            "in 100: [wide] 90 high 40"
        ]
    );
    assert_eq!(
        why(80.0),
        [
            "in 80 x 70: wide 90 x 50 [high] 80 x 70",
            "in 80: wide 90 [high] 40"
        ]
    );
}

/// What a part has no use for once it folded is for one that grows.
#[test]
fn what_folds_leaves_its_room_to_what_grows() {
    let tree = |grow| {
        let cells = (0..4).map(|_| vec![boxed(30.0, 10.0)]).collect();
        let rest = boxed(5.0, 10.0).id("rest").grow(grow);
        let rows = flow(cells).id("rows").into();
        column(vec![
            row(vec![rows, rest, boxed(10.0, 10.0).id("end").into()]).into(),
        ])
    };
    let place = |grow, name| {
        let tree = tree(grow);
        let l = solve(&tree, at(100.0, 50.0), 14.0, &mut H, &mut Kept::default());
        l.place(name).unwrap()
    };
    assert_eq!(place(1.0, "rows").w, 60.0);
    assert_eq!((place(1.0, "rest").w, place(1.0, "end").x), (30.0, 90.0));
    assert_eq!((place(0.0, "rest").w, place(0.0, "end").x), (5.0, 65.0));
}

/// Where what grows can't have its comfort, the rest stays small: a lower
/// window never makes a part of it larger.
#[test]
fn short_of_comfort_the_others_stay_small() {
    let tree = |unfolded: bool| {
        let list = if unfolded {
            boxed(50.0, 200.0).weighed_as(boxed(50.0, 20.0))
        } else {
            boxed(50.0, 20.0)
        };
        page(
            "page",
            column(vec![
                two("stats", 0).into(),
                list.into(),
                nothing().id("graph").grow(1.0).least(50.0).comfort(150.0),
            ]),
        )
    };
    for unfolded in [false, true] {
        let forms: Vec<_> = [220.0, 200.0, 185.0, 150.0, 110.0]
            .map(|h| once(&tree(unfolded), 100.0, h).form("stats"))
            .to_vec();
        let (large, small) = (Some("large"), Some("small"));
        assert_eq!(forms, [large, small, small, small, small], "{unfolded}");
    }
}

/// A column keeps the width asked for it until the one beside it, whatever is
/// in that, is down to its least.
#[test]
fn what_grows_does_not_press_its_neighbour() {
    for words in [2, 10] {
        let main = page(
            "main",
            wrap((0..words).map(|_| boxed(100.0, 10.0)).collect()),
        );
        let side = page("side", boxed(50.0, 10.0)).sized(400.0, 220.0);
        let tree = row(vec![side, main.grow(1.0).least(300.0)]).align(Align::Fill);
        let widths =
            [1500.0, 800.0, 700.0, 600.0].map(|w| once(&tree, w, 300.0).place("side").map(|r| r.w));
        assert_eq!(widths, [400.0, 400.0, 400.0, 300.0].map(Some));
    }
}

/// Free choices need no rank: of two, the first gets the room.
#[test]
fn free_choices_are_made_in_their_order() {
    let more = |name| {
        choice(
            name,
            vec![
                form("long", boxed(60.0, 10.0)),
                form("short", boxed(30.0, 10.0)),
            ],
        )
        .adds_no_line()
    };
    let tree = wrap(vec![more("a"), more("b")]);
    let l = once(&tree, 95.0, 500.0);
    assert_eq!((l.form("a"), l.form("b")), (Some("long"), Some("short")));
}

/// The word more is there while the line has room for it, and the line never
/// breaks for it.
#[test]
fn a_free_choice_costs_no_line() {
    let more = choice(
        "more",
        vec![
            form("long", boxed(60.0, 10.0)),
            form("short", boxed(30.0, 10.0)),
        ],
    );
    let tree = wrap(vec![boxed(50.0, 10.0), more.adds_no_line()]);
    assert_eq!(once(&tree, 122.0, 500.0).form("more"), Some("long"));
    let l = once(&tree, 100.0, 500.0);
    assert_eq!(l.form("more"), Some("short"));
    // Nor when it was there in a wider window.
    let mut kept = Kept::default();
    for (w, form) in [
        (130.0, "long"),
        (112.0, "long"),
        (100.0, "short"),
        (112.0, "short"),
    ] {
        let l = solve(&tree, at(w, 500.0), 14.0, &mut H, &mut kept);
        assert_eq!(l.form("more"), Some(form), "{w}");
    }
}

/// In a place that keeps its width, what fits does not go by how the window
/// came to be that size.
#[test]
fn a_still_width_leaves_nothing_of_the_last_window() {
    let tree = column(vec![
        either("reading", boxed(100.0, 40.0), boxed(50.0, 10.0))
            .rank(0)
            .into(),
        either("figures", boxed(95.0, 20.0), boxed(60.0, 30.0))
            .rank(1)
            .into(),
    ]);
    let forms = |kept: &mut Kept, h: f32| {
        let l = run(&tree, 100.0, h, kept);
        ["reading", "figures"].map(|name| l.form(name).unwrap())
    };
    for from in [30.0, 45.0, 200.0] {
        let mut kept = Kept::default();
        forms(&mut kept, from);
        assert_eq!(forms(&mut kept, 80.0), ["best"; 2], "from {from}");
        assert_eq!(forms(&mut kept, 30.0), ["least", "best"], "from {from}");
    }
}

/// What is chosen at first is not left for what only a narrower place would have:
/// there is no better one than the best.
#[test]
fn the_first_forms_of_an_epoch_stay() {
    let mut kept = Kept::default();
    let mut forms = |epoch: u32, w: f32| {
        let tree = column(vec![
            either("reading", boxed(100.0, 200.0), boxed(50.0, 10.0))
                .rank(0)
                .into(),
            either("figures", boxed(50.0, 20.0), boxed(50.0, 10.0))
                .rank(1)
                .into(),
        ])
        .epoch(epoch);
        let l = run(&tree, w, 50.0, &mut kept);
        ["reading", "figures"].map(|name| l.form(name).unwrap())
    };
    forms(0, 95.0);
    let first = forms(1, 100.0);
    assert_eq!(first, ["least"; 2]);
    assert_eq!(forms(1, 100.0), first);
}

/// The size of a text and the room for it go by the same form, also where that
/// one is not the narrowest in small text.
#[test]
fn a_page_with_a_free_choice_fits_its_text() {
    let grows = leaf(T(5.0, em(1.0, 1.0), Gives::Nothing));
    let more = either("more", grows, boxed(50.0, 10.0)).adds_no_line();
    let tree = fit_width(pt(8.0), pt(14.0), row(vec![page("page", more).into()]));
    let l = once(&tree, 60.0, 50.0);
    assert!(l.place("page").unwrap().w <= 60.0);
}

/// Close to where the line breaks, the short word is not taken for as costly as
/// the long one.
#[test]
fn a_free_choice_costs_no_line_just_past_a_break() {
    let more = choice(
        "more",
        vec![
            form("long", boxed(60.0, 10.0)),
            form("short", boxed(30.0, 10.0)),
        ],
    );
    let tree = wrap(vec![boxed(50.0, 10.0), more.adds_no_line()]);
    for w in 80..110 {
        assert_eq!(
            once(&tree, w as f32, 500.0).form("more"),
            Some("short"),
            "{w}"
        );
    }
}

/// What has to be decided first is what the others look like, whatever the
/// ranks.
#[test]
fn a_free_choice_comes_after_the_others() {
    let two = |name, long, short| {
        choice(
            name,
            vec![
                form("long", boxed(long, 10.0)),
                form("short", boxed(short, 10.0)),
            ],
        )
    };
    let link = two("link", 60.0, 30.0).adds_no_line();
    let notice = two("notice", 60.0, 30.0).rank(1);
    let tree = wrap(vec![link, notice]);
    for w in 60..160 {
        let l = once(&tree, w as f32, 500.0);
        assert_eq!(l.form("notice"), Some("long"), "{w}");
        assert_eq!(l.size.h, if w < 90 { 20.0 } else { 10.0 }, "{w}");
    }
}

/// Room that grows pushes what follows it to the end, and where there is none
/// to spare the two are a gap apart, not two.
#[test]
fn growing_nothing_adds_no_gap() {
    let tree = row(vec![
        boxed(40.0, 10.0).into(),
        nothing().grow(1.0),
        boxed(30.0, 10.0).id("end").into(),
    ])
    .gap(pt(6.0));
    assert_eq!(least(&tree, 0.0, 14.0, &mut H, &Kept::default()).w, 76.0);
    for (w, x) in [(76.0, 46.0), (100.0, 70.0)] {
        assert_eq!(once(&tree, w, 10.0).place("end").map(|r| r.x), Some(x));
    }
}

#[test]
fn the_last_of_a_wrap_can_have_the_rest_of_its_line() {
    let tree = |n: usize| {
        let mut items: Vec<N> = (0..n).map(|_| boxed(40.0, 10.0)).collect();
        items.push(row(vec![
            nothing().grow(1.0),
            boxed(30.0, 10.0).id("last").into(),
        ]));
        wrap(items).last_fills()
    };
    let place = |n: usize| {
        once(&tree(n), 100.0, 50.0)
            .place("last")
            .map(|r| (r.x, r.y))
    };
    assert_eq!(place(1), Some((70.0, 0.0)));
    assert_eq!(place(2), Some((70.0, 10.0)));
}

/// What is empty again keeps the line it has had.
#[test]
fn a_line_seen_once_keeps_its_height() {
    let tree = |notice: bool| {
        let notice = if notice {
            vec![boxed(20.0, 12.0)]
        } else {
            vec![]
        };
        column(vec![
            wrap(notice).hold("notice").into(),
            boxed(20.0, 10.0).id("under").into(),
        ])
    };
    let mut kept = Kept::default();
    let ys = [false, true, false].map(|n| {
        let tree = tree(n);
        let l = solve(&tree, at(50.0, 50.0), 14.0, &mut H, &mut kept);
        l.place("under").map(|r| r.y)
    });
    assert_eq!(ys, [0.0, 12.0, 12.0].map(Some));
}

/// The least a window can be has room for what has been in it.
#[test]
fn the_least_size_counts_the_room_held() {
    let tree = |w: f32| t(w, 10.0).hold("value");
    let mut kept = Kept::default();
    for w in [2.0, 5.0, 3.0] {
        solve(&tree(w), at(100.0, 50.0), 14.0, &mut H, &mut kept);
    }
    assert_eq!(least(&tree(3.0), 0.0, 14.0, &mut H, &kept).w, 50.0);
}

/// Asked with the layout, whatever form that has, it is the same.
#[test]
fn the_least_size_can_be_asked_with_the_layout() {
    let tree = column(vec![two("a", 0).into(), two("b", 1).into()]);
    let mut kept = Kept::default();
    for (area, form) in [(at(50.0, 100.0), "large"), (at(50.0, 20.0), "small")] {
        let (layout, with_it) = solve_and_least(&tree, area, Some(30.0), 14.0, &mut H, &mut kept);
        assert_eq!(layout.form("b"), Some(form));
        assert_eq!(with_it, Some(least(&tree, 30.0, 14.0, &mut H, &kept)));
    }
}

fn either(name: &'static str, best: N, least: N) -> N {
    choice(name, vec![form("best", best), form("least", least)])
}

/// Where there is no room for the comfort of what grows, a form on screen
/// stays as well while the place, or what is held in it, is by an edge.
#[test]
fn a_place_short_of_comfort_does_not_flicker() {
    let tree = |wide: f32| {
        column(vec![
            either("reading", boxed(50.0, 40.0), boxed(wide, 10.0).hold("line")).into(),
            nothing().grow(1.0).least(20.0).comfort(200.0),
        ])
    };
    for places in [
        [(100.0, 100.0), (99.0, 100.0)],
        [(100.0, 100.0), (100.0, 101.0)],
    ] {
        let mut kept = Kept::default();
        let shown: Vec<_> = (0..6)
            .map(|i| {
                let (w, wide) = places[i % 2];
                let tree = tree(wide);
                let l = run(&tree, w, 100.0, &mut kept);
                l.form("reading").unwrap()
            })
            .collect();
        assert!(shown[1..].iter().all(|s| *s == shown[1]), "{shown:?}");
        // With more of a margin it is the lower one that shows.
        let tree = tree(100.0);
        let l = run(&tree, 130.0, 100.0, &mut kept);
        assert_eq!(l.form("reading"), Some("least"));
    }
}

/// A row that shrinks to its width keeps its size as a part of it goes and
/// comes back.
#[test]
fn a_held_row_keeps_its_size_without_some_of_its_parts() {
    let row_of = |parts: usize| {
        let parts = [2.3, 1.7, 0.9, 3.1, 1.3, 2.9].into_iter().take(parts);
        let texts = parts.map(|w| leaf(T(w, em(1.0, 0.0), Gives::Nothing)).into());
        row(texts.collect()).gap(em(0.3, 0.0)).hold("row")
    };
    let mut kept = Kept::default();
    for w in 0..2000 {
        let w = 60.0 + w as f32 * 0.1;
        let sizes: Vec<f32> = [6, 2, 6, 2]
            .into_iter()
            .map(|parts| {
                let tree = fit_width(pt(1.0), pt(90.0), row_of(parts).id("row"));
                run(&tree, w, 300.0, &mut kept).scale("row").unwrap()
            })
            .collect();
        assert!(sizes.iter().all(|s| *s == sizes[0]), "{w}: {sizes:?}");
    }
}

/// Text that can fold or be cut is smaller first, and what is there only where
/// there is room costs none of its size.
#[test]
fn text_shrinks_before_anything_else_gives_way() {
    let text = |ems, gives| leaf(T(ems, em(1.0, 0.0), gives));
    let size = |node: N, w: f32| {
        let tree = column(vec![fit_width(pt(10.0), pt(20.0), node.id("text")).into()]);
        let l = once(&tree, w, 500.0);
        (l.scale("text").unwrap(), l.place("text").unwrap().h)
    };
    // Ten ems: whole at 15 points in 150, and at the least size in 100.
    for gives in [Gives::Nothing, Gives::Letters, Gives::Lines] {
        for (w, points) in [(300.0, 20.0), (150.0, 15.0), (100.0, 10.0)] {
            let (size, high) = size(text(10.0, gives), w);
            assert!((size - points).abs() < 0.01, "{gives:?} in {w}: {size}");
            assert!((high - points).abs() < 0.1, "{gives:?} in {w}: {high}");
        }
    }
    assert_eq!(size(text(10.0, Gives::Letters), 60.0), (10.0, 10.0));
    assert_eq!(size(text(10.0, Gives::Lines), 60.0), (10.0, 20.0));

    let more = || {
        choice(
            "more",
            vec![
                form("more", text(5.0, Gives::Nothing)),
                form("none", nothing()),
            ],
        )
    };
    let line = || {
        row(vec![
            text(10.0, Gives::Nothing).into(),
            more().adds_no_line().into(),
        ])
    };
    assert_eq!(size(line(), 150.0), (15.0, 15.0));
}

/// What scrolls has the height it takes before anything beside it grows.
#[test]
fn a_scroll_has_its_height_before_room_grows() {
    let rows = || flow((0..12).map(|_| vec![boxed(50.0, 10.0)]).collect());
    let tree = column(vec![
        boxed(50.0, 33.0).into(),
        row(vec![
            column(vec![
                scroll("rows", 8.0, 1, rows()).into(),
                nothing().grow(0.001),
            ])
            .into(),
            boxed(10.0, 10.0).into(),
        ])
        .align(Align::Fill)
        .grow(0.001),
    ]);
    for h in 100..200 {
        let l = once(&tree, 100.0, h as f32);
        let has = l.place("rows").unwrap().h;
        assert_eq!(has, (h as f32 - 33.0).min(120.0), "at {h}");
    }
}

/// It takes the height of its row as well where that doesn't fill it.
#[test]
fn a_scroll_takes_its_height_in_any_row() {
    let rows = || flow((0..6).map(|_| vec![boxed(50.0, 10.0)]).collect());
    for align in [Align::Center, Align::Start, Align::Fill, Align::Baseline] {
        let parts = vec![
            scroll("rows", 0.0, 1, rows()).into(),
            boxed(10.0, 10.0).into(),
        ];
        let tree = column(vec![row(parts).align(align).into()]);
        let l = once(&tree, 100.0, 200.0);
        assert_eq!(l.place("rows").unwrap().h, 60.0, "{align:?}");
    }
}

/// In a centered column too, where a wrap has only the width it has use for.
#[test]
fn a_centered_wrap_keeps_its_lines() {
    let mut kept;
    let size_with = |kept: &mut Kept, words: usize, h: f32| {
        let words = (0..words)
            .map(|_| leaf(T(2.0, em(1.0, 1.0), Gives::Nothing)))
            .collect();
        let ways = vec![form(
            "one",
            column(vec![wrap(words).hold("words").into()]).align(Align::Center),
        )];
        run(&fill("big", 5.0, 500.0, ways), 100.0, h, kept).scale("big")
    };
    // On one line and on two, by the height.
    for (words, h) in [(3, 60.0), (3, 20.0), (7, 40.0)] {
        kept = Kept::default();
        let most = size_with(&mut kept, words, h);
        for words in [words - 1, words, 1, words] {
            assert_eq!(size_with(&mut kept, words, h), most, "{words} in {h}");
        }
    }
}

/// The lines of a wrap keep their height, however the ones that stay differ.
#[test]
fn held_lines_keep_their_height() {
    let mut kept = Kept::default();
    let mut most: f32 = 0.0;
    for heights in [&[12.0][..], &[10.0], &[12.0, 10.0], &[10.0], &[]] {
        let lines = heights.iter().map(|h| boxed(80.0, *h)).collect();
        let tree = column(vec![
            wrap(lines).hold("lines").into(),
            boxed(5.0, 5.0).id("under").into(),
        ]);
        most = most.max(heights.iter().sum());
        let l = run(&tree, 100.0, 200.0, &mut kept);
        assert_eq!(x(&l, "under").1, most, "{heights:?}");
    }
}

/// What was held in a mode is let go once it changes, for the widths as well
/// that were not asked about in the other.
#[test]
fn an_epoch_lets_go_of_every_height() {
    let mut kept = Kept::default();
    let mut high = |mode: &str, lines: usize, w: f32| {
        let lines = (0..lines).map(|_| boxed(40.0, 10.0)).collect();
        let tree = wrap(lines).hold("lines").epoch(mode);
        run(&tree, w, f32::INFINITY, &mut kept).size.h
    };
    let (seen, held) = (high("V", 2, 50.0), high("V", 1, 50.0));
    assert_eq!((seen, held), (20.0, 20.0));
    assert_eq!(high("A", 1, 60.0), 10.0);
    assert_eq!(high("V", 1, 50.0), 10.0);
}

/// In a part as high as it takes, the lines of a held wrap come back together
/// with width to spare: at the edge what is under the part would move each time.
#[test]
fn a_held_wrap_folds_once_by_an_edge() {
    let bar = wrap(vec![boxed(60.0, 10.0), boxed(40.0, 10.0)]).hold("bar");
    let mut kept = Kept::default();
    let mut high = |w: f32| run(&bar, w, f32::INFINITY, &mut kept).size.h;
    let widths = [100.0, 99.0, 100.0, 99.0, 111.0, 112.0, 100.0];
    assert_eq!(
        widths.map(&mut high),
        [10.0, 20.0, 20.0, 20.0, 20.0, 10.0, 10.0]
    );
}

/// Both where that is all there is and beside something, a window that has just
/// widened is laid out as it stays.
#[test]
fn a_held_wrap_is_the_same_in_the_next_frame() {
    let words = || wrap(vec![boxed(50.0, 10.0); 3]).hold("words");
    let beside = row(vec![words().into(), boxed(20.0, 10.0).id("beside").into()]);
    let mut kept = Kept::default();
    let mut left = |w: f32| x(&run(&beside, w, f32::INFINITY, &mut kept), "beside").0;
    assert_eq!([70.0, 135.0, 135.0].map(&mut left), [50.0, 100.0, 100.0]);

    let more = either("more", boxed(35.0, 10.0), boxed(25.0, 10.0)).adds_no_line();
    let alone = wrap(vec![boxed(60.0, 10.0), more]).hold("alone");
    let mut kept = Kept::default();
    let mut drawn = |w: f32| {
        let l = run(&alone, w, f32::INFINITY, &mut kept);
        (l.form("more").unwrap(), l.size.h)
    };
    drawn(70.0);
    assert_eq!([100.0; 2].map(&mut drawn), [("least", 10.0); 2]);
}

/// A loose cell that its column no longer has room for moves it, so a table can
/// be wider in smaller text. What it was found to fit in is still enough for it.
#[test]
fn a_table_wider_in_smaller_text_fits_where_it_was_put() {
    let grows = leaf(T(6.0, em(1.0, 1.0), Gives::Nothing));
    let table = table(vec![
        vec![
            cell(boxed(100.0, 10.0)),
            cell(boxed(50.0, 10.0)).ends().loose(),
        ],
        vec![cell(nothing()), cell(boxed(70.0, 10.0)).loose()],
        vec![cell(nothing()), cell(grows.id("grows"))],
    ]);
    let wide = |size: f32| least(&table, 0.0, size, &mut H, &Kept::default()).w;
    assert_eq!((wide(10.0), wide(5.0)), (170.0, 190.0));
    let fitted = || fit_width(pt(5.0), pt(10.0), table.clone());
    let places = [
        column(vec![fitted().into()]).align(Align::Center),
        row(vec![fitted().into()]),
        wrap(vec![fitted()]),
        flow(vec![vec![fitted()]]),
    ];
    for place in places {
        let l = once(&place, 200.0, 100.0);
        assert_eq!(l.scale("grows"), Some(10.0), "{}", place.sketch());
    }
}

/// A column counts as the highest it has been, so that a panel whose content
/// comes and goes does not change form with it. It is drawn as high as it is.
#[test]
fn a_held_column_keeps_its_form() {
    let mut kept = Kept::default();
    let mut form_of = |epoch: u32, lines: usize| {
        let lines = (0..lines).map(|_| boxed(10.0, 10.0).into()).collect();
        let forms = vec![
            form("full", column(lines).hold("full").id("full")),
            form("line", boxed(10.0, 10.0)),
        ];
        let tree = choice("panel", forms).epoch(epoch);
        let l = run(&tree, 100.0, 50.0, &mut kept);
        let high = l.place("full").map(|place| place.h);
        (l.form("panel").unwrap(), high)
    };
    assert_eq!(form_of(0, 3), ("full", Some(50.0)));
    assert_eq!(form_of(0, 6).0, "line");
    assert_eq!(form_of(0, 3).0, "line", "as high as it was");
    assert_eq!(form_of(1, 3).0, "full", "of something else");
}

/// Its columns are as wide as what is in them; what is loose or over several
/// only keeps clear of what is beside it, and moves columns where it must.
#[test]
fn a_table_s_rows_stand_on_the_same_columns() {
    let table = |name: f32, note: f32| {
        table(vec![
            vec![
                cell(nothing()),
                cell(boxed(name, 10.0).id("name")).over(2).centred(),
            ],
            vec![
                cell(boxed(20.0, 10.0)),
                cell(boxed(30.0, 10.0).id("number")).ends(),
                cell(boxed(10.0, 10.0).id("unit")),
                cell(boxed(40.0, 10.0).id("second")).ends(),
            ],
            vec![
                cell(nothing()),
                cell(boxed(12.0, 10.0).id("short")).ends(),
                cell(boxed(note, 10.0)).loose(),
                cell(boxed(20.0, 10.0).id("after")).ends(),
            ],
        ])
        .column_gaps(vec![pt(8.0), pt(2.0), pt(8.0)], pt(2.0))
        .line_gap(pt(3.0))
    };
    let tree = table(20.0, 5.0);
    let l = once(&tree, 200.0, 100.0);
    assert_eq!(l.size, Size { w: 118.0, h: 36.0 });
    assert_eq!(x(&l, "number"), (28.0, 13.0));
    assert_eq!(x(&l, "unit"), (60.0, 13.0));
    assert_eq!(x(&l, "second"), (78.0, 13.0));
    assert_eq!(x(&l, "short"), (46.0, 26.0), "ends where the number does");
    assert_eq!(x(&l, "name"), (39.0, 0.0), "over the middle of both");
    // One that reaches out of its column has the room its row leaves.
    let tree = table(20.0, 30.0);
    let l = once(&tree, 200.0, 100.0);
    assert_eq!(x(&l, "second"), (78.0, 13.0));
    assert_eq!(x(&l, "after"), (98.0, 26.0));
    // And with none left, what follows moves on by what it lacks.
    let tree = table(20.0, 40.0);
    let l = once(&tree, 200.0, 100.0);
    assert_eq!(x(&l, "after"), (102.0, 26.0));
    assert_eq!(x(&l, "second"), (82.0, 13.0));
    // A name wider than its columns stays inside the table.
    let tree = table(120.0, 5.0);
    let l = once(&tree, 200.0, 100.0);
    assert_eq!(x(&l, "name").0, 0.0);
    assert_eq!(l.size.w, 129.0);
}

#[test]
fn a_table_s_texts_share_a_baseline() {
    let tree = table(vec![vec![
        cell(t(1.0, 20.0)),
        cell(t(1.0, 10.0).id("small")),
    ]]);
    assert_eq!(x(&once(&tree, 100.0, 50.0), "small"), (20.0, 8.0));
}

/// The baseline of anything that can stand in a row is that of the text it
/// starts with, wherever that is in it.
#[test]
fn a_part_stands_on_the_baseline_of_its_first_text() {
    let first = || t(1.0, 10.0).id("first");
    let large = || t(1.0, 20.0);
    let parts = [
        row(vec![first().into(), large().into()]).align(Align::Baseline),
        row(vec![first().into(), large().into()]),
        row(vec![first().into(), large().into()]).align(Align::Start),
        row(vec![nothing().into(), first().into(), large().into()]),
        column(vec![nothing().into(), first().into(), large().into()]),
        column(vec![row(vec![first().into(), large().into()]).into()]),
        sized_text(
            pt(10.0),
            leaf(T(1.0, em(1.0, 5.0), Gives::Nothing)).id("first"),
        ),
        first().within(T(0.0, pt(0.0), Gives::Nothing), Size { w: 3.0, h: 2.0 }),
        by_width("form", vec![form("one", first())]),
        either("form", first(), first()),
        first().weighed_as(nothing()),
    ];
    for part in parts {
        let name = part.sketch();
        for tree in [
            row(vec![t(1.0, 30.0).id("beside").into(), part.clone().into()]).align(Align::Baseline),
            table(vec![vec![cell(t(1.0, 30.0).id("beside")), cell(part)]]),
        ] {
            let l = once(&tree, 200.0, 100.0);
            let base = |name: &str, size: f32| x(&l, name).1 + size * 0.8;
            assert_eq!(base("first", 10.0), base("beside", 30.0), "{name}");
        }
    }
}

#[test]
fn the_first_form_the_width_has_room_for() {
    let forms = vec![
        form("far", boxed(90.0, 10.0)),
        form("near", boxed(60.0, 10.0)),
        form("under", boxed(30.0, 20.0)),
    ];
    let tree = by_width("shape", forms);
    for (w, shape) in [
        (90.0, "far"),
        (89.0, "near"),
        (60.0, "near"),
        (59.0, "under"),
        (10.0, "under"),
    ] {
        let l = solve(&tree, at(w, 50.0), 14.0, &mut H, &mut Kept::default());
        assert_eq!(l.form("shape"), Some(shape), "{w}");
    }
    let least = least(&tree, 0.0, 14.0, &mut H, &Kept::default());
    assert_eq!(least, Size { w: 30.0, h: 20.0 });
}

#[test]
fn the_lines_after_the_first_hang() {
    let items = |last: &str| {
        (0..4)
            .map(|_| boxed(30.0, 10.0))
            .chain([boxed(30.0, 10.0).id(last)])
    };
    let tree = wrap(items("last").collect()).hanging(pt(12.0));
    // Three on the first, and the two after it start further in.
    let l = once(&tree, 95.0, 50.0);
    assert_eq!(x(&l, "last"), (42.0, 10.0));
    // With no room for that, one goes a line further down.
    let l = once(&tree, 71.0, 50.0);
    assert_eq!(x(&l, "last"), (12.0, 30.0));
}
