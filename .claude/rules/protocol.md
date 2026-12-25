---
paths:
  - "crates/dmm-lib/**"
---

# Protocol and library rules (dmm-lib)

## Protocol correctness

- Protocol code is byte-level. Always validate checksums. Document byte offsets and masks with comments referencing `docs/research/<family>/reverse-engineered-protocol.md`.
- Comments say what the vendor does and cite the family spec section. They never name decompiled files or lines, vendor binaries, decompiler-invented names (`FUN_…`, `param_2`), the decompiler, the vendor's class, method or asset names, or community projects: those stay in `docs/research/<family>/`, and a citation is recorded in the spec before it leaves the code. Command and bit names from the vendor's protocol document or the spec's tables stay.
- Test parsing with known-good byte sequences captured from real device traces.
- **A protocol change is done only once it is verified against a real device.** Use `RUST_LOG=dmm_lib=trace cargo run --bin dmm-cli -- --device <id> debug` to capture raw bytes. Three major bugs (frame length, mode enum, flag bits) only surfaced against real hardware. Exempt: static data transcribed from a manual (spec tables); anything the meter does on the wire is not.
- For unsafe or HID parsing code: confirm a malformed response cannot panic (check buffer sizes, bounds).
- Our protocol understanding comes from reverse engineering, not official documentation. What hardware has confirmed is tagged in each family spec; what's pending is in `docs/research/<family>/verification.md`, and cross-family checks in `docs/verification-backlog.md`.
- Session time comes from `Dmm::clock()` — `Dmm::request_measurement` stamps every reading with it, so anything that reads elapsed session time takes it from there instead of `Instant::now()`. Hardware timeouts, settle delays and transport bring-up sleeps stay on `Instant` / `thread::sleep`: they pace physical USB, which no clock speeds up.
- Mocks must match real-device behavior: no impossible flag combinations (e.g. MIN+MAX simultaneously), correct data types for stored vs live values. Mocks that diverge create false confidence.
- A model offers the remote keys and commands its vendor app or manual sends, with the codes they use, and nothing more; its mock offers the same set.
- Per-meter bring-up that needs link control goes through a typed `Transport` method, never raw chip bytes sent from a protocol family.
- New per-model behaviour keys on the registry entry or a profile field, not on display-name strings, and runs only for the models that need it. A change that reaches already-supported meters must fix a problem they share, on purpose.

## Logging

- `log` crate, structured levels: `TRACE` for raw HID bytes, `DEBUG` for protocol events (request/response/checksum), `INFO` for connection state, `WARN` for recoverable issues (timeouts, retries), `ERROR` for failures.
- `RUST_LOG=dmm_lib=trace` should give complete wire-level debugging.
- Never log at `INFO` or above inside the measurement loop; per-frame trouble logs at `DEBUG`. The one exception is `report_unknown`'s first report of the process, logged at `INFO`.
- Both binaries show `dmm_lib` warnings by default, so a new `warn!` fires at most once per connect, detection or command.
- Data the spec doesn't cover (display text, a mode or range code, an undefined bit, a frame type) goes through `protocol::unrecognised::report_unknown`, not a bare `warn!` or `debug!`: it keeps the first report of the process, which each app asks the user to send, once. A code that decides a reading's scale, such as a range or a metric prefix, goes through `protocol::unknown_scale`, which gives no unit: the base unit would pass for a reading off by powers of a thousand. Only report what is outside the spec and the captures — a documented value, benign or not, stays silent, or every user of that meter sees the warning each session.

## Dependencies

- `dmm-lib` stays self-contained: only `hidapi` (on Android, where it does not build, `nusb` under `transport/hid_android.rs`, which stands in), `nusb` for USBTMC, `thiserror`, `log`, and — behind the `bluetooth` feature — `btleplug` with the `tokio` and `futures` its API needs, on Linux `bluer` for classic SPP/RFCOMM, on Windows the `windows` crate at btleplug's version for the one WinRT call btleplug cannot make (`transport/ble/winrt.rs`) and the WinRT classic SPP transport (`transport/spp/windows.rs`), and on Android its application's `SppHost` for classic SPP (`transport/spp_host.rs`) instead of another crate. No external utility crates — this is the core that talks to hardware.
