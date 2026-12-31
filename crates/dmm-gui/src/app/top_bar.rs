//! The top bar: the meter and its connection's buttons, the status landmark,
//! and the version, help and settings at the end, on as many rows as they
//! take.

use std::mem::discriminant;

use dmm_shared::tr;
use eframe::egui::{self, Ui, accesskit::Role};

use super::appearance::frame_panel;
use super::commands::Command;
use super::shortcuts::Shortcut;
use super::status::{Sign, Status, badge_text};
use super::update_check::Tag;
use super::{App, ConnectionState};
use crate::a11y::{set_accessible_label, set_role};
use crate::layout::{
    AsNode as _, Button, Custom, Cx, Link, Node, button, choice, column, custom, filler, form,
    forms, landmark, least, link, parts, row, said, show_across, wrap,
};

impl App {
    /// The top bar: the meter and its connection's buttons, the status, and
    /// the version, help and settings at the end, on as many rows as they
    /// take.
    pub(super) fn show_top_bar(&mut self, ui: &mut Ui) {
        let cx = &self.cx(ui);
        let (meter, status, end) = (self.bar_meter(cx), self.bar_status(cx), self.bar_end(cx));
        // The window is never made too narrow for this: the parts in their
        // shortest, with the status beside the buttons.
        let narrowest = column![
            row![meter.clone(), status.clone()].gap(cx.gap()),
            end.clone(),
        ];
        let bar = wrap![meter, status, end]
            .gap(cx.gap())
            .line_gap(cx.line_gap())
            .last_fills()
            // The panels have what height it leaves: it folds once by an edge.
            .hold("top bar")
            .epoch((self.bar_meter_name(), discriminant(&self.connection.state)))
            .inside(landmark("top bar", Role::Toolbar));

        let narrowest = least(ui, "top bar", &narrowest, 0.0).w;
        self.bar.min_width = narrowest + side_margins(ui.style());
        show_across(self, ui, "top bar", &bar);
    }

    /// The meter's name and the buttons for its connection's state.
    fn bar_meter(&self, cx: &Cx) -> Node {
        let connection = self.command(cx, Command::Connection);
        let buttons = match self.connection.state {
            ConnectionState::Disconnected | ConnectionState::Connecting => parts![connection],
            ConnectionState::Connected => parts![
                connection,
                self.command(cx, Command::Pause),
                self.command(cx, Command::Clear),
            ],
            // The retries never end by themselves: Disconnect is the way out.
            ConnectionState::Reconnecting => parts![self.retries(cx), connection],
        };
        let name = cx.text(self.bar_meter_name()).strong();
        row![name, cx.rule(), buttons].gap(cx.gap())
    }

    /// The count of retries, in the place of a button.
    fn retries(&self, cx: &Cx) -> Button {
        let count = cx.on_button(self.reconnecting_label());
        let count = count.hover(self.reconnecting_hover());
        button("reconnecting", count, |_, _| ()).enabled(false)
    }

    /// The status: its dot, its words and the meter's stability badge.
    fn bar_status(&self, cx: &Cx) -> Node {
        let Status {
            sign,
            tone,
            plain,
            named,
        } = self.status(cx.l10n);
        let hover = self.status_hover(cx.l10n);
        let words = |words: String| cx.small(words).hover(hover.clone());
        let forms = forms![
            named.map(|named| form("named", words(named))),
            form("plain", words(plain)),
        ];
        let sign = StatusSign {
            sign,
            color: tone.color(&cx.tc),
            hover: hover.clone(),
            said: (sign == Sign::Paused).then(|| tr!(cx.l10n, "top-bar-paused").into_owned()),
        };
        row![
            sign.show(cx.control()),
            // The link is nothing the user has to act on, and the hover says
            // it either way: named only where that costs no row.
            choice("status", forms).adds_no_line(),
            self.badge(cx),
        ]
        .gap(cx.gap())
        .inside(landmark("status", Role::Status))
    }

    /// The stability of a protocol that is not yet verified.
    fn badge(&self, cx: &Cx) -> Option<Link> {
        let (model, stability, url) = self.stability_badge(cx.l10n)?;
        let warning = cx.l10n.help().stability_warning(&model, stability);
        let badge = cx.small(badge_text(cx.l10n, stability)).strong();
        let badge = badge.color(cx.tc.status_warning()).hover(tr!(
            cx.l10n,
            "top-bar-badge-hover",
            warning = warning
        ));
        Some(link("stability badge", badge, url))
    }

    /// The end of the bar: the version, the update notice, the project's
    /// link, the shortcuts and Settings. The notice is said in full, shorter,
    /// or, where even that is wider than the window, by the version's hover.
    fn bar_end(&self, cx: &Cx) -> Node {
        let end = |notice| self.bar_end_with(cx, notice);
        let Some(tag) = self.update_check.notice(self.settings.check_for_updates) else {
            return end(Notice::None);
        };
        choice(
            "update notice",
            forms![
                form("full", end(Notice::Link(tag, tag.label(cx.l10n)))),
                form("short", end(Notice::Link(tag, tag.short_label(cx.l10n)))),
                form("none", end(Notice::OnVersion(tag))),
            ],
        )
    }

    fn bar_end_with(&self, cx: &Cx, notice: Notice) -> Node {
        let (link, on_version) = match notice {
            Notice::None => (None, None),
            Notice::Link(tag, words) => (Some(update_link(cx, tag, words)), None),
            Notice::OnVersion(tag) => (None, Some(tag)),
        };
        let project = said!(cx, "top-bar-project-link").label(cx.l10n.help().project_link());
        row![
            filler(),
            self.version(cx, on_version),
            link,
            cx.link(project, dmm_shared::help::PROJECT_URL),
            self.help_button(cx),
            self.settings_button(cx),
        ]
        .gap(cx.gap())
    }

    /// The version, which opens What's New and tells of `update` where the bar
    /// has no room to. A button, not a label: a screen reader reads a label's
    /// own text, whatever name it is given.
    fn version(&self, cx: &Cx, update: Option<&Tag>) -> Button {
        let said = match update {
            None => said!(cx, "top-bar-version"),
            Some(tag) => said!(cx, "top-bar-version-update", version = tag.name()),
        };
        cx.button(said.label(crate::version_label()))
            .named("version")
            .style(cx.note_style())
            .quiet()
            .does_with(|app, version| {
                if app.whats_new.open {
                    app.whats_new.open = false;
                } else {
                    app.whats_new.opener = Some(version.id);
                    app.open_whats_new();
                }
            })
    }

    fn help_button(&self, cx: &Cx) -> Button {
        let (first, other) = self.keymap.help_keys(cx.ui.ctx(), cx.l10n);
        let keys = if other.is_empty() {
            first
        } else {
            format!("{first} / {other}")
        };
        cx.glyph(said!(cx, "top-bar-shortcuts").label("?").keys(&keys))
            .does_with(|app, help| {
                let help_state = &mut app.shortcut_help;
                help_state.open = !help_state.open;
                if help_state.open {
                    help_state.opener = Some(help.id);
                    help_state.focus_pending = true;
                }
            })
    }

    fn settings_button(&self, cx: &Cx) -> Button {
        let keys = self
            .keymap
            .keys(Shortcut::ToggleSettings, cx.ui.ctx(), cx.l10n);
        cx.glyph(said!(cx, "top-bar-settings").label("\u{2699}").keys(&keys))
            .expanded(self.settings_open)
            .does_with(|app, gear| app.toggle_settings(&gear.ctx, Some(gear.id)))
            .each_frame(|app, gear| app.settings_focus.gear = Some(gear.id))
    }
}

/// Where the bar tells of a newer release.
enum Notice<'a> {
    None,
    /// In a link that says these words.
    Link(&'a Tag, String),
    OnVersion(&'a Tag),
}

fn update_link(cx: &Cx, tag: &Tag, words: String) -> Link {
    let said = said!(cx, "top-bar-update", version = tag.name()).label(words);
    cx.link(said, tag.url()).style(cx.small_style())
}

/// What the bar keeps between frames.
#[derive(Default)]
pub(super) struct Bar {
    /// The narrowest the window may be made for the bar.
    min_width: f32,
    /// How high its panel was drawn, with the settings when they are open.
    height: f32,
}

impl Bar {
    /// Keep the `height` its panel is drawn at, and say whether it grew.
    pub(super) fn grew_to(&mut self, height: f32) -> bool {
        height > std::mem::replace(&mut self.height, height)
    }

    /// The narrowest the window may be made for the bar: its first row
    /// without the link, or its end without the update notice where that is
    /// wider, inside the panel's side margins. A size is sent to the window
    /// rounded to whole pixels, and only when it moves by half a point: a
    /// point more has the row still fit.
    pub(super) fn min_width(&self) -> f32 {
        self.min_width + 1.0
    }
}

/// The status's dot: no part of what the keyboard or a screen reader goes to,
/// but it hovers with the text beside it. An imported session has a ring: no
/// meter is on the other end, and a shape says so where a colour alone would
/// not. As high as a control, so that a row of only the status is one a finger
/// can hit the badge in.
struct StatusSign {
    sign: Sign,
    color: egui::Color32,
    hover: String,
    /// What a screen reader says of it, where the words beside it don't.
    said: Option<String>,
}

impl StatusSign {
    fn show(self, high: f32) -> Custom {
        let size = egui::vec2(12.0, high);
        custom("status sign", size, move |_, at| {
            let (rect, sign) = at.ui.allocate_exact_size(size, egui::Sense::hover());
            let (painter, middle) = (at.ui.painter(), rect.center());
            match self.sign {
                Sign::Dot => {
                    painter.circle_filled(middle, 5.0, self.color);
                }
                Sign::Paused => {
                    for side in [-1.0, 1.0] {
                        let bar = middle + egui::vec2(side * 3.0, 0.0);
                        let bar = egui::Rect::from_center_size(bar, egui::vec2(3.0, 10.0));
                        painter.rect_filled(bar, 0.5, self.color);
                    }
                }
                Sign::Imported => {
                    let ring = egui::Stroke::new(1.5, at.ui.visuals().text_color());
                    painter.circle_stroke(middle, 4.5, ring);
                }
            }
            if let Some(said) = &self.said {
                set_role(at.ui, sign.id, Role::Image);
                set_accessible_label(at.ui, sign.id, said);
            }
            if !self.hover.is_empty() {
                sign.on_hover_text(&self.hover);
            }
        })
    }
}

/// The top panel's left and right margins together.
fn side_margins(style: &egui::Style) -> f32 {
    // The fill has no part in the margins.
    let frame = frame_panel(style, egui::Color32::PLACEHOLDER);
    frame.inner_margin.sum().x
}

#[cfg(test)]
mod tests {
    use super::{Sign, badge_text};
    use crate::app::status::{link_status, link_tooltip};
    use crate::app::test_support::{a11y, connected_to, headless_frame, test_app, to_rect};
    use crate::app::update_check::{Tag, UpdateCheck};
    use crate::app::{App, ConnectionState, import::ImportedFrom};
    use dmm_lib::protocol::Stability;
    use dmm_lib::transport::Link;
    use eframe::egui::{Panel, Rect, accesskit::Role, pos2, vec2};

    /// What the bar says in a window `width` wide, each with where it is.
    fn bar(app: &mut App, width: f32) -> Vec<(Role, String, Rect)> {
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        app.bar = super::Bar::default();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 400.0));
        let out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
            Panel::top("top_bar").show(ui, |ui| app.show_top_bar(ui));
        });
        let says = |(_, node): (_, eframe::egui::accesskit::Node)| {
            let role = node.role();
            let text = node.label().or(node.value())?.to_owned();
            let drawn = matches!(role, Role::Label | Role::Button | Role::Link);
            drawn.then(|| (role, text, to_rect(node.bounds().expect("bounds"))))
        };
        a11y(&out).0.into_iter().filter_map(says).collect()
    }

    fn texts(bar: &[(Role, String, Rect)], role: Role) -> Vec<&str> {
        let of_role = bar.iter().filter(|(r, ..)| *r == role);
        of_role.map(|(_, text, _)| text.as_str()).collect()
    }

    /// How many rows the bar has.
    fn rows(bar: &[(Role, String, Rect)]) -> usize {
        let mut ys: Vec<f32> = bar.iter().map(|(_, _, at)| at.center().y).collect();
        ys.sort_by(f32::total_cmp);
        1 + ys.windows(2).filter(|y| y[1] - y[0] > 10.0).count()
    }

    fn on_a_cable() -> App {
        let mut app = connected_to("ut61eplus");
        let meter = app.connection.meter.as_mut().expect("a connected meter");
        meter.name = Some("UT61E+".to_owned());
        meter.link = Some(Link::UsbCable);
        app
    }

    /// The link is named as long as that costs no row, and nothing else goes
    /// with it.
    #[test]
    fn the_link_goes_before_the_bar_takes_another_row() {
        let mut app = on_a_cable();
        let (mut named, mut plain) = (0, 0);
        for width in (300..1000).step_by(10) {
            let with = bar(&mut app, width as f32);
            app.connection.meter.as_mut().expect("a meter").link = None;
            let without = bar(&mut app, width as f32);
            app.connection.meter.as_mut().expect("a meter").link = Some(Link::UsbCable);
            assert_eq!(
                rows(&with),
                rows(&without),
                "{width} pt: a row for the link"
            );
            let labels = texts(&with, Role::Label);
            if labels.contains(&"UT61E+ \u{b7} USB cable") {
                named += 1;
            } else {
                assert!(labels.contains(&"UT61E+"), "{width} pt: {labels:?}");
                plain += 1;
            }
        }
        assert!(named > 0 && plain > 0, "{named} named, {plain} plain");
    }

    /// Pause and Resume move nothing: not the buttons after them, not the
    /// rows, whatever the window's width.
    #[test]
    fn pausing_moves_nothing_in_the_bar() {
        let mut app = on_a_cable();
        for width in (300..1000).step_by(10) {
            let mut places = [false, true].map(|paused| {
                app.connection.paused = paused;
                let bar = bar(&mut app, width as f32);
                let still = ["Disconnect", "Clear", "?"];
                let places = bar.iter().filter(|(_, text, _)| still.contains(&&**text));
                (rows(&bar), places.map(|(.., at)| *at).collect::<Vec<_>>())
            });
            assert!(!places[0].1.is_empty());
            let paused = std::mem::take(&mut places[1]);
            assert_eq!(places[0], paused, "{width} pt");
        }
    }

    /// The button that opens and closes the connection is one widget through
    /// all its states, so that the keyboard's focus stays on it.
    #[test]
    fn the_connection_button_keeps_the_focus() {
        let mut app = on_a_cable();
        let ids = [
            (ConnectionState::Disconnected, "Connect"),
            (ConnectionState::Connecting, "Cancel"),
            (ConnectionState::Connected, "Disconnect"),
            (ConnectionState::Reconnecting, "Disconnect"),
        ]
        .map(|(state, label)| {
            app.connection.state = state;
            let ctx = crate::app::styled_context();
            ctx.enable_accesskit();
            let out = headless_frame(&ctx, None, None, vec![], |ui| {
                Panel::top("top_bar").show(ui, |ui| app.show_top_bar(ui));
            });
            let nodes = a11y(&out).0;
            let node = nodes.iter().find(|(_, n)| n.label() == Some(label));
            node.unwrap_or_else(|| panic!("{label} is drawn")).0
        });
        assert!(ids.iter().all(|id| *id == ids[0]), "{ids:?}");
    }

    /// The update notice is said in full until even a row of its own is too
    /// narrow, then shorter, then by the version button alone.
    #[test]
    fn the_update_notice_shortens_only_on_a_row_of_its_own() {
        let mut app = on_a_cable();
        let tag = Tag::parse("v99.0.0").expect("a release's tag");
        app.update_check = UpdateCheck::new(Some(tag));
        app.settings.check_for_updates = true;
        // A link's name is not what it shows, so its width tells the forms
        // apart.
        let mut seen = Vec::new();
        for width in (120..1200).rev().step_by(5) {
            let bar = bar(&mut app, width as f32);
            let version = texts(&bar, Role::Button)
                .into_iter()
                .any(|name| name.contains("v99.0.0"));
            let link = bar
                .iter()
                .find(|(role, name, _)| *role == Role::Link && name.contains("v99.0.0"));
            assert_eq!(link.is_none(), version, "{width} pt: said once");
            let wide = link.map_or(0.0, |(_, _, at)| at.width()).round() as i32;
            if seen.last() != Some(&wide) {
                seen.push(wide);
            }
            if let Some((_, _, at)) = link {
                assert!(at.right() <= width as f32, "{width} pt: cut at {at:?}");
            }
        }
        assert_eq!(seen.len(), 3, "full, short, hidden: {seen:?}");
        assert!(seen.is_sorted_by(|a, b| a > b) && seen[2] == 0, "{seen:?}");
    }

    /// Each state of the connection has its own buttons and status.
    #[test]
    fn the_bar_says_the_connections_state() {
        let mut app = on_a_cable();
        let mut says = |state| {
            app.connection.state = state;
            let mut bar = bar(&mut app, 1200.0);
            bar.sort_by(|(.., a), (.., b)| a.left().total_cmp(&b.left()));
            let buttons = texts(&bar, Role::Button);
            let end = buttons.iter().position(|b| b.contains("release notes"));
            let own = buttons[..end.expect("the version")].join(", ");
            let status = texts(&bar, Role::Label).last().copied().map(str::to_owned);
            (own, status.expect("a status"))
        };
        let (buttons, status) = says(ConnectionState::Connected);
        assert_eq!(buttons, "Disconnect, \u{23f8} Pause, Clear");
        assert_eq!(status, "UT61E+ \u{b7} USB cable");
        let (buttons, status) = says(ConnectionState::Connecting);
        assert_eq!((&*buttons, &*status), ("Cancel", "Connecting\u{2026}"));
        let (buttons, status) = says(ConnectionState::Reconnecting);
        assert_eq!(buttons, format!("{status}, Disconnect"));
        let (buttons, status) = says(ConnectionState::Disconnected);
        assert_eq!((&*buttons, &*status), ("Connect", "Disconnected"));
    }

    /// An imported session names its meter and, with room, its file.
    #[test]
    fn an_imported_session_names_its_file() {
        let mut app = test_app();
        app.source.imported = Some(ImportedFrom {
            path: "/captures/bench.csv".into(),
            readings: 12,
        });
        app.capture.recording_layout.device = Some("UNI-T UT61E+".into());
        let wide = bar(&mut app, 1200.0);
        assert!(texts(&wide, Role::Label).contains(&"UNI-T UT61E+ \u{b7} bench.csv"));
        let narrow = bar(&mut app, 300.0);
        assert!(
            !texts(&narrow, Role::Label)
                .iter()
                .any(|t| t.contains("bench"))
        );
    }

    #[test]
    fn the_badge_says_the_level_in_capitals() {
        let l10n = crate::l10n::english();
        for stability in [
            Stability::Verified,
            Stability::PartlyVerified,
            Stability::Experimental,
        ] {
            assert_eq!(
                badge_text(&l10n, stability),
                l10n.help().stability(stability).to_uppercase()
            );
        }
    }

    #[test]
    fn the_status_names_the_link() {
        let status = |link| link_status(&crate::l10n::english(), "UT61E+", link);
        assert_eq!(status(Link::Bluetooth), "UT61E+ \u{b7} Bluetooth");
        assert_eq!(status(Link::UsbCable), "UT61E+ \u{b7} USB cable");
    }

    /// Paused is said to the eye by the sign's shape, and in words by its hover
    /// and to a screen reader: the status itself names only the meter.
    #[test]
    fn a_paused_meter_is_said_to_be() {
        let mut app = on_a_cable();
        let l10n = crate::l10n::english();
        for paused in [false, true, false] {
            app.connection.paused = paused;
            let ctx = crate::app::styled_context();
            ctx.enable_accesskit();
            let out = headless_frame(&ctx, None, None, vec![], |ui| app.show_top_bar(ui));
            let (nodes, _) = a11y(&out);
            let said = |(_, n): &&(_, eframe::egui::accesskit::Node)| {
                n.role() == Role::Image && n.label() == Some("Paused")
            };
            assert_eq!(nodes.iter().filter(said).count(), usize::from(paused));
            assert_eq!(app.status(&l10n).sign == Sign::Paused, paused);
            let hover = app.status_hover(&l10n);
            let link = "Connected over the USB cable";
            let paused_first = format!("Paused\n{link}");
            assert_eq!(hover, if paused { &paused_first } else { link });
        }
    }

    /// The hover names the link whatever the bar had room for, and says
    /// whether it is this session's link or the recording's.
    #[test]
    fn the_hover_spells_the_link_out() {
        assert_eq!(
            link_tooltip(&crate::l10n::english(), Some(Link::UsbCable), false, false),
            "Connected over the USB cable"
        );
        assert_eq!(
            link_tooltip(&crate::l10n::english(), Some(Link::Bluetooth), false, false),
            "Connected over the Bluetooth adapter"
        );
        assert_eq!(
            link_tooltip(&crate::l10n::english(), Some(Link::UsbCable), false, true),
            "Recorded over the USB cable"
        );
        assert_eq!(
            link_tooltip(&crate::l10n::english(), None, false, false),
            "Mock meter, no link"
        );
        assert_eq!(
            link_tooltip(&crate::l10n::english(), None, false, true),
            "Recorded over an unnamed link"
        );
        // A meter with the radio built in, live or recorded, has no adapter.
        assert_eq!(
            link_tooltip(&crate::l10n::english(), Some(Link::Bluetooth), true, false),
            "Connected over the Bluetooth link"
        );
        assert_eq!(
            link_tooltip(&crate::l10n::english(), Some(Link::Bluetooth), true, true),
            "Recorded over the Bluetooth link"
        );
    }
}
