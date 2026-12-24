//! Classic Bluetooth SPP/RFCOMM on Windows through WinRT.
//!
//! Discovery and opening use the Windows Runtime classic Bluetooth APIs: an
//! association-endpoint query hears peers without pairing, and the RFCOMM
//! Serial Port service is resolved over SDP before a `StreamSocket` connects.

use super::{
    CONNECT_TIMEOUT, NAME, NAME_WINDOW, SCAN_WINDOW, Spp, SppStream, WRITE_TIMEOUT, cancellable,
    format_address, matching_name, not_found, parse_address, printable, runtime, tied_peers,
};
use crate::error::{BluetoothIssue, Error, Result};
use crate::transport::{Transport, is_address_alias, is_bd_addr};
use crate::{BluetoothListing, DeviceInfo};
use log::{debug, info};
use std::future::IntoFuture;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::time::Duration;
use windows::Devices::Bluetooth::Rfcomm::RfcommServiceId;
use windows::Devices::Bluetooth::{
    BluetoothAdapter, BluetoothCacheMode, BluetoothConnectionStatus, BluetoothDevice,
    BluetoothError,
};
use windows::Devices::Enumeration::{DeviceInformation, DeviceWatcher};
use windows::Devices::Radios::RadioState;
use windows::Foundation::TypedEventHandler;
use windows::Networking::Sockets::{SocketProtectionLevel, StreamSocket};
use windows::Storage::Streams::{DataReader, DataWriter, InputStreamOptions};
use windows::core::HSTRING;

/// The association-endpoint query for classic Bluetooth devices:
/// paired devices, and an inquiry for nearby unpaired ones.
const AQS_SELECTOR: &str = "System.Devices.DevObjectType:=5 AND \
    System.Devices.Aep.ProtocolId:=\"{E0CBF06C-CD8B-4647-BB8A-263B43F0F974}\" AND \
    (System.Devices.Aep.IsPaired:=System.StructuredQueryType.Boolean#False OR \
    System.Devices.Aep.IsPaired:=System.StructuredQueryType.Boolean#True OR \
    System.Devices.Aep.Bluetooth.IssueInquiry:=System.StructuredQueryType.Boolean#True)";

/// A connected WinRT RFCOMM stream and its buffered reader and writer.
struct WinStream {
    /// Keeps the socket alive while the reader and writer hold its streams.
    _socket: StreamSocket,
    reader: DataReader,
    writer: DataWriter,
}

impl WinStream {
    fn new(socket: StreamSocket) -> Result<Self> {
        let input = socket.InputStream().map_err(win_error)?;
        let output = socket.OutputStream().map_err(win_error)?;
        let reader = DataReader::CreateDataReader(&input).map_err(win_error)?;
        reader
            .SetInputStreamOptions(InputStreamOptions::Partial)
            .map_err(win_error)?;
        let writer = DataWriter::CreateDataWriter(&output).map_err(win_error)?;
        Ok(Self {
            _socket: socket,
            reader,
            writer,
        })
    }
}

impl SppStream for WinStream {
    fn write(&self, rt: &tokio::runtime::Runtime, data: &[u8]) -> Result<()> {
        if let Err(e) = self.writer.WriteBytes(data) {
            debug!("Bluetooth SPP: write failed: {e}");
            return Err(Error::LinkLost);
        }
        let op = match self.writer.StoreAsync() {
            Ok(op) => op,
            Err(e) => {
                debug!("Bluetooth SPP: write failed: {e}");
                return Err(Error::LinkLost);
            }
        };
        let wait = op.clone().into_future();
        let result = rt.block_on(async { tokio::time::timeout(WRITE_TIMEOUT, wait).await });
        match result {
            Ok(Ok(stored)) if stored as usize == data.len() => Ok(()),
            Ok(Ok(stored)) => {
                debug!(
                    "Bluetooth SPP: short write: {stored} of {} bytes",
                    data.len()
                );
                Err(Error::LinkLost)
            }
            Ok(Err(e)) => {
                debug!("Bluetooth SPP: write failed: {e}");
                Err(Error::LinkLost)
            }
            Err(_) => {
                let _ = op.Cancel();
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
        if buf.is_empty() {
            return Ok(0);
        }
        let timeout = Duration::from_millis(timeout_ms.max(0) as u64);
        let count = buf.len().min(u32::MAX as usize) as u32;
        let op = match self.reader.LoadAsync(count) {
            Ok(op) => op,
            Err(e) => {
                debug!("Bluetooth SPP: read failed: {e}");
                return Err(Error::LinkLost);
            }
        };
        let wait = op.clone().into_future();
        let result = rt.block_on(async { tokio::time::timeout(timeout, wait).await });
        match result {
            Err(_elapsed) => {
                let _ = op.Cancel();
                Ok(0)
            }
            Ok(Ok(0)) => Err(Error::LinkLost),
            Ok(Ok(n)) => {
                let n = (n as usize).min(buf.len());
                if let Err(e) = self.reader.ReadBytes(&mut buf[..n]) {
                    debug!("Bluetooth SPP: read failed: {e}");
                    return Err(Error::LinkLost);
                }
                Ok(n)
            }
            Ok(Err(e)) => {
                debug!("Bluetooth SPP: read failed: {e}");
                Err(Error::LinkLost)
            }
        }
    }
}

/// One classic Bluetooth peer the Windows stack knows about, with what
/// decides whether the open takes it.
struct Peer {
    address: u64,
    name: Option<String>,
    connected: bool,
    heard: bool,
}

impl Peer {
    fn selector(&self) -> String {
        format_address(self.address)
    }

    /// Best first: connected, heard in our scan, then only known to the
    /// stack.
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
    stream: WinStream,
    selector: String,
    advertised_name: Option<String>,
    tied: usize,
}

/// Whether the stack knows `selector` (a Bluetooth address) as a classic
/// Serial Port Profile device. False when the address is not one, the radio
/// is unavailable, or the SPP service is not known.
pub(crate) fn advertises_spp(selector: &str) -> bool {
    let Some(address) = parse_address(selector) else {
        return false;
    };
    let Ok(rt) = runtime() else {
        return false;
    };
    rt.block_on(async {
        if check_radio().await.is_err() {
            return false;
        }
        let Ok(device) = device_at(address).await else {
            return false;
        };
        let Ok(service_id) = RfcommServiceId::SerialPort() else {
            return false;
        };
        let Ok(op) = device
            .GetRfcommServicesForIdWithCacheModeAsync(&service_id, BluetoothCacheMode::Cached)
        else {
            return false;
        };
        let wait = op.clone().into_future();
        match tokio::time::timeout(CONNECT_TIMEOUT, wait).await {
            Ok(Ok(result)) => {
                result.Error().ok() == Some(BluetoothError::Success)
                    && result
                        .Services()
                        .ok()
                        .and_then(|services| services.Size().ok())
                        .is_some_and(|count| count > 0)
            }
            _ => {
                let _ = op.Cancel();
                false
            }
        }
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
    Ok(Box::new(Spp::new(
        Box::new(stream),
        rt,
        selector,
        advertised_name,
        tied,
    )))
}

/// Open the classic peer at `selector` (a Bluetooth address), whatever its
/// name, unless `stop` calls it off.
pub(crate) fn open_selected(
    selector: &str,
    stop: Option<&AtomicBool>,
) -> Result<Box<dyn Transport>> {
    let address =
        parse_address(selector).ok_or_else(|| Error::AdapterNotFound(selector.to_string()))?;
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
    Ok(Box::new(Spp::new(
        Box::new(stream),
        rt,
        selector,
        advertised_name,
        tied,
    )))
}

/// The classic Bluetooth peers in range whose names `names` takes, for
/// `dmm-cli list` and the GUI's Bluetooth device picker.
pub(crate) fn list(names: &[&'static str]) -> Result<BluetoothListing> {
    if names.is_empty() {
        return Ok(BluetoothListing::default());
    }
    let rt = runtime()?;
    rt.block_on(async {
        check_radio().await?;
        let peers = discover(names).await?;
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
    check_radio().await?;
    let mut peers = discover(names).await?;
    let tied = tied_peers(&peers, Peer::standing);
    if tied > 1 {
        info!("{tied} Bluetooth SPP devices match equally well; it took the first it found.");
    }
    let Some(peer) = peers.drain(..).next() else {
        return Err(not_found(None));
    };
    let device = device_at(peer.address).await?;
    let socket = connect_with_timeout(&device).await?;
    let stream = WinStream::new(socket)?;
    Ok(Opened {
        stream,
        selector: peer.selector(),
        advertised_name: peer.name,
        tied,
    })
}

async fn open_selected_async(address: u64) -> Result<Opened> {
    check_radio().await?;
    let device = device_at(address).await?;
    let mut name = device_name(&device, None);
    let socket = connect_with_timeout(&device).await?;
    if name.is_none() {
        name = discover_name(address).await;
    }
    let stream = WinStream::new(socket)?;
    Ok(Opened {
        stream,
        selector: format_address(address),
        advertised_name: name,
        tied: 1,
    })
}

/// Refuse a missing or disabled radio before any scan or connect. Query
/// failures fall through to discovery, whose errors say what is wrong.
async fn check_radio() -> Result<()> {
    let adapter = match BluetoothAdapter::GetDefaultAsync() {
        Ok(op) => match op.into_future().await {
            Ok(adapter) => adapter,
            Err(e) => {
                debug!("Bluetooth SPP: no default adapter: {e}");
                return Err(BluetoothIssue::NoAdapter.into());
            }
        },
        Err(e) => {
            debug!("Bluetooth SPP: no default adapter: {e}");
            return Err(BluetoothIssue::NoAdapter.into());
        }
    };
    if let Ok(false) = adapter.IsClassicSupported() {
        return Err(BluetoothIssue::NoAdapter.into());
    }
    let Ok(op) = adapter.GetRadioAsync() else {
        return Ok(());
    };
    let Ok(radio) = op.into_future().await else {
        return Ok(());
    };
    let state = radio.State().unwrap_or(RadioState::Unknown);
    if state == RadioState::Off || state == RadioState::Disabled {
        return Err(BluetoothIssue::PoweredOff.into());
    }
    Ok(())
}

async fn device_at(address: u64) -> Result<BluetoothDevice> {
    let op = BluetoothDevice::FromBluetoothAddressAsync(address).map_err(win_error)?;
    op.into_future().await.map_err(win_error)
}

async fn device_from_info(info: &DeviceInformation) -> Option<BluetoothDevice> {
    let id = info.Id().ok()?;
    let op = BluetoothDevice::FromIdAsync(&id).ok()?;
    op.into_future().await.ok()
}

/// Find the classic peers whose names `names` takes: a five-second
/// association-endpoint inquiry and the devices the stack already knows.
async fn discover(names: &[&'static str]) -> Result<Vec<Peer>> {
    let filter = HSTRING::from(AQS_SELECTOR);
    let watcher = DeviceInformation::CreateWatcherAqsFilter(&filter).map_err(win_error)?;
    let (tx, rx) = mpsc::channel();
    let token = watcher
        .Added(&TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(
            move |_sender, info| {
                if let Ok(info) = info.ok() {
                    let _ = tx.send(info.clone());
                }
                Ok(())
            },
        ))
        .map_err(win_error)?;
    watcher.Start().map_err(win_error)?;

    let deadline = tokio::time::Instant::now() + SCAN_WINDOW;
    let mut infos = Vec::new();
    let mut seen = std::collections::HashSet::new();
    loop {
        while let Ok(info) = rx.try_recv() {
            if let Ok(id) = info.Id()
                && seen.insert(id.to_string_lossy())
            {
                infos.push(info);
            }
        }
        let now = tokio::time::Instant::now();
        if now >= deadline {
            break;
        }
        tokio::time::sleep((deadline - now).min(Duration::from_millis(50))).await;
    }
    let _ = watcher.Stop();
    let _ = watcher.RemoveAdded(token);
    while let Ok(info) = rx.try_recv() {
        if let Ok(id) = info.Id()
            && seen.insert(id.to_string_lossy())
        {
            infos.push(info);
        }
    }

    let mut peers = Vec::new();
    for info in &infos {
        let Some(device) = device_from_info(info).await else {
            continue;
        };
        let Ok(address) = device.BluetoothAddress() else {
            continue;
        };
        let name = device_name(&device, Some(info));
        if matching_name(names, name.as_deref()).is_none() {
            continue;
        }
        let connected = matches!(
            device.ConnectionStatus(),
            Ok(BluetoothConnectionStatus::Connected)
        );
        debug!(
            "Bluetooth SPP: {} name {:?} connected {connected}",
            format_address(address),
            name.as_deref()
        );
        peers.push(Peer {
            address,
            name,
            connected,
            heard: true,
        });
    }
    peers.sort_by_key(Peer::standing);
    Ok(peers)
}

/// A short inquiry for the device's name when the stack did not know it yet.
async fn discover_name(address: u64) -> Option<String> {
    let selector = BluetoothDevice::GetDeviceSelectorFromBluetoothAddress(address).ok()?;
    let op = DeviceInformation::FindAllAsyncAqsFilter(&selector).ok()?;
    let wait = op.clone().into_future();
    let infos = match tokio::time::timeout(NAME_WINDOW, wait).await {
        Ok(Ok(infos)) => infos,
        _ => {
            let _ = op.Cancel();
            return None;
        }
    };
    let count = infos.Size().ok()?;
    for i in 0..count {
        let Ok(info) = infos.GetAt(i) else {
            continue;
        };
        if let Some(name) = info_name(&info) {
            return Some(name);
        }
        if let Some(device) = device_from_info(&info).await
            && let Some(name) = device_name(&device, Some(&info))
        {
            return Some(name);
        }
    }
    None
}

/// Resolve the RFCOMM Serial Port service over SDP and connect with
/// encryption allowed but no authentication (pairing) required.
async fn connect_with_timeout(device: &BluetoothDevice) -> Result<StreamSocket> {
    match tokio::time::timeout(CONNECT_TIMEOUT, connect_device(device)).await {
        Ok(result) => result,
        Err(_) => Err(BluetoothIssue::Stack(
            "connecting to the Bluetooth SPP service timed out".into(),
        )
        .into()),
    }
}

async fn connect_device(device: &BluetoothDevice) -> Result<StreamSocket> {
    let service_id = RfcommServiceId::SerialPort().map_err(win_error)?;
    let result = device
        .GetRfcommServicesForIdWithCacheModeAsync(&service_id, BluetoothCacheMode::Uncached)
        .map_err(win_error)?
        .into_future()
        .await
        .map_err(win_error)?;
    let error = result.Error().map_err(win_error)?;
    if error != BluetoothError::Success {
        return Err(BluetoothIssue::Stack(format!(
            "Bluetooth SPP service discovery failed: {error:?}"
        ))
        .into());
    }
    let services = result.Services().map_err(win_error)?;
    if services.Size().map_err(win_error)? == 0 {
        return Err(BluetoothIssue::Stack(
            "the Bluetooth device has no Serial Port service".into(),
        )
        .into());
    }
    let service = services.GetAt(0).map_err(win_error)?;
    let host = service.ConnectionHostName().map_err(win_error)?;
    let name = service.ConnectionServiceName().map_err(win_error)?;
    let socket = StreamSocket::new().map_err(win_error)?;
    socket
        .ConnectWithProtectionLevelAsync(
            &host,
            &name,
            SocketProtectionLevel::BluetoothEncryptionAllowNullAuthentication,
        )
        .map_err(win_error)?
        .into_future()
        .await
        .map_err(win_error)?;
    Ok(socket)
}

/// The peer's advertised name, ignoring an empty name or one that is only the
/// address.
fn device_name(device: &BluetoothDevice, info: Option<&DeviceInformation>) -> Option<String> {
    let name = device
        .Name()
        .ok()
        .map(|name| name.to_string_lossy())
        .filter(|name| !name.trim().is_empty())
        .or_else(|| info.and_then(info_name))?;
    let name = name.trim();
    if is_address_alias(name) || is_bd_addr(name) {
        None
    } else {
        Some(printable(name))
    }
}

fn info_name(info: &DeviceInformation) -> Option<String> {
    let name = info.Name().ok()?.to_string_lossy();
    let name = name.trim();
    if name.is_empty() || is_address_alias(name) || is_bd_addr(name) {
        None
    } else {
        Some(printable(name))
    }
}

fn win_error(e: windows::core::Error) -> Error {
    BluetoothIssue::Stack(e.to_string()).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(address: u64, connected: bool, heard: bool) -> Peer {
        Peer {
            address,
            name: Some("M".into()),
            connected,
            heard,
        }
    }

    #[test]
    fn connected_peers_rank_before_heard_and_known_ones() {
        let mut peers = vec![
            peer(0x123456789ABC, false, false),
            peer(0x123456789ABD, false, true),
            peer(0x123456789ABE, true, false),
        ];
        peers.sort_by_key(Peer::standing);
        assert_eq!(peers[0].selector(), "12:34:56:78:9A:BE");
        assert_eq!(tied_peers(&peers, Peer::standing), 1);
        let tied = vec![
            peer(0x123456789ABC, false, true),
            peer(0x123456789ABD, false, true),
        ];
        assert_eq!(tied_peers(&tied, Peer::standing), 2);
    }
}
