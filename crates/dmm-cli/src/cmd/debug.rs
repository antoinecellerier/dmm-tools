//! `debug`: raw frames beside what they decoded to, for protocol work.
//!
//! The frame lines on stdout are the dump itself and stay as they are; the
//! labels and errors on stderr are in the run's language (`cli/debug.ftl`).

use super::{called_off, setup_ctrlc};
use crate::open::open_with_help;
use console::style;
use dmm_lib::error::ErrorKind;
use dmm_lib::measurement::Measurement;
use dmm_lib::protocol::registry::Selection;
use dmm_lib::stream::{MeasurementStream, StreamEvent};
use dmm_shared::tr;
use std::io::{self, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub(crate) fn cmd_debug(
    selection: Selection,
    opts: dmm_lib::OpenOptions<'_>,
    count: usize,
    interval_ms: u64,
) -> Result<(), crate::l10n::Failure> {
    let stop = setup_ctrlc()?;
    let l = crate::l10n::get();

    let opts = dmm_lib::OpenOptions {
        stop: Some(&stop),
        ..opts
    };
    let (mut dmm, _device) = match open_with_help(selection, opts) {
        Err(e) if called_off(&e) => return Ok(()),
        opened => opened?,
    };

    // Show transport info before entering measurement loop
    eprintln!(
        "{} {}",
        style(tr!(l, "debug-transport-label")).dim(),
        dmm.transport().transport_name()
    );
    if let Some(info) = super::link_detail(l, dmm.transport().transport_info()) {
        eprintln!("{} {info}", style(tr!(l, "debug-bridge-label")).dim());
    }
    if let Some(status) = super::link_detail(l, dmm.transport().transport_status()) {
        eprintln!("{} {status}", style(tr!(l, "debug-status-label")).dim());
    }

    debug_loop(
        &stop,
        &mut dmm,
        count,
        interval_ms,
        &mut io::stdout().lock(),
    )
}

/// Print `count` frames from `dmm` to `out` (0: until Ctrl+C raises `stop`),
/// one every `interval_ms`, going on past a frame that won't read and ending
/// on a lost link.
fn debug_loop<T: dmm_lib::transport::Transport>(
    stop: &Arc<AtomicBool>,
    dmm: &mut dmm_lib::Dmm<T>,
    count: usize,
    interval_ms: u64,
    out: &mut impl Write,
) -> Result<(), crate::l10n::Failure> {
    let l = crate::l10n::get();
    let tick = Duration::from_millis(interval_ms);
    let mut i = 0;
    let cancel = Arc::clone(stop);
    let mut stream =
        MeasurementStream::new(dmm, tick).with_cancel(move || cancel.load(Ordering::SeqCst));

    while !stop.load(Ordering::SeqCst) && (count == 0 || i < count) {
        match stream.tick() {
            Ok(StreamEvent::Measurement(m)) => {
                crate::open::warn_other_data(stream.dmm());
                crate::open::warn_unlisted_name(stream.dmm());
                crate::open::warn_late_readings(&mut stream);
                // A frame without a main reading has its digits on the
                // sub-value it carries instead.
                let absent = !m.has_main_reading();
                let display = m
                    .display_raw
                    .as_deref()
                    .or_else(|| {
                        absent
                            .then(|| m.aux_values.iter().find_map(|a| a.display_raw.as_deref()))
                            .flatten()
                    })
                    .unwrap_or("(none)");
                match print_frame(out, i, &m, display, absent) {
                    // Piped into `head`, which has its lines.
                    Err(e) if e.kind() == io::ErrorKind::BrokenPipe => break,
                    printed => printed?,
                }
            }
            // Only a replay ends, and `debug` reads a meter.
            Ok(StreamEvent::Ended) => break,
            // No wake is set: nothing else acts between readings.
            Ok(StreamEvent::Woken) => {}
            Ok(StreamEvent::Timeout { .. }) => {
                eprintln!(
                    "{} {}",
                    style(format!("[{i}]")).dim(),
                    style(tr!(l, "debug-timeout")).red()
                );
            }
            // A read Ctrl+C cut short: the flag it raises ends the run,
            // whatever error the read came back with.
            Err(e) if e.is_interrupted() || stop.load(Ordering::SeqCst) => break,
            // One frame that didn't read: the next may, and showing it is
            // what `debug` is for.
            Err(e) if matches!(e.kind(), ErrorKind::Protocol | ErrorKind::Timeout) => {
                eprintln!(
                    "{} {}",
                    style(format!("[{i}]")).dim(),
                    style(tr!(l, "debug-frame-error", error = l.error(&e))).red()
                );
            }
            // The link is gone: every read after fails at once, so going on
            // would only flood the terminal.
            Err(e) => return Err(e.into()),
        }
        i += 1;
    }

    Ok(())
}

/// One frame's line on stdout: the raw frame beside what it decoded to, and
/// `display`, the digits it showed.
fn print_frame(
    out: &mut impl Write,
    i: usize,
    m: &Measurement,
    display: &str,
    absent: bool,
) -> io::Result<()> {
    writeln!(
        out,
        "{} mode_raw={:04X} display={:?} progress={:?} flags={} raw={:02X?} \u{2192} {}",
        style(format!("[{i}]")).dim(),
        m.mode_raw,
        display,
        m.progress,
        m.flags,
        m.raw_payload,
        style(format!("{m}")).green(),
    )?;
    // The secondary displays a UT181A or UT171 sends alongside the reading;
    // nothing else in the debug line shows them. A frame without a main
    // reading printed them after the arrow.
    if !m.aux_values.is_empty() && !absent {
        writeln!(
            out,
            "    {} {}",
            style("sub-values:").dim(),
            m.aux_summary()
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{NO_FLAGS, ut61eplus_frame};
    use dmm_lib::error::Error;
    use dmm_lib::transport::mock::MockTransport;

    /// A UT61E+ on `transport`.
    fn meter(transport: MockTransport) -> dmm_lib::Dmm<MockTransport> {
        let device = dmm_lib::protocol::registry::find_device("ut61eplus").unwrap();
        dmm_lib::Dmm::new(transport, (device.new_protocol)()).unwrap()
    }

    /// A reading of 5.209 V DC.
    fn good_frame() -> Vec<u8> {
        ut61eplus_frame(0x02, b"  5.209", NO_FLAGS)
    }

    /// Five frames from `transport`, with the lines they printed.
    fn five_frames(transport: MockTransport) -> (Result<(), crate::l10n::Failure>, String) {
        let mut dmm = meter(transport);
        let mut out = Vec::new();
        let stop = Arc::new(AtomicBool::new(false));
        let ended = debug_loop(&stop, &mut dmm, 5, 0, &mut out);
        let printed = console::strip_ansi_codes(&String::from_utf8(out).unwrap()).into_owned();
        (ended, printed)
    }

    /// A frame that won't read is shown and passed over; a lost link ends
    /// the run in its error rather than flooding the terminal.
    #[test]
    fn a_bad_frame_is_passed_over_and_a_lost_link_ends_the_run() {
        let mut bad = good_frame();
        *bad.last_mut().unwrap() ^= 0xFF;
        let (ended, printed) = five_frames(
            MockTransport::new(vec![good_frame(), bad]).fail_after(2, || Error::LinkLost),
        );
        assert!(
            matches!(&ended, Err(f) if matches!(f.lib(), Some(Error::LinkLost))),
            "{ended:?}"
        );
        assert!(printed.starts_with("[0] mode_raw=0002"), "{printed}");
        assert_eq!(printed.lines().count(), 1, "{printed}");
    }

    /// A read Ctrl+C cut short ends the run cleanly, after the frames read.
    #[test]
    fn a_read_cut_short_ends_the_run_cleanly() {
        let (ended, printed) =
            five_frames(MockTransport::new(vec![good_frame()]).fail_after(1, Error::interrupted));
        ended.unwrap();
        assert_eq!(printed.lines().count(), 1, "{printed}");
    }

    /// A reader gone from the pipe, as `head` goes, ends the run cleanly.
    #[test]
    fn a_closed_pipe_ends_the_run_cleanly() {
        struct ClosedPipe(usize);
        impl Write for ClosedPipe {
            fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
                self.0 += 1;
                Err(io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut dmm = meter(MockTransport::new(vec![good_frame(); 5]));
        let mut pipe = ClosedPipe(0);
        let stop = Arc::new(AtomicBool::new(false));
        debug_loop(&stop, &mut dmm, 5, 0, &mut pipe).unwrap();
        assert_eq!(pipe.0, 1, "nothing more is written once the reader is gone");
    }
}
