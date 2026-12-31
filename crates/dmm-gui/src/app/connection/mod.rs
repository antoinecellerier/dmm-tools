//! The link to a meter as the app holds it: its state, what the meter said
//! about itself, and the app's ends of the acquisition thread's channels.
//! [`channel`] is what passes between the two sides, [`thread`] the thread
//! itself; [`open`] starts and stops it, [`drain`] acts on what it sends, and
//! [`detected`] saves the meter it found.

pub(super) mod channel;
mod detected;
mod drain;
mod open;
#[cfg(test)]
pub(super) mod test_support;
pub(super) mod thread;

pub(super) use channel::{ConnectedMeter, DmmMessage, RemoteCommand, ThreadControl};

use dmm_lib::protocol::{Choice, MeterKeys, Setting, registry};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use super::connection_issue::ConnectionIssue;
use crate::display;

/// Connection state.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) enum ConnectionState {
    #[default]
    Disconnected,
    /// The acquisition thread is opening the meter: detecting it under
    /// Auto-detect, or connecting to the one picked. Not connected: nothing
    /// is identified yet, and a failure drops back to `Disconnected`.
    Connecting,
    Connected,
    Reconnecting,
}

impl ConnectionState {
    /// Whether a meter has answered on this connection: connected, or
    /// retrying a link that was up. Not while the first open runs.
    pub(super) fn is_linked(&self) -> bool {
        matches!(self, Self::Connected | Self::Reconnecting)
    }
}

/// The live link to a meter: its state, what the connected protocol told us
/// about itself, and the channels and flags shared with the acquisition
/// thread.
#[derive(Default)]
pub(super) struct Connection {
    pub(super) state: ConnectionState,
    /// What the connected meter told us about itself. Kept through a lost
    /// link until the reconnect reports afresh; `None` once the user
    /// disconnects, so under Auto-detect the next connect asks the cable
    /// again.
    pub(super) meter: Option<ConnectedMeter>,
    /// Values the meter can be switched to for each setting the readout
    /// draws, as last listed by the acquisition thread.
    pub(super) choices: SettingChoices,
    /// Acquisition is halted: the thread stops reading the meter, though
    /// device commands still reach it ([`super::App::set_paused`]). Not the
    /// live-view scroll-lock.
    pub(super) paused: bool,
    pub(super) last_error: Option<ConnectionIssue>,
    /// Consecutive timeout count (0 = not waiting).
    pub(super) waiting_timeouts: u32,
    /// A reading came in since the link came up: frames that won't read
    /// are then a noisy moment, not a wrong meter picked.
    pub(super) has_read: bool,
    /// Reconnect attempt count (0 = not reconnecting). Populated from the
    /// background thread while the state is `Reconnecting`.
    pub(super) reconnect_attempt: u32,
    /// The last reconnect attempt's failure, if any, worded where it is
    /// shown.
    pub(super) reconnect_last_error: Option<dmm_lib::error::Error>,
    /// The last reconnect attempt found another cable, not this session's.
    pub(super) waiting_for_own_cable: bool,
    /// The acquisition thread's channels; `None` while none runs.
    pub(super) worker: Option<Worker>,
    /// The message channel of the last thread stopped, which may still be
    /// finishing an open: the next thread waits for it to close before
    /// opening, and quitting waits for it too.
    stopping: Option<mpsc::Receiver<DmmMessage>>,
    /// [`ConnectedMeter::read_wait`] of the last thread stopped; `None` when
    /// it had identified no meter.
    stopping_read_wait: Option<Duration>,
    /// Reconnect on next frame (device selection changed while connected).
    pub(super) needs_reconnect: bool,
    /// The replay handed out its last frame; nothing more will come until
    /// the next connect.
    pub(super) ended: bool,
    /// The acquisition thread was told no meter, so every open, reconnects
    /// included, identifies whichever meter answers.
    pub(super) detecting: bool,
    /// What to tell the user about readings arriving two at a time, until
    /// dismissed or the link goes ([`super::App::late_readings`]).
    pub(super) late_readings: Option<dmm_lib::transport::LateReadings>,
    /// The experimental meter on this link whose capture is asked for, by
    /// the row it goes by, until dismissed or the link goes
    /// ([`super::App::capture_ask`]). Decided at the link's first reading.
    pub(super) capture_ask: Option<registry::Listing>,
}

impl Connection {
    /// Stop the acquisition thread and forget everything about the link.
    /// Nothing is connected, so nothing is identified: under Auto-detect the
    /// next connect asks the cable again. The waiting count goes too: only a
    /// reading or a link transition clears it otherwise, and there won't be
    /// one.
    /// Only the error that ended the link, a pending reconnect and the
    /// stopped thread's channel survive.
    fn hang_up(&mut self) {
        let (stopping, stopping_read_wait) = match self.worker.take() {
            Some(worker) => (
                Some(worker.stop()),
                // One still opening may be waiting for the thread before it.
                self.meter
                    .as_ref()
                    .map(|m| m.read_wait)
                    .or(self.stopping_read_wait),
            ),
            None => (self.stopping.take(), self.stopping_read_wait),
        };
        *self = Self {
            last_error: self.last_error.take(),
            needs_reconnect: self.needs_reconnect,
            stopping,
            stopping_read_wait,
            ..Self::default()
        };
    }

    /// The link went down and the acquisition thread is retrying it. What
    /// described that link goes with it: its waiting count, the notice it
    /// raised (a frame it couldn't read, a meter gone quiet) and its late
    /// readings notice. The choice lists stay, drawn as labels until the
    /// link is back ([`super::App::readouts`]), so the readout keeps its place.
    fn link_lost(&mut self) {
        self.state = ConnectionState::Reconnecting;
        self.waiting_timeouts = 0;
        self.last_error = None;
        self.late_readings = None;
        self.capture_ask = None;
    }

    /// A link is up, first or again: nothing of the one before it stands.
    /// The dial may be anywhere, so the choices go until the thread lists
    /// them with its first reading; the link says again if its readings
    /// come in pairs; and the error and the reconnect progress are over.
    fn link_up(&mut self) {
        self.state = ConnectionState::Connected;
        self.choices.clear();
        self.waiting_timeouts = 0;
        self.has_read = false;
        self.late_readings = None;
        self.capture_ask = None;
        self.last_error = None;
        self.reconnect_attempt = 0;
        self.reconnect_last_error = None;
        self.waiting_for_own_cable = false;
    }

    /// What the readout dropdowns offer: the listed choices, and the
    /// meter's function keys.
    pub(super) fn readouts(&self) -> display::ReadoutChoices<'_> {
        display::ReadoutChoices {
            mode: &self.choices.mode,
            range: &self.choices.range,
            keys: self.meter_keys().functions,
            plain: false,
        }
    }

    /// The registry entry actually connected — the one the user named, or
    /// the one detection settled on. `None` while nothing is connected.
    pub(super) fn detected(&self) -> Option<&'static registry::SelectableDevice> {
        self.meter.as_ref().and_then(|m| m.device)
    }

    /// The row the connected meter goes by ([`ConnectedMeter::listing`]).
    pub(super) fn listing(&self) -> Option<registry::Listing> {
        self.meter.as_ref().and_then(|m| m.listing)
    }

    /// How far the connected protocol is verified; `Verified` while nothing
    /// is connected, so no badge shows.
    pub(super) fn stability(&self) -> dmm_lib::protocol::Stability {
        self.meter
            .as_ref()
            .map_or(dmm_lib::protocol::Stability::Verified, |m| m.stability)
    }

    /// What the meter is answering over. `None` while disconnected, and for
    /// the mock.
    pub(super) fn link(&self) -> Option<dmm_lib::transport::Link> {
        self.meter.as_ref().and_then(|m| m.link)
    }

    /// Commands the connected protocol supports; none while disconnected.
    pub(super) fn supported_commands(&self) -> &[&'static str] {
        self.meter
            .as_ref()
            .map_or(&[], |m| m.supported_commands.as_slice())
    }

    /// The connected protocol's function and context keys; none while
    /// disconnected.
    pub(super) fn meter_keys(&self) -> MeterKeys {
        self.meter
            .as_ref()
            .map_or(MeterKeys::NONE, |m| m.meter_keys)
    }
}

/// The choice lists the readout dropdowns draw, one per setting the
/// acquisition thread lists. Adding a setting is a field and two match arms.
#[derive(Default)]
pub(super) struct SettingChoices {
    mode: Vec<Choice>,
    range: Vec<Choice>,
}

impl SettingChoices {
    /// Store the list the acquisition thread sent for `setting`. Settings the
    /// readout does not draw are dropped rather than kept unused.
    pub(super) fn set(&mut self, setting: Setting, choices: Vec<Choice>) {
        match setting {
            Setting::Mode => self.mode = choices,
            Setting::Range => self.range = choices,
            _ => {}
        }
    }

    /// Forget every list — the dial may be anywhere by the time the meter is
    /// back, so nothing here survives a connect or a disconnect.
    pub(super) fn clear(&mut self) {
        self.mode.clear();
        self.range.clear();
    }
}

/// The app's ends of a running acquisition thread's channels, set up
/// together on Connect and dropped together on Disconnect.
pub(super) struct Worker {
    rx: mpsc::Receiver<DmmMessage>,
    ctrl_tx: mpsc::Sender<ThreadControl>,
    /// Stop request, readable without consuming a channel message so the
    /// acquisition thread's pacing sleep can bail out on it mid-tick.
    stop_flag: Arc<AtomicBool>,
    cmd_tx: mpsc::Sender<RemoteCommand>,
    /// Raised after every control message and command, so the thread's wait
    /// for the next reading ends and it acts on them at once. Send through
    /// [`Self::control`] and [`Self::command`], which raise it.
    wake: Arc<AtomicBool>,
    /// Raised by the thread when it asks for a frame to draw a reading, and
    /// cleared here before the readings are taken ([`Self::take_frame`]).
    frame_asked: Arc<AtomicBool>,
}

impl Worker {
    /// Raise the stop flag, then hang up: the thread may be mid-sleep, and the
    /// flag is what cuts that short; dropping the control sender ends any
    /// wait on the channel and the loop itself. The message receiver comes
    /// back, for a caller that waits for the thread to end.
    fn stop(self) -> mpsc::Receiver<DmmMessage> {
        self.stop_flag.store(true, Ordering::Relaxed);
        self.rx
    }

    /// Hand the thread a control message, and wake it to apply it.
    pub(super) fn control(&self, msg: ThreadControl) {
        let _ = self.ctrl_tx.send(msg);
        self.raise_wake();
    }

    /// Hand the thread a command for the meter, and wake it to send it.
    pub(super) fn command(&self, cmd: RemoteCommand) {
        let _ = self.cmd_tx.send(cmd);
        self.raise_wake();
    }

    /// After the send, and `SeqCst`, as the thread's `swap` that clears it:
    /// the thread clears, then drains, so a message sent before this raise
    /// is either drained or still waking it.
    fn raise_wake(&self) {
        self.wake.store(true, Ordering::SeqCst);
    }

    /// Tell the thread this frame is taking the readings sent so far, so the
    /// next one asks for a frame of its own. Before the channel is read, and
    /// `SeqCst`, as the thread's `swap` after its send: a reading sent after
    /// this either is read by this frame or asks for the next.
    fn take_frame(&self) {
        self.frame_asked.store(false, Ordering::SeqCst);
    }

    /// A worker with no thread behind it, and where the commands handed to
    /// it for the meter come out.
    #[cfg(test)]
    pub(super) fn taking_commands() -> (Self, mpsc::Receiver<RemoteCommand>) {
        let (cmd_tx, commands) = mpsc::channel();
        let worker = Self {
            cmd_tx,
            ..Self::reading(mpsc::channel().1)
        };
        (worker, commands)
    }

    /// A worker that only hands over messages: its control and command
    /// channels lead nowhere.
    #[cfg(test)]
    pub(super) fn reading(rx: mpsc::Receiver<DmmMessage>) -> Self {
        Self {
            rx,
            ctrl_tx: mpsc::channel().0,
            stop_flag: Arc::default(),
            cmd_tx: mpsc::channel().0,
            wake: Arc::default(),
            frame_asked: Arc::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::{app, connected};
    use super::*;
    use crate::app::connection_issue::NoticeKind;
    use dmm_lib::measurement::{MeasuredValue, Measurement};
    use dmm_lib::protocol::Stability;

    /// A reading says the link reads, so a frame that won't read after it is
    /// a noisy moment, not a wrong pick; a new link, first or again, starts
    /// over.
    #[test]
    fn a_reading_marks_the_link_as_read_until_the_next_link() {
        let mut app = app("ut61eplus", false);
        app.connection.state = ConnectionState::Connected;
        assert!(!app.connection.has_read);
        let reading = Measurement::test_fixture(
            MeasuredValue::Normal(1.0),
            "V",
            dmm_lib::flags::StatusFlags::default(),
        );
        app.deliver(DmmMessage::Measurement(reading));
        assert!(app.connection.has_read);
        app.connection.link_up();
        assert!(!app.connection.has_read);
    }

    /// A lost link stops the waiting notice it was counting towards: the top
    /// bar says Reconnecting, and a count frozen beside it said the meter
    /// was being waited for. The link coming back starts the count afresh.
    #[test]
    fn a_lost_link_ends_the_wait_for_the_meter() {
        let mut app = app("ut61eplus", false);
        app.deliver(connected("ut61eplus", Stability::Verified, 0));
        app.deliver(DmmMessage::WaitingForMeter(2));
        assert_eq!(
            app.connection_notice().map(|n| n.kind),
            Some(NoticeKind::Waiting)
        );
        app.deliver(DmmMessage::Disconnected(dmm_lib::error::Error::LinkLost));
        assert_eq!(app.connection_notice().map(|n| n.kind), None);

        // Nor does the notice the old link raised.
        app.deliver(connected("ut61eplus", Stability::Verified, 0));
        app.deliver(DmmMessage::WaitingForMeter(
            dmm_lib::stream::NO_RESPONSE_TIMEOUTS,
        ));
        assert_eq!(
            app.connection_notice().map(|n| n.kind),
            Some(NoticeKind::NoResponse)
        );
        app.deliver(DmmMessage::Disconnected(dmm_lib::error::Error::LinkLost));
        assert_eq!(app.connection_notice().map(|n| n.kind), None);

        app.connection.waiting_timeouts = 2;
        app.deliver(connected("ut61eplus", Stability::Verified, 0));
        assert_eq!(app.connection.waiting_timeouts, 0);
    }

    /// While the link is being retried the readouts take no pick: one would
    /// wait for the meter and reach whatever answered, with its dial wherever
    /// it was by then. They stay drawn where they were, as labels.
    #[test]
    fn the_readouts_take_no_pick_while_reconnecting() {
        let mut app = app("ut61eplus", false);
        app.deliver(connected("ut61eplus", Stability::Verified, 0));
        let choice = |id, label: &'static str, current| dmm_lib::protocol::Choice {
            id,
            label: label.into(),
            current,
        };
        app.deliver(DmmMessage::Choices(
            dmm_lib::protocol::Setting::Range,
            vec![choice(0, "Auto", true), choice(1, "22V", false)],
        ));
        assert!(!app.readouts().plain);

        app.deliver(DmmMessage::Disconnected(dmm_lib::error::Error::LinkLost));
        let readouts = app.readouts();
        assert!(readouts.plain, "no pick while reconnecting");
        assert_eq!(readouts.range.len(), 2, "the readout keeps its place");

        app.deliver(connected("ut61eplus", Stability::Verified, 0));
        let readouts = app.readouts();
        assert!(!readouts.plain);
        assert!(readouts.range.is_empty(), "listed again by the new link");
    }

    /// The notice for readings arriving in pairs stays until the link goes:
    /// its command names that link, and a new link says so again itself.
    #[test]
    fn the_late_readings_notice_lasts_as_long_as_its_link() {
        let notice = || dmm_lib::transport::LateReadings {
            command: Some("sudo hcitool lecup --handle 2048".to_string()),
            ..dmm_lib::transport::LateReadings::plain()
        };
        let mut app = app("ut61eplus", false);
        app.deliver(DmmMessage::LateReadings(notice()));
        assert_eq!(app.connection.late_readings, Some(notice()));
        app.deliver(DmmMessage::Disconnected(dmm_lib::error::Error::LinkLost));
        assert_eq!(app.connection.late_readings, None, "the link went");

        app.deliver(DmmMessage::LateReadings(notice()));
        app.disconnect();
        assert_eq!(app.connection.late_readings, None, "disconnected");
    }

    /// A Sample interval picked while connected goes to the running session
    /// at once, with no reconnect.
    #[test]
    fn a_new_sample_interval_reaches_the_session() {
        let mut app = app("ut61eplus", false);
        let (tx, rx) = mpsc::channel();
        app.connection.worker = Some(Worker {
            ctrl_tx: tx,
            ..Worker::reading(mpsc::channel().1)
        });
        app.settings.sample_interval_ms = 1000;
        app.apply_sample_interval();
        assert!(matches!(
            rx.try_recv(),
            Ok(ThreadControl::SetInterval(1000))
        ));
    }
}
