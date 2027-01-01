//! Windows no one would pick: what is promised of a window has to hold for
//! any size, reading and density.

use std::panic::catch_unwind;
use std::sync::{Arc, Mutex};

use super::*;
use crate::layout::{look_into, look_no_more};

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 9) as usize % n
    }
    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }
    /// From nothing to `most`, more often little.
    fn little(&mut self, most: f32) -> f32 {
        let part = self.below(1000) as f32 / 1000.0;
        (part * part * most).round()
    }
}

/// A window of any mode and density with a reading of any kind in it, and how
/// much larger than its least size it is to be.
fn any_window(r: &mut Rng) -> (Window, Vec2) {
    let mode = [BigMeterMode::Off, BigMeterMode::Full, BigMeterMode::Minimal][r.below(3)];
    let density = [Density::Compact, Density::Touch][r.below(2)];
    let rows = if r.one_in(4) { 0 } else { r.below(16) };
    let mut window = Window::every_row(rows, mode, density);
    let mut m = window.app.last_measurement.clone().unwrap();
    if r.one_in(2) {
        (m.mode, m.unit) = ("V DC".into(), "V".into());
    }
    (m.flags.hold, m.flags.rel) = (r.one_in(3), r.one_in(3));
    m.flags.auto_range = r.one_in(2);
    if r.one_in(5) {
        m.value = MeasuredValue::Overload;
    }
    if rows > 0 && r.one_in(3) {
        m.aux_values[r.below(rows)].value = MeasuredValue::Overload;
    }
    window.app.last_measurement = Some(m);
    if r.one_in(2) {
        window.app.choose_pins(None);
    }
    window.app.unfold(r.one_in(4));
    (window, vec2(r.little(1100.0), r.little(800.0)))
}

/// Another reading of the same kind.
fn tick(window: &mut Window, i: usize) {
    let m = window.app.last_measurement.as_mut().unwrap();
    let raw = ["  13.50", "  71.38"][i % 2];
    if matches!(m.value, MeasuredValue::Normal(_)) {
        m.display_raw = Some(raw.into());
    }
    for aux in &mut m.aux_values {
        let turned = |c: char| match c {
            '1'..='4' => '7',
            '7' => '1',
            c => c,
        };
        let raw = aux.display_raw.take();
        aux.display_raw = raw.map(|raw| raw.chars().map(turned).collect());
    }
}

/// What comes and goes with the readings: badges, and a value over its range.
fn pass(window: &mut Window, on: bool) {
    let m = window.app.last_measurement.as_mut().unwrap();
    (m.flags.hold, m.flags.rel, m.flags.auto_range) = (on, on, on);
    let over = |value: f64| match on {
        true => MeasuredValue::Overload,
        false => MeasuredValue::Normal(value),
    };
    m.value = over(13.5);
    if let Some(aux) = m.aux_values.last_mut() {
        aux.value = over(1.25);
    }
}

/// Where the words are that a tick leaves as they are.
fn words(window: &Window) -> Vec<(String, Rect)> {
    let has_digit = |text: &str| text.chars().any(|c| c.is_ascii_digit());
    let texts = window.texts.iter();
    texts.filter(|(t, _)| !has_digit(t)).cloned().collect()
}

const WAYS: [Vec2; 3] = [vec2(1.0, 0.0), vec2(0.0, 1.0), vec2(1.0, 1.0)];

/// What of the promises each part of the window alone breaks, laid out in the
/// sizes from `from` on: many more than can be drawn. What goes wrong between
/// the parts it doesn't show.
fn broken_in_parts(window: &mut Window, from: Vec2) -> Vec<String> {
    let faults = Arc::new(Mutex::new(Vec::new()));
    let found = faults.clone();
    look_into(&window.ctx, move |name, solve| {
        for by in WAYS {
            let at = |i: usize| from + by * i as f32;
            for (low, seen) in over_the_edges(12, |i, afresh| forms_of(&solve(at(i), afresh))) {
                if seen.len() > 2 {
                    let what = format!("{name:?} alone turns by {}, {by}: {seen:?}", at(low));
                    found.lock().unwrap().push(what);
                }
                let first = format!("{:?}", solve(at(low), true));
                if format!("{:?}", solve(at(low), false)) != first {
                    let what = format!("{name:?} alone is another the second time in {}", at(low));
                    found.lock().unwrap().push(what);
                }
            }
        }
    });
    window.frame(vec![]);
    look_no_more(&window.ctx);
    std::mem::take(&mut faults.lock().unwrap())
}

/// What the window `seed` stands for breaks of the promises.
fn broken(seed: u64) -> Vec<String> {
    let r = &mut Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let (mut window, larger) = any_window(r);
    window.at_least(0.0, 0.0);
    let size = (window.size + larger).ceil();
    let mut faults = broken_in_parts(&mut window, size);
    window.at_least(size.x, size.y);
    let size = window.size;
    faults.extend(window.faults());

    let forms = window.forms_at(size, true);
    let drawn = words(&window);
    let mut is_as_it_was = |window: &mut Window, after: String| {
        if window.forms_at(size, false) != forms || words(window) != drawn {
            faults.push(format!("moves {after}"));
        }
    };
    is_as_it_was(&mut window, "when drawn again".into());
    for i in 0..3 {
        tick(&mut window, i);
        is_as_it_was(&mut window, format!("in tick {i}"));
    }

    let mut seen = Vec::new();
    for on in [true, false, true, false] {
        pass(&mut window, on);
        window.size = size;
        window.settle();
        seen.push((window.forms_at(size, false), words(&window)));
    }
    if seen[..2] != seen[2..] {
        faults.push("moves for a badge or an overload that was there before".into());
    }

    let by = WAYS[r.below(3)];
    let at = |i: usize| size + by * i as f32;
    for (low, seen) in over_the_edges(3, |i, afresh| window.forms_at(at(i), afresh)) {
        // Its columns are others from one width to the next, each time.
        let layouts = &window.app.settings.layouts;
        let [here, next] = [low, low + 1].map(|i| layouts.columns_at(at(i).x));
        if seen.len() > 2 && here == next {
            faults.push(format!("turns by {}, {by}: {seen:?}", at(low)));
        }
    }
    let mode = window.app.big_meter_mode;
    let named = |what: String| format!("{mode:?} {size}: {what}");
    faults.into_iter().map(named).collect()
}

/// A few windows; `WINDOWS=2000 cargo test -p dmm-gui any_window` for more, and
/// others from another `SEED` on.
#[test]
fn any_window_keeps_what_is_promised() {
    let number = |name: &str, usual: u64| {
        let set = std::env::var(name).ok();
        set.map_or(usual, |n| n.parse().expect("a number"))
    };
    let seeds = (number("SEED", 1)..).take(number("WINDOWS", 8) as usize);
    let (seeds, bad) = (Mutex::new(seeds), Mutex::new(Vec::new()));
    let next = || seeds.lock().unwrap().next();
    std::thread::scope(|threads| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get().min(8)) {
            threads.spawn(|| {
                while let Some(seed) = next() {
                    let faults = catch_unwind(|| broken(seed)).unwrap_or_else(|why| {
                        let why = why.downcast_ref::<String>().cloned();
                        vec![why.unwrap_or("panics".into())]
                    });
                    if !faults.is_empty() {
                        let faults = faults.join("\n  ");
                        let told = format!("SEED={seed} WINDOWS=1\n  {faults}");
                        bad.lock().unwrap().push(told);
                    }
                }
            });
        }
    });
    let bad = bad.into_inner().unwrap();
    assert!(bad.is_empty(), "FAIL {}\n{}", bad.len(), bad.join("\n"));
}
