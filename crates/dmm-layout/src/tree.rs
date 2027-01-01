//! What a surface says about itself.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use crate::measure::{Size, Unit, needs};

/// A name for something kept from one frame to the next, or asked about once
/// the layout is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id(pub u64);

pub fn id(name: impl Hash) -> Id {
    let mut h = DefaultHasher::new();
    name.hash(&mut h);
    Id(h.finish())
}

/// A length that follows the text size in force, down to a floor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Len {
    pub em: f32,
    pub least: f32,
}

impl Len {
    pub fn at(self, scale: f32) -> f32 {
        (self.em * scale).max(self.least)
    }
    pub(crate) fn units(self, scale: f32) -> Unit {
        needs(self.at(scale))
    }
}

pub const fn pt(points: f32) -> Len {
    Len {
        em: 0.0,
        least: points,
    }
}
pub const fn em(em: f32, least: f32) -> Len {
    Len { em, least }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Axis {
    Across,
    Down,
}

/// Where things smaller than their place stand across a row or a column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Align {
    Start,
    Center,
    /// Rows only: texts of different sizes on one baseline. A part stands on
    /// that of the text it starts with; a wrap, a flow, a table, a fill and
    /// what scrolls have none, and stand on their bottom edge.
    Baseline,
    /// Each has the whole of it.
    Fill,
}

/// How an item shares the length of its row or column. By itself it takes
/// what it needs, and gives way down to the least it can be.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(crate) struct Track {
    /// The length asked for, in place of its content's.
    pub want: Option<Unit>,
    /// Never less than this, nor than its content's own least.
    pub least: Unit,
    /// What the others leave it before they take a better form.
    pub comfort: Unit,
    /// Its share of what is left over.
    pub grow: f32,
}

#[derive(Clone)]
pub struct Item<L> {
    pub(crate) node: Node<L>,
    pub(crate) track: Track,
}

impl<L> Item<L> {
    /// The node of one that asks for no share, for where none is given.
    pub fn into_node(self) -> Node<L> {
        debug_assert!(
            self.track == Track::default(),
            "a {} that asks for a share stands where none is given",
            self.node.kind_name()
        );
        self.node
    }

    /// One that grows is never shorter than this.
    pub fn least(mut self, least: f32) -> Self {
        self.track.least = needs(least);
        self
    }
    /// In a column, the others leave one that grows this much before they take
    /// a better form.
    pub fn comfort(mut self, comfort: f32) -> Self {
        self.track.comfort = needs(comfort);
        self
    }

    /// Whether it stands apart from the others: a `nothing` is room between
    /// them, or none at all.
    pub(crate) fn has_gaps(&self) -> bool {
        !matches!(*self.node.kind, Kind::Nothing)
    }
    /// The gaps to count for it when it is `long`: it can still grow.
    pub(crate) fn gaps(&self, long: Unit) -> Unit {
        Unit::from((long > 0 || self.track.grow > 0.0) && self.has_gaps())
    }
}

/// One way to show something. The key names it from frame to frame.
#[derive(Clone)]
pub struct Form<L> {
    pub(crate) key: &'static str,
    pub(crate) node: Node<L>,
}

pub fn form<L>(key: &'static str, node: impl Into<Node<L>>) -> Form<L> {
    Form {
        key,
        node: node.into(),
    }
}

/// Where a cell stands in what it is over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Side {
    Start,
    Middle,
    End,
}

/// A cell of a [`table`]: in the next column of its row, from where that
/// starts.
#[derive(Clone)]
pub struct Cell<L> {
    pub(crate) node: Node<L>,
    pub(crate) over: usize,
    pub(crate) side: Side,
    pub(crate) loose: bool,
}

pub fn cell<L>(node: impl Into<Node<L>>) -> Cell<L> {
    Cell {
        node: node.into(),
        over: 1,
        side: Side::Start,
        loose: false,
    }
}

impl<L> Cell<L> {
    /// Over so many columns, which it doesn't widen.
    pub fn over(mut self, columns: usize) -> Self {
        debug_assert!(columns > 0, "a cell is over a column");
        self.over = columns.max(1);
        self
    }
    /// It ends where its column does.
    pub fn ends(mut self) -> Self {
        self.side = Side::End;
        self
    }
    pub fn centred(mut self) -> Self {
        self.side = Side::Middle;
        self
    }
    /// It doesn't widen its column: it can reach out of it as far as its row
    /// has room there, and moves the columns after it where that is not
    /// enough.
    pub fn loose(mut self) -> Self {
        self.loose = true;
        self
    }
}

/// A part of a window. Its clones are the one thing, however many forms it is
/// in: it is measured, and its sizes worked out, once for them all.
#[derive(Clone)]
pub struct Node<L> {
    /// What the caller asks its place by.
    pub(crate) id: Option<Id>,
    pub(crate) epoch: Option<u64>,
    pub(crate) hold: Option<Id>,
    pub(crate) kind: Rc<Kind<L>>,
}

#[derive(Clone)]
pub(crate) enum Kind<L> {
    Nothing,
    Leaf {
        leaf: L,
        /// Others whose room it keeps from the start.
        room_for: Vec<L>,
    },
    Stack {
        axis: Axis,
        gap: Len,
        align: Align,
        items: Vec<Item<L>>,
    },
    Wrap {
        gap: Len,
        line_gap: Len,
        /// How far in its lines start after the first.
        hanging: Len,
        /// Its last item has the rest of its line.
        last_fills: bool,
        /// What stands before an item unless it starts a line, and the item.
        items: Vec<(Option<Node<L>>, Node<L>)>,
    },
    Flow {
        /// Row by row, each as many as there are cells across.
        cells: Vec<Node<L>>,
        across: usize,
        /// Before each cell but the first.
        cell_gaps: Vec<Len>,
        /// The cells that stand at the end of their track.
        ends: Vec<bool>,
        column_gap: Len,
        row_gap: Len,
        /// What each row is a part of; none, or one a row.
        within: Vec<L>,
    },
    /// Rows of cells on the same columns.
    Table {
        rows: Vec<Vec<Cell<L>>>,
        /// Before each column but the first.
        gaps: Vec<Len>,
        /// Between a loose cell and the ones beside it.
        clear: Len,
        row_gap: Len,
        /// What each row is a part of; none, or one a row.
        within: Vec<L>,
    },
    /// The first of its forms the width has room for.
    ByWidth {
        name: Id,
        forms: Vec<Form<L>>,
    },
    Choice {
        name: Id,
        rank: u8,
        /// It takes a better form only where that costs no height.
        no_line: bool,
        forms: Vec<Form<L>>,
    },
    /// Its text as large as the width lets it be.
    Fit {
        least: Len,
        most: Len,
        /// What has to fit, when it is not all of it.
        by: Option<Node<L>>,
        child: Node<L>,
    },
    /// The arrangement whose text can be the largest in the place it has.
    Fill {
        name: Id,
        least: f32,
        most: f32,
        forms: Vec<Form<L>>,
    },
    Scroll {
        name: Id,
        /// What draws the scrolling, where that is not the usual.
        by: Option<L>,
        gutter: f32,
        /// The lines of it that are always seen.
        lines: usize,
        /// It takes the height left over, up to what its content has.
        fits_content: bool,
        /// The height its content's forms are chosen for, where that is more
        /// than it has.
        judged_at: f32,
        child: Node<L>,
    },
    /// Something drawn round it, or that it is a part of.
    Within {
        around: L,
        /// On each side.
        pad: Size,
        child: Node<L>,
    },
    /// It is drawn as `child` and counts as `by`.
    Weigh {
        by: Node<L>,
        child: Node<L>,
    },
}

impl<L> Node<L> {
    fn new(kind: Kind<L>) -> Self {
        Self {
            id: None,
            epoch: None,
            hold: None,
            kind: Rc::new(kind),
        }
    }

    /// Something was said of a kind of node it means nothing for.
    #[track_caller]
    fn misuse(&self, what: &str) {
        debug_assert!(false, "{what} says nothing of a {}", self.kind_name());
    }
}

/// What can be said of it. Said of a clone, it makes that a thing of its own.
impl<L: Clone> Node<L> {
    fn kind_mut(&mut self) -> &mut Kind<L> {
        Rc::make_mut(&mut self.kind)
    }

    /// Its place can be asked for once the layout is made.
    pub fn id(mut self, name: impl Hash) -> Self {
        self.id = Some(id(name));
        self
    }
    /// What is kept under it is let go when this changes.
    pub fn epoch(mut self, of: impl Hash) -> Self {
        self.epoch = Some(id(of).0);
        self
    }
    /// Its room only grows until the epoch changes: the width of a leaf or of a
    /// row of them, and the height of a wrap in the width and text size it has.
    /// Its texts are of the same sizes each time. A column is drawn as high as
    /// it is, and counts as the highest it has been when forms are chosen. In
    /// one tree a name is held in one epoch.
    pub fn hold(mut self, name: impl Hash) -> Self {
        self.hold = Some(id(name));
        self
    }
    /// A leaf that keeps the room this other one would take.
    pub fn room_for(mut self, other: L) -> Self {
        if let Kind::Leaf { room_for, .. } = self.kind_mut() {
            room_for.push(other);
        } else {
            self.misuse("room_for");
        }
        self
    }
    pub fn gap(mut self, by: Len) -> Self {
        if let Kind::Stack { gap, .. } | Kind::Wrap { gap, .. } = self.kind_mut() {
            *gap = by;
        } else {
            self.misuse("gap");
        }
        self
    }
    /// Between the lines of a wrap, or the rows of a flow or a table.
    pub fn line_gap(mut self, by: Len) -> Self {
        if let Kind::Wrap { line_gap: gap, .. }
        | Kind::Flow { row_gap: gap, .. }
        | Kind::Table { row_gap: gap, .. } = self.kind_mut()
        {
            *gap = by;
        } else {
            self.misuse("line_gap");
        }
        self
    }
    /// The lines of a wrap after its first start this far in.
    pub fn hanging(mut self, by: Len) -> Self {
        if let Kind::Wrap { hanging, .. } = self.kind_mut() {
            *hanging = by;
        } else {
            self.misuse("hanging");
        }
        self
    }
    /// The last item of a wrap has the rest of the line it is on, so that
    /// something in it that grows sends what follows to the end of the line.
    pub fn last_fills(mut self) -> Self {
        if let Kind::Wrap { last_fills, .. } = self.kind_mut() {
            *last_fills = true;
        } else {
            self.misuse("last_fills");
        }
        self
    }
    pub fn align(mut self, to: Align) -> Self {
        if let Kind::Stack { align, axis, .. } = self.kind_mut()
            && (to != Align::Baseline || *axis == Axis::Across)
        {
            *align = to;
        } else {
            self.misuse("align");
        }
        self
    }
    /// A table's gaps: before each column but the first, and between a loose
    /// cell and those beside it.
    pub fn column_gaps(mut self, before: Vec<Len>, loose: Len) -> Self {
        if let Kind::Table { gaps, clear, .. } = self.kind_mut() {
            (*gaps, *clear) = (before, loose);
        } else {
            self.misuse("column_gaps");
        }
        self
    }
    /// A flow's gaps: between the cells of a row, and between columns.
    pub fn gaps(mut self, between: &[Len], columns: Len) -> Self {
        if let Kind::Flow {
            cell_gaps,
            column_gap,
            ..
        } = self.kind_mut()
        {
            for (gap, by) in cell_gaps.iter_mut().zip(between) {
                *gap = *by;
            }
            *column_gap = columns;
        } else {
            self.misuse("gaps");
        }
        self
    }
    /// The cells of a flow that end where their track does.
    pub fn ends(mut self, cells: &[bool]) -> Self {
        if let Kind::Flow { ends, .. } = self.kind_mut() {
            ends.iter_mut().zip(cells).for_each(|(e, c)| *e = *c);
        } else {
            self.misuse("ends");
        }
        self
    }
    /// The rows of a flow or a table are each a part of one of these, or it is drawn
    /// round them, as with [`Node::within`].
    pub fn rows_within(mut self, around: Vec<L>) -> Self {
        match self.kind_mut() {
            Kind::Flow {
                within,
                cells,
                across,
                ..
            } if around.len() * *across == cells.len() => *within = around,
            Kind::Table { within, rows, .. } if around.len() == rows.len() => *within = around,
            _ => self.misuse("rows_within"),
        }
        self
    }
    /// Choices count in this order, the most important first, and after the one
    /// whose other forms hide them. No two in one place have the same, but for
    /// ones that [add no line](Self::adds_no_line): those count last, and need
    /// none.
    pub fn rank(mut self, to: impl Into<u8>) -> Self {
        if let Kind::Choice { rank, .. } = self.kind_mut() {
            *rank = to.into();
        } else {
            self.misuse("rank");
        }
        self
    }
    /// A choice that takes a better form only where that costs no height: a
    /// word more on a line, never a line more. In a [`fit_width`] it does not
    /// cost the text its size either.
    pub fn adds_no_line(mut self) -> Self {
        if let Kind::Choice { no_line, .. } = self.kind_mut() {
            *no_line = true;
        } else {
            self.misuse("adds_no_line");
        }
        self
    }
    /// For [`fit_width`]: the size goes by this alone, where the rest has ways
    /// of its own to fit.
    pub fn fitting(mut self, what: impl Into<Node<L>>) -> Self {
        if let Kind::Fit { by, .. } = self.kind_mut() {
            *by = Some(what.into());
        } else {
            self.misuse("fitting");
        }
        self
    }
    /// For [`scroll`]: the forms in it are chosen as if it were this high.
    pub fn judged_at(mut self, height: f32) -> Self {
        if let Kind::Scroll { judged_at, .. } = self.kind_mut() {
            *judged_at = height;
        } else {
            self.misuse("judged_at");
        }
        self
    }
    /// Something that scrolls, with this to draw how it does.
    pub fn scrolled_by(mut self, piece: L) -> Self {
        if let Kind::Scroll { by, .. } = self.kind_mut() {
            *by = Some(piece);
        } else {
            self.misuse("scrolled_by");
        }
        self
    }
    /// It is a part of this, or this is drawn round it, `pad` away on each
    /// side.
    pub fn within(self, around: L, pad: Size) -> Self {
        Self::new(Kind::Within {
            around,
            pad,
            child: self,
        })
    }
    /// It counts as `by` when forms are chosen. Only for what scrolls: the
    /// rest of it needs somewhere to go.
    pub fn weighed_as(self, by: impl Into<Self>) -> Self {
        Self::new(Kind::Weigh {
            by: by.into(),
            child: self,
        })
    }
}

impl<L> Node<L> {
    /// Whether it is a clone of `other`, or the same.
    pub(crate) fn is(&self, other: &Self) -> bool {
        let said = |node: &Self| (node.id, node.epoch, node.hold);
        Rc::ptr_eq(&self.kind, &other.kind) && said(self) == said(other)
    }
    /// Whether it can have clones in the tree.
    pub(crate) fn is_shared(&self) -> bool {
        Rc::strong_count(&self.kind) > 1
    }

    /// Whether a [`scroll`] is a part of it, so that more height is of use.
    pub(crate) fn has_scroll(&self) -> bool {
        match &*self.kind {
            Kind::Scroll { fits_content, .. } => *fits_content,
            Kind::Stack { items, .. } => items.iter().any(|item| item.node.has_scroll()),
            Kind::Within { child, .. } | Kind::Weigh { child, .. } => child.has_scroll(),
            _ => false,
        }
    }

    /// It takes what is left over, by `share`.
    pub fn grow(self, share: f32) -> Item<L> {
        Item {
            node: self,
            track: Track {
                grow: share,
                ..Track::default()
            },
        }
    }
    /// It asks for `want` and gives way down to `least`.
    pub fn sized(self, want: f32, least: f32) -> Item<L> {
        Item {
            node: self,
            track: Track {
                want: Some(needs(want)),
                least: needs(least),
                ..Track::default()
            },
        }
    }

    /// Nothing in it takes room.
    fn shows_nothing(&self) -> bool {
        let roomy = |track: &Track| track.least > 0 || track.want.is_some();
        match &*self.kind {
            Kind::Leaf { .. } => false,
            Kind::Stack { items, .. } if items.iter().any(|i| roomy(&i.track)) => false,
            Kind::Within { pad, .. } if *pad != Size::default() => false,
            _ => {
                let mut nothing = self.hold.is_none();
                self.kids(|kid| nothing = nothing && kid.shows_nothing());
                nothing
            }
        }
    }

    pub(crate) fn kids<'n>(&'n self, mut f: impl FnMut(&'n Self)) {
        match &*self.kind {
            Kind::Nothing | Kind::Leaf { .. } => {}
            Kind::Stack { items, .. } => items.iter().for_each(|i| f(&i.node)),
            Kind::Wrap { items, .. } => items.iter().for_each(|(lead, item)| {
                f(item);
                if let Some(lead) = lead {
                    f(lead);
                }
            }),
            Kind::Flow { cells, .. } => cells.iter().for_each(f),
            Kind::Table { rows, .. } => rows.iter().flatten().for_each(|cell| f(&cell.node)),
            Kind::Choice { forms, .. } | Kind::Fill { forms, .. } | Kind::ByWidth { forms, .. } => {
                forms.iter().for_each(|x| f(&x.node))
            }
            Kind::Scroll { child, .. } | Kind::Within { child, .. } => f(child),
            Kind::Fit { child, by, .. } => {
                f(child);
                if let Some(by) = by {
                    f(by);
                }
            }
            Kind::Weigh { by, child } => {
                f(child);
                f(by);
            }
        }
    }

    fn kind_name(&self) -> &'static str {
        match &*self.kind {
            Kind::Nothing => "nothing",
            Kind::Leaf { .. } => "leaf",
            Kind::Stack {
                axis: Axis::Down, ..
            } => "column",
            Kind::Stack { .. } => "row",
            Kind::Wrap { .. } => "wrap",
            Kind::Flow { .. } => "flow",
            Kind::Table { .. } => "table",
            Kind::ByWidth { .. } => "by width",
            Kind::Choice { .. } => "choice",
            Kind::Fit { .. } => "fit",
            Kind::Fill { .. } => "fill",
            Kind::Scroll { .. } => "scroll",
            Kind::Within { .. } => "within",
            Kind::Weigh { .. } => "weigh",
        }
    }

    /// The tree in words, for a test that fails.
    pub fn sketch(&self) -> String {
        let name = self.kind_name();
        let mut under = Vec::new();
        self.kids(|n| under.push(n.sketch()));
        let held = if self.hold.is_some() { "*" } else { "" };
        if under.is_empty() {
            format!("{name}{held}")
        } else {
            format!("{name}{held}({})", under.join(" "))
        }
    }
}

impl<L> From<Node<L>> for Item<L> {
    fn from(node: Node<L>) -> Self {
        let scrolls = node.has_scroll();
        Self {
            node,
            track: Track {
                grow: f32::from(u8::from(scrolls)),
                ..Track::default()
            },
        }
    }
}

/// Nothing to draw. One that grows is room between the others, which stand no
/// further apart for it.
pub fn nothing<L>() -> Node<L> {
    Node::new(Kind::Nothing)
}
pub fn leaf<L>(leaf: L) -> Node<L> {
    Node::new(Kind::Leaf {
        leaf,
        room_for: Vec::new(),
    })
}
fn stack<L>(axis: Axis, align: Align, items: Vec<Item<L>>) -> Node<L> {
    Node::new(Kind::Stack {
        axis,
        gap: pt(0.0),
        align,
        items,
    })
}
/// Items beside each other.
pub fn row<L>(items: Vec<Item<L>>) -> Node<L> {
    debug_assert!(
        items.iter().all(|i| i.track.comfort == 0),
        "comfort is a height: it says nothing in a row"
    );
    stack(Axis::Across, Align::Center, items)
}
/// Items under each other.
pub fn column<L>(items: Vec<Item<L>>) -> Node<L> {
    stack(Axis::Down, Align::Fill, items)
}
/// Items on as many lines as they take.
pub fn wrap<L>(items: Vec<Node<L>>) -> Node<L> {
    wrap_led(items.into_iter().map(|i| (None, i)).collect())
}
/// A wrap whose items may each have something before them, a separator, that
/// is left out where the item starts a line.
pub fn wrap_led<L>(items: Vec<(Option<Node<L>>, Node<L>)>) -> Node<L> {
    Node::new(Kind::Wrap {
        gap: pt(0.0),
        line_gap: pt(0.0),
        hanging: pt(0.0),
        last_fills: false,
        items,
    })
}
/// Rows of cells in line with each other, in as few rows as the width lets
/// them stand in columns.
pub fn flow<L>(rows: Vec<Vec<Node<L>>>) -> Node<L> {
    let across = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
    let mut cells = Vec::with_capacity(rows.len() * across);
    for row in rows {
        let blank = across - row.len();
        cells.extend(row);
        cells.extend((0..blank).map(|_| nothing()));
    }
    Node::new(Kind::Flow {
        within: vec![],
        cells,
        across,
        cell_gaps: vec![pt(0.0); across - 1],
        ends: vec![false; across],
        column_gap: pt(0.0),
        row_gap: pt(0.0),
    })
}
/// Rows of cells on the same columns, each as wide as the widest cell in it.
/// A table is never narrower than all of it.
pub fn table<L>(rows: Vec<Vec<Cell<L>>>) -> Node<L> {
    Node::new(Kind::Table {
        rows,
        gaps: vec![],
        clear: pt(0.0),
        row_gap: pt(0.0),
        within: vec![],
    })
}
/// An empty form always fits, and none after it is ever taken.
#[track_caller]
fn all_can_be_had<L>(forms: &[Form<L>]) {
    debug_assert!(!forms.is_empty(), "there is a form to have");
    if cfg!(debug_assertions)
        && let Some(at) = forms.iter().position(|form| form.node.shows_nothing())
        && let Some(hidden) = forms[at..].iter().find(|form| !form.node.shows_nothing())
    {
        let (empty, hidden) = (forms[at].key, hidden.key);
        panic!("the form {empty:?} is empty, so {hidden:?} after it is never taken");
    }
}
/// The first of `forms` the width has room for: a [`choice`] that no height
/// has a say in, and that can stand in a [`fill`].
#[track_caller]
pub fn by_width<L>(name: impl Hash, forms: Vec<Form<L>>) -> Node<L> {
    all_can_be_had(&forms);
    Node::new(Kind::ByWidth {
        name: id(name),
        forms,
    })
}
/// The ways to show one thing, the best first and the one that takes the
/// least last. The same name in two forms of something is the same choice.
#[track_caller]
pub fn choice<L>(name: impl Hash, forms: Vec<Form<L>>) -> Node<L> {
    all_can_be_had(&forms);
    Node::new(Kind::Choice {
        name: id(name),
        rank: 0,
        no_line: false,
        forms,
    })
}
/// `child` at the text size `size`.
pub fn sized_text<L>(size: Len, child: impl Into<Node<L>>) -> Node<L> {
    fit_width(size, size, child)
}
/// `child` at the largest text size from `least` to `most` its width allows. A
/// text folds or is cut only once it is the smallest.
pub fn fit_width<L>(least: Len, most: Len, child: impl Into<Node<L>>) -> Node<L> {
    Node::new(Kind::Fit {
        least,
        most,
        by: None,
        child: child.into(),
    })
}
/// The arrangement whose text can be the largest, from `least` to `most`, in
/// the place it has.
pub fn fill<L>(name: impl Hash, least: f32, most: f32, forms: Vec<Form<L>>) -> Node<L> {
    Node::new(Kind::Fill {
        name: id(name),
        least,
        most,
        forms,
    })
}
fn scrolls<L>(
    name: impl Hash,
    fits_content: bool,
    gutter: f32,
    lines: usize,
    child: Node<L>,
) -> Node<L> {
    let name = id(name);
    let mut node = Node::new(Kind::Scroll {
        name,
        by: None,
        gutter,
        lines,
        fits_content,
        judged_at: 0.0,
        child,
    });
    node.id = Some(name);
    node
}
/// A page: it has the place it is given, and scrolls where that is too low.
/// How far it has scrolled goes by its name.
pub fn page<L>(name: impl Hash, child: impl Into<Node<L>>) -> Node<L> {
    scrolls(name, false, 0.0, 0, child.into())
}
/// A part that scrolls once it can't be whole, and always shows `lines` of the
/// flow it holds or starts with, or all of anything else; the bar has `gutter`
/// beside it then. In a column it takes what is left over, up to all of it and
/// before anything else grows, also from inside a row or a column in that. It
/// has no choices in it.
pub fn scroll<L>(name: impl Hash, gutter: f32, lines: usize, child: impl Into<Node<L>>) -> Node<L> {
    scrolls(name, true, gutter, lines, child.into())
}
