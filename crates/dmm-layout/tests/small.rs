//! Every tree two kinds deep, each with a few parts, in one window after the
//! other, larger and smaller ones from the least it is whole in: what is true
//! of them all is true of the kinds, two by two.
#![allow(clippy::unwrap_used, reason = "a test's helpers may panic")]
mod common;
use common::*;
use dmm_layout::*;

/// Runs through all there is to pick, one combination after the other.
#[derive(Default)]
struct Picks {
    /// Picks anything rather than what is next, where there is a seed.
    any: Option<u64>,
    digits: Vec<(usize, usize)>,
    at: usize,
}
impl Picks {
    fn below(&mut self, n: usize) -> usize {
        if let Some(r) = &mut self.any {
            *r ^= *r << 13;
            *r ^= *r >> 7;
            *r ^= *r << 17;
            return (*r >> 9) as usize % n;
        }
        if self.at == self.digits.len() {
            self.digits.push((0, n));
        }
        self.at += 1;
        self.digits[self.at - 1].0
    }
    /// Whether there is another one.
    fn next(&mut self) -> bool {
        self.at = 0;
        while let Some((d, n)) = self.digits.pop() {
            if d + 1 < n {
                self.digits.push((d + 1, n));
                return true;
            }
        }
        false
    }
}

struct Make<'a> {
    p: &'a mut Picks,
    n: u64,
    in_fill: bool,
    /// What several forms have is a clone in each, or else made again for it.
    clones: bool,
    /// There are such parts in it.
    shared: bool,
}
impl<'a> Make<'a> {
    fn new(p: &'a mut Picks, clones: bool) -> Self {
        Self {
            p,
            n: 0,
            in_fill: false,
            clones,
            shared: false,
        }
    }
    /// The same two parts in two forms.
    fn sharing(&mut self, d: usize) -> Vec<Form<Part>> {
        self.shared = true;
        let from = (self.p.at, self.p.any, self.n);
        let (one, beside) = (self.kid(d), self.leaf());
        let (again, under) = if self.clones {
            (one.clone(), beside.clone())
        } else {
            (self.p.at, self.p.any, self.n) = from;
            (self.kid(d), self.leaf())
        };
        vec![
            form("a", row(vec![one.into(), beside.into()])),
            form("b", column(vec![under.into(), again.into()])),
        ]
    }
    fn name(&mut self) -> u64 {
        self.n += 1;
        self.n
    }
    fn leaf(&mut self) -> N {
        let (w, h, text, cut, folds) = [
            (1.0, 1.0, pt(10.0), false, false),
            (2.5, 1.7, em(1.0, 8.0), true, false),
            (3.0, 1.2, pt(12.0), false, true),
        ][self.p.below(3)];
        leaf(Part {
            w,
            h,
            text,
            cut,
            folds,
            n: self.name(),
        })
    }
    fn kid(&mut self, depth: usize) -> N {
        if depth == 0 || self.p.below(2) == 0 {
            self.leaf()
        } else {
            self.tree(depth)
        }
    }
    /// How a part stands in a row or column: only at the top, there are too
    /// many otherwise.
    fn item(&mut self, depth: usize, top: bool, down: bool) -> Item<Part> {
        let how = if top { self.p.below(5) } else { 0 };
        if how == 4 {
            return nothing().grow(1.0);
        }
        // A scroll has no choices in it.
        let was = self.in_fill;
        self.in_fill |= how == 3;
        let k = self.kid(depth);
        self.in_fill = was;
        match how {
            0 => k.into(),
            1 if down => k.grow(1.0).least(6.0).comfort(15.0),
            1 => k.grow(1.0).least(6.0),
            2 => k.sized(25.0, 5.0),
            _ => scroll(self.name(), 4.0, 1, k).into(),
        }
    }
    fn tree(&mut self, depth: usize) -> N {
        self.at(depth, false)
    }
    fn at(&mut self, depth: usize, top: bool) -> N {
        let n = self.name();
        let d = depth - 1;
        match self.p.below(if self.in_fill { 12 } else { 17 }) {
            0 => column(vec![self.item(d, top, true), self.item(d, top, true)]).gap(pt(3.0)),
            1 => column(vec![self.item(d, top, true), self.item(d, top, true)])
                .gap(pt(3.0))
                .align(Align::Center)
                .hold(n),
            2 => row(vec![self.item(d, top, false), self.item(d, top, false)]).gap(em(0.2, 2.0)),
            3 => row(vec![self.item(d, top, false), self.item(d, top, false)])
                .gap(pt(2.0))
                .align(Align::Fill),
            4 => {
                row(vec![self.item(d, top, false), self.item(d, top, false)]).align(Align::Baseline)
            }
            5 => {
                let lead = self.leaf();
                wrap_led(vec![(None, self.kid(d)), (Some(lead), self.kid(d))])
                    .gap(pt(4.0))
                    .line_gap(pt(1.0))
                    .hanging(pt(3.0))
                    .hold(n)
            }
            6 => {
                let k = self.kid(d);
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
            7 => {
                let k = self.kid(d);
                fit_width(pt(6.0), em(1.0, 6.0), k)
            }
            8 => flow(vec![vec![self.kid(d)], vec![self.kid(d)]])
                .gaps(&[], pt(5.0))
                .line_gap(pt(2.0)),
            9 => {
                let first = vec![cell(self.leaf()), cell(self.kid(d)).ends()];
                let second = vec![cell(self.kid(d)).over(2).centred()];
                table(vec![first, second])
                    .column_gaps(vec![pt(3.0)], pt(2.0))
                    .line_gap(pt(2.0))
            }
            10 => by_width(n, vec![form("a", self.kid(d)), form("b", self.kid(d))]),
            11 => by_width(n, self.sharing(d)),
            12 => choice(n, self.sharing(d)).rank(n as u8),
            13 => choice(n, vec![form("a", self.kid(d)), form("b", self.kid(d))]).rank(n as u8),
            14 => choice(n, vec![form("a", self.kid(d)), form("b", self.kid(d))])
                .rank(n as u8)
                .adds_no_line(),
            how => {
                self.in_fill = true;
                let forms = if how == 15 {
                    self.sharing(d)
                } else {
                    vec![form("a", self.kid(d)), form("b", self.kid(d))]
                };
                self.in_fill = false;
                fill(n, 6.0, 30.0, forms)
            }
        }
    }
}

/// The tree that `p` is at, and where parts of it are clones, the same one
/// without any.
fn both(p: &mut Picks) -> (N, Option<N>) {
    let any = p.any;
    let mut make = Make::new(p, true);
    let (tree, shared) = (make.at(2, true), make.shared);
    let each = shared.then(|| {
        (p.at, p.any) = (0, any);
        Make::new(p, false).at(2, true)
    });
    (tree, each)
}

fn check((t, each): &(N, Option<N>)) -> Result<(), String> {
    let (mut kept, mut kept_each) = (Kept::default(), Kept::default());
    let least = |w: f32| least(t, w, 14.0, &mut Parts, &Kept::default());
    let narrowest = least(0.0).w;
    // Each size after a larger and after a smaller one. Of the heights one is
    // too low, and the last is what the tree takes.
    for w in [narrowest, narrowest * 2.0 + 20.0, narrowest + 7.0] {
        let lowest = least(w).h;
        for h in [
            lowest,
            lowest * 2.0 + 20.0,
            lowest + 5.0,
            lowest * 0.7,
            f32::INFINITY,
        ] {
            let l = solve(t, at(w, h), 14.0, &mut Parts, &mut kept);
            let once = seen(&l);
            if h >= lowest {
                let h = if h.is_finite() { h } else { l.size.h };
                sound(&l, w, h).map_err(|e| format!("{w}x{h}: {e}"))?;
            }
            let twice = seen(&solve(t, at(w, h), 14.0, &mut Parts, &mut kept));
            if once != twice {
                return Err(format!("{w}x{h}: {once:?} THEN {twice:?}"));
            }
            if let Some(each) = each {
                let other = solve(each, at(w, h), 14.0, &mut Parts, &mut kept_each);
                if l.events != other.events || l.size != other.size {
                    return Err(format!("{w}x{h}: CLONES {once:?} EACH {:?}", seen(&other)));
                }
            }
        }
    }
    Ok(())
}

/// All there are.
fn trees() {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let bad = std::sync::Mutex::new(Vec::new());
    let all = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for t in 0..threads {
            let (bad, all) = (&bad, &all);
            s.spawn(move || {
                let (mut picks, mut i) = (Picks::default(), 0);
                loop {
                    let tree = both(&mut picks);
                    if i % threads == t {
                        all.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let why = std::panic::catch_unwind(|| check(&tree))
                            .unwrap_or_else(|_| Err("panics".into()));
                        if let Err(why) = why {
                            bad.lock().unwrap().push((
                                tree.0.sketch(),
                                why,
                                picks
                                    .digits
                                    .iter()
                                    .map(|d| d.0.to_string())
                                    .collect::<Vec<_>>()
                                    .join(" "),
                            ));
                        }
                    }
                    i += 1;
                    if !picks.next() || bad.lock().unwrap().len() > 2000 {
                        break;
                    }
                }
            });
        }
    });
    let mut bad = bad.into_inner().unwrap();
    bad.sort_by_key(|b| b.0.len());
    println!("{} trees", all.into_inner());
    let told: Vec<_> = bad
        .iter()
        .step_by(1 + bad.len() / 8)
        .map(|(t, why, picks)| format!("{t} [{picks}]\n    {why}"))
        .collect();
    assert!(bad.is_empty(), "FAIL {}\n{}", bad.len(), told.join("\n"));
}

/// A few of them.
#[test]
fn some_small_trees() {
    for seed in 1..=1500 {
        let mut picks = Picks {
            any: Some(seed * 0x9e37_79b9),
            ..Picks::default()
        };
        let tree = both(&mut picks);
        check(&tree).unwrap_or_else(|why| panic!("{}: {why}", tree.0.sketch()));
    }
}

/// `cargo test --release -p dmm-layout --test small -- --ignored`
#[test]
#[ignore = "goes through millions of trees"]
fn every_small_tree() {
    trees();
}
