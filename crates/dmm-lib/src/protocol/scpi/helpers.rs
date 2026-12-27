//! The wire-level SCPI helpers: line I/O, the error queue and reply parsing.

use crate::error::{Error, Rejected, Result, Sent};
use crate::transport::Transport;
use log::debug;
use std::time::{Duration, Instant};

/// The error-queue query.
const ERROR_QUERY: &str = "SYST:ERR?";
/// The most errors a drain reads before giving up on a broken queue.
const MAX_ERROR_DRAIN: usize = 16;
/// The longest reply accepted for one SCPI line.
const MAX_LINE: usize = 4096;

/// One SCPI line session over a transport, with the meter's own error label
/// and reply budget.
pub(crate) struct Scpi<'a> {
    transport: &'a dyn Transport,
    id: &'static str,
    timeout_ms: i32,
}

impl<'a> Scpi<'a> {
    pub(crate) fn new(transport: &'a dyn Transport, id: &'static str, timeout_ms: i32) -> Self {
        Self {
            transport,
            id,
            timeout_ms,
        }
    }

    /// The same session with another reply budget: for one query a meter can
    /// answer slower than the rest of its commands.
    pub(crate) fn with_timeout(&self, timeout_ms: i32) -> Scpi<'a> {
        Scpi {
            transport: self.transport,
            id: self.id,
            timeout_ms,
        }
    }

    /// Send one command line, terminated by `\n`.
    pub(crate) fn write_line(&self, command: &str) -> Result<()> {
        let mut line = command.as_bytes().to_vec();
        line.push(b'\n');
        self.transport.write(&line)
    }

    /// Send one query line and read its response line.
    pub(crate) fn query_raw(&self, command: &str) -> Result<Vec<u8>> {
        self.write_line(command)?;
        read_line(self.transport, self.timeout_ms, self.id)
    }

    pub(crate) fn query(&self, command: &str) -> Result<String> {
        let raw = self.query_raw(command)?;
        String::from_utf8(raw)
            .map_err(|_| Error::invalid_response_msg(format!("{}: reply is not UTF-8", self.id)))
    }

    /// Drain the error queue: loop `SYSTem:ERRor?` until `0,"No error"`.
    pub(crate) fn drain_errors(&self) -> Result<()> {
        for _ in 0..MAX_ERROR_DRAIN {
            let line = self.query(ERROR_QUERY)?;
            let (code, text) = parse_error(&line, self.id)?;
            if code == 0 {
                return Ok(());
            }
            debug!("{}: drained error {code}: {text}", self.id);
        }
        Err(Error::invalid_response_msg(format!(
            "{}: the error queue did not drain",
            self.id
        )))
    }

    /// Send a set command: drain leftovers, send it, then read one error
    /// entry and report a non-zero one as `sent` rejected by the meter.
    pub(crate) fn set_command(&self, command: &str, sent: Sent) -> Result<()> {
        self.drain_errors()?;
        self.write_line(command)?;
        let line = self.query(ERROR_QUERY)?;
        let (code, text) = parse_error(&line, self.id)?;
        if code != 0 {
            debug!("{}: {command}: the meter queued {code}: {text}", self.id);
            return Err(Error::from(Rejected::ByMeter(sent)));
        }
        Ok(())
    }
}

/// Read one `\n`-terminated SCPI response, waiting up to `timeout_ms` across
/// all reads.
fn read_line(transport: &dyn Transport, timeout_ms: i32, id: &str) -> Result<Vec<u8>> {
    let deadline = Instant::now() + Duration::from_millis(timeout_ms.max(0) as u64);
    let mut out = Vec::new();
    let mut chunk = [0u8; 512];
    loop {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .map(|d| d.as_millis() as i32)
            .unwrap_or(0);
        if remaining <= 0 {
            return Err(Error::Timeout);
        }
        let n = transport.read_timeout(&mut chunk, remaining)?;
        if n == 0 {
            return Err(Error::Timeout);
        }
        out.extend_from_slice(&chunk[..n]);
        if out.ends_with(b"\n") {
            return Ok(out);
        }
        if out.len() > MAX_LINE {
            return Err(Error::invalid_response(
                format!("{id}: reply exceeds {MAX_LINE} bytes"),
                &out[..64],
            ));
        }
    }
}

/// One `*IDN?` reply's fields: maker, model, serial, firmware and version.
pub(crate) struct Idn<'a> {
    pub(crate) model: &'a str,
    pub(crate) firmware: &'a str,
}

/// Split one `*IDN?` reply line into its four fields. `None` unless it has
/// four comma-separated fields and a model.
pub(crate) fn parse_idn(line: &str) -> Option<Idn<'_>> {
    let line = line.trim();
    let mut fields = line.splitn(4, ',');
    let _maker = fields.next()?;
    let model = fields.next()?.trim();
    let _serial = fields.next()?;
    let firmware = fields.next()?.trim();
    if model.is_empty() {
        return None;
    }
    // The fourth field's first word names the firmware ("fw-name 1.2.3").
    let firmware_name = firmware.split_whitespace().next().unwrap_or(firmware);
    Some(Idn {
        model,
        firmware: firmware_name,
    })
}

/// Split a joined SCPI reply on `;` outside double quotes.
pub(crate) fn split_fields<'a>(text: &'a str, id: &str) -> Result<Vec<&'a str>> {
    let mut out = Vec::new();
    let mut quoted = false;
    let mut start = 0;
    for (i, ch) in text.char_indices() {
        match ch {
            '"' => quoted = !quoted,
            ';' if !quoted => {
                out.push(&text[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if quoted {
        return Err(Error::invalid_response_msg(format!(
            "{id}: joined reply has an unclosed quote"
        )));
    }
    out.push(&text[start..]);
    Ok(out)
}

/// Parse one numeric SCPI field as a finite `f64`.
pub(crate) fn parse_number(field: &str, id: &str) -> Result<f64> {
    let value: f64 = field
        .parse()
        .map_err(|_| Error::invalid_response_msg(format!("{id}: {field:?} is not a number")))?;
    if !value.is_finite() {
        return Err(Error::invalid_response_msg(format!(
            "{id}: {field:?} is not finite"
        )));
    }
    Ok(value)
}

/// Parse one `SYSTem:ERRor?` reply: `<code>,"<text>"` (or `0,"No error"`).
pub(crate) fn parse_error<'a>(line: &'a str, id: &str) -> Result<(i32, &'a str)> {
    let line = line.trim();
    let (code, rest) = line.split_once(',').ok_or_else(|| {
        Error::invalid_response_msg(format!("{id}: error queue reply {line:?} has no comma"))
    })?;
    let code: i32 = code.trim().parse().map_err(|_| {
        Error::invalid_response_msg(format!("{id}: error code {code:?} is not a number"))
    })?;
    let text = rest.trim().trim_matches('"');
    Ok((code, text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idn_splits_into_fields_and_takes_the_firmware_name() {
        let idn = parse_idn("Acme,DMM-1,0123,fw-name 1.2.3\n").unwrap();
        assert_eq!(idn.model, "DMM-1");
        assert_eq!(idn.firmware, "fw-name");
        assert!(parse_idn("only,three,fields").is_none());
        assert!(parse_idn("Acme,,0123,fw-name 1.2.3").is_none());
    }

    #[test]
    fn split_fields_respects_quotes_and_refuses_an_unclosed_one() {
        assert_eq!(
            split_fields("\"VOLT 6\";C;1;READ?", "test").unwrap(),
            ["\"VOLT 6\"", "C", "1", "READ?"]
        );
        assert_eq!(split_fields("\"A;B\";C", "test").unwrap(), ["\"A;B\"", "C"]);
        assert!(split_fields("\"A;B;C", "test").is_err());
    }

    #[test]
    fn parse_error_reads_the_code_and_text() {
        assert_eq!(
            parse_error("-222,\"Data out of range\"\n", "test").unwrap(),
            (-222, "Data out of range")
        );
        assert_eq!(
            parse_error("0,\"No error\"\n", "test").unwrap(),
            (0, "No error")
        );
        assert!(parse_error("no comma", "test").is_err());
        assert!(parse_error("abc,\"text\"", "test").is_err());
    }

    #[test]
    fn parse_number_refuses_non_numbers_and_non_finite_values() {
        assert_eq!(parse_number("+1.250000E+00", "test").unwrap(), 1.25);
        for bad in ["", "abc", "NaN", "inf", "-inf"] {
            assert!(parse_number(bad, "test").is_err(), "{bad:?}");
        }
    }
}
