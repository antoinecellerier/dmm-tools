//! An app as the acquisition thread's messages leave it: on a meter, sent its
//! hello and readings by hand. For the tests of the connection and the session.

use super::{ConnectedMeter, DmmMessage};
use crate::app::App;
use crate::settings::Settings;
use dmm_lib::flags::StatusFlags;
use dmm_lib::measurement::{MeasuredValue, Measurement};
use dmm_lib::protocol::Stability;
use std::time::Instant;

/// An app whose settings name `family`, with `overridden` saying whether
/// that came from `--device` rather than the file.
///
/// Nothing here may reach [`Settings::save`] — it writes the real config
/// file — so every test here uses a case the save decision refuses.
pub(in crate::app) fn app(family: &str, overridden: bool) -> App {
    let mut settings = Settings::default();
    settings.shared.device_family = family.to_string();
    if overridden {
        settings.overrides.device_family = Some(String::new());
    }
    App::from_settings(settings, dmm_lib::Clock::real())
}

/// A UT61E+ connected and sending, with nothing recorded.
pub(in crate::app) fn connected_app() -> App {
    let mut app = app("ut61eplus", false);
    app.deliver(connected("ut61eplus", Stability::Verified, 0));
    app
}

/// The thread's hello for `device_id`.
pub(in crate::app) fn connected(
    device_id: &'static str,
    stability: Stability,
    max_aux_values: usize,
) -> DmmMessage {
    DmmMessage::Connected(ConnectedMeter {
        stability,
        max_aux_values,
        ..ConnectedMeter::test_fixture(Some(device_id))
    })
}

/// A reading in `mode` stamped `at`, as the acquisition thread sends one.
pub(in crate::app) fn reading(
    mode: &'static str,
    value: MeasuredValue,
    at: Instant,
) -> Measurement {
    let mut m = Measurement::test_fixture(value, "V", StatusFlags::default());
    m.mode = mode.into();
    m.timestamp = at;
    m
}

/// Deliver one reading per entry of `modes`, each stamped as it is sent.
pub(in crate::app) fn deliver_readings(app: &mut App, modes: &[(&'static str, MeasuredValue)]) {
    for (mode, value) in modes {
        let m = reading(mode, value.clone(), Instant::now());
        app.deliver(DmmMessage::Measurement(m));
    }
}

pub(in crate::app) const DC: (&str, MeasuredValue) = ("DC V", MeasuredValue::Normal(1.0));
pub(in crate::app) const AC: (&str, MeasuredValue) = ("AC V", MeasuredValue::Normal(1.0));

pub(in crate::app) fn modes(app: &App) -> Vec<&str> {
    app.capture
        .recording
        .export_samples()
        .map(|s| s.measurement.mode.as_ref())
        .collect()
}

pub(in crate::app) fn toast_text(app: &App) -> Option<&str> {
    app.toasts.latest().map(|t| t.message.as_str())
}
