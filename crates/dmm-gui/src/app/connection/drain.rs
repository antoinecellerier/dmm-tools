//! Acting on what the acquisition thread sent since the last frame: a meter up
//! or gone, its readings into the capture and the graph, and the toasts and
//! notices that say the rest.

use dmm_lib::protocol::{Stability, registry};
use dmm_shared::help::{Diagnosis, MeterChoice};
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use log::{error, info, warn};
use std::sync::mpsc;

use super::channel::{ConnectedMeter, DmmMessage, RemoteCommand};
use super::detected::{detected_under_auto, named_after_detection_toast, other_model_toast};
use crate::app::App;
use crate::app::alarm::PendingBreach;
use crate::app::connection_issue::ConnectionIssue;
use crate::app::toast::Toast;
use crate::settings::CaptureAsk;

impl App {
    pub(in crate::app) fn drain_messages(&mut self) {
        self.tell_unrecognised(dmm_lib::protocol::first_unrecognised());
        // Drain with `try_recv` rather than `try_iter` so a hung-up sender is
        // distinguishable from an empty queue: the acquisition thread dropping
        // its sender is the only signal that it has died.
        let mut messages: Vec<DmmMessage> = Vec::new();
        let mut thread_gone = false;
        if let Some(worker) = &self.connection.worker {
            worker.take_frame();
            loop {
                match worker.rx.try_recv() {
                    Ok(msg) => messages.push(msg),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        thread_gone = true;
                        break;
                    }
                }
            }
        }

        let mut clear_channel = false;
        let mut breaches = Vec::new();
        for msg in messages {
            match msg {
                DmmMessage::Connected(meter) => self.on_connected(meter),
                DmmMessage::Ended => {
                    self.connection.ended = true;
                }
                DmmMessage::WaitingForMeter(count) => self.on_waiting_for_meter(count),
                DmmMessage::Reconnecting {
                    attempt,
                    last_error,
                    waiting_for_own_cable,
                } => {
                    self.connection.reconnect_attempt = attempt;
                    self.connection.reconnect_last_error = last_error;
                    self.connection.waiting_for_own_cable = waiting_for_own_cable;
                }
                DmmMessage::SeveralCables(several) => {
                    warn!("UI: no reconnect: {} USB cables", several.count);
                    self.connection.last_error = Some(ConnectionIssue::SeveralCables(several));
                    // A next Connect could open the other meter's cable, and
                    // what it reads must not join this recording.
                    if self.capture.recording.is_active() {
                        self.apply_recording_toggle();
                        self.toasts.push(Toast::error(tr!(
                            self.l10n,
                            "connection-several-cables-recording"
                        )));
                    }
                    clear_channel = true;
                }
                DmmMessage::GaveUp(last_error) => {
                    warn!("UI: no reconnect: the link stayed down");
                    let reason = self.l10n.help().reconnect_gave_up().into_owned();
                    self.toasts.push(Toast::error(reason));
                    // What the last attempt found, and its help, is what
                    // to act on. It found nothing when it waited for its
                    // own cable, which the top bar said meanwhile.
                    self.connection.last_error =
                        Some(last_error.map_or(ConnectionIssue::GaveUp, |e| self.issue_from(e)));
                    clear_channel = true;
                }
                DmmMessage::CablesAtOpen {
                    several,
                    reconnects,
                } => {
                    let opened = self.l10n.help().cables_at_open(several);
                    let message = if reconnects {
                        opened.into_owned()
                    } else {
                        let no_reconnect = self.l10n.help().cables_no_reconnect();
                        format!("{opened} {no_reconnect}")
                    };
                    self.toasts.push(Toast::caution(message));
                }
                DmmMessage::Measurement(m) => breaches.extend(self.on_measurement(m)),
                DmmMessage::Disconnected(err) => {
                    info!("UI: disconnected: {err} ({:?})", err.kind());
                    self.connection.link_lost();
                    self.held.clear();
                    // Tell the graph this was a real loss of data. It can't
                    // infer that from timestamps — the meter goes quiet for
                    // over a second while auto-ranging, which looks the same
                    // as an unplugged cable.
                    self.mark_data_loss();
                }
                // The thread has ended: the session goes with it.
                DmmMessage::Failed(e, instruments) => {
                    error!("UI: error: {e}");
                    self.connection.last_error =
                        Some(self.issue_from(e).with_instruments(instruments));
                    self.keep_bluetooth_offer();
                    clear_channel = true;
                }
                // The thread reads on, and the next good frame clears it.
                DmmMessage::BadFrame(e) => {
                    error!("UI: error: {e}");
                    self.connection.last_error = Some(self.issue_from(e));
                }
                DmmMessage::Internal(msg) => {
                    error!("UI: error: internal error: {msg}");
                    self.connection.last_error = Some(ConnectionIssue::Internal(msg));
                    clear_channel = true;
                }
                DmmMessage::CommandFailed { command, error } => {
                    let message =
                        command_failed_toast(&self.l10n, &command, &error, self.picked_listing());
                    self.toasts.push(Toast::error(message));
                }
                DmmMessage::Choices(setting, choices) => {
                    self.connection.choices.set(setting, choices);
                }
                DmmMessage::LateReadings(notice) => {
                    self.connection.late_readings = Some(notice);
                }
                DmmMessage::BluetoothTied(count) => {
                    let message = self.l10n.help().bluetooth_tied(count).into_owned();
                    self.toasts.push(Toast::caution(message));
                }
                DmmMessage::UnlistedName { opened, name } => {
                    // A device chosen in Settings opens at every start:
                    // its name is asked for once, not each time.
                    if self.bluetooth_peer().is_some()
                        && let Some(chosen) = self.settings.shared.bluetooth_device.as_mut()
                    {
                        if chosen.report_asked {
                            continue;
                        }
                        chosen.report_asked = true;
                    }
                    let pick = self.picked_listing();
                    let opened = registry::connected_listing(pick, opened).display_name();
                    let opened = self.l10n.label(dmm_lib::text::TextKind::Model, opened);
                    let message = self.l10n.help().sentences(
                        &self.l10n.help().unlisted_bluetooth_name(&opened, &name),
                        &tr!(self.l10n, "connection-unlisted-name-report"),
                    );
                    self.toasts.push(Toast::caution(message));
                }
                DmmMessage::OtherData { named, opened } => {
                    // Both by the names the pick's brand sells them under.
                    let pick = self.picked_listing();
                    let shown = registry::named_under_pick(pick, named).display_name();
                    let opened = registry::connected_listing(pick, opened).display_name();
                    let label = |name| self.l10n.label(dmm_lib::text::TextKind::Model, name);
                    let help = self.l10n.help();
                    let message = help.sentences(
                        &help.other_data(&label(shown), &label(opened)),
                        &help.gui_choose_meter(MeterChoice::Entry(named), pick),
                    );
                    self.toasts.push(Toast::error(message));
                }
            }
        }

        self.mark_breaches(breaches);

        if thread_gone && !clear_channel {
            // The acquisition thread ended without saying why: a panic or a
            // failed open says so and ends the session itself. Nothing more
            // will ever arrive on this channel, so drop the connection instead
            // of leaving a green "Connected" dot and enabled controls in
            // front of a dead thread.
            error!("UI: acquisition thread exited unexpectedly");
            if self.connection.last_error.is_none() {
                self.connection.last_error = Some(ConnectionIssue::Stopped);
            }
            clear_channel = true;
        }

        if clear_channel {
            // Disconnect properly: send stop signal so the background thread exits
            self.disconnect();
        }
    }

    /// Ask for a report, once, when a meter sent data no parser knows: the
    /// library logs it, which a desktop user never sees.
    fn tell_unrecognised(&mut self, report: Option<&dmm_lib::protocol::Unrecognised>) {
        if self.told_unrecognised {
            return;
        }
        let Some(report) = report else {
            return;
        };
        self.told_unrecognised = true;
        let message = self.l10n.help().sentences(
            &self.l10n.help().unrecognised_data(report),
            &tr!(self.l10n, "connection-unrecognised-report"),
        );
        self.toasts.push(Toast::caution(message));
    }

    /// What to tell the user about a library failure, for this session's
    /// pick and adapter.
    fn issue_from(&self, e: dmm_lib::error::Error) -> ConnectionIssue {
        let adapter = dmm_shared::help::explaining_address(
            &e,
            self.settings.overrides.adapter.as_deref(),
            self.bluetooth_peer().map(|d| d.selector.as_str()),
        );
        ConnectionIssue::from_error(e, adapter, self.picked_listing())
    }

    /// A link is up: record the meter, save or toast about the model it
    /// names, and clear the error and reconnect state.
    fn on_connected(&mut self, meter: ConnectedMeter) {
        self.connection.link_up();
        self.held.clear();
        self.capture.device_aux_slots = meter.max_aux_values;
        let device_id = meter.device.map(|d| d.id);
        self.capture.meter_id = device_id;
        let reported = meter.name.clone().unwrap_or_default();
        let (named, picked) = (meter.named_other, meter.device);
        // A reconnect is the same meter, told about already.
        let id = |d: Option<&registry::SelectableDevice>| d.map(|d| d.id);
        let told = named.is_some()
            && self
                .connection
                .meter
                .as_ref()
                .is_some_and(|m| id(m.named_other) == id(named));
        // A detecting reconnect saves and announces only a meter other than
        // the one on screen.
        let source = meter.source();
        let new_meter = !self
            .connection
            .meter
            .as_ref()
            .is_some_and(|m| m.source().same_meter(&source, self.connection.detecting));
        self.connection.meter = Some(meter);
        let detected = detected_under_auto(self.connection.detecting, device_id).is_some();
        match (named, picked) {
            // Detection fell back without hearing the name: the meter that then
            // named itself is the one to save.
            (Some(named), _) if detected => {
                // Saved, and said by the failure below rather than as news.
                let saved = self
                    .save_detected_device(Some(named.id), new_meter)
                    .is_some_and(|d| d.saved);
                if new_meter {
                    self.toasts.push(Toast::error(named_after_detection_toast(
                        &self.l10n,
                        &reported,
                        named.display_name(),
                        saved,
                    )));
                }
            }
            (Some(named), Some(picked)) => {
                if !told {
                    // Under the name it was picked by, and the named model
                    // under the same brand.
                    let pick = self.picked_listing();
                    let picked = registry::connected_listing(pick, picked).display_name();
                    self.toasts.push(Toast::error(other_model_toast(
                        &self.l10n, &reported, picked, named, pick,
                    )));
                }
            }
            // Under Auto-detect the meter that just named itself becomes the
            // saved device, so the next session opens it pinned instead of
            // probing the cable again.
            _ => self.remember_detected_device(device_id, &reported, new_meter),
        }
        // Last, so a recording stopped is the newest card, over the news above.
        if self
            .capture
            .source
            .is_some_and(|before| !before.continues(&source, self.connection.detecting))
        {
            self.start_new_source();
        }
        if let Some(meter) = &self.connection.meter {
            info!(
                "UI: connected to {} (meter reports {:?})",
                meter
                    .listing
                    .map_or("an unnamed meter", |l| l.display_name()),
                meter.name
            );
        }
    }

    /// The meter missed `count` reads in a row: the waiting notice, and past
    /// the threshold the no-response one. The link is up, so the session
    /// stays.
    fn on_waiting_for_meter(&mut self, count: u32) {
        self.connection.waiting_timeouts = count;
        // A recording plays its pauses back as timeouts, and they break
        // nothing on their own: its spacing judges its gaps, for the graph and
        // the integral alike (`gap_interval_ms`). A pause past that is a gap,
        // marked as a meter's outage is, so an over-range band stops where
        // the recording did. Nor is it a quiet meter: there is no device
        // selection to check, no USB mode to switch on, and the file carries
        // on by itself once the pause is over.
        if self.source.replay.is_some() {
            if self.graph.quiet_past_a_gap(self.clock.now()) {
                self.mark_data_loss();
            }
            return;
        }
        // No reading for a read timeout: nothing to integrate across, whatever
        // the interval.
        self.capture.session.integrator.push_gap();
        // A timeout never raises Disconnected — the bridge is still enumerated,
        // the meter just isn't answering (auto power-off, or unplugged at the
        // meter end). Without this an outage during an overload would be drawn
        // as one long band, claiming over-range for a stretch nothing was heard
        // in. Same threshold the "no response" notice uses.
        if count >= dmm_lib::stream::NO_RESPONSE_TIMEOUTS {
            self.mark_data_loss();
        }
        // Crossing the threshold is a failure, recorded once.
        if count == dmm_lib::stream::NO_RESPONSE_TIMEOUTS {
            // The log stays English.
            error!("UI: error: {}", no_response(&crate::l10n::english()));
            // What the threshold counts is timeouts, so the notice is a
            // timeout's.
            self.connection.last_error = Some(self.issue_from(dmm_lib::error::Error::Timeout));
        }
    }

    /// A reading from the meter, unless paused: into the capture, the graph
    /// and the display. The alarm breach it raises, if any, to be marked
    /// once the drain is done.
    fn on_measurement(&mut self, m: dmm_lib::measurement::Measurement) -> Option<PendingBreach> {
        self.connection.last_error = None;
        self.connection.waiting_timeouts = 0;
        // Before the pause check: a paused link has still answered.
        if !self.connection.has_read {
            self.note_first_reading(jiff::Timestamp::now());
        }
        self.connection.has_read = true;
        if self.connection.paused {
            return None;
        }

        self.give_trace_choice(&m.mode);
        let (m, filled) =
            self.capture
                .ingest(m, &self.transform, &mut self.graph, &self.connection);
        if filled {
            self.buffer_full_toast();
        }

        self.place_replay_marker(&m);
        // After the file's marker: a breach on the same reading adds its note
        // to that marker rather than pushing it on.
        let breach = self.check_alarm(&m);
        self.apply_replay_view(&m);
        // Specs are attached to each measurement by `Dmm::request_measurement`;
        // last_measurement.spec / .mode_spec is what render code reads.
        // Filled in from the frames before it when the meter sends a reading's
        // parts in frames of their own.
        let shown = self.held.fill_in(self.last_measurement.as_ref(), m);
        self.last_measurement = Some(shown);
        breach
    }

    /// A link's first reading, at `now`: an experimental meter this machine
    /// has not read before is noted, and one first read a few days ago has
    /// its capture asked for, unless that was dismissed.
    ///
    /// Only a meter on the bench counts, so neither a replay nor the mock;
    /// nor one that names another model than the entry opened, whose id
    /// would name the wrong meter in the command. `--replay-capture-ask`
    /// counts a replay's meter as one on the bench.
    fn note_first_reading(&mut self, now: jiff::Timestamp) {
        if self.source.replay.as_ref().is_some_and(|r| !r.asks_capture) {
            return;
        }
        let Some(meter) = &self.connection.meter else {
            return;
        };
        let (Some(device), Some(listing)) = (meter.device, meter.listing) else {
            return;
        };
        if meter.stability != Stability::Experimental
            || !device.requires_hardware
            || meter.named_other.is_some()
        {
            return;
        }
        match self.settings.capture_asks.get(device.id) {
            None => {
                // To the second, as the file's other times are.
                let first_used = jiff::Timestamp::from_second(now.as_second()).unwrap_or(now);
                let ask = CaptureAsk {
                    first_used,
                    dismissed: false,
                };
                self.settings
                    .capture_asks
                    .insert(device.id.to_string(), ask);
            }
            Some(ask) if ask.is_due(now) => self.connection.capture_ask = Some(listing),
            Some(_) => {}
        }
        // Noted under a clock that ran ahead, the ask would wait for the
        // clock to catch up: the wait starts over from now.
        if let Some(ask) = self.settings.capture_asks.get_mut(device.id)
            && ask.first_used > now
        {
            ask.first_used = now;
        }
    }
}

/// What the toast says when a command the user sent failed: `command`'s
/// subject, and the library's `error`, then what to pick when the meter is
/// another model than `picked`.
fn command_failed_toast(
    l10n: &Localizer,
    command: &RemoteCommand,
    error: &dmm_lib::error::Error,
    picked: Option<registry::Listing>,
) -> String {
    let remedy = match (Diagnosis::of(error, None, picked), command) {
        (Diagnosis::OtherMeter(choice), _) => Some(l10n.help().gui_choose_meter(choice, picked)),
        // A switch the meter refused or didn't take: the dial is the usual
        // reason, as dmm-cli's `set` says.
        (_, RemoteCommand::Select(setting, _))
            if matches!(error, dmm_lib::error::Error::CommandRejected(reason)
                if dmm_shared::help::dial_explains(reason)) =>
        {
            Some(l10n.help().switch_check_dial(setting.name()).into_owned())
        }
        _ => None,
    };
    let error = l10n.error(error);
    let failed = match command {
        RemoteCommand::Named(name) => {
            tr!(
                l10n,
                "connection-command-failed",
                command = *name,
                error = error
            )
        }
        RemoteCommand::Select(setting, _) => tr!(
            l10n,
            "connection-switch-failed",
            setting = setting.name(),
            error = error
        ),
    };
    match remedy {
        Some(remedy) => tr!(
            l10n,
            "connection-failed-then",
            failed = failed,
            remedy = remedy
        )
        .into_owned(),
        None => failed.into_owned(),
    }
}

/// What the log says once a meter has missed
/// [`dmm_lib::stream::NO_RESPONSE_TIMEOUTS`] reads in a row.
fn no_response(l10n: &dmm_shared::l10n::Localizer) -> String {
    let title = l10n.help().no_response();
    dmm_shared::tr!(l10n, "connection-no-response-check", title = title).into_owned()
}

#[cfg(test)]
mod tests;
