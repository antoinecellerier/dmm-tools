//! What the top bar says of the session: the meter's name, the status, its
//! hover and the badge of a protocol that is not verified yet.

use std::borrow::Cow;

use dmm_lib::protocol::Stability;
use dmm_lib::text::TextKind;
use dmm_lib::transport::Link;
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::Color32;

use super::{App, ConnectionState};
use crate::theme::ThemeColors;

/// The status in words.
pub(super) struct Status {
    pub(super) sign: Sign,
    pub(super) tone: Tone,
    pub(super) plain: String,
    /// With the link or the file named.
    pub(super) named: Option<String>,
}

/// What stands before the words, in the status's [`Tone`]. Its shape says what
/// neither the words nor anything but a colour would.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Sign {
    Dot,
    /// Two bars: connected, and no readings asked for.
    Paused,
    /// A ring in the text's colour: no meter is attached.
    Imported,
}

#[derive(Clone, Copy)]
pub(super) enum Tone {
    Ok,
    Warning,
    Inactive,
}

impl Tone {
    pub(super) fn color(self, tc: &ThemeColors) -> Color32 {
        match self {
            Self::Ok => tc.status_ok(),
            Self::Warning => tc.status_warning(),
            Self::Inactive => tc.status_inactive(),
        }
    }
}

impl App {
    pub(super) fn status(&self, l10n: &Localizer) -> Status {
        let says = |tone, plain: Cow<'_, str>| Status {
            sign: Sign::Dot,
            tone,
            plain: plain.into_owned(),
            named: None,
        };
        match &self.connection.state {
            ConnectionState::Connected => {
                let meter = self.connection.meter.as_ref();
                let name = meter.and_then(|m| m.name.as_deref()).map_or_else(
                    || tr!(l10n, "top-bar-connected"),
                    |name| l10n.label(TextKind::Model, name),
                );
                let (sign, tone) = if self.connection.paused {
                    (Sign::Paused, Tone::Warning)
                } else {
                    (Sign::Dot, Tone::Ok)
                };
                let link = self.connection.link();
                Status {
                    sign,
                    tone,
                    named: link.map(|link| link_status(l10n, &name, link)),
                    plain: name.into_owned(),
                }
            }
            ConnectionState::Disconnected => match &self.source.imported {
                // The file stands where a link would: what the session is on.
                Some(from) => {
                    let meter = self.imported_meter();
                    Status {
                        sign: Sign::Imported,
                        named: Some(file_status(l10n, &meter, &from.path)),
                        ..says(Tone::Inactive, meter.into())
                    }
                }
                None => says(Tone::Inactive, tr!(l10n, "top-bar-disconnected")),
            },
            // Nothing to name yet: under Auto-detect the families are being
            // probed, otherwise the picked meter is being opened.
            ConnectionState::Connecting if self.connection.detecting => {
                says(Tone::Inactive, tr!(l10n, "top-bar-detecting"))
            }
            ConnectionState::Connecting => says(Tone::Inactive, tr!(l10n, "top-bar-connecting")),
            ConnectionState::Reconnecting => says(Tone::Warning, self.reconnecting_label().into()),
        }
    }

    /// The meter this session is talking to: the one picked, else the one
    /// detection found. Under Auto-detect with nothing connected there is no
    /// meter to name yet, and this says what will happen instead. An imported
    /// session is the file's meter's, whatever Settings names.
    pub(super) fn bar_meter_name(&self) -> String {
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

    /// The status's hover: what the bar had no room to say, plus — a
    /// replayed session being a meter session in every visible way, which
    /// is the point — the file it is coming from, said where a human can
    /// find it and a screenshot cannot.
    pub(super) fn status_hover(&self, l10n: &Localizer) -> String {
        let mut hover: Vec<String> = Vec::new();
        if self.connection.state == ConnectionState::Connected {
            if self.connection.paused {
                hover.push(tr!(l10n, "top-bar-paused").into_owned());
            }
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
    pub(super) fn stability_badge(&self, l10n: &Localizer) -> Option<(String, Stability, String)> {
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

/// The text beside the status dot while a meter is connected: the meter and
/// the link it answers over.
///
/// The link answers the question a second meter or a second cable raises —
/// which of them this window is watching. A replay names the link its
/// recording was made over; the mock is on none, and reads as the meter alone.
pub(super) fn link_status(l10n: &Localizer, name: &str, link: Link) -> String {
    let link = l10n.help().short_name(link);
    tr!(l10n, "top-bar-status-link", name = name, link = link).into_owned()
}

/// The status of an imported session: its meter, then its file's name where
/// a live session names its link.
fn file_status(l10n: &Localizer, meter: &str, path: &std::path::Path) -> String {
    let file = super::import::file_name(path);
    tr!(l10n, "top-bar-status-file", name = meter, file = file).into_owned()
}

/// What the status hover says about the link, spelled out in full.
///
/// The bar has the short name, and a narrow window has none at all, so this
/// is the one place the link is always named. `replayed` distinguishes a live
/// link from the one a recording was made over — the rest of the window is
/// deliberately identical for the two. `built_in_radio` as for
/// [`Link::full_name`].
pub(super) fn link_tooltip(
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
pub(super) fn badge_text(l10n: &Localizer, stability: Stability) -> Cow<'_, str> {
    match stability {
        Stability::Verified => tr!(l10n, "top-bar-badge-verified"),
        Stability::PartlyVerified => tr!(l10n, "top-bar-badge-partly-verified"),
        Stability::Experimental => tr!(l10n, "top-bar-badge-experimental"),
    }
}
