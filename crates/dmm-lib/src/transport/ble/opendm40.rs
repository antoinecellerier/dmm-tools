//! opendm40's GATT profile for the Alientek DM40's dual-mode Bluetooth
//! module (`docs/research/opendm40/reverse-engineered-protocol.md` §1.5): the FFF0
//! service carries host commands written to FFF3 and replies notified on FFF1.
//! FFF2 holds the model name (`DM40A`, `DM40B` or `DM40C`) and is left
//! unread; SCPI identifies the firmware and the profile needs no value
//! from it at bring-up.

use super::profile::{BringUp, GattProfile};
use btleplug::api::CharPropFlags;

/// The service the three characteristics sit in.
const SERVICE: &str = "0000fff0-0000-1000-8000-00805f9b34fb";
/// Meter → host: SCPI replies are notified here.
const NOTIFY: &str = "0000fff1-0000-1000-8000-00805f9b34fb";
/// Host → meter: SCPI lines are written here.
const WRITE: &str = "0000fff3-0000-1000-8000-00805f9b34fb";

/// The profile: the radio is the meter's own, so nothing is stripped from
/// the stream.
pub(super) const OPENDM40: GattProfile = GattProfile {
    name: "opendm40",
    service: SERVICE,
    notify: NOTIFY,
    write: WRITE,
    // FFF0 is a common service on generic modules, so it is held to what
    // the stream needs: notifications or indications on FFF1, and a write
    // of either kind on FFF3.
    notify_needs: CharPropFlags::NOTIFY.union(CharPropFlags::INDICATE),
    write_needs: CharPropFlags::WRITE.union(CharPropFlags::WRITE_WITHOUT_RESPONSE),
    always_unacknowledged: false,
    bring_up: BringUp::Subscribe,
    min_mtu: None,
    strips_adapter_heartbeat: false,
};

#[cfg(test)]
mod tests {
    use super::*;

    /// The UUIDs are the 16-bit ones in the Bluetooth base UUID; a typo here
    /// would make every open of the DM40 fail to find its characteristics.
    #[test]
    fn uuids_match_the_research_doc() {
        assert_eq!(SERVICE, "0000fff0-0000-1000-8000-00805f9b34fb");
        assert_eq!(NOTIFY, "0000fff1-0000-1000-8000-00805f9b34fb");
        assert_eq!(WRITE, "0000fff3-0000-1000-8000-00805f9b34fb");
        assert_eq!(OPENDM40.bring_up, BringUp::Subscribe);
        // btleplug renders UUIDs lowercase, and the comparison is textual.
        for uuid in [SERVICE, NOTIFY, WRITE] {
            assert_eq!(uuid, uuid.to_ascii_lowercase());
        }
    }
}
