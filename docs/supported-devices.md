# Supported Devices

<!-- Keep this file updated when adding support for new models. -->

Most supported meters talk over a USB cable; the UT-D07
Bluetooth adapters serve the meters listed for them below, and the UT60BT,
UT202BT, ZOTEK meters, EEVblog 121GW, Brymen BM788BT/BM787BT, OWON's meters
(UNI-T's UT217A and UT217B among them) and the Voltcraft VC871, VC891, VC915 and VC925 PV have Bluetooth built in. The tool works out which link and which
meter are attached from the bytes the meter sends ([how](detection-design.md)),
so the default `auto` device finds most meters once their data transmission
is on, as listed per family below.

**✅ Verified** means the model's modes and commands have run on real hardware,
short of a few localized checks listed in the family's open checks. **🟡 Partly
verified** means connection and the main modes are confirmed, and whole modes
or commands are still to verify. **🧪 Experimental** means the protocol was
reverse-engineered from vendor software and manuals. Short of verified, the
linked issue collects hardware reports and the tool prints a warning on
connect. The per-family research is under [docs/research/](research/); what
remains to verify is in each family's list, indexed in the [verification
backlog](verification-backlog.md).

## Cables and adapters

| Cable | Chip | VID:PID | Direction | Meters | Confirmed with |
|---|---|---|---|---|---|
| UT-D09 | CP2110 | `10C4:EA80` | both ways | UT61+/UT161, UT171, older UT181A units | UT61E+, UT161E ([#7](https://github.com/antoinecellerier/dmm-tools/issues/7)) |
| The meter's own USB cable or adaptor | CP2110 (unconfirmed on the VC-890) | `10C4:EA80` | both ways | UT8802/UT8803, Voltcraft VC-880/VC650BT/VC-890 | — |
| UT-D09 | CH9329 | `1A86:E429` | both ways | UT181A, UT171, UT243 per [UNI-T's page](https://meters.uni-trend.com/product/ut-d-series-2/) | UT181A (two units, [#5](https://github.com/antoinecellerier/dmm-tools/issues/5)), UT61B+ ([#19](https://github.com/antoinecellerier/dmm-tools/issues/19)), UT161E and UT161D ([#7](https://github.com/antoinecellerier/dmm-tools/issues/7)) |
| UT-D04 | CH9325 / HE2325U | `1A86:E008` | meter to PC (these meters take no commands) | UT803, UT804, and the UT71A–E per [UNI-T's accessory page](https://meters.uni-trend.com.cn/content/4381.html) | UT804 on Linux and Windows ([#16](https://github.com/antoinecellerier/dmm-tools/issues/16)), UT71D on Linux ([#22](https://github.com/antoinecellerier/dmm-tools/issues/22)) |
| BU-86X kit (BC-86X cable) | — | `0820:0001` | both ways | Brymen BM869s, BM867s, BM829s, BM827s, BM822s, BM821s, BM525s, BM521s per Brymen's manuals; Minipa ET-2517A and ET-2615A per Minipa's manual | BM827s (Minipa ET-2517A) and BM525s (Minipa ET-2615A) on Windows ([#35](https://github.com/antoinecellerier/dmm-tools/issues/35), [#36](https://github.com/antoinecellerier/dmm-tools/issues/36)) |
| UT-D02 | RS232 level converter | — | both ways | serial port, not USB; not supported | — |
| UT-D07B | Bluetooth LE | — | both ways | UT61+/UT161, UT171, UT181 series per [UNI-T's page](https://meters.uni-trend.com/product/ut-d-series/) | UT61E+ ([#25](https://github.com/antoinecellerier/dmm-tools/issues/25)) |
| UT-D07A | Bluetooth LE | — | both ways | UT71, UT171, UT181 series per [UNI-T's page](https://meters.uni-trend.com/product/ut-d-series/) | — untested ([#25](https://github.com/antoinecellerier/dmm-tools/issues/25)) |
| The meter's own USB link | USBTMC | `1209:D040` | both ways | Alientek DM40 running opendm40 | DM40C on Linux ([open checks](research/opendm40/verification.md)) |
| The meter's built-in Bluetooth | Classic SPP (RFCOMM channel 1) | — | both ways | Alientek DM40 running opendm40 | Linux; DM40C. Android 14 paired; Windows 10 1803+ untested ([open checks](research/opendm40/verification.md)) |

## Alientek DM40 (opendm40)

Bench multimeter. Links: the meter's own USB cable over its USBTMC interface
(VID:PID `1209:D040`), and its built-in classic Bluetooth serial port
(`C-0-ATK-DM40-CALI` or `C-1-ATK-DM40-CALI`, RFCOMM channel 1; Linux, Windows
10 1803+ and Android). The
meter must run the open-source opendm40 firmware (target version 0.4.1); the stock firmware has no USB remote link and
its Bluetooth link speaks only the phone-app protocol. For USB switch on
**Settings > Other > USB Connect**, then plug in the USB cable; Linux needs
the udev rule and Windows needs the USBTMC interface bound to WinUSB
([setup](setup.md#windows--driver)). For Bluetooth turn it on in **Settings >
Other > Bluetooth**, close the phone app and connect to the meter's classic
serial name (`C-0-ATK-DM40-CALI` or `C-1-ATK-DM40-CALI`).

| Model | Counts | Status | Notes |
|---|---|---|---|
| DM40 (opendm40) | 60000 | ✅ Verified | DM40A/B/C share one entry; scope, generator, logger and `MMEMory` are not supported yet |

SPP has run on Linux and on Android 14 (paired); Windows 10 1803+ is
untested on hardware. macOS has no classic SPP backend yet; it would need an
`.app` bundle on macOS 14 Sonoma and later
([planned](future-improvements.md#classic-bluetooth-spp-on-macos)). Open
checks are in [verification](research/opendm40/verification.md).

## UT61+ / UT161

Handheld. Cable: UT-D09 (either chip), or the UT-D07B Bluetooth adapter
([setup](setup.md#bluetooth)). Switch on: insert the USB module, turn the
meter on, long-press USB/Hz until the S icon shows.

| Model | Counts | Status | Notes |
|---|---|---|---|
| UT61E+ | 22000 | ✅ Verified | our reference meter |
| UT61B+ | 6000 | ✅ Verified ([#7](https://github.com/antoinecellerier/dmm-tools/issues/7)) | 10 A max current |
| UT61D+ | 6000 | 🧪 Experimental ([#7](https://github.com/antoinecellerier/dmm-tools/issues/7)) | adds temperature and LoZ AC V |
| UT161E | 22000 | ✅ Verified ([#7](https://github.com/antoinecellerier/dmm-tools/issues/7)) | same modes and ranges as UT61E+ |
| UT161D | 6000 | ✅ Verified ([#7](https://github.com/antoinecellerier/dmm-tools/issues/7)) | same modes and ranges as UT61D+ |
| UT161B | 6000 | 🧪 Experimental ([#7](https://github.com/antoinecellerier/dmm-tools/issues/7)) | same modes and ranges as UT61B+ |

The UT61D+ and UT161B have not been run on a meter yet:
[#7](https://github.com/antoinecellerier/dmm-tools/issues/7) lists the modes
that need a capture ([open checks](research/ut61-family/verification.md)).

## UT60BT / UT202BT

Handheld (UT60BT) and clamp meter (UT202BT). Bluetooth built in, no cable
([setup](setup.md#bluetooth)). Switch on: long-press SEL on the UT60BT, or
short-press the Bluetooth button on the UT202BT, until the Bluetooth symbol
shows.

| Model | Counts | Status | Notes |
|---|---|---|---|
| UT60BT | 9999 | ✅ Verified ([#26](https://github.com/antoinecellerier/dmm-tools/issues/26)) | |
| UT202BT | 9999 | 🧪 Experimental ([#27](https://github.com/antoinecellerier/dmm-tools/issues/27)) | clamp: 600 A AC, inrush, LPF; second display as a sub-value |

A UT60BT has confirmed every dial position, the HOLD, REL and RANGE buttons and
auto-detection; most of its capacitance and Hz ranges are pending. One has also
been reported working on Windows. No UT202BT has been run yet
([open checks](research/ut61-family/verification.md#ut60bt-and-ut202bt)).

## UT8802 / UT8803

Bench. Cable: the USB cable supplied with the meter, into its rear USB
port, per UNI-T's UT8803E datasheet and UT8802N manual. Switch on: connect
the cable and turn the meter on; if no readings arrive, press USB on a
UT8802, REL/USB on a UT8803.

| Model | Counts | Status | Notes |
|---|---|---|---|
| UT8802 / UT8802N | 19999 | 🧪 Experimental ([#12](https://github.com/antoinecellerier/dmm-tools/issues/12)) | |
| UT8803 / UT8803E / UT8803N | 5999 (UT8803E) | 🧪 Experimental ([#3](https://github.com/antoinecellerier/dmm-tools/issues/3)) | |

Neither has been run on a meter yet (open checks:
[UT8802](research/uci-bench-family/verification.md),
[UT8803](research/ut8803/verification.md)).

## UT803 / UT804

Bench. Cable: UT-D04 (CH9325). No remote commands. Switch on: press SEND
(UT804) or RS232 (UT803) so the display shows it; the UT804's EXIT turns SEND
off.

| Model | Counts | Status | Notes |
|---|---|---|---|
| UT803 | 6000 | 🧪 Experimental ([#15](https://github.com/antoinecellerier/dmm-tools/issues/15)) | also sold as [Tenma 72-1016](https://www.farnell.com/datasheets/92084.pdf) |
| UT804 | 40000 | ✅ Verified ([#16](https://github.com/antoinecellerier/dmm-tools/issues/16)) | |

A reporter's UT804 has confirmed every dial position, auto-detection and
every capture step but AC+DC current; that and low battery are still to
confirm
([open checks](research/ut803/verification.md#ut804-status-and-digits)). The UT803 has not been run on a meter
yet, and auto-detection does not find it: select UT803 as the device.

## UT71 / Voltcraft VC920 / VC940 / VC960

Handheld. Cable: UT-D04 (CH9325) for the UT71; the VC920/VC940/VC960 ship an
RS-232 cable (serial, not supported) and take Voltcraft's optional USB
adapter 120317 (untested). No remote commands. Switch on:
hold MAX MIN for 1 s (press SEND on a UT71A) so the display shows SEND; EXIT
turns it off.

| Model | Counts | Status | Notes |
|---|---|---|---|
| UT71A | 20000 | 🧪 Experimental ([#22](https://github.com/antoinecellerier/dmm-tools/issues/22)) | no temperature or 4-20 mA %; SEND key |
| UT71B | 20000 | 🧪 Experimental ([#22](https://github.com/antoinecellerier/dmm-tools/issues/22)) | adds °C/°F and 4-20 mA %; also sold as [Tenma 72-7730A](https://www.farnell.com/datasheets/1653479.pdf) |
| UT71C | 40000 | 🧪 Experimental ([#22](https://github.com/antoinecellerier/dmm-tools/issues/22)) | |
| UT71D | 40000 | ✅ Verified ([#22](https://github.com/antoinecellerier/dmm-tools/issues/22)) | 9999 stored readings; also sold as [Tenma 72-7732A](https://www.farnell.com/datasheets/1653479.pdf) |
| UT71E | 40000 | 🧪 Experimental ([#22](https://github.com/antoinecellerier/dmm-tools/issues/22)) | adds power (W); one V≂ position |
| VC920 / VC960 | 40000 | 🧪 Experimental ([#23](https://github.com/antoinecellerier/dmm-tools/issues/23)) | resistance 4000 counts; AC V to 750 V |
| VC940 | 40000 | 🧪 Experimental ([#23](https://github.com/antoinecellerier/dmm-tools/issues/23)) | as VC920, adds power (W) |

A reporter's UT71D has confirmed auto-detection, every function on it but
AC+DC on the current positions, and every button but PEAK HOLD and RANGE
held at power-on; no other model has been run yet
([open checks](research/ut71/verification.md)). Auto-detection
reports these meters as a UT804: pick UT71A, UT71B, UT71C/D/E or Voltcraft
VC920 as the device once (`--device ut71a`, `ut71b`, `ut71cde` or `vc920`).

A UT71 on a UT-D07A Bluetooth adapter is untested and not found by
auto-detection: name both the model and the adapter
(`--device ut71a`, `ut71b` or `ut71cde` with `--adapter <address>`) and
report the result on
[#25](https://github.com/antoinecellerier/dmm-tools/issues/25).

## UT171 / UT181A

Handheld. Cable: UT-D09 (either chip), or the UT-D07B or UT-D07A (untested)
Bluetooth adapter ([setup](setup.md#bluetooth)). Switch on: on a UT171, hold
Hz% for Setup and turn Usb on; on the UT181A, SETUP → Communication → ON,
which it forgets at power-off.

| Model | Counts | Status | Notes |
|---|---|---|---|
| UT171A/B/C | — | 🧪 Experimental ([#4](https://github.com/antoinecellerier/dmm-tools/issues/4)) | |
| UT181A | — | 🟡 Partly verified ([#5](https://github.com/antoinecellerier/dmm-tools/issues/5)) | logging meter; also sold as [Tenma 72-3540](https://www.farnell.com/datasheets/2163316.pdf) |

Two reporters have run the UT181A over the CH9329 cable, one through every
dial position: readings in every mode, MIN/MAX, REL, Peak, COMP and remote
mode, range, HOLD and MIN/MAX control are confirmed. REL on most dial
positions, the V AC, mV, Ω, mA AC and plain V DC range ladders, and the
CP2110 cable are pending
([open checks](research/ut181/verification.md)). The UT171 has not been run
on a meter yet ([open checks](research/ut171/verification.md)).

## Voltcraft VC-880 / VC650BT / VC-890

Handheld (VC-880, VC-890) and bench (VC650BT). Cable, per Voltcraft's
manuals: the optional USB data cable 124612 on the VC-880, the supplied USB
cable on the VC650BT, the supplied USB interface adaptor on the VC-890.
Switch on: hold REL/PC for about 2 s, until the interface symbol shows.

| Model | Counts | Status | Notes |
|---|---|---|---|
| VC-880 | 40000 | 🧪 Experimental ([#13](https://github.com/antoinecellerier/dmm-tools/issues/13)) | handheld |
| VC650BT | 40000 | 🧪 Experimental ([#13](https://github.com/antoinecellerier/dmm-tools/issues/13)) | bench |
| VC-890 | 60000 | 🧪 Experimental ([#14](https://github.com/antoinecellerier/dmm-tools/issues/14)) | handheld, OLED |

No Voltcraft meter has been run on hardware yet (open checks:
[VC-880](research/vc880/verification.md),
[VC-890](research/vc890/verification.md)).

## ZOTEK / ZOYI / BSIDE / ANENG

Handheld (ZT-300AB, ZT-5B), desktop (ZT-5566SE) and clamp meter (ZT-5BQ).
Bluetooth built in, no cable; the meter shows up as "Bluetooth DMM"
([setup](setup.md#bluetooth)). Switch on: hold Hz % for 2 s on the ZT-300AB,
press POWER on the ZT-5566SE, press Power and Hz together on the ZT-5BQ, or
short-press the red button on the ZT-5B, until the Bluetooth symbol shows.

| Model | Counts | Status | Notes |
|---|---|---|---|
| ZT-300AB / AN9002 | 6000 | 🧪 Experimental ([#28](https://github.com/antoinecellerier/dmm-tools/issues/28)) | rotary dial; also sold by BSIDE |
| ZT-5566SE / AN999S | 19999 | 🧪 Experimental ([#29](https://github.com/antoinecellerier/dmm-tools/issues/29)) | Bluetooth speaker; second display as a sub-value |
| ZT-5BQ / ST207 | 6000 | 🧪 Experimental ([#30](https://github.com/antoinecellerier/dmm-tools/issues/30)) | clamp: 600 A AC, inrush, peak hold |
| ZT-5B / V05B | 6000 | ✅ Verified ([#31](https://github.com/antoinecellerier/dmm-tools/issues/31)) | auto-only pocket meter |

A reporter's ZOYI ZT-5B has run every reading but AC A, and all its remote
keys; the ANENG V05B sends the same packets. The
other models have not been run on a meter yet. The meter names only its packet
layout, so auto-detection picks the row above that sends it
([open checks](research/zotek/verification.md)).

## EEVblog

Handheld. Bluetooth built in, no cable; the meter should show up as
"121GW", or possibly "Bluegiga" ([setup](setup.md#bluetooth)). Switch on:
hold 1ms PEAK until BT shows.

| Model | Counts | Status | Notes |
|---|---|---|---|
| EEVblog 121GW | 55000 | 🧪 Experimental ([#32](https://github.com/antoinecellerier/dmm-tools/issues/32)) | update the firmware from the SD card if the tool asks (manual p.72) |

Not run on a meter yet ([open checks](research/121gw/verification.md)).

## Brymen BM788BT / BM787BT

Handheld. Bluetooth built in, no cable; the meter shows up as "BM78xBT"
([setup](setup.md#bluetooth)). Switch on: disconnect any other app and hold
Δ for one second or more until ((D)) shows.

| Model | Counts | Status | Notes |
|---|---|---|---|
| BM788BT | 60000 | ✅ Verified ([#33](https://github.com/antoinecellerier/dmm-tools/issues/33)) | |
| BM787BT | 60000 | 🧪 Experimental ([#33](https://github.com/antoinecellerier/dmm-tools/issues/33)) | sold by [EEVblog](https://eevblog.store/products/eevblog-bm787bt-bluetooth-multimeter); no T2, T1-T2 or %4-20mA |

A BM788BT has run every function, HOLD, AutoHold, Δ, RANGE, REC, CREST, EF
and auto-detection, from a Mac
([#33](https://github.com/antoinecellerier/dmm-tools/issues/33)); AutoV
with an AC source is unrun, and no BM787BT has run yet. Nothing the meter
sends tells the two models apart, so both open as one entry, `bm78xbt`
([open checks](research/bm78xbt/verification.md)).

## Brymen BM860s / BM820s / BM520s

Handheld. Cable: Brymen's BU-86X kit (BC-86X cable), on the optical PC-Comm
port at the back of the meter. Switch on: turn the meter on at a voltage
function.

| Model | Counts | Status | Notes |
|---|---|---|---|
| BM869s | 50000 (500000 DC V) | 🧪 Experimental ([#34](https://github.com/antoinecellerier/dmm-tools/issues/34)) | VFD V and Hz; T1, T2 and T1-T2 temperature |
| BM867s | 50000 (500000 DC V) | 🧪 Experimental ([#34](https://github.com/antoinecellerier/dmm-tools/issues/34)) | no VFD or temperature |
| BM829s | 9999 (6000 in some functions) | 🧪 Experimental ([#35](https://github.com/antoinecellerier/dmm-tools/issues/35)) | AutoCheck, dBm, EF; T1, T2 and T1-T2 temperature; also sold as [Elma BM829s](https://elma.dk/produkter?productID=5706445410323) |
| BM827s / Minipa ET-2517A | 9999 (6000 in some functions) | 🟡 Partly verified ([#35](https://github.com/antoinecellerier/dmm-tools/issues/35)) | EF and T1; no AutoCheck or dBm |
| BM822s | 9999 (6000 in some functions) | 🧪 Experimental ([#35](https://github.com/antoinecellerier/dmm-tools/issues/35)) | no REC, CREST, nS, EF or temperature |
| BM821s | 9999 (6000 in some functions) | 🧪 Experimental ([#35](https://github.com/antoinecellerier/dmm-tools/issues/35)) | as the BM822s, with average-sensing AC |
| BM525s / Minipa ET-2615A | 9999 (6000 in some functions) | 🟡 Partly verified ([#36](https://github.com/antoinecellerier/dmm-tools/issues/36)) | data logging, up to 87000 readings; T1, T2 and T1-T2 temperature |
| BM521s | 9999 (6000 in some functions) | 🧪 Experimental ([#36](https://github.com/antoinecellerier/dmm-tools/issues/36)) | data logging, up to 10800 readings; T1 only |

A BM827s (Minipa ET-2517A) has run the main modes, REC, CREST and µA and A
current ([#35](https://github.com/antoinecellerier/dmm-tools/issues/35)); it
sends no reading while E.F. shows, and HOLD and auto-detection are still to
confirm. A BM525s (Minipa ET-2615A) has run the main modes, AutoCheck, HOLD,
REC and CREST
([#36](https://github.com/antoinecellerier/dmm-tools/issues/36)); AC+DC V,
T2, µA and A current, logging and auto-detection are still to confirm. No
BM860s has run yet. The tool reads live readings, not the logged memory.
Nothing a meter sends tells the models of a series apart, so each series
opens as one entry: `bm86x`, `bm82x` and `bm52x`. The BM820s manual names
the cable BU-82X on one page and BU-86X in its accessory list
([open checks](research/bm86x/verification.md#cable)).

## OWON / Voltcraft VC871 / VC891 / VC915 / VC925 PV

Handheld (B33, B35T+, B41T+, OW16B, OW18B, OW18E, OW65B, OW67B, OW69B and
the Voltcraft meters) and clamp meters (CM2100B, CMS101, CMS061; UNI-T
sells the CMS101 and CMS061 as the UT217B and UT217A, per UNI-T's
[UT217 manual](https://meters.uni-trend.com.cn/static/upload/file/20250801/1754017016517212.pdf)).
Bluetooth built in, no cable; the meter shows up as "BDM", or as "Lilliput"
on some systems (B35T+, B41T+), and may show up under its model name
([setup](setup.md#bluetooth)). Switch on: disconnect any other app, then
hold △/ᛒ on the B33, B35T+ and B41T+, Hz/Duty△/ᛒ on the OW16B, OW18B and
OW18E, ZERO/ᛒ for about 2 s on the CM2100B, Tab⇌ on the CMS101 and CMS061,
SETUP on the OW65B, the < key on the OW67B and OW69B, or BLE for about 2 s on the
Voltcraft meters, until the Bluetooth symbol shows.

| Model | Counts | Status | Notes |
|---|---|---|---|
| OW18B | 5999 | 🧪 Experimental ([#39](https://github.com/antoinecellerier/dmm-tools/issues/39)) | NCV; hFE or a mV position, depending on the unit; also sold as [Multicomp Pro MP730026](https://farnell.com/datasheets/4486196.pdf) |
| OW16B | 5999 | 🧪 Experimental ([#39](https://github.com/antoinecellerier/dmm-tools/issues/39)) | NCV; hFE in place of µA on some units |
| OW18E | 19999 | 🧪 Experimental ([#40](https://github.com/antoinecellerier/dmm-tools/issues/40)) | NCV; hFE or a mV position, depending on the unit |
| B33 | 3999 | 🧪 Experimental ([#41](https://github.com/antoinecellerier/dmm-tools/issues/41)) | no ℉ or Max/Min |
| B35T+ | 6000 | 🧪 Experimental ([#42](https://github.com/antoinecellerier/dmm-tools/issues/42)) | hFE and a mV position |
| B41T+ | 22000 | 🧪 Experimental ([#43](https://github.com/antoinecellerier/dmm-tools/issues/43)) | a mV position; no hFE |
| CM2100B | 19999 | ✅ Verified ([#44](https://github.com/antoinecellerier/dmm-tools/issues/44)) | clamp: 2 A, 20 A and 100 A positions; NCV, ZERO; no temperature |
| CMS101 / UNI-T UT217B | 20000 | 🧪 Experimental ([#45](https://github.com/antoinecellerier/dmm-tools/issues/45)) | clamp, 1000 A; oscilloscope mode; NCV, inrush; second display as a sub-value |
| CMS061 / UNI-T UT217A | 20000 | ✅ Verified ([#45](https://github.com/antoinecellerier/dmm-tools/issues/45)) | clamp, 600 A; oscilloscope mode; NCV, inrush; second display as a sub-value |
| OW65B | 6000 | 🧪 Experimental ([#46](https://github.com/antoinecellerier/dmm-tools/issues/46)) | LoZ, 4-20 mA; second display as a sub-value |
| OW67B | 60000 | 🧪 Experimental ([#47](https://github.com/antoinecellerier/dmm-tools/issues/47)) | AC, DC and USB power; LoZ, 4-20 mA, peak; second display as a sub-value |
| OW69B | 60000 | 🧪 Experimental ([#48](https://github.com/antoinecellerier/dmm-tools/issues/48)) | AC+DC V, low-pass; LoZ, 4-20 mA, peak; second display as a sub-value |
| VC871 | 60000 | 🧪 Experimental ([#47](https://github.com/antoinecellerier/dmm-tools/issues/47)) | AC, DC and USB power; LoZ, 4-20 mA, peak; second display as a sub-value |
| VC891 | 60000 | 🧪 Experimental ([#48](https://github.com/antoinecellerier/dmm-tools/issues/48)) | AC+DC V, low-pass; LoZ, 4-20 mA, peak; second display as a sub-value |
| VC915 | 20000 | 🧪 Experimental ([#49](https://github.com/antoinecellerier/dmm-tools/issues/49)) | AC+DC V, low-pass, motor rotation; LoZ, 4-20 mA; second display as a sub-value |
| VC925 PV | 20000 | 🧪 Experimental ([#49](https://github.com/antoinecellerier/dmm-tools/issues/49)) | solar with its LX-925 adapter; 2 kV DC, 1.5 kV AC; no A position; second display as a sub-value |

A UT217A has run the CMS061's modes, NCV, negative DC V, every remote key but
Light, and auto-detection ([#45](https://github.com/antoinecellerier/dmm-tools/issues/45));
oscilloscope mode shows no reading, as the meter sends none. A CM2100B has
run auto-detection, the SELECT, HOLD and ZERO keys and every function but
VFC ([#44](https://github.com/antoinecellerier/dmm-tools/issues/44)); its
backlight key is unrun, and while HOLD shows, it sends no readings. No
other model has run yet. The meter reports its model when it connects, which
picks its entry; the OW16B opens as the OW18B's, `ow18b`, the UT217A as
`cms061`, and the UT217B is expected to open as `cms101`
([open checks](research/owon/verification.md)).

## Not supported yet

Other meters with a Bluetooth radio built in (the older OWON B35 and B35T)
and serial meters (Fluke 28x, UT805A) are not supported yet.
Candidates, their protocols and what each would take are researched in
[new-device-candidates.md](research/new-device-candidates.md). Your model is
missing? [Open an issue](https://github.com/antoinecellerier/dmm-tools/issues)
with its details; captures from an experimental meter go to its issue above
([how to capture](../CONTRIBUTING.md#protocol-captures)).
