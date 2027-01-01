//! Why the GUI has no readings to show: the failure the acquisition thread
//! reported, classified once as it arrives ([`Diagnosis`]) and kept whole,
//! and the notice worded from it for the reading column on every frame, so
//! a language switch reaches it — text only; `app/notices.rs` and the big meter
//! draw it.

use dmm_lib::protocol::registry;
use dmm_lib::text::TextKind;
use dmm_lib::transport::Link;
use dmm_shared::export::escape_controls;
pub(super) use dmm_shared::help::SetupSection;
use dmm_shared::help::{ConnectedAdapters, Diagnosis, LinksSearched, connected_adapters};
use dmm_shared::l10n::{Localizer, link_key};
use dmm_shared::reopen::SeveralCables;
use dmm_shared::tr;

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};

use super::{App, ConnectionState};

/// Why the GUI currently has no readings to show.
///
/// Held as data and worded where it is drawn, in the language of that frame.
#[derive(Debug)]
pub(crate) enum ConnectionIssue {
    /// The library failed: which help that gets, and the error, whose own
    /// words (the stack's, the selector `--adapter` named) the notice quotes.
    /// Opening failures, a meter gone quiet, data that could not be read.
    Lib {
        diagnosis: Diagnosis,
        error: dmm_lib::error::Error,
        /// What the bus held, for an `--adapter` that matched nothing:
        /// listing it walks every HID device, far too heavy for the paint
        /// path, so it is listed once, when the error arrives.
        adapters: Option<ConnectedAdapters>,
        /// The unsupported instruments the bus held when a Connect found no
        /// meter, one line each.
        instruments: Vec<String>,
    },
    /// A lost link with nothing to say which cable is this meter's. Held as
    /// the reason, and worded where it is drawn.
    SeveralCables(SeveralCables),
    /// A lost link stayed down past the reconnect limit, its last attempt
    /// skipped for another cable plugged in: there is no error to show.
    GaveUp,
    /// The acquisition thread ended without saying why.
    Stopped,
    /// The acquisition thread panicked, with the panic's own text, or could
    /// not be started. The text stays English; the lead-in is worded where
    /// it is drawn.
    Internal(String),
}

/// Which connection notice is on screen.
///
/// Not derived from the text, which the waiting notice changes every timeout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum NoticeKind {
    Detecting,
    Waiting,
    /// A replay played to its last frame.
    Ended,
    /// Nothing on the USB bus, which is the only link that was searched.
    UsbNotFound,
    /// Nothing on either link.
    NoMeterFound,
    /// Nothing at the Bluetooth address `--adapter` named.
    BluetoothNotFound,
    /// The adapter at that address would not connect, or the stack could
    /// not search for a meter with the radio built in.
    BluetoothUnreachable,
    /// Nothing in range carried the name of a meter with the radio built in.
    BluetoothOnlyNotFound,
    /// A meter with the radio built in, and the radio was not searched.
    BluetoothNotSearched,
    AdapterNotFound,
    NotIdentified,
    NoResponse,
    /// The meter answered with data that could not be read.
    BadData,
    /// A lost link that nothing says which cable to reopen on.
    SeveralCables,
    /// A lost link that stayed down past the reconnect limit.
    GaveUp,
    /// Any other failure: a fixed title, the error itself in the body.
    Failed,
}

/// What the reading column has to say about why there is nothing to show,
/// in pieces, so a layout can render as much of it as it has room for.
pub(super) struct ConnectionNotice {
    pub(super) kind: NoticeKind,
    /// One line naming the problem.
    pub(super) title: String,
    /// The steps to try, one section per link, each drawn under its own bold
    /// label. Empty for a notice that is about no link in particular.
    pub(super) sections: Vec<SetupSection>,
    /// The prose under them, or the whole of a sectionless notice's steps.
    /// Several hard-wrapped lines; empty while detection is still running,
    /// where there is nothing to do but wait.
    pub(super) body: String,
    /// The support-level feedback link, as `(text, url)`.
    pub(super) feedback_link: Option<(String, String)>,
    /// The unsupported instruments on USB, when no meter was found.
    pub(super) unsupported: Option<Unsupported>,
}

/// The unsupported test instruments a Connect that found no meter saw on
/// USB: the user's meter may be one.
pub(super) struct Unsupported {
    /// One line each, as [`dmm_shared::help::unsupported_instruments`]
    /// gives them. Never empty.
    pub(super) instruments: Vec<String>,
    /// Whether they are drawn above the steps: under Auto-detect. A meter
    /// picked in Settings is probably just off, and the instrument a scope
    /// that is always plugged in, so its steps come first.
    pub(super) leads: bool,
}

impl Unsupported {
    /// The instruments as text, for the big-meter modes' tooltip, where the
    /// link to report one can't be clicked and is left out.
    fn text(&self, l10n: &Localizer) -> String {
        let help = l10n.help();
        let mut out = help.unsupported_heading().into_owned();
        for instrument in &self.instruments {
            out.push_str("\n  ");
            out.push_str(instrument);
        }
        for line in [help.unsupported_question(), help.unsupported_help()] {
            out.push('\n');
            out.push_str(&line);
        }
        out
    }

    /// A new issue on GitHub with everything known filled in, for the user
    /// to name the model and submit. In English in every language, as the
    /// tracker is.
    pub(super) fn report_url(&self) -> String {
        let title = match self.instruments.as_slice() {
            [one] => format!("Unsupported USB instrument: {one}"),
            _ => "Unsupported USB instruments".to_string(),
        };
        // The names are the devices' own text: indented, Markdown takes it
        // as code, so an `@name` in one mentions nobody.
        let lines: String = self
            .instruments
            .iter()
            .map(|line| format!("    {line}\n"))
            .collect();
        let body = format!(
            "Which model is it?\n\n\n\nFound on USB:\n\n{lines}\ndmm-gui {}, {} {}\n",
            crate::version_label(),
            std::env::consts::OS,
            std::env::consts::ARCH,
        );
        let encoded = |text: &str| utf8_percent_encode(text, NON_ALPHANUMERIC).to_string();
        format!(
            "{}?title={}&body={}",
            dmm_shared::help::new_issue_url(),
            encoded(&title),
            encoded(&body)
        )
    }
}

impl ConnectionNotice {
    /// A notice with no sections and no feedback link: a title and its prose.
    fn plain(kind: NoticeKind, title: String, body: String) -> Self {
        Self {
            kind,
            title,
            sections: Vec::new(),
            body,
            feedback_link: None,
            unsupported: None,
        }
    }

    /// Everything under the title as one string, for the big-meter modes:
    /// they have room for the title alone and hand this to a tooltip.
    pub(super) fn help_text(&self, l10n: &Localizer) -> String {
        let mut parts: Vec<String> = self
            .sections
            .iter()
            .map(|section| l10n.help().section_text(section))
            .collect();
        parts.push(self.body.clone());
        if let Some(found) = &self.unsupported {
            let at = if found.leads { 0 } else { parts.len() };
            parts.insert(at, found.text(l10n));
        }
        parts.join("\n\n")
    }
}

impl ConnectionIssue {
    /// Classify an error the acquisition thread hands over whole, once, as it
    /// arrives. `adapter` is the `--adapter` value the open was given, and
    /// `selected` the meter picked in Settings ([`Diagnosis::of`]).
    pub(super) fn from_error(
        error: dmm_lib::error::Error,
        adapter: Option<&str>,
        selected: Option<registry::Listing>,
    ) -> Self {
        let diagnosis = Diagnosis::of(&error, adapter, selected);
        let adapters = (diagnosis == Diagnosis::AdapterNotFound).then(connected_adapters);
        Self::Lib {
            diagnosis,
            error,
            adapters,
            instruments: Vec::new(),
        }
    }

    /// The same with the unsupported instruments the open saw on USB.
    pub(super) fn with_instruments(mut self, found: Vec<String>) -> Self {
        if let Self::Lib { instruments, .. } = &mut self {
            *instruments = found;
        }
        self
    }

    /// `error` as it arrives from a session with nothing picked and no
    /// `--adapter`.
    #[cfg(test)]
    pub(super) fn of(error: dmm_lib::error::Error) -> Self {
        Self::from_error(error, None, None)
    }

    /// Which help a library failure gets; `None` for the GUI's own issues.
    #[cfg(test)]
    pub(super) fn diagnosis(&self) -> Option<&Diagnosis> {
        match self {
            Self::Lib { diagnosis, .. } => Some(diagnosis),
            _ => None,
        }
    }
}

/// Build the "adapter not found" help: what `--adapter` named, and what the
/// bus held when the error arrived. The list is a snapshot either way — the
/// user has to restart with a different `--adapter` to act on it.
fn adapter_not_found_help(
    l10n: &Localizer,
    selector: &str,
    adapters: &ConnectedAdapters,
) -> String {
    let mut msg = tr!(l10n, "connection-adapter-not-matched", selector = selector).into_owned();
    msg.push_str("\n\n");
    msg.push_str(&l10n.help().adapter_lines(adapters).join("\n"));
    if adapters.offers_choice() {
        msg.push_str("\n\n");
        msg.push_str(&tr!(l10n, "connection-adapter-restart"));
    }
    if let Some(hint) = l10n.help().colonless_address_hint(selector) {
        msg.push_str("\n\n");
        msg.push_str(&hint);
    }
    msg
}

/// Build the "nothing answered" help: what the user can switch on, for every
/// meter that could have been behind that bridge.
///
/// The meters come grouped by their steps, as the CLI lists them
/// ([`dmm_shared::help::activation_groups`]).
fn not_identified_help(l10n: &Localizer, bridge: &str, built_in_radio: bool) -> String {
    let link = link_key(Some(Link::of_bridge(bridge)), built_in_radio);
    let mut msg = tr!(l10n, "connection-not-identified", link = link).into_owned();
    msg.push('\n');
    for (steps, names) in dmm_shared::help::activation_groups(&dmm_lib::devices_on_bridge(bridge)) {
        let names: Vec<std::borrow::Cow<'_, str>> = names
            .into_iter()
            .map(|name| l10n.label(TextKind::Model, name))
            .collect();
        msg.push('\n');
        msg.push_str(&names.join(", "));
        msg.push('\n');
        msg.push_str(&l10n.label(TextKind::Activation, steps));
        msg.push('\n');
    }
    msg.push('\n');
    msg.push_str(&tr!(l10n, "connection-not-identified-report"));
    msg.push('\n');
    msg
}

impl App {
    /// What the session currently has to say about why there are no readings,
    /// or `None` when there is nothing to report.
    ///
    /// Split from the rendering because the big-meter modes cannot draw all of
    /// it: with the reading scaled to fill the window there is no room below
    /// it, so they put `title` where the reading's placeholder goes and hand
    /// `body` to a tooltip. The normal layouts still draw every piece.
    pub(super) fn connection_notice(&self) -> Option<ConnectionNotice> {
        let l10n = self.l10n.as_ref();
        let notice = ConnectionNotice::plain;

        // The probe is still running: the thread was told no meter, and
        // neither a connection nor a failure has come back yet. It spends up to a
        // couple of seconds giving each family its turn to answer, and an
        // empty column for that long reads as a hang.
        if self.connection.detecting
            && self.connection.state == ConnectionState::Connecting
            && self.connection.last_error.is_none()
        {
            return Some(notice(
                NoticeKind::Detecting,
                tr!(l10n, "connection-detecting").into_owned(),
                String::new(),
            ));
        }

        // The reading on screen is the recording's last, and stays: nothing
        // more is coming, which a trace that just stops would not say. Worded
        // for a Connect after the end too, which ends again at once.
        if self.connection.ended {
            return Some(notice(
                NoticeKind::Ended,
                tr!(l10n, "connection-ended").into_owned(),
                String::new(),
            ));
        }

        // Show waiting indicator before error threshold
        if self.connection.waiting_timeouts > 0 && self.connection.last_error.is_none() {
            // A stretch of the recording with nothing in it, which no meter
            // and no cable can be asked about. Said plainly and left there:
            // the file plays on by itself once the gap is over.
            if self.source.replay.is_some() {
                return Some(notice(
                    NoticeKind::Waiting,
                    tr!(l10n, "connection-no-frames").into_owned(),
                    String::new(),
                ));
            }
            let dots = ".".repeat((self.connection.waiting_timeouts as usize % 4) + 1);
            // Padded to a fixed field: in the big meter this title is measured
            // to fit the window, and a line that grows and shrinks four times
            // a second would either re-fit on every dot or overflow by three
            // characters. The padding is invisible either way.
            let title = tr!(l10n, "connection-waiting", dots = format!("{dots:<4}")).into_owned();
            // Under Auto-detect there is no selection to check, so the hint is
            // the other two things that make a quiet meter talk. With a family
            // selected the way out is named too: the value may have been saved
            // by a detected connect rather than picked, and the user swapping
            // meters has no reason to connect the silence to it.
            let body = if self.selected_device().is_some() {
                tr!(l10n, "connection-waiting-check-selection")
            } else {
                tr!(l10n, "connection-waiting-switch-on")
            };
            return Some(notice(NoticeKind::Waiting, title, body.into_owned()));
        }

        let issue = self.connection.last_error.as_ref()?;
        Some(self.issue_notice(issue))
    }

    /// The notice for a link that went down and is being retried, where no
    /// top bar says so: the last reading would pass for live.
    pub(super) fn reconnecting_notice(&self) -> Option<ConnectionNotice> {
        (self.connection.state == ConnectionState::Reconnecting).then(|| {
            ConnectionNotice::plain(
                NoticeKind::Waiting,
                tr!(self.l10n, "top-bar-reconnecting").into_owned(),
                self.reconnecting_hover(),
            )
        })
    }

    /// The notice for a connection that failed, one arm per issue: a new
    /// variant has to say what it shows before this compiles.
    fn issue_notice(&self, issue: &ConnectionIssue) -> ConnectionNotice {
        let l10n = self.l10n.as_ref();
        let notice = ConnectionNotice::plain;
        match issue {
            ConnectionIssue::Lib {
                diagnosis,
                error,
                adapters,
                instruments,
            } => self.lib_notice(diagnosis, error, adapters.as_ref(), instruments),
            ConnectionIssue::SeveralCables(several) => notice(
                NoticeKind::SeveralCables,
                tr!(l10n, "connection-several-cables").into_owned(),
                l10n.help().sentences(
                    &l10n.help().several_cables(*several),
                    &tr!(l10n, "connection-several-cables-action"),
                ),
            ),
            ConnectionIssue::GaveUp => notice(
                NoticeKind::GaveUp,
                tr!(l10n, "connection-several-cables").into_owned(),
                format!(
                    "{}\n\n{}",
                    l10n.help().reconnect_gave_up(),
                    tr!(l10n, "connection-click-connect")
                ),
            ),
            ConnectionIssue::Stopped => notice(
                NoticeKind::Failed,
                tr!(l10n, "connection-failed").into_owned(),
                format!(
                    "{}\n\n{}",
                    tr!(l10n, "connection-acquisition-stopped"),
                    tr!(l10n, "connection-click-connect")
                ),
            ),
            ConnectionIssue::Internal(detail) => notice(
                NoticeKind::Failed,
                tr!(l10n, "connection-failed").into_owned(),
                format!(
                    "{}\n\n{}",
                    tr!(
                        l10n,
                        "connection-internal-error",
                        detail = escape_controls(detail).into_owned()
                    ),
                    tr!(l10n, "connection-click-connect")
                ),
            ),
        }
    }

    /// The notice for a library failure, one arm per [`Diagnosis`], worded
    /// from `error` where the error has the words.
    fn lib_notice(
        &self,
        diagnosis: &Diagnosis,
        error: &dmm_lib::error::Error,
        adapters: Option<&ConnectedAdapters>,
        instruments: &[String],
    ) -> ConnectionNotice {
        let l10n = self.l10n.as_ref();
        let notice = ConnectionNotice::plain;
        match diagnosis {
            Diagnosis::NotFound { bluetooth_searched } => {
                // Nothing answered on the links the open path searched. The
                // sections come from the library so the CLI's help and this panel
                // stay the same advice; only the closing line is the GUI's, since
                // the CLI has no Connect button.
                // The radio skipped only for its switch: say where it is.
                let hint = l10n.help().gui_bluetooth_off_hint();
                let links = if !*bluetooth_searched
                    && dmm_shared::help::bluetooth_switched_off(
                        self.settings.shared.bluetooth,
                        self.settings.overrides.adapter.as_deref(),
                        self.selected_device(),
                    ) {
                    LinksSearched::UsbBluetoothOff {
                        hint: &hint,
                        own: self
                            .selected_device()
                            .filter(|device| device.has_built_in_bluetooth())
                            .map(|device| device.activation_instructions),
                    }
                } else {
                    match self
                        .selected_device()
                        .filter(|device| device.has_built_in_bluetooth())
                        .map(|device| device.activation_instructions)
                        .filter(|_| *bluetooth_searched)
                    {
                        Some(activation) => LinksSearched::UsbAndBluetooth {
                            own: Some(activation),
                        },
                        None => LinksSearched::from_usb_failure(*bluetooth_searched),
                    }
                };
                ConnectionNotice {
                    kind: if *bluetooth_searched {
                        NoticeKind::NoMeterFound
                    } else {
                        NoticeKind::UsbNotFound
                    },
                    title: l10n.help().not_found_title(&links),
                    sections: l10n.help().sections(&links),
                    body: self.then_click_connect(self.selected_meter_line(false)),
                    feedback_link: self.feedback_link(),
                    unsupported: (!instruments.is_empty()).then(|| Unsupported {
                        instruments: instruments.to_vec(),
                        leads: self.selected_device().is_none(),
                    }),
                }
            }
            Diagnosis::BluetoothOnlyNotFound { model, activation } => {
                // The same notice, on the radio alone and with the meter's own
                // steps: it has no cable, and no adapter to wake.
                let links = LinksSearched::BluetoothOnly { model, activation };
                ConnectionNotice {
                    kind: NoticeKind::BluetoothOnlyNotFound,
                    title: l10n.help().not_found_title(&links),
                    sections: l10n.help().sections(&links),
                    body: self.then_click_connect(self.selected_meter_line(true)),
                    feedback_link: self.feedback_link(),
                    unsupported: None,
                }
            }
            Diagnosis::BluetoothOnlyUnreachable { model, activation } => ConnectionNotice {
                kind: NoticeKind::BluetoothUnreachable,
                title: l10n.error(error),
                sections: l10n
                    .help()
                    .sections(&LinksSearched::BluetoothOnly { model, activation }),
                body: tr!(l10n, "connection-click-connect").into_owned(),
                feedback_link: None,
                unsupported: None,
            },
            Diagnosis::BluetoothNotSearched { model, miss } => {
                // By the name it was picked by, which the error doesn't carry.
                let error = l10n.bluetooth_only(model, *miss);
                let message = match miss {
                    // The remedy is the GUI's own switch; the library's
                    // sentence names none.
                    dmm_lib::error::BluetoothOnlyMiss::SwitchedOff => tr!(
                        l10n,
                        "connection-bluetooth-not-searched-off",
                        error = error.as_str(),
                        hint = l10n.help().gui_bluetooth_off_hint()
                    ),
                    _ => tr!(
                        l10n,
                        "connection-bluetooth-not-searched-why",
                        error = error.as_str()
                    ),
                };
                notice(
                    NoticeKind::BluetoothNotSearched,
                    tr!(l10n, "connection-bluetooth-not-searched").into_owned(),
                    message.into_owned(),
                )
            }
            // The device chosen in Settings, by the name it was chosen by.
            // What was searched is what any open searches: the cables, then
            // the radio, for that device alone.
            Diagnosis::NothingAtAddress { address }
                if let Some(chosen) = self.chosen_at(address) =>
            {
                let links = self.links_with_chosen_device();
                ConnectionNotice {
                    kind: NoticeKind::BluetoothNotFound,
                    title: tr!(
                        l10n,
                        "connection-chosen-not-heard",
                        name = chosen.name.as_str()
                    )
                    .into_owned(),
                    sections: l10n.help().sections(&links),
                    body: tr!(l10n, "connection-click-connect").into_owned(),
                    feedback_link: None,
                    unsupported: None,
                }
            }
            Diagnosis::NothingAtAddress { address } => {
                let links = LinksSearched::BluetoothAt(address);
                ConnectionNotice {
                    kind: NoticeKind::BluetoothNotFound,
                    title: l10n.help().not_found_title(&links),
                    sections: l10n.help().sections(&links),
                    // The GUI cannot scan, so the way back in is a restart with
                    // the address the scan printed.
                    body: tr!(l10n, "connection-restart-with-address").into_owned(),
                    feedback_link: None,
                    unsupported: None,
                }
            }
            // The chosen device, found but not linked: the stack's own words,
            // over the steps of the links that open searched.
            Diagnosis::AdapterUnreachable { address } if self.chosen_at(address).is_some() => {
                ConnectionNotice {
                    kind: NoticeKind::BluetoothUnreachable,
                    title: l10n.error(error),
                    sections: l10n.help().sections(&self.links_with_chosen_device()),
                    body: tr!(l10n, "connection-click-connect").into_owned(),
                    feedback_link: None,
                    unsupported: None,
                }
            }
            // Found, or remembered, but the link would not come up: the
            // stack's own words first, then the steps that wake an adapter.
            Diagnosis::AdapterUnreachable { address } => ConnectionNotice {
                kind: NoticeKind::BluetoothUnreachable,
                title: l10n.error(error),
                sections: l10n.help().sections(&LinksSearched::BluetoothAt(address)),
                body: tr!(l10n, "connection-click-connect").into_owned(),
                feedback_link: None,
                unsupported: None,
            },
            Diagnosis::AdapterNotFound => {
                let selector = l10n.adapter_named(error).unwrap_or_default();
                // `from_error` lists the bus for this diagnosis; only an
                // issue built some other way could have no list.
                let unlisted = ConnectedAdapters::Unavailable;
                notice(
                    NoticeKind::AdapterNotFound,
                    tr!(l10n, "connection-adapter-not-found").into_owned(),
                    adapter_not_found_help(l10n, &selector, adapters.unwrap_or(&unlisted)),
                )
            }
            // The link is fine and the probe ran; nothing on the far end
            // spoke a protocol we know. Which link it was is in the body —
            // the title stays one string per notice, which the big meter draws
            // as a line under the reading.
            Diagnosis::NotIdentified {
                bridge,
                built_in_radio,
            } => notice(
                NoticeKind::NotIdentified,
                l10n.help().no_meter_answered().into_owned(),
                not_identified_help(l10n, bridge, *built_in_radio),
            ),
            Diagnosis::NoResponse => {
                // The link is up but the meter is not responding.
                // The meter this session is talking about: the one picked, or the
                // one detection found. Under Auto-detect, before anything answered,
                // there is neither a model to name nor steps to give.
                // Name the link the session is on: "adapter" now reads as the
                // Bluetooth one, and over a cable it never was one.
                let built_in_radio = self
                    .active_device()
                    .is_some_and(|d| d.has_built_in_bluetooth());
                let link = link_key(self.connection.link(), built_in_radio);
                let instructions = match self.active_listing() {
                    Some(meter) => tr!(
                        l10n,
                        "connection-no-response",
                        link = link,
                        model = l10n.label(TextKind::Model, meter.display_name()),
                        steps =
                            l10n.label(TextKind::Activation, meter.device.activation_instructions)
                    ),
                    None => tr!(l10n, "connection-no-response-auto"),
                }
                .into_owned();
                notice(
                    NoticeKind::NoResponse,
                    l10n.help().no_response().into_owned(),
                    instructions,
                )
            }
            // The text says what was wrong; the title stays one string per
            // kind, which the big meter draws as a line under the reading. Text
            // from a meter or a file is escaped so a control byte cannot act.
            // Mid-read the worker keeps reading and the next good frame clears
            // it; at the open the session has ended, so the way back in is said
            // too.
            Diagnosis::BadData | Diagnosis::OtherMeter(_) => {
                let mut body = escape_controls(&l10n.error(error)).into_owned();
                // The way out a wrong pick explains: the meter to pick, when
                // the meter names one; else, before any reading came in, the
                // line naming the pick, as the frames are most often another
                // meter's.
                // A replay's file chose the meter, so there is nothing to pick;
                // a meter detection just picked has nothing to blame.
                let hint = match diagnosis {
                    _ if self.source.replay.is_some() => None,
                    Diagnosis::OtherMeter(choice) => {
                        Some(l10n.help().gui_choose_meter(*choice, self.picked_listing()))
                    }
                    _ if self.connection.has_read || self.connection.detecting => None,
                    _ => self.selected_meter_line(false),
                };
                if let Some(hint) = hint {
                    body.push_str("\n\n");
                    body.push_str(&hint);
                }
                if !self.connection.state.is_linked() {
                    body.push_str("\n\n");
                    body.push_str(&tr!(l10n, "connection-click-connect"));
                }
                notice(
                    NoticeKind::BadData,
                    tr!(l10n, "connection-bad-data").into_owned(),
                    body,
                )
            }
            // Anything else — a cable that cannot carry the meter, a
            // permission error — with its text, which is all the user has to
            // go on.
            Diagnosis::Other => notice(
                NoticeKind::Failed,
                tr!(l10n, "connection-failed").into_owned(),
                format!(
                    "{}\n\n{}",
                    escape_controls(&l10n.error(error)),
                    tr!(l10n, "connection-click-connect")
                ),
            ),
        }
    }

    /// The line under a failed connection's steps naming the meter picked
    /// in Settings, which a detected connect may have saved, and the way
    /// out; `named` when the title already names it. `None` under
    /// Auto-detect.
    fn selected_meter_line(&self, named: bool) -> Option<String> {
        let l10n = self.l10n.as_ref();
        let picked = self.picked_listing()?;
        Some(if named {
            tr!(l10n, "connection-selected-meter-named").into_owned()
        } else {
            tr!(
                l10n,
                "connection-selected-meter",
                model = l10n.label(TextKind::Model, picked.display_name())
            )
            .into_owned()
        })
    }

    /// The links an open with a Bluetooth device chosen searched: the
    /// cables, then the radio, or the radio alone for a meter with it built
    /// in. A two-link meter with the radio built in brings its own steps.
    fn links_with_chosen_device(&self) -> LinksSearched<'static> {
        match self.selected_device().filter(|d| d.bluetooth_only()) {
            Some(device) => LinksSearched::BluetoothOnly {
                model: device.display_name(),
                activation: device.activation_instructions,
            },
            None => LinksSearched::UsbAndBluetooth {
                own: self
                    .selected_device()
                    .filter(|d| d.has_built_in_bluetooth())
                    .map(|d| d.activation_instructions),
            },
        }
    }

    /// `line`, when there is one, then the closing "Click Connect" line.
    fn then_click_connect(&self, line: Option<String>) -> String {
        let click = tr!(self.l10n, "connection-click-connect");
        match line {
            Some(line) => format!("{line}\n\n{click}"),
            None => click.into_owned(),
        }
    }

    /// The support-level line a "nothing found" notice ends with, for
    /// a picked meter short of verified. Auto-detect names no meter, so there
    /// is no protocol to warn about until one answers.
    fn feedback_link(&self) -> Option<(String, String)> {
        self.selected_profile()
            .filter(|p| !p.stability.is_verified())
            .map(|profile| {
                let model = self
                    .picked_listing()
                    .map_or(profile.display_name(), |l| l.display_name());
                let warning = self
                    .l10n
                    .help()
                    .stability_warning(&self.l10n.label(TextKind::Model, model), profile.stability);
                (
                    tr!(self.l10n, "connection-feedback", warning = warning).into_owned(),
                    profile.feedback_url(),
                )
            })
    }
}

#[cfg(test)]
mod tests;
