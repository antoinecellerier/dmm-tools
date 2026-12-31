//! Opening and closing Settings: where the keyboard's focus goes, and the keys
//! that close it, Esc and Android's Back.

use eframe::egui;

use super::App;
use super::shortcuts::{Shortcut, consume_presses};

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
