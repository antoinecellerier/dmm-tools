//! Where the cells of a table stand.

use crate::measure::{Host, Unit};
use crate::place::Place;
use crate::size::{Of, Takes};
use crate::solve::Solver;
use crate::tree::{Kind, Side};
use crate::{Event, Len};

/// A cell that has anything in it.
#[derive(Clone, Copy)]
struct Spot {
    /// Its node.
    kid: usize,
    /// The columns it is over.
    first: usize,
    last: usize,
    side: Side,
    loose: bool,
    w: Unit,
}

/// The columns of a table, each from where to how wide.
struct Columns {
    at: Vec<Unit>,
    wide: Vec<Unit>,
}

impl Columns {
    fn left(&self, spot: &Spot) -> Unit {
        let start = self.at[spot.first];
        let end = self.at[spot.last] + self.wide[spot.last];
        match spot.side {
            Side::Start => start,
            Side::Middle => (start + end - spot.w).div_euclid(2),
            Side::End => end - spot.w,
        }
    }
}

impl<'t, L, H: Host<L>> Solver<'_, 't, L, H> {
    /// The cells row by row, each with its left edge, and the width of it all.
    ///
    /// Columns stand their gaps apart, and further where a loose cell or one
    /// over several would come too near the one before it: then all from its
    /// first column on moves. That never takes room from a cell seen before,
    /// so one time over them is enough.
    fn cells(&mut self, n: usize, s: f32) -> (Vec<Vec<(Spot, Unit)>>, Unit) {
        let node = self.nodes[n].node;
        let Kind::Table {
            rows, gaps, clear, ..
        } = &*node.kind
        else {
            return (Vec::new(), 0);
        };
        let mut wide = Vec::new();
        let mut spots = Vec::with_capacity(rows.len());
        let mut i = 0;
        for row in rows {
            let mut line = Vec::with_capacity(row.len());
            let mut column = 0;
            for cell in row {
                let kid = self.kid(n, i);
                let w = self.wish_w(kid, s);
                let (first, last) = (column, column + cell.over - 1);
                i += 1;
                column += cell.over;
                if wide.len() < column {
                    wide.resize(column, 0);
                }
                let loose = cell.loose || cell.over > 1;
                if !loose {
                    wide[first] = w.max(wide[first]);
                }
                if w > 0 {
                    let side = cell.side;
                    line.push(Spot {
                        kid,
                        first,
                        last,
                        side,
                        loose,
                        w,
                    });
                }
            }
            spots.push(line);
        }
        let gap = |c: usize| gaps.get(c).map_or(0, |gap: &Len| gap.units(s));
        let mut at = Vec::with_capacity(wide.len());
        let mut end = 0;
        for (c, w) in wide.iter().enumerate() {
            if c > 0 && end > 0 && *w > 0 {
                end += gap(c - 1);
            }
            at.push(end);
            end += w;
        }
        let mut columns = Columns { at, wide };
        let clear = clear.units(s);
        for line in &spots {
            let mut before: Option<&Spot> = None;
            for spot in line {
                let from = before.map_or(0, |b| {
                    let clear = if b.loose || spot.loose { clear } else { 0 };
                    columns.left(b) + b.w + clear
                });
                let lacks = from - columns.left(spot);
                if lacks > 0 {
                    columns.at[spot.first..]
                        .iter_mut()
                        .for_each(|x| *x += lacks);
                }
                before = Some(spot);
            }
        }
        let mut all = 0;
        let placed = spots.into_iter().map(|line| {
            let line = line.into_iter().map(|spot| {
                let left = columns.left(&spot);
                all = all.max(left + spot.w);
                (spot, left)
            });
            line.collect::<Vec<_>>()
        });
        let placed = placed.collect();
        (placed, all)
    }

    pub fn table_w(&mut self, n: usize, s: f32) -> Unit {
        self.cells(n, s).1
    }

    /// The height of a row and down to the baseline its cells share.
    fn row_h(&mut self, line: &[(Spot, Unit)], s: f32) -> (Unit, Unit) {
        let (mut up, mut down) = (0, 0);
        for (spot, _) in line {
            let h = self.size(spot.kid, spot.w, s, Of::Drawn).h;
            let base = self.base(spot.kid, spot.w, s, h);
            up = up.max(base);
            down = down.max(h - base);
        }
        (up + down, up)
    }

    pub fn table_size(&mut self, n: usize, w: Unit, s: f32) -> Takes {
        let Kind::Table { row_gap, .. } = &*self.nodes[n].node.kind else {
            return Takes::default();
        };
        let (rows, all) = self.cells(n, s);
        let gaps = row_gap.units(s) * (rows.len() as Unit - 1).max(0);
        let h = rows.iter().map(|line| self.row_h(line, s).0).sum::<Unit>() + gaps;
        Takes {
            w: all,
            h,
            over: (all - w).max(0),
        }
    }

    pub fn place_table(&mut self, n: usize, r: Place, s: f32) {
        let node = self.nodes[n].node;
        let Kind::Table {
            row_gap, within, ..
        } = &*node.kind
        else {
            return;
        };
        let (rows, all) = self.cells(n, s);
        let mut y = r.y;
        for (i, line) in rows.into_iter().enumerate() {
            let (h, base) = self.row_h(&line, s);
            let around = within.get(i);
            if let Some(around) = around {
                let rect = self.rect(Place::new((r.x, y), all, h));
                self.out.events.push(Event::Enter { around, rect });
            }
            for (spot, left) in line {
                let one = self.size(spot.kid, spot.w, s, Of::Drawn).h;
                let down = base - self.base(spot.kid, spot.w, s, one);
                let place = Place::new((r.x + left, y + down), spot.w, one);
                self.place(spot.kid, place, s);
            }
            if around.is_some() {
                self.out.events.push(Event::Leave);
            }
            y += h + row_gap.units(s);
        }
    }

    /// The form of a `by_width` in `w`: the first there is room for, or else
    /// the one that needs the least.
    pub fn way(&mut self, n: usize, w: Unit, s: f32) -> usize {
        let least: Vec<Unit> = (0..self.len(n))
            .map(|i| self.least_w(self.kid(n, i), s))
            .collect();
        let fits = least.iter().position(|least| *least <= w);
        fits.unwrap_or_else(|| {
            let narrowest = least.iter().min();
            least.iter().position(|w| Some(w) == narrowest).unwrap_or(0)
        })
    }
}
