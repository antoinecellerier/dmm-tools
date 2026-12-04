# AiLink's Bluetooth clamp-meter type (Holdpeak HP-7200-APP, HP-770HC-APP, HP-570T-APP): Reverse-Engineered Protocol Specification

This spec covers what AiLink's Bluetooth LE clamp meters send and accept: AiLink's clamp-meter device type, which takes in the HP-7200-APP and HP-570T-APP clamp meters and one handheld multimeter, the HP-770HC-APP. AiLink is the BLE module and app platform of Pingwang/Elink.

**Connection.** The meter advertises service FFE0 with AiLink manufacturer data, which carries a 16-bit device type (21 = clamp meter). After connecting, the app runs AiLink's challenge/response handshake on FFE3. The response is the 16-byte challenge encrypted with TEA under a key built into AiLink's native library.

**Readings.** The meter then notifies bare 15-byte frames. They have no header, length or checksum: the high nibble of byte *i* is *i*+1. The low nibbles mirror the meter's LCD as four seven-segment digits plus annunciator bits. A frame carries no binary value and no range code.

**Commands.** The app sends no command that reaches the meter's measuring side. HOLD, range and the other keys stay on the meter.

**Sources and status.** One HP-7200-APP (2026-11-03) and one HP-770HC-APP-C (2026-11-17) have been on our bench; what they showed is tagged [HARDWARE], naming the meter. No plain HP-770HC-APP and no HP-570T-APP has. dmm-tools supports the HP-7200-APP and HP-770HC-APP; the HP-570T-APP is documented here as a likely member of the type but has no registry entry ([candidates](../new-device-candidates.md#holdpeak-hp-570t-app-likely-ailinks-clamp-meter-type)). The other facts in §1–8 come from AiLink's Android app and its native library, from a second app on the same SDK (Intelligent Meter) compared against it, and from the HP-7200-APP, HP-770HC-APP and HP-570T-APP manuals. The approach doc beside this one records the sources, the method and the clean-room boundary.

Based on:
- AiLink's Android app AiLink 2.10.00 (`com.pingwang.elink`), decompiled with jadx 1.5.6
- Its native library `libAILinkBle-lib.so` (arm64-v8a), decompiled with Ghidra 12.1.2 and read in disassembly
- The HP-7200-APP manual ("6000 counts with APP DC/AC True-RMS clamp multimeter operation manual"; FCC ID 2A7T4-HP-7200-APP, exhibit 6037134), page 1 (specifications, keys) and pages 3–4 (AiLink app guide), read from the rendered pages
- The meter's FCC internal photos (FCC ID 2A7T4-HP-7200-APP, exhibit 6037127), for the Bluetooth module's marking
- The HP-770HC-APP manual ("770HC-APP英文.doc", 2021-04-06), linked from its AliExpress listing (https://a.aliexpress.com/_mqfozz5): pages 1–2 (specifications, keys, operation) and page 4 (AiLink app guide), read from the rendered pages
- The photos of that listing, for the HP-770HC-APP's brand
- The HP-570T-APP manual ("4000 counts auto range intelligent digital AC/DC clamp multimeter operation manual"; FCC ID 2A7T4-570T-APP, exhibit 7805009): pages 1–2 (specifications, keys, operation) and pages 3–4 ("Intelligent Meter" app guide), read from the rendered pages
- Elink's Android app Intelligent Meter 1.03.02 (`com.elinkthings.hupu`), which that manual names, decompiled with jadx 1.5.6 and compared with AiLink 2.10.00
- Our HP-7200-APP (case marked "HoldPeak 7200APP"), 2026-11-03, on Linux with BlueZ 5.82: HCI traces (btmon) and the capture tool's report

Citation keys:
- **`file:lines`**: jadx output under `references/hp-7200-app/vendor-software/jadx/sources/`. Short forms:
  - **CMP** = `com/pingwang/moduleclampmeter/ble/ClampMeterprotocol.java`
  - **BDU** = `com/pingwang/moduleclampmeter/ble/BleDataUtil.java`
  - **DVN** = `com/pingwang/moduleclampmeter/view/ClampMeterDashboardViewNew.java`
  - **BLE** = `com/pingwang/bluetoothlib/device/BleDevice.java`
  - **ABC** = `com/pingwang/bluetoothlib/device/AiLinkBleCheckUtil.java`
  - **BVB** = `com/pingwang/bluetoothlib/bean/BleValueBean.java`
  - **ELS** = `com/pingwang/bluetoothlib/server/ELinkBleServer.java`
- **`res/…`**: `jadx/resources/res/…`
- **`so 0x…`**: a virtual address in `libAILinkBle-lib.so`. In the first LOAD segment (0x0–0x55a0) this equals the file offset. Ghidra shows these addresses plus 0x100000.
- **IM `file:lines`**: jadx output of Intelligent Meter 1.03.02 under `references/hp-570t-app/vendor-software/jadx/sources/`, or `IM res/…` under its `resources/`. The short forms above take the prefix: **IM BLE**, **IM CMP**, **IM BDU** are the same paths in that tree.
- **Manual p.N**: page N of the HP-7200-APP manual
- **770HC manual p.N, §N**: page N, or numbered section N, of the HP-770HC-APP manual
- **570T manual p.N, §N**: page N, or numbered section N, of the HP-570T-APP manual
- **HW**: our HP-7200-APP, 2026-11-03 (the source above)

## 1. Models and identification

| Model | AiLink device type | App module | Source |
|---|---|---|---|
| Holdpeak HP-7200-APP | 21 `CLAMP_TABLE` (HW) [HARDWARE] | `com.pingwang.moduleclampmeter` | HP-7200-APP brand, below |
| Holdpeak HP-770HC-APP | 21 `CLAMP_TABLE` (HW, the HP-770HC-APP-C) [HARDWARE] | `com.pingwang.moduleclampmeter` | see below |
| Holdpeak HP-570T-APP | 21 `CLAMP_TABLE` [INFERRED] | `com.pingwang.moduleclampmeter` (in Intelligent Meter) | see below |

- **Device type routing.**
  - Type 21 is `DeviceConfig.CLAMP_TABLE` (`com/pingwang/modulebase/config/DeviceConfig.java:39`). The app routes it to `moduleclampmeter.activity.ClampMeterActivity` (`com/pingwang/elink/utils/AppStartModule.java:264-265`). [VENDOR]
  - Type 64 `CLAMP_TABLE_VICTORY` and type 112 `MULTIMETER_VICTORY` go to a different module, `modulevictory` (`DeviceConfig.java:40`; `AppStartModule.java:372`). That module was not analysed. [VENDOR]
- **Why the HP-7200-APP is type 21.** The app guide in its manual shows the meter's screens with the labels "Maximum", "average value", "Start", "stop" (lower case), "Reset" and a sampling rate of "60/minute" (manual p.4). [KNOWN]
  - These are `moduleclampmeter`'s English strings: `clamp_meter_tv_max` "Maximum", `clamp_meter_tv_avg` "average value", `clamp_meter_btn_stop` "stop", and `clamp_meter_setting_sampling_unit` "%1$s/minute" (`res/values/strings.xml`). [VENDOR]
  - `modulevictory` would show "Max", "Avg", "Stop" and "60/Minute" instead (`ailink_0040_max`, `_average`, `_stop`, `_minute`; `com/elinkthings/modulevictory/fragment/SettingFragment.java:79`). [VENDOR]
  - Both modules have Max/Min time fields and Start/Stop/Reset buttons, so only the wording tells them apart. The screenshots may also show a sibling meter. Its advertisement carries type 21 (§2.1). (HW) [HARDWARE]
- **Why the HP-770HC-APP is type 21.** It is a handheld multimeter, not a clamp meter (770HC manual p.1). Three of its app guide's screenshots are its own; the others repeat the HP-7200-APP manual's (770HC manual p.4; manual p.4).
  - The set-up screen names the meter 智能钳表 ("smart clamp meter"), pictures a handheld multimeter, and shows firmware `BM02H5S4.0.0_20200307`, the HP-7200-APP's string (770HC manual p.4). [KNOWN]
  - The device list shows 智能钳表 beside a handheld multimeter's picture, among entries named 钳表 with clamp meters' pictures (770HC manual p.4). [KNOWN]
  - The nearby-device search shows a handheld multimeter labelled "Smart Clamp Meter" (770HC manual p.4). [KNOWN]
  - 智能钳表 is the app's Chinese name for its clamp-meter type, `device_type_name_clamp_meter` (`res/values-zh/strings.xml:2480`; English "Smart clamp meter", `res/values/strings.xml:3351`). [VENDOR]
  - So the app lists the HP-770HC-APP as its clamp-meter type, which `moduleclampmeter` decodes. [INFERRED] Our HP-770HC-APP-C's advertisement carries type 21 (§2.1). (HW) [HARDWARE]
- **Why the HP-570T-APP is type 21.** Its manual's app guide is for Intelligent Meter, not AiLink (570T manual p.3, §7-10). [KNOWN]
  - Its screenshots show the labels "Maximum" and "Minimum" (each wrapped over two lines), "Average", "Start", "stop" (lower case), "Reset", a set-up screen naming the meter "Smart Clamp Meter (Bluetooth)", firmware `BM02H5S4.0.0_20200307` and a sampling rate of "60/minute" (570T manual p.4). [KNOWN] The screenshots show a real device address, which this spec does not copy.
  - These are Intelligent Meter's strings for the clamp module: `clamp_meter_tv_max` "Maximum", `clamp_meter_tv_avg` "Average", `clamp_meter_tv_min` "Minimum", `clamp_meter_btn_stop` "stop", `clamp_meter_setting_sampling_unit` "%1$s/minute", and its type name `device_type_name_clamp_meter` "Smart Clamp Meter" (IM `res/values/strings.xml:323, 322, 324, 291, 314, 491`). [VENDOR]
  - "(Bluetooth)" is `device_property_ble` (IM `res/values/strings.xml:457`), a label the app adds, not part of an advertised name. [VENDOR]
  - Intelligent Meter routes type 21 to the same `moduleclampmeter.activity.ClampMeterActivity` (IM `com/pingwang/elink/utils/AppStart.java:144-145`; `CLAMP_TABLE = 21` at IM `com/pingwang/modulebase/config/DeviceConfig.java:25`). [VENDOR]
  - Its clamp module checks and decodes the 15-byte frame as AiLink's does: `checkLegitimacy` is the same check (IM CMP:43-55), and a diff of the two `ClampMeterprotocol.java` files shows only constants jadx resolved differently (2026-10-29). Its `libAILinkBle-lib.so` (arm64-v8a) is byte-identical to AiLink's (same sha256; approach doc, Sources item 7). [VENDOR]
  - So the HP-570T-APP is the clamp-meter type, with the same frame and handshake. [INFERRED] The type stays [INFERRED] until its advertisement is read.
  - The nearby-device search (570T manual p.3) and the "Start using" screen's device name (p.4) label the meter "Clamp Meter". [KNOWN] No such string is in IM `res/values/strings.xml` (grep, 2026-10-29); whether it is the advertised name is [UNVERIFIED].
- **HP-570T-APP filing, name and brand.** FCC ID 2A7T4-570T-APP has the same grantee code, 2A7T4, as the HP-7200-APP's 2A7T4-HP-7200-APP. [KNOWN] Neither the FCC ID nor the manual (570T manual p.1–5) carries the "HP-" prefix or a brand; the name HP-570T-APP and the Holdpeak brand follow the grantee code and Intelligent Meter's support address `hp@holdpeak.com` (IM `res/values/strings.xml:354`). [UNVERIFIED]
- **HP-770HC-APP-C.** The meter we tested is marked HP-770HC-APP-C on the unit and HP-770HC-APP-C-BU-CN on its box (read by the user, 2026-11-17). [KNOWN] It was bought as an HP-770HC-APP, and every dial position, key and function the HP-770HC-APP manual describes worked as described; the one difference seen is the Bluetooth symbol where the manual says "RS232" appears (§6.2). (HW) [HARDWARE] The -C is a display variant: an inverted colour LCD, light segments on black, with a Bluetooth sign where the HP-770HC-APP's LCD has "RS232" (the HP-770HC-APP-C's photos on Rozetka, https://rozetka.com.ua/ua/multimetri-holdpeak-154085852/p555298170/, and on an AliExpress listing that describes it "with Color LCD", https://www.aliexpress.com/item/1005008702282491.html, both read 2026-12-01; the HP-770HC-APP manual's panel drawing, p.1 item 5). [KNOWN] That listing's photos label the meter "INFURIDER YF-770HC-APP-C", as the HP-7200-APP's listing calls it the "INFURIDER YF-7200APP". [KNOWN] So a plain HP-770HC-APP very likely sends the same frames, its RS232 sign in B0 bit 3 ([open checks](verification.md)). [INFERRED] The hardware results below name the -C, the unit that ran.
- **HP-770HC-APP brand.** Its manual names no brand. The case reads HOLDPEAK in the photos of the AliExpress listing the manual is linked from (https://a.aliexpress.com/_mqfozz5, read by the user on 2026-10-29), and on our HP-770HC-APP-C (read by the user, 2026-12-01). [KNOWN] Some sellers' photos label the same meters INFURIDER (above).
- **HP-7200-APP brand.** Holdpeak. The listing it was bought from (https://www.aliexpress.com/item/1005002322153054.html, saved by the user on 2026-12-01) is sold by "HoldPeak SuPerb Store", titled "Wireless Bluetooth Clamp Meter HP-7200APP 6000 Count True RMS", with model number HP-7200-APP; its description also calls it the "INFURIDER YF-7200APP". The case reads "HoldPeak 7200APP". Its manual and FCC photos show no brand. [KNOWN]
- **HP-7200B.** Holdpeak's HP-7200B (https://www.holdpeak.com/product/209.html, read 2026-12-01) lists the HP-7200-APP's ranges, 6000 counts and "Auto Power Off YES"; its photo shows the same body and LCD (compared by the user). [KNOWN] It is the HP-7200-APP without Bluetooth. [INFERRED]
- **Firmware string.** The manual's settings screenshot shows firmware `BM02H5S4.0.0_20200307` (manual p.4), as do the HP-770HC-APP's (770HC manual p.4) and the HP-570T-APP's (570T manual p.4). [KNOWN] Our HP-7200-APP and HP-770HC-APP-C both answered the version query with `BM16H2S4.0.0_20240708` (§3.4): the string is the Bluetooth module's, the same across models, so it tells no meter from another. (HW) [HARDWARE]
  - Under the app's version format (§3.4) this reads as module `BM` + `02`, hardware `H5`, software `S4.0.0`, dated 2020-03-07. [INFERRED]
- **Bluetooth module.** The FCC internal photos show the BLE radio as a daughterboard (IC7) silkscreened "BM02 V5.0" and "2017-08-08", with a 16.000 MHz crystal. The chip marking is not legible (FCC ID 2A7T4-HP-7200-APP, internal photos p.4, Fig. 7). [KNOWN]
  - The version string names this module. [INFERRED]
  - The date is after the app's 2019-08-13 cut-off, so the app would scramble any A7 frames it sent (§5.2). The meter module sends none. [INFERRED from `BleConfig.java:13`; BLE:1201-1209]
- **Model name.** No model name, "HP-7200" or "Holdpeak" string was found in `moduleclampmeter/` or `res/values/strings.xml`, 2026-10-28; nor "HP-570" or "570T" in Intelligent Meter's, 2026-10-29, whose only "holdpeak" is a support e-mail address (IM `res/values/strings.xml:354`). The app's type name is "Smart clamp meter" (`res/values/strings.xml:3351`), 智能钳表 in Chinese (`res/values-zh/strings.xml:2480`). [VENDOR]
- **How the module picks its meter.** It finds the stored device by MAC only, and checks no CID, VID, PID or name (`activity/ClampMeterActivity.java:237-244`). [VENDOR]

## 2. Advertising and GATT

### 2.1 Advertisement

- **AD parsing.** The app parses AD structures normally (`com/pingwang/bluetoothlib/utils/BleBroadcastUtils.java:82-155`). It keeps the whole 0xFF manufacturer-data value, including its first two bytes (lines 131-132), and uses only the first 0xFF element (BVB:177-179). [VENDOR]
- **AiLink layout.** The app reads it when the service UUID list contains FFE0 (`0000FFE0-0000-1000-8000-00805F9B34FB`) and the manufacturer data is at least 14 bytes (BVB:180-182; `com/pingwang/bluetoothlib/config/BleConfig.java:24`). [VENDOR]
  - Service-data UUIDs count as advertised services (BVB:125-149). [VENDOR]

| Offset in 0xFF value | Size | Field | Encoding |
|---|---|---|---|
| 0–1 | 2 | company ID | not checked or used |
| 2–3 | 2 | CID (device type) | big-endian (BVB:196) |
| 4–5 | 2 | VID | big-endian (BVB:198) |
| 6–7 | 2 | PID | big-endian (BVB:200) |
| 8–13 | 6 | MAC | byte 13 first (`BleStrUtils.java:134-144`) |

All rows are [VENDOR] (BVB:183-200).

- **Expected bytes for these meters.** A clamp meter carries `00 15` at offsets 2–3. [INFERRED] The HP-7200-APP and HP-770HC-APP do (below); the HP-570T-APP's advertisement has not been read.
- **On the HP-7200-APP.** Read under BlueZ through btleplug, which splits the first two bytes off as the company ID and keys the rest by it. (HW) [HARDWARE]
  - Services: FFE0 and FEE0.
  - Manufacturer data: company key 0x496E, then `00 15 00 03 00 01` and the meter's address, last octet first, 12 bytes in all. So the CID, 21, sits at bytes 0–1 of the value the host hands over, then VID 3 and PID 1.
  - Name: `AiLink_` followed by four hex digits taken from the meter's address (written `AiLink_XXXX` here). It names no model.
- **On our HP-770HC-APP-C.** Read the same way, 2026-11-17, with the meter streaming (§6.2). (HW) [HARDWARE]
  - Services FFE0 and FEE0; name `AiLink_XXXX`, from its address as on the HP-7200-APP.
  - Manufacturer data: company key 0x496E, then `00 15 00 0B 00 01` and the address, last octet first: CID 21, **VID 11**, PID 1. So VID differs between the two meters; CID and PID do not.
- **Company key.** 0x496E equals the constant §3.3's licensed key XORs with the VID, so it is presumably AiLink's, not the meter's own. [INFERRED]
- **No identity check.** The app checks no company ID or magic value (none found in `bluetoothlib/`, `mbluetoothlib/`, 2026-10-28) and applies no OS scan filter (ELS:437,458). [VENDOR]

### 2.2 GATT

| UUID | Role | Source |
|---|---|---|
| `0000FFE0-…` | AiLink service | `BleConfig.java:24-30` |
| `0000FFE1-…` | write: A7 (MCU) frames | `SendMcuBean.java:14-16` |
| `0000FFE2-…` | notify | BLE:162 |
| `0000FFE3-…` | write and notify: A6 (module) frames and the handshake | `SendBleBean.java:15-18`; BLE:161,455 |

All rows are [VENDOR]. The short paths are under `com/pingwang/bluetoothlib/{config,device}/`.

- **Subscriptions.** After service discovery the app enables notifications on FFE3, then FFE2, through CCCD `00002902-0000-1000-8000-00805f9b34fb` (BLE:342-344, 539-547; `com/realsil/sdk/core/bluetooth/GlobalGatt.java:26`). [VENDOR]
  - The written value is `01 00`. [INFERRED from Android's `ENABLE_NOTIFICATION_VALUE`]
- **Write type.** Without response if the characteristic has the write-without-response property, otherwise with response (BLE:1102-1109). [VENDOR]
- **MTU.** The app assumes 20 usable bytes and requests no ATT MTU change on this path (BLE:143-144, 879-889). [VENDOR]
  - Every frame in §3–5 fits in 20 bytes. [INFERRED]
- **Fragmentation.** None: each notification is handled on its own (BLE:653-665). [VENDOR]
- **Preferred connection parameters.** The HP-7200-APP never answered a read of the GAP Peripheral Preferred Connection Parameters characteristic (0x2A04); it answered the Device Name and Appearance reads before it. (HW) [HARDWARE]
  - BlueZ made that read after a full service discovery, when it had none cached. Every ATT request after it then went unanswered, our handshake challenge got no reply on that link, and the meter ended the link about 5 s after connecting (§3.1).
  - On the next link BlueZ had the services cached and made no GAP reads, and the setup went through. (HW) [HARDWARE]
- **Our HP-770HC-APP-C does the same** (btmon, 2026-11-17). (HW) [HARDWARE]
  - On the first link after BlueZ had seen it only in a scan, it answered the Device Name read (empty) and the Appearance read (`0000`), never the 0x2A04 read, and ended the link 5.06 s after connecting (Remote User Terminated). No request after the read went out; BlueZ then failed the pending FFE3 subscription with ATT error 0x0E.
  - FFE2 notifications came from the start of that link, with nothing subscribed. The next link, with the services cached, went through.

## 3. Bring-up

### 3.1 What the meter needs

The app always runs the handshake (§3.2) before anything else and disconnects if it fails. [VENDOR]

- **Streams at once.** The HP-7200-APP notified frames on FFE2 as soon as the link was up, before its CCCD writes were answered and before any handshake. (HW) [HARDWARE]
- **Needs both halves.** It ended the link itself (HCI reason 0x13, Remote User Terminated) about 5 s after connecting whenever the handshake was not complete: its reply to our challenge received and its own challenge answered (§3.2 steps 3–4). A link that received its reply but left its challenge unanswered was still dropped. (HW) [HARDWARE]

### 3.2 The handshake

The handshake is on by default (`BleConfig.java:31`; BLE:334-339). [VENDOR] After the CCCD writes, the app runs these steps:

1. **Challenge.** The app writes `A6 11 23 R0…R15 CS` to FFE3, 20 bytes with no `6A` end byte (BLE:451-465, 488-491). [VENDOR]
   - R is 16 random bytes, each 0–254 (ABC:207-214).
   - CS is the 8-bit sum of bytes 1–18 (ABC:21-30, 191-197).
2. **Timer.** A 5000 ms timer starts (BLE:462-463, 145-159). [VENDOR]
3. **Meter's reply.** The meter answers on FFE3 or FFE2 with `A6 11 24 E0…E15 CS`. [VENDOR] The HP-7200-APP answers on FFE3, about 100 ms after the challenge, with exactly §8.2's reply under the default key. (HW) [HARDWARE]
   - The app accepts it if `E == encrypt16(R)` (§3.3) (BLE:523-529, 681-702).
   - Success is signalled after 400 ms (BLE:685-691, 726-735).
4. **Meter's challenge.** If the meter sends `A6 11 23 C0…C15 CS`, the app answers once with `A6 11 24 encrypt16(C) CS` (BLE:478-486, 515-521, 704-716). [VENDOR] The HP-7200-APP sends one on FFE3 straight after its reply, every time, and requires the answer (§3.1). (HW) [HARDWARE]
5. **Failure.** A mismatch or the 5 s timeout disconnects (`com/pingwang/bluetoothlib/device/BaseBleDeviceData.java:42-49`). [VENDOR]

- **Intelligent Meter.** Its copy of the SDK has the handshake on by default (IM BLE:129) and the same 5000 ms timer (IM BLE:420, whose constant `TemplateCache.DEFAULT_TEMPLATE_UPDATE_DELAY_MILLIS` is 5000 at IM `freemarker/cache/TemplateCache.java:28`). Its GATT UUIDs are AiLink's (IM `com/pingwang/bluetoothlib/config/BleConfig.java:21-27`). [VENDOR]

- **Receive check.** A handshake frame is valid when its last byte equals the 8-bit sum of bytes 1 to len−2. The length is not checked against byte 1 (ABC:84-169; jadx failed on this method, and it was rebuilt from the instruction dump at 93-167). [VENDOR]

### 3.3 The handshake key

- **Default (no licence entry).** `encrypt16` is `encryptOrVid(d, false, -1, -1, -1)` (ABC:231-244; BLE:493-513). [VENDOR] This is TEA over bytes 0–7 and 8–15 as two independent blocks:
  - Each block is two little-endian u32 words.
  - 32 rounds, delta 0x9E3779B9, sum restarting at 0 for each block.
  - Round step: `v0 += ((v1<<4)+k0) ^ (v1+sum) ^ ((v1>>5)+k1)`, then `v1 += ((v0<<4)+k2) ^ (v0+sum) ^ ((v0>>5)+k3)`, with wrapping u32 arithmetic and logical shifts.
  - Key bytes: `69 4c 69 41 08 80 6b 6e da 22 c3 61 15 72 40 1e` (so 0x1250). As LE words: k0..k3 = 0x41694c69, 0x6e6b8008, 0x61c322da, 0x1e407215.
  - Sources: so 0x2618–0x26e4 (key selection: `cmn w2,#1`, `ldr q0` from 0x1250); so 0x23e0–0x248c and 0x2494–0x24f4 (TEA). [VENDOR]
  - The cipher is identified as TEA from its delta, round count and structure. [INFERRED]
- **Licensed devices.** At login the app downloads a list of licensed {CID, VID, PID} from AiLink's server (`com/pingwang/elink/activity/main/MainActivity.java:610-621`). [VENDOR]
  - A device whose advertised CID/VID/PID (or CID/VID with PID 0) is on the list uses `encryptOrVid(d, false, cid, vid, pid)` instead (`com/pingwang/bluetoothlib/AILinkSDK.java:54-72`; BLE:326-333, 510). [VENDOR]
  - Its key is the MD5 of the ASCII string `sprintf("AILink%0d%04x%04x", cid, pid, vid ^ 0x496e)`, with no NUL (so 0x2618–0x26e4; format string at so 0x12d4). [VENDOR]
  - Special case: CID 0x55, VID 0x54, PID 1 uses the string `"AILink840054493a"`. [VENDOR]
  - The MD5 is identified as RFC 1321 from its IV, constants and rotations (so 0x1240; so 0x4788–0x541c). [INFERRED]
  - Whether any AiLink meter is on the list cannot be read from the app. [UNVERIFIED]
  - Intelligent Meter never calls `AILinkSDK.initLicense` (defined at IM `com/pingwang/bluetoothlib/AILinkSDK.java:49`; no caller in its jadx tree, 2026-10-29), so it always uses the default key. [VENDOR] A meter that works with Intelligent Meter, as the HP-570T-APP's manual says it does, answers under the default key. [INFERRED]
- **Explicit-key path.** The app can also use a per-device explicit key (`encryptKey` / `encryptKeyInt`). It is set only for other device types (`com/pingwang/elink/activity/device/BindDeviceNewActivity.java:94,353`; `BindDeviceRopeSkippingActivity.java:88`). [VENDOR]

### 3.4 Module commands the app sends after connecting

These are AiLink A6 frames to FFE3 (§5.1). They are sent only while the handshake is enabled (BLE:346-350). [VENDOR]

| When | Payload | Frame | Source |
|---|---|---|---|
| At once | `0E` (get BLE version) | `A6 01 0E 0F 6A` | `BleSendCmdUtil.java:91-93`; `CmdConfig.java:18` |
| After a successful handshake | `37 YY-2000 MM DD hh mm ss weekday` (set time; weekday 1 = Mon … 7 = Sun) | | `BleSendCmdUtil.java:256-268`; `BleDataUtils.java:74-109` |
| After a successful handshake | `47 00 01` (get MTU) | `A6 03 47 00 01 4B 6A` | `BleSendCmdUtil.java:354-356` |

- The payloads are [VENDOR]; the framed bytes are [INFERRED] from §5.1.
- **Intelligent Meter** sends the version query and the time, but not get-MTU (IM BLE:322-325; AiLink's BLE:346-350 adds it). [VENDOR]
- **Version reply.** The payload `0E c1 c2 n3 n4 n5 n6 yy mm dd` formats as `c1c2` + `%02d n3` + `H` + `n4` + `S` + `n5/10.0` + `.` + `n6` + `_` + `20yy` + `mm` + `dd` (`com/pingwang/bluetoothlib/device/BleReturnCmdUtil.java:1180-1217`). [VENDOR]
  - That is the shape of the firmware string in §1. [INFERRED]
- **Replies on our meters** (2026-12-01, both sent after the handshake, on FFE3). (HW) [HARDWARE]
  - Version: `A6 0A 0E 42 4D 10 02 28 00 18 07 08 08 6A`, which the format above makes `BM16H2S4.0.0_20240708`, from both the HP-7200-APP and the HP-770HC-APP-C.
  - MTU: `A6 06 47 00 01 01 00 14 63 6A` from both; `00 14` is 20, the ATT payload of the 23-byte MTU the link had. [INFERRED]
  - Neither paused the stream on FFE2.

## 4. Live frame

### 4.1 Framing

- **Delivery.** A reading is one notification of exactly 15 bytes, with no header, length, command byte or checksum (CMP:40-53). [VENDOR]
  - The HP-7200-APP sent about two frames a second. In one 15-minute session (about 1,800 frames), five arrived in two notifications: byte 0 alone, then the rest. In four of them the rest was the other 14 bytes; in one it was 13, with byte 1 missing, so that frame never arrived whole. (HW) [HARDWARE]
- **Index nibble.** The high nibble of byte *i* (0-based) is *i*+1: byte 0 is `1x` and byte 14 is `Fx` (CMP:44-50). [VENDOR]
  - A frame that fails this check is dropped (BDU:113). [VENDOR]
- **Data nibble.** Only the low nibble carries data (CMP:58-65, 146). [VENDOR]
- **Route through the SDK.** Byte 0 is never `A6` or `A7`, so the SDK's AiLink frame check fails. The bytes reach the meter module raw, through `onNotifyOtherData`, with no decryption (BLE:675-723, 795-821; BDU:104, 110). [INFERRED]
  - Intelligent Meter routes them the same way (IM BLE:694-736, 752-761, 777-778). [VENDOR]
- **Characteristic.** The HP-7200-APP's and HP-770HC-APP-C's frames came on FFE2; FFE3 carried only the handshake (HW). [HARDWARE] For the HP-570T-APP it is [UNVERIFIED].
- **On the HP-770HC-APP-C.** About two frames a second (median gap 457 ms). In a 20-minute session (about 1,670 frames), one arrived in two notifications, byte 0 alone then the other 14. (HW) [HARDWARE] These are the only two subscribed (§2.2).

### 4.2 Layout

Bk is byte k. Every table entry is the bit's value within the low nibble.

| Byte | bit 0 (0x1) | bit 1 (0x2) | bit 2 (0x4) | bit 3 (0x8) | Source |
|---|---|---|---|---|---|
| B0 | AC | DC | AUTO | not decoded (the Bluetooth sign on the HP-7200-APP, below) | CMP:242-248; DVN:544-547 |
| B1, B2 | digit 1 | | | | CMP:58 |
| B3, B4 | digit 2 | | | | CMP:59-60 |
| B5, B6 | digit 3 | | | | CMP:61-64 |
| B7, B8 | digit 4 | | | | CMP:65-68 |
| B9 | µ | n | K | diode icon | DVN:551-555; CMP:179-187 |
| B10 | m | % | M | icon 5 | DVN:559-563; CMP:151-155, 189-191 |
| B11 | F | Ω | △ (REL) | DH (HOLD) | DVN:567-571; CMP:156-161 |
| B12 | A | V | Hz | icon 3 | DVN:575-579; CMP:162-169 |
| B13 | °F | °C | hFE | NCV | DVN:583-587; CMP:170-174 |
| B14 | icon 2 | MIN | icon 1 | MAX | DVN:591-595 |

All rows are [VENDOR]. Bit 0 is the LSB (`com/pingwang/bluetoothlib/utils/BleStrUtils.java:126-132`).

**On the HP-7200-APP.** Every bit in the table except hFE and icon 2 was seen to set and to clear with its sign on the LCD. (HW) [HARDWARE]
- **B0 bit 3** is the Bluetooth sign left of digit 1. It was lit in every frame.
- **LCD.** In the power-on segment test (about 0.8 s) the LCD showed DC, AC, Auto, the diode, continuity and battery signs, MAX, MIN; down the left an auto-power-off sign, the Bluetooth sign, ⚡ and the minus; four digits with three points; and DH, △, k, M, Ω, Hz, n, µ, m, F, V, A, NCV, °C, °F, %. It has no hFE sign.

**On the HP-770HC-APP-C.** One meter, 2026-11-17: the full capture run, then NCV and MAX-MIN again. (HW) [HARDWARE]
- **LCD** (photo of the power-on segment test): an auto-power-off sign, the Bluetooth sign, the battery sign, Auto, DH, REL, µ, m, V, A, n, F along the top; DC, AC, the minus, the diode and continuity signs down the left; four digits with three points; MAX-MIN (MAX, a dash, MIN), hFE, °F, °C, %, k, M, Ω, Hz along the bottom. It has **no NCV sign and no ⚡**. The NCV lamp (red and green LEDs) is not on the LCD.
- **Seen to set with their signs:** AC, DC, AUTO, µ, n, m, k, M, %, F, Ω, △ (REL), DH, A, V, Hz, °F, °C, **hFE**, the diode (icon 4) and continuity (icon 5) signs, MAX, MIN.
- **B0 bit 3** is lit in every frame: the Bluetooth sign, as on the HP-7200-APP. The manual calls the mode "RS232" (§6.2), whose sign the plain HP-770HC-APP's LCD has in this place (§1).
- **Icon 1** lights with MAX and MIN in MAX-MIN, and in no other state seen: the dash between them. The HP-7200-APP has no MAX-MIN, so MAX and MIN lit together tell the two meanings apart.
- **NCV** lights no annunciator at all: no B13 bit 3, no unit, no prefix, AC, DC or AUTO; only B0 bit 3 and the digits (§4.3).
- Icons 2 and 3 never lit. Auto power-off is off in this mode (its manual, 5-7).

**Bitmap-only icons.** Icons 1–5 are drawn as bitmaps `clamp_meter_ic_1..5_on/off_new`, with no text label (DVN:304-353). Only their field names hint at their meaning:

| Icon | Field | Meaning | Tag |
|---|---|---|---|
| 1 | `mIsHPOn` | high voltage; its setter is `setHighPressureIcon` (DVN:503). On the HP-7200-APP the ⚡ sign: lit at 30.3 V DC, clear at about 29 V (HW) | [HARDWARE] |
| 2 | `mIsTAOn` | auto power-off. Never lit on the HP-7200-APP or the HP-770HC-APP-C; it is the only sign of their LCDs left without a bit (HW). The HP-7200B, the same meter without Bluetooth, has auto power-off (§1), while the HP-7200-APP's listing says "It will not auto power off to support continuous measuring" [KNOWN]: the -APP keeps the sign on the shared LCD and never lights it | [INFERRED: auto power-off] |
| 3 | `mIsBAOn` | battery. On the HP-7200-APP lit with the meter on a 2.5 V supply, clear at 3.0 V (HW) | [HARDWARE] |
| 4 | `mIsDIOn` | diode. Lit in the HP-7200-APP's diode function, beside V (HW) | [HARDWARE] |
| 5 | `mIsAIOn` | continuity. Lit beside Ω in the HP-7200-APP's continuity function, and in no other (HW) | [HARDWARE] |

### 4.3 Digits

- **Assembly.** Digit *n* is `((B_hi & 0xF) << 4) | (B_lo & 0xF)` from its byte pair, which gives one seven-segment pattern (CMP:58-65). [VENDOR]
- **Segment map.** Deduced from the lookup table, it fits all 28 entries. [INFERRED]

| Bit | 0x80 | 0x40 | 0x20 | 0x10 | 0x08 | 0x04 | 0x02 | 0x01 |
|---|---|---|---|---|---|---|---|---|
| Segment | a | f | e | point | b | g | c | d |

- **Patterns the app decodes** (CMP:82-143). [VENDOR]

| Glyph | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | E | F | L | - |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Pattern | EB | 0A | AD | 8F | 4E | C7 | E7 | 8A | EF | CF | E5 | E4 | 61 | 04 |

- **Other patterns.** Each glyph also appears with 0x10 added, meaning a point before it. The app drops every other pattern, including blank (`00`) and a point alone (`10`). [VENDOR]
- **Sign.** On digit 1 the point bit means minus (CMP:69, 78-80). [VENDOR]
- **Decimal point.** A point on digit 2, 3 or 4 places the decimal point before that digit, which leaves 3, 2 or 1 decimals (CMP:60-68). [VENDOR]
- **Overload.** "OL" is presumably `0` followed by `L` (`EB`, `61`). [INFERRED from manual p.1 "OL" and the table] The HP-7200-APP showed it so in Ω and diode with the leads open, with a point before the `0` or the `L` in some ranges. (HW) [HARDWARE]
- **Seen on the HP-7200-APP.** Leading digits blank (`00`); `E` `F` in NCV away from wiring; one or two `-` in NCV near a live wire; leading zeros in °C and °F ("0026"). (HW) [HARDWARE]
- **Seen on the HP-770HC-APP-C.** In NCV, ` EF ` away from wiring, then one to four `-` from the left as a live wire comes near. Continuity with the leads open shows ` 0L` with a point alone (`10`) on digit 4; the diode function ` 0L` with the point before the `0`; Ω `0L` with the point before the `L`. Leading zeros in °C, °F and hFE ("0295"). (HW) [HARDWARE]
- **Frames sent mid-redraw.** As the display changes (a dial turn, a reading that moves), a frame can carry a digit half drawn: `0B` (the segments of `1` plus the bottom one) between `1` and `0`, and `CB`, `CA`, `EA`, `E0` and others. 17 of about 2,800 streamed frames in our HP-7200-APP and HP-770HC-APP-C capture runs, and one in the HP-7200-APP's AC current under a changing load (2026-12-01). None came twice running: the next frame showed a listed glyph, or another torn one with different digits. (HW) [HARDWARE] The neighbouring frames already carry the value before and after, so a decoder need not guess what a torn digit was meant to be. [INFERRED]

### 4.4 Units

- **Unit string.** The app builds it as a prefix plus a base unit (BDU:132; CMP:149-194):
  - prefix from µ, n, K (B9) or m, M (B10)
  - base unit from %, F, Ω, A, V, Hz, °F, °C (B10–B13)
  - AC or DC from B0 (CMP:240-251)

  [VENDOR]
- **Bit tests, not whole-nibble tests.** The app tests each nibble for equality with a single bit (for example `B11 == 2` for Ω) (CMP:149-194). [VENDOR] The bits are independent annunciators, so a decoder should test them one at a time. [INFERRED]
  - Under the app's test, a reading taken with HOLD, REL or the battery icon on would lose its unit.
  - On the HP-7200-APP the battery sign lit beside V in B12 (`DA`), so this happens. (HW) [HARDWARE]
- **No range or scale field.** The value is the displayed number. The range follows from the decimal position, the prefix and the meter's function (§6). [VENDOR]

## 5. Framing of AiLink module and MCU frames

These frames are not used for readings (§4). Only the handshake, the commands in §3.4 and the restart in §5.3 use them.

### 5.1 A6: BLE-module frames (FFE3)

- **Format.** `A6 LEN PAYLOAD[LEN] CS 6A`, where CS is the 8-bit sum of LEN and the payload (ABC:50-62, 191-197; `CmdConfig.java:56-57`). [VENDOR]
- **Exception.** Handshake frames (§3.2) carry no `6A`. [VENDOR]
- **Receive check.** A frame is valid when the last byte is `6A`, `b[1] == len-4` and `b[len-2]` is the sum of bytes 1 to len−3 (ABC:84-169, rebuilt from the jadx dump). [VENDOR]

### 5.2 A7: MCU pass-through (FFE1)

- **Format.** `A7 CIDhi CIDlo LEN PAYLOAD[LEN] CS 7A`, where CS is the 8-bit sum of bytes 1 to LEN+3 (ABC:64-82). [VENDOR]
- **Payload scrambling.** The payload is XOR-scrambled with `mcuEncrypt`: `d[i] ^= mac[i % 6] ^ cid[i & 1]`, after zero CID bytes are replaced by 1 (so 0x32d0–0x33e8; ABC:216-229; BLE:755-773, 1005-1016). [VENDOR]
  - `mac` is the connection address, octets in reverse order. [VENDOR]
- **Unused here.** The clamp module neither sends nor reads A7 frames: `onNotifyData` is empty (BDU:32-34). [VENDOR]

### 5.3 The periodic restart

- **What it is.** Every 180 000 ms while connected, the clamp module sends A6 payload `21 01`, "BLE restart", as `A6 02 21 01 24 6A` on FFE3. It is the module's only write (BDU:19-20, 37-59, 74-83, 105; `BleSendCmdUtil.java:194-196`). [VENDOR; frame bytes INFERRED]
- **Effect.** Sent once to our HP-7200-APP after the handshake (2026-12-01), it was answered with `A6 02 21 00 23 6A`; the frames on FFE2 stopped at once and the meter dropped the link about 6 s later. It advertised again within seconds and the next link streamed. (HW) [HARDWARE] A decoder that sends it loses readings for a reconnect each time; ours never sends it.
- **Without it.** The HP-7200-APP kept its link and stream for 15 minutes with nothing written after the handshake. (HW) [HARDWARE]
- **Intelligent Meter.** Its clamp module has no restart timer and no write at all: its `BleDataUtil.java` has no send call (IM BDU, grep, 2026-10-29). [VENDOR] A meter that works with Intelligent Meter, as the HP-570T-APP's manual says it does, keeps its link and stream without the restart. [INFERRED]
- **Reconnect.** The app reconnects only if the link is back within 3000 ms of the disconnect (`com/pingwang/bluetoothlib/bean/AutoConnectBean.java:50`; ELS:1054-1056, 1090). [VENDOR]

## 6. Meter behaviour (manuals)

The frame is the same for every model (§4). What differs is what each LCD lights.

### 6.1 HP-7200-APP

**Specifications** (manual p.1). [KNOWN]
- 6000 counts, auto range, "OL" over range, automatic "-" sign, low-battery symbol.
- **Keys:**
  - HOLD (DH; held for over 2 s it lights the lamp and backlight)
  - SEL (Ω / continuity / diode / capacitance; DC/AC on V and A; °C/°F)
  - MAX/MIN
  - REL (△)
  - Hz/Duty (on ACV/ACA or Hz)
- **Functions and ranges:**

| Function | Ranges |
|---|---|
| DC V | 600 mV, 6 V, 60 V, 600 V |
| AC V (true RMS) | 6 V, 60 V, 600 V |
| DC A, AC A (true RMS) | 60 A, 400 A (but see below) |
| Resistance | 600 Ω to 60 MΩ |
| Capacitance | 6 nF to 60 mF |
| Frequency | 9.999 Hz to 9.999 MHz |
| Duty cycle | 0.1–99.9 % |

  Also temperature °C/°F, NCV, diode and continuity.

- **Our meter's current positions.** Its dial reads 60A≂ and 600A≂, where the manual has 60 A and 400 A (p.1 §6-3, §6-4; p.2 §7-3). At 600A≂ it read DC A and AC A with one decimal, AUTO off. (HW) [HARDWARE]

**What the frame can carry.** It has an annunciator for every listed function. Four digits with points carry every listed resolution. [INFERRED from §4 and manual p.1]

**Unused annunciators.** The frame also has hFE and µA/mA annunciators, which this meter's ranges never use. Of the three models, only the HP-770HC-APP's do (§6.2, §6.3). [VENDOR, KNOWN]

### 6.2 HP-770HC-APP

**Specifications** (770HC manual p.1–2). [KNOWN]
- 6000 counts, auto and manual range, "OL" over range, automatic "-" sign, low-battery symbol (§1, 5-2 to 5-6).
- **Keys** (§2 items 6–11):
  - SELECT (Ω / diode / continuity / capacitance; DC/AC on V and A; °C/°F; held while switching on, it disables auto power-off)
  - RANGE (manual range; held for over 2 s, back to auto)
  - REL▲ (REL shows; held for over 2 s, Bluetooth on or off, below)
  - Hz/Duty (on ACV/ACA or Hz)
  - HOLD (DH)
  - MAX/MIN (MAX, MIN or MAX-MIN; held for over 2 s to leave)
- **Bluetooth.** "On any range", REL▲ held for over 2 s shows "RS232" and starts the data output that Bluetooth carries to the app (§7-12). Held for over 2 s again, it stops (item 8).
- **Auto power-off.** Standby after 15 minutes without a mode change or key press, but never in RS232 mode (5-7).
- **Dial** (§7-2 to §7-11): mV≂, V≂, µA≂, mA≂, A≂, 600A≂, Ω with diode, continuity and capacitance, Hz, °C/°F, hFE, NCV. The order of the positions is not given: the panel drawing's dial labels are not legible at the PDF's resolution (p.1).
- **Functions and ranges:**

| Function | Ranges | Section |
|---|---|---|
| DC V | 60 mV, 600 mV, 6 V, 60 V, 600 V, 1000 V | 6-1 |
| AC V (true RMS) | 60 mV, 600 mV, 6 V, 60 V, 600 V, 750 V | 6-2 |
| DC A, AC A (true RMS) | 600 µA, 6000 µA, 60 mA, 600 mA, 6 A, 20 A | 6-3, 6-4 |
| DC A, AC A, with an optional clamp adapter | 600 A | 6-3, 6-4, 7-4 |
| Resistance | 600 Ω to 60 MΩ | 6-5 |
| Capacitance | 6 nF to 60 mF | 6-6 |
| Frequency | 9.999 Hz to 9.999 MHz | 6-7 |
| Duty cycle | 0.1–99.9 % | 6-8 |
| Temperature | −20 to 1000 °C, −4 to 1832 °F | 6-9 |
| hFE | 0–1000 | 6-11 |

  Also diode, continuity (6-10) and NCV, which lights a red and a green lamp and sounds (6-12, 7-11).
- **600 A.** The 600A≂ position takes a clamp adapter set to 1 mV/A on the µAmA600AT+ jack (§7-4). Whether the LCD then shows amps or millivolts is not stated. On our HP-770HC-APP-C it shows A, DC or AC, one decimal, Auto off, both with no adapter and with a Holdpeak HP-605A clamp adapter on the jack: never mV (HW). [HARDWARE]
- **LCD.** The panel drawing shows Auto, RS232, DH, REL, MAX-MIN, hFE, DC, AC and the diode and continuity symbols (p.1 item 5). No NCV sign is legible on it. [KNOWN, from a low-resolution drawing] Our HP-770HC-APP-C's LCD has the Bluetooth sign in place of any RS232 text, and no NCV sign (§4.2). (HW) [HARDWARE]

**What the frame can carry.** It has an annunciator for every listed function, and the µ and m prefixes for µA, mA and mV. Four digits with points carry every listed resolution. [INFERRED from §4 and the 770HC manual's tables]

**What it carries on our HP-770HC-APP-C** (§4.2, "On the HP-770HC-APP-C"). (HW) [HARDWARE] The Bluetooth sign (the manual's RS232 mode) is B0 bit 3, continuity is icon 5, MAX-MIN lights MAX, MIN and icon 1, and NCV lights no annunciator. Holding REL▲ for over 2 s after switching on lit the Bluetooth sign and started the stream. Turning the dial does not end the Bluetooth output: one link carried the whole capture run through every position.

### 6.3 HP-570T-APP

Not supported: no HP-570T-APP has been run, and nothing known tells its advertisement or frames from the HP-7200-APP's, so it has no registry entry of its own ([candidates](../new-device-candidates.md#holdpeak-hp-570t-app-likely-ailinks-clamp-meter-type)). [INFERRED]

**Specifications** (570T manual p.1–2). [KNOWN]
- 4000 counts, auto and manual range, "OL" over range, automatic "-" sign, low-battery symbol (5-2 to 5-6). Jaws open to 45 mm (5-7).
- **Keys** (p.1 items 4–8):
  - HOLD (DH; held for over 2 s, the backlight on or off)
  - SELECT (Ω / diode / continuity / capacitance; DC/AC on V; °C/°F)
  - RANGE (manual range; held for over 2 s, back to auto)
  - Hz/Duty (on ACV/ACA or Hz)
  - REL (△)
- **No MAX/MIN key and no NCV.** Neither the key list (items 4–8) nor the panel drawing has a MAX/MIN key, and no section describes NCV (p.1–2). The panel drawing's LCD nevertheless shows MAX and MIN (p.1).
- **Bluetooth.** §7-10 names the Intelligent Meter app and gives no key, gesture or LCD sign for the connection. The manual describes no auto power-off. The app's search screen says only "Please turn on the power of the device, otherwise the device cannot be searched" (570T manual p.3). [KNOWN]
- **Jacks.** COM and VΩHzT+ (items 10–11; §7-2 to §7-9).
- **Dial** (p.1 panel drawing; §7-2 to §7-9): OFF, V≂, Ω with diode, continuity and capacitance, Hz, °C/°F, 400A⎓, 1000A⎓, and one position labelled 400A~/1000A~. V≂ shows DC; SELECT switches to AC (§7-2-2).
- **DC current zero.** At 400A⎓ or 1000A⎓, REL is pressed so the display shows "0" before measuring; the jaw core may keep some magnetism (§7-3-2).
- **Functions and ranges:**

| Function | Ranges | Section |
|---|---|---|
| DC V | 400 mV, 4 V, 40 V, 400 V, 1000 V | 6-1 |
| AC V (average, calibrated in RMS of a sine) | 4 V, 40 V, 400 V, 750 V | 6-2 |
| DC A | 400 A (0.1 A), 1000 A (1 A) | 6-3 |
| AC A (average, calibrated in RMS of a sine) | 400 A (0.1 A), 1000 A (1 A) | 6-4 |
| Resistance | 400 Ω to 40 MΩ | 6-5 |
| Capacitance | 4 nF to 200 µF | 6-6 |
| Frequency | 9.999 Hz to 9.999 MHz | 6-7 |
| Duty cycle | 0.1–99.9 % | 6-8 |
| Temperature | −20 to 1000 °C, −4 to 1832 °F | 6-9 |

  Also diode and continuity (6-10).
- **LCD** (p.1 panel drawing): DC, AC, Auto, the diode and continuity symbols, DH, MAX, MIN, the battery symbol, a Bluetooth sign, △, %, °C, °F, k, M, Ω, Hz, n, µ, F, V, A, and two more small symbols, one like a clock and one like a lightning bolt. [KNOWN, from a small drawing]

**What the frame can carry.** It has an annunciator for every listed function. Four digits with points carry every listed resolution, 1000 A at 1 A as "1000". [INFERRED from §4 and the 570T manual's tables]

**Bluetooth and continuity signs.** On the HP-7200-APP B0 bit 3 is the Bluetooth sign and icon 5 the continuity sign (§4.2); the HP-570T-APP may light the same bits. [INFERRED from the HP-7200-APP]

## 7. Commands

- **None reach the meter.** The app sends nothing that changes the meter's function, range or keys. The only write in the meter module is the restart in §5.3 (BDU:53-59). [VENDOR]
- **App-side features.** Sampling rate, Start/Stop/Reset and the alarm (an `alarm.mp3` played on the phone) are app-local (`moduleclampmeter/Untils/SPclampmeter.java:42-50`; `fragment/ClampMeterHomeFragment.java:188-192, 455-471, 504-517`; `Untils/WarmConfig.java:123-152`). [VENDOR]

## 8. Worked examples

### 8.1 Live frame (constructed)

**Display:** `1.234`, DC, AUTO, V.

| | B0 | B1 | B2 | B3 | B4 | B5 | B6 | B7 | B8 | B9 | B10 | B11 | B12 | B13 | B14 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| hex | 16 | 20 | 3A | 4B | 5D | 68 | 7F | 84 | 9E | A0 | B0 | C0 | D2 | E0 | F0 |

- **Flags.** B0 low nibble 6 = DC + AUTO.
- **Digits:**
  - digit 1 = `0A`, which is `1`
  - digit 2 = `BD`, which is `.2` (point, so 3 decimals)
  - digit 3 = `8F`, which is `3`
  - digit 4 = `4E`, which is `4`
- **Unit.** B12 low nibble 2 = V.

[INFERRED: built from §4.]

### 8.2 Handshake (constructed)

- **Challenge.** With R = `00 01 … 0F`, the app writes `A6 11 23 00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F AC`.
- **Expected reply under the default key:** `A6 11 24 DF AC BB F0 E7 D1 B1 D8 E2 8A 6D 88 F9 42 5C 9F 43`.

[INFERRED: TEA computed from §3.3 three times, by three independent scripts that each read the key from the library. Not executed against the vendor binary.]

## Implementation Notes

What the wire requires of any decoder, from the vendor sources and our HP-7200-APP:

- **Discovery.** An AiLink meter is found by the FFE0 service plus manufacturer data, whose bytes 2–3 hold the device type, big-endian, 21 for the clamp-meter type. A host that splits off the company ID, as BlueZ through btleplug does, leaves the type at bytes 0–1 of the value. The HP-7200-APP's name, `AiLink_XXXX`, names no model.
- **Notifications.** Readings come as FFE2 or FFE3 notifications; the HP-7200-APP's come on FFE2. The vendor app subscribes to both and writes the handshake challenge before anything else.
- **Handshake required.** The HP-7200-APP ends a link about 5 s after connecting unless its reply to our challenge has come and its own challenge has been answered (§3.1).
- **Handshake.** The reply to a challenge is the challenge TEA-encrypted with K_AILINK, or for a licensed device with the MD5 key built from its CID/VID/PID. Both keys can be computed from what the meter advertises.
- **Frame recognition.** A reading is exactly 15 bytes with high nibbles 1 to F in order. The HP-7200-APP sometimes splits one across two notifications, and once lost a byte of one (§4.1), so frames are recognised in the byte stream, not per notification.
- **Value.** The value is the four seven-segment digits as displayed. The point before digit 2, 3 or 4 sets the decimals, and the point on digit 1 is the sign.
- **Annunciators.** These are independent bits. The unit is a prefix bit plus a base-unit bit, not a nibble value.
- **NCV without its sign.** The HP-770HC-APP-C's NCV frames light no unit, prefix or NCV bit; only the digits (`EF`, dashes) show the function.
- **Icon 1.** The HP-7200-APP's ⚡; the HP-770HC-APP-C's MAX-MIN dash, lit only with both MAX and MIN.

## 9. Open questions — [UNVERIFIED]

The open checks are in [verification.md](verification.md).
