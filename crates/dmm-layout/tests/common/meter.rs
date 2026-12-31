//! dmm-gui's main window, roughly, said in the engine's words.
#![allow(
    dead_code,
    clippy::unwrap_used,
    reason = "shared by tests that each use a part of it"
)]

use dmm_layout::*;

/// The prototype's leaves: text with rough widths, buttons, and surfaces.
#[derive(Clone, Debug, PartialEq)]
pub enum Leaf {
    Text {
        text: String,
        size: Len,
        mono: bool,
        tone: Tone,
        cut: bool,
    },
    Button {
        text: String,
        size: Len,
    },
    Rule {
        down: bool,
    },
    /// Drawn by its own code in whatever rect it gets.
    Surface {
        name: &'static str,
    },
    /// A block of text lines folded to the width.
    Prose {
        chars: usize,
    },
    Space(f32),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    Plain,
    Weak,
    Accent,
    Error,
}

pub struct Rough;
impl Host<Leaf> for Rough {
    fn measure(&mut self, leaf: &Leaf) -> Measure {
        let none = Size { w: 0.0, h: 0.0 };
        match leaf {
            Leaf::Text {
                text,
                size,
                mono,
                cut,
                ..
            } => {
                let one = if *mono { 0.6 } else { 0.52 };
                Measure {
                    text: *size,
                    width: text.chars().count() as f32 * one,
                    line: 1.25,
                    ascent: 0.95,
                    pad: none,
                    high: 0.0,
                    least: cut.then_some(20.0),
                    folds: false,
                }
            }
            Leaf::Button { text, size } => Measure {
                text: *size,
                width: text.chars().count() as f32 * 0.52,
                line: 1.35,
                ascent: 0.95,
                pad: Size { w: 8.0, h: 3.0 },
                high: 0.0,
                least: None,
                folds: false,
            },
            Leaf::Rule { down: true } => Measure::fixed(6.0, 6.0),
            Leaf::Rule { .. } => Measure::fixed(0.0, 6.0),
            Leaf::Surface { .. } => Measure::fixed(0.0, 0.0),
            Leaf::Prose { chars } => Measure {
                text: pt(12.0),
                width: *chars as f32 * 0.54,
                line: 1.3,
                ascent: 1.0,
                pad: none,
                high: 0.0,
                least: Some(60.0),
                folds: true,
            },
            Leaf::Space(h) => Measure::fixed(0.0, *h),
        }
    }
    fn folded(&mut self, leaf: &Leaf, text: f32, width: f32) -> f32 {
        let Leaf::Prose { chars } = leaf else {
            return 0.0;
        };
        (*chars as f32 * 0.54 * text / width.max(1.0)).ceil() * 16.0
    }
}

type N = Node<Leaf>;

/// The reading's own size, and the text beside it, as shares of it.
const VALUE: Len = em(1.0, 11.0);
const MODE: Len = em(0.4, 11.0);
const SMALL: f32 = 11.0;

/// What gives way last comes first.
#[repr(u8)]
#[derive(Clone, Copy)]
enum Rank {
    ModeLine,
    ReadingLine,
    SubValues,
    Reading,
    Statistics,
    Specs,
    Presets,
    Link,
}

fn text(text: impl Into<String>, size: Len, tone: Tone) -> N {
    leaf(Leaf::Text {
        text: text.into(),
        size,
        mono: false,
        tone,
        cut: false,
    })
}
fn mono(text: impl Into<String>, size: Len, tone: Tone) -> N {
    leaf(Leaf::Text {
        text: text.into(),
        size,
        mono: true,
        tone,
        cut: false,
    })
}
fn button(text: &str, size: Len) -> N {
    leaf(Leaf::Button {
        text: text.into(),
        size,
    })
}
fn rule() -> N {
    leaf(Leaf::Rule { down: false })
}
fn vrule() -> N {
    leaf(Leaf::Rule { down: true })
}
fn surface(name: &'static str) -> N {
    leaf(Leaf::Surface { name })
}

#[derive(Clone, Debug)]
pub struct Aux {
    pub name: String,
    pub value: String,
    pub unit: String,
    pub time: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Reading {
    pub meter: &'static str,
    pub value: String,
    pub unit: String,
    pub mode: String,
    pub range: String,
    pub badges: Vec<String>,
    pub aux: Vec<Aux>,
    /// The user's own pins, or the first ones.
    pub pins: Vec<bool>,
    pub unfolded: bool,
    pub notice: bool,
}

impl Reading {
    fn epoch(&self) -> (&'static str, String, usize) {
        (self.meter, self.mode.clone(), self.aux.len())
    }
    fn value(&self) -> N {
        let digits = mono(format!("{:>7}", self.value), VALUE, Tone::Plain).hold("digits");
        let unit = mono(&*self.unit, VALUE, Tone::Plain).hold("unit");
        row(vec![digits.into(), unit.into()])
            .gap(pt(2.0))
            .align(Align::Baseline)
    }
    fn mode_parts(&self) -> Vec<N> {
        let mut parts = vec![
            text(&*self.mode, MODE, Tone::Weak).hold("mode"),
            text(&*self.range, MODE, Tone::Weak).hold("range"),
        ];
        parts.extend(self.badges.iter().map(|b| text(&**b, MODE, Tone::Accent)));
        parts
    }
    /// The mode line under a value: on one row, smaller if need be, else
    /// folded. Over sub-values it keeps its room.
    fn mode_under(&self) -> N {
        let one = row(self.mode_parts().into_iter().map(Into::into).collect()).gap(em(0.2, 2.0));
        let folded = wrap(self.mode_parts()).gap(em(0.2, 2.0));
        let (one, folded) = if self.aux.is_empty() {
            (one, folded)
        } else {
            (one.hold("mode row"), folded.hold("mode rows"))
        };
        choice(
            "mode line",
            vec![
                form("one row", fit_width(pt(SMALL / 0.4), em(1.0, 0.0), one)),
                form("folded", sized_text(pt(SMALL / 0.4), folded)),
            ],
        )
        .rank(Rank::ModeLine as u8)
    }
    fn mode_beside(&self) -> N {
        row(self.mode_parts().into_iter().map(Into::into).collect())
            .gap(em(0.12, 2.0))
            .hold("mode beside")
    }
    fn rows(&self, all: bool) -> N {
        let rows = self
            .aux
            .iter()
            .zip(&self.pins)
            .filter(|(_, p)| all || **p)
            .map(|(a, _)| {
                let mut name = vec![
                    leaf(Leaf::Text {
                        text: a.name.clone(),
                        size: MODE,
                        mono: false,
                        tone: Tone::Weak,
                        cut: true,
                    })
                    .into(),
                ];
                if let Some(t) = &a.time {
                    name.push(
                        text(&**t, em(0.32, SMALL), Tone::Weak)
                            .hold(("time", &a.name))
                            .into(),
                    );
                }
                vec![
                    row(name).gap(em(0.12, 0.0)).align(Align::Baseline),
                    mono(format!("{:>7}", a.value), MODE, Tone::Plain).hold(("aux", &a.name)),
                    mono(&*a.unit, MODE, Tone::Plain).hold(("aux unit", &a.name)),
                ]
            });
        flow(rows.collect())
            .gaps(&[em(0.14, 0.0), pt(2.0)], em(0.4, SMALL))
            .line_gap(pt(2.0))
    }
    fn fold_line(&self) -> N {
        let more = self.pins.iter().filter(|p| !**p).count();
        let label = if self.unfolded {
            "^ Fewer".into()
        } else {
            format!("v {more} more")
        };
        row(vec![
            text(label, em(0.34, SMALL), Tone::Accent).into(),
            text("+ Choose pinned...", em(0.34, SMALL), Tone::Weak).into(),
        ])
        .gap(pt(14.0))
    }
    /// The sub-values in the ways they can be shown, best first.
    fn aux(&self) -> N {
        if self.aux.is_empty() {
            return nothing();
        }
        let under = |rows: N| column(vec![rows.into(), self.fold_line().into()]).gap(pt(3.0));
        let folded = || under(self.rows(false));
        let mut forms = vec![form("all", self.rows(true))];
        if self.pins.contains(&false) {
            // Unfolded by hand it counts as folded: it costs no other its
            // form, the column scrolls.
            forms.push(form(
                "folded",
                if self.unfolded {
                    under(self.rows(true)).weighed_as(folded())
                } else {
                    folded()
                },
            ));
        }
        choice("sub-values", forms).rank(Rank::SubValues as u8)
    }
    fn line(&self) -> N {
        row(vec![
            self.value().into(),
            vrule().into(),
            self.mode_beside().into(),
        ])
        .gap(pt(4.0))
    }

    /// The reading in a column.
    pub fn panel(&self, pct: f32) -> N {
        let under = column(vec![
            fit_width(pt(SMALL), em(1.0, 0.0), self.value()).into(),
            self.mode_under().into(),
        ])
        .gap(pt(3.0));
        let head = choice(
            "reading line",
            vec![form("beside", self.line()), form("under", under)],
        )
        .rank(Rank::ReadingLine as u8);
        let sized = |size: f32, head: N| {
            sized_text(
                pt(size),
                column(vec![head.into(), self.aux().into()]).gap(pt(3.0)),
            )
        };
        let mut forms = vec![form("full", sized(36.0 * pct, head))];
        if pct <= 1.0 {
            forms.push(form("short", sized(28.0, self.line())));
        }
        let notes = if self.notice {
            leaf(Leaf::Prose { chars: 300 }).weighed_as(nothing())
        } else {
            nothing()
        };
        column(vec![
            choice("reading", forms).rank(Rank::Reading as u8).into(),
            controls(pt(12.0), true).into(),
            notes.into(),
        ])
        .gap(pt(3.0))
        .epoch(self.epoch())
    }

    /// The reading filling the window.
    pub fn big(&self, minimal: bool) -> N {
        // `aux` in each way it can stand by the value, and the toggle over it
        // all or beside it, whichever leaves the text larger.
        let arranged = |name: &str, least: f32, most: f32, aux: &dyn Fn() -> Item<Leaf>| {
            let below = || {
                if minimal {
                    nothing()
                } else {
                    controls(em(1.0 / 3.0, SMALL), false)
                }
            };
            let whole = |items: Vec<Item<Leaf>>| {
                let mut all: Vec<Item<Leaf>> = vec![nothing().grow(1.0)];
                all.extend(items);
                all.push(nothing().grow(1.0));
                column(all).gap(pt(3.0)).align(Align::Center)
            };
            let beside = || {
                row(vec![
                    self.value().into(),
                    vrule().into(),
                    column(vec![aux()]).into(),
                    vrule().into(),
                    self.mode_beside().into(),
                ])
                .gap(em(0.12, 2.0))
            };
            let mut forms = Vec::new();
            for (key, over) in [
                (["line, over", "folded, over", "beside, over"], true),
                (["line", "folded", "beside"], false),
            ] {
                let toggled = |n: N| {
                    let toggle = button("[+]", pt(14.0));
                    if over {
                        column(vec![
                            row(vec![nothing().grow(1.0), toggle.into()]).into(),
                            n.grow(1.0),
                        ])
                    } else {
                        row(vec![n.grow(1.0), column(vec![toggle.into()]).into()])
                            .align(Align::Fill)
                    }
                };
                forms.push(form(
                    key[0],
                    toggled(whole(vec![self.line().into(), aux(), below().into()])),
                ));
                let mode = wrap(self.mode_parts())
                    .gap(em(0.2, 2.0))
                    .hold("big mode rows");
                forms.push(form(
                    key[1],
                    toggled(whole(vec![
                        self.value().into(),
                        mode.into(),
                        aux(),
                        below().into(),
                    ])),
                ));
                if !self.aux.is_empty() {
                    forms.push(form(
                        key[2],
                        toggled(whole(vec![beside().into(), below().into()])),
                    ));
                }
            }
            fill(name, least, most, forms)
        };
        let pinned = || match (self.aux.is_empty(), self.pins.contains(&false)) {
            (true, _) => nothing(),
            (_, false) => self.rows(true),
            _ => column(vec![self.rows(false).into(), self.fold_line().into()]).gap(pt(3.0)),
        };
        let floor = SMALL / 0.4;
        let mut forms = Vec::new();
        if self.pins.contains(&false) {
            forms.push(form(
                "all",
                arranged("big all", 45.0, 2000.0, &|| self.rows(true).into()),
            ));
        }
        if self.aux.len() > 1 {
            forms.push(form(
                "whole",
                arranged("big whole", floor, 2000.0, &|| pinned().into()),
            ));
            forms.push(form(
                "scrolled",
                arranged("big scrolled", 12.0, floor, &|| {
                    scroll("pinned", 14.0, 1, pinned()).into()
                }),
            ));
        } else {
            forms.push(form(
                "whole",
                arranged("big whole", 12.0, 2000.0, &|| pinned().into()),
            ));
        }
        choice("big", forms).epoch(self.epoch())
    }
}

fn controls(size: Len, joined: bool) -> N {
    let mut items: Vec<(Option<N>, N)> = ["HOLD", "REL", "RANGE", "MIN/MAX", "SELECT", "LIGHT"]
        .iter()
        .map(|b| (None, button(b, size)))
        .collect();
    let mut own = vec![button("Scale", size).into(), button("Alarm", size).into()];
    if joined {
        own.push(nothing().grow(1.0));
        own.push(button("[+]", pt(14.0)).into());
    }
    items.push((Some(vrule()), row(own).gap(pt(3.0))));
    let w = wrap_led(items).gap(pt(3.0)).line_gap(pt(3.0));
    if joined { w.last_fills() } else { w }
}

/// A window this wide has two columns.
pub const COLUMNS_FROM: f32 = 700.0;

pub struct Window {
    pub reading: Reading,
    pub pct: f32,
    pub recording: f32,
    pub side: f32,
}

fn stats() -> N {
    let cell = || mono("  12.345 mV", pt(12.0), Tone::Plain);
    let table = |rows: usize, cols: usize| {
        let all = (0..rows).map(|r| {
            let mut row = vec![text(
                ["Min", "Max", "Mean", "Integral"][r % 4],
                pt(12.0),
                Tone::Weak,
            )];
            row.extend((0..cols).map(|_| cell()));
            row
        });
        let table = flow(all.collect())
            .gaps(&vec![pt(12.0); cols], pt(0.0))
            .line_gap(pt(3.0));
        column(vec![
            text("Statistics", pt(12.0), Tone::Weak).into(),
            table.into(),
        ])
        .gap(pt(3.0))
    };
    let line = |n: &str| {
        let mut v = vec![text(n, pt(12.0), Tone::Weak)];
        v.extend(
            ["Min", "Max", "Mean", "Integral"]
                .iter()
                .map(|c| mono(format!("{c}: 12.345 mV"), pt(12.0), Tone::Plain)),
        );
        wrap(v).gap(pt(10.0)).line_gap(pt(2.0)).into()
    };
    let strip = column(vec![line("Session"), line("Visible")]).gap(pt(3.0));
    choice(
        "stats",
        vec![
            form("wide", table(2, 4)),
            form("tall", table(4, 2)),
            form("one", table(8, 1)),
            form("strip", strip),
        ],
    )
    .rank(Rank::Statistics as u8)
}

fn specs(beside_graph: bool) -> N {
    let line = leaf(Leaf::Prose { chars: 70 });
    if beside_graph {
        return line;
    }
    let full = column(vec![
        rule().into(),
        text("Specifications", pt(12.0), Tone::Weak).into(),
        leaf(Leaf::Prose { chars: 160 }).into(),
        leaf(Leaf::Space(30.0)).into(),
    ]);
    choice("specs", vec![form("full", full), form("line", line)]).rank(Rank::Specs as u8)
}

fn graph() -> N {
    let chips = |n: usize| {
        (0..n)
            .map(|_| button("30 s", pt(12.0)).into())
            .collect::<Vec<_>>()
    };
    let rest = || {
        vec![
            button("Live", pt(12.0)),
            button("Clear", pt(12.0)),
            button("Auto Y", pt(12.0)),
        ]
    };
    let mut one: Vec<Item<Leaf>> = chips(6);
    one.extend(rest().into_iter().map(Into::into));
    let mut two = vec![button("Window: 30 s v", pt(12.0))];
    two.extend(rest());
    let bar = choice(
        "presets",
        vec![
            form("buttons", row(one).gap(pt(3.0))),
            form("menu", wrap(two).gap(pt(3.0)).line_gap(pt(3.0))),
        ],
    )
    .rank(Rank::Presets as u8);
    column(vec![
        bar.into(),
        surface("plot").grow(1.0).least(120.0),
        surface("minimap").sized(40.0, 20.0),
    ])
    .gap(pt(3.0))
}

impl Window {
    fn recording(&self) -> N {
        column(vec![
            wrap(vec![
                button("Record", pt(12.0)),
                button("Export", pt(12.0)),
                text("1234 samples", pt(12.0), Tone::Weak),
            ])
            .gap(pt(4.0))
            .into(),
            surface("log").grow(1.0).least(40.0),
        ])
        .gap(pt(3.0))
    }
    pub fn tree(&self, width: f32) -> N {
        let page =
            |name: &'static str, items: Vec<Item<Leaf>>| page(name, column(items).gap(pt(3.0)));
        let bar = wrap(vec![
            row(vec![
                button("Connect", pt(13.0)).into(),
                button("Pause", pt(13.0)).into(),
            ])
            .gap(pt(3.0)),
            choice(
                "status",
                vec![
                    form(
                        "link",
                        text("Connected: UT61E+ (USB cable)", pt(13.0), Tone::Plain),
                    ),
                    form("name", text("Connected: UT61E+", pt(13.0), Tone::Plain)),
                ],
            )
            .rank(Rank::Link as u8)
            .adds_no_line(),
            row(vec![
                nothing().grow(1.0),
                button("v0.12", pt(13.0)).into(),
                button("?", pt(13.0)).into(),
                button("Settings", pt(13.0)).into(),
            ])
            .gap(pt(3.0)),
        ])
        .gap(pt(12.0))
        .line_gap(pt(3.0))
        .last_fills();
        let graph = || graph().grow(1.0).least(240.0).comfort(320.0);
        let rec = || self.recording().sized(self.recording, 80.0);
        let reading = self.reading.panel(self.pct);
        let body = if width >= COLUMNS_FROM {
            let side = page(
                "side",
                vec![reading.into(), specs(false).into(), stats().into()],
            );
            let main = page("main", vec![graph(), rule().into(), rec()]);
            row(vec![
                side.sized(self.side, 220.0),
                main.grow(1.0).least(300.0),
            ])
            .align(Align::Fill)
        } else {
            page(
                "page",
                vec![
                    reading.into(),
                    specs(true).into(),
                    stats().into(),
                    rule().into(),
                    graph(),
                    rule().into(),
                    rec(),
                ],
            )
        };
        column(vec![bar.into(), body.grow(1.0).least(100.0)]).gap(pt(4.0))
    }
}

pub fn power(n: usize) -> Reading {
    let names = [
        "Voltage",
        "Current",
        "Frequency",
        "Apparent",
        "Reactive",
        "PF",
        "Phase",
        "Peak V",
        "Peak I",
        "Crest V",
        "Crest I",
        "THD V",
        "THD I",
        "Energy",
        "DC power",
    ];
    let units = [
        "V", "A", "Hz", "VA", "var", "", "°", "V", "A", "", "", "%", "%", "Wh", "W",
    ];
    Reading {
        meter: "opendm40",
        value: "123.45".into(),
        unit: "W".into(),
        mode: "AC+DC Power".into(),
        range: "2200W".into(),
        badges: vec!["AUTO".into()],
        aux: (0..n)
            .map(|i| Aux {
                name: names[i % 15].into(),
                value: format!("{}.{:02}", 10 + i * 7, i),
                unit: units[i % 15].into(),
                time: (i == 13).then(|| "48m 37s".into()),
            })
            .collect(),
        pins: (0..n).map(|i| n <= 5 || i < 4).collect(),
        unfolded: false,
        notice: false,
    }
}
