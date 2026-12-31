//! The promises on trees a window is really made of (`common/meter.rs`).
#![allow(clippy::unwrap_used, reason = "a test's helpers may panic")]
#[path = "common/meter.rs"]
mod meter;
use dmm_layout::*;
use meter::*;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn len(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * (self.below(10_000) as f32 / 10_000.0)
    }
    fn pick<T: Clone>(&mut self, of: &[T]) -> T {
        of[self.below(of.len() as u64) as usize].clone()
    }
}
type Rects = Vec<(String, Rect)>;
/// A seed of its own for each run asked for with `SEED`.
fn rng(n: u64) -> Rng {
    Rng(n + 1000
        * std::env::var("SEED")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0))
}
/// This many cases, or for a quick run a twentieth: `ALL=1` runs them all.
fn trees(all: u64) -> u64 {
    if std::env::var_os("ALL").is_some() {
        all
    } else {
        all / 20
    }
}
fn at(w: f32, h: f32) -> Rect {
    Rect {
        x: 0.0,
        y: 0.0,
        w,
        h,
    }
}
fn rects(l: &Layout<Leaf>) -> Rects {
    l.events
        .iter()
        .filter_map(|e| match e {
            Event::Leaf { leaf, rect, .. } => Some((format!("{leaf:?}"), *rect)),
            Event::Scroll { rect, .. } => Some(("scroll".into(), *rect)),
            _ => None,
        })
        .collect()
}
const CHOICES: [&str; 8] = [
    "big",
    "mode line",
    "reading line",
    "sub-values",
    "reading",
    "stats",
    "specs",
    "presets",
];
fn forms(l: &Layout<Leaf>) -> Vec<(&'static str, &'static str)> {
    CHOICES
        .iter()
        .filter_map(|n| Some((*n, l.form(n)?)))
        .collect()
}
fn run(
    tree: &Node<Leaf>,
    w: f32,
    h: f32,
    kept: &mut Kept,
) -> (Rects, Vec<(&'static str, &'static str)>) {
    let l = solve(tree, at(w, h), 14.0, &mut Rough, kept);
    assert_eq!(l.fault, None);
    (rects(&l), forms(&l))
}
fn reading(r: &mut Rng) -> Reading {
    let n = r.pick(&[0usize, 1, 2, 3, 5, 6, 9, 14, 15]);
    let mut m = power(n);
    m.value = r.pick(&["1.234", "-123.45", "OL", "220.00"]).into();
    m.unit = r.pick(&["V", "mV", "MOhm"]).into();
    m.badges = r
        .pick(&[
            vec![],
            vec!["AUTO"],
            vec!["AUTO", "HOLD", "REL"],
            vec!["AUTO", "HOLD", "REL", "HI LIMIT", "MIN/MAX"],
        ])
        .into_iter()
        .map(String::from)
        .collect();
    m.unfolded = r.below(4) == 0;
    m.notice = r.below(4) == 0;
    m
}
fn tree(r: &mut Rng, m: Reading, w: f32, kind: u64) -> Node<Leaf> {
    match kind {
        0 => Window {
            reading: m,
            pct: r.pick(&[1.0, 1.0, 1.5]),
            recording: 160.0,
            side: 300.0,
        }
        .tree(w),
        1 => m.big(false),
        _ => m.big(true),
    }
}

/// Whatever came before, a second frame with nothing changed is the same.
#[test]
fn a_frame_drawn_again_is_the_same() {
    let mut r = rng(7);
    for case in 0..trees(1500) {
        let mut kept = Kept::default();
        let kind = r.below(3);
        for _ in 0..4 {
            let m = reading(&mut r);
            let (w, h) = (r.len(240.0, 1400.0), r.len(150.0, 1000.0));
            let seed = r.next();
            let t = tree(&mut Rng(seed | 1), m.clone(), w, kind);
            let a = run(&t, w, h, &mut kept);
            let b = run(&t, w, h, &mut kept);
            assert_eq!(a, b, "case {case} kind {kind} {w}x{h} {m:?}");
        }
    }
}

/// Once every width has been seen, nothing that ticks moves anything.
#[test]
fn values_ticking_move_nothing() {
    let mut r = rng(11);
    for case in 0..trees(600) {
        let (w, h, kind) = (r.len(240.0, 1400.0), r.len(150.0, 1000.0), r.below(3));
        let mut m = power(r.pick(&[0, 1, 5, 15]));
        let mut kept = Kept::default();
        let mut was: Option<Vec<Rect>> = None;
        for f in 0..36 {
            m.value = ["1.234", "-0.004", "123.45", "OL"][f % 4].into();
            m.unit = ["V", "mV"][f / 2 % 2].into();
            for a in &mut m.aux {
                a.value = ["9.99", "10.00", "-10.00"][f % 3].into();
            }
            let t = tree(&mut Rng(3), m.clone(), w, kind);
            let at: Vec<Rect> = run(&t, w, h, &mut kept)
                .0
                .into_iter()
                .map(|(_, r)| r)
                .collect();
            // The first dozen frames show every text there is.
            if f >= 12 {
                if let Some(was) = &was {
                    for (a, b) in was.iter().zip(&at) {
                        assert!(
                            (a.x - b.x).abs() < 0.01 && (a.y - b.y).abs() < 0.01,
                            "case {case} frame {f} kind {kind} {w}x{h} n{}: {a:?} to {b:?}",
                            m.aux.len()
                        );
                    }
                }
                was = Some(at);
            }
        }
    }
}

/// A badge that comes and goes moves the sub-values once at most.
#[test]
fn a_badge_moves_the_rows_once() {
    let mut r = rng(13);
    for _ in 0..trees(400) {
        let (w, h) = (r.len(240.0, 900.0), r.len(300.0, 1000.0));
        let mut m = power(r.pick(&[1, 5, 15]));
        let mut kept = Kept::default();
        let mut tops = Vec::new();
        for f in 0..10 {
            m.badges = if f % 2 == 0 {
                vec!["AUTO".into()]
            } else {
                vec![
                    "AUTO".into(),
                    "HOLD".into(),
                    "HI LIMIT".into(),
                    "SCALED".into(),
                ]
            };
            let t = tree(&mut Rng(3), m.clone(), w, 0);
            let (parts, forms) = run(&t, w, h, &mut kept);
            let mut names = parts.into_iter();
            let top = names.find(|(l, _)| l.contains("Voltage")).unwrap().1.y;
            if tops.last().is_none_or(|(last, _)| *last != top) {
                tops.push((top, forms));
            }
        }
        assert!(tops.len() <= 2, "at {w}x{h}: {tops:?}");
    }
}

/// A window a point larger or smaller, over and over, never changes a form
/// more than once, unless it is whole in one of the two and scrolls in the
/// other.
#[test]
fn a_window_by_an_edge_does_not_flicker() {
    let mut r = rng(17);
    for _ in 0..trees(600) {
        let (w, h, kind) = (r.len(240.0, 1400.0), r.len(150.0, 1000.0), r.below(3));
        if w < COLUMNS_FROM && w + 1.0 >= COLUMNS_FROM {
            // Another window on each side.
            continue;
        }
        let m = power(r.pick(&[0, 1, 5, 15]));
        let mut kept = Kept::default();
        let mut seen: Vec<Vec<(&str, &str)>> = Vec::new();
        let mut scrolls = [false; 2];
        for f in 0..8 {
            let (w, h) = (w + (f % 2) as f32, h + (f % 2) as f32);
            let t = tree(&mut Rng(3), m.clone(), w, kind);
            let l = solve(&t, at(w, h), 14.0, &mut Rough, &mut kept);
            scrolls[f % 2] = l.events.iter().any(|e| match e {
                Event::Scroll { rect, height, .. } => *height > rect.h,
                _ => false,
            });
            let forms = forms(&l);
            if seen.last() != Some(&forms) {
                seen.push(forms);
            }
        }
        assert!(
            seen.len() <= 2 || scrolls[0] != scrolls[1],
            "at {w}x{h}, kind {kind}, {} sub-values: {seen:?}",
            m.aux.len()
        );
    }
}

/// A larger window never draws a smaller big meter with the same forms.
#[test]
fn the_big_meter_only_grows_with_its_window() {
    let mut r = rng(19);
    let mut worst = 0.0_f32;
    for _ in 0..trees(500) {
        let m = power(r.pick(&[0, 1, 5, 15]));
        let (mut w, mut h) = (r.len(240.0, 500.0), r.len(150.0, 400.0));
        let t = m.big(false);
        let mut last: Option<(&str, f32)> = None;
        for _ in 0..12 {
            let l = solve(
                &t,
                Rect {
                    x: 0.0,
                    y: 0.0,
                    w,
                    h,
                },
                14.0,
                &mut Rough,
                &mut Kept::default(),
            );
            let form = l.form("big").unwrap();
            let s = l.scale(format!("big {form}")).unwrap();
            if let Some((f, was)) = last
                && f == form
            {
                worst = worst.max(was - s);
                assert!(s >= was - 0.05, "{was} to {s} at {w}x{h} n{}", m.aux.len());
            }
            last = Some((form, s));
            w += r.len(0.0, 60.0);
            h += r.len(0.0, 40.0);
        }
    }
    println!("worst step back {worst}");
}

/// In the least window it asks for and any larger, the big meter is whole.
#[test]
fn the_big_meter_is_whole_from_its_least_size() {
    let mut r = rng(23);
    for _ in 0..trees(600) {
        let m = reading(&mut r);
        let t = m.big(r.below(2) == 0);
        let w = least(&t, 0.0, 14.0, &mut Rough, &Kept::default()).w
            + r.len(0.0, 300.0) * r.below(2) as f32;
        let h = least(&t, w, 14.0, &mut Rough, &Kept::default()).h
            + r.len(0.0, 300.0) * r.below(2) as f32;
        let (parts, _) = run(&t, w, h, &mut Kept::default());
        for (name, p) in parts {
            assert!(
                p.right() <= w + 0.02 && (name != "scroll" || p.bottom() <= h + 0.02),
                "{name} {p:?} at {w}x{h} {m:?}"
            );
        }
    }
}

/// The sub-values come before the reading's size: they are all there with the
/// short reading before the full one is with some of them.
#[test]
fn sub_values_outrank_the_readings_size() {
    let mut seen = Vec::new();
    for h in (120..900).step_by(5) {
        let t = page("page", power(15).panel(1.0));
        let l = solve(
            &t,
            at(462.0, h as f32),
            14.0,
            &mut Rough,
            &mut Kept::default(),
        );
        let now = (l.form("sub-values").unwrap(), l.form("reading").unwrap());
        if seen.last() != Some(&now) {
            seen.push(now);
        }
    }
    assert_eq!(
        seen,
        [("folded", "short"), ("all", "short"), ("all", "full")]
    );
}

/// `cargo test --release --test window cost -- --ignored --nocapture`
#[test]
#[ignore]
fn cost() {
    for (n, w, h) in [
        ("window", 1280.0, 800.0),
        ("phone", 400.0, 780.0),
        ("big", 1280.0, 800.0),
        ("small", 300.0, 240.0),
    ] {
        let mut kept = Kept::default();
        let win = Window {
            reading: power(15),
            pct: 1.0,
            recording: 160.0,
            side: 300.0,
        };
        let t = match n {
            "window" | "phone" => win.tree(w),
            _ => power(15).big(false),
        };
        let start = std::time::Instant::now();
        run(&t, w, h, &mut kept);
        let first = start.elapsed();
        let start = std::time::Instant::now();
        for _ in 0..200 {
            run(&t, w, h, &mut kept);
        }
        let again = start.elapsed() / 200;
        let start = std::time::Instant::now();
        for i in 0..200 {
            run(&t, w + i as f32, h, &mut kept);
        }
        println!(
            "{n}: {first:?} first, {again:?} a frame, {:?} while resized",
            start.elapsed() / 200
        );
    }
}
