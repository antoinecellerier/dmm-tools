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
    /// What its epochs are of.
    mode: u64,
    /// The arrangements of a fill have no choices in them, nor has what
    /// scrolls.
    no_choices: bool,
    /// It is making a part for several forms. A place in that has no choices
    /// either: made again it would be another place, and a choice is made in
    /// one.
    in_part: bool,
    /// Those forms have clones of the part, or else the same made for each.
    clones: bool,
}
/// Something for several forms, and how to make it again.
struct Shared {
    node: N,
    depth: u32,
    /// It has no choices, and so can be in any place.
    bare: bool,
    from: (u64, u64),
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
            2 if !self.no_choices => {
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
    /// What is in a place of its own.
    fn inside(&mut self, no_choices: bool, depth: u32) -> N {
        let was = self.no_choices;
        self.no_choices |= no_choices || self.in_part;
        let k = self.tree(depth - 1);
        self.no_choices = was;
        k
    }
    fn shared(&mut self, depth: u32) -> Shared {
        let bare = self.no_choices || self.r.below(2) == 0;
        let from = (self.r.0, self.next);
        let node = self.part(depth, bare);
        Shared {
            node,
            depth,
            bare,
            from,
        }
    }
    fn part(&mut self, depth: u32, bare: bool) -> N {
        let was = (self.no_choices, self.in_part);
        (self.no_choices, self.in_part) = (bare, true);
        let node = self.tree(depth);
        (self.no_choices, self.in_part) = was;
        node
    }
    fn again(&mut self, it: &Shared) -> N {
        if self.clones {
            return it.node.clone();
        }
        let now = (self.r.0, self.next);
        (self.r.0, self.next) = it.from;
        let node = self.part(it.depth, it.bare);
        (self.r.0, self.next) = now;
        node
    }
    /// A form that has some of `shared`, each in a way of its own.
    fn arranged(&mut self, shared: &[Shared]) -> N {
        let mut items = vec![];
        for it in shared {
            if !items.is_empty() && self.r.below(3) == 0 {
                continue;
            }
            let k = self.again(it);
            // Its choices are of the place the forms are in.
            items.push(match self.r.below(if it.bare { 9 } else { 6 }) {
                // One name holds its room in one epoch.
                0 if !k.sketch().contains('*') => k.epoch("other").into(),
                1 => fit_width(pt(6.0), em(0.8, 6.0), k).into(),
                2 => k.grow(1.0),
                3 => k.id("asked for").into(),
                6 => scroll(self.name(), 8.0, 1, k).into(),
                7 => page(self.name(), k).grow(1.0).least(20.0),
                8 => k.sized(60.0, 5.0),
                _ => k.into(),
            });
        }
        if self.r.below(2) == 0 {
            items.push(self.word().into());
        }
        if self.r.below(2) == 0 {
            row(items).gap(pt(2.0))
        } else {
            column(items)
        }
    }
    fn forms(&mut self, depth: u32) -> Vec<Form<Part>> {
        let some = self.r.below(3) == 0;
        let shared: Vec<_> = (0..if some { 1 + self.r.below(2) } else { 0 })
            .map(|_| self.shared(depth - 1))
            .collect();
        (0..1 + self.r.below(3) + u64::from(some))
            .zip(KEYS)
            .map(|(_, key)| {
                if some && self.r.below(4) > 0 {
                    form(key, self.arranged(&shared))
                } else {
                    form(key, self.tree(depth - 1))
                }
            })
            .collect()
    }
    fn items(&mut self, most: u64, one: impl Fn(&mut Self) -> Item<Part>) -> Vec<Item<Part>> {
        let count = 1 + self.r.below(most);
        let mut items: Vec<_> = (0..count).map(|_| one(self)).collect();
        if self.r.below(6) == 0 {
            let at = self.r.below(count + 1) as usize;
            items.insert(at, nothing().grow(1.0));
        }
        items
    }
    fn tree(&mut self, depth: u32) -> N {
        let node = self.any(depth);
        if self.r.below(12) == 0 {
            node.epoch(self.mode)
        } else {
            node
        }
    }
    fn any(&mut self, depth: u32) -> N {
        let n = self.name();
        match if depth == 0 { 0 } else { self.r.below(20) } {
            0 | 1 => self.word(),
            2 | 3 => {
                let items = self.items(4, |me| match me.r.below(8) {
                    0 => {
                        let k = me.inside(true, depth);
                        scroll(me.name(), 8.0, 1, k).into()
                    }
                    1 => {
                        let k = me.inside(false, depth);
                        page(me.name(), k).grow(1.0).least(20.0).comfort(40.0)
                    }
                    2 => me.inside(false, depth).sized(60.0, 5.0),
                    3 => me.tree(depth - 1).grow(1.0),
                    _ => me.tree(depth - 1).into(),
                });
                let c = column(items)
                    .gap(pt(3.0))
                    .align([Align::Fill, Align::Center][self.r.below(2) as usize]);
                if self.r.below(3) == 0 { c.hold(n) } else { c }
            }
            4..=6 => {
                let items = self.items(4, |me| match me.r.below(8) {
                    0 => me.inside(false, depth).sized(100.0, 20.0),
                    1 => me.tree(depth - 1).grow(2.0),
                    2 => me.tree(depth - 1).grow(1.0).least(30.0),
                    _ => me.tree(depth - 1).into(),
                });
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
            8..=10 if !self.no_choices => {
                let forms = self.forms(depth);
                self.choice(n, forms)
            }
            11 => {
                let k = self.inside(false, depth);
                page(n, k)
            }
            12 => {
                let k = self.tree(depth - 1);
                fit_width(pt(6.0), em(1.0, 6.0), k)
            }
            13 => {
                let was = std::mem::replace(&mut self.no_choices, true);
                let forms = self.forms(depth);
                self.no_choices = was;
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
                let (k, by) = (self.inside(false, depth), self.word());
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
fn make(seed: u64, depth: u32, wide: f32, mode: u64, clones: bool) -> N {
    Make {
        r: Rng(seed ^ 0xabcdef),
        next: 0,
        wide,
        mode,
        no_choices: false,
        in_part: false,
        clones,
    }
    .tree(depth)
}
fn tree(seed: u64, depth: u32, wide: f32) -> N {
    make(seed, depth, wide, 0, true)
}
fn lay_out<'t>(t: &'t N, w: f32, h: f32, kept: &mut Kept) -> Layout<'t, Part> {
    let l = solve(t, at(w, h), 14.0, &mut Parts, kept);
    if let Some(fault) = &l.fault {
        panic!("{w}x{h} {fault}");
    }
    l
}
fn run(t: &N, w: f32, h: f32, kept: &mut Kept) -> Vec<(u64, Rect)> {
    seen(&lay_out(t, w, h, kept))
}
/// A window of some size, now and then as high as what is in it takes.
fn window(r: &mut Rng) -> (f32, f32) {
    let (w, h) = (r.len(60.0, 900.0), r.len(60.0, 900.0));
    (w, if r.below(4) == 0 { f32::INFINITY } else { h })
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
            let ((w, h), wide, mode) = (window(&mut r), r.len(0.5, 1.5), r.below(2));
            let t = make(seed, depth, wide, mode, true);
            let a = run(&t, w, h, &mut kept);
            let b = run(&t, w, h, &mut kept);
            assert!(a == b, "seed {seed} {w}x{h} FIRST {a:?} SECOND {b:?}");
        }
    });
}

/// What is in several forms is the same whether those have clones of it or each
/// its own.
#[test]
fn clones_change_nothing() {
    cases(|seed, depth| {
        let (mut once, mut each, mut r) = (Kept::default(), Kept::default(), Rng(seed));
        for _ in 0..4 {
            let ((w, h), wide, mode) = (window(&mut r), r.len(0.5, 1.5), r.below(2));
            let [a, b] = [true, false].map(|clones| make(seed, depth, wide, mode, clones));
            let least =
                [(&a, &once), (&b, &each)].map(|(t, kept)| least(t, w, 14.0, &mut Parts, kept));
            assert_eq!(least[0], least[1], "seed {seed} {w}");
            let a = lay_out(&a, w, h, &mut once);
            let b = lay_out(&b, w, h, &mut each);
            assert_eq!(a.size, b.size, "seed {seed} {w}x{h}");
            let asked = [&a, &b].map(|l| l.place("asked for"));
            assert_eq!(asked[0], asked[1], "seed {seed} {w}x{h}");
            assert!(
                a.events == b.events,
                "seed {seed} {w}x{h} CLONES {:?} EACH {:?}",
                seen(&a),
                seen(&b)
            );
        }
    });
}

#[test]
fn seen_content_never_moves_things_again() {
    cases(|seed, depth| {
        let (mut kept, mut r) = (Kept::default(), Rng(seed));
        let (w, h) = window(&mut r);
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
        let h = if r.below(4) == 0 {
            f32::INFINITY
        } else {
            units(h)
        };
        let l = solve(&t, at(w, h), 14.0, &mut Parts, &mut Kept::default());
        let h = if h.is_finite() { h } else { l.size.h };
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
        for e in solve(&t, at(w, h), 14.0, &mut Parts, &mut kept).events {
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
        let ((w, h), wide, mode) = (window(&mut r), r.len(0.5, 1.5), r.below(2));
        let t = make(seed, depth, wide, mode, true);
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
