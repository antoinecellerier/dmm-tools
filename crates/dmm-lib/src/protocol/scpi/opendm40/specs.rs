//! Specification data for the Alientek DM40 running opendm40.
//!
//! Accuracy and the official ranges come from the DM40 Multimeter User
//! Manual V1.4 (Alientek, 2025/01/18), "Multimeter Technical Parameters",
//! PDF page 4 (printed page 2), DM40C column, whose accuracy column is shared
//! by all three models; opendm40's `firmware/docs/dmm-accuracy.md` cites the
//! V1.5 table with the same figures. The opendm40 firmware uses the DM40C ranges and 60000
//! counts on every model, adds the 60 mV, 60 Ω, 600 MΩ, AC+DC and AUTO
//! coupling modes, merges the stock 6 nF and 60 nF capacitance rows into one
//! 60 nF range, and adds the display resolution, extra digit and overload
//! behaviour below. Those enhancements come from the opendm40 manual
//! (`docs/manual/README.md`), `firmware/docs/dmm-accuracy.md` and the
//! hardware README, at opendm40 97a5c6c5.
//!
//! The manual prints `uA`, `uF` and `KΩ`; the tables use `µA`, `µF` and
//! `kΩ`. Rows key on `Measurement::range_raw`, which the poll parser sets to
//! the 1-based rung in `Function::ranges()`; the capacitor alias `6e-9` is
//! already the 60 nF rung there. Frequency, temperature, continuity and
//! diode have no range ladder and use one `range: None` row.
//!
//! The power meter is an opendm40 addition and has no row of the DM40
//! manual to transcribe. Its accuracy is opendm40's own inference
//! (`firmware/docs/power-meter-and-misconnect.md` §3.5, marked INFERRED
//! there: V and I as the stock AC functions, P within about 1 % at PF 0.5
//! or better after the reactive phase calibration), carried in the notes
//! with empty bands rather than dressed as manual figures. Its resolution
//! is no single number: the main-value format picks the unit and decimals
//! from the V and I range pair (spec §4), so the row names the span, as
//! the autorange-only frequency row does. The overload is the A input's:
//! the manual's OVLD/10A table covers the A functions and the power meter
//! alike (opendm40 manual, hints table).

use super::Function;
use crate::measurement::Measurement;
use crate::specs::{AccuracyBand, ModeSpecInfo, ModeSpecs, RangeSpec, SpecInfo};

/// Every table, in manual order, with the opendm40 coupling tables after
/// their DC and AC parents.
pub(super) static ALL: &[&ModeSpecs] = &[
    &DC_VOLTAGE,
    &AC_VOLTAGE,
    &DC_CURRENT,
    &AC_CURRENT,
    &AC_DC_VOLTAGE,
    &AUTO_VOLTAGE,
    &AC_DC_CURRENT,
    &AUTO_CURRENT,
    &RESISTOR,
    &CAPACITANCE,
    &FREQUENCY,
    &TEMPERATURE_C,
    &TEMPERATURE_F,
    &CONTINUITY,
    &DIODE,
    &POWER_METER,
];

/// The table for reading `m`, or `None` for a reading outside the spec.
pub(super) fn table(m: &Measurement) -> Option<&'static ModeSpecs> {
    Some(match Function::from_id(m.mode_raw)? {
        Function::DcV => &DC_VOLTAGE,
        Function::AcV => &AC_VOLTAGE,
        Function::DcA => &DC_CURRENT,
        Function::AcA => &AC_CURRENT,
        Function::AcDcV => &AC_DC_VOLTAGE,
        Function::AutoV => &AUTO_VOLTAGE,
        Function::AcDcA => &AC_DC_CURRENT,
        Function::AutoA => &AUTO_CURRENT,
        Function::Resistance => &RESISTOR,
        Function::Capacitance => &CAPACITANCE,
        Function::Frequency => &FREQUENCY,
        Function::Temperature if m.unit == "°F" => &TEMPERATURE_F,
        Function::Temperature => &TEMPERATURE_C,
        Function::Continuity => &CONTINUITY,
        Function::Diode => &DIODE,
        Function::Power => &POWER_METER,
    })
}

/// The row for reading `m`: its table's row for its range byte.
pub(super) fn row(m: &Measurement) -> Option<&'static RangeSpec> {
    table(m)?.row(m.range_raw)
}

static DC_VOLTAGE: ModeSpecs = ModeSpecs {
    name: "DC Voltage",
    page: 4,
    ranges: &[
        // opendm40 adds this range; no accuracy spec.
        RangeSpec {
            range: Some(1),
            label: "60mV",
            spec: SpecInfo {
                resolution: "0.001mV",
                accuracy: &[],
            },
        },
        RangeSpec {
            range: Some(2),
            label: "600mV",
            spec: SpecInfo {
                resolution: "0.01mV",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.03%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(3),
            label: "6V",
            spec: SpecInfo {
                resolution: "0.0001V",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.03%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(4),
            label: "60V",
            spec: SpecInfo {
                resolution: "0.001V",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.03%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(5),
            label: "600V",
            spec: SpecInfo {
                resolution: "0.01V",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.03%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(6),
            label: "1000V",
            spec: SpecInfo {
                resolution: "0.1V",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.03%+5",
                }],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: Some("About 10MΩ"),
        overload_protection: Some("CAT IV 600V / CAT III 1000V"),
        notes: &[
            "60mV: no accuracy spec",
            "MED/SLOW: +1 digit on 600mV, 6V, 60V, 600V",
            "A-PROT: 300mA via A jack",
            "DM40C ranges and counts on all models",
        ],
    },
};

static AC_VOLTAGE: ModeSpecs = ModeSpecs {
    name: "AC Voltage",
    page: 4,
    ranges: &[
        // opendm40 adds this range; no accuracy spec.
        RangeSpec {
            range: Some(1),
            label: "60mV",
            spec: SpecInfo {
                resolution: "0.001mV",
                accuracy: &[],
            },
        },
        RangeSpec {
            range: Some(2),
            label: "600mV",
            spec: SpecInfo {
                resolution: "0.01mV",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.3%+15",
                }],
            },
        },
        RangeSpec {
            range: Some(3),
            label: "6V",
            spec: SpecInfo {
                resolution: "0.0001V",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.3%+15",
                }],
            },
        },
        RangeSpec {
            range: Some(4),
            label: "60V",
            spec: SpecInfo {
                resolution: "0.001V",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.3%+15",
                }],
            },
        },
        RangeSpec {
            range: Some(5),
            label: "600V",
            spec: SpecInfo {
                resolution: "0.01V",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.3%+15",
                }],
            },
        },
        // printed "750V"; opendm40 reports 1000V.
        RangeSpec {
            range: Some(6),
            label: "1000V",
            spec: SpecInfo {
                resolution: "0.1V",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.3%+15",
                }],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: Some("About 10MΩ"),
        overload_protection: Some("CAT IV 600V / CAT III 1000V"),
        notes: &[
            "True RMS",
            "AC Response 10KHz",
            "60mV: no accuracy spec",
            "Top range: manual 750V, opendm40 1000V",
        ],
    },
};

static DC_CURRENT: ModeSpecs = ModeSpecs {
    name: "DC Current",
    page: 4,
    ranges: &[
        // printed "600uA".
        RangeSpec {
            range: Some(1),
            label: "600µA",
            spec: SpecInfo {
                resolution: "0.01µA",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.15%+5",
                }],
            },
        },
        // printed "6000uA".
        RangeSpec {
            range: Some(2),
            label: "6000µA",
            spec: SpecInfo {
                resolution: "0.1µA",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.15%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(3),
            label: "60mA",
            spec: SpecInfo {
                resolution: "0.001mA",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.15%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(4),
            label: "600mA",
            spec: SpecInfo {
                resolution: "0.01mA",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.15%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(5),
            label: "6A",
            spec: SpecInfo {
                resolution: "0.0001A",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.2%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(6),
            label: "10A",
            spec: SpecInfo {
                resolution: "0.001A",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.2%+5",
                }],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: Some("Fuse 10A ceramic"),
        notes: &[
            "DM40C ranges and counts on all models",
            "OVLD: fixed µA/mA overload uses 10A shunt",
        ],
    },
};

static AC_CURRENT: ModeSpecs = ModeSpecs {
    name: "AC Current",
    page: 4,
    ranges: &[
        // printed "600uA".
        RangeSpec {
            range: Some(1),
            label: "600µA",
            spec: SpecInfo {
                resolution: "0.01µA",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.5%+15",
                }],
            },
        },
        // printed "6000uA".
        RangeSpec {
            range: Some(2),
            label: "6000µA",
            spec: SpecInfo {
                resolution: "0.1µA",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.5%+15",
                }],
            },
        },
        RangeSpec {
            range: Some(3),
            label: "60mA",
            spec: SpecInfo {
                resolution: "0.001mA",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.5%+15",
                }],
            },
        },
        RangeSpec {
            range: Some(4),
            label: "600mA",
            spec: SpecInfo {
                resolution: "0.01mA",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.5%+15",
                }],
            },
        },
        RangeSpec {
            range: Some(5),
            label: "6A",
            spec: SpecInfo {
                resolution: "0.0001A",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.75%+15",
                }],
            },
        },
        RangeSpec {
            range: Some(6),
            label: "10A",
            spec: SpecInfo {
                resolution: "0.001A",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.75%+15",
                }],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: Some("Fuse 10A ceramic"),
        notes: &[
            "True RMS",
            "AC Response 10KHz",
            "DM40C ranges and counts on all models",
            "OVLD: fixed µA/mA overload uses 10A shunt",
        ],
    },
};

static AC_DC_VOLTAGE: ModeSpecs = ModeSpecs {
    name: "AC+DC Voltage",
    page: 4,
    ranges: &[
        RangeSpec {
            range: Some(1),
            label: "60mV",
            spec: SpecInfo {
                resolution: "0.001mV",
                accuracy: &[],
            },
        },
        RangeSpec {
            range: Some(2),
            label: "600mV",
            spec: SpecInfo {
                resolution: "0.01mV",
                accuracy: &[],
            },
        },
        RangeSpec {
            range: Some(3),
            label: "6V",
            spec: SpecInfo {
                resolution: "0.0001V",
                accuracy: &[],
            },
        },
        RangeSpec {
            range: Some(4),
            label: "60V",
            spec: SpecInfo {
                resolution: "0.001V",
                accuracy: &[],
            },
        },
        RangeSpec {
            range: Some(5),
            label: "600V",
            spec: SpecInfo {
                resolution: "0.01V",
                accuracy: &[],
            },
        },
        RangeSpec {
            range: Some(6),
            label: "1000V",
            spec: SpecInfo {
                resolution: "0.1V",
                accuracy: &[],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: Some("About 10MΩ"),
        overload_protection: Some("CAT IV 600V / CAT III 1000V"),
        notes: &[
            "No accuracy spec for AC+DC",
            "DM40C ranges and counts on all models",
        ],
    },
};

static AUTO_VOLTAGE: ModeSpecs = ModeSpecs {
    name: "AUTO Voltage",
    page: 4,
    ranges: &[
        RangeSpec {
            range: Some(1),
            label: "60mV",
            spec: SpecInfo {
                resolution: "0.001mV",
                accuracy: &[],
            },
        },
        RangeSpec {
            range: Some(2),
            label: "600mV",
            spec: SpecInfo {
                resolution: "0.01mV",
                accuracy: &[],
            },
        },
        RangeSpec {
            range: Some(3),
            label: "6V",
            spec: SpecInfo {
                resolution: "0.0001V",
                accuracy: &[],
            },
        },
        RangeSpec {
            range: Some(4),
            label: "60V",
            spec: SpecInfo {
                resolution: "0.001V",
                accuracy: &[],
            },
        },
        RangeSpec {
            range: Some(5),
            label: "600V",
            spec: SpecInfo {
                resolution: "0.01V",
                accuracy: &[],
            },
        },
        RangeSpec {
            range: Some(6),
            label: "1000V",
            spec: SpecInfo {
                resolution: "0.1V",
                accuracy: &[],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: Some("About 10MΩ"),
        overload_protection: Some("CAT IV 600V / CAT III 1000V"),
        notes: &[
            "Accuracy follows shown DC or AC part",
            "DM40C ranges and counts on all models",
        ],
    },
};

static AC_DC_CURRENT: ModeSpecs = ModeSpecs {
    name: "AC+DC Current",
    page: 4,
    ranges: &[
        // printed "600uA".
        RangeSpec {
            range: Some(1),
            label: "600µA",
            spec: SpecInfo {
                resolution: "0.01µA",
                accuracy: &[],
            },
        },
        // printed "6000uA".
        RangeSpec {
            range: Some(2),
            label: "6000µA",
            spec: SpecInfo {
                resolution: "0.1µA",
                accuracy: &[],
            },
        },
        RangeSpec {
            range: Some(3),
            label: "60mA",
            spec: SpecInfo {
                resolution: "0.001mA",
                accuracy: &[],
            },
        },
        RangeSpec {
            range: Some(4),
            label: "600mA",
            spec: SpecInfo {
                resolution: "0.01mA",
                accuracy: &[],
            },
        },
        RangeSpec {
            range: Some(5),
            label: "6A",
            spec: SpecInfo {
                resolution: "0.0001A",
                accuracy: &[],
            },
        },
        RangeSpec {
            range: Some(6),
            label: "10A",
            spec: SpecInfo {
                resolution: "0.001A",
                accuracy: &[],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: Some("Fuse 10A ceramic"),
        notes: &[
            "No accuracy spec for AC+DC",
            "DM40C ranges and counts on all models",
            "OVLD: fixed µA/mA overload uses 10A shunt",
        ],
    },
};

static AUTO_CURRENT: ModeSpecs = ModeSpecs {
    name: "AUTO Current",
    page: 4,
    ranges: &[
        // printed "600uA".
        RangeSpec {
            range: Some(1),
            label: "600µA",
            spec: SpecInfo {
                resolution: "0.01µA",
                accuracy: &[],
            },
        },
        // printed "6000uA".
        RangeSpec {
            range: Some(2),
            label: "6000µA",
            spec: SpecInfo {
                resolution: "0.1µA",
                accuracy: &[],
            },
        },
        RangeSpec {
            range: Some(3),
            label: "60mA",
            spec: SpecInfo {
                resolution: "0.001mA",
                accuracy: &[],
            },
        },
        RangeSpec {
            range: Some(4),
            label: "600mA",
            spec: SpecInfo {
                resolution: "0.01mA",
                accuracy: &[],
            },
        },
        RangeSpec {
            range: Some(5),
            label: "6A",
            spec: SpecInfo {
                resolution: "0.0001A",
                accuracy: &[],
            },
        },
        RangeSpec {
            range: Some(6),
            label: "10A",
            spec: SpecInfo {
                resolution: "0.001A",
                accuracy: &[],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: Some("Fuse 10A ceramic"),
        notes: &[
            "Accuracy follows shown DC or AC part",
            "DM40C ranges and counts on all models",
            "OVLD: fixed µA/mA overload uses 10A shunt",
        ],
    },
};

static RESISTOR: ModeSpecs = ModeSpecs {
    name: "Resistor",
    page: 4,
    ranges: &[
        // opendm40 adds this range; no accuracy spec.
        RangeSpec {
            range: Some(1),
            label: "60Ω",
            spec: SpecInfo {
                resolution: "0.001Ω",
                accuracy: &[],
            },
        },
        RangeSpec {
            range: Some(2),
            label: "600Ω",
            spec: SpecInfo {
                resolution: "0.01Ω",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.1%+5",
                }],
            },
        },
        // printed "6KΩ".
        RangeSpec {
            range: Some(3),
            label: "6kΩ",
            spec: SpecInfo {
                resolution: "0.0001kΩ",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.1%+5",
                }],
            },
        },
        // printed "60KΩ".
        RangeSpec {
            range: Some(4),
            label: "60kΩ",
            spec: SpecInfo {
                resolution: "0.001kΩ",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.1%+5",
                }],
            },
        },
        // printed "600KΩ".
        RangeSpec {
            range: Some(5),
            label: "600kΩ",
            spec: SpecInfo {
                resolution: "0.01kΩ",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.1%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(6),
            label: "6MΩ",
            spec: SpecInfo {
                resolution: "0.0001MΩ",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.1%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(7),
            label: "60MΩ",
            spec: SpecInfo {
                resolution: "0.001MΩ",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.2%+10",
                }],
            },
        },
        // opendm40 experimental range; no accuracy spec.
        RangeSpec {
            range: Some(8),
            label: "600MΩ",
            spec: SpecInfo {
                resolution: "0.1MΩ",
                accuracy: &[],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: Some("CAT IV 600V / CAT III 1000V"),
        notes: &[
            "60Ω and 600MΩ: no accuracy spec",
            "600MΩ experimental, ~2s per reading",
            "MED/SLOW: +1 digit on 600Ω, 6kΩ, 60kΩ",
            "DM40C ranges and counts on all models",
        ],
    },
};

static CAPACITANCE: ModeSpecs = ModeSpecs {
    name: "Capacitance",
    page: 4,
    ranges: &[
        // opendm40 merges printed 6nF and 60nF into this row.
        RangeSpec {
            range: Some(1),
            label: "60nF",
            spec: SpecInfo {
                resolution: "0.01nF",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "2.5%+30",
                }],
            },
        },
        RangeSpec {
            range: Some(2),
            label: "600nF",
            spec: SpecInfo {
                resolution: "0.1nF",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "2.5%+30",
                }],
            },
        },
        // printed "6uF".
        RangeSpec {
            range: Some(3),
            label: "6µF",
            spec: SpecInfo {
                resolution: "0.001µF",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "2.5%+30",
                }],
            },
        },
        // printed "60uF".
        RangeSpec {
            range: Some(4),
            label: "60µF",
            spec: SpecInfo {
                resolution: "0.01µF",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "2.5%+30",
                }],
            },
        },
        // printed "600uF".
        RangeSpec {
            range: Some(5),
            label: "600µF",
            spec: SpecInfo {
                resolution: "0.1µF",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "3.5%+30",
                }],
            },
        },
        RangeSpec {
            range: Some(6),
            label: "6mF",
            spec: SpecInfo {
                resolution: "0.001mF",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "3.5%+30",
                }],
            },
        },
        RangeSpec {
            range: Some(7),
            label: "60mF",
            spec: SpecInfo {
                resolution: "0.001mF",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "3.5%+30",
                }],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: None,
        notes: &[
            "Merged 6nF/60nF range; <6nF shows 3 decimals",
            "6mF and 60mF display in µF",
            "Do not measure voltage in this mode",
            "DM40C ranges and counts on all models",
        ],
    },
};

static FREQUENCY: ModeSpecs = ModeSpecs {
    name: "Frequency",
    page: 4,
    ranges: &[RangeSpec {
        range: None,
        label: "10Hz~60MHz",
        spec: SpecInfo {
            resolution: "0.001Hz~0.001MHz",
            accuracy: &[AccuracyBand {
                freq_range: None,
                accuracy: "0.01%+5",
            }],
        },
    }],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: Some("250V rms"),
        notes: &[
            "Accuracy 10Hz–60MHz; reads from 0.5Hz",
            "Extra last digit depends on counter",
            "Recommended input ≤20Vrms",
            "DM40C 60MHz range on all models",
        ],
    },
};

static TEMPERATURE_C: ModeSpecs = ModeSpecs {
    name: "Temperature (°C)",
    page: 4,
    ranges: &[RangeSpec {
        range: None,
        label: "-40°C~1000°C (Standard probe range -20°C~300°C)",
        spec: SpecInfo {
            resolution: "0.1°C",
            accuracy: &[AccuracyBand {
                freq_range: None,
                accuracy: "1.0%+5°C",
            }],
        },
    }],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: None,
        notes: &[
            "K thermocouple accuracy only",
            "Other sensors: no accuracy spec",
            "Do not measure voltage in this mode",
        ],
    },
};

static TEMPERATURE_F: ModeSpecs = ModeSpecs {
    name: "Temperature (°F)",
    page: 4,
    ranges: &[RangeSpec {
        range: None,
        label: "-40°F~1832°F",
        spec: SpecInfo {
            resolution: "0.1°F",
            accuracy: &[AccuracyBand {
                freq_range: None,
                accuracy: "1.5%+5°F",
            }],
        },
    }],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: None,
        notes: &[
            "K thermocouple accuracy only",
            "Other sensors: no accuracy spec",
            "Do not measure voltage in this mode",
        ],
    },
};

static CONTINUITY: ModeSpecs = ModeSpecs {
    name: "Continuity",
    page: 4,
    ranges: &[RangeSpec {
        range: None,
        label: "0Ω~1kΩ",
        spec: SpecInfo {
            resolution: "0.01Ω",
            accuracy: &[AccuracyBand {
                freq_range: None,
                accuracy: "0.2%+5",
            }],
        },
    }],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: Some("CAT IV 600V / CAT III 1000V"),
        notes: &["0L above 1000Ω"],
    },
};

static DIODE: ModeSpecs = ModeSpecs {
    name: "Diode",
    page: 4,
    ranges: &[RangeSpec {
        range: None,
        label: "0V~3.0V, 0Ω~1kΩ",
        spec: SpecInfo {
            resolution: "0.0001V",
            accuracy: &[AccuracyBand {
                freq_range: None,
                accuracy: "1%+5",
            }],
        },
    }],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: None,
        notes: &[
            "Open circuit ≈3.2V",
            "0L above ~3.1V",
            "Do not measure voltage in this mode",
        ],
    },
};

static POWER_METER: ModeSpecs = ModeSpecs {
    name: "Power Meter",
    page: 4,
    ranges: &[RangeSpec {
        range: None,
        label: "6V~1000V × 600µA~10A",
        spec: SpecInfo {
            resolution: "0.0001mW~0.001kW",
            accuracy: &[],
        },
    }],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: Some("Fuse 10A ceramic"),
        notes: &[
            "Added by opendm40; no accuracy table in the DM40 manual",
            "Accuracy inferred by opendm40: V and I as the stock AC functions; P within about 1% at PF 0.5 or better after a reactive phase calibration",
            "Resolution follows the V and I range pair",
        ],
    },
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Protocol;
    use crate::transform::si_prefix;

    fn proto() -> super::super::OpenDm40Protocol {
        super::super::OpenDm40Protocol::new()
    }

    fn reply(conf: &str, temp: &str, reading: &str) -> Vec<u8> {
        format!("\"{conf}\";{temp};1;1;1;1;1;0;{reading};AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;DC;0\n")
            .into_bytes()
    }

    /// Every accepted reading from the poll parser, in table order.
    fn accepted_readings() -> Vec<Measurement> {
        let mut out = Vec::new();
        for function in Function::ALL {
            match function {
                Function::Power => {
                    let p = reply("POW AUTO,AUTO", "C", "+1.000000E+00");
                    out.push(proto().parse_payload(&p).unwrap());
                }
                Function::DcV
                | Function::AcV
                | Function::AcDcV
                | Function::AutoV
                | Function::DcA
                | Function::AcA
                | Function::AcDcA
                | Function::AutoA
                | Function::Resistance
                | Function::Capacitance => {
                    for rung in function.ranges() {
                        let conf = format!("{} {:E}", function.scpi_word(), rung.value);
                        let p = reply(&conf, "C", "+1.000000E+00");
                        out.push(proto().parse_payload(&p).unwrap());
                    }
                }
                Function::Continuity => {
                    let p = reply("CONT", "C", "+1.000000E+00");
                    out.push(proto().parse_payload(&p).unwrap());
                }
                Function::Diode => {
                    let p = reply("DIOD", "C", "+1.000000E+00");
                    out.push(proto().parse_payload(&p).unwrap());
                }
                Function::Frequency => {
                    let p = reply("FREQ +6.000000E+01,+1.000000E-01", "C", "+1.000000E+06");
                    out.push(proto().parse_payload(&p).unwrap());
                }
                Function::Temperature => {
                    for temp in ["C", "F"] {
                        let p = reply("TEMP", temp, "+2.120000E+01");
                        out.push(proto().parse_payload(&p).unwrap());
                    }
                }
            }
        }
        // The capacitor alias is the same 60 nF row.
        let p = reply("CAP +6.000000E-09,+1.000000E-12", "C", "+0.000000E+00");
        out.push(proto().parse_payload(&p).unwrap());
        out
    }

    fn what(m: &Measurement) -> String {
        format!("{} range_raw={} unit={}", m.mode, m.range_raw, m.unit)
    }

    /// Each reading resolves a row, or is the power meter's no-spec case;
    /// the row and table are the ones the sheet lists, and every row is
    /// reached.
    #[test]
    fn every_reading_has_a_spec_or_is_listed() {
        let proto = proto();
        let sheet = proto.spec_sheet();
        let mut rows_reached = std::collections::HashSet::new();
        let mut tables_reached = std::collections::HashSet::new();
        for m in accepted_readings() {
            let row = row(&m);
            let mode_spec = proto.mode_spec_info(&m);
            let row = row.unwrap_or_else(|| panic!("{}: no row", what(&m)));
            assert!(
                std::ptr::eq(proto.spec_info(&m).unwrap(), &row.spec),
                "{}",
                what(&m)
            );
            let table = table(&m).unwrap();
            assert!(
                std::ptr::eq(mode_spec.unwrap(), &table.mode),
                "{}",
                what(&m)
            );
            assert!(
                sheet
                    .iter()
                    .flat_map(|t| &t.rows)
                    .any(|r| std::ptr::eq(r.spec, &row.spec)),
                "{}: row not on the sheet",
                what(&m)
            );
            rows_reached.insert(std::ptr::from_ref(row));
            tables_reached.insert(std::ptr::from_ref(table));
        }
        for table in ALL {
            for row in table.ranges {
                assert!(
                    rows_reached.contains(&std::ptr::from_ref(row)),
                    "{} / {} is no reading's",
                    table.name,
                    row.label
                );
            }
        }
        assert_eq!(tables_reached.len(), ALL.len(), "a table is no reading's");
    }

    /// One first figure per table, from the verified transcription, so a
    /// swapped table or model column fails.
    #[test]
    fn each_table_keeps_its_first_figure() {
        crate::specs::assert_first_figures(
            ALL,
            &[
                ("DC Voltage", "60mV", None),
                ("AC Voltage", "60mV", None),
                ("DC Current", "600µA", Some("0.15%+5")),
                ("AC Current", "600µA", Some("0.5%+15")),
                ("AC+DC Voltage", "60mV", None),
                ("AUTO Voltage", "60mV", None),
                ("AC+DC Current", "600µA", None),
                ("AUTO Current", "600µA", None),
                ("Resistor", "60Ω", None),
                ("Capacitance", "60nF", Some("2.5%+30")),
                ("Frequency", "10Hz~60MHz", Some("0.01%+5")),
                (
                    "Temperature (°C)",
                    "-40°C~1000°C (Standard probe range -20°C~300°C)",
                    Some("1.0%+5°C"),
                ),
                ("Temperature (°F)", "-40°F~1832°F", Some("1.5%+5°F")),
                ("Continuity", "0Ω~1kΩ", Some("0.2%+5")),
                ("Diode", "0V~3.0V, 0Ω~1kΩ", Some("1%+5")),
                ("Power Meter", "6V~1000V × 600µA~10A", None),
            ],
        );
    }

    /// Every row's label, resolution and accuracy, and every function's
    /// table: swapping a range byte, a row's figure or a table mapping fails.
    #[test]
    fn sheets_match_verified_rows() {
        type Row = (&'static str, &'static str, Option<&'static str>);
        type Tables = &'static [(&'static str, &'static [Row])];
        let expected: Tables = &[
            (
                "DC Voltage",
                &[
                    ("60mV", "0.001mV", None),
                    ("600mV", "0.01mV", Some("0.03%+5")),
                    ("6V", "0.0001V", Some("0.03%+5")),
                    ("60V", "0.001V", Some("0.03%+5")),
                    ("600V", "0.01V", Some("0.03%+5")),
                    ("1000V", "0.1V", Some("0.03%+5")),
                ],
            ),
            (
                "AC Voltage",
                &[
                    ("60mV", "0.001mV", None),
                    ("600mV", "0.01mV", Some("0.3%+15")),
                    ("6V", "0.0001V", Some("0.3%+15")),
                    ("60V", "0.001V", Some("0.3%+15")),
                    ("600V", "0.01V", Some("0.3%+15")),
                    ("1000V", "0.1V", Some("0.3%+15")),
                ],
            ),
            (
                "DC Current",
                &[
                    ("600µA", "0.01µA", Some("0.15%+5")),
                    ("6000µA", "0.1µA", Some("0.15%+5")),
                    ("60mA", "0.001mA", Some("0.15%+5")),
                    ("600mA", "0.01mA", Some("0.15%+5")),
                    ("6A", "0.0001A", Some("0.2%+5")),
                    ("10A", "0.001A", Some("0.2%+5")),
                ],
            ),
            (
                "AC Current",
                &[
                    ("600µA", "0.01µA", Some("0.5%+15")),
                    ("6000µA", "0.1µA", Some("0.5%+15")),
                    ("60mA", "0.001mA", Some("0.5%+15")),
                    ("600mA", "0.01mA", Some("0.5%+15")),
                    ("6A", "0.0001A", Some("0.75%+15")),
                    ("10A", "0.001A", Some("0.75%+15")),
                ],
            ),
            (
                "AC+DC Voltage",
                &[
                    ("60mV", "0.001mV", None),
                    ("600mV", "0.01mV", None),
                    ("6V", "0.0001V", None),
                    ("60V", "0.001V", None),
                    ("600V", "0.01V", None),
                    ("1000V", "0.1V", None),
                ],
            ),
            (
                "AUTO Voltage",
                &[
                    ("60mV", "0.001mV", None),
                    ("600mV", "0.01mV", None),
                    ("6V", "0.0001V", None),
                    ("60V", "0.001V", None),
                    ("600V", "0.01V", None),
                    ("1000V", "0.1V", None),
                ],
            ),
            (
                "AC+DC Current",
                &[
                    ("600µA", "0.01µA", None),
                    ("6000µA", "0.1µA", None),
                    ("60mA", "0.001mA", None),
                    ("600mA", "0.01mA", None),
                    ("6A", "0.0001A", None),
                    ("10A", "0.001A", None),
                ],
            ),
            (
                "AUTO Current",
                &[
                    ("600µA", "0.01µA", None),
                    ("6000µA", "0.1µA", None),
                    ("60mA", "0.001mA", None),
                    ("600mA", "0.01mA", None),
                    ("6A", "0.0001A", None),
                    ("10A", "0.001A", None),
                ],
            ),
            (
                "Resistor",
                &[
                    ("60Ω", "0.001Ω", None),
                    ("600Ω", "0.01Ω", Some("0.1%+5")),
                    ("6kΩ", "0.0001kΩ", Some("0.1%+5")),
                    ("60kΩ", "0.001kΩ", Some("0.1%+5")),
                    ("600kΩ", "0.01kΩ", Some("0.1%+5")),
                    ("6MΩ", "0.0001MΩ", Some("0.1%+5")),
                    ("60MΩ", "0.001MΩ", Some("0.2%+10")),
                    ("600MΩ", "0.1MΩ", None),
                ],
            ),
            (
                "Capacitance",
                &[
                    ("60nF", "0.01nF", Some("2.5%+30")),
                    ("600nF", "0.1nF", Some("2.5%+30")),
                    ("6µF", "0.001µF", Some("2.5%+30")),
                    ("60µF", "0.01µF", Some("2.5%+30")),
                    ("600µF", "0.1µF", Some("3.5%+30")),
                    ("6mF", "0.001mF", Some("3.5%+30")),
                    ("60mF", "0.001mF", Some("3.5%+30")),
                ],
            ),
            (
                "Frequency",
                &[("10Hz~60MHz", "0.001Hz~0.001MHz", Some("0.01%+5"))],
            ),
            (
                "Temperature (°C)",
                &[(
                    "-40°C~1000°C (Standard probe range -20°C~300°C)",
                    "0.1°C",
                    Some("1.0%+5°C"),
                )],
            ),
            (
                "Temperature (°F)",
                &[("-40°F~1832°F", "0.1°F", Some("1.5%+5°F"))],
            ),
            ("Continuity", &[("0Ω~1kΩ", "0.01Ω", Some("0.2%+5"))]),
            ("Diode", &[("0V~3.0V, 0Ω~1kΩ", "0.0001V", Some("1%+5"))]),
            (
                "Power Meter",
                &[("6V~1000V × 600µA~10A", "0.0001mW~0.001kW", None)],
            ),
        ];
        for (name, rows) in expected {
            let table = ALL.iter().find(|t| t.name == *name).unwrap();
            let got: Vec<_> = table
                .ranges
                .iter()
                .map(|r| {
                    (
                        r.label,
                        r.spec.resolution,
                        r.spec.accuracy.first().map(|b| b.accuracy),
                    )
                })
                .collect();
            assert_eq!(got, *rows, "{name}");
        }
        for m in accepted_readings() {
            let f = Function::from_id(m.mode_raw).unwrap();
            let expected = match f {
                Function::DcV => "DC Voltage",
                Function::AcV => "AC Voltage",
                Function::AcDcV => "AC+DC Voltage",
                Function::AutoV => "AUTO Voltage",
                Function::DcA => "DC Current",
                Function::AcA => "AC Current",
                Function::AcDcA => "AC+DC Current",
                Function::AutoA => "AUTO Current",
                Function::Resistance => "Resistor",
                Function::Continuity => "Continuity",
                Function::Diode => "Diode",
                Function::Capacitance => "Capacitance",
                Function::Frequency => "Frequency",
                Function::Temperature if m.unit == "°F" => "Temperature (°F)",
                Function::Temperature => "Temperature (°C)",
                Function::Power => "Power Meter",
            };
            assert_eq!(table(&m).unwrap().name, expected, "{}", what(&m));
        }
    }

    /// A row resolves in the reading's unit's base unit; an empty or
    /// wrong-quantity resolution fails here. The exact prefix is pinned in
    /// `sheets_match_verified_rows`.
    #[test]
    fn rows_resolve_in_the_readings_unit() {
        for m in accepted_readings() {
            let Some(row) = row(&m) else {
                continue;
            };
            let unit = row
                .spec
                .resolution
                .trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
            let unit = unit.split('~').next().unwrap_or(unit);
            assert_eq!(
                si_prefix(unit).0,
                si_prefix(&m.unit).0,
                "{}: row {} resolves in {}",
                what(&m),
                row.label,
                row.spec.resolution
            );
        }
    }

    /// The range byte, label and accuracy at the boundaries where the
    /// manual's accuracy bands change, and the opendm40-only rows.
    #[test]
    fn range_bands_keep_their_boundaries() {
        let accuracy = |f: Function, rung: &str| -> Option<&'static str> {
            let p = reply(&format!("{} {rung}", f.scpi_word()), "C", "+1.000000E+00");
            let m = proto().parse_payload(&p).unwrap();
            proto().spec_info(&m)?.accuracy.first().map(|b| b.accuracy)
        };
        assert_eq!(accuracy(Function::DcV, "0.06"), None);
        assert_eq!(accuracy(Function::DcV, "0.6"), Some("0.03%+5"));
        assert_eq!(accuracy(Function::AcV, "600"), Some("0.3%+15"));
        assert_eq!(accuracy(Function::DcA, "0.6"), Some("0.15%+5"));
        assert_eq!(accuracy(Function::DcA, "6"), Some("0.2%+5"));
        assert_eq!(accuracy(Function::AcA, "0.6"), Some("0.5%+15"));
        assert_eq!(accuracy(Function::AcA, "6"), Some("0.75%+15"));
        assert_eq!(accuracy(Function::Resistance, "60"), None);
        assert_eq!(accuracy(Function::Resistance, "600"), Some("0.1%+5"));
        assert_eq!(accuracy(Function::Resistance, "6e7"), Some("0.2%+10"));
        assert_eq!(accuracy(Function::Resistance, "6e8"), None);
        assert_eq!(accuracy(Function::Capacitance, "6e-8"), Some("2.5%+30"));
        assert_eq!(accuracy(Function::Capacitance, "6e-5"), Some("2.5%+30"));
        assert_eq!(accuracy(Function::Capacitance, "6e-4"), Some("3.5%+30"));
        assert_eq!(accuracy(Function::AcDcV, "6"), None);
        assert_eq!(accuracy(Function::AutoA, "6"), None);
    }

    /// One replay through `Dmm::request_measurement` reaches the spec.
    #[test]
    fn a_replayed_reading_carries_its_specs() {
        let entry = crate::protocol::registry::find_device("opendm40").unwrap();
        let cable = crate::transport::mock::MockTransport::new(vec![reply(
            "RES +6.000000E+02,+1.000000E-01",
            "C",
            "+4.701230E+02",
        )]);
        let mut dmm = crate::Dmm::new(cable, (entry.new_protocol)()).unwrap();
        let m = dmm.request_measurement().unwrap();
        let spec = m.spec.expect("a row");
        assert_eq!(spec.resolution, "0.01Ω");
        assert_eq!(spec.accuracy[0].accuracy, "0.1%+5");
        let mode = m.mode_spec.expect("mode data");
        assert_eq!(
            mode.overload_protection,
            Some("CAT IV 600V / CAT III 1000V")
        );
    }
}
