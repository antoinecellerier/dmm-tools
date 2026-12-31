//! What a meter that says which model it is changes: under Auto-detect it is
//! saved as the device, and a toast says what was detected, or that the meter
//! names another model than the one picked.

use dmm_lib::protocol::registry;
use dmm_shared::help::MeterChoice;
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use log::info;

use crate::app::App;
use crate::app::device::named_device;
use crate::app::toast::Toast;

/// A meter that identified itself under Auto-detect.
pub(super) struct Detected {
    device: &'static registry::SelectableDevice,
    /// Whether it became the saved device.
    pub(super) saved: bool,
}

impl App {
    /// Save the meter that just identified itself as the device: what was
    /// detected, or `None` where there is nothing to save or say.
    ///
    /// Only a session that was detecting gets here: under a named model the
    /// `Connected` id is the pick the user already made. What is saved is what
    /// the *next* session opens — this one is already running that protocol,
    /// so nothing reconnects and no reading is lost. `new_meter` is false for
    /// a reconnect that found the meter already on screen, which changes
    /// nothing.
    pub(super) fn save_detected_device(
        &mut self,
        device_id: Option<&'static str>,
        new_meter: bool,
    ) -> Option<Detected> {
        if !new_meter {
            return None;
        }
        let device = detected_under_auto(self.connection.detecting, device_id)?;
        let to_save = detected_device_to_save(
            &self.settings.shared.device_family,
            self.connection.detecting,
            self.settings.overrides.has_device(),
            device_id,
        );
        if let Some(id) = to_save {
            info!("UI: saving detected device {id} as the selected device");
            self.settings.shared.device_family = id.to_string();
        }
        Some(Detected {
            device,
            saved: to_save.is_some(),
        })
    }

    /// Save the meter that just identified itself as the device (see
    /// `save_detected_device`), and say so.
    pub(super) fn remember_detected_device(
        &mut self,
        device_id: Option<&'static str>,
        reported: &str,
        new_meter: bool,
    ) {
        let Some(detected) = self.save_detected_device(device_id, new_meter) else {
            return;
        };
        let news = detected_toast(&self.l10n, detected.device, reported, detected.saved);
        self.toasts.push(Toast::info(news));
    }
}

/// The meter a `Connected` identified for a session that was told none, or
/// `None` when there is nothing to tell the user.
///
/// `None` covers the two quiet cases: the session opened a named meter
/// (`detecting` false), so the id that came back is the user's own pick
/// returning, and the mock, which is never on the far end of a cable. A
/// detecting session keeps detecting through its reconnects, so a meter
/// swapped on the cable is identified too, after the first one was saved.
pub(super) fn detected_under_auto(
    detecting: bool,
    device_id: Option<&'static str>,
) -> Option<&'static registry::SelectableDevice> {
    if !detecting {
        return None;
    }
    device_id
        .and_then(registry::find_device)
        .filter(|d| d.requires_hardware)
}

/// The id to write into `device_family` once a meter has identified itself,
/// or `None` when this connection leaves the settings file alone.
///
/// Saving is the whole point: a session that opens a named model skips the
/// detection cascade, so the `0x5F` a UT61+ beeps at is sent only if
/// `query_device_name` asks for the name — while detecting it goes out either
/// way. Two cases deliberately write nothing.
/// `--device auto` is a session-only override, and session-only
/// values never reach the file ([`crate::settings::Settings::save`] writes the
/// original back under one). And a value that already names that meter is left
/// alone, so a drop and reconnect doesn't rewrite the file each time.
fn detected_device_to_save(
    family: &str,
    detecting: bool,
    overridden: bool,
    device_id: Option<&'static str>,
) -> Option<&'static str> {
    if overridden {
        return None;
    }
    let saved = named_device(family).map(|d| d.id);
    detected_under_auto(detecting, device_id)
        .map(|d| d.id)
        .filter(|id| saved != Some(*id))
}

/// What the toast says when a meter identifies itself under Auto-detect.
///
/// `saved` splits the settings selection, which now names the meter that
/// answered, from a `--device auto` run, which detects for this session only.
fn detected_toast(
    l10n: &Localizer,
    device: &registry::SelectableDevice,
    reported: &str,
    saved: bool,
) -> String {
    let meter = device.display_name();
    let saved = if saved { "yes" } else { "no" };
    // The reported name earns its place only when it is not the model already
    // on screen: a UT61E+ answers "UT61E+". A model no entry claims falls back
    // to the UT61E+ tables, and then the name is the whole story — it is what
    // the user has to quote to get an alias added.
    if !reported.is_empty() && !device.answers_to(reported) {
        tr!(
            l10n,
            "connection-detected-reports",
            meter = meter,
            reported = reported,
            saved = saved
        )
    } else {
        tr!(l10n, "connection-detected", meter = meter, saved = saved)
    }
    .into_owned()
}

/// What the toast says when detection fell back without hearing the meter's
/// name and the session's own ask then got it: the readings use the fallback
/// model's tables until the next connect, which opens the named one.
pub(super) fn named_after_detection_toast(
    l10n: &Localizer,
    reported: &str,
    named: &str,
    saved: bool,
) -> String {
    let saved = if saved { "yes" } else { "no" };
    tr!(
        l10n,
        "connection-named-after-detection",
        reported = reported,
        named = named,
        saved = saved
    )
    .into_owned()
}

/// What the toast says when the meter names another model than the one
/// picked: its tables, specs and keys are the picked model's until `named`
/// is chosen, under the brand of `pick`.
pub(super) fn other_model_toast(
    l10n: &Localizer,
    reported: &str,
    picked: &str,
    named: &'static registry::SelectableDevice,
    pick: Option<registry::Listing>,
) -> String {
    l10n.help().sentences(
        &l10n.help().other_model(reported, picked),
        &l10n
            .help()
            .gui_choose_meter(MeterChoice::Entry(named), pick),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::connection::test_support::{app, toast_text};
    use crate::app::connection::{ConnectedMeter, DmmMessage};

    /// The mitigation itself: the meter that answered the probe is saved, so
    /// the session after this one opens it pinned rather than walking the
    /// cascade at every connect.
    #[test]
    fn a_detected_meter_is_saved_as_the_device() {
        assert_eq!(
            detected_device_to_save(registry::AUTO_DEVICE_ID, true, false, Some("ut61eplus")),
            Some("ut61eplus")
        );
    }

    /// An id no entry answers to is detected over, as Auto is, and the
    /// meter found is saved in its place.
    #[test]
    fn a_detected_meter_replaces_an_unknown_saved_device() {
        assert_eq!(
            detected_device_to_save("nope", true, false, Some("ut61eplus")),
            Some("ut61eplus")
        );
    }

    /// The caution that the saved device is unknown stays up, and the news
    /// of the meter found in its place goes up over it.
    #[test]
    fn detection_news_stacks_on_a_caution_on_screen() {
        let mut settings = crate::settings::Settings::default();
        settings.shared.device_family = "nope".to_string();
        let mut app = App::from_settings(settings, dmm_lib::Clock::real());
        app.connection.detecting = true;
        app.toasts
            .push(Toast::caution("The settings file names nope."));
        app.remember_detected_device(Some("ut61eplus"), "UT61E+", true);
        let said = app.toasts.messages();
        assert_eq!(said[0], "The settings file names nope.");
        assert!(
            said[1].starts_with("Detected UNI-T UT61E+, saved"),
            "{said:?}"
        );
        assert!(!app.toasts.latest().expect("the news").is_caution());
    }

    /// `--device auto` detects for one run. Saving under it would either be
    /// undone by `Settings::save` (which writes the file's own value back
    /// under an override) or persist a choice made for a single session.
    #[test]
    fn a_command_line_auto_detects_without_saving() {
        assert_eq!(
            detected_device_to_save(registry::AUTO_DEVICE_ID, true, true, Some("ut61eplus")),
            None
        );
    }

    /// The mock is a debugging aid, never the meter on the cable — detection
    /// cannot land on it, and nothing here should be what makes that true.
    #[test]
    fn a_mock_connect_is_never_saved() {
        assert_eq!(
            detected_device_to_save(registry::AUTO_DEVICE_ID, true, false, Some("mock")),
            None
        );
    }

    /// A drop mid-session re-probes and reports the same meter again. Writing
    /// the file on each of those would rewrite it for the life of the session.
    #[test]
    fn a_value_that_already_names_that_meter_is_not_re_saved() {
        assert_eq!(
            detected_device_to_save("ut61eplus", true, false, Some("ut61eplus")),
            None
        );
        // Including when the file spells it as one of the entry's aliases.
        assert_eq!(
            detected_device_to_save("ut61e", true, false, Some("ut61eplus")),
            None
        );
        // And a meter the user picked themselves is left as they left it.
        assert_eq!(
            detected_device_to_save("ut61b+", false, false, Some("ut61eplus")),
            None
        );
        // While a meter swapped in during a detecting session is saved.
        assert_eq!(
            detected_device_to_save("ut61eplus", true, false, Some("ut161e")),
            Some("ut161e")
        );
    }

    /// The saved case tells the user what changed and how to undo it; a
    /// UT61E+ reports its own display name, so quoting it back adds nothing.
    #[test]
    fn the_toast_says_what_was_saved() {
        let device = |id| registry::find_device(id).expect("a registry entry");
        assert_eq!(
            detected_toast(&crate::l10n::english(), device("ut61eplus"), "UT61E+", true),
            "Detected UNI-T UT61E+, saved as your device. \
             Pick Auto-detect in Settings to probe again."
        );
        // A family that never reports a name says only what it is.
        assert_eq!(
            detected_toast(&crate::l10n::english(), device("ut8803"), "", true),
            "Detected UNI-T UT8803, saved as your device. \
             Pick Auto-detect in Settings to probe again."
        );
    }

    /// An unknown name falls back to the UT61E+ entry, so the toast has to
    /// carry the model the meter actually reported — it is what the user
    /// quotes when reporting it.
    #[test]
    fn the_toast_names_a_model_that_differs_from_the_entry() {
        let ut61eplus = registry::find_device("ut61eplus").expect("a registry entry");
        assert_eq!(
            detected_toast(&crate::l10n::english(), ut61eplus, "UT216XD", true),
            "Detected UNI-T UT61E+ (the meter reports \"UT216XD\"), saved as your device. \
             Pick Auto-detect in Settings to probe again."
        );
        assert_eq!(
            detected_toast(&crate::l10n::english(), ut61eplus, "UT216XD", false),
            "Detected UNI-T UT61E+ (the meter reports \"UT216XD\")"
        );
    }

    /// Nothing was saved, so the toast must not say it was.
    #[test]
    fn the_toast_under_a_command_line_auto_only_names_the_meter() {
        let mut app = app(registry::AUTO_DEVICE_ID, true);
        app.connection.detecting = true;
        app.remember_detected_device(Some("ut61eplus"), "UT61E+", true);
        assert_eq!(toast_text(&app), Some("Detected UNI-T UT61E+"));
        assert_eq!(
            app.settings.shared.device_family,
            registry::AUTO_DEVICE_ID,
            "a session-only override must not reach the settings"
        );
        // The session is already talking to that meter; re-opening it would
        // cost a reconnect and a hole in the graph for nothing.
        assert!(!app.connection.needs_reconnect);
    }

    /// The detection notice leaves an error on screen in place: the notice
    /// that the settings file could not be read goes up as the auto-connect
    /// starts, and detection answers a moment later.
    #[test]
    fn detection_does_not_cover_an_error() {
        let mut app = app(registry::AUTO_DEVICE_ID, false);
        app.toasts.push(Toast::error("settings could not be read"));
        app.connection.detecting = true;
        app.remember_detected_device(Some("ut61eplus"), "UT61E+", true);
        let said = app.toasts.messages();
        assert_eq!(said[0], "settings could not be read");
        assert!(said[1].starts_with("Detected UNI-T UT61E+"), "{said:?}");
        assert_eq!(app.settings.shared.device_family, "ut61eplus");
    }

    /// A reconnect under a saved or picked meter has nothing to announce —
    /// the user is looking at the model they chose.
    #[test]
    fn a_connect_under_a_named_meter_is_silent() {
        for family in ["ut61eplus", "mock"] {
            let mut app = app(family, false);
            app.remember_detected_device(Some(family), "UT61E+", true);
            assert_eq!(toast_text(&app), None, "{family} should say nothing");
        }
    }

    /// A meter that names another model than the one picked says so, and
    /// one that names its own stays quiet.
    #[test]
    fn a_meter_naming_another_model_says_so() {
        let connect = |named: Option<&str>| {
            let mut app = app("ut61eplus", false);
            app.deliver(DmmMessage::Connected(ConnectedMeter {
                name: Some("UT161E".to_string()),
                named_other: named.and_then(dmm_lib::protocol::registry::find_device),
                ..ConnectedMeter::test_fixture(Some("ut61eplus"))
            }));
            toast_text(&app).map(str::to_owned)
        };
        assert_eq!(
            connect(Some("ut161e")).as_deref(),
            Some(
                "The meter reports \"UT161E\", not the UNI-T UT61E+ selected. Pick UNI-T UT161E or \
                 Auto-detect in Settings (\u{2699})."
            )
        );
        assert_eq!(connect(None), None);
    }

    /// A reconnect of a mis-picked meter does not raise the toast again.
    #[test]
    fn a_reconnect_does_not_repeat_the_other_model_toast() {
        let mut app = app("ut61eplus", false);
        let hello = || {
            DmmMessage::Connected(ConnectedMeter {
                name: Some("UT161E".to_string()),
                named_other: dmm_lib::protocol::registry::find_device("ut161e"),
                ..ConnectedMeter::test_fixture(Some("ut61eplus"))
            })
        };
        app.deliver(hello());
        assert!(toast_text(&app).is_some());
        app.toasts.clear();
        app.deliver(hello());
        assert_eq!(toast_text(&app), None);
    }

    /// Detection fell back to the UT61E+ without hearing the name, and the
    /// session's ask then got "UT161E": the UT161E is saved, not the fallback.
    #[test]
    fn a_name_heard_after_a_fallback_saves_the_named_meter() {
        let mut app = app(registry::AUTO_DEVICE_ID, false);
        app.connection.detecting = true;
        app.deliver(DmmMessage::Connected(ConnectedMeter {
            name: Some("UT161E".to_string()),
            named_other: dmm_lib::protocol::registry::find_device("ut161e"),
            ..ConnectedMeter::test_fixture(Some("ut61eplus"))
        }));
        assert_eq!(app.settings.shared.device_family, "ut161e");
        assert_eq!(
            toast_text(&app),
            Some(
                "The meter reports \"UT161E\", saved as your device: reconnect to read it as a UNI-T UT161E."
            )
        );
    }

    /// A detecting session re-identifies the meter at every reconnect: one
    /// swapped on the cable is saved and named in its turn, and the same
    /// meter coming back says nothing.
    #[test]
    fn a_meter_swapped_during_a_detecting_session_replaces_the_saved_one() {
        let mut app = app(registry::AUTO_DEVICE_ID, false);
        app.connection.detecting = true;
        let hello = |id| DmmMessage::Connected(ConnectedMeter::test_fixture(Some(id)));
        app.deliver(hello("ut61eplus"));
        assert_eq!(app.settings.shared.device_family, "ut61eplus");
        app.toasts.clear();
        app.deliver(hello("ut161e"));
        assert_eq!(app.settings.shared.device_family, "ut161e");
        assert_eq!(app.active_device().map(|d| d.id), Some("ut161e"));
        assert!(
            toast_text(&app).is_some_and(|t| t.starts_with("Detected UNI-T UT161E")),
            "{:?}",
            toast_text(&app)
        );
        app.toasts.clear();
        app.deliver(hello("ut161e"));
        assert_eq!(toast_text(&app), None, "the same meter again");
    }

    /// A UT161E saved through the UT61E+ fallback and its name, then a
    /// reconnect that misses the name: the fallback is the same meter, not
    /// a UT61E+ to save over it.
    #[test]
    fn a_reconnect_missing_the_name_keeps_the_named_meter() {
        let mut app = app(registry::AUTO_DEVICE_ID, false);
        app.connection.detecting = true;
        app.deliver(DmmMessage::Connected(ConnectedMeter {
            name: Some("UT161E".to_string()),
            named_other: dmm_lib::protocol::registry::find_device("ut161e"),
            ..ConnectedMeter::test_fixture(Some("ut61eplus"))
        }));
        assert_eq!(app.settings.shared.device_family, "ut161e");
        app.toasts.clear();
        app.deliver(DmmMessage::Connected(ConnectedMeter::test_fixture(Some(
            "ut61eplus",
        ))));
        assert_eq!(app.settings.shared.device_family, "ut161e");
        assert_eq!(toast_text(&app), None);
    }

    /// A UT161E detected by its own model, then a reconnect that falls back
    /// to the UT61E+ and hears the name: the same meter, so no toast.
    #[test]
    fn a_reconnect_naming_the_detected_meter_says_nothing() {
        let mut app = app(registry::AUTO_DEVICE_ID, false);
        app.connection.detecting = true;
        app.deliver(DmmMessage::Connected(ConnectedMeter::test_fixture(Some(
            "ut161e",
        ))));
        assert_eq!(app.settings.shared.device_family, "ut161e");
        app.toasts.clear();
        app.deliver(DmmMessage::Connected(ConnectedMeter {
            name: Some("UT161E".to_string()),
            named_other: dmm_lib::protocol::registry::find_device("ut161e"),
            ..ConnectedMeter::test_fixture(Some("ut61eplus"))
        }));
        assert_eq!(app.settings.shared.device_family, "ut161e");
        assert_eq!(toast_text(&app), None);
    }
}
