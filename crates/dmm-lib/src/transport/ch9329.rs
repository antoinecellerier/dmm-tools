use crate::error::{Error, Result};
use crate::transport::hid::HidDevice;
use crate::transport::{Link, Transport, open};
use log::{debug, trace};

/// WCH CH9329 VID.
pub(crate) const VID: u16 = 0x1A86;
/// CH9329 PID (HID-to-UART bridge, used in UT-D09 cable).
pub(crate) const PID: u16 = 0xE429;
/// The bridge's name in a registry entry's links, in `dmm-cli list` and in
/// detection.
pub(crate) const NAME: &str = "CH9329";

/// HID report size: 1 byte report ID + 64 bytes data.
const HID_REPORT_SIZE: usize = 65;
/// Maximum UART payload bytes per HID report (bytes 2..64).
const MAX_UART_PAYLOAD: usize = 63;

/// The HID report for `data`: report ID 0, the UART data length, then the
/// payload, zero-padded. More than one report holds is refused unsent.
fn output_report(data: &[u8]) -> Result<[u8; HID_REPORT_SIZE]> {
    if data.len() > MAX_UART_PAYLOAD {
        return Err(Error::invalid_response_msg(format!(
            "data too large for single {NAME} HID report: {} bytes (max {MAX_UART_PAYLOAD})",
            data.len()
        )));
    }
    let mut report = [0u8; HID_REPORT_SIZE];
    report[1] = data.len() as u8;
    report[2..2 + data.len()].copy_from_slice(data);
    Ok(report)
}

/// CH9329 HID transport wrapping a `HidDevice`.
///
/// The CH9329 uses a simple HID report framing for UART data:
/// - Byte 0: Report ID (always 0x00), which a read may leave out
///   (`locate_rx_payload`)
/// - Byte 1: UART data length
/// - Bytes 2..2+len: UART payload
pub(crate) struct Ch9329 {
    device: HidDevice,
    /// What [`Transport::cable_serial`] reports, read while opening.
    serial: Option<String>,
}

impl Ch9329 {
    /// Take an already-opened HID device. Nothing is sent: the CH9329 may
    /// come pre-configured at 9600 baud by UNI-T. If data doesn't flow, the
    /// `read_config` / config write sequence may be needed.
    pub(crate) fn open(device: HidDevice) -> Result<Self> {
        debug!("{NAME}: opening device (VID={VID:#06x} PID={PID:#06x})");
        debug!("{NAME}: skipping config init (assumed pre-configured at 9600 baud)");
        debug!("{NAME}: if data doesn't flow, try RUST_LOG=dmm_lib=trace to see raw HID reports");
        Ok(Self {
            serial: open::cable_serial(&device),
            device,
        })
    }

    /// Read the CH9329 configuration (128 bytes in 4 chunks).
    ///
    /// The vendor DLL uses HidD_SetOutputReport/HidD_GetInputReport (output reports
    /// via control pipe), but hidapi only exposes feature reports via
    /// send_feature_report/get_feature_report. This may not work — the CH9329 might
    /// only accept config commands on the output report endpoint. If this fails,
    /// we may need platform-specific code or a different HID library.
    ///
    /// This function is not called during normal operation (config init is
    /// skipped), and the UT181A cables reported so far stream without it
    /// (issue #5). Kept as a diagnostic for a cable that does not.
    #[expect(
        dead_code,
        reason = "a diagnostic for a cable that does not stream unconfigured"
    )]
    pub(crate) fn read_config(&self) -> Result<[u8; 128]> {
        let mut config = [0u8; 128];
        let offsets: [u8; 4] = [0x00, 0x20, 0x40, 0x60];

        for (i, &offset) in offsets.iter().enumerate() {
            let mut cmd = [0u8; HID_REPORT_SIZE];
            cmd[0] = 0x00; // report ID
            cmd[1] = 0xA0; // config read command
            cmd[2] = offset;
            cmd[3] = 0x20; // chunk size

            trace!("{NAME} config read cmd[{i}]: {:02X?}", &cmd[..4]);
            self.device.send_feature_report(&cmd).map_err(Error::Hid)?;

            std::thread::sleep(std::time::Duration::from_millis(100));

            let mut resp = [0u8; HID_REPORT_SIZE];
            let n = self
                .device
                .get_feature_report(&mut resp)
                .map_err(Error::Hid)?;
            trace!(
                "{NAME} config read resp[{i}] ({n} bytes): {:02X?}",
                &resp[..n.min(HID_REPORT_SIZE)]
            );

            let chunk_start = i * 32;
            let src_start = 1; // skip report ID byte
            let copy_len = 32.min(n.saturating_sub(src_start));
            config[chunk_start..chunk_start + copy_len]
                .copy_from_slice(&resp[src_start..src_start + copy_len]);
        }

        debug!("{NAME} config (128 bytes): {:02X?}", config);
        Ok(config)
    }
}

impl Transport for Ch9329 {
    fn write(&self, data: &[u8]) -> Result<()> {
        let report = output_report(data)?;
        trace!("{NAME} TX: {:02X?}", &report[..2 + data.len()]);
        self.device.write(&report)?;
        Ok(())
    }

    fn read_timeout(&self, buf: &mut [u8], timeout_ms: i32) -> Result<usize> {
        let mut raw = [0u8; HID_REPORT_SIZE];
        let n = self.device.read_timeout(&mut raw, timeout_ms)?;
        if n == 0 {
            return Ok(0);
        }

        let payload = locate_rx_payload(&raw[..n]);
        let actual = payload.len().min(buf.len());
        buf[..actual].copy_from_slice(&payload[..actual]);
        trace!(
            "{NAME} RX ({actual} bytes, raw[0]={:#04x}): {:02X?}",
            raw[0],
            &buf[..actual]
        );
        Ok(actual)
    }

    fn transport_info(&self) -> Result<Option<String>> {
        Ok(Some(format!("{NAME} HID-to-UART bridge (WCH)")))
    }

    fn transport_name(&self) -> &'static str {
        NAME
    }

    fn link(&self) -> Option<Link> {
        Some(Link::UsbCable)
    }

    fn cable_serial(&self) -> Option<&str> {
        self.serial.as_deref()
    }
}

/// The UART payload carried by one raw CH9329 HID report.
///
/// The report layout is:
///   byte 0: report ID (0x00) — left out where hidapi gives none
///   byte 1: UART data length
///   bytes 2+: UART payload
///
/// hidapi puts a report ID first only when the device numbers its reports,
/// on Linux as on Windows and macOS. This one is written to with ID 0,
/// hidapi's value for unnumbered reports, so byte 0 should be the length on
/// all three. The two layouts are told apart by whether byte 0 reads as a
/// report ID (0x00) or as a length, so a report without an ID whose length is
/// 0 is taken for one with an ID.
///
/// The result is clamped to the bytes that actually arrived, so a length
/// byte claiming more than the report holds yields only what is there.
fn locate_rx_payload(report: &[u8]) -> &[u8] {
    let (payload_len, payload_start) = if report.len() >= 2 && report[0] == 0x00 {
        // Report ID present: byte 0 = 0x00 (report ID), byte 1 = length
        (report[1] as usize, 2)
    } else if !report.is_empty() {
        // No report ID: byte 0 = length. This is the expected layout, not
        // an anomaly, so it is not worth a log line of its own — it would
        // fire on every report, and
        // `framing::read_uart_bytes` calls this up to MAX_EMPTY_READS
        // (256) times per frame. The `trace!` in `read_timeout` records
        // raw[0], which is what tells the two layouts apart if the data
        // ever looks wrong and the offset needs platform-specific tuning.
        (report[0] as usize, 1)
    } else {
        return &[];
    };

    let available = report.len().saturating_sub(payload_start);
    &report[payload_start..payload_start + payload_len.min(available)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vid_pid_constants() {
        assert_eq!(VID, 0x1A86, "WCH VID");
        assert_eq!(PID, 0xE429, "CH9329 PID");
    }

    #[test]
    fn max_payload_within_report() {
        // 65-byte report: 1 report ID + 1 length + 63 payload
        assert_eq!(MAX_UART_PAYLOAD, 63);
        assert_eq!(HID_REPORT_SIZE, 65);
    }

    #[test]
    fn write_report_framing() {
        let data = [0xAB, 0xCD, 0x03, 0x5E, 0x01, 0xD9];
        let report = output_report(&data).unwrap();
        assert_eq!(report[..2], [0x00, 6]); // report ID, length
        assert_eq!(report[2..8], data);
        assert!(report[8..].iter().all(|&b| b == 0)); // padding
    }

    /// More than one report holds is refused unsent.
    #[test]
    fn an_oversize_write_is_refused() {
        assert_eq!(output_report(&[0x5A; MAX_UART_PAYLOAD]).unwrap()[1], 63);
        assert!(output_report(&[0x5A; MAX_UART_PAYLOAD + 1]).is_err());
    }

    /// A 0x00 report ID in front: byte 1 is the length.
    #[test]
    fn rx_payload_with_report_id() {
        let expected: &[u8] = &[0xAB, 0xCD, 0x03];
        assert_eq!(locate_rx_payload(&[0x00, 3, 0xAB, 0xCD, 0x03]), expected);
    }

    /// No report ID, as hidapi reads unnumbered reports: byte 0 is the
    /// length and the same payload sits one byte earlier.
    #[test]
    fn rx_payload_without_report_id() {
        let expected: &[u8] = &[0xAB, 0xCD, 0x03];
        assert_eq!(locate_rx_payload(&[3, 0xAB, 0xCD, 0x03]), expected);
    }

    #[test]
    fn rx_payload_of_empty_report() {
        assert!(locate_rx_payload(&[]).is_empty());
        // Header present, but the report declares no UART data.
        assert!(locate_rx_payload(&[0x00, 0]).is_empty());
    }

    /// A length byte claiming more than arrived must yield the bytes that are
    /// there rather than index past the end of the report.
    #[test]
    fn rx_payload_length_beyond_report() {
        let expected: &[u8] = &[0xAB, 0xCD];
        assert_eq!(locate_rx_payload(&[0x00, 63, 0xAB, 0xCD]), expected);
        // A lone report-ID byte is read as a zero length in the stripped
        // layout, which leaves no payload rather than a one-byte overrun.
        assert!(locate_rx_payload(&[0x00]).is_empty());
    }
}
