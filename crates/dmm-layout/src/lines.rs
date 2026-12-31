//! Where a wrap breaks its lines, and the columns of a flow.

use std::ops::Range;

use crate::choose::SPARE;
use crate::measure::{Host, Unit};
use crate::size::{Of, Takes};
use crate::solve::Solver;
use crate::tree::{Kind, Node, id};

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

/// The rows and columns of a flow.
#[derive(Default)]
pub(crate) struct Flow {
    /// How many rows a column has.
    pub rows: usize,
    /// The widths of the cells of a row, column by column.
    pub tracks: Vec<Unit>,
    /// The width they take, which can be more than there is.
    pub w: Unit,
    pub row_h: Unit,
}

impl<'t, L, H: Host<L>> Solver<'_, 't, L, H> {
    /// The lines of a wrap, and the height it holds for them.
    ///
    /// One that is held, and has all of the width of a layout as high as it
    /// takes, is on the lines it had just before that widened: a window resized
    /// by the edge where it folds would turn what is under it to and fro. A
    /// narrower place can be as wide as its lines are, so its width says
    /// nothing of the room beside it.
    pub fn lines(&mut self, n: usize, w: Unit, s: f32) -> Lines {
        let mut out = self.break_lines(n, w, s);
        let Some(name) = self.nodes[n].node.hold else {
            return out;
        };
        out.h = self.held_h(n, w, s, out.h);
        if self.endless == Some(w) {
            let name = id((name, self.nodes[n].epoch));
            let narrow = self.kept.narrow(name, w, SPARE);
            if narrow == w {
                return out;
            }
            let mut less = self.break_lines(n, narrow, s);
            if less.lines.len() > out.lines.len() && less.over <= out.over {
                less.h = less.h.max(out.h);
                return less;
            }
        }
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
        } = &*node.kind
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

    /// The width each cell of a flow takes.
    pub fn wishes(&mut self, n: usize, s: f32) -> Vec<Unit> {
        let cells = 0..self.len(n);
        cells.map(|i| self.wish_w(self.kid(n, i), s)).collect()
    }

    /// A flow in `w`: in the fewest rows whose columns fit.
    pub fn flow(&mut self, n: usize, w: Unit, s: f32) -> Flow {
        let node = self.nodes[n].node;
        let Kind::Flow { cells, across, .. } = &*node.kind else {
            return Flow::default();
        };
        let wishes = self.wishes(n, s);
        let all = cells.len() / across;
        let in_rows = |rows| (rows, columns(node, &wishes, rows, s));
        let mut fewer = (1..all).map(in_rows);
        let fits = fewer.find(|(_, (_, wide))| *wide <= w);
        let (rows, (mut tracks, wide)) = fits.unwrap_or_else(|| in_rows(all));
        // What it is short of comes off the first cells, which can be cut.
        if let Some(first) = tracks.first_mut() {
            *first = (*first - (wide - w).max(0)).max(0);
        }
        let mut row_h = 0;
        for i in 0..self.len(n) {
            let track = tracks[i / (rows * across) * across + i % across];
            row_h = row_h.max(self.size(self.kid(n, i), track, s, Of::Drawn).h);
        }
        Flow {
            rows,
            tracks,
            w: wide,
            row_h,
        }
    }
}

/// The tracks of a flow's cells, as wide as `wishes`, with `rows` rows in a
/// column, column by column, and the width of it all.
pub(crate) fn columns<L>(
    flow: &Node<L>,
    wishes: &[Unit],
    rows: usize,
    s: f32,
) -> (Vec<Unit>, Unit) {
    let Kind::Flow {
        across,
        cell_gaps,
        column_gap,
        ..
    } = &*flow.kind
    else {
        return (Vec::new(), 0);
    };
    let (mut tracks, mut w) = (Vec::new(), 0);
    for (i, column) in wishes.chunks(rows.max(1) * across).enumerate() {
        if i > 0 {
            w += column_gap.units(s);
        }
        for cell in 0..*across {
            let track = column.iter().skip(cell).step_by(*across).max();
            let track = track.copied().unwrap_or(0);
            if cell > 0 && track > 0 {
                w += cell_gaps[cell - 1].units(s);
            }
            w += track;
            tracks.push(track);
        }
    }
    (tracks, w)
}
