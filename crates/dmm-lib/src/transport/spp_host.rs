//! What the Android application gives the classic Bluetooth SPP transport:
//! classic discovery, RFCOMM sockets and the bytes on them, which only the
//! Java Bluetooth APIs expose.
//!
//! `crates/dmm-android` implements [`SppHost`] with JNI calls into the
//! activity's `SppBridge`; the transport reaches it through [`host`] and
//! keeps the registry, name matching and errors in one place on every
//! platform (`transport/spp/android.rs`). Without a host, the radio lists
//! nothing and an open says SPP is unavailable.

use std::sync::OnceLock;

/// One classic Bluetooth peer Android knows through a scan or a bond.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SppHostPeer {
    /// The classic address, `XX:XX:XX:XX:XX:XX`.
    pub address: String,
    /// The advertised or alias name, if Android had one.
    pub name: Option<String>,
    /// Whether this scan heard the peer (false for bonded-only peers).
    pub heard: bool,
}

/// Why the Android Bluetooth side refused an operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SppHostIssue {
    /// No Bluetooth adapter, or one without classic Bluetooth.
    NoAdapter,
    /// The adapter is off.
    PoweredOff,
    /// Android 11 and older cannot discover nearby devices while Location
    /// services are off.
    LocationOff,
    /// Anything else, in the stack's or Java bridge's words.
    Failed(String),
}

/// The application's side of classic Bluetooth SPP on Android.
pub trait SppHost: Send + Sync {
    /// Check that a classic Bluetooth adapter is present and on.
    fn preflight(&self) -> Result<(), SppHostIssue>;
    /// Start a classic discovery scan, keeping bonded peers alongside it.
    fn scan_start(&self) -> Result<(), SppHostIssue>;
    /// The bonded and heard peers known so far.
    fn scan_peers(&self) -> Vec<SppHostPeer>;
    /// Stop the current scan; the peers found stay available until the next
    /// `scan_start`.
    fn scan_stop(&self);
    /// The name Android knows for `address`, if any.
    fn name_at(&self, address: &str) -> Option<String>;
    /// Whether Android's cached SDP records list the Serial Port service
    /// for `address`.
    fn advertises_spp(&self, address: &str) -> bool;
    /// Start connecting to `address` on the insecure SPP RFCOMM socket and
    /// return the handle this application uses for the link.
    fn open_start(&self, address: &str) -> Result<i64, SppHostIssue>;
    /// How the connection is going: `None` while connecting, `Some(Ok(()))`
    /// once connected, `Some(Err(_))` if it failed.
    fn open_state(&self, handle: i64) -> Option<Result<(), SppHostIssue>>;
    /// Write all of `data`, giving up after `timeout_ms`.
    fn write(&self, handle: i64, data: &[u8], timeout_ms: i32) -> Result<(), String>;
    /// Read up to `buf.len()` bytes, waiting up to `timeout_ms`; 0 bytes is
    /// a timeout, an error is a lost link.
    fn read(&self, handle: i64, timeout_ms: i32, buf: &mut [u8]) -> Result<usize, String>;
    /// Close the link, cancelling a connection still in progress.
    fn close(&self, handle: i64);
}

static SPP_HOST: OnceLock<Box<dyn SppHost>> = OnceLock::new();

/// Give the library its way to Android's classic Bluetooth APIs. Call it
/// once, before the first scan or open; a second call changes nothing.
pub fn set_spp_host(host: Box<dyn SppHost>) {
    let _ = SPP_HOST.set(host);
}

/// The registered host, if the application set one.
pub(crate) fn host() -> Option<&'static dyn SppHost> {
    SPP_HOST.get().map(|host| host.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dummy;

    impl SppHost for Dummy {
        fn preflight(&self) -> Result<(), SppHostIssue> {
            Ok(())
        }
        fn scan_start(&self) -> Result<(), SppHostIssue> {
            Ok(())
        }
        fn scan_peers(&self) -> Vec<SppHostPeer> {
            Vec::new()
        }
        fn scan_stop(&self) {}
        fn name_at(&self, _address: &str) -> Option<String> {
            None
        }
        fn advertises_spp(&self, _address: &str) -> bool {
            false
        }
        fn open_start(&self, _address: &str) -> Result<i64, SppHostIssue> {
            Err(SppHostIssue::NoAdapter)
        }
        fn open_state(&self, _handle: i64) -> Option<Result<(), SppHostIssue>> {
            None
        }
        fn write(&self, _handle: i64, _data: &[u8], _timeout_ms: i32) -> Result<(), String> {
            Err("no link".into())
        }
        fn read(&self, _handle: i64, _timeout_ms: i32, _buf: &mut [u8]) -> Result<usize, String> {
            Err("no link".into())
        }
        fn close(&self, _handle: i64) {}
    }

    #[test]
    fn setting_the_host_once_keeps_the_first() {
        set_spp_host(Box::new(Dummy));
        set_spp_host(Box::new(Dummy));
        assert!(host().is_some());
    }
}
