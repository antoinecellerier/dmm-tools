# AiLink's Bluetooth clamp-meter type: Reverse Engineering Approach

**Scope.** This covers Bluetooth LE meters on Pingwang/Elink's AiLink SDK, which pair with its AiLink app or with Elink's Intelligent Meter: the HP-7200-APP and HP-570T-APP clamp meters and the HP-770HC-APP multimeter, which their manuals' app screenshots place in the same device type (spec §1, [INFERRED]). It runs from the advertisement through the connection handshake to the frames the meter sends. The question was what the meter sends; no description of it was found in the two apps or the manuals, 2026-10-28 and 2026-10-29; the web was not searched for one. No AiLink meter has been on our bench. This pair of documents records what the vendor sources say, and community projects have not been consulted (see "Sources avoided").

**The answer comes from one vendor SDK, read in AiLink 2.10.00 at two levels.**
- **The Java layer** of AiLink's Android app:
  - the clamp-meter module, which decodes the reading;
  - the AiLink BLE SDK, which handles discovery, GATT, framing and the handshake.
- **The native library** that the SDK calls for the handshake cipher.

Intelligent Meter 1.03.02, the app the HP-570T-APP's manual names, carries the same SDK and clamp module. It was compared against AiLink, not read on its own: where the two differ, the spec says so with an `IM` cite.

**What the sources settle.** The reading is a raw 15-byte LCD mirror. The handshake is TEA under a key built into the library. The app has no command that reaches the meter's measuring side.

**What the sources cannot settle.** The manual gives modes, ranges and keys, but nothing about the wire. Several things need a meter (`verification.md`):
- which characteristic carries the frame;
- the meaning of three bitmap-only icons;
- whether the meter's handshake uses the licensed-device key.

## Sources Used

All are Pingwang/Elink's or Holdpeak's own, or the meter seller's. Items 1–4 were analysed on 2026-10-28, items 5–8 on 2026-10-29. Provenance and SHA-256 are in `references/hp-7200-app/SOURCE.txt`, `references/hp-770hc-app/SOURCE.txt` and `references/hp-570t-app/SOURCE.txt` (gitignored). The reader reports, grounding checks and corrections are in `references/hp-7200-app/analysis/findings/`.

### Primary (clean-room RE)

1. **AiLink 2.10.00** (`com.pingwang.elink`), as an XAPK from APKPure, saved by the user. It was a mirror; Google Play was not used. sha256 `cb12b46b6acc0b0b998fd01163a63aa3565c6346c0032ae46a4519dc2349c461`.
   - It contains a base APK and arm64-v8a and xhdpi split APKs.
   - The app is a Flutter shell (`libapp.so`, `libflutter.so`), but the meter and BLE code is Java. The base APK was decompiled with jadx 1.5.6 and cited as `file:lines`.
   - Read:
     - `com/pingwang/moduleclampmeter/` (the meter module)
     - `com/pingwang/bluetoothlib/`, `com/pingwang/mbluetoothlib/` (the AiLink BLE SDK)
     - `com/pinwang/ailinkble/` (the JNI declarations)
     - the device-type routing (`com/pingwang/elink/utils/AppStartModule.java`, `com/pingwang/modulebase/config/DeviceConfig.java`)
     - for the grounding checks only, constant and caller classes elsewhere in the app (`com/htsmart/wristband2/a/a/a.java`, `com/realsil/sdk/core/bluetooth/GlobalGatt.java`, `com/pingwang/elink/activity/{main,guestmode,device}/`)
     - `res/values/strings.xml` and the clamp and victory layouts
2. **`libAILinkBle-lib.so`** (arm64-v8a, from the arm64 split APK), sha256 `63c2fcd5307ca345ea863eafb1b6b8b9fc3344e5abf4f555944b534f42ea76a2`.
   - Decompiled headless with Ghidra 12.1.2 using the `GhidraDecompile.java` script from `docs/research/ut61eplus/reverse-engineering-approach.md`.
   - Read in disassembly with llvm-objdump, with raw bytes read by od.
3. **HP-7200-APP manual**: the user manual exhibit (6037134) of the meter's FCC filing, FCC ID 2A7T4-HP-7200-APP.
   - The user saved the five page images from https://fccid.io/2A7T4-HP-7200-APP/User-Manual/User-Manual-6037134 on 2026-10-28.
   - The FCC original (https://apps.fcc.gov/eas/GetApplicationAttachment.html?id=6037134) answered "You are not authorized to access this page."
   - Page 1 is the meter's operation manual (specifications, keys).
   - Pages 3–4 are the AiLink app guide, whose screenshots identify the app module.
   - Pages 2 and 5 were not used.
4. **FCC internal photos**: exhibit 6037127 of the same filing, a four-page test-lab report.
   - The user saved the page images from https://fccid.io/2A7T4HP7200APP/Internal-Photos/Internal-Photos-6037127 on 2026-10-28. The FCC original link refused access as in item 3.
   - Only page 4 (Fig. 7, the Bluetooth daughterboard) was used.
   - Read from the rendered images. Tagged [KNOWN].
5. **HP-770HC-APP manual**: "770HC-APP英文.doc", a four-page PDF created 2021-04-06, linked from the meter's AliExpress listing (https://a.aliexpress.com/_mqfozz5). The user saved it on 2026-10-29; sha256 `1e29f098982eea4da6d40226ad2b4ed3f3a91fa848fa3e55f945ffa885a843cc`.
   - Pages 1–2 are the meter's operation manual (specifications, keys, operation); pages 3–4 are the AiLink app guide.
   - Rendered with `pdftoppm -r 200` (and 600 for crops) and read from the images, not from extracted text. Tagged [KNOWN].
   - The dial labels in its panel drawing are not legible at the PDF's resolution; the dial positions come from the text (spec §6.2).
   - Its set-up screenshot shows a real device address, which no document here copies.
6. **The AliExpress listing's photos** (same link), read by the user on 2026-10-29 for the HP-770HC-APP's brand: the case reads HOLDPEAK; the manual names no brand. Read again on 2026-12-01: its photos show the -C's Bluetooth sign, so it sells the HP-770HC-APP-C with the HP-770HC-APP's manual, as ours came.
7. **Intelligent Meter 1.03.02** (`com.elinkthings.hupu`), an APK the user saved on 2026-10-29 from Elink's download page (https://res.app.elinkthings.com/app/download/app69/index.html), which the HP-570T-APP manual's QR code leads to. sha256 `ce3a1553e809ec07dd289a801e24314e0d766f95bc67ae99cbc5faa1ab632315`.
   - Decompiled with jadx 1.5.6 (exit 3, as for item 1) and compared with item 1 on 2026-10-29.
   - Diffed against item 1: `lib/arm64-v8a/libAILinkBle-lib.so` (byte-identical, the sha256 of item 2), `com/pingwang/moduleclampmeter/ble/ClampMeterprotocol.java` (constants jadx resolved differently, no other change) and `BleDataUtil.java` (no restart timer, no write), and the connect path of `com/pingwang/bluetoothlib/device/BleDevice.java` (no get-MTU query).
   - Read: `com/pingwang/bluetoothlib/config/BleConfig.java` (UUIDs), the callers of `AILinkSDK.initLicense` (none), the type routing (`com/pingwang/elink/utils/AppStart.java`, `com/pingwang/modulebase/config/DeviceConfig.java`), `res/values/strings.xml`, and for one constant `freemarker/cache/TemplateCache.java`.
   - Used for: the HP-570T-APP's type (spec §1) and the Intelligent Meter notes in spec §3.2–3.4, §4.1 and §5.3, cited `IM file:lines`.
8. **HP-570T-APP manual**: the user manual exhibit (7805009) of FCC ID 2A7T4-570T-APP, five page images the user saved from https://fccid.io/2A7T4-570T-APP/User-Manual/User-manual-7805009 on 2026-10-28.
   - Pages 1–2 are the meter's operation manual (specifications, keys, operation); pages 3–4 are the Intelligent Meter app guide. Page 5 (FCC text) was not used.
   - Read from the images, with crops enlarged for the panel drawing. Tagged [KNOWN].
   - Its app screenshots (p.3–4) show a real device address. Never copy any address, or any part of one, from them into a document, a test or a commit.
9. **Our HP-7200-APP** (2026-11-03), the user's meter (case marked "HoldPeak 7200APP"), on Linux with BlueZ 5.82. Tagged [HARDWARE].
   - HCI traces recorded with btmon, the capture tool's report, and webcam stills of the LCD stamped with the same clock as the frames.
   - Its advertised name ends in part of its address, and its address is in the traces. Neither goes into a document, a test or a commit.
10. **The HP-7200-APP's purchase listing** (https://www.aliexpress.com/item/1005002322153054.html), saved by the user on 2026-12-01 as HTML and a full-page screenshot, the description being in the screenshot only. Used for the brand and for "It will not auto power off" (spec §1, §4.2). Tagged [KNOWN].
11. **Holdpeak's HP-7200B page** (https://www.holdpeak.com/product/209.html), saved by the user and read on 2026-12-01: its specifications and "Auto Power Off YES". The user compared its photo with the HP-7200-APP. Tagged [KNOWN].
12. **Two HP-770HC-APP-C listings**, saved by the user with screenshots on 2026-12-01: Rozetka's (https://rozetka.com.ua/ua/multimetri-holdpeak-154085852/p555298170/) and an AliExpress seller's (https://www.aliexpress.com/item/1005008702282491.html). Used for the -C's inverted colour LCD and Bluetooth sign, and its INFURIDER label (spec §1). Tagged [KNOWN].

For item 5's type name, AiLink's Chinese strings (`res/values-zh/strings.xml`) were grepped for 智能钳表 in the jadx tree of item 1.

### Avoided during the vendor analysis

The following were not searched for or opened while §1–8 of the spec were written:
- the web, apart from the three searches below;
- code repositories of any kind for AiLink, Pingwang/Elink or Holdpeak meters, sigrok, forums, blog posts and videos;
- `docs/research/new-device-candidates.md`, which had no AiLink or Holdpeak entry (grep, 2026-10-28; the Holdpeak entry there was added after the analysis);
- the app's other device modules, including `com/elinkthings/modulevictory`.
  - `modulevictory` was opened only for its routing (`AppStartModule.java:372`), its home and settings strings and `fragment/SettingFragment.java:79`, to tell it apart from the clamp module (spec §1).
- Intelligent Meter's other modules (`com/elinkthings/hupu`, `module0072anemometer`, `modulehpill` and the rest of `com/elinkthings/`, and `com/pingwang/modulehygrothermograph`) and its third-party libraries, apart from the one constant in item 7.

**Two web searches** ran before the analysis, both on 2026-10-28:
- "dmm-cli github multimeter bluetooth experimental", to find the dmm-tools upstream;
- "Holdpeak HP-7200-APP multimeter user manual pdf".

Their result titles named general multimeter projects (none for AiLink) and shop listings. None of them was opened.

**One more search** ran for the HP-770HC-APP on 2026-10-29: "fccid.io 2A7T4 HP-770HC-APP", for an FCC filing. None was found, and fccid.io/2A7T4 answered 403. The user found none either.

**Examined and rejected.** A manuals.plus page for the HP-770HC-APP (https://manuals.plus/asin/B0DZT49588), saved by the user on 2026-10-28, was read and is cited nowhere. It is generated from an Amazon listing, not a manufacturer manual: its wording is hedged ("typically 9V, refer to the battery compartment"), it names no app and has no app screenshots, and its parts list lacks the REL key its text describes. The manufacturer's manual (item 5) replaced it.

**Examined and rejected.** The CLAMP METER app 1.0.9 (`cn.net.aicare.cn.net.aicare.clamptable`), which the HP-570C-APP's manual names, saved by the user on 2026-10-29 from http://aicare.net.cn/app/ipincers/index.html, sha256 `3abdf03ab284f02e30ff086c192300234e0e3ee215c8ea6c8254bfedce740f0e`. Decompiled with jadx 1.5.6 and read cursorily on 2026-10-29 (`clamptablelibrary/multimeter/MultimeterManager.java`, `clamptablelibrary/utils/MultimeterConfig.java`): no AiLink SDK or handshake was found in it, and it talks over GATT service FFB0 with a 14-byte frame. The HP-570C-APP manual (FCC ID 2A7T4-HP-570C-APP, page images saved by the user on 2026-10-28) was read only to identify that app. Neither is used for any fact here (`docs/research/new-device-candidates.md`).

**Process notes.**
- No code from the vendor library was run; every native result is static analysis.

### Model-recall disclosure

The assistant that wrote these documents may have been trained on community write-ups of AiLink devices. Recall was never used as a source.
- Every fact in §1–8 of `reverse-engineered-protocol.md` cites a file and lines of either app, an address in the library, or a page of a manual.
- A fact without such a cite is tagged [UNVERIFIED].
- The identifications of TEA and MD5 rest on constants and structure read in the binary. They are tagged [INFERRED].
- Catalogue names (CRC-16/XMODEM and the like) and Java or BlueZ behaviour come from general knowledge. They are marked as such in the findings and are not used in the spec.

## Methodology

1. **Acquisition.** The user saved the XAPK. The assistant unzipped it into `vendor-software/xapk/` and extracted `lib/` from the arm64 split. Both the XAPK and the library are hashed in `SOURCE.txt`.
2. **Triage.**
   - `unzip -l` of the splits found Flutter's `libapp.so` beside small native libraries.
   - A grep of the jadx tree for meter types found `DeviceConfig` (`CLAMP_TABLE` 21, `CLAMP_TABLE_VICTORY` 64, `MULTIMETER_VICTORY` 112) and the two meter modules.
   - `strings` of `libapp.so` showed no meter code in Dart.
3. **Module choice.** The manual's app screenshots were matched against the two modules' string resources (spec §1).
4. **Decompilation.** The base APK went through jadx (exit 3, which means some classes failed; the tree is complete) and `libAILinkBle-lib.so` through Ghidra headless.
5. **Three readers.** Each was a subagent given only its own sources, the tag rules, and a ban on the web and on community code:
   - **clamp payload:** `moduleclampmeter/`, plus the SDK only up to the module boundary, plus the manual;
   - **BLE transport:** the SDK, the JNI declarations, the routing;
   - **native crypto:** the Ghidra output and the binary.
6. **Grounding checks.** Two fresh subagents, one for the Java reports and one for the native report, checked every cite against its source and every tag against its evidence.
   - **Java:** about 330 claims checked, 21 problems found. Seven were wrong line cites, six wrong details, four tags and four missing conditions. None changed a conclusion.
   - **Native:** about 80 claims checked, 7 problems found. These were address-space labelling, cites into the wrong function, one under-tagged claim, and recalled catalogue facts. No algorithm or value was wrong.
   - The main session applied the fixes.
7. **Narrow re-check.** A further fresh subagent re-read only the 42 corrected passages and found 4 more problems, which were fixed.
8. **Test vectors.** The handshake reply in spec §8.2 was computed three times, by the native checker, the re-checker and the main session. Each used its own script reading the key from the library, and all three agreed. CRC tables and worked examples were checked the same way; they are not on the meter's path.
9. **Intelligent Meter comparison** (2026-10-29). The assistant hashed and diffed item 7 against item 1 (the files listed under item 7) and grepped it for model names, the restart and `initLicense` callers. Each `IM` cite was re-read in the source before it was written into the spec.
10. **Hardware session** (2026-11-03, item 9). The meter was opened with dmm-cli and with a separate BLE script (Python, bleak) that subscribes, writes the handshake and logs each notification; btmon recorded every session.
    - The capture tool walked the meter through its modes; the user named the dial position and what the LCD showed.
    - Bits the capture did not light were found with a watcher that logged each frame's changed bits with a timestamp, against webcam stills of the LCD on the same clock, while the user changed one thing at a time (a capacitor, a bench supply in place of the batteries, a voltage on the leads). Each bit was seen to set and to clear.

## Tag legend

As used in `reverse-engineered-protocol.md`:

- **[KNOWN]**: stated in the HP-7200-APP manual or shown in its FCC filing, stated in the HP-770HC-APP manual or shown in its listing's photos, or stated in the HP-570T-APP manual, cited by page or section
- **[VENDOR]**: read in AiLink's app (cited `file:lines`), its native library (cited by address) or Intelligent Meter (cited `IM file:lines`)
- **[INFERRED]**: deduced from the above, with the reason given
- **[UNVERIFIED]**: no source confirms it; needs a real meter
- **[HARDWARE]**: seen on a real meter: our HP-7200-APP, 2026-11-03
- **[COMMUNITY]**: from a community source; none yet (the boundary is not opened)
