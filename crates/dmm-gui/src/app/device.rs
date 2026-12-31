//! The choice of device: which meter Settings names and which one the session
//! is about, the simulated meter's scenario kept with a pick, and on Android
//! the connection a cable just plugged in asks for.

use super::App;
#[cfg(target_os = "android")]
use super::ConnectionState;
use dmm_lib::mock::MockMode;
use dmm_lib::protocol::registry;

/// The meter a saved `device_family` names, or `None` when it names none.
///
/// `None` covers both [`registry::AUTO_DEVICE_ID`] and a value no registry
/// entry answers to — a hand-edited settings file, or a model removed since
/// it was written. Both mean "we were not told which meter this is", and
/// detection is a better answer to that than quietly opening the meter whose
/// tables happen to be the library's fallback.
pub(super) fn named_device(family: &str) -> Option<&'static registry::SelectableDevice> {
    // `auto` names no row, so Auto-detect resolves to none.
    registry::resolve_listing(family).map(|l| l.device)
}

/// The selected device as `device_family` names it, resolved once per value
/// of that field.
///
/// Keyed on the value itself, so any write to the field, wherever it
/// happens, is picked up by the next read: nothing has to remember to
/// refresh it, and it cannot go stale. A read costs comparing that short
/// string; the registry and the protocol factory run only when it changed.
#[derive(Default)]
pub(super) struct SelectedDevice {
    family: String,
    listing: Option<registry::Listing>,
    /// Two render paths need it every frame, and building a protocol to read
    /// it allocates — the UT61E+ factory boxes a device table and reserves an
    /// rx buffer.
    profile: Option<dmm_lib::protocol::DeviceProfile>,
}

impl SelectedDevice {
    pub(super) fn for_family(family: &str) -> Self {
        // `auto` names no row, so Auto-detect resolves to none.
        let listing = registry::resolve_listing(family);
        Self {
            family: family.to_string(),
            listing,
            profile: listing.map(|l| *(l.device.new_protocol)().profile()),
        }
    }
}

impl App {
    /// The selected device's row and profile, resolved again only when
    /// `device_family` changed since the last read ([`SelectedDevice`]).
    fn selection(
        &self,
    ) -> (
        Option<registry::Listing>,
        Option<dmm_lib::protocol::DeviceProfile>,
    ) {
        let family = &self.settings.shared.device_family;
        let mut selection = self.selection.borrow_mut();
        if selection.family != *family {
            *selection = SelectedDevice::for_family(family);
        }
        (selection.listing, selection.profile)
    }

    /// Profile of the selected device. `None` under Auto-detect: no meter is
    /// named, so there is no profile to describe until one answers — what
    /// the connection then reports stands in
    /// ([`Connection::detected`](super::connection::Connection::detected)).
    pub(super) fn selected_profile(&self) -> Option<dmm_lib::protocol::DeviceProfile> {
        self.selection().1
    }

    /// The meter the user named, or `None` when the one on the cable is to be
    /// identified instead.
    pub(super) fn selected_device(&self) -> Option<&'static registry::SelectableDevice> {
        self.selection().0.map(|l| l.device)
    }

    /// [`Self::selected_device`] by the name the user picked it by: the UNI-T
    /// UT217A, not the OWON CMS061 entry it opens.
    pub(super) fn picked_listing(&self) -> Option<registry::Listing> {
        self.selection().0
    }

    /// The row the session calls its meter by, the counterpart of
    /// [`Self::active_device`]: the pick, else the connected meter's.
    pub(super) fn active_listing(&self) -> Option<registry::Listing> {
        self.picked_listing().or(self.connection.listing())
    }

    /// The meter this session is actually talking about: the one the user
    /// named, else the one detection found. `None` until a meter answers
    /// under Auto-detect.
    pub(super) fn active_device(&self) -> Option<&'static registry::SelectableDevice> {
        self.selected_device().or(self.connection.detected())
    }

    pub(super) fn manual_url(&self) -> Option<&'static str> {
        self.active_device().and_then(|d| d.manual_url)
    }

    /// Keep the Settings row's mock pin truthful after a dropdown pick.
    ///
    /// `settings.shared.mock_mode` is the scenario the mock is pinned to at connect;
    /// a pick moves the mock's live scenario without a reconnect, so a pinned
    /// mock is re-pinned to the scenario picked. No `needs_reconnect`: the mock has
    /// already switched, and a reconnect would restart it. An auto-cycling
    /// mock (empty pin) is left alone — it carries on cycling from the picked
    /// scenario, so the row stays right. The SELECT button has the same
    /// desync and is left alone: the GUI cannot learn which scenario the
    /// mock cycled to.
    pub(super) fn repin_mock(&mut self, id: u16) {
        if self
            .selected_device()
            .is_none_or(|d| d.id != dmm_lib::mock::MOCK.id)
            || self.settings.shared.mock_mode.is_empty()
        {
            return;
        }
        let Some(mode) = MockMode::from_choice_id(id) else {
            return;
        };
        self.settings.shared.mock_mode = mode.label().to_string();
        // An explicit choice, as in the Settings row: it replaces a
        // `--mock-mode` override rather than being saved under it.
        self.settings.overrides.mock_mode = None;
    }

    /// On Android, connect when the user has answered the system's offer
    /// of a USB cable while no session runs. They plugged it in, which is
    /// asking for its meter: allowed, the cable opens, and turned down, the
    /// failed open says the cable waits to be allowed. Not over an imported
    /// session, which Connect asks about.
    #[cfg(target_os = "android")]
    pub(super) fn connect_to_offered_cable(&mut self, ctx: &egui::Context) {
        use std::sync::atomic::{AtomicBool, Ordering};
        /// Whether a session ran since the offer was last looked at.
        static SESSION_SINCE: AtomicBool = AtomicBool::new(false);

        // Taken only while there is a use for the answer (the watcher that
        // hears of an offer wakes the window for it, `watch_the_activity`).
        // An open in progress leaves it for the frame after
        // it has ended: failed, which it may well have for want of this
        // cable, the cable is the next thing to try.
        match self.connection.state {
            ConnectionState::Disconnected => {}
            ConnectionState::Connecting => return,
            ConnectionState::Connected | ConnectionState::Reconnecting => {
                SESSION_SINCE.store(true, Ordering::Relaxed);
                return;
            }
        }
        let offered = crate::take_cable_offer();
        // An offer answered during a session is not one to act on when
        // that session ends: the user has just disconnected.
        let stale = SESSION_SINCE.swap(false, Ordering::Relaxed);
        if offered && !stale && !self.source.is_import() {
            self.connect(ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::connection::ConnectedMeter;
    use crate::app::tests::{app, choice_id_of};

    /// A named meter still resolves to its entry, aliases included; `auto`
    /// names none. The unknown case is the one that used to bite: it fell
    /// back to the UT61E+, so a typo in the settings file opened a meter the
    /// user had never chosen and failed on the first frame it parsed.
    #[test]
    fn only_a_named_meter_resolves_to_an_entry() {
        assert_eq!(named_device("ut61b+").map(|d| d.id), Some("ut61b+"));
        assert_eq!(named_device("UT61E").map(|d| d.id), Some("ut61eplus"));
        assert!(named_device(registry::AUTO_DEVICE_ID).is_none());
        assert!(named_device("AUTO").is_none());
        assert!(named_device("no such meter").is_none());
        assert!(named_device("").is_none());
    }

    /// A meter picked by another brand's name is called by it, before it
    /// answers and once it has.
    #[test]
    fn a_meter_picked_by_another_brands_name_keeps_it() {
        let mut app = app("ut217a", "");
        assert_eq!(app.selected_device().map(|d| d.id), Some("cms061"));
        let name = |app: &App| app.active_listing().map(|l| l.display_name());
        assert_eq!(name(&app), Some("UNI-T UT217A"));
        let cms061 = registry::find_device("cms061").expect("a registry entry");
        app.connection.meter = Some(ConnectedMeter {
            listing: Some(registry::connected_listing(app.picked_listing(), cms061)),
            ..ConnectedMeter::test_fixture(Some("cms061"))
        });
        assert_eq!(name(&app), Some("UNI-T UT217A"));

        // Picked anew while that meter is still connected: the pick names
        // the session, as it does for `active_device`.
        app.settings.shared.device_family = "ut61eplus".to_string();
        assert_eq!(name(&app), Some("UNI-T UT61E+"));
    }

    /// Auto-detect has no profile of its own, so nothing may assume one: the
    /// stability badge and the connection help both read it every frame.
    #[test]
    fn auto_detect_carries_no_profile_until_a_meter_answers() {
        let mut app = app(registry::AUTO_DEVICE_ID, "");
        assert!(app.selected_device().is_none());
        assert!(app.selected_profile().is_none());
        assert!(app.active_device().is_none(), "nothing connected yet");

        // What `DmmMessage::Connected` does: the meter that answered is the
        // one the top bar names from then on.
        app.connection.meter = Some(ConnectedMeter::test_fixture(Some("ut8803")));
        assert_eq!(app.active_device().map(|d| d.id), Some("ut8803"));

        // And picking a model back out of the picker restores its profile.
        app.settings.shared.device_family = "ut61b+".to_string();
        assert_eq!(
            app.selected_profile().map(|p| p.display_name()),
            Some("UNI-T UT61B+"),
            "the picked model outranks the connected one"
        );
        assert_eq!(app.active_device().map(|d| d.id), Some("ut61b+"));
    }

    /// The Settings row pins the mock at connect; a dropdown pick moves the
    /// mock without a reconnect, so the pin has to follow it or the row lies.
    #[test]
    fn a_pick_re_pins_a_pinned_mock_without_reconnecting() {
        let mut app = app("mock", "temp2");
        app.repin_mock(choice_id_of(MockMode::TempDiff));
        assert_eq!(app.settings.shared.mock_mode, "temp-diff");
        assert_eq!(
            app.settings.overrides.mock_mode, None,
            "the pick replaces a --mock-mode override"
        );
        assert!(!app.connection.needs_reconnect);
    }

    /// An auto-cycling mock keeps cycling from the picked scenario, so the
    /// row's "Auto (cycle)" stays true and is left alone.
    #[test]
    fn a_pick_leaves_an_auto_cycling_mock_unpinned() {
        let mut app = app("mock", "");
        app.repin_mock(choice_id_of(MockMode::TempDiff));
        assert_eq!(app.settings.shared.mock_mode, "");
        assert!(!app.connection.needs_reconnect);
    }

    /// A pick on a real meter has nothing to do with the mock's pin.
    #[test]
    fn a_pick_on_a_real_meter_leaves_the_mock_pin_alone() {
        let mut app = app("ut181a", "temp2");
        app.repin_mock(0x1121);
        assert_eq!(app.settings.shared.mock_mode, "temp2");
    }
}
