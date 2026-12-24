//! Classic Bluetooth SPP/RFCOMM on Linux through BlueZ and `bluer`.
//!
//! The registry gives the advertised names to take; discovery and device
//! names come from BlueZ, the byte stream from an RFCOMM socket on the SPP
//! channel.

use super::{
    CHANNEL, CONNECT_TIMEOUT, NAME, NAME_WINDOW, SCAN_WINDOW, Spp, SppStream, WRITE_TIMEOUT,
    cancellable, matching_name, not_found, printable, runtime, tied_peers,
};
use crate::error::{BluetoothIssue, Error, Result};
use crate::transport::{Transport, is_address_alias};
use crate::{BluetoothListing, DeviceInfo};
use bluer::rfcomm::{SocketAddr, Stream};
use bluer::{Adapter, AdapterEvent, Address, Session};
use futures::StreamExt;
use log::{debug, info};
use std::cell::RefCell;
use std::collections::HashSet;
use std::str::FromStr;
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Bluetooth SIG Serial Port service UUID, as BlueZ reports it for a classic
/// SPP device.
const SERIAL_PORT_SERVICE: &str = "00001101-0000-1000-8000-00805f9b34fb";

/// The byte stream the transport drives, erased for the transport and for
/// tests.
trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

/// The tokio byte stream and the runtime calls that drive it.
struct LinuxStream {
    /// Taken out for each I/O call and put back after, so no borrow guard is
    /// held across an await.
    stream: RefCell<Option<Box<dyn Io>>>,
}

impl LinuxStream {
    fn new(stream: Box<dyn Io>) -> Self {
        Self {
            stream: RefCell::new(Some(stream)),
        }
    }
}

impl SppStream for LinuxStream {
    fn write(&self, rt: &tokio::runtime::Runtime, data: &[u8]) -> Result<()> {
        let mut stream = self
            .stream
            .borrow_mut()
            .take()
            .expect("Bluetooth SPP stream is present");
        let result = rt
            .block_on(async { tokio::time::timeout(WRITE_TIMEOUT, stream.write_all(data)).await });
        self.stream.borrow_mut().replace(stream);
        match result {
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) => {
                debug!("Bluetooth SPP: write failed: {e}");
                Err(Error::LinkLost)
            }
            Err(_) => {
                debug!("Bluetooth SPP: write timed out");
                Err(Error::LinkLost)
            }
        }
    }

    fn read_timeout(
        &self,
        rt: &tokio::runtime::Runtime,
        buf: &mut [u8],
        timeout_ms: i32,
    ) -> Result<usize> {
        let timeout = Duration::from_millis(timeout_ms.max(0) as u64);
        let mut stream = self
            .stream
            .borrow_mut()
            .take()
            .expect("Bluetooth SPP stream is present");
        let result = rt.block_on(async { tokio::time::timeout(timeout, stream.read(buf)).await });
        self.stream.borrow_mut().replace(stream);
        match result {
            Err(_elapsed) => Ok(0),
            Ok(Ok(0)) => Err(Error::LinkLost),
            Ok(Ok(n)) => Ok(n),
            Ok(Err(e)) => {
                debug!("Bluetooth SPP: read failed: {e}");
                Err(Error::LinkLost)
            }
        }
    }
}

/// One classic Bluetooth peer BlueZ knows about, with what decides whether
/// the open takes it.
struct Peer {
    address: Address,
    name: Option<String>,
    connected: bool,
    heard: bool,
}

impl Peer {
    fn selector(&self) -> String {
        self.address.to_string()
    }

    /// Best first: connected, heard in our scan or with a signal strength,
    /// then only known to BlueZ.
    fn standing(&self) -> u8 {
        if self.connected {
            0
        } else if self.heard {
            1
        } else {
            2
        }
    }
}

/// What one open produced, before the runtime is moved into the transport.
struct Opened {
    stream: Stream,
    selector: String,
    advertised_name: Option<String>,
    tied: usize,
}

/// Whether BlueZ knows `selector` (a Bluetooth address) as a classic Serial
/// Port Profile device, by the service UUID in its record. False when BlueZ
/// does not know it yet or the address is not one.
pub(crate) fn advertises_spp(selector: &str) -> bool {
    let Ok(address) = Address::from_str(selector) else {
        return false;
    };
    let Ok(rt) = runtime() else {
        return false;
    };
    rt.block_on(async {
        let Ok((_session, adapter)) = session_adapter().await else {
            return false;
        };
        let Ok(device) = adapter.device(address) else {
            return false;
        };
        device
            .uuids()
            .await
            .ok()
            .flatten()
            .is_some_and(|uuids| uuids.iter().any(|u| u.to_string() == SERIAL_PORT_SERVICE))
    })
}

/// Open the first peer in range whose name `names` takes, unless `stop` calls
/// it off.
pub(crate) fn open_first(
    names: &[&'static str],
    stop: Option<&AtomicBool>,
) -> Result<Box<dyn Transport>> {
    if names.is_empty() {
        return Err(not_found(None));
    }
    let rt = runtime()?;
    let Opened {
        stream,
        selector,
        advertised_name,
        tied,
    } = rt.block_on(cancellable(stop, open_first_async(names)))?;
    info!(
        "connected to {} over Bluetooth SPP ({selector})",
        advertised_name.as_deref().unwrap_or("unnamed device")
    );
    let transport = Spp::new(
        Box::new(LinuxStream::new(Box::new(stream))),
        rt,
        selector,
        advertised_name,
        tied,
    );
    Ok(Box::new(transport))
}

/// Open the classic peer at `selector` (a Bluetooth address), whatever its
/// name, unless `stop` calls it off.
pub(crate) fn open_selected(
    selector: &str,
    stop: Option<&AtomicBool>,
) -> Result<Box<dyn Transport>> {
    let address =
        Address::from_str(selector).map_err(|_| Error::AdapterNotFound(selector.to_string()))?;
    let rt = runtime()?;
    let Opened {
        stream,
        selector,
        advertised_name,
        tied,
    } = rt.block_on(cancellable(stop, open_selected_async(address)))?;
    info!(
        "connected to {} over Bluetooth SPP ({selector})",
        advertised_name.as_deref().unwrap_or("unnamed device")
    );
    let transport = Spp::new(
        Box::new(LinuxStream::new(Box::new(stream))),
        rt,
        selector,
        advertised_name,
        tied,
    );
    Ok(Box::new(transport))
}

/// The classic Bluetooth peers in range whose names `names` takes, for
/// `dmm-cli list` and the GUI's Bluetooth device picker.
pub(crate) fn list(names: &[&'static str]) -> Result<BluetoothListing> {
    if names.is_empty() {
        return Ok(BluetoothListing::default());
    }
    let rt = runtime()?;
    rt.block_on(async {
        let (_session, adapter) = session_adapter().await?;
        let peers = discover(&adapter, names).await?;
        Ok(BluetoothListing {
            devices: peers
                .into_iter()
                .map(|peer| {
                    let not_heard = peer.standing() == 2;
                    DeviceInfo {
                        path: peer.selector(),
                        product: peer.name,
                        serial: None,
                        transport: NAME,
                        not_heard,
                    }
                })
                .collect(),
            unrecognised: Vec::new(),
        })
    })
}

async fn open_first_async(names: &[&'static str]) -> Result<Opened> {
    let (_session, adapter) = session_adapter().await?;
    let mut peers = discover(&adapter, names).await?;
    let tied = tied_peers(&peers, Peer::standing);
    if tied > 1 {
        info!("{tied} Bluetooth SPP devices match equally well; it took the first it found.");
    }
    let Some(peer) = peers.drain(..).next() else {
        return Err(not_found(None));
    };
    let stream = connect(peer.address).await?;
    Ok(Opened {
        stream,
        selector: peer.selector(),
        advertised_name: peer.name,
        tied,
    })
}

async fn open_selected_async(address: Address) -> Result<Opened> {
    let (_session, adapter) = session_adapter().await?;
    let mut name = peer_at(&adapter, address, true)
        .await
        .ok()
        .and_then(|peer| peer.name);
    let stream = connect(address).await?;
    if name.is_none() {
        // BlueZ only knows a device it has heard of; an address opened before
        // any scan still deserves its name in `info`.
        name = discover_name(&adapter, address).await;
    }
    Ok(Opened {
        stream,
        selector: address.to_string(),
        advertised_name: name,
        tied: 1,
    })
}

/// A short BR/EDR inquiry for `address` when BlueZ did not know it yet.
async fn discover_name(adapter: &Adapter, address: Address) -> Option<String> {
    let mut events = adapter.discover_devices().await.ok()?;
    let deadline = tokio::time::Instant::now() + NAME_WINDOW;
    let mut name = None;
    loop {
        if let Ok(peer) = peer_at(adapter, address, true).await
            && peer.name.is_some()
        {
            name = peer.name;
            break;
        }
        match tokio::time::timeout_at(deadline, events.next()).await {
            Ok(Some(_)) => {}
            _ => break,
        }
    }
    drop(events);
    name
}

/// Connect to the RFCOMM SPP channel of `address`.
async fn connect(address: Address) -> Result<Stream> {
    let sa = SocketAddr::new(address, CHANNEL);
    match tokio::time::timeout(CONNECT_TIMEOUT, Stream::connect(sa)).await {
        Ok(Ok(stream)) => Ok(stream),
        Ok(Err(e)) => {
            debug!("Bluetooth SPP: connect to {sa} failed: {e}");
            Err(BluetoothIssue::Stack(e.to_string()).into())
        }
        Err(_) => {
            debug!("Bluetooth SPP: connect to {sa} timed out");
            Err(BluetoothIssue::Stack(format!("connecting to {sa} timed out")).into())
        }
    }
}

/// BlueZ's default adapter, refused before any I/O when there is none or it
/// is powered off.
async fn session_adapter() -> Result<(Session, Adapter)> {
    let session = Session::new().await.map_err(stack_error)?;
    let adapter = match session.default_adapter().await {
        Ok(adapter) => adapter,
        Err(e)
            if matches!(
                e.kind,
                bluer::ErrorKind::DoesNotExist | bluer::ErrorKind::NotAvailable
            ) =>
        {
            return Err(BluetoothIssue::NoAdapter.into());
        }
        Err(e) => return Err(stack_error(e)),
    };
    match adapter.is_powered().await {
        Ok(true) => {}
        Ok(false) => return Err(BluetoothIssue::PoweredOff.into()),
        Err(e) => debug!("Bluetooth SPP: adapter state unavailable: {e}"),
    }
    Ok((session, adapter))
}

/// Find the classic peers whose names `names` takes: the ones BlueZ already
/// knows, then those a short BR/EDR inquiry heard. A scan failure still
/// leaves known peers usable; with none, it is reported.
async fn discover(adapter: &Adapter, names: &[&'static str]) -> Result<Vec<Peer>> {
    let known_before: HashSet<Address> = adapter
        .device_addresses()
        .await
        .unwrap_or_default()
        .into_iter()
        .collect();
    let mut addresses: Vec<Address> = known_before.iter().copied().collect();
    let mut heard: HashSet<Address> = HashSet::new();
    let mut scan_error = None;
    let mut events = match adapter.discover_devices().await {
        Ok(events) => Some(events),
        Err(e) => {
            scan_error = Some(e);
            None
        }
    };
    if let Some(events) = events.as_mut() {
        let deadline = tokio::time::Instant::now() + SCAN_WINDOW;
        loop {
            match tokio::time::timeout_at(deadline, events.next()).await {
                Ok(Some(AdapterEvent::DeviceAdded(address))) => {
                    if !known_before.contains(&address) {
                        heard.insert(address);
                    }
                    if !addresses.contains(&address) {
                        addresses.push(address);
                    }
                }
                Ok(Some(_)) => {}
                Ok(None) | Err(_) => break,
            }
        }
    }
    // Query while discovery is still active, so BlueZ still reports the RSSI
    // of a device in range even when it already knew the device.
    let mut peers = Vec::new();
    for address in addresses {
        if let Ok(peer) = peer_at(adapter, address, heard.contains(&address)).await
            && matching_name(names, peer.name.as_deref()).is_some()
        {
            peers.push(peer);
        }
    }
    drop(events);
    peers.sort_by_key(Peer::standing);
    match scan_error {
        None => Ok(peers),
        Some(e) if peers.is_empty() => Err(stack_error(e)),
        Some(e) => {
            debug!("Bluetooth SPP: scan failed, using known devices: {e}");
            Ok(peers)
        }
    }
}

/// Read what BlueZ knows of one device. A missing name, connection state or
/// signal strength leaves that field empty; only an unreadable device is an
/// error, and discovery skips it.
async fn peer_at(adapter: &Adapter, address: Address, heard: bool) -> Result<Peer> {
    let device = adapter.device(address).map_err(stack_error)?;
    let name = match device.name().await {
        Ok(Some(name)) if !name.trim().is_empty() => Some(printable(name.trim())),
        _ => match device.alias().await {
            Ok(alias) if !alias.trim().is_empty() && !is_address_alias(alias.trim()) => {
                Some(printable(alias.trim()))
            }
            _ => None,
        },
    };
    let connected = device.is_connected().await.unwrap_or(false);
    let rssi = device.rssi().await.ok().flatten();
    debug!(
        "Bluetooth SPP: {address} name {:?} connected {connected} rssi {rssi:?} heard {heard}",
        name.as_deref()
    );
    Ok(Peer {
        address,
        name,
        connected,
        heard: heard || rssi.is_some(),
    })
}

fn stack_error(e: bluer::Error) -> Error {
    BluetoothIssue::Stack(e.to_string()).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;
    use tokio::io::duplex;

    fn addr(s: &str) -> Address {
        s.parse().unwrap()
    }

    fn peer(address: &str, name: Option<&str>, connected: bool, heard: bool) -> Peer {
        Peer {
            address: addr(address),
            name: name.map(str::to_string),
            connected,
            heard,
        }
    }

    #[test]
    fn connected_peers_rank_before_heard_and_known_ones() {
        let mut peers = vec![
            peer("12:34:56:78:9A:BC", Some("M"), false, false),
            peer("12:34:56:78:9A:BD", Some("M"), false, true),
            peer("12:34:56:78:9A:BE", Some("M"), true, false),
        ];
        peers.sort_by_key(Peer::standing);
        assert_eq!(peers[0].address, addr("12:34:56:78:9A:BE"));
        assert_eq!(tied_peers(&peers, Peer::standing), 1);
        let tied = vec![
            peer("12:34:56:78:9A:BC", Some("M"), false, true),
            peer("12:34:56:78:9A:BD", Some("M"), false, true),
        ];
        assert_eq!(tied_peers(&tied, Peer::standing), 2);
    }

    #[test]
    fn writes_and_reads_bytes_over_the_link() {
        let rt = runtime().unwrap();
        let (local, mut remote) = duplex(64);
        let spp = Spp::new(
            Box::new(LinuxStream::new(Box::new(local))),
            rt,
            "12:34:56:78:9A:BC".into(),
            None,
            1,
        );
        spp.write(b"*IDN?\n").unwrap();
        let mut got = [0u8; 8];
        let n = spp.rt.block_on(remote.read(&mut got)).unwrap();
        assert_eq!(&got[..n], b"*IDN?\n");
        spp.rt
            .block_on(async { remote.write_all(b"ok\n").await })
            .unwrap();
        let mut buf = [0u8; 8];
        assert_eq!(spp.read_timeout(&mut buf, 100).unwrap(), 3);
        assert_eq!(&buf[..3], b"ok\n");
    }

    #[test]
    fn a_silent_link_times_out_and_a_closed_one_is_lost() {
        let rt = runtime().unwrap();
        let (local, remote) = duplex(64);
        let spp = Spp::new(
            Box::new(LinuxStream::new(Box::new(local))),
            rt,
            "12:34:56:78:9A:BC".into(),
            None,
            1,
        );
        let mut buf = [0u8; 8];
        assert_eq!(spp.read_timeout(&mut buf, 10).unwrap(), 0);
        drop(remote);
        assert!(matches!(
            spp.read_timeout(&mut buf, 100),
            Err(Error::LinkLost)
        ));
        assert!(matches!(spp.write(b"x"), Err(Error::LinkLost)));
    }
}
