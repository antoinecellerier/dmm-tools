//! Where a wrap breaks its lines, and the columns of a flow.

use std::ops::Range;

use crate::measure::{Host, Unit};
use crate::size::{Of, Takes};
use crate::solve::Solver;
use crate::tree::Kind;

#[derive(Default)]
pub(crate) struct Lines {
    /// The items of each and its height.
    pub lines: Vec<(Range<usize>, Unit)>,
    /// What each item takes, and what stands before it.
    pub items: Vec<(Takes, Option<Takes>)>,
    pub w: Unit,
    pub h: Unit,
    pub over: Unit,
}

impl Lines {
    /// The highest of them.
    pub fn high(&self) -> Option<Unit> {
        self.lines.iter().map(|l| l.1).max()
    }
}

impl<'t, L, H: Host<L>> Solver<'_, 't, L, H> {
    /// The lines of a wrap, and the height of the ones held for it.
    pub fn lines(&mut self, n: usize, w: Unit, s: f32) -> Lines {
        let mut out = self.break_lines(n, w, s);
        let (node, epoch) = (self.nodes[n].node, self.nodes[n].epoch);
        let (Some(name), Kind::Wrap { line_gap, .. }) = (node.hold, &node.kind) else {
            return out;
        };
        let held = self.kept.lines(name, epoch, self.forms_under(n), w, s);
        let missing = held.count.saturating_sub(out.lines.len()) as Unit;
        let high = out.high().unwrap_or(held.high);
        let mut all = held.all;
        if s > held.scale && held.count > 0 {
            // What is there now shows how much higher a line is in this text.
            let then = self.break_lines(n, w, held.scale);
            let less: Unit = then.lines.iter().map(|l| l.1).sum();
            let wide = |me: &Self, s| me.nodes[n].wide.as_ref().map(|wide| wide.at(s));
            let now = self.on_one_line(n).map(|wide| wide.at(held.scale));
            all = if less < held.all || now < wide(self, held.scale) {
                let was = then.high().unwrap_or(high).max(1);
                let as_high = (i64::from(all) * i64::from(high) / i64::from(was)) as Unit;
                // What is missing may break once more in larger text. Were it
                // not counted, the text would grow and shrink as it comes and
                // goes.
                let one = held.count == 1 && wide(self, s).is_some_and(|wide| wide <= w);
                as_high + if one { 0 } else { high }
            } else {
                0
            };
        }
        let between = line_gap.units(s);
        let lines: Unit = out.lines.iter().map(|l| l.1).sum();
        let count = out.lines.len() as Unit + missing;
        // In the text they were held in, all that is known already.
        let more = if s > held.scale { missing * high } else { 0 };
        out.h = all.max(lines + more) + between * (count - 1).max(0);
        out
    }

    fn break_lines(&mut self, n: usize, w: Unit, s: f32) -> Lines {
        let node = self.nodes[n].node;
        let Kind::Wrap {
            gap,
            line_gap,
            hanging,
            last_fills,
            items,
        } = &node.kind
        else {
            return Lines::default();
        };
        let (gap, hanging) = (gap.units(s), hanging.units(s));
        let mut out = Lines::default();
        let (mut first, mut x, mut h) = (0, 0, 0);
        let mut k = 0;
        for (i, (lead, _)) in items.iter().enumerate() {
            let mut within = w;
            if *last_fills && i + 1 == items.len() {
                // What grows in it takes all it is given, and is to take only
                // what the line has left.
                within = w.min(self.wish_w(self.kid(n, k), s));
            }
            let item = self.kid(n, k);
            let mut one = self.size(item, within, s, Of::Drawn);
            let mut lead_size = None;
            k += 1;
            if lead.is_some() {
                lead_size = Some(self.size(self.kid(n, k), w, s, Of::Drawn));
                k += 1;
            }
            let before = gap + lead_size.map_or(0, |l| l.w + gap);
            let start = |out: &Lines| if out.lines.is_empty() { 0 } else { hanging };
            if one.w > 0 && x > 0 && start(&out) + x + before + one.w > w {
                out.w = out.w.max(start(&out) + x);
                out.lines.push((first..i, h));
                (first, x, h) = (i, 0, 0);
                if hanging > 0 {
                    one = self.size(item, within.min((w - hanging).max(0)), s, Of::Drawn);
                }
            }
            out.items.push((one, lead_size));
            out.over += one.over;
            if one.w == 0 {
                continue;
            }
            if x > 0 {
                x += before;
                h = h.max(lead_size.map_or(0, |l| l.h));
            }
            x += one.w;
            h = h.max(one.h);
        }
        if x > 0 {
            let start = if out.lines.is_empty() { 0 } else { hanging };
            out.w = out.w.max(start + x);
            out.lines.push((first..items.len(), h));
        }
        out.h = out.lines.iter().map(|l| l.1).sum::<Unit>();
        out.h += line_gap.units(s) * (out.lines.len() as Unit - 1).max(0);
        out
    }

    /// The cells' tracks with `rows` rows in a column, column by column, and
    /// the width of it all.
    pub fn tracks(&mut self, n: usize, rows: usize, s: f32) -> (Vec<Unit>, Unit) {
        let node = self.nodes[n].node;
        let Kind::Flow {
            cells,
            across,
            cell_gaps,
            column_gap,
            ..
        } = &node.kind
        else {
            return (Vec::new(), 0);
        };
        let (mut tracks, mut w) = (Vec::new(), 0);
        let per_column = rows.max(1) * across;
        for start in (0..cells.len()).step_by(per_column) {
            if start > 0 {
                w += column_gap.units(s);
            }
            for cell in 0..*across {
                let mut track = 0;
                for i in (start + cell..cells.len().min(start + per_column)).step_by(*across) {
                    track = track.max(self.wish_w(self.kid(n, i), s));
                }
                if cell > 0 && track > 0 {
                    w += cell_gaps[cell - 1].units(s);
                }
                w += track;
                tracks.push(track);
            }
        }
        (tracks, w)
    }

    /// The rows in a column: the fewest whose columns fit.
    pub fn rows(&mut self, n: usize, w: Unit, s: f32) -> usize {
        let node = self.nodes[n].node;
        let Kind::Flow { cells, across, .. } = &node.kind else {
            return 0;
        };
        let all = cells.len() / across;
        for rows in 1..all {
            if self.tracks(n, rows, s).1 <= w {
                return rows;
            }
        }
        all
    }

    /// The cells' tracks in `w`, and the height of a row in them.
    pub fn table(&mut self, n: usize, rows: usize, w: Unit, s: f32) -> (Vec<Unit>, Unit) {
        let (mut tracks, all) = self.tracks(n, rows, s);
        // What it is short of comes off the first cells, which can be cut.
        if let Some(first) = tracks.first_mut() {
            *first = (*first - (all - w).max(0)).max(0);
        }
        let Kind::Flow { across, .. } = &self.nodes[n].node.kind else {
            return (tracks, 0);
        };
        let mut row_h = 0;
        for i in 0..self.len(n) {
            let track = tracks[i / (rows * across) * across + i % across];
            row_h = row_h.max(self.size(self.kid(n, i), track, s, Of::Drawn).h);
        }
        (tracks, row_h)
    }
}
