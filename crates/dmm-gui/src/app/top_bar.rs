//! The top bar: the meter and its connection's buttons, the status landmark,
//! and the version, help and settings at the end, on as many rows as they
//! take.

use dmm_lib::protocol::Stability;
use dmm_lib::text::TextKind;
use dmm_lib::transport::Link;
use dmm_shared::l10n::Localizer;
use dmm_shared::{tr, tr_keys};
use eframe::egui::{self, TextStyle, Ui, accesskit::Role};
use std::borrow::Cow;
use std::rc::Rc;

use super::Sizing;
use super::appearance::frame_panel;
use super::shortcuts::{Shortcut, consume_presses};
use super::update_check::Tag;
use super::{App, ConnectionState};
use crate::layout::{
    Custom, Item, Kept, Len, Node, Piece, Size, button, choice, column, custom, form, landmark,
    least, link, nothing, pt, row, rule, show_across, text, text_size, wrap,
};

impl App {
    /// Show or hide the settings panel: the ⚙ button (`gear`, its id) or
    /// its key (`None`). As the help does, the panel remembers what had
    /// the focus when it opened — the gear when clicked — and closed by
    /// the key, gives the focus back to it if a row of the panel held it:
    /// the row is gone, and egui drops the focus with it
    /// ([`Self::return_settings_focus`]). A click on the gear keeps the
    /// focus where the click left it.
    pub(super) fn toggle_settings(&mut self, ctx: &egui::Context, gear: Option<egui::Id>) {
        self.settings_open = !self.settings_open;
        if self.settings_open {
            // A theme file dropped or edited since shows on the Theme row.
            self.theme_scan.start(ctx);
            self.settings_focus.opener = gear.or_else(|| ctx.memory(|m| m.focused()));
            self.settings_focus.frames_to_check = 0;
        } else {
            let in_panel = gear.is_none() && self.settings_focus.in_panel;
            self.close_settings(ctx, in_panel);
        }
    }

    /// Hide the settings panel. `return_focus` is whether closing it takes
    /// the focus from the user: with none to give back, the gear must not
    /// get it, as Space would then press the gear.
    pub(super) fn close_settings(&mut self, ctx: &egui::Context, return_focus: bool) {
        self.settings_open = false;
        self.settings_focus.in_panel = false;
        if return_focus {
            self.settings_focus.frames_to_check = 2;
            ctx.request_repaint();
        }
    }

    /// Esc, and Android's Back ([`back_as_escape`]), close Settings once
    /// nothing nearer wants the key: a dialog, an open list or menu, a drag
    /// it cancels, or the text field it leaves. Whether to leave the app: a
    /// Back that finds Settings closed too.
    pub(super) fn handle_escape(&mut self, ctx: &egui::Context) -> bool {
        let back = std::mem::take(&mut self.back_pressed);
        // Where the platform has one window, What's New is drawn over this
        // one and reads the same keys.
        let under_whats_new = self.whats_new.open && ctx.embed_viewports();
        // With a position: a touch the system took over, as it does the edge
        // swipe that is Back, stays down in egui with nothing pressing.
        let dragging = ctx.input(|i| i.pointer.any_down() && i.pointer.has_pointer());
        if under_whats_new
            || dragging
            || self.typing_last_frame
            || !self.no_modal(ctx)
            || egui::Popup::is_any_open(ctx)
        {
            return false;
        }
        // Not Settings the minimal big meter hides.
        let closes = self.settings_open && self.acts_now(ctx, Shortcut::ToggleSettings);
        // A fresh press alone: a held key's repeats would close Settings
        // right after the list or dialog the press closed.
        let none = egui::Modifiers::NONE;
        if !(closes || back) || !consume_presses(ctx, none, egui::Key::Escape, None).1 {
            return false;
        }
        if closes {
            // egui has taken the focus at the Esc, from the opener too. From
            // anything else outside the panel, the graph say, releasing it
            // is what the user asked for.
            let focus = &self.settings_focus;
            let on_opener = focus
                .last
                .is_some_and(|id| [focus.opener, focus.gear].contains(&Some(id)));
            let return_focus = focus.in_panel || on_opener;
            self.close_settings(ctx, return_focus);
        }
        !closes
    }

    /// The focus back on what had it when Settings opened, or on the
    /// gear if that is gone, once the panel closed by its key has taken
    /// the focus with it. A frame or two: egui clears the focus at the end
    /// of the first frame its widget is not drawn in. Focus that is still
    /// somewhere, outside the panel, stays there.
    pub(super) fn return_settings_focus(&mut self, ctx: &egui::Context) {
        let focus = &mut self.settings_focus;
        if focus.frames_to_check == 0 {
            return;
        }
        focus.frames_to_check -= 1;
        if ctx.memory(|m| m.focused()).is_some() {
            if focus.frames_to_check > 0 {
                ctx.request_repaint();
            }
            return;
        }
        focus.frames_to_check = 0;
        let drawn = |id: egui::Id| ctx.read_response(id).is_some();
        if let Some(target) = focus.opener.take().filter(|&id| drawn(id)).or(focus.gear) {
            ctx.memory_mut(|m| m.request_focus(target));
        }
    }

    /// The top bar: the meter and its connection's buttons, the status, and
    /// the version, help and settings at the end. They take the rows they
    /// need, so a narrow window or a large zoom has two or three.
    ///
    /// The link is named in the status only where that costs no row: it is
    /// nothing the user has to act on, and the hover says it either way.
    pub(super) fn show_top_bar(&mut self, ui: &mut Ui) {
        // The row the window is never made too narrow for: the parts in
        // their shortest, with the status beside the buttons.
        let BarParts { meter, status, end } = self.bar_parts(ui);
        let gap = pt(ui.spacing().item_spacing.x);
        let first_row = row(vec![meter.into(), status.into()]).gap(gap);
        let narrowest = column(vec![first_row.into(), end.into()]);
        self.bar.min_width =
            least(ui, &narrowest, 0.0, &self.bar.kept).w + side_margins(ui.style());

        let BarParts { meter, status, end } = self.bar_parts(ui);
        let bar = wrap(vec![meter, status, end])
            .gap(gap)
            .line_gap(pt(ui.spacing().item_spacing.y))
            .last_fills()
            .within(landmark("top bar", Role::Toolbar), Size::default());
        let mut kept = std::mem::take(&mut self.bar.kept);
        show_across(self, ui, &bar, &mut kept);
        self.bar.kept = kept;
    }

    fn bar_parts(&self, ui: &Ui) -> BarParts {
        let sizes = BarSizes {
            gap: pt(ui.spacing().item_spacing.x),
            control: Sizing::of(ui.ctx()).control,
            glyph: Sizing::of(ui.ctx()).glyph(),
            button: text_size(ui, &TextStyle::Button),
            small: text_size(ui, &TextStyle::Small),
        };
        let mut meter: Vec<Item<Piece>> = vec![
            text(self.bar_meter_name(), text_size(ui, &TextStyle::Body))
                .strong()
                .into(),
            rule(sizes.control).into(),
        ];
        meter.extend(self.connection_buttons(ui.ctx(), sizes.button));
        BarParts {
            meter: row(meter).gap(sizes.gap),
            status: self.bar_status(ui, &sizes),
            end: self.bar_end(ui, &sizes),
        }
    }

    /// The meter this session is talking to: the one picked, else the one
    /// detection found. Under Auto-detect with nothing connected there is no
    /// meter to name yet, and this says what will happen instead. An imported
    /// session is the file's meter's, whatever Settings names.
    fn bar_meter_name(&self) -> String {
        let l10n = self.l10n.as_ref();
        if self.source.imported.is_some() {
            return self.imported_meter();
        }
        self.active_listing()
            .map_or_else(
                || tr!(l10n, "top-bar-auto-detect"),
                |l| l10n.label(TextKind::Model, l.display_name()),
            )
            .into_owned()
    }

    fn imported_meter(&self) -> String {
        let device = self.capture.recording_layout.device.as_deref();
        device
            .map_or_else(|| tr!(self.l10n, "top-bar-imported-file"), Cow::Borrowed)
            .into_owned()
    }

    /// The status: its dot, its text and the meter's stability badge.
    fn bar_status(&self, ui: &Ui, sizes: &BarSizes) -> Node {
        let l10n = self.l10n.as_ref();
        let tc = self.settings.theme_colors(ui.visuals().dark_mode);
        let gray = tc.status_inactive();
        // What it says with Pause pressed, or pressed again.
        let mut other = None;
        // The text, and what it is with the link or the file named.
        let (color, status, named) = match &self.connection.state {
            ConnectionState::Connected => {
                let name = self
                    .connection
                    .meter
                    .as_ref()
                    .and_then(|m| m.name.as_deref());
                let name = name.map_or_else(
                    || tr!(l10n, "top-bar-connected"),
                    |name| l10n.label(TextKind::Model, name),
                );
                let paused = self.connection.paused;
                let color = if paused {
                    tc.status_warning()
                } else {
                    tc.status_ok()
                };
                let named = self
                    .connection
                    .link()
                    .map(|link| connected_status(l10n, &name, Some(link), paused));
                other = Some(connected_status(l10n, &name, None, !paused));
                (color, connected_status(l10n, &name, None, paused), named)
            }
            ConnectionState::Disconnected => match &self.source.imported {
                // The file stands where a link would: what the session is on.
                Some(from) => {
                    let meter = self.imported_meter();
                    let named = file_status(l10n, &meter, &from.path);
                    (gray, meter, Some(named))
                }
                None => (gray, tr!(l10n, "top-bar-disconnected").into_owned(), None),
            },
            // Nothing to name yet: under Auto-detect the families are being
            // probed, otherwise the picked meter is being opened.
            ConnectionState::Connecting if self.connection.detecting => {
                (gray, tr!(l10n, "top-bar-detecting").into_owned(), None)
            }
            ConnectionState::Connecting => {
                (gray, tr!(l10n, "top-bar-connecting").into_owned(), None)
            }
            ConnectionState::Reconnecting => (tc.status_warning(), self.reconnecting_label(), None),
        };
        let hover = self.status_hover(l10n);
        let words = |words: String| text(words, sizes.small).hover(hover.clone());
        let mut forms = Vec::new();
        forms.extend(named.map(|named| form("named", words(named))));
        let mut plain = Node::from(words(status));
        if let Some(other) = other {
            plain = plain.room_for(Rc::new(words(other)));
        }
        forms.push(form("plain", plain));
        let mut parts: Vec<Item<Piece>> = vec![
            status_dot(
                color,
                self.source.imported.is_some(),
                hover.clone(),
                sizes.control,
            )
            .into(),
            choice("status", forms).free().into(),
        ];
        if let Some((model, stability, url)) = self.stability_badge(l10n) {
            let warning = l10n.help().stability_warning(&model, stability);
            let badge = text(badge_text(l10n, stability), sizes.small)
                .strong()
                .color(tc.status_warning())
                .hover(tr!(l10n, "top-bar-badge-hover", warning = warning));
            parts.push(link("stability badge", badge, url).into());
        }
        row(parts)
            .gap(sizes.gap)
            .within(landmark("status", Role::Status), Size::default())
    }

    /// The connection's buttons for its state: Connect; Cancel while it
    /// opens; Disconnect, Pause and Clear; or the greyed reconnect count and
    /// Stop retrying. The one that opens or closes the connection is one button
    /// through them all: the keyboard's focus stays on it.
    fn connection_buttons(&self, ctx: &egui::Context, size: Len) -> Vec<Item<Piece>> {
        let l10n = self.l10n.as_ref();
        let toggle = self.keymap.keys(Shortcut::ConnectToggle, ctx, l10n);
        let word = |word: Cow<'_, str>, hover: Cow<'_, str>| text(word, size).hover(hover);
        let switch = "connection";
        let disconnect = |app: &mut App, _: &egui::Response| app.disconnect();
        match &self.connection.state {
            ConnectionState::Connecting => {
                let hover = tr_keys!(l10n, "top-bar-cancel.hover", keys = &toggle);
                let face = word(tr!(l10n, "top-bar-cancel"), hover);
                vec![button(switch, face, disconnect).into()]
            }
            ConnectionState::Disconnected => {
                let hover = tr_keys!(l10n, "top-bar-connect.hover", keys = &toggle);
                let face = word(tr!(l10n, "top-bar-connect"), hover);
                let connect = |app: &mut App, r: &egui::Response| app.request_connect(&r.ctx);
                vec![button(switch, face, connect).into()]
            }
            ConnectionState::Connected => {
                let hover = tr_keys!(l10n, "top-bar-disconnect.hover", keys = &toggle);
                let leave = word(tr!(l10n, "top-bar-disconnect"), hover);
                let keys = self.keymap.keys(Shortcut::TogglePause, ctx, l10n);
                let pause = |paused: bool| {
                    let face = if paused {
                        let hover = tr_keys!(l10n, "top-bar-resume.hover", keys = &keys);
                        word(tr!(l10n, "top-bar-resume"), hover)
                    } else {
                        let hover = tr_keys!(l10n, "top-bar-pause.hover", keys = &keys);
                        word(tr!(l10n, "top-bar-pause"), hover)
                    };
                    button("pause", face, |app, _| {
                        app.set_paused(!app.connection.paused)
                    })
                };
                // As wide either way, or a press would break the bar's rows
                // elsewhere and move all that is under it.
                let paused = self.connection.paused;
                let pause = Node::from(pause(paused)).room_for(Rc::new(pause(!paused)));
                let keys = self.keymap.keys(Shortcut::ClearSession, ctx, l10n);
                let hover = tr_keys!(l10n, "top-bar-clear.hover", keys = &keys);
                let clear = word(tr!(l10n, "top-bar-clear"), hover);
                vec![
                    button(switch, leave, disconnect).into(),
                    pause.into(),
                    button("clear", clear, |app, _| app.clear_session()).into(),
                ]
            }
            ConnectionState::Reconnecting => {
                let count = word(
                    self.reconnecting_label().into(),
                    self.reconnecting_hover().into(),
                );
                // The retries never end by themselves, so this is the way out
                // the status's hover names.
                let hover = tr_keys!(l10n, "top-bar-stop-retrying.hover", keys = &toggle);
                let stop = word(tr!(l10n, "top-bar-stop-retrying"), hover);
                vec![
                    button("reconnecting", count, |_, _| ())
                        .enabled(false)
                        .into(),
                    button(switch, stop, disconnect).into(),
                ]
            }
        }
    }

    /// The end of the bar: the version, the update notice, the project's
    /// link, the shortcuts and Settings. The notice is said in full, shorter,
    /// or, where even that is wider than the window, by the version's hover.
    fn bar_end(&self, ui: &Ui, sizes: &BarSizes) -> Node {
        let l10n = self.l10n.as_ref();
        let wanted = self.settings.check_for_updates;
        let Some(tag) = self.update_check.notice(wanted) else {
            return self.bar_end_with(ui, sizes, None, None);
        };
        let form = |key, notice| form(key, self.bar_end_with(ui, sizes, Some(tag), notice));
        choice(
            "update notice",
            vec![
                form("full", Some(tag.label(l10n))),
                form("short", Some(tag.short_label(l10n))),
                form("none", None),
            ],
        )
        // After the bar's own parts.
        .rank(1)
    }

    /// The end of the bar with `notice` as the words for `update`.
    fn bar_end_with(
        &self,
        ui: &Ui,
        sizes: &BarSizes,
        update: Option<&Tag>,
        notice: Option<String>,
    ) -> Node {
        let l10n = self.l10n.as_ref();
        let (name, hover) = match update.filter(|_| notice.is_none()) {
            None => (
                tr!(l10n, "top-bar-version.a11y"),
                tr!(l10n, "top-bar-version.hover"),
            ),
            Some(tag) => (
                tr!(l10n, "top-bar-version-update.a11y", version = tag.name()),
                tr!(l10n, "top-bar-version-update.hover", version = tag.name()),
            ),
        };
        // A button, not a label: a screen reader reads a label's own text,
        // whatever name it is given.
        let version = text(crate::version_label(), sizes.small)
            .color(ui.visuals().weak_text_color())
            .hover(hover);
        let version = button("version", version, |app, version| {
            if app.whats_new.open {
                app.whats_new.open = false;
            } else {
                app.whats_new.opener = Some(version.id);
                app.open_whats_new();
            }
        });
        let mut parts: Vec<Item<Piece>> =
            vec![nothing().grow(1.0), version.quiet().a11y_label(name).into()];
        if let (Some(tag), Some(notice)) = (update, notice) {
            let hover = tr!(l10n, "top-bar-update.hover", version = tag.name());
            let notice = text(notice, sizes.small).hover(hover);
            let name = tr!(l10n, "top-bar-update.a11y", version = tag.name());
            parts.push(link("update", notice, tag.url()).a11y_label(name).into());
        }
        let project = text(l10n.help().project_link(), text_size(ui, &TextStyle::Body))
            .hover(tr!(l10n, "top-bar-project-link.hover"));
        parts.push(link("project", project, dmm_shared::help::PROJECT_URL).into());

        let (mut keys, other) = self.keymap.help_keys(ui.ctx(), l10n);
        if !other.is_empty() {
            keys = format!("{keys} / {other}");
        }
        let face =
            text("?", sizes.button).hover(tr_keys!(l10n, "top-bar-shortcuts.hover", keys = keys));
        let help = button("shortcuts", face, |app, help| {
            let help_state = &mut app.shortcut_help;
            help_state.open = !help_state.open;
            if help_state.open {
                help_state.opener = Some(help.id);
                help_state.focus_pending = true;
            }
        });
        let name = tr!(l10n, "top-bar-shortcuts.a11y");
        parts.push(help.min_size(sizes.glyph).a11y_label(name).into());

        let keys = self.keymap.keys(Shortcut::ToggleSettings, ui.ctx(), l10n);
        let face = text("\u{2699}", sizes.button).hover(tr_keys!(
            l10n,
            "top-bar-settings.hover",
            keys = keys
        ));
        let settings = button("settings", face, |app, gear| {
            app.toggle_settings(&gear.ctx, Some(gear.id));
        })
        .each_frame(|app, gear| {
            app.settings_focus.gear = Some(gear.id);
        })
        .expanded(self.settings_open);
        let name = tr!(l10n, "top-bar-settings.a11y");
        parts.push(settings.min_size(sizes.glyph).a11y_label(name).into());
        row(parts).gap(sizes.gap)
    }

    /// The status's hover: what the bar had no room to say, plus — a
    /// replayed session being a meter session in every visible way, which
    /// is the point — the file it is coming from, said where a human can
    /// find it and a screenshot cannot.
    fn status_hover(&self, l10n: &Localizer) -> String {
        let mut hover: Vec<String> = Vec::new();
        if self.connection.state == ConnectionState::Connected {
            // The connected entry, live or recorded: a meter with the radio
            // built in is on no adapter.
            let built_in_radio = self
                .connection
                .detected()
                .is_some_and(|d| d.has_built_in_bluetooth());
            hover.push(link_tooltip(
                l10n,
                self.connection.link(),
                built_in_radio,
                self.source.replay.is_some(),
            ));
        }
        if let Some(source) = &self.source.replay {
            let path = source.path.display().to_string();
            hover.push(tr!(l10n, "top-bar-replaying", path = path).into_owned());
        }
        if let Some(from) = &self.source.imported {
            let path = from.path.display().to_string();
            hover.push(
                tr!(
                    l10n,
                    "top-bar-imported-from",
                    readings = from.readings,
                    path = path
                )
                .into_owned(),
            );
        }
        hover.join("\n")
    }

    /// The stability badge's model name, stability and feedback link, for a
    /// protocol not yet verified. It names a protocol, so it comes from the
    /// connected one where there is one — under Auto-detect that is the only
    /// thing that names a meter at all — and from the selected entry's
    /// profile otherwise.
    fn stability_badge(&self, l10n: &Localizer) -> Option<(String, Stability, String)> {
        if self.source.imported.is_some() {
            // No protocol is decoding anything.
            None
        } else if self.connection.state == ConnectionState::Connected {
            self.connection
                .meter
                .as_ref()
                .filter(|m| !m.stability.is_verified())
                .and_then(|m| {
                    let name = m.listing?.display_name();
                    let name = l10n.label(TextKind::Model, name).into_owned();
                    Some((name, m.stability, m.feedback_url.clone()))
                })
        } else {
            self.selected_profile()
                .filter(|p| !p.stability.is_verified())
                .map(|p| {
                    let name = self
                        .picked_listing()
                        .map_or(p.display_name(), |l| l.display_name());
                    let name = l10n.label(TextKind::Model, name).into_owned();
                    (name, p.stability, p.feedback_url())
                })
        }
    }
}

/// What the bar keeps between frames.
#[derive(Default)]
pub(super) struct Bar {
    pub(super) kept: Kept,
    /// The narrowest the window may be made for the bar.
    min_width: f32,
}

impl Bar {
    /// The narrowest the window may be made for the bar: its first row
    /// without the link, or its end without the update notice where that is
    /// wider, inside the panel's side margins. A size is sent to the window
    /// rounded to whole pixels, and only when it moves by half a point: a
    /// point more has the row still fit.
    pub(super) fn min_width(&self) -> f32 {
        self.min_width + 1.0
    }
}

/// The parts the bar breaks its rows between.
struct BarParts {
    meter: Node,
    status: Node,
    end: Node,
}

/// The sizes the bar's parts share.
struct BarSizes {
    gap: Len,
    control: f32,
    glyph: egui::Vec2,
    button: Len,
    small: Len,
}

/// The status's dot: no part of what the keyboard or a screen reader goes to,
/// but it hovers with the text beside it. An imported session has a ring: no
/// meter is on the other end, and a shape says so where a colour alone would
/// not. As high as a control, so that a row of only the status is one a finger
/// can hit the badge in.
fn status_dot(color: egui::Color32, imported: bool, hover: String, high: f32) -> Custom {
    let size = egui::vec2(12.0, high);
    custom("status dot", size, move |_, at| {
        let (rect, dot) = at.ui.allocate_exact_size(size, egui::Sense::hover());
        let painter = at.ui.painter();
        if imported {
            let ring = egui::Stroke::new(1.5, at.ui.visuals().text_color());
            painter.circle_stroke(rect.center(), 4.5, ring);
        } else {
            painter.circle_filled(rect.center(), 5.0, color);
        }
        if !hover.is_empty() {
            dot.on_hover_text(&hover);
        }
    })
}

/// Android's Back, which winit hands over as a browser's Back key, turned
/// into the Esc that closes dialogs, menus and lists everywhere: every place
/// that takes one then takes the other. On the release, as Android does: a
/// key held down acts once, and an app this one makes way for is not sent
/// the rest of the press. A release Android marked cancelled counts too, as
/// winit does not pass the mark on. `down` is whether the key is, from one call to
/// the next. Whether there was a Back in `events`.
pub(super) fn back_as_escape(events: &mut Vec<egui::Event>, down: &mut bool) -> bool {
    let mut back = false;
    let taken = std::mem::take(events);
    for event in taken {
        match event {
            egui::Event::Key {
                key: egui::Key::BrowserBack,
                pressed,
                modifiers,
                ..
            } => {
                let released = !pressed && *down;
                *down = pressed;
                if released {
                    back = true;
                    events.extend([true, false].map(|pressed| egui::Event::Key {
                        key: egui::Key::Escape,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers,
                    }));
                }
            }
            event => {
                // The release goes elsewhere, or comes as the system's end
                // to a press it took away.
                if matches!(event, egui::Event::WindowFocused(false)) {
                    *down = false;
                }
                events.push(event);
            }
        }
    }
    back
}

/// The text beside the status dot while a meter is connected: the meter, the
/// link it answers over, and whether acquisition is halted.
///
/// The link answers the question a second meter or a second cable raises —
/// which of them this window is watching. A replay names the link its
/// recording was made over; the mock is on none, and reads as the meter alone.
fn connected_status(l10n: &Localizer, name: &str, link: Option<Link>, paused: bool) -> String {
    let paused = if paused { "yes" } else { "no" };
    match link {
        Some(link) => {
            let link = l10n.help().short_name(link);
            tr!(
                l10n,
                "top-bar-status-link",
                name = name,
                link = link,
                paused = paused
            )
        }
        None => tr!(l10n, "top-bar-status", name = name, paused = paused),
    }
    .into_owned()
}

/// The status of an imported session: its meter, then its file's name where
/// a live session names its link.
fn file_status(l10n: &Localizer, meter: &str, path: &std::path::Path) -> String {
    let file = super::import::file_name(path);
    tr!(l10n, "top-bar-status-file", name = meter, file = file).into_owned()
}

/// The top panel's left and right margins together.
fn side_margins(style: &egui::Style) -> f32 {
    // The fill has no part in the margins.
    let frame = frame_panel(style, egui::Color32::PLACEHOLDER);
    frame.inner_margin.sum().x
}

/// What the status hover says about the link, spelled out in full.
///
/// The bar has the short name, and a narrow window has none at all, so this
/// is the one place the link is always named. `replayed` distinguishes a live
/// link from the one a recording was made over — the rest of the window is
/// deliberately identical for the two. `built_in_radio` as for
/// [`Link::full_name`].
fn link_tooltip(
    l10n: &Localizer,
    link: Option<Link>,
    built_in_radio: bool,
    replayed: bool,
) -> String {
    // Nothing is on the far end of a mock session, and a recording whose
    // file names a link this build does not know says only that much.
    let link = dmm_shared::l10n::link_key(link, built_in_radio);
    if replayed {
        tr!(l10n, "top-bar-link-recorded", link = link)
    } else {
        tr!(l10n, "top-bar-link-live", link = link)
    }
    .into_owned()
}

/// The badge's word for a level: the level in capitals, as the meter's own
/// annunciators are.
fn badge_text(l10n: &Localizer, stability: Stability) -> Cow<'_, str> {
    match stability {
        Stability::Verified => tr!(l10n, "top-bar-badge-verified"),
        Stability::PartlyVerified => tr!(l10n, "top-bar-badge-partly-verified"),
        Stability::Experimental => tr!(l10n, "top-bar-badge-experimental"),
    }
}

#[cfg(test)]
mod tests {
    use super::{Link, Stability, badge_text, connected_status, link_tooltip};
    use crate::app::test_support::{a11y, connected_to, headless_frame, test_app, to_rect};
    use crate::app::update_check::{Tag, UpdateCheck};
    use crate::app::{App, ConnectionState, import::ImportedFrom};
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
    /// with it: the paused marker says whether readings are arriving.
    #[test]
    fn the_link_goes_before_the_bar_takes_another_row() {
        let mut app = on_a_cable();
        app.connection.paused = true;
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
            if labels.contains(&"UT61E+ \u{b7} USB cable (paused)") {
                named += 1;
            } else {
                assert!(
                    labels.contains(&"UT61E+ (paused)"),
                    "{width} pt: {labels:?}"
                );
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
    fn the_status_names_the_link_where_there_is_one() {
        assert_eq!(
            connected_status(
                &crate::l10n::english(),
                "UT61E+",
                Some(Link::Bluetooth),
                false
            ),
            "UT61E+ \u{b7} Bluetooth"
        );
        assert_eq!(
            connected_status(&crate::l10n::english(), "UT61E+", None, false),
            "UT61E+"
        );
        assert_eq!(
            connected_status(
                &crate::l10n::english(),
                "UT61E+",
                Some(Link::UsbCable),
                true
            ),
            "UT61E+ \u{b7} USB cable (paused)"
        );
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
