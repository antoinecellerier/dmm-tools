//! The two measurement cursors: which are placed and where, and which one
//! the next click places. What they measure is worked out in `figures.rs`.

/// One of the two measurement cursors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cursor {
    A,
    B,
}

impl Cursor {
    /// The cursor's letter, as its line is labelled.
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
        }
    }
}

/// The measurement cursors: two vertical lines with a ΔT/ΔV readout, at
/// times in seconds from the origin.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct MeasureCursors {
    /// A click on the plot places a cursor.
    pub(crate) active: bool,
    /// Each cursor's time; `None` until placed.
    pub(super) a: Option<f64>,
    pub(super) b: Option<f64>,
    /// Which cursor the next click places.
    pub(super) next_is_b: bool,
}

impl MeasureCursors {
    /// Both cursors' times, once both are placed while the cursors are on.
    pub(super) fn pair(&self) -> Option<(f64, f64)> {
        self.active.then_some((self.a?, self.b?))
    }

    /// The placed cursors' times, none while the cursors are off.
    pub(super) fn placed(&self) -> impl Iterator<Item = f64> {
        let shown = if self.active {
            [self.a, self.b]
        } else {
            [None, None]
        };
        shown.into_iter().flatten()
    }

    /// Switch the cursors on with A and B at `a` and `b`. With only A
    /// placed, the next click places B, as if A had just been clicked.
    pub(super) fn restore(&mut self, a: Option<f64>, b: Option<f64>) {
        *self = Self {
            active: true,
            a,
            b,
            next_is_b: a.is_some() && b.is_none(),
        };
    }

    /// Switch the cursors on with both placed, at `a` and `b`, as a test
    /// outside the graph would have clicked them.
    #[cfg(test)]
    pub(crate) fn place_both(&mut self, a: f64, b: f64) {
        self.restore(Some(a), Some(b));
    }

    /// Place the next cursor at `t`; the click after places the other.
    pub(super) fn place(&mut self, t: f64) {
        if self.next_is_b {
            self.b = Some(t);
        } else {
            self.a = Some(t);
        }
        self.next_is_b = !self.next_is_b;
    }

    /// The time of cursor `which`, while the cursors are on.
    pub(super) fn at(&self, which: Cursor) -> Option<f64> {
        let t = match which {
            Cursor::A => self.a,
            Cursor::B => self.b,
        };
        t.filter(|_| self.active)
    }

    /// Switch the cursors on with `which` at `t`; the next click places
    /// the other one.
    pub(super) fn set(&mut self, which: Cursor, t: f64) {
        self.active = true;
        match which {
            Cursor::A => self.a = Some(t),
            Cursor::B => self.b = Some(t),
        }
        self.next_is_b = which == Cursor::A;
    }

    /// Drop cursor `which`; the next click places it again. With the last
    /// one gone the cursors go off, as the chip leaves them.
    pub(super) fn remove(&mut self, which: Cursor) {
        match which {
            Cursor::A => self.a = None,
            Cursor::B => self.b = None,
        }
        self.next_is_b = which == Cursor::B;
        if self.a.is_none() && self.b.is_none() {
            *self = Self::default();
        }
    }

    /// Drop both cursors; the next click places A.
    pub(super) fn clear(&mut self) {
        self.a = None;
        self.b = None;
        self.next_is_b = false;
    }

    /// Flip the cursors, dropping any placed cursor when they go off so that
    /// switching them back on starts a fresh measurement.
    pub(super) fn toggle(&mut self) {
        self.active = !self.active;
        if !self.active {
            self.clear();
        }
    }
}
