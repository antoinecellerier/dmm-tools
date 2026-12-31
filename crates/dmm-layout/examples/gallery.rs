//! The meter's window at many sizes, as a page of drawings:
//! `cargo run --example gallery window|big|minimal 1,5,15 > page.html`.
#![allow(clippy::unwrap_used, reason = "a test's helpers may panic")]
#[path = "../tests/common/meter.rs"]
mod meter;
use dmm_layout::*;
use meter::*;

pub fn svg(l: &Layout<Leaf>, w: f32, h: f32, at: usize) -> String {
    let mut o = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}' viewBox='0 0 {w} {h}'><rect width='{w}' height='{h}' fill='#1b1b1b'/>"
    );
    let mut views = 0;
    let mut open = vec![];
    for e in &l.events {
        let (leaf, r, scale) = match e {
            Event::Leaf { leaf, rect, scale } => (*leaf, *rect, *scale),
            Event::Scroll {
                rect: v, height, ..
            } => {
                views += 1;
                let i = format!("c{at}-{views}");
                o += &format!(
                    "<clipPath id='{i}'><rect x='{}' y='{}' width='{}' height='{}'/></clipPath>",
                    v.x, v.y, v.w, v.h
                );
                if *height > v.h + 0.05 {
                    o += &format!(
                        "<rect x='{}' y='{}' width='4' height='{}' fill='#888'/>",
                        v.right() - 5.0,
                        v.y,
                        v.h * v.h / height
                    );
                }
                open.push(i);
                continue;
            }
            Event::EndScroll => {
                open.pop();
                continue;
            }
            _ => continue,
        };
        let clip = open
            .last()
            .map(|v| format!(" clip-path='url(#{v})'"))
            .unwrap_or_default();
        let esc = |t: &str| {
            t.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace(' ', "&#160;")
        };
        o += &match leaf {
            Leaf::Text {
                text,
                size,
                mono,
                tone,
                ..
            } => {
                let s = size.at(scale);
                let (f, k) = if *mono {
                    ("monospace", 0.6)
                } else {
                    ("sans-serif", 0.52)
                };
                let c = match tone {
                    Tone::Plain => "#eee",
                    Tone::Weak => "#999",
                    Tone::Accent => "#6cf",
                    Tone::Error => "#f66",
                };
                let len = (text.chars().count() as f32 * s * k).min(r.w);
                format!(
                    "<text{clip} x='{}' y='{}' font-family='{f}' font-size='{s}' fill='{c}' textLength='{len}' lengthAdjust='spacingAndGlyphs'>{}</text>",
                    r.x,
                    r.y + 0.95 * s,
                    esc(text)
                )
            }
            Leaf::Button { text, size } => {
                let s = size.at(scale);
                format!(
                    "<g{clip}><rect x='{}' y='{}' width='{}' height='{}' rx='2' fill='#3a3a3a'/><text x='{}' y='{}' font-family='sans-serif' font-size='{s}' fill='#ddd' textLength='{}' lengthAdjust='spacingAndGlyphs'>{}</text></g>",
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    r.x + 4.0,
                    r.y + r.h / 2.0 + 0.35 * s,
                    (r.w - 8.0).max(1.0),
                    esc(text)
                )
            }
            Leaf::Rule { down } => {
                if *down {
                    format!(
                        "<line{clip} x1='{0}' x2='{0}' y1='{1}' y2='{2}' stroke='#555'/>",
                        r.x + 3.0,
                        r.y,
                        r.bottom()
                    )
                } else {
                    format!(
                        "<line{clip} x1='{0}' x2='{1}' y1='{2}' y2='{2}' stroke='#555'/>",
                        r.x,
                        r.right(),
                        r.y + r.h / 2.0
                    )
                }
            }
            Leaf::Surface { name } => format!(
                "<g{clip}><rect x='{}' y='{}' width='{}' height='{}' fill='#223' stroke='#446'/><text x='{}' y='{}' font-size='11' fill='#88a'>{name} {}x{}</text></g>",
                r.x,
                r.y,
                r.w,
                r.h,
                r.x + 4.0,
                r.y + 13.0,
                r.w.round(),
                r.h.round()
            ),
            Leaf::Prose { .. } => format!(
                "<rect{clip} x='{}' y='{}' width='{}' height='{}' fill='#2c2c24' stroke='#553'/>",
                r.x, r.y, r.w, r.h
            ),
            Leaf::Space(_) => String::new(),
        };
    }
    o + "</svg>"
}

fn main() {
    let mut html = String::from(
        "<body style='background:#444;color:#eee;font:12px sans-serif'><div style='display:flex;flex-wrap:wrap;gap:12px;align-items:flex-start'>",
    );
    let mut count = 0;
    let mut show = |name: String, w: f32, h: f32, tree: Node<Leaf>| {
        count += 1;
        let mut kept = Kept::default();
        let l = solve(
            &tree,
            Rect {
                x: 8.0,
                y: 8.0,
                w: w - 16.0,
                h: h - 16.0,
            },
            14.0,
            &mut Rough,
            &mut kept,
        );
        let info: Vec<String> = [
            "reading",
            "sub-values",
            "stats",
            "specs",
            "big",
            "presets",
            "reading line",
            "mode line",
            "big all",
            "big whole",
            "big scrolled",
        ]
        .iter()
        .filter_map(|n| l.form(n).map(|f| format!("{n}: {f}")))
        .collect();
        html.push_str(&format!(
            "<div><div>{name} {w}x{h} {}</div>{}</div>",
            info.join(" "),
            svg(&l, w, h, count)
        ));
    };
    let which = std::env::args().nth(1).unwrap_or("window".into());
    let only: Vec<usize> = std::env::args()
        .nth(2)
        .map(|a| a.split(',').map(|n| n.parse().unwrap()).collect())
        .unwrap_or(vec![0, 1, 5, 15]);
    for n in only {
        if which == "window" {
            for (w, h) in [
                (400.0, 780.0),
                (462.0, 860.0),
                (780.0, 360.0),
                (900.0, 600.0),
                (1280.0, 800.0),
            ] {
                let win = Window {
                    reading: power(n),
                    pct: 1.0,
                    recording: 160.0,
                    side: 300.0,
                };
                show(format!("n{n}"), w, h, win.tree(w));
            }
        } else {
            for (w, h) in [
                (1280.0, 800.0),
                (900.0, 300.0),
                (480.0, 364.0),
                (400.0, 780.0),
                (320.0, 200.0),
                (240.0, 180.0),
                (700.0, 90.0),
            ] {
                show(format!("n{n}"), w, h, power(n).big(which == "minimal"));
            }
        }
    }
    println!("{html}</div></body>");
}
