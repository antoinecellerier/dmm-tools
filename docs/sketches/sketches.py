#!/usr/bin/env python3
"""Draws the wireframes the design docs show, as SVG files beside this script.

    python3 docs/sketches/sketches.py

A wireframe shows the shape of a decision, not what the window looks like,
so it is made of labelled blocks and nothing finer.

To change one, edit its function under "The sketches" and run the script.
A sketch is a tree of parts, and no part carries a coordinate:

    row(a, b, ...)     parts side by side        col(a, b, ...)   parts stacked
    box("Graph", GRAPH)        a coloured block with a label
    chip("HOLD", READING)      a block as wide as its label
    window(part, w=, h=)       a framed window around a part
    caption("Bold", " rest")   the line under a drawing;  note("...") a grey line
    grid([[...], [...]])       a table of parts, columns aligned

A part takes its natural size unless given `w=` or `h=`; `grow=1` lets it take
the room its row or column has left. Standard library only.
"""

from pathlib import Path

# ---------------------------------------------------------------- colours

# What a block stands for. Each has a light and a dark fill, below.
READING, SPECS, STATS, GRAPH, RECORDING, CHROME = "R", "Sp", "St", "G", "Rec", "C"

STYLE = """<style>
.bg{fill:#f4f5f7}.win{fill:#f4f5f7;stroke:#5d6878;stroke-width:1.5}.bar{fill:#e4e7ec}
.t{font:10px ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;fill:#1c2330}
.m{fill:#5d6878}.cap{font:12px system-ui,-apple-system,"Segoe UI",sans-serif;fill:#5d6878}
.capb{font-weight:600;fill:#1c2330}.line{stroke:#5d6878;stroke-width:1.2;fill:none}
.grid{stroke:#5d6878;stroke-width:1;opacity:.35}
.R{fill:#ffe2b8}.Sp{fill:#e3e0f5}.St{fill:#d5ecd9}.G{fill:#d2e6f5}.Rec{fill:#f5dada}.C{fill:#e4e7ec}
.tr{fill:none;stroke-width:1.8}.tr1{stroke:#c0392b}.tr2{stroke:#0b6e8a}.tr3{stroke:#6b4fa0}
@media (prefers-color-scheme: dark){
.bg{fill:#14181f}.win{fill:#14181f;stroke:#98a3b3}.bar{fill:#2a323f}
.t{fill:#f1f3f6}.m{fill:#98a3b3}.cap{fill:#98a3b3}.capb{fill:#e4e8ee}
.line,.grid{stroke:#98a3b3}
.R{fill:#6b4a17}.Sp{fill:#3d3766}.St{fill:#214a2c}.G{fill:#1d4463}.Rec{fill:#5a2a2a}.C{fill:#2a323f}
.tr1{stroke:#ff8a80}.tr2{stroke:#5cc0dc}.tr3{stroke:#b9a6ef}
}
</style>"""

MONO_CHAR = 6.1  # width of a character of a block's label, in px
SANS_CHAR = 6.4  # the same for a caption

# ------------------------------------------------------------------ parts


class Part:
    """Something with a size that can draw itself into a rectangle."""

    def __init__(self, w=None, h=None, grow=0):
        self.w, self.h, self.grow = w, h, grow

    def natural(self):
        return 0, 0

    def size(self):
        w, h = self.natural()
        return (w if self.w is None else self.w, h if self.h is None else self.h)

    def draw(self, x, y, w, h):
        return []


class Stack(Part):
    """Parts in a row (axis 0) or a column (axis 1), a gap apart."""

    def __init__(self, axis, kids, gap, **size):
        super().__init__(**size)
        self.axis, self.kids, self.gap = axis, [k for k in kids if k], gap

    def natural(self):
        sizes = [k.size() for k in self.kids]
        along = sum(s[self.axis] for s in sizes) + self.gap * (len(sizes) - 1)
        across = max(s[1 - self.axis] for s in sizes)
        return (along, across) if self.axis == 0 else (across, along)

    def draw(self, x, y, w, h):
        room = (w, h)[self.axis] - self.natural()[self.axis]
        weights = sum(k.grow for k in self.kids)
        out, at = [], (x, y)[self.axis]
        for k in self.kids:
            kw, kh = k.size()
            along = (kw, kh)[self.axis] + (room * k.grow / weights if weights else 0)
            if self.axis == 0:
                out += k.draw(at, y, along, h if k.h is None else k.h)
            else:
                out += k.draw(x, at, w if k.w is None else k.w, along)
            at += along + self.gap
        return out


class Box(Part):
    def __init__(self, label, colour, center=False, **size):
        super().__init__(**size)
        self.label, self.colour, self.center = label, colour, center

    def natural(self):
        return MONO_CHAR * len(self.label) + 12, 18

    def draw(self, x, y, w, h):
        tx, anchor = (x + w / 2, ' text-anchor="middle"') if self.center else (x + 6, "")
        return [
            f'<rect class="{self.colour}" x="{x:g}" y="{y:g}" width="{w:g}" height="{h:g}" rx="3"/>',
            f'<text class="t" x="{tx:g}" y="{y + h / 2 + 3.5:g}"{anchor}>{self.label}</text>',
        ]


class Text(Part):
    def __init__(self, text, cls="t m", char=MONO_CHAR, align="start", plain=None, **size):
        super().__init__(**size)
        self.text, self.cls, self.align = text, cls, align
        self.chars = len(text if plain is None else plain) * char

    def natural(self):
        return self.chars, 16

    def draw(self, x, y, w, h):
        tx = {"start": x, "middle": x + w / 2, "end": x + w}[self.align]
        return [
            f'<text class="{self.cls}" x="{tx:g}" y="{y + h / 2 + 3.5:g}" text-anchor="{self.align}">{self.text}</text>'
        ]


class Window(Part):
    PAD, BAR = 5, 16

    def __init__(self, kid, top_bar=False, **size):
        super().__init__(**size)
        self.kid, self.top = kid, self.BAR if top_bar else 0

    def natural(self):
        w, h = self.kid.size()
        return w + 2 * self.PAD, h + 2 * self.PAD + self.top

    def draw(self, x, y, w, h):
        out = [f'<rect class="win" x="{x:g}" y="{y:g}" width="{w:g}" height="{h:g}" rx="6"/>']
        if self.top:
            out += [
                f'<path class="bar" d="M{x + 1:g},{y + 15:g} v-8 a6,6 0 0 1 6,-6 h{w - 14:g} a6,6 0 0 1 6,6 v8 z"/>',
                f'<text class="t m" x="{x + 7:g}" y="{y + 11:g}">top bar</text>',
            ]
        p = self.PAD
        return out + self.kid.draw(x + p, y + p + self.top, w - 2 * p, h - 2 * p - self.top)


class Grid(Part):
    """A table: every cell of a column is as wide as its widest."""

    def __init__(self, rows, gap=(8, 4), **size):
        super().__init__(**size)
        self.rows, self.gap = rows, gap

    def tracks(self):
        widths = [max(r[c].size()[0] for r in self.rows) for c in range(len(self.rows[0]))]
        heights = [max(k.size()[1] for k in r) for r in self.rows]
        return widths, heights

    def natural(self):
        ws, hs = self.tracks()
        return sum(ws) + self.gap[0] * (len(ws) - 1), sum(hs) + self.gap[1] * (len(hs) - 1)

    def draw(self, x, y, w, h):
        ws, hs = self.tracks()
        out, cy = [], y
        for row, rh in zip(self.rows, hs):
            cx = x
            for kid, cw in zip(row, ws):
                out += kid.draw(cx, cy, cw, rh)
                cx += cw + self.gap[0]
            cy += rh + self.gap[1]
        return out


class Shape(Part):
    """A part drawn by a function of its rectangle: `paint(x, y, w, h)`."""

    def __init__(self, paint, **size):
        super().__init__(**size)
        self.paint = paint

    def draw(self, x, y, w, h):
        return self.paint(x, y, w, h)


class Over(Part):
    """A part on a backdrop, `pad` in from its edges."""

    def __init__(self, back, kid, pad, **size):
        super().__init__(**size)
        self.back, self.kid, self.pad = back, kid, pad

    def natural(self):
        w, h = self.kid.size()
        return w + 2 * self.pad, h + 2 * self.pad - 2

    def draw(self, x, y, w, h):
        p = self.pad
        return self.back.draw(x, y, w, h) + self.kid.draw(x + p, y + p - 2, w - 2 * p, h - 2 * p + 2)


# ------------------------------------------------- the words sketches use


def row(*kids, gap=4, **size):
    return Stack(0, kids, gap, **size)


def col(*kids, gap=5, **size):
    return Stack(1, kids, gap, **size)


def box(label, colour, **size):
    return Box(label, colour, **size)


def chip(label, colour):
    return Box(label, colour, center=True)


def chips(colour, *labels):
    return row(*(chip(label, colour) for label in labels))


def label(text, **size):
    return Text(text, **size)


def window(kid, **size):
    return Window(kid, **size)


def grid(rows, **size):
    return Grid(rows, **size)


def space(w=0, h=0, grow=0):
    return Part(w=w, h=h, grow=grow)


def caption(bold, rest="", align="start"):
    text = f'<tspan class="capb">{bold}</tspan>{rest}'
    return Text(text, "cap", SANS_CHAR, align, plain=bold + rest, h=18)


def note(text, align="start", **size):
    return Text(text, "cap", SANS_CHAR, align, h=16, **size)


def figure_bar(w=44):
    """A grey bar standing for a number."""
    return Shape(lambda x, y, _w, h: [f'<rect class="C" x="{x:g}" y="{y + h / 2 - 5:g}" width="{w:g}" height="10" rx="2"/>'], w=w, h=16)


def rule(h=22):
    """A vertical rule between two groups of controls."""
    return Shape(lambda x, y, w, _h: [f'<path class="line" d="M{x + w / 2:g},{y:g} v{h:g}"/>'], w=1, h=h)


def arrow(start, middle, end, **size):
    """A left-to-right arrow with three words under it."""
    line = Shape(lambda x, y, w, h: [f'<path class="line" d="M{x:g},{y + 5:g} h{w:g} m-7,-4 l7,4 l-7,4"/>'], h=10)
    return col(line, row(note(start), note(middle, "middle", grow=1), note(end, "end")), **size)


def braced(kid, bold, rest):
    """A bracket under a part, with two centred lines saying what it is."""
    bracket = Shape(lambda x, y, w, h: [f'<path class="line" d="M{x:g},{y:g} v5 h{w:g} v-5"/>'], h=8)
    return col(kid, space(h=6), bracket, caption(bold, align="middle"), note(rest, "middle"), gap=0)


def plot(traces, gridlines, **size):
    """A plot area. A trace is (style, dash, points), its points as fractions
    of the area: (0, 0) is the top left and (1, 1) the bottom right."""

    def paint(x, y, w, h):
        out = [f'<rect class="G" x="{x:g}" y="{y:g}" width="{w:g}" height="{h:g}" rx="3"/>']
        for i in range(1, gridlines + 1):
            out.append(f'<path class="grid" d="M{x:g},{y + h * i / (gridlines + 1):g} h{w:g}"/>')
        for style, dash, points in traces:
            path = " ".join(f"{x + px * w:g},{y + py * h:g}" for px, py in points)
            dashes = f' stroke-dasharray="{dash}"' if dash else ""
            out.append(f'<polyline class="tr {style}"{dashes} points="{path}"/>')
        return out

    return Shape(paint, **size)


def axis(labels, side, w):
    """An axis's labels, one per gridline; a label may be several lines."""

    def paint(x, y, _w, h):
        out = []
        tx, anchor = (x + w - 6, "end") if side == "left" else (x + 6, "start")
        for i, lines in enumerate(labels):
            lines = [lines] if isinstance(lines, str) else lines
            gy = y + h * (i + 1) / (len(labels) + 1) - 6 * (len(lines) - 1)
            for n, text in enumerate(lines):
                cls = "t" if n == 0 else "t m"
                out.append(f'<text class="{cls}" x="{tx:g}" y="{gy + 3.5 + 12 * n:g}" text-anchor="{anchor}">{text}</text>')
        return out

    return Shape(paint, w=w)


def big(text, size, colour, **size_):
    """A block whose label is `size` px high."""

    def paint(x, y, w, h):
        return [
            f'<rect class="{colour}" x="{x:g}" y="{y:g}" width="{w:g}" height="{h:g}" rx="3"/>',
            f'<text class="capb" style="font-family:ui-monospace,Menlo,Consolas,monospace;font-weight:400;font-size:{size}px" x="{x + w / 2:g}" y="{y + h / 2 + size * 0.35:g}" text-anchor="middle">{text}</text>',
        ]

    return Shape(paint, **size_)


def titled(heading, kid, **size):
    """An outlined block with a label over what is in it."""

    def paint(x, y, w, h):
        return [f'<rect class="line" x="{x:g}" y="{y:g}" width="{w:g}" height="{h:g}" rx="4"/>']

    return Over(Shape(paint), col(label(heading), kid, gap=3), 8, **size)


def write(name, title, description, part, margin=24):
    """Save a sketch as `name`.svg. The title and description are what a
    screen reader gets."""
    w, h = part.size()
    width, height = round(w + 2 * margin), round(h + 2 * margin)
    body = "\n".join(part.draw(margin, margin, w, h))
    svg = (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" height="{height}" role="img" aria-labelledby="t d">\n'
        f'<title id="t">{title}</title>\n<desc id="d">{description}</desc>\n{STYLE}\n'
        f'<rect class="bg" width="{width}" height="{height}" rx="8"/>\n{body}\n</svg>\n'
    )
    (Path(__file__).parent / f"{name}.svg").write_text(svg, encoding="utf-8")


# ============================================================ The sketches


def layout_by_width():
    def small_panels():
        return [box("Reading", READING, h=36), box("Specifications", SPECS, h=28), box("Statistics", STATS, h=28)]

    one = window(
        col(*small_panels(), box("Graph", GRAPH, grow=3), box("Recording", RECORDING, grow=1)),
        top_bar=True, w=132, h=250,
    )
    two = window(
        row(
            col(*small_panels(), space(grow=1), w=106),
            col(box("Graph", GRAPH, grow=3), box("Recording", RECORDING, grow=1), grow=1),
            gap=5,
        ),
        top_bar=True, w=260, h=170,
    )
    three = window(
        row(
            col(*small_panels(), space(grow=1), w=106),
            box("Graph", GRAPH, grow=1),
            box("Recording", RECORDING, w=84),
            gap=5,
        ),
        top_bar=True, w=330, h=170,
    )
    write(
        "layout-by-width",
        "The three layouts, picked by the window's width",
        "One column stacks the reading, specifications, statistics, graph and recording. Two columns put "
        "the graph and the recording beside the first three. Three columns give the recording a column of "
        "its own. These are the arrangements a new install has.",
        col(
            row(
                col(one, caption("One column"), gap=8),
                col(two, caption("Two columns"), gap=8),
                col(three, caption("Three columns"), gap=8),
                gap=34,
            ),
            arrow("narrow", "the window's width alone picks the layout", "wide"),
            gap=22,
        ),
    )


def big_meter_forms():
    def part(text, colour, **size):
        return Box(text, colour, center=True, **size)

    over = window(
        col(part("value", READING, grow=1), part("mode", CHROME, h=26), part("sub-values", SPECS, h=44)),
        w=190, h=150,
    )
    under = window(
        col(
            row(part("value", READING, grow=1), part("mode", CHROME, w=66), gap=5, grow=1),
            part("sub-values", SPECS, h=44),
        ),
        w=270, h=150,
    )
    beside = window(
        row(part("value", READING, grow=1), part("sub-values", SPECS, w=82), part("mode", CHROME, w=62), gap=5),
        w=330, h=112,
    )
    write(
        "big-meter-forms",
        "The three forms of the big meter's reading",
        "The value over the mode line over the sub-values; the value beside the mode with the sub-values under "
        "both; the value, the sub-values and the mode side by side. The form that draws the value biggest is used.",
        col(
            row(
                col(over, caption("One under the other"), gap=8),
                col(under, caption("Sub-values under the line"), gap=8),
                col(beside, caption("Sub-values beside the value"), gap=8),
                gap=30,
            ),
            note("Whichever draws the value biggest in the window wins."),
            gap=8,
        ),
    )


def statistics_shapes():
    stats = ["Min", "Max", "Mean", "σ", "∫"]
    groups = ["Session ↺", "Visible", "A–B"]

    def group(name, **size):
        return box(name, STATS, **size)

    a_row_per_group = window(
        grid(
            [[space()] + [label(s, align="middle") for s in stats]]
            + [[group(g, w=84)] + [figure_bar() for _ in stats] for g in groups]
        )
    )
    a_column_per_group = window(
        grid(
            [[space()] + [Box(g, STATS, center=True, w=68) for g in groups]]
            + [[label(s)] + [figure_bar(68) for _ in groups] for s in stats],
            gap=(6, 4),
        )
    )
    stacked = window(
        col(
            *(
                col(group(g), *(row(label(s, w=40), figure_bar(60)) for s in stats[:3]), label("…"), gap=1)
                for g in groups[:2]
            ),
            gap=10,
        )
    )
    a_line_per_group = window(
        col(*(row(group(g, w=78), *(row(label(s), figure_bar(26)) for s in stats), gap=8) for g in groups[:2]))
    )
    write(
        "statistics-shapes",
        "The shapes the statistics table takes",
        "A row per group with each caption written once over all groups; a column per group; the groups "
        "stacked; and, over the graph of a narrow window, a wrapped line of figures per group.",
        col(
            row(
                col(
                    a_row_per_group,
                    caption("A row per group", ": each caption written once"),
                    space(h=14),
                    a_line_per_group,
                    caption("A line per group", ": over a narrow window's graph"),
                    gap=8,
                ),
                col(a_column_per_group, caption("A column per group"), gap=8),
                col(stacked, caption("Stacked"), gap=8),
                gap=30,
            ),
            note("In a column the widest of the three that fits is used; over the graph, where height counts, the row form or the lines."),
            gap=14,
        ),
    )


def graph_axes():
    volts = ("tr1", None, [(0, 0.33), (0.33, 0.32), (0.4, 0.66), (0.74, 0.67), (0.8, 0.34), (1, 0.33)])
    hertz = ("tr2", "6 4", [(0, 0.55), (0.3, 0.53), (0.52, 0.22), (1, 0.24)])
    millis = ("tr3", "2 3", [(0, 0.83), (0.44, 0.81), (0.6, 0.5), (1, 0.52)])

    one_plot = row(
        axis(["3 V", "2 V", "1 V", "0 V"], "left", w=40),
        plot([volts, hertz, millis], gridlines=4, w=270),
        axis([("60 Hz", "30 ms"), ("50 Hz", "20 ms"), ("40 Hz", "10 ms"), ("30 Hz", "0 ms")], "right", w=60),
        gap=0, h=180,
    )

    def lane(unit, trace):
        return row(axis([unit], "left", w=40), plot([trace], gridlines=1, w=270), gap=0, h=54)

    lanes = col(lane("V", volts), lane("Hz", hertz), lane("ms", millis), gap=9)
    write(
        "graph-axes",
        "An axis per unit on one plot, and the lane-per-unit alternative",
        "Chosen: one plot whose left axis belongs to the plotted series, with the other units' axes stacked "
        "in one column on the right, labelling the same gridlines. Not chosen: one short lane per unit.",
        row(
            col(
                one_plot,
                space(h=4),
                caption("One plot, an axis per unit"),
                note("The left axis is the plotted series'. The right axes share one"),
                note("column and label its gridlines in round steps of their own."),
                gap=2,
            ),
            col(
                lanes,
                space(h=4),
                caption("Not chosen: a lane per unit"),
                note("No lines crossing that mean nothing, but every lane is shorter."),
                gap=2,
            ),
            gap=50,
        ),
    )


def graph_toolbar():
    overlays = ["Mean", "Min/Max", "Histogram", "Ref", "Cursors"]
    plot_area = Box("plot", CHROME, center=True, h=36)

    wide = window(
        col(
            row(chips(GRAPH, "5s", "10s", "30s", "1m", "5m", "10m"), chips(GRAPH, "LIVE", "Y:Auto", "Reset Zoom"), gap=10),
            row(label("Plot:"), chips(SPECS, "Main", "Freq"), space(w=6), label("Show:"), chips(SPECS, "Freq", "Period")),
            chips(STATS, *overlays),
            plot_area,
            gap=8,
        ),
        w=430,
    )
    narrow = window(
        col(
            row(chips(GRAPH, "30s ▾"), chips(GRAPH, "LIVE", "Y:Auto"), gap=10),
            chips(GRAPH, "Reset Zoom"),
            row(label("Plot:"), chips(SPECS, "Main ▾")),
            row(label("Show:"), chips(SPECS, "Freq", "Period", "+4 ▾")),
            chips(STATS, *overlays[:3]),
            chips(STATS, *overlays[3:]),
            plot_area,
            gap=6,
        ),
        w=220,
    )
    low = window(
        col(
            row(chips(GRAPH, "30s ▾"), chips(GRAPH, "LIVE", "Y:Auto"), gap=10),
            row(label("Plot:"), chips(SPECS, "Main ▾"), space(w=6), label("Show:"), chips(SPECS, "2/6 ▾")),
            chips(STATS, *overlays[:3]),
            plot_area,
            gap=6,
        ),
        w=220,
    )
    row_names = col(space(h=5), note("view"), note("series"), note("overlays"), gap=10)
    write(
        "graph-toolbar",
        "The graph toolbar's three rows, wide and narrow",
        "Wide: a row of time windows and view controls, a row with the Plot and Show series chips, a row of "
        "overlay toggles. Narrow: the time windows become one list, and so does a Plot group past one line; Show "
        "keeps the chips of the lines drawn and lists the rest; the overlay chips wrap onto more rows. Low: "
        "Plot and Show are a list each, on one row.",
        row(
            col(
                row(wide, row_names, gap=10),
                caption("Three rows", ": what is seen, which series, what is drawn over them"),
                gap=8,
            ),
            col(
                narrow,
                caption("Narrow", ": the pick-one chips fold"),
                note("Toggles stay, each still one tap from off."),
                gap=8,
            ),
            col(
                low,
                caption("Low", ": both groups of series fold"),
                note("The plot gets their rows."),
                gap=8,
            ),
            gap=30,
        ),
    )


def reading_controls():
    display = Box("the meter's display: value · mode ▾ · range ▾ · flags", CHROME, center=True, h=40)
    controls = row(
        braced(chips(READING, "HOLD", "REL", "RANGE", "MAX/MIN", "SELECT", "LIGHT"), "Keys in every mode", "stay where they are"),
        braced(chips(SPECS, "a key", "a key"), "Keys of some modes", "come and go, last"),
        rule(),
        braced(chips(STATS, "Scale ▸", "Alarm ▸"), "The app's own", "sends the meter nothing"),
        gap=24,
    )
    write(
        "reading-controls",
        "The order of the controls under the reading",
        "The meter's keys that every mode has come first and never move; keys only some modes offer follow "
        "them; a rule sets Scale and Alarm apart, which belong to the app and send nothing to the meter.",
        col(display, controls, gap=12),
    )


# The layout engine's are of parts with no name but a letter, as what they show
# is true of any window; the first has the names of the code it stands under.


def layout_passes():
    def value():
        return Box("value", READING, center=True, w=70, h=26)

    def mode():
        return Box("mode", STATS, center=True, w=50, h=26)

    beside, under = row(value(), mode()), col(value(), mode(), gap=4)
    tree = titled(
        "choice",
        col(titled('form "beside": a row', beside), titled('form "under": a column', under), gap=8),
    )

    def place(part, w):
        return window(row(part, space(grow=1)), w=w, h=66)

    write(
        "layout-passes",
        "From what a surface says to what is drawn",
        "A surface says that the value and the mode can be a row or else a column, the row being better. The engine measures "
        "both, chooses one and places it. A wide window gets the row and a narrow one the column.",
        row(
            col(tree, caption("The surface", " says what it can be"), gap=8),
            col(space(h=66), arrow("", "measure, choose, place", "", w=160), caption("The engine", " says which", align="middle"), gap=2),
            col(
                place(beside, 190),
                caption("Wide", ": the first form fits"),
                space(h=4),
                place(under, 96),
                caption("Narrow", ": only the second does"),
                gap=6,
            ),
            gap=26,
        ),
    )


def form_band():
    """Two forms over the height of their place, and the band both can be in."""
    w, h = 560, 134
    fits, spare = 200, 350

    def paint(x, y, _w, _h):
        better, lower = y + 24, y + 90
        left, right, words = x + fits, x + spare, y + 72
        return [
            f'<rect class="bar" x="{left:g}" y="{y:g}" width="{spare - fits}" height="{h - 12}"/>',
            f'<text class="t m" x="{(left + right) / 2:g}" y="{y + 15:g}" text-anchor="middle">either stays</text>',
            f'<rect class="G" x="{left:g}" y="{better:g}" width="{w - fits}" height="24" rx="3"/>',
            f'<text class="t" x="{x + w - 8:g}" y="{better + 15.5:g}" text-anchor="end">the better form</text>',
            f'<rect class="R" x="{x:g}" y="{lower:g}" width="{spare}" height="24" rx="3"/>',
            f'<text class="t" x="{x + 8:g}" y="{lower + 15.5:g}">the lower form</text>',
            # Down at the left edge of the band, up at its right.
            f'<path class="line" d="M{left:g},{better + 26:g} V{lower - 3:g} m-4,-7 l4,7 l4,-7"/>',
            f'<path class="line" d="M{right:g},{lower - 2:g} V{better + 27:g} m-4,7 l4,-7 l4,7"/>',
            f'<text class="t m" x="{left - 8:g}" y="{words:g}" text-anchor="end">it no longer fits</text>',
            f'<text class="t m" x="{right + 8:g}" y="{words:g}">it fits with height to spare</text>',
        ]

    write(
        "form-band",
        "The band in which either form stays",
        "As its place gets lower, the better form stays until it no longer fits. As the place gets higher "
        "again, the lower form stays until the better one fits with height to spare. In the band between the "
        "two, whichever is on screen stays.",
        col(Shape(paint, w=w, h=h), arrow("a low place", "its height", "a high place"), gap=2),
    )


def choices_by_rank():
    scale = 1.9  # px for each of the heights below
    least, a_high, b_high = 20, 60, 30

    def case(high, a, b, *why):
        part = window(
            col(
                Box("A", READING, center=True, h=a * scale),
                Box("B", STATS, center=True, h=b * scale),
                Box("grows", GRAPH, center=True, grow=1),
                gap=0,
            ),
            w=150,
            h=high * scale + 2 * Window.PAD,
        )
        return col(caption(f"{high} high"), part, *(note(line) for line in why), gap=4, w=176)

    write(
        "choices-by-rank",
        "Two choices in a place at three heights",
        "A matters more than B. A is 60 or 20 high, B is 30 or 20, and a part that grows needs 20. In a place 80 "
        "high A in its better form would need 100, so it has the lower one; B has its lower one too, although "
        "its better one would need only 70. At 100 A has its better form, and at 110 both have.",
        col(
            note("A matters more than B. A is 60 or 20 high, B is 30 or 20, and what grows needs 20."),
            row(
                case(80, least, least, "A at its best: 100, too high", "B at its best: 70, but refused"),
                case(100, a_high, least, "A at its best: it fits", "B as well: 110, too high"),
                case(110, a_high, b_high, "A at its best: it fits", "B as well: it fits"),
                gap=30,
            ),
            gap=14,
        ),
    )


def held_room():
    line, better, lower = 24, 62, 38

    def outline(text):
        def paint(x, y, w, h):
            return [
                f'<rect class="line" stroke-dasharray="4 3" x="{x + 1:g}" y="{y + 1:g}" width="{w - 2:g}" height="{h - 2:g}" rx="3"/>',
                f'<text class="t m" x="{x + w / 2:g}" y="{y + h / 2 + 3.5:g}" text-anchor="middle">{text}</text>',
            ]

        return Shape(paint, h=line)

    def case(title, badge, b, *why):
        part = window(
            col(
                Box("A", READING, center=True, h=line),
                badge,
                Box("B", STATS, center=True, h=b),
                Box("grows", GRAPH, center=True, grow=1),
                gap=3,
            ),
            w=112,
            h=158,
        )
        return col(caption(title), part, *(note(text) for text in why), gap=4, w=124)

    def badge():
        return Box("badge", RECORDING, center=True, h=line)

    write(
        "held-room",
        "A badge that comes and goes",
        "With no badge B has its better form. A badge makes A higher, and B changes to its lower form. The badge "
        "goes, its room stays empty and B stays as it is. The badge is back in that room and nothing moves. In "
        "another mode the room is let go and B has its better form again.",
        row(
            case("No badge", None, better, "B has its", "better form"),
            case("A badge", badge(), lower, "A is higher,", "B changes"),
            case("It goes", outline("held"), lower, "its room stays,", "so does B"),
            case("It is back", badge(), lower, "nothing moves"),
            case("Another mode", None, better, "the room is", "let go"),
            gap=14,
        ),
    )


def adds_no_line():
    def part(letter, w):
        return Box(letter, READING, center=True, w=w)

    def extra():
        return Box("extra", STATS, center=True, w=52)

    def case(title, w, lines, *why):
        return col(caption(title), col(window(col(*lines, gap=4), w=w, h=50)), *(note(text) for text in why), gap=4, w=max(w, 166))

    a, b, c = part("A", 50), part("B", 44), part("C", 56)
    write(
        "adds-no-line",
        "Something shown only where it adds no line",
        "In a wide place the extra stands on the one line with A, B and C. In a narrower one it is left out, as it "
        "would need a second line. In one narrower still C is on a second line anyway, and the extra has room "
        "beside it.",
        row(
            case("Wide", 230, [row(a, b, c, extra())], "the line has room for it"),
            case("Narrower", 184, [row(a, b, c)], "it would add a line"),
            case("Narrower still", 128, [row(a, b), row(c, extra())], "there is a second line", "anyway, with room on it"),
            gap=24,
        ),
    )


def node_kinds():
    wide, narrow = 268, 150

    def in_places(a, b, h, h_narrow=None):
        # In a column each keeps its height, whatever the other's is.
        return [col(window(a, w=wide, h=h)), col(window(b, w=narrow, h=h_narrow or h))]

    def a_row():
        return row(chip("A", READING), Box("grows", GRAPH, center=True, grow=1), chip("B", READING))

    def part(letter, w):
        return Box(letter, READING, center=True, w=w)

    def parts(*which):
        widths = {"A": 40, "B": 30, "C": 52, "D": 44, "E": 36}
        return row(*(part(letter, widths[letter]) for letter in which))

    def entries(rows):
        # Down each column, then across.
        cells = [row(chip(letter, READING), figure_bar(38), gap=3) for letter in "ABCDEF"]
        return grid([cells[line::rows] for line in range(rows)], gap=(16, 4))

    def a_table():
        lines = [[chip("A", STATS), figure_bar(28), figure_bar(44)], [chip("B", STATS), figure_bar(28), figure_bar(44)]]
        return row(grid(lines, gap=(8, 4)), space(grow=1))

    def words(text, colour, **size):
        return big(text, 56, colour, h=48, **size)

    kinds = [
        ("row", "beside each other", in_places(a_row(), a_row(), 28)),
        ("wrap", "on as many lines as it takes", in_places(parts(*"ABCDE"), col(parts(*"ABC"), parts(*"DE"), gap=4), 28, 50)),
        ("flow", "aligned, in as few rows as fit", in_places(entries(2), entries(3), 50, 72)),
        ("table", "as wide as what is in it", in_places(a_table(), a_table(), 50)),
        (
            "fill",
            "text as large as it can be",
            in_places(
                row(words("ABCD", READING, w=146), words("EFG", STATS, w=108)),
                col(words("ABCD", READING), words("EFG", STATS, w=108), gap=4),
                58,
                110,
            ),
        ),
    ]
    write(
        "node-kinds",
        "What a node does in a wide and in a narrow place",
        "A row keeps its parts beside each other, and one of them grows. A wrap breaks into more lines. A flow "
        "has its entries in fewer columns, which stay aligned. A table stays as wide as its cells. A fill takes "
        "the arrangement in which its text is the largest.",
        grid(
            [[space(), caption("A wide place"), caption("A narrow one")]]
            + [[col(caption(name), note(says), gap=0), *drawn] for name, says, drawn in kinds],
            gap=(20, 12),
        ),
    )


if __name__ == "__main__":
    layout_by_width()
    big_meter_forms()
    statistics_shapes()
    graph_axes()
    graph_toolbar()
    reading_controls()
    layout_passes()
    form_band()
    held_room()
    choices_by_rank()
    adds_no_line()
    node_kinds()
