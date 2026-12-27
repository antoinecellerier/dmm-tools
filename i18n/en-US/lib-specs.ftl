### Text of the specification tables: accuracy bands, input ratings and notes,
### from each meter's manual, as the Specifications panel shows them.
###
### Optional: a message left out shows in English.
###
### Generated from dmm-lib by `UPDATE_L10N=1 cargo test -p dmm-shared lib_ftl`.
### Entries are only ever added. The English of each one is what the library
### shows and is how the app finds it: edit it only to follow a change in the
### library, keeping the ID to keep its translations.
###
### Keep every number, sign and ± exactly; a decimal comma is fine (0,6). A
### translation that changes, drops or adds a number is shown in English. Text
### made of numbers and unit symbols only is not listed: it always shows as it
### is.


## Accuracy bands, beside an accuracy: the condition it holds under, or an
## accuracy the manual gives in words.

# Used by: VC920/VC940/VC960
band-4000-counts = (4000 counts)
# Used by: VC920/VC940/VC960
band-30-100-pct-of-mr = 30 - 100% of MR
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: Logic Level Frequency (⎍Hz) & Duty Cycle (D%)
band-3d-khz-plus-2d = 3d/kHz+2d
# Used by: Mock UT61E+, UT161E, UT61E+
# In: AC Voltage
band-40hz-100hz-lpf = 40Hz~100Hz (LPF)
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: DC AC & AC+DC AC Voltage
band-dc-50hz-60hz = DC, 50Hz ~ 60Hz
# Used by: UT181A, UT804
# In: (7) Resistance; A. DC Voltage
band-in-rel-state = In REL mode
# Used by: 8 meters
# In: 8 tables
band-not-specified-2 = Not specified
# Used by: UT181A
# In: (1) AC Voltage; (3) AC Voltage + DC Voltage
band-only-for-reference = Only for reference
# Used by: CM2100B
# In: Duty Cycle(%)
band-typical-value-vrms-1v-f-1khz = Typical Value:Vrms=1V,f=1kHz
# Used by: CMS061, CMS101
# In: Duty Cycle (%)
band-typical-vrms-1-v-f-100hz = Typical: Vrms=1 V, f=100Hz
# Used by: CM2100B
# In: AC Current(A); AC Voltage(V)
band-vfc-mode = VFC mode

## Inputs: a table's input impedance or overload protection.

# Used by: DM40 (opendm40), UT803
# In: 7 tables
input-250v-rms = 250V rms
# Used by: DM40 (opendm40)
# In: 6 tables
input-cat-iv-600v-cat-iii-1000v = CAT IV 600V / CAT III 1000V
# Used by: UT71C/D/E
# In: L. Power Measurement (UT71E only)
input-current-fuse-10a-1000v-voltage-1000v = Current: Fuse 10A 1000V; Voltage: 1000V
# Used by: DM40 (opendm40)
# In: 5 tables
input-fuse-10a-ceramic = Fuse 10A ceramic
# Used by: UT803
# In: K. Transistor
input-fuse-200ma-250v-fuse-500ma-125v = Fuse 200mA 250V; Fuse 500mA 125V

## Notes, under a table. Keep the exact sense, comparisons and qualifiers
## such as "typical" included.

# Used by: DM40 (opendm40)
# In: Continuity
note-0l-above-1000ohm = 0L above 1000Ω
# Used by: DM40 (opendm40)
# In: Diode
note-0l-above-3-1v = 0L above ~3.1V
# Used by: VC920/VC940/VC960
# In: Power
note-0-1150w-continuous-1150w-2500w-max = 0–1150W continuous; >1150W–2500W max. 10s, then rest 15min
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: AC & AC+DC Current; DC Current
note-10a-continuous-10a-to-20a-30s = 10A continuous; >10A–20A max. 30s, then rest 5min
# Used by: VC920/VC940/VC960
# In: AC / A; DC / A
note-10a-0-5a-continuous-5a-10a = 10A: 0–5A continuous; >5A–10A max. 10s, then rest 15min
# Used by: UT181A
# In: (13) Pulse Width
note-10hz-200khz-pulse-width-2us-depends = 10Hz–200kHz: pulse width >2µs, depends on signal frequency
# Used by: UT181A
# In: (4) AC Current; (5) DC Current; (6) AC Current + DC Current
note-20a-30s-on-then-10min-off = 20A: max. 30s, then rest 10min; not specified above 10A
# Used by: CM2100B
# In: AC Current(A); DC Current(A)
note-2a-function-read-once-the-display = 2A function: read once the display is stable
# Used by: UT804
# In: E. Resistance
note-400ohm-accuracy-plus-test-lead-open = 400Ω: accuracy + test-lead open-circuit value
# Used by: UT71B, UT71C/D/E, UT804
# In: K. 4~20 mA loop current (UT71B/C/D/E); L. 4~20 mA loop current
note-4ma-shows-0-pct-20ma-shows-2 = 4mA shows 0%; 20mA shows 100%
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: AutoCheck™ (Ohms)
note-60-00mohm-tempco-0-6-accuracy = 60.00MΩ: tempco 0.6× accuracy/°C @(0°C ~ 18°C or 28°C ~ 45°C)
# Used by: DM40 (opendm40)
# In: Resistor
note-600mohm-experimental-2s-per-reading = 600MΩ experimental, ~2s per reading
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: dBm
note-600ohm-ref-typical-acmv-42-22 = 600Ω ref, typical: ACmV -42.22 to -02.22dBm, ACV -17.78 to 62.22dBm
# Used by: UT181A
# In: (7) Resistance
note-60mohm-humidity-50-pct = 60MΩ: humidity <50%
# Used by: DM40 (opendm40)
# In: AC Voltage; DC Voltage
note-60mv-no-accuracy-spec = 60mV: no accuracy spec
# Used by: UT181A
# In: (2) DC Voltage
note-60mv-use-rel-to-compensate-bias = 60mV: use REL to compensate bias voltage
# Used by: DM40 (opendm40)
# In: Resistor
note-60ohm-and-600mohm-no-accuracy-spec = 60Ω and 600MΩ: no accuracy spec
# Used by: DM40 (opendm40)
# In: Capacitance
note-6mf-and-60mf-display-in-uf = 6mF and 60mF display in µF
# Used by: UT803
# In: H. Capacitance
note-6nf-60nf-600nf-subtract-open-circuit = 6nF, 60nF, 600nF: subtract open-circuit test-lead capacitance
# Used by: UT804
# In: L. 4~20 mA loop current
note-4ma-shows-lo-20ma-shows-hi = <4mA shows LO, >20mA shows HI
# Used by: UT71B, UT71C/D/E
# In: K. 4~20 mA loop current (UT71B/C/D/E)
note-4ma-display-shows-lo = <4mA: display shows LO
# Used by: UT71B, UT71C/D/E
# In: K. 4~20 mA loop current (UT71B/C/D/E)
note-20ma-display-shows-hi = >20mA: display shows HI
# Used by: 7 meters
# In: AC Current; DC Current
note-5a-max-10s-rest-15-min = >5A: max. 10s, then rest ≥15min
# Used by: DM40 (opendm40)
# In: DC Voltage
note-a-prot-300ma-via-a-jack = A-PROT: 300mA via A jack
# Used by: DM40 (opendm40)
# In: AC Current; AC Voltage
note-ac-response-10khz = AC Response 10KHz
# Used by: UT803
# In: B. AC Voltage; D. AC Current
note-ac-plus-dc-range-accuracy-plus = AC+DC: range accuracy + 1%
# Used by: UT71B, UT71C/D/E, UT803, UT804
# In: 4 tables
note-above-230degc-use-the-rod-type = Above 230°C: use the rod-type probe
# Used by: UT181A
# In: (10) Temperature
note-accessory-point-contact-probe-below-230degc = Accessory point-contact probe: below 230°C only
# Used by: DM40 (opendm40)
# In: Frequency
note-accuracy-10hz-60mhz-reads-from-0 = Accuracy 10Hz–60MHz; reads from 0.5Hz
# Used by: DM40 (opendm40)
# In: AUTO Current; AUTO Voltage
note-accuracy-follows-shown-dc-or-ac = Accuracy follows shown DC or AC part
# Used by: DM40 (opendm40)
# In: Power Meter
note-accuracy-inferred-by-opendm40-v-and = Accuracy inferred by opendm40: V and I as the stock AC functions; P within about 1% at PF 0.5 or better after a reactive phase calibration
# Used by: Mock UT61E+, UT161E, UT61E+
# In: AC Current; AC Voltage
note-accuracy-valid-1-pct-100-pct-2 = Accuracy valid 1%–100% of range (1kHz–10kHz: 10%–100%)
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: Capacitance
note-accuracy-with-film-capacitor-or-better = Accuracy with film capacitor or better
# Used by: DM40 (opendm40)
# In: Power Meter
note-added-by-opendm40-no-accuracy-table = Added by opendm40; no accuracy table in the DM40 manual
# Used by: CM2100B
# In: Capacitance(F); Resistance (Ω)
note-allow-for-the-test-leads-own-2 = Allow for the test leads' own resistance
# Used by: CMS061, CMS101
# In: Capacitance(F); Resistance(Ω)
note-allow-for-the-test-leads-own = Allow for the test leads' own resistance and reactance
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: Audible Continuity Tester
note-audible-threshold-between-20ohm-and-300ohm = Audible threshold: between 20Ω and 300Ω
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: DC AC & AC+DC AC Voltage
note-bm821s-specified-from-10-pct-to = BM821s: specified from 10% to 100% of range
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: Non-Contact EF-Detection
note-bar-segments-beep-tones-proportional-to = Bar segments & beep tones proportional to field strength
# Used by: CMS061, CMS101, Mock ZT-5B, ZT-5B
# In: Continuity; On-Off
note-beeps-50ohm = Beeps <50Ω
# Used by: UT71A, UT71B, UT71C/D/E
# In: F. Continuity Test
note-beeps-continuously-40ohm = Beeps continuously ≤40Ω
# Used by: UT71A, UT71B, UT71C/D/E
# In: B. AC Voltage (AC+DC measurement is available)
note-below-100khz-accuracy-guaranteed-10-pct = Below 100kHz: accuracy guaranteed 10%–100%
# Used by: UT181A
# In: (15) Diode Test
note-brief-beep-on-a-normal-junction = Brief beep on a normal junction, continuous if shorted
# Used by: 7 meters
# In: Continuity and Diode
note-continuity-audio-visual-alarm-50ohm-no = Continuity: audio/visual alarm <50Ω; no beep ≥70Ω
# Used by: VC920/VC940/VC960
# In: Ω
note-continuity-beeps-50ohm = Continuity: beeps <50Ω
# Used by: UT803
# In: B. AC Voltage
note-crest-factor-3-0-1000v-1 = Crest factor 3.0 (1000V: 1.5)
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: AC & AC+DC Current; AC Voltage; DC AC & AC+DC AC Voltage
note-crest-factor-2-1-at-full = Crest factor < 2:1 at full scale, < 4:1 at half scale
# Used by: UT804
# In: B. AC Voltage (AC+DC measurement is available)
note-crest-factor-up-to-3-0 = Crest factor ≤3.0 (1000V: 1.5)
# Used by: VC920/VC940/VC960
# In: AC / A; AC / V
note-crest-factor-3 = Crest factor ≤3
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: Crest mode (Instantaneous Peak Hold)
note-crest-specified-accuracy-adds-250-digits = Crest: specified accuracy adds 250 digits for changes > 1.0 ms
# Used by: DM40 (opendm40)
# In: Frequency
note-dm40c-60mhz-range-on-all-models = DM40C 60MHz range on all models
# Used by: DM40 (opendm40)
# In: 9 tables
note-dm40c-ranges-and-counts-on-all = DM40C ranges and counts on all models
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: Non-Contact EF-Detection
note-detects-50-60hz-antenna-at-the = Detects 50/60Hz; antenna at the top end of the meter
# Used by: 7 meters
# In: Continuity and Diode
note-diode-one-beep-0-12v-2v = Diode: one beep 0.12V–2V (normal), long beep <0.12V (short)
# Used by: 7 meters
# In: Continuity and Diode
note-diode-open-circuit-3v = Diode: open circuit ≈3V
# Used by: UT181A
# In: (9) Capacitance
note-display-digits-6000 = Display digits: 6000
# Used by: DM40 (opendm40)
# In: 4 tables
note-do-not-measure-voltage-in-this = Do not measure voltage in this mode
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: Logic Level Frequency (⎍Hz) & Duty Cycle (D%)
note-duty-cycle-specified-for-5hz-10khz = Duty cycle specified for 5Hz ~ 10kHz
# Used by: 7 meters
# In: Frequency/Duty Ratio
note-duty-square-waves-only-1vpp-20vpp = Duty: square waves only, 1Vpp–20Vpp, ≤10kHz, 10.0%–90.0%
# Used by: DM40 (opendm40)
# In: Frequency
note-extra-last-digit-depends-on-counter = Extra last digit depends on counter
# Used by: VC920/VC940/VC960
# In: Ω
note-fixed-at-4000-counts = Fixed at 4000 counts
# Used by: Mock UT61E+, UT161E, UT61E+
# In: AC+DC Voltage
note-for-ac-voltage-shorted-leads-residual = For AC voltage, shorted leads: residual ≤200 digits
# Used by: Mock ZT-5B, ZT-5B
# In: AC Voltage (V); AC current (A); AC current (mA)
note-frequency-response-40hz-1khz = Frequency response 40Hz–1kHz
# Used by: UT181A, UT71A, UT71B, UT71C/D/E, UT804
# In: (15) Diode Test; G. Diode Test
note-good-silicon-junction-0-5v-0 = Good silicon junction: 0.5V–0.8V
# Used by: Mock ZT-5B, ZT-5B
# In: Auto
note-hold-sel-ncv-for-ncv = Hold SEL/NCV for NCV
# Used by: UT181A
# In: (8) Conductance
note-humidity-50-pct = Humidity <50%
# Used by: 7 meters
# In: Frequency/Duty Ratio
note-hz-input-100khz-1mhz-600mv-20v = Hz input >100kHz–1MHz: 600mV–20V rms
# Used by: Mock UT61E+, UT161E, UT61E+
# In: Frequency/Duty Ratio
note-hz-input-1mhz-40mhz-1v-20v = Hz input >1MHz–40MHz: 1V–20V rms; >40MHz not specified
# Used by: Mock UT61E+, UT161E, UT61E+
# In: Transistor Magnification
note-ib0-1-8ua-vce-2-5v = Ib0 ≈1.8µA, Vce ≈2.5V
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: AutoCheck™ (ACV); AutoCheck™ (DCV)
note-impedance-rises-within-a-fraction-of = Impedance rises within a fraction of a second above 50V (typ.)
# Used by: UT71B, UT71C/D/E, UT804
# In: J. Temperature (UT71B/C/D/E); K. Temperature 1-1. Degrees Celsius; K. Temperature 1-2. Fahrenheit
note-included-k-type-point-contact-probe = Included K-type point-contact probe: below 230°C only
# Used by: UT803
# In: J. Temperature
note-included-point-contact-probe-below-230degc = Included point-contact probe: below 230°C only
# Used by: UT181A
# In: (11) Frequency
note-input-30mhz-not-specified = Input >30MHz: not specified
# Used by: UT161D, UT61D+
# In: Temperature
note-k-type-thermocouple-only = K-type thermocouple only
# Used by: UT181A
# In: (10) Temperature
note-k-type-thermocouple-two-channels-via = K-type thermocouple; two channels via temperature connectors
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: AutoCheck™ (DCV)
note-lo-z-threshold-plus-1-5vdc = Lo-Z threshold: > +1.5VDC or < -1.0VDC nominal
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: AutoCheck™ (ACV)
note-lo-z-threshold-3vac-50-60hz = Lo-Z threshold: > 3VAC (50/60Hz) nominal
# Used by: UT803
# In: K. Transistor
note-max-1000beta = Max 1000β
# Used by: UT161D, UT61D+
# In: Temperature
note-measured-temperature-should-stay-below-230degc = Measured temperature should stay below 230°C/446°F
# Used by: UT71A, UT71B, UT71C/D/E
# In: F. Continuity Test
note-no-beep-60ohm = Silent >60Ω
# Used by: 7 meters
# In: AC Current; AC Voltage
note-non-sine-add-4-pct-crest = Non-sine: add 4% (crest factor 1–2), 5% (2–2.5), 7% (2.5–3)
# Used by: UT181A
# In: (14) Continuity Test
note-open-alarm-beeps-50ohm-silent-10ohm = Open alarm: beeps >50Ω, silent <10Ω
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: AutoCheck™ (Ohms); Ohms
note-open-circuit-1-2vdc-1-0vdc = Open circuit < 1.2VDC (< 1.0VDC on 60.00MΩ)
# Used by: UT181A
# In: (15) Diode Test
note-open-circuit-3v-forward-drop-up = Open circuit ≈3V; forward drop up to ≈3V
# Used by: Mock ZT-5B, ZT-5B
# In: AC current (A); DC current (A)
note-over-2a-measure-for-less-than = Over 2A: measure for less than 3s
# Used by: UT71C/D/E
# In: L. Power Measurement (UT71E only)
note-power-factor-input-0-000-1 = Power factor input 0.000–1.000
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: dBm
note-range-accuracy-depend-on-acmv-acv = Range & accuracy depend on ACmV/ACV and reference impedance
# Used by: Mock UT61E+, UT161E, UT61E+
# In: Capacitance
note-ranges-2-2uf-add-10-digits = Ranges ≤2.2µF: add 10 digits when accuracy is ≤3%
# Used by: Mock UT61E+, UT161E, UT61E+
# In: Transistor Magnification
note-reading-for-reference-only = Reading for reference only
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: Record mode
note-record-specified-accuracy-adds-10-digits = Record: specified accuracy adds 10 digits for changes > 100 ms
# Used by: Mock ZT-5B, ZT-5B
# In: Auto
note-red-lead-in-a-ma-picks = Red lead in A mA: picks current
# Used by: Mock ZT-5B, ZT-5B
# In: Auto
note-red-lead-in-vohm-picks-v = Red lead in VΩ: picks V above 0.8V or Ω
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: Audible Continuity Tester
note-response-time-100us = Response time < 100µs
# Used by: 7 meters
# In: Resistance
note-result-reading-shorted-lead-resistance = Result = reading − shorted-lead resistance
# Used by: Mock ZT-5B, ZT-5B
# In: Auto
note-sel-ncv-continuity-diode-cap-hz = SEL/NCV: continuity/diode, cap, Hz, °C
# Used by: VC920/VC940/VC960
# In: Frequency
note-sensitivity-10hz-40mhz-200mv-40mhz-not = Sensitivity 10Hz–40MHz: 200mV; >40MHz not specified
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: Logic Level Frequency (⎍Hz) & Duty Cycle (D%)
note-sensitivity-2-5vp-square-wave-for = Sensitivity: 2.5Vp square wave, for 3V & 5V logic family
# Used by: UT181A
# In: (14) Continuity Test
note-short-alarm-beeps-10ohm-silent-50ohm = Short alarm: beeps <10Ω, silent >50Ω
# Used by: UT803
# In: B. AC Voltage; D. AC Current
note-shorted-input-residual-under-30-digits = Shorted input: residual under ~30 digits, accuracy unaffected
# Used by: UT71A, UT71B, UT71C/D/E, UT804
# In: B. AC Voltage (AC+DC measurement is available); D. AC Current (AC+DC measurement is available)
note-shorted-leads-80-digit-residual-accuracy = Shorted leads: residual 80 digits, accuracy unaffected
# Used by: CMS061, CMS101
# In: On-Off
note-shows-ol-above-200-0ohm = Shows OL above 200.0Ω
# Used by: CM2100B, CMS061, CMS101
# In: Frequency (Hz)
note-signal-1hz-20mhz-1v-rms = Input 1Hz–20MHz: ≥1V rms
# Used by: DM40 (opendm40)
# In: Temperature (°C); Temperature (°F)
note-k-thermocouple-accuracy-only = K thermocouple accuracy only
# Used by: DM40 (opendm40)
# In: DC Voltage
note-med-slow-plus-1-digit-on = MED/SLOW: +1 digit on 600mV, 6V, 60V, 600V
# Used by: DM40 (opendm40)
# In: Resistor
note-med-slow-plus-1-digit-on-2 = MED/SLOW: +1 digit on 600Ω, 6kΩ, 60kΩ
# Used by: DM40 (opendm40)
# In: Capacitance
note-merged-6nf-60nf-range-6nf-shows = Merged 6nF/60nF range; <6nF shows 3 decimals
# Used by: DM40 (opendm40)
# In: AC+DC Current; AC+DC Voltage
note-no-accuracy-spec-for-ac-plus = No accuracy spec for AC+DC
# Used by: DM40 (opendm40)
# In: 4 tables
note-ovld-fixed-ua-ma-overload-uses = OVLD: fixed µA/mA overload uses 10A shunt
# Used by: DM40 (opendm40)
# In: Temperature (°C); Temperature (°F)
note-other-sensors-no-accuracy-spec = Other sensors: no accuracy spec
# Used by: DM40 (opendm40)
# In: Frequency
note-recommended-input-20vrms = Recommended input ≤20Vrms
# Used by: DM40 (opendm40)
# In: Power Meter
note-resolution-follows-the-v-and-i = Resolution follows the V and I range pair
# Used by: VC920/VC940/VC960
# In: Temperature
note-supplied-wire-thermocouple-max-plus-230degc = Supplied wire thermocouple: max. +230°C
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: Diode Tester
note-test-current-0-4ma-typical = Test current 0.4mA typical
# Used by: VC920/VC940/VC960
# In: Diode test
note-test-voltage-max-2-8v-test = Test voltage max. 2.8V; test current ≈1mA
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: AutoCheck™ (ACV)
note-then-typically-18kohm-100v-125kohm-300v = Then typically 18kΩ@100V, 125kΩ@300V, 320kΩ@600V, 460kΩ@1000V
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: AutoCheck™ (DCV)
note-then-typically-18kohm-100v-125kohm-300v-2 = Then typically 18kΩ@100V, 125kΩ@300V, 320kΩ@600V, 500kΩ@1000V
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: Non-Contact EF-Detection
note-tolerance-10v-36v-23v-83v-59v = Tolerance: 10V~36V, 23V~83V, 59V~165V, 124V~330V, > 250V
# Used by: UT804
# In: B. AC Voltage (AC+DC measurement is available); D. AC Current (AC+DC measurement is available)
note-true-rms-and-accuracy-valid-10 = True RMS and accuracy valid 10%–100% of range
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: AC & AC+DC Current; AC Voltage
note-true-rms-from-10-pct-to = True RMS from 10% to 100% of range; BM821s: average sensing
# Used by: UT71A, UT71B, UT71C/D/E
# In: B. AC Voltage (AC+DC measurement is available)
note-true-rms-valid-10-pct-100-3 = True RMS valid 10%–100% of range; crest factor ≤3.0 (1000V: 1.5)
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: Temperature
note-type-k-thermocouple-range-accuracy-not = Type-K thermocouple range & accuracy not included
# Used by: CMS061, CMS101
# In: Duty Cycle (%)
note-typical-waveform-square = Typical waveform: square
# Used by: CMS061, CMS101
# In: Frequency (Hz)
note-typical-waveform-square-or-sine = Typical waveform: square or sine
# Used by: BM525s/BM521s, BM829s/BM827s/BM822s/BM821s
# In: Non-Contact EF-Detection
note-typical-20v-55v-110v-220v-440v = Typical: - 20V, -- 55V, --- 110V, ---- 220V, ----- 440V
# Used by: UT804
# In: J. Duty Cycle
note-valid-10-pct-90-pct-of = Valid 10%–90% of range, 5Hz–2kHz only
# Used by: UT803
# In: K. Transistor
note-vce-2-2v-bo-10ua = Vce ≈2.2V, bo ≈10µA
# Used by: VC920/VC940/VC960
# In: Power
note-voltage-190v-250v-ac = Voltage 190V–250V AC
# Used by: UT71C/D/E
# In: L. Power Measurement (UT71E only)
note-voltage-input-50v-250v-ac = Voltage input 50V–250V AC
# Used by: UT71C/D/E
# In: L. Power Measurement (UT71E only)
note-voltage-input-impedance-10mohm = Voltage input impedance ≈10MΩ
# Used by: UT181A
# In: (12) Duty Cycle; (13) Pulse Width
note-when-rise-time-1us-signals-center = When rise time <1µs, signals center on trigger level
# Used by: UT803
# In: G. Diode Testst
note-working-current-1ma = Test current ≈1mA
# Used by: DM40 (opendm40)
# In: AC Voltage
note-top-range-manual-750v-opendm40-1000v = Top range: manual 750V, opendm40 1000V
# Used by: DM40 (opendm40)
# In: AC Current; AC Voltage
note-true-rms = True RMS
# Used by: VC920/VC940/VC960
# In: AC / A; AC / V
note-true-rms-accuracy-valid-10-pct = True RMS accuracy valid 10%–100% of range
# Used by: Mock UT61E+, UT161E, UT61E+
# In: AC+DC Voltage
note-true-rms-accuracy-valid-10-pct-2 = True RMS; accuracy valid 10%–100% of range
# Used by: CM2100B
# In: Duty Cycle(%)
note-typical-waveform-rectangular = Typical waveform: rectangular
# Used by: CM2100B
# In: Frequency (Hz)
note-typical-waveform-rectangular-or-sine = Typical waveform: rectangular or sine
# Used by: Mock UT61E+, UT161E, UT61E+
# In: AC Current
note-ua-ranges-min-30ua = µA ranges: min 30µA
# Used by: UT803
# In: C. DC Current; D. AC Current
note-5a-range-continuous-5a-range-10s = ≤5A range: continuous; >5A range: max. 10s, then rest ≥15min
