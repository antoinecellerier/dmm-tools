//! The big meter: the reading as large as the window lets it be, with the
//! command buttons under it unless the reading is to be alone.

use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};

use eframe::egui::{self, Ui};

use super::connection_issue::ConnectionNotice;
use super::layout::Panel;
use super::shortcuts::Shortcut;
use super::stats_panel::StatsSection;
use super::{App, BigMeterMode, window_size};
use crate::a11y::ResponseA11yExt;
use crate::display::{self, Around, Notice, UNDER_READING};
use crate::layout::{Kept, Node, least, show};

/// What the big meter keeps from one frame to the next.
pub(super) struct BigMeter {
    pub(super) kept: Kept,
    /// The least place its layout is whole in: how narrow it can be, and how
    /// low at the width it has.
    pub(super) least: egui::Vec2,
    /// The notice last shown on a line under the reading, whose room is kept
    /// while the reading it was under is there: which that is, and its title.
    line: Option<(u64, String)>,
}

impl Default for BigMeter {
    fn default() -> Self {
        Self {
            kept: Kept::default(),
            least: window_size::LEAST,
            line: None,
        }
    }
}

impl App {
    /// Draw the big meter. When the mode is `Off` and it is only the hidden
    /// panels that left the reading alone, it has the connection help, specs
    /// and statistics too.
    pub(super) fn show_meter_only(&mut self, ui: &mut Ui, ctx: &egui::Context, minimal: bool) {
        let window = ctx.content_rect().size();
        // A small window has less margin, so that the reading fills it.
        let style = ctx.global_style();
        let margin = style.spacing.window_margin * window_size::margin_scale(window);
        // The width the top bar has the window keep.
        let bar = if minimal { 0.0 } else { self.bar.min_width() };
        let bar = bar - margin.sum().x;
        let frame = egui::Frame::central_panel(style.as_ref()).inner_margin(margin);
        let main = egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            let area = ui.max_rect();
            let node = self.big_meter_node(ui, ctx, area.size(), minimal);
            let mut kept = std::mem::take(&mut self.big_meter.kept);
            let layout = show(self, ui, area, &node, &mut kept);
            if self.aux_folded().is_some() {
                self.set_all_shown(layout.form("big reading") == Some("all"));
            }
            self.big_meter.least = if self.last_measurement.is_some() {
                let narrowest = least(ui, &node, 0.0, &kept).w;
                let lowest = least(ui, &node, area.width().max(bar), &kept).h;
                egui::vec2(narrowest, lowest)
            } else {
                // Only the notice, which the window is not to grow for.
                self.big_meter.least.min(window_size::LEAST)
            };
            self.big_meter.kept = kept;
        });
        main.response.a11y_role(egui::accesskit::Role::Main);
    }

    fn big_meter_node(
        &mut self,
        ui: &Ui,
        ctx: &egui::Context,
        area: egui::Vec2,
        minimal: bool,
    ) -> Node {
        let notice = self
            .connection_notice()
            .filter(|notice| !self.is_one_missed_read(notice));
        // The reading alone leaves nowhere to draw the connection help: the
        // issue's title takes the reading's place, or a line under a reading
        // still on screen, and the steps become its hover text. With the mode
        // `Off` the whole help is drawn under the buttons.
        let panels_hidden = self.big_meter_mode == BigMeterMode::Off;
        let in_readout = notice.as_ref().filter(|_| !panels_hidden);
        let gone = self.kept_notice_line(area, in_readout);
        let stats = panels_hidden && self.settings.shows(Panel::Statistics);
        let stats = stats.then(|| self.stats_under_reading(ui));

        let tc = self.settings.theme_colors(ui.visuals().dark_mode);
        let help = in_readout.map(|notice| notice.help_text(&self.l10n));
        // The keys rendered by the context rather than spelled out: the
        // binding uses `Modifiers::COMMAND`, which is Cmd on macOS.
        let keys = self.keymap.keys(Shortcut::CycleBigMeter, ctx, &self.l10n);
        let hint = dmm_shared::tr_keys!(self.l10n, "reading-big-meter-hint", keys = keys);
        let shown = in_readout
            .zip(help.as_deref())
            .map(|(notice, help)| Notice {
                title: &notice.title,
                hint: &hint,
                help,
                color: tc.status_warning(),
            });
        let mut below = Vec::new();
        if !minimal {
            // No Scale or Alarm row: their chips switch them on and off.
            below.push(self.remote_controls(ui, UNDER_READING, false));
        }
        if panels_hidden {
            below.extend(self.notes(ui, notice.as_ref()));
            below.extend(self.specs_under_reading(ui));
            below.extend(stats.as_ref().map(StatsSection::under_reading));
        }
        let around = Around {
            notice: shown,
            gone: gone.as_deref(),
            below,
            corner: Some(self.big_meter_toggle(ui).into()),
            warnings: self.corner_warnings().filter(|_| minimal),
        };
        let folded = self.aux_folded();
        let aux = self.aux_shown_where(true);
        let cx = display::ReadingCtx {
            l10n: &self.l10n,
            tc: &tc,
            state: self.reading_state(),
            choices: self.readouts(),
            meter: self.capture.meter_id,
            aux: &aux,
        };
        let m = self.last_measurement.as_ref();
        display::big_reading(ui, cx, m, folded.as_ref(), &around)
    }

    /// The title whose line is kept under the reading though the notice is
    /// gone: a meter that misses two reads and answers the third would have
    /// the reading shrink and grow back each time. Until the window or the
    /// reading is another.
    fn kept_notice_line(
        &mut self,
        area: egui::Vec2,
        notice: Option<&ConnectionNotice>,
    ) -> Option<String> {
        let m = self.last_measurement.as_ref()?;
        let size = (area.x.to_bits(), area.y.to_bits());
        let reading = (self.capture.meter_id, &m.mode, m.aux_values.len());
        let key = (size, reading, self.big_meter_mode);
        let key = BuildHasherDefault::<DefaultHasher>::default().hash_one(key);
        let line = &mut self.big_meter.line;
        if let Some(notice) = notice {
            *line = Some((key, notice.title.clone()));
        }
        line.take_if(|(of, _)| *of != key);
        line.as_ref().map(|(_, title)| title.clone())
    }
}
