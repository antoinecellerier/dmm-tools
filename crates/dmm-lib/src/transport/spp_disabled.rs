//! Stand-in for [`spp`](super::spp) where classic Bluetooth SPP is not
//! available: the `bluetooth` feature is off, or the platform has no SPP
//! transport yet. The registry still names the link; opening it says it is
//! unavailable.
//!
//! Same signatures as the platform module, so the open and list paths carry
//! no `cfg` of their own.

use crate::BluetoothListing;
use crate::error::{BluetoothIssue, Error, Result};
use crate::transport::Transport;
use std::sync::atomic::AtomicBool;

/// The link's name in the registry, `dmm-cli list` and detection.
pub(crate) const NAME: &str = crate::BLUETOOTH_SPP;
/// Whether this build has the classic Bluetooth serial transport.
pub(crate) const SUPPORTED: bool = false;

pub(crate) fn advertises_spp(_selector: &str) -> bool {
    false
}

pub(crate) fn open_first(
    _names: &[&'static str],
    _stop: Option<&AtomicBool>,
) -> Result<Box<dyn Transport>> {
    Err(not_supported())
}

pub(crate) fn open_selected(
    _selector: &str,
    _stop: Option<&AtomicBool>,
) -> Result<Box<dyn Transport>> {
    Err(not_supported())
}

fn not_supported() -> Error {
    BluetoothIssue::Stack("classic Bluetooth SPP is not supported on this platform yet".into())
        .into()
}

pub(crate) fn list(_names: &[&'static str]) -> Result<BluetoothListing> {
    Ok(BluetoothListing::default())
}
