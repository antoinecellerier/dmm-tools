//! Stand-in for [`usbtmc`](super::usbtmc) on Android, where the USB host
//! layer exposes no USBTMC device list to nusb yet. The registry still names
//! the link; opening it finds nothing, so an open falls through to the other
//! links the meter lists (such as classic Bluetooth SPP).

use crate::error::{Error, Result};
use crate::transport::Transport;

pub(crate) const NAME: &str = "USBTMC";

pub(crate) struct ListedDevice {
    pub(crate) path: String,
    pub(crate) serial: Option<String>,
    pub(crate) product: Option<String>,
}

pub(crate) fn list() -> Result<Vec<ListedDevice>> {
    Ok(Vec::new())
}

pub(crate) fn open(_selector: Option<&str>, _usb_ids: &[(u16, u16)]) -> Result<Box<dyn Transport>> {
    Err(Error::NoTransportFound {
        cables: Vec::new(),
        bluetooth_searched: false,
    })
}
