//! Trees no one would write: the promises are the engine's, not a window's.
#![allow(clippy::unwrap_used, reason = "a test's helpers may panic")]
mod common;
use common::*;
use dmm_layout::*;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        (self.next() >> 7) % n
    }
    fn len(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * (self.below(10_000) as f32 / 10_000.0)
    }
}
const KEYS: [&str; 4] = ["a", "b", "c", "d"];
/// `wide` scales what is held: the content of the moment.
struct Make {
    r: Rng,
    next: u64,
    wide: f32,
    /// Its arrangements have no choices in them, nor has what scrolls.
    in_fill: bool,
}
impl Make {
    fn name(&mut self) -> u64 {
        self.next += 1;
        self.next
    }
    fn word(&mut self) -> N {
        let n = self.name();
        let held = self.r.below(2) == 0;
        let text = [pt(12.0), em(0.4, 11.0), em(1.0, 8.0)][self.r.below(3) as usize];
        let cut = self.r.below(3) == 0;
        let w = self.r.len(0.5, 6.0) * if held { self.wide } else { 1.0 };
        let l = leaf(Part {
            w,
            h: self.r.len(0.8, 2.0),
            text,
            cut,
            folds: false,
            n,
        });
        if held { l.hold(n) } else { l }
    }
    fn words(&mut self) -> N {
        let n = self.name();
        match self.r.below(5) {
            0 => row(vec![self.word().into(), self.word().into()]).gap(pt(2.0)),
            1 => row(vec![self.word().into(), self.word().into()])
                .gap(em(0.1, 2.0))
                .hold(n),
            2 if !self.in_fill => {
                let forms = vec![
                    form("a", row(vec![self.word().into(), self.word().into()])),
                    form("b", self.word()),
                ];
                self.choice(n, forms)
            }
            _ => self.word(),
        }
    }
    fn choice(&mut self, n: u64, forms: Vec<Form<Part>>) -> N {
        let c = choice(n, forms).rank(n as u8);
        if self.r.below(4) == 0 {
            c.adds_no_line()
        } else {
            c
        }
    }
    fn kids(&mut self, depth: u32, most: u64) -> Vec<N> {
        (0..1 + self.r.below(most))
            .map(|_| self.tree(depth - 1))
            .collect()
    }
    fn forms(&mut self, depth: u32) -> Vec<Form<Part>> {
        self.kids(depth, 3)
            .into_iter()
            .zip(KEYS)
            .map(|(n, k)| form(k, n))
            .collect()
    }
    fn tree(&mut self, depth: u32) -> N {
        let n = self.name();
        match if depth == 0 { 0 } else { self.r.below(20) } {
            0 | 1 => self.word(),
            2 | 3 => {
                let items = self
                    .kids(depth, 4)
                    .into_iter()
                    .map(|k| match self.r.below(8) {
                        0 => {
                            let was = std::mem::replace(&mut self.in_fill, true);
                            let k = self.tree(depth - 1);
                            self.in_fill = was;
                            scroll(self.name(), 8.0, 1, k).into()
                        }
                        1 => page(self.name(), k).grow(1.0).least(20.0).comfort(40.0),
                        2 => k.sized(60.0, 5.0),
                        3 => k.grow(1.0),
                        _ => k.into(),
                    })
                    .collect();
                column(items)
                    .gap(pt(3.0))
                    .align([Align::Fill, Align::Center][self.r.below(2) as usize])
            }
            4..=6 => {
                let items = self
                    .kids(depth, 4)
                    .into_iter()
                    .map(|k| match self.r.below(8) {
                        0 => k.sized(100.0, 20.0),
                        1 => k.grow(2.0),
                        2 => k.grow(1.0).least(30.0),
                        _ => k.into(),
                    })
                    .collect();
                row(items).gap(em(0.2, 2.0)).align(
                    [Align::Start, Align::Center, Align::Baseline, Align::Fill]
                        [self.r.below(4) as usize],
                )
            }
            7 => {
                let items = (0..1 + self.r.below(6))
                    .map(|_| {
                        let lead = (self.r.below(3) == 0).then(|| self.word());
                        (lead, self.words())
                    })
                    .collect();
                let w = wrap_led(items)
                    .gap(pt(4.0))
                    .line_gap(pt(1.0))
                    .hanging(pt(self.r.below(2) as f32 * 12.0));
                let w = if self.r.below(3) == 0 {
                    w.last_fills()
                } else {
                    w
                };
                if self.r.below(2) == 0 { w.hold(n) } else { w }
            }
            8..=10 if !self.in_fill => {
                let forms = self.forms(depth);
                self.choice(n, forms)
            }
            11 => {
                let k = self.tree(depth - 1);
                page(n, k)
            }
            12 => {
                let k = self.tree(depth - 1);
                fit_width(pt(6.0), em(1.0, 6.0), k)
            }
            13 => {
                let was = std::mem::replace(&mut self.in_fill, true);
                let forms = self.forms(depth);
                self.in_fill = was;
                fill(n, 6.0, 200.0, forms)
            }
            14 => {
                let k = self.tree(depth - 1);
                k.within(
                    Part {
                        w: 0.0,
                        h: 0.0,
                        text: pt(0.0),
                        cut: false,
                        folds: false,
                        n,
                    },
                    Size { w: 4.0, h: 2.0 },
                )
            }
            15 => leaf(Part {
                w: self.r.len(10.0, 60.0),
                h: 1.2,
                text: pt(12.0),
                cut: false,
                folds: true,
                n,
            }),
            16 => {
                let (k, by) = (self.tree(depth - 1), self.word());
                page(n, k.weighed_as(by))
            }
            17 => {
                let across = 2 + self.r.below(3) as usize;
                let rows = (0..1 + self.r.below(5))
                    .map(|_| {
                        let mut row = vec![];
                        let mut at = 0;
                        while at < across {
                            let over = 1 + self.r.below((across - at) as u64) as usize;
                            at += over;
                            let one = cell(self.word()).over(over);
                            let one = [one.clone(), one.clone().ends(), one.centred()]
                                [self.r.below(3) as usize]
                                .clone();
                            row.push(if self.r.below(3) == 0 {
                                one.loose()
                            } else {
                                one
                            });
                        }
                        row
                    })
                    .collect();
                table(rows)
                    .column_gaps(vec![pt(5.0); across - 1], pt(3.0))
                    .line_gap(pt(2.0))
            }
            18 => {
                let forms = self.forms(depth);
                by_width(n, forms)
            }
            _ => {
                let rows = (0..1 + self.r.below(7))
                    .map(|_| {
                        let n = self.name();
                        vec![
                            leaf(Part {
                                w: self.r.len(1.0, 5.0),
                                h: 1.2,
                                text: em(0.4, 11.0),
                                cut: true,
                                folds: false,
                                n,
                            }),
                            self.word(),
                        ]
                    })
                    .collect();
                flow(rows)
                    .gaps(&[pt(4.0)], pt(10.0))
                    .line_gap(pt(2.0))
                    .ends(&[false, true])
            }
        }
    }
}
fn tree(seed: u64, depth: u32, wide: f32) -> N {
    Make {
        r: Rng(seed ^ 0xabcdef),
        next: 0,
        wide,
        in_fill: false,
    }
    .tree(depth)
}
fn run(t: &N, w: f32, h: f32, kept: &mut Kept) -> Vec<(u64, Rect)> {
    let l = solve(
        t,
        Rect {
            x: 0.0,
            y: 0.0,
            w,
            h,
        },
        14.0,
        &mut Parts,
        kept,
    );
    if let Some(fault) = &l.fault {
        panic!("{w}x{h} {fault}");
    }
    seen(&l)
}
/// `f` on `TREES` trees of each depth, other ones for each `SEED`; the failure
/// told is of the shallowest tree.
fn cases(f: impl Fn(u64, u32) + Sync) {
    let base: u64 = std::env::var("SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);
    let trees: u64 = std::env::var("TREES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(200);
    for depth in 1..=4 {
        let bad = std::sync::Mutex::new(Vec::new());
        std::thread::scope(|s| {
            for t in 0..4u64 {
                let (f, bad) = (&f, &bad);
                s.spawn(move || {
                    for c in 0..trees / 4 {
                        let seed = (base * 1_000_003 + t * trees + c)
                            .wrapping_mul(0x9e37_79b9_7f4a_7c15)
                            | 1;
                        if let Err(e) =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                f(seed, depth)
                            }))
                        {
                            let m = e
                                .downcast_ref::<String>()
                                .cloned()
                                .or(e.downcast_ref::<&str>().map(|s| s.to_string()))
                                .unwrap_or_default();
                            bad.lock().unwrap().push((seed, m));
                        }
                    }
                });
            }
        });
        let mut bad = bad.into_inner().unwrap();
        bad.sort_by_key(|(s, m)| tree(*s, depth, 1.0).sketch().len() * 100 + m.len());
        assert!(
            bad.is_empty(),
            "FAIL {} at depth {depth}, seed {}: {}\nTREE {}",
            bad.len(),
            bad[0].0,
            bad[0].1,
            tree(bad[0].0, depth, 1.0).sketch()
        );
    }
}

#[test]
fn again_is_the_same() {
    cases(|seed, depth| {
        let (mut kept, mut r) = (Kept::default(), Rng(seed));
        for _ in 0..3 {
            let (w, h, wide) = (r.len(60.0, 900.0), r.len(60.0, 900.0), r.len(0.5, 1.5));
            let t = tree(seed, depth, wide);
            let a = run(&t, w, h, &mut kept);
            let b = run(&t, w, h, &mut kept);
            assert!(a == b, "seed {seed} {w}x{h} FIRST {a:?} SECOND {b:?}");
        }
    });
}

#[test]
fn seen_content_never_moves_things_again() {
    cases(|seed, depth| {
        let (mut kept, mut r) = (Kept::default(), Rng(seed));
        let (w, h) = (r.len(60.0, 900.0), r.len(60.0, 900.0));
        let mut was: Option<Vec<(u64, Rect)>> = None;
        for f in 0..14 {
            let t = tree(seed, depth, [1.0, 1.4, 0.7][f % 3]);
            let at = run(&t, w, h, &mut kept);
            if f < 6 {
                continue;
            }
            if let Some(was) = &was {
                assert_eq!(was.len(), at.len(), "seed {seed} {w}x{h}");
                for (a, b) in was.iter().zip(&at) {
                    assert!(
                        (a.1.y - b.1.y).abs() < 0.02 && (a.1.x - b.1.x).abs() < 0.02,
                        "seed {seed} frame {f} {w}x{h} {a:?} {b:?}"
                    );
                }
            }
            was = Some(at);
        }
    });
}

/// In its least size and any larger, nothing overlaps or leaves its place.
#[test]
fn nothing_overlaps_from_the_least_size_up() {
    cases(|seed, depth| {
        let mut r = Rng(seed);
        let t = tree(seed, depth, 1.0);
        let w = least(&t, 0.0, 14.0, &mut Parts, &Kept::default()).w
            + r.len(0.0, 200.0) * r.below(2) as f32;
        let w = units(w);
        let h = least(&t, w, 14.0, &mut Parts, &Kept::default()).h
            + r.len(0.0, 200.0) * r.below(2) as f32;
        let h = units(h);
        let l = solve(
            &t,
            Rect {
                x: 0.0,
                y: 0.0,
                w,
                h,
            },
            14.0,
            &mut Parts,
            &mut Kept::default(),
        );
        if let Err(why) = sound(&l, w, h) {
            panic!("seed {seed} {w}x{h} {why}");
        }
    });
}

/// One tree looked into: `ONE=seed,depth,w,h cargo test one -- --ignored --nocapture`.
#[test]
#[ignore]
fn one() {
    let v = std::env::var("ONE").unwrap();
    let v: Vec<&str> = v.split(',').collect();
    let (seed, depth, w, h): (u64, u32, f32, f32) = (
        v[0].parse().unwrap(),
        v[1].parse().unwrap(),
        v[2].parse().unwrap(),
        v[3].parse().unwrap(),
    );
    let t = tree(seed, depth, 1.0);
    println!(
        "{} least {:?} at {w} {:?}",
        t.sketch(),
        least(&t, 0.0, 14.0, &mut Parts, &Kept::default()),
        least(&t, w, 14.0, &mut Parts, &Kept::default())
    );
    let mut kept = Kept::default();
    for _ in 0..2 {
        for e in solve(
            &t,
            Rect {
                x: 0.0,
                y: 0.0,
                w,
                h,
            },
            14.0,
            &mut Parts,
            &mut kept,
        )
        .events
        {
            match e {
                Event::Leaf { leaf, rect, .. } => println!(
                    "  {} {:.1} {:.1} {:.1} {:.1}",
                    leaf.n, rect.x, rect.y, rect.w, rect.h
                ),
                Event::Scroll { rect, height, .. } => println!(
                    "  view {:.1} {:.1} {:.1} {:.1} of {height}",
                    rect.x, rect.y, rect.w, rect.h
                ),
                _ => {}
            }
        }
        if let Some(kept) = kept_fault(&t, w, h) {
            println!("FAULT {kept}");
        }
        println!("--");
    }
}

/// The frames of `again_is_the_same` for one tree: `ONE=seed,depth`.
#[test]
#[ignore]
fn frames() {
    let v = std::env::var("ONE").unwrap();
    let v: Vec<&str> = v.split(',').collect();
    let (seed, depth): (u64, u32) = (v[0].parse().unwrap(), v[1].parse().unwrap());
    let (mut kept, mut r) = (Kept::default(), Rng(seed));
    for _ in 0..3 {
        let (w, h, wide) = (r.len(60.0, 900.0), r.len(60.0, 900.0), r.len(0.5, 1.5));
        let t = tree(seed, depth, wide);
        for _ in 0..2 {
            println!("== {w}x{h}");
            let n = run(&t, w, h, &mut kept);
            println!("{} leaves", n.len());
        }
    }
}
fn kept_fault(t: &N, w: f32, h: f32) -> Option<String> {
    solve(t, at(w, h), 14.0, &mut Parts, &mut Kept::default()).fault
}
