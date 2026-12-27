//! Stand-in for [`usbtmc`](super::usbtmc) on Android, where the USB host
//! layer exposes no USBTMC device list to nusb yet. The registry still names
//! the link; opening it finds nothing, as finding no device does, so the
//! other links are still tried and their not-found help still shows.

use crate::error::{Error, Result};
use crate::transport::Transport;

pub(crate) const NAME: &str = "USBTMC";

pub(crate) struct ListedDevice {
    pub(crate) path: String,
    pub(crate) serial: Option<String>,
    pub(crate) product: Option<String>,
}

pub(crate) fn list(_usb_ids: &[(u16, u16)]) -> Result<Vec<ListedDevice>> {
    Ok(Vec::new())
}

pub(crate) fn open(_selector: Option<&str>, _usb_ids: &[(u16, u16)]) -> Result<Box<dyn Transport>> {
    // A named adapter still gets the honest error about what it asked for.
    // With none named, "nothing found" lets Android's cable and radio help
    // show instead of a USB error the user can do nothing about.
    if _selector.is_some() {
        return Err(Error::Usb(format!(
            "{NAME} is not supported on Android yet"
        )));
    }
    Err(Error::NoTransportFound {
        cables: vec![NAME],
        bluetooth_searched: false,
    })
}
