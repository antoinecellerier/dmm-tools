//! What the tests of made-up trees share: a leaf, and the promises a layout
//! has to keep.
#![allow(
    dead_code,
    clippy::unwrap_used,
    reason = "shared by tests that each use a part of it"
)]
use dmm_layout::*;

#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub w: f32,
    pub h: f32,
    pub text: Len,
    pub cut: bool,
    pub folds: bool,
    pub n: u64,
}
pub struct Parts;
impl Host<Part> for Parts {
    fn measure(&mut self, p: &Part) -> Measure {
        Measure {
            text: p.text,
            width: p.w,
            line: p.h,
            ascent: p.h * 0.8,
            pad: Size { w: 2.0, h: 1.0 },
            high: 0.0,
            least: (p.cut || p.folds).then_some(10.0),
            folds: p.folds,
        }
    }
    fn folded(&mut self, p: &Part, text: f32, w: f32) -> f32 {
        ((p.w * text + 2.0) / w.max(1.0)).ceil() * (p.h * text).round() + 1.0
    }
}
pub type N = Node<Part>;

pub fn at(w: f32, h: f32) -> Rect {
    Rect {
        x: 0.0,
        y: 0.0,
        w,
        h,
    }
}

/// A length the engine doesn't round.
pub fn units(points: f32) -> f32 {
    (points * 64.0 - 0.01).ceil() / 64.0
}

/// What is drawn where.
pub fn seen(l: &Layout<Part>) -> Vec<(u64, Rect)> {
    l.events
        .iter()
        .filter_map(|e| match e {
            Event::Leaf { leaf, rect, .. } => Some((leaf.n, *rect)),
            Event::Scroll { rect, .. } => Some((0, *rect)),
            _ => None,
        })
        .collect()
}

/// In a window that is large enough, nothing overlaps or leaves its place.
pub fn sound(l: &Layout<Part>, w: f32, h: f32) -> Result<(), String> {
    if let Some(fault) = &l.fault {
        return Err(fault.clone());
    }
    // Each scroll is a sheet of its own.
    let mut sheets: Vec<Vec<(u64, Rect)>> = vec![vec![]];
    let mut open = vec![(0, w, h)];
    for e in &l.events {
        let Some(&top) = open.last() else {
            return Err("more ends than scrolls".into());
        };
        let one = match e {
            Event::Leaf { rect, leaf, .. } if rect.w > 0.0 && rect.h > 0.0 => (leaf.n, *rect),
            Event::Scroll { rect, .. } => (0, *rect),
            Event::EndScroll => {
                open.pop();
                continue;
            }
            _ => continue,
        };
        if one.1.right() > top.1 || one.1.bottom() > top.2 {
            return Err(format!("{one:?} leaves {top:?}"));
        }
        sheets[top.0].push(one);
        if let Event::Scroll { rect, height, .. } = e {
            sheets.push(vec![]);
            open.push((sheets.len() - 1, rect.right(), rect.y + height));
        }
    }
    for sheet in sheets {
        for (i, a) in sheet.iter().enumerate() {
            for b in &sheet[i + 1..] {
                if a.1.x < b.1.right()
                    && b.1.x < a.1.right()
                    && a.1.y < b.1.bottom()
                    && b.1.y < a.1.bottom()
                {
                    return Err(format!("{a:?} on {b:?}"));
                }
            }
        }
    }
    Ok(())
}
