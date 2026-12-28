//! Specification data for the CMS061 and CMS101 clamp meters (UNI-T UT217A
//! and UT217B), and for the CM2100B clamp meter.
//!
//! The CMS tables are transcribed from each meter's user manual (V1.0.4, Sep.
//! 2025), the multimeter specification table on PDF pages 35-36 (printed
//! 30-31), with values as printed but for the typesetting slip noted where it
//! is. The two tables differ only in the top current range, 600A against
//! 1000A, so the meters share every other table. The CMS101's figures are
//! from its own manual: no CMS101 has been run against them. The table gives
//! no input impedance or overload protection. Cross-checked against UNI-T's
//! UT217 manual: where it prints another range or resolution, a comment says
//! so and the row keeps OWON's; one accuracy cell the OWON manuals leave
//! blank takes the UT217 manual's figure. The notes are short app notes
//! condensed from the table's remarks, the same for both. The Diode and
//! On-Off rows give no accuracy: the manual's cell is a remark, carried as a
//! note.
//!
//! The CM2100B's tables are transcribed from its user manual (V1.0.3, Jan.
//! 2026), the specification table on PDF pages 32-33 (printed 29-30), with
//! the typesetting slips noted where they are. Three things come from
//! elsewhere, each with a comment at its place: the current ranges are
//! labelled as the meter shows them, one digit shorter than printed, as the
//! manual's own resolution column and OWON's product page have them; the
//! capacitance accuracy the manual leaves blank past its page break is the
//! product page's; and the voltage tables' input impedance is the manual's
//! Characteristics list's, which names no function. The notes are short app
//! notes condensed from the table's remarks. The manual has no Diode or
//! On-Off table. Rows for ranges no capture has shown rest on the printed
//! prefix and point: a reading that shows another takes its table's mode
//! data only.
//!
//! A row's `range` is the reading's range byte, `range_raw`: the function
//! word's prefix code shifted left three and its decimal-point code (spec
//! §10.3, §6.1, §6.3, §6.4), the same byte in both frames. A printed range
//! gives both as its unit's prefix and the digits after its point: 200.00mV
//! is prefix m, code 3, and 2 digits, 0x1A. So OL keeps its range's row where
//! the reading word says OL (spec §10.4), and has none where the
//! decimal-point code does, as it always does in a 6-byte frame (spec §6.4).

use super::decode::function;
use super::model::{self, Model};
use crate::measurement::Measurement;
use crate::specs::{AccuracyBand, ModeSpecInfo, ModeSpecs, RangeSpec, SpecInfo};

/// What a table specifies. A model's tables are found by it: the titles
/// are each manual's own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    DcVoltage,
    AcVoltage,
    DcCurrent,
    AcCurrent,
    InrushCurrent,
    Resistance,
    Capacitance,
    Frequency,
    DutyCycle,
    Diode,
    OnOff,
}

/// A model's tables, in manual order, each with what it specifies.
pub(crate) type Tables = &'static [(Kind, &'static ModeSpecs)];

/// The CMS manuals' table titles.
mod name {
    pub(super) const DC_VOLTAGE: &str = "DC Voltage (V)";
    pub(super) const AC_VOLTAGE: &str = "AC Voltage (V)";
    pub(super) const DC_CURRENT: &str = "DC Current (A)";
    pub(super) const AC_CURRENT: &str = "AC Current (A)";
    pub(super) const INRUSH_CURRENT: &str = "Inrush Current(A)";
    pub(super) const RESISTANCE: &str = "Resistance(Ω)";
    pub(super) const CAPACITANCE: &str = "Capacitance(F)";
    pub(super) const FREQUENCY: &str = "Frequency (Hz)";
    pub(super) const DUTY_CYCLE: &str = "Duty Cycle (%)";
    pub(super) const DIODE: &str = "Diode";
    pub(super) const ON_OFF: &str = "On-Off";
}

/// The CMS061's tables, in manual order.
static CMS061_TABLES: Tables = &[
    (Kind::DcVoltage, &DC_VOLTAGE),
    (Kind::AcVoltage, &AC_VOLTAGE),
    (Kind::DcCurrent, &DC_CURRENT_600A),
    (Kind::AcCurrent, &AC_CURRENT_600A),
    (Kind::InrushCurrent, &INRUSH_CURRENT_600A),
    (Kind::Resistance, &RESISTANCE),
    (Kind::Capacitance, &CAPACITANCE),
    (Kind::Frequency, &FREQUENCY),
    (Kind::DutyCycle, &DUTY_CYCLE),
    (Kind::Diode, &DIODE),
    (Kind::OnOff, &ON_OFF),
];

/// The CMS101's tables, in manual order.
static CMS101_TABLES: Tables = &[
    (Kind::DcVoltage, &DC_VOLTAGE),
    (Kind::AcVoltage, &AC_VOLTAGE),
    (Kind::DcCurrent, &DC_CURRENT_1000A),
    (Kind::AcCurrent, &AC_CURRENT_1000A),
    (Kind::InrushCurrent, &INRUSH_CURRENT_1000A),
    (Kind::Resistance, &RESISTANCE),
    (Kind::Capacitance, &CAPACITANCE),
    (Kind::Frequency, &FREQUENCY),
    (Kind::DutyCycle, &DUTY_CYCLE),
    (Kind::Diode, &DIODE),
    (Kind::OnOff, &ON_OFF),
];

/// The CM2100B's tables, in manual order. Its manual has no Diode or On-Off
/// table.
static CM2100B_TABLES: Tables = &[
    (Kind::DcVoltage, &CM2100B_DC_VOLTAGE),
    (Kind::AcVoltage, &CM2100B_AC_VOLTAGE),
    (Kind::DcCurrent, &CM2100B_DC_CURRENT),
    (Kind::AcCurrent, &CM2100B_AC_CURRENT),
    (Kind::Resistance, &CM2100B_RESISTANCE),
    (Kind::Capacitance, &CM2100B_CAPACITANCE),
    (Kind::Frequency, &CM2100B_FREQUENCY),
    (Kind::DutyCycle, &CM2100B_DUTY_CYCLE),
];

/// `model`'s tables, in manual order; none for a model whose manual's
/// tables are not here.
pub(crate) fn for_model(model: &Model) -> Tables {
    if model.code == model::CMS061.code {
        CMS061_TABLES
    } else if model.code == model::CMS101.code {
        CMS101_TABLES
    } else if model.code == model::CM2100B.code {
        CM2100B_TABLES
    } else {
        &[]
    }
}

/// The kind of table reading `m` takes, by its function code and the mode
/// the status word makes of it (spec §6.2, §6.6, §10.6). `None` for the
/// readings no manual gives a table: the scope, NCV, the functions the
/// meters have no position for, LPF and Peak, and inrush on another function
/// than AC A. REL, MAX, MIN and HOLD keep the function's table.
fn kind(m: &Measurement) -> Option<Kind> {
    let code = u8::try_from(m.mode_raw).ok()?;
    Some(match (code, m.mode.as_ref()) {
        (function::DC_V, "DC V" | "DC mV") => Kind::DcVoltage,
        (function::AC_V, "AC V" | "AC mV") => Kind::AcVoltage,
        (function::DC_A, "DC A") => Kind::DcCurrent,
        (function::AC_A, "AC A") => Kind::AcCurrent,
        // The inrush key on the A position: AC A with the status word's
        // inrush bit.
        (function::AC_A, "Inrush") => Kind::InrushCurrent,
        (function::OHMS, "Ω") => Kind::Resistance,
        (function::CAPACITANCE, "Capacitance") => Kind::Capacitance,
        // Hz at the Hz position, and in the large digits beside the AC
        // reading at the V and A positions: one table for both.
        (function::HZ, "Hz") => Kind::Frequency,
        (function::DUTY, "Duty %") => Kind::DutyCycle,
        (function::DIODE, "Diode") => Kind::Diode,
        (function::CONTINUITY, "Continuity") => Kind::OnOff,
        _ => return None,
    })
}

/// The table in `tables`, a model's list, that reading `m` takes: none for
/// a kind the list lacks, such as the CM2100B's diode.
pub(super) fn table(tables: Tables, m: &Measurement) -> Option<&'static ModeSpecs> {
    let kind = kind(m)?;
    tables.iter().find(|(k, _)| *k == kind).map(|(_, t)| *t)
}

/// The row of reading `m` in its table: the one for its range byte. `None`
/// for a prefix and point no printed range has, such as 0.000 Hz.
pub(super) fn row(tables: Tables, m: &Measurement) -> Option<&'static RangeSpec> {
    table(tables, m)?.row(m.range_raw)
}

static DC_VOLTAGE: ModeSpecs = ModeSpecs {
    name: name::DC_VOLTAGE,
    page: 35,
    ranges: &[
        RangeSpec {
            range: Some(0x1B),
            label: "20.000mV",
            spec: SpecInfo {
                resolution: "0.001mV",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.1%+20",
                }],
            },
        },
        RangeSpec {
            range: Some(0x1A),
            label: "200.00mV",
            spec: SpecInfo {
                resolution: "0.01mV",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.1%+6",
                }],
            },
        },
        RangeSpec {
            range: Some(0x24),
            label: "2.0000V",
            spec: SpecInfo {
                resolution: "0.0001V",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.1%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(0x23),
            label: "20.000V",
            spec: SpecInfo {
                resolution: "0.001V",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.1%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(0x22),
            label: "200.00V",
            spec: SpecInfo {
                resolution: "0.01V",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.1%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(0x21),
            label: "1000.0V",
            spec: SpecInfo {
                resolution: "0.1V",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.15%+5",
                }],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: None,
        notes: &["Accuracy valid 5%–100% of range"],
    },
};

static AC_VOLTAGE: ModeSpecs = ModeSpecs {
    name: name::AC_VOLTAGE,
    page: 35,
    ranges: &[
        RangeSpec {
            range: Some(0x1A),
            label: "200.00mV",
            spec: SpecInfo {
                // Printed "0.01 mV".
                resolution: "0.01mV",
                accuracy: &[AccuracyBand {
                    freq_range: Some("40Hz–1000Hz"),
                    accuracy: "0.6%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x24),
            label: "2.0000V",
            spec: SpecInfo {
                resolution: "0.0001V",
                accuracy: &[AccuracyBand {
                    freq_range: Some("40Hz–1000Hz"),
                    accuracy: "0.6%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x23),
            label: "20.000V",
            spec: SpecInfo {
                resolution: "0.001V",
                accuracy: &[AccuracyBand {
                    freq_range: Some("40Hz–1000Hz"),
                    accuracy: "0.6%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x22),
            label: "200.00V",
            spec: SpecInfo {
                resolution: "0.01V",
                accuracy: &[AccuracyBand {
                    freq_range: Some("40Hz–1000Hz"),
                    accuracy: "0.6%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x21),
            label: "1000.0V",
            spec: SpecInfo {
                resolution: "0.1V",
                accuracy: &[AccuracyBand {
                    freq_range: Some("40Hz–1000Hz"),
                    accuracy: "0.8%+10",
                }],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: None,
        notes: &["Accuracy valid 10%–100% of range"],
    },
};

static DC_CURRENT_600A: ModeSpecs = ModeSpecs {
    name: name::DC_CURRENT,
    page: 35,
    ranges: &[
        RangeSpec {
            range: Some(0x22),
            label: "20.00A",
            spec: SpecInfo {
                resolution: "0.01A",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "2.0%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x21),
            label: "200.0A",
            spec: SpecInfo {
                resolution: "0.1A",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "2.0%+5",
                }],
            },
        },
        // The UT217 manual prints 600.0A at 0.1A.
        RangeSpec {
            range: Some(0x20),
            label: "600A",
            spec: SpecInfo {
                resolution: "1A",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "2.0%+5",
                }],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: None,
        notes: &["Accuracy valid 5%–100% of range"],
    },
};

static AC_CURRENT_600A: ModeSpecs = ModeSpecs {
    name: name::AC_CURRENT,
    page: 35,
    ranges: &[
        RangeSpec {
            range: Some(0x22),
            label: "20.00A",
            spec: SpecInfo {
                resolution: "0.01A",
                accuracy: &[AccuracyBand {
                    freq_range: Some("40Hz–1000Hz"),
                    accuracy: "3.0%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x21),
            label: "200.0A",
            spec: SpecInfo {
                resolution: "0.1A",
                accuracy: &[AccuracyBand {
                    freq_range: Some("40Hz–1000Hz"),
                    accuracy: "2.5%+5",
                }],
            },
        },
        // The UT217 manual prints 600.0A at 0.1A.
        RangeSpec {
            range: Some(0x20),
            label: "600A",
            spec: SpecInfo {
                resolution: "1A",
                accuracy: &[AccuracyBand {
                    freq_range: Some("40Hz–1000Hz"),
                    accuracy: "2.5%+5",
                }],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: None,
        notes: &["Accuracy valid 10%–100% of range"],
    },
};

static INRUSH_CURRENT_600A: ModeSpecs = ModeSpecs {
    name: name::INRUSH_CURRENT,
    page: 35,
    ranges: &[
        RangeSpec {
            range: Some(0x22),
            label: "20.00A",
            spec: SpecInfo {
                resolution: "0.01A",
                accuracy: &[AccuracyBand {
                    freq_range: Some("40Hz–1000Hz"),
                    accuracy: "10.0%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x21),
            label: "200.0A",
            spec: SpecInfo {
                resolution: "0.1A",
                accuracy: &[AccuracyBand {
                    freq_range: Some("40Hz–1000Hz"),
                    accuracy: "10.0%+10",
                }],
            },
        },
        // The UT217 manual prints 600.0A at 0.1A.
        RangeSpec {
            range: Some(0x20),
            label: "600A",
            spec: SpecInfo {
                resolution: "1A",
                accuracy: &[AccuracyBand {
                    freq_range: Some("40Hz–1000Hz"),
                    accuracy: "10.0%+10",
                }],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: None,
        notes: &[],
    },
};

static DC_CURRENT_1000A: ModeSpecs = ModeSpecs {
    name: name::DC_CURRENT,
    page: 35,
    ranges: &[
        RangeSpec {
            range: Some(0x22),
            label: "20.00A",
            spec: SpecInfo {
                resolution: "0.01A",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "2.0%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x21),
            label: "200.0A",
            spec: SpecInfo {
                resolution: "0.1A",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "2.0%+5",
                }],
            },
        },
        // The UT217 manual prints 1000.0A at 0.1A.
        RangeSpec {
            range: Some(0x20),
            label: "1000A",
            spec: SpecInfo {
                resolution: "1A",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "2.0%+5",
                }],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: None,
        notes: &["Accuracy valid 5%–100% of range"],
    },
};

static AC_CURRENT_1000A: ModeSpecs = ModeSpecs {
    name: name::AC_CURRENT,
    page: 35,
    ranges: &[
        RangeSpec {
            range: Some(0x22),
            label: "20.00A",
            spec: SpecInfo {
                resolution: "0.01A",
                accuracy: &[AccuracyBand {
                    freq_range: Some("40Hz–1000Hz"),
                    accuracy: "3.0%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x21),
            label: "200.0A",
            spec: SpecInfo {
                resolution: "0.1A",
                accuracy: &[AccuracyBand {
                    freq_range: Some("40Hz–1000Hz"),
                    accuracy: "2.5%+5",
                }],
            },
        },
        // The UT217 manual prints 1000.0A at 0.1A.
        RangeSpec {
            range: Some(0x20),
            label: "1000A",
            spec: SpecInfo {
                resolution: "1A",
                accuracy: &[AccuracyBand {
                    freq_range: Some("40Hz–1000Hz"),
                    accuracy: "2.5%+5",
                }],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: None,
        notes: &["Accuracy valid 10%–100% of range"],
    },
};

static INRUSH_CURRENT_1000A: ModeSpecs = ModeSpecs {
    name: name::INRUSH_CURRENT,
    page: 35,
    ranges: &[
        RangeSpec {
            range: Some(0x22),
            label: "20.00A",
            spec: SpecInfo {
                resolution: "0.01A",
                accuracy: &[AccuracyBand {
                    freq_range: Some("40Hz–1000Hz"),
                    accuracy: "10.0%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x21),
            label: "200.0A",
            spec: SpecInfo {
                resolution: "0.1A",
                accuracy: &[AccuracyBand {
                    freq_range: Some("40Hz–1000Hz"),
                    accuracy: "10.0%+10",
                }],
            },
        },
        // The UT217 manual prints 1000.0A at 0.1A.
        RangeSpec {
            range: Some(0x20),
            label: "1000A",
            spec: SpecInfo {
                resolution: "1A",
                accuracy: &[AccuracyBand {
                    freq_range: Some("40Hz–1000Hz"),
                    accuracy: "10.0%+10",
                }],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: None,
        notes: &[],
    },
};

static RESISTANCE: ModeSpecs = ModeSpecs {
    name: name::RESISTANCE,
    page: 35,
    ranges: &[
        RangeSpec {
            range: Some(0x22),
            label: "200.00Ω",
            spec: SpecInfo {
                resolution: "0.01Ω",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.8%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x2C),
            label: "2.0000kΩ",
            spec: SpecInfo {
                resolution: "0.0001kΩ",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.3%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x2B),
            label: "20.000kΩ",
            spec: SpecInfo {
                resolution: "0.001kΩ",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.3%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x2A),
            label: "200.00kΩ",
            spec: SpecInfo {
                resolution: "0.01kΩ",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.3%+10",
                }],
            },
        },
        // The OWON manual prints this accuracy cell blank; the figure is the
        // UT217 manual's, which merges it across 2.0000kΩ–2.0000MΩ.
        RangeSpec {
            range: Some(0x34),
            label: "2.0000MΩ",
            spec: SpecInfo {
                resolution: "0.0001MΩ",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.3%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x33),
            label: "20.000MΩ",
            spec: SpecInfo {
                resolution: "0.001MΩ",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.5%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(0x32),
            label: "100.00MΩ",
            spec: SpecInfo {
                resolution: "0.01MΩ",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "5.0%+10",
                }],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: None,
        notes: &["Allow for the test leads' own resistance and reactance"],
    },
};

static CAPACITANCE: ModeSpecs = ModeSpecs {
    name: name::CAPACITANCE,
    page: 36,
    ranges: &[
        RangeSpec {
            range: Some(0x0B),
            label: "2.000nF",
            spec: SpecInfo {
                resolution: "0.001nF",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "5.0%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x0A),
            label: "20.00nF",
            spec: SpecInfo {
                resolution: "0.01nF",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "3.0%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x09),
            label: "200.0nF",
            spec: SpecInfo {
                resolution: "0.1nF",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "3.0%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x13),
            label: "2.000µF",
            spec: SpecInfo {
                resolution: "0.001µF",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "3.0%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x12),
            label: "20.00µF",
            spec: SpecInfo {
                resolution: "0.01µF",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "3.0%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x11),
            label: "200.0µF",
            spec: SpecInfo {
                resolution: "0.1µF",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "3.0%+10",
                }],
            },
        },
        // The UT217 manual prints 2.000mF at 0.001mF.
        RangeSpec {
            range: Some(0x10),
            label: "2000µF",
            spec: SpecInfo {
                resolution: "1µF",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "3.0%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x1A),
            label: "20.00mF",
            spec: SpecInfo {
                resolution: "0.01mF",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "3.0%+10",
                }],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: None,
        notes: &[
            "Accuracy valid 5%–100% of range",
            "Allow for the test leads' own resistance and reactance",
            "20.00mF range: measurement takes >30s",
        ],
    },
};

static FREQUENCY: ModeSpecs = ModeSpecs {
    name: name::FREQUENCY,
    page: 36,
    ranges: &[
        RangeSpec {
            range: Some(0x22),
            label: "200.00Hz",
            spec: SpecInfo {
                resolution: "0.01Hz",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.1%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(0x2C),
            label: "2.0000kHz",
            spec: SpecInfo {
                resolution: "0.0001kHz",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.1%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(0x2B),
            label: "20.000kHz",
            spec: SpecInfo {
                resolution: "0.001kHz",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.1%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(0x2A),
            label: "200.00kHz",
            spec: SpecInfo {
                resolution: "0.01kHz",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.1%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(0x34),
            label: "2.0000MHz",
            spec: SpecInfo {
                resolution: "0.0001MHz",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.1%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(0x33),
            label: "20.000MHz",
            spec: SpecInfo {
                resolution: "0.001MHz",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.1%+5",
                }],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: None,
        notes: &[
            "Typical waveform: square or sine",
            "Input 1Hz–20MHz: ≥1V rms",
        ],
    },
};

static DUTY_CYCLE: ModeSpecs = ModeSpecs {
    name: name::DUTY_CYCLE,
    page: 36,
    ranges: &[RangeSpec {
        range: Some(0x21),
        label: "0.1%-99.9%",
        spec: SpecInfo {
            resolution: "0.10%",
            accuracy: &[
                AccuracyBand {
                    freq_range: Some("Typical: Vrms=1 V, f=100Hz"),
                    accuracy: "1.2%+3",
                },
                AccuracyBand {
                    freq_range: Some("≥1 kHz"),
                    accuracy: "2.5%+10",
                },
            ],
        },
    }],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: None,
        notes: &["Typical waveform: square"],
    },
};

static DIODE: ModeSpecs = ModeSpecs {
    name: name::DIODE,
    page: 36,
    ranges: &[RangeSpec {
        range: Some(0x24),
        label: "3.0000V",
        spec: SpecInfo {
            resolution: "0.0001V",
            accuracy: &[],
        },
    }],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: None,
        notes: &["Open circuit 3.2V"],
    },
};

static ON_OFF: ModeSpecs = ModeSpecs {
    name: name::ON_OFF,
    page: 36,
    ranges: &[RangeSpec {
        range: Some(0x21),
        label: "0~200.0Ω",
        spec: SpecInfo {
            resolution: "0.1Ω",
            accuracy: &[],
        },
    }],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: None,
        notes: &["Beeps <50Ω", "Shows OL above 200.0Ω"],
    },
};

static CM2100B_DC_VOLTAGE: ModeSpecs = ModeSpecs {
    name: "DC Voltage(V)",
    page: 32,
    ranges: &[
        RangeSpec {
            range: Some(0x1A),
            label: "200.00mV",
            spec: SpecInfo {
                resolution: "0.01mV",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.7%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x24),
            label: "2.0000V",
            spec: SpecInfo {
                resolution: "0.0001V",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.5%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(0x23),
            label: "20.000V",
            spec: SpecInfo {
                resolution: "0.001V",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.5%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(0x22),
            label: "200.00V",
            spec: SpecInfo {
                resolution: "0.01V",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.5%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(0x21),
            label: "600.0V",
            spec: SpecInfo {
                resolution: "0.1V",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.5%+5",
                }],
            },
        },
    ],
    mode: ModeSpecInfo {
        // From the manual's Characteristics list (PDF p.34), which names no
        // function.
        input_impedance: Some("≥10MΩ"),
        overload_protection: None,
        notes: &[],
    },
};

static CM2100B_AC_VOLTAGE: ModeSpecs = ModeSpecs {
    name: "AC Voltage(V)",
    page: 32,
    ranges: &[
        RangeSpec {
            range: Some(0x24),
            label: "2.0000V",
            spec: SpecInfo {
                resolution: "0.0001V",
                accuracy: &[
                    AccuracyBand {
                        freq_range: Some("40Hz–1000Hz"),
                        accuracy: "0.8%+10",
                    },
                    AccuracyBand {
                        freq_range: Some("VFC mode"),
                        accuracy: "4%+3",
                    },
                ],
            },
        },
        RangeSpec {
            range: Some(0x23),
            label: "20.000V",
            spec: SpecInfo {
                resolution: "0.001V",
                accuracy: &[
                    AccuracyBand {
                        freq_range: Some("40Hz–1000Hz"),
                        accuracy: "0.8%+10",
                    },
                    AccuracyBand {
                        freq_range: Some("VFC mode"),
                        accuracy: "4%+3",
                    },
                ],
            },
        },
        RangeSpec {
            range: Some(0x22),
            label: "200.00V",
            spec: SpecInfo {
                resolution: "0.01V",
                accuracy: &[
                    AccuracyBand {
                        freq_range: Some("40Hz–1000Hz"),
                        accuracy: "0.8%+10",
                    },
                    AccuracyBand {
                        freq_range: Some("VFC mode"),
                        accuracy: "4%+3",
                    },
                ],
            },
        },
        RangeSpec {
            range: Some(0x21),
            label: "600.0V",
            spec: SpecInfo {
                resolution: "0.1V",
                accuracy: &[
                    AccuracyBand {
                        freq_range: Some("40Hz–1000Hz"),
                        accuracy: "0.8%+10",
                    },
                    AccuracyBand {
                        freq_range: Some("VFC mode"),
                        accuracy: "4%+3",
                    },
                ],
            },
        },
    ],
    mode: ModeSpecInfo {
        // From the manual's Characteristics list (PDF p.34), which names no
        // function.
        input_impedance: Some("≥10MΩ"),
        overload_protection: None,
        notes: &["Accuracy valid 5%–100% of range"],
    },
};

static CM2100B_DC_CURRENT: ModeSpecs = ModeSpecs {
    name: "DC Current(A)",
    page: 32,
    ranges: &[
        // The manual prints the current ranges with one digit more than its
        // resolution column: 2.0000A, 20.000A, 100.00A. The meter sends and
        // shows 2.000A, 20.00A and 100.0A, as OWON's product page prints them,
        // so the labels are the meter's and the rows key on its byte.
        // Printed "2.0000A".
        RangeSpec {
            range: Some(0x23),
            label: "2.000A",
            spec: SpecInfo {
                resolution: "0.001A",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "2%+8",
                }],
            },
        },
        // Printed "20.000A".
        RangeSpec {
            range: Some(0x22),
            label: "20.00A",
            spec: SpecInfo {
                resolution: "0.01A",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "2%+3",
                }],
            },
        },
        // Printed "100.00A".
        RangeSpec {
            range: Some(0x21),
            label: "100.0A",
            spec: SpecInfo {
                resolution: "0.1A",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "2%+3",
                }],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: None,
        notes: &["2A function: read once the display is stable"],
    },
};

static CM2100B_AC_CURRENT: ModeSpecs = ModeSpecs {
    name: "AC Current(A)",
    page: 32,
    ranges: &[
        // The labels are the meter's, as in the DC current table.
        // Printed "2.0000A".
        RangeSpec {
            range: Some(0x23),
            label: "2.000A",
            spec: SpecInfo {
                resolution: "0.001A",
                accuracy: &[
                    AccuracyBand {
                        freq_range: Some("40Hz–1000Hz"),
                        accuracy: "3%+10",
                    },
                    AccuracyBand {
                        freq_range: Some("VFC mode"),
                        accuracy: "4%+10",
                    },
                ],
            },
        },
        // Printed "20.000A".
        RangeSpec {
            range: Some(0x22),
            label: "20.00A",
            spec: SpecInfo {
                resolution: "0.01A",
                accuracy: &[
                    AccuracyBand {
                        freq_range: Some("40Hz–1000Hz"),
                        accuracy: "2.5%+5",
                    },
                    AccuracyBand {
                        freq_range: Some("VFC mode"),
                        accuracy: "4%+10",
                    },
                ],
            },
        },
        // Printed "100.00A".
        RangeSpec {
            range: Some(0x21),
            label: "100.0A",
            spec: SpecInfo {
                resolution: "0.1A",
                accuracy: &[
                    AccuracyBand {
                        freq_range: Some("40Hz–1000Hz"),
                        accuracy: "2.5%+5",
                    },
                    AccuracyBand {
                        freq_range: Some("VFC mode"),
                        accuracy: "4%+10",
                    },
                ],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: None,
        notes: &[
            "Accuracy valid 5%–100% of range",
            "2A function: read once the display is stable",
        ],
    },
};

static CM2100B_RESISTANCE: ModeSpecs = ModeSpecs {
    name: "Resistance (Ω)",
    page: 32,
    ranges: &[
        RangeSpec {
            range: Some(0x22),
            label: "200.00Ω",
            spec: SpecInfo {
                resolution: "0.01Ω",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.8%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x2C),
            label: "2.0000kΩ",
            spec: SpecInfo {
                resolution: "0.0001kΩ",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.5%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x2B),
            label: "20.000kΩ",
            spec: SpecInfo {
                resolution: "0.001kΩ",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.5%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x2A),
            label: "200.00kΩ",
            spec: SpecInfo {
                // Printed "0.01KΩ".
                resolution: "0.01kΩ",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.5%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x34),
            label: "2.0000MΩ",
            spec: SpecInfo {
                resolution: "0.0001MΩ",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.5%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x33),
            label: "20.000MΩ",
            spec: SpecInfo {
                resolution: "0.001MΩ",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "1%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x32),
            label: "200.00MΩ",
            spec: SpecInfo {
                resolution: "0.01MΩ",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "5.0%+10",
                }],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: None,
        notes: &["Allow for the test leads' own resistance"],
    },
};

static CM2100B_CAPACITANCE: ModeSpecs = ModeSpecs {
    name: "Capacitance(F)",
    page: 32,
    ranges: &[
        RangeSpec {
            range: Some(0x0B),
            label: "2.000nF",
            spec: SpecInfo {
                resolution: "0.001nF",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "4.0%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x0A),
            label: "20.00nF",
            spec: SpecInfo {
                resolution: "0.01nF",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "3.0%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x09),
            label: "200.0nF",
            spec: SpecInfo {
                resolution: "0.1nF",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "3.0%+10",
                }],
            },
        },
        // The manual's accuracy cell is blank from here to 20.00mF: its
        // merged cell ends with the page at 200.0nF. The figure is OWON's
        // product page's, which gives it for 20.00nF–20.00mF.
        RangeSpec {
            range: Some(0x13),
            label: "2.000µF",
            spec: SpecInfo {
                // Printed "0.001uF".
                resolution: "0.001µF",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "3.0%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x12),
            label: "20.00µF",
            spec: SpecInfo {
                // Printed "0.01uF".
                resolution: "0.01µF",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "3.0%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x11),
            label: "200.0µF",
            spec: SpecInfo {
                // Printed "0.1uF".
                resolution: "0.1µF",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "3.0%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x1B),
            label: "2.000mF",
            spec: SpecInfo {
                resolution: "0.001mF",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "3.0%+10",
                }],
            },
        },
        RangeSpec {
            range: Some(0x1A),
            label: "20.00mF",
            spec: SpecInfo {
                resolution: "0.01mF",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "3.0%+10",
                }],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: None,
        notes: &[
            "Accuracy valid 5%–100% of range",
            "Allow for the test leads' own resistance",
            "20.00mF range: measurement takes >30s",
        ],
    },
};

static CM2100B_FREQUENCY: ModeSpecs = ModeSpecs {
    name: "Frequency (Hz)",
    page: 33,
    ranges: &[
        RangeSpec {
            range: Some(0x22),
            label: "200.00Hz",
            spec: SpecInfo {
                resolution: "0.01Hz",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.1%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(0x2C),
            label: "2.0000kHz",
            spec: SpecInfo {
                resolution: "0.0001kHz",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.1%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(0x2B),
            label: "20.000kHz",
            spec: SpecInfo {
                resolution: "0.001kHz",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.1%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(0x2A),
            label: "200.00kHz",
            spec: SpecInfo {
                resolution: "0.01kHz",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.1%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(0x34),
            label: "2.0000MHz",
            spec: SpecInfo {
                resolution: "0.0001MHz",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.1%+5",
                }],
            },
        },
        RangeSpec {
            range: Some(0x33),
            label: "20.000MHz",
            spec: SpecInfo {
                resolution: "0.001MHz",
                accuracy: &[AccuracyBand {
                    freq_range: None,
                    accuracy: "0.1%+5",
                }],
            },
        },
    ],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: None,
        notes: &[
            "Typical waveform: rectangular or sine",
            "Input 1Hz–20MHz: ≥1V rms",
        ],
    },
};

static CM2100B_DUTY_CYCLE: ModeSpecs = ModeSpecs {
    name: "Duty Cycle(%)",
    page: 33,
    ranges: &[RangeSpec {
        range: Some(0x21),
        label: "0.1%-99.9%",
        spec: SpecInfo {
            resolution: "0.1%",
            accuracy: &[
                AccuracyBand {
                    freq_range: Some("Typical Value:Vrms=1V,f=1kHz"),
                    accuracy: "1.2%+3",
                },
                AccuracyBand {
                    freq_range: Some("≥1kHz"),
                    accuracy: "2.5%+3",
                },
            ],
        },
    }],
    mode: ModeSpecInfo {
        input_impedance: None,
        overload_protection: None,
        notes: &["Typical waveform: rectangular"],
    },
};

#[cfg(test)]
mod tests {
    use super::super::decode::{self, AUTO, HOLD, LOW_BATTERY, MAX, MIN, REL};
    use super::super::decode15::tests::{frame, g24};
    use super::super::decode15::{self, AC, DC, INRUSH, LPF, OSC, PEAK, USB, code};
    use super::super::model::{CM2100B, CMS061, CMS101, FrameKind, MODELS, OW69B};
    use super::*;
    use crate::protocol::test_support::hex;
    use crate::protocol::{capture_reports, golden_readings, registry};
    use crate::transform::si_prefix;
    use crate::transport::mock::MockTransport;
    use std::collections::HashSet;

    /// The models with tables. A frame names no model (spec §6.1, §10.2):
    /// each model's are decoded as its own.
    const SHEETED: [&Model; 3] = [&CMS061, &CMS101, &CM2100B];

    /// Why a reading has no row or no spec, and which readings that is.
    type Listed = (&'static str, fn(&Measurement) -> bool);

    /// The function codes the CMS manuals have a table for.
    const TABLED: [u8; 10] = [
        function::DC_V,
        function::AC_V,
        function::DC_A,
        function::AC_A,
        function::OHMS,
        function::CAPACITANCE,
        function::HZ,
        function::DUTY,
        function::DIODE,
        function::CONTINUITY,
    ];

    /// The function codes the CM2100B manual has a table for.
    const CM2100B_TABLED: [u8; 8] = [
        function::DC_V,
        function::AC_V,
        function::DC_A,
        function::AC_A,
        function::OHMS,
        function::CAPACITANCE,
        function::HZ,
        function::DUTY,
    ];

    /// The prefixes by prefix code (spec §6.3).
    const PREFIXES: [&str; 8] = ["p", "n", "µ", "m", "", "k", "M", "G"];

    fn code_of(m: &Measurement) -> u8 {
        u8::try_from(m.mode_raw).unwrap()
    }

    /// The decimal-point code (spec §6.4).
    fn point(m: &Measurement) -> u8 {
        m.range_raw & 0x07
    }

    /// The scope: its status bit, or its function codes (spec §9.4).
    fn scope(m: &Measurement) -> bool {
        m.screen_only || matches!(code_of(m), code::POWER_W | code::POWER_VA)
    }

    fn lpf_or_peak(m: &Measurement) -> bool {
        m.mode.starts_with("LPF ") || m.mode.starts_with("Peak ")
    }

    /// A CMS reading of a function with a table, plain or inrush on AC A.
    fn tabled(m: &Measurement) -> bool {
        !scope(m)
            && TABLED.contains(&code_of(m))
            && !lpf_or_peak(m)
            && (m.mode != "Inrush" || code_of(m) == function::AC_A)
    }

    /// A printed range's unit and digits after the point; a span's upper
    /// end, as 99.9% of 0.1%-99.9%.
    fn printed(label: &str) -> (&str, u8) {
        let shown = label.rsplit(['-', '~']).next().unwrap();
        let unit = shown.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
        let digits = &shown[..shown.len() - unit.len()];
        let point = digits.split_once('.').map_or(0, |(_, d)| d.len());
        (unit, u8::try_from(point).unwrap())
    }

    /// A printed range: its label, and the prefix and digits after the point
    /// it shows.
    type Printed = (&'static str, &'static str, u8);

    /// The CMS061 manual's tables (PDF pp.35-36): each printed range, in
    /// manual order, with the prefix and point it shows; a span by its upper
    /// end.
    const CMS061_MANUAL: &[(&str, &[Printed])] = &[
        (
            "DC Voltage (V)",
            &[
                ("20.000mV", "m", 3),
                ("200.00mV", "m", 2),
                ("2.0000V", "", 4),
                ("20.000V", "", 3),
                ("200.00V", "", 2),
                ("1000.0V", "", 1),
            ],
        ),
        (
            "AC Voltage (V)",
            &[
                ("200.00mV", "m", 2),
                ("2.0000V", "", 4),
                ("20.000V", "", 3),
                ("200.00V", "", 2),
                ("1000.0V", "", 1),
            ],
        ),
        (
            "DC Current (A)",
            &[("20.00A", "", 2), ("200.0A", "", 1), ("600A", "", 0)],
        ),
        (
            "AC Current (A)",
            &[("20.00A", "", 2), ("200.0A", "", 1), ("600A", "", 0)],
        ),
        (
            "Inrush Current(A)",
            &[("20.00A", "", 2), ("200.0A", "", 1), ("600A", "", 0)],
        ),
        (
            "Resistance(Ω)",
            &[
                ("200.00Ω", "", 2),
                ("2.0000kΩ", "k", 4),
                ("20.000kΩ", "k", 3),
                ("200.00kΩ", "k", 2),
                ("2.0000MΩ", "M", 4),
                ("20.000MΩ", "M", 3),
                ("100.00MΩ", "M", 2),
            ],
        ),
        (
            "Capacitance(F)",
            &[
                ("2.000nF", "n", 3),
                ("20.00nF", "n", 2),
                ("200.0nF", "n", 1),
                ("2.000µF", "µ", 3),
                ("20.00µF", "µ", 2),
                ("200.0µF", "µ", 1),
                ("2000µF", "µ", 0),
                ("20.00mF", "m", 2),
            ],
        ),
        (
            "Frequency (Hz)",
            &[
                ("200.00Hz", "", 2),
                ("2.0000kHz", "k", 4),
                ("20.000kHz", "k", 3),
                ("200.00kHz", "k", 2),
                ("2.0000MHz", "M", 4),
                ("20.000MHz", "M", 3),
            ],
        ),
        ("Duty Cycle (%)", &[("0.1%-99.9%", "", 1)]),
        ("Diode", &[("3.0000V", "", 4)]),
        ("On-Off", &[("0~200.0Ω", "", 1)]),
    ];

    /// The CMS101 manual's top current range (PDF p.35), in its three
    /// current tables; the rest is the CMS061's.
    const CMS101_TOP_CURRENT: Printed = ("1000A", "", 0);

    /// The CM2100B manual's tables (PDF pp.32-33), as [`CMS061_MANUAL`]
    /// writes them, but for the current ranges: those are as the meter
    /// shows them, one digit shorter than printed.
    const CM2100B_MANUAL: &[(&str, &[Printed])] = &[
        (
            "DC Voltage(V)",
            &[
                ("200.00mV", "m", 2),
                ("2.0000V", "", 4),
                ("20.000V", "", 3),
                ("200.00V", "", 2),
                ("600.0V", "", 1),
            ],
        ),
        (
            "AC Voltage(V)",
            &[
                ("2.0000V", "", 4),
                ("20.000V", "", 3),
                ("200.00V", "", 2),
                ("600.0V", "", 1),
            ],
        ),
        (
            "DC Current(A)",
            &[("2.000A", "", 3), ("20.00A", "", 2), ("100.0A", "", 1)],
        ),
        (
            "AC Current(A)",
            &[("2.000A", "", 3), ("20.00A", "", 2), ("100.0A", "", 1)],
        ),
        (
            "Resistance (Ω)",
            &[
                ("200.00Ω", "", 2),
                ("2.0000kΩ", "k", 4),
                ("20.000kΩ", "k", 3),
                ("200.00kΩ", "k", 2),
                ("2.0000MΩ", "M", 4),
                ("20.000MΩ", "M", 3),
                ("200.00MΩ", "M", 2),
            ],
        ),
        (
            "Capacitance(F)",
            &[
                ("2.000nF", "n", 3),
                ("20.00nF", "n", 2),
                ("200.0nF", "n", 1),
                ("2.000µF", "µ", 3),
                ("20.00µF", "µ", 2),
                ("200.0µF", "µ", 1),
                ("2.000mF", "m", 3),
                ("20.00mF", "m", 2),
            ],
        ),
        (
            "Frequency (Hz)",
            &[
                ("200.00Hz", "", 2),
                ("2.0000kHz", "k", 4),
                ("20.000kHz", "k", 3),
                ("200.00kHz", "k", 2),
                ("2.0000MHz", "M", 4),
                ("20.000MHz", "M", 3),
            ],
        ),
        ("Duty Cycle(%)", &[("0.1%-99.9%", "", 1)]),
    ];

    /// `model`'s manual tables, as [`CMS061_MANUAL`] writes them.
    fn manual(model: &Model) -> Vec<(&'static str, Vec<Printed>)> {
        let cms061 = CMS061_MANUAL
            .iter()
            .map(|(name, rows)| (*name, rows.to_vec()));
        if model.code == CM2100B.code {
            CM2100B_MANUAL
                .iter()
                .map(|(name, rows)| (*name, rows.to_vec()))
                .collect()
        } else if model.code == CMS061.code {
            cms061.collect()
        } else if model.code == CMS101.code {
            cms061
                .map(|(name, rows)| {
                    let rows = rows
                        .into_iter()
                        .map(|row| {
                            if row.0 == "600A" {
                                CMS101_TOP_CURRENT
                            } else {
                                row
                            }
                        })
                        .collect();
                    (name, rows)
                })
                .collect()
        } else {
            Vec::new()
        }
    }

    /// The range byte a prefix and point make (spec §10.3, §6.3, §6.4).
    fn key(prefix: &str, point: u8) -> u8 {
        let code = PREFIXES.iter().position(|p| *p == prefix).unwrap();
        u8::try_from(code).unwrap() << 3 | point
    }

    /// Whether `manual` prints a range of the reading's table in `tables`
    /// with the prefix and point its range byte gives.
    fn printed_in(tables: Tables, manual: &[(&str, &[Printed])], m: &Measurement) -> bool {
        table(tables, m).is_some_and(|t| {
            manual.iter().any(|(table, rows)| {
                *table == t.name
                    && rows
                        .iter()
                        .any(|(_, prefix, point)| key(prefix, *point) == m.range_raw)
            })
        })
    }

    /// Whether the CMS manual prints the reading's range. The CMS101's
    /// manual prints the same prefixes and points.
    fn printed_range(m: &Measurement) -> bool {
        printed_in(CMS061_TABLES, CMS061_MANUAL, m)
    }

    /// `model`'s lists: the readings that take their table's mode data but
    /// no row, and the readings that have no spec.
    fn lists(model: &Model) -> [&'static [Listed]; 2] {
        if model.code == CM2100B.code {
            [CM2100B_MODE_SPEC_ONLY, CM2100B_NO_SPEC]
        } else {
            [MODE_SPEC_ONLY, NO_SPEC]
        }
    }

    /// CMS readings that take their table's mode data but no row.
    static MODE_SPEC_ONLY: &[Listed] = &[
        (
            "OL or UL by the decimal-point code, which leaves the range untold",
            |m| tabled(m) && point(m) >= 6,
        ),
        (
            "a prefix and point no printed range has, such as 0.000 Hz",
            |m| tabled(m) && point(m) < 6 && !printed_range(m),
        ),
    ];

    /// CMS readings the decoder accepts that the manual gives no spec.
    static NO_SPEC: &[Listed] = &[
        (
            "the scope: the manual gives its readings no accuracy",
            scope,
        ),
        ("NCV: a level, which the manual gives no accuracy", |m| {
            !scope(m) && code_of(m) == function::NCV
        }),
        (
            "a function the meter has no position for: °C, °F, hFE and the other 15-byte meters' functions",
            |m| !scope(m) && code_of(m) != function::NCV && !TABLED.contains(&code_of(m)),
        ),
        ("LPF or Peak: the manual has no table for them", |m| {
            !scope(m) && TABLED.contains(&code_of(m)) && lpf_or_peak(m)
        }),
        (
            "inrush on another function than AC A: no state the manual shows",
            |m| {
                !scope(m)
                    && TABLED.contains(&code_of(m))
                    && m.mode == "Inrush"
                    && code_of(m) != function::AC_A
            },
        ),
    ];

    /// CM2100B readings that take their table's mode data but no row.
    static CM2100B_MODE_SPEC_ONLY: &[Listed] = &[
        (
            "OL by the decimal-point code, the 6-byte frame's only OL, which leaves the range untold",
            |m| CM2100B_TABLED.contains(&code_of(m)) && point(m) == decode::DP_OL,
        ),
        (
            "a prefix and point the CM2100B manual prints no range with, such as 2.0000A",
            |m| {
                CM2100B_TABLED.contains(&code_of(m))
                    && point(m) != decode::DP_OL
                    && !printed_in(CM2100B_TABLES, CM2100B_MANUAL, m)
            },
        ),
    ];

    /// CM2100B readings the decoder accepts that its manual gives no spec.
    static CM2100B_NO_SPEC: &[Listed] = &[
        ("NCV: a level, which the manual gives no accuracy", |m| {
            code_of(m) == function::NCV
        }),
        (
            "diode and continuity: the manual has no table for them",
            |m| matches!(code_of(m), function::DIODE | function::CONTINUITY),
        ),
        (
            "a function the CM2100B has no position for: °C, °F and hFE",
            |m| {
                matches!(
                    code_of(m),
                    function::CELSIUS | function::FAHRENHEIT | function::HFE
                )
            },
        ),
    ];

    /// Every reading `model` decodes without a report, in its kind of frame.
    fn each_reading(model: &Model, f: impl FnMut(Measurement)) {
        match model.frame {
            FrameKind::Six => each_reading6(model, f),
            FrameKind::Fifteen => each_reading15(model, f),
        }
    }

    /// Every reading 6-byte `model` decodes without a report, over every
    /// function code, prefix and decimal-point code: with no status bit,
    /// AUTO, AUTO and HOLD, REL, MIN, MAX and low battery, under a count, a
    /// negative count, NCV levels 0 and 3 and OL's magnitude (spec §6).
    fn each_reading6(model: &Model, mut f: impl FnMut(Measurement)) {
        let statuses = [0, AUTO, AUTO | HOLD, REL, MIN, MAX, LOW_BATTERY];
        let values: [u16; 5] = [1234, 0, 3, 0x8000 | 56, 0x7FFF];
        for code in 0..16u16 {
            for prefix in 0..8u16 {
                for dp in 0..8u16 {
                    let gear = 0xF000 | code << 6 | prefix << 3 | dp;
                    for status in statuses {
                        for v in values {
                            let [g0, g1] = gear.to_le_bytes();
                            let [s0, s1] = status.to_le_bytes();
                            let [v0, v1] = v.to_le_bytes();
                            let p = [g0, g1, s0, s1, v0, v1];
                            if let (Ok(m), reports) = capture_reports(|| decode::decode(&p, model))
                                && reports.is_empty()
                            {
                                f(m);
                            }
                        }
                    }
                }
            }
        }
    }

    /// Every reading 15-byte `model` decodes without a report, over every
    /// function code, prefix and decimal-point code: with no status bit,
    /// AUTO and HOLD, REL, MIN, MAX, inrush, the scope, LPF, Peak and the
    /// power contexts, under a count, an NCV level, OL by the reading word
    /// and dashes; and with a Hz, AC V, AC A or duty sub-display.
    fn each_reading15(model: &Model, mut f: impl FnMut(Measurement)) {
        let flags = |bits: u16| u32::from(bits);
        let statuses = [
            0,
            flags(AUTO | HOLD),
            flags(REL),
            flags(MIN),
            flags(MAX),
            INRUSH,
            OSC,
            LPF,
            PEAK,
            LPF | PEAK,
            INRUSH | LPF,
            AC | DC | USB,
        ];
        let values = [1234, 3, 1 << 20, 6 << 20];
        let subs = [
            g24(function::HZ, 4, 2, false),
            g24(function::AC_V, 4, 4, false),
            g24(function::AC_A, 4, 2, false),
            g24(function::DUTY, 4, 1, false),
        ];
        let mut keep = |p: [u8; 15]| {
            if let (Ok(m), reports) = capture_reports(|| decode15::decode(&p, model))
                && reports.is_empty()
            {
                f(m);
            }
        };
        for function in 0..32 {
            for prefix in 0..8 {
                for dp in 0..8 {
                    for status in statuses {
                        for v in values {
                            keep(frame(g24(function, prefix, dp, false), v, 0, 0, status));
                        }
                    }
                    for sub in subs {
                        keep(frame(g24(function, prefix, dp, true), 1234, sub, 567, 0));
                    }
                }
            }
        }
    }

    fn what(m: &Measurement) -> String {
        format!(
            "{} {:?} {:?} in {} (range byte {:#04X})",
            m.mode, m.value, m.display_raw, m.unit, m.range_raw
        )
    }

    /// Each reading resolves a row, is listed as taking its table's mode
    /// data only, or is listed as having none; every table, every row and
    /// every list entry is some reading's.
    #[test]
    fn every_reading_has_a_spec_or_is_listed() {
        let mut listed_reached = HashSet::new();
        for model in SHEETED {
            let tables = for_model(model);
            let proto = (model.entry.new_protocol)();
            let mut rows_reached = HashSet::new();
            let mut tables_reached = HashSet::new();
            each_reading(model, |m| {
                let listed: Vec<(usize, &str)> = lists(model)
                    .iter()
                    .enumerate()
                    .flat_map(|(l, list)| list.iter().map(move |entry| (l, entry)))
                    .filter(|(_, (_, hit))| hit(&m))
                    .map(|(l, entry)| {
                        listed_reached.insert(std::ptr::from_ref(entry));
                        (l, entry.0)
                    })
                    .collect();
                let mode_spec = proto.mode_spec_info(&m);
                if let Some(t) = table(tables, &m) {
                    assert!(std::ptr::eq(mode_spec.unwrap(), &t.mode), "{}", what(&m));
                    tables_reached.insert(std::ptr::from_ref(t));
                }
                match (row(tables, &m), listed.as_slice()) {
                    (Some(row), []) => {
                        assert!(std::ptr::eq(proto.spec_info(&m).unwrap(), &row.spec));
                        assert!(mode_spec.is_some(), "{}", what(&m));
                        rows_reached.insert(std::ptr::from_ref(row));
                    }
                    (None, [(l, why)]) => {
                        assert!(proto.spec_info(&m).is_none(), "{}", what(&m));
                        // The first list keeps the mode data, the second has none.
                        assert_eq!(mode_spec.is_some(), *l == 0, "{}: {why}", what(&m));
                    }
                    (Some(_), _) => panic!("{}: has a row, yet is listed", what(&m)),
                    (None, _) => panic!("{}: no row, and not listed once", what(&m)),
                }
            });
            for (_, t) in tables {
                assert!(
                    tables_reached.contains(&std::ptr::from_ref(*t)),
                    "{}: {} is no reading's",
                    model.entry.id,
                    t.name
                );
                for r in t.ranges {
                    assert!(
                        rows_reached.contains(&std::ptr::from_ref(r)),
                        "{}: {} / {} is no reading's",
                        model.entry.id,
                        t.name,
                        r.label
                    );
                }
            }
        }
        // The CMS models share their lists: either's readings reach them.
        for model in SHEETED {
            for entry in lists(model).iter().flat_map(|list| list.iter()) {
                assert!(
                    listed_reached.contains(&std::ptr::from_ref(entry)),
                    "{}: no reading is {}",
                    model.entry.id,
                    entry.0
                );
            }
        }
    }

    /// A row's printed range is in the reading's unit with the reading's
    /// point, and its resolution in the same unit.
    #[test]
    fn rows_carry_the_readings_unit_and_point() {
        for model in SHEETED {
            each_reading(model, |m| {
                let Some(row) = row(for_model(model), &m) else {
                    return;
                };
                assert_eq!(
                    printed(row.label),
                    (m.unit.as_ref(), point(&m)),
                    "{}: row {}",
                    what(&m),
                    row.label
                );
                let resolution = row
                    .spec
                    .resolution
                    .trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
                assert_eq!(
                    si_prefix(resolution),
                    si_prefix(&m.unit),
                    "{}: row {}",
                    what(&m),
                    row.label
                );
            });
        }
    }

    /// Each model's sheet holds the manual's tables and printed ranges, in
    /// manual order, each keyed on the range byte its prefix and point make.
    #[test]
    fn sheets_hold_the_manuals_ranges() {
        // Each table's title, and its rows' range bytes and labels.
        type Tables<'a> = Vec<(&'a str, Vec<(Option<u8>, &'a str)>)>;
        for model in SHEETED {
            let sheet = (model.entry.new_protocol)().spec_sheet();
            let got: Tables = sheet
                .iter()
                .map(|t| {
                    (
                        t.name,
                        t.rows.iter().map(|r| (r.range_raw, r.label)).collect(),
                    )
                })
                .collect();
            let want: Tables = manual(model)
                .into_iter()
                .map(|(name, rows)| {
                    let rows = rows
                        .iter()
                        .map(|(label, prefix, point)| (Some(key(prefix, *point)), *label))
                        .collect();
                    (name, rows)
                })
                .collect();
            assert_eq!(got, want, "{}", model.entry.id);
        }
    }

    /// The table and row label a CMS061 frame takes.
    fn lookup(p: [u8; 15]) -> (Option<&'static str>, Option<&'static str>) {
        let (m, reports) = capture_reports(|| decode15::decode(&p, &CMS061));
        assert!(reports.is_empty(), "{p:02X?}: {reports:?}");
        let m = m.unwrap();
        (
            table(CMS061_TABLES, &m).map(|t| t.name),
            row(CMS061_TABLES, &m).map(|r| r.label),
        )
    }

    /// Each function takes its own table: AC against DC, inrush its own,
    /// continuity against diode, Hz the frequency table at every position,
    /// and REL and MAX the function's.
    #[test]
    fn each_function_takes_its_table() {
        use function::*;
        let auto = u32::from(AUTO);
        let alone = |f, prefix, dp, status| frame(g24(f, prefix, dp, false), 1234, 0, 0, status);
        for (p, table_name, label) in [
            (alone(DC_V, 4, 3, auto), "DC Voltage (V)", "20.000V"),
            (alone(AC_V, 4, 3, auto), "AC Voltage (V)", "20.000V"),
            (alone(DC_A, 4, 2, auto), "DC Current (A)", "20.00A"),
            (alone(AC_A, 4, 2, auto), "AC Current (A)", "20.00A"),
            (alone(AC_A, 4, 2, INRUSH), "Inrush Current(A)", "20.00A"),
            (alone(OHMS, 5, 3, auto), "Resistance(Ω)", "20.000kΩ"),
            (alone(CAPACITANCE, 2, 2, auto), "Capacitance(F)", "20.00µF"),
            (alone(HZ, 6, 3, auto), "Frequency (Hz)", "20.000MHz"),
            // Hz in the large digits at the V and A positions, beside the
            // AC reading.
            (
                frame(
                    g24(HZ, 4, 2, true),
                    5000,
                    g24(AC_V, 4, 1, false),
                    2301,
                    auto,
                ),
                "Frequency (Hz)",
                "200.00Hz",
            ),
            (
                frame(
                    g24(HZ, 5, 4, true),
                    12345,
                    g24(AC_A, 4, 1, false),
                    123,
                    auto,
                ),
                "Frequency (Hz)",
                "2.0000kHz",
            ),
            (alone(DUTY, 4, 1, auto), "Duty Cycle (%)", "0.1%-99.9%"),
            (alone(DIODE, 4, 4, 0), "Diode", "3.0000V"),
            (alone(CONTINUITY, 4, 1, 0), "On-Off", "0~200.0Ω"),
            (
                alone(DC_V, 4, 1, u32::from(REL)),
                "DC Voltage (V)",
                "1000.0V",
            ),
            (
                frame(
                    g24(DC_V, 4, 1, true),
                    285,
                    g24(DC_V, 4, 1, false),
                    285,
                    u32::from(MAX),
                ),
                "DC Voltage (V)",
                "1000.0V",
            ),
        ] {
            assert_eq!(lookup(p), (Some(table_name), Some(label)), "{p:02X?}");
        }
        for p in [
            alone(DC_V, 4, 3, INRUSH),
            alone(AC_V, 4, 3, LPF),
            alone(AC_A, 4, 2, PEAK),
            frame(g24(NCV, 4, 1, false), 3, 0, 0, 0),
            alone(CELSIUS, 4, 1, 0),
        ] {
            assert_eq!(lookup(p), (None, None), "{p:02X?}");
        }
    }

    /// A golden reading's table title and row label, if any.
    type Want = Option<(&'static str, Option<&'static str>)>;

    /// Each of `id`'s golden readings, by file, takes the table and row
    /// `want` names, and carries that row's resolution.
    fn assert_golden_rows(id: &str, model: &Model, want: &[(&str, Want)]) {
        let tables = for_model(model);
        let (proto, readings) = golden_readings(id);
        assert_eq!(readings.len(), want.len());
        for (file, m) in &readings {
            let (_, want) = want
                .iter()
                .find(|(name, _)| name == file)
                .unwrap_or_else(|| panic!("{file} has no expected row"));
            let got = table(tables, m).map(|t| (t.name, row(tables, m).map(|r| r.label)));
            assert_eq!(got, *want, "{file}: {}", what(m));
            assert_eq!(
                proto.spec_info(m).map(|s| s.resolution),
                row(tables, m).map(|r| r.spec.resolution)
            );
        }
    }

    /// The table and printed range each CMS061 golden reading takes.
    #[test]
    fn real_frames_take_their_rows() {
        const DCV: &str = "DC Voltage (V)";
        const HZ: &str = "Frequency (Hz)";
        let want: [(&str, Want); 35] = [
            ("aca_clamped.yaml", Some(("AC Current (A)", Some("20.00A")))),
            ("aca_hz_clamped.yaml", Some((HZ, Some("200.00Hz")))),
            ("aca_hz.yaml", Some((HZ, Some("200.00Hz")))),
            ("aca.yaml", Some(("AC Current (A)", Some("20.00A")))),
            ("acmv.yaml", Some(("AC Voltage (V)", Some("200.00mV")))),
            ("acv_hz.yaml", Some((HZ, Some("200.00Hz")))),
            ("cap.yaml", Some(("Capacitance(F)", Some("2.000nF")))),
            ("cont.yaml", Some(("On-Off", Some("0~200.0Ω")))),
            ("dca.yaml", Some(("DC Current (A)", Some("20.00A")))),
            ("dca_zero.yaml", Some(("DC Current (A)", Some("20.00A")))),
            ("dcmv.yaml", Some((DCV, Some("20.000mV")))),
            ("dcv_negative.yaml", Some((DCV, Some("200.00V")))),
            ("dcv_source.yaml", Some((DCV, Some("200.00V")))),
            ("dcv.yaml", Some((DCV, Some("2.0000V")))),
            // OL by the reading word, on its range.
            ("diode.yaml", Some(("Diode", Some("3.0000V")))),
            ("duty.yaml", Some(("Duty Cycle (%)", Some("0.1%-99.9%")))),
            ("hold.yaml", Some((DCV, Some("2.0000V")))),
            ("hz_duty_signal.yaml", Some((HZ, Some("200.00kHz")))),
            // 0.000 Hz: no printed range has three digits after the point.
            ("hz.yaml", Some((HZ, None))),
            ("inrush.yaml", Some(("Inrush Current(A)", Some("20.00A")))),
            ("key_hold.yaml", Some((DCV, Some("2.0000V")))),
            (
                "key_hz_duty.yaml",
                Some(("Duty Cycle (%)", Some("0.1%-99.9%"))),
            ),
            (
                "key_inrush.yaml",
                Some(("Inrush Current(A)", Some("20.00A"))),
            ),
            ("key_minmax.yaml", Some((DCV, Some("1000.0V")))),
            ("key_range.yaml", Some((DCV, Some("1000.0V")))),
            ("key_rel.yaml", Some((DCV, Some("200.00V")))),
            ("key_select.yaml", Some(("AC Voltage (V)", Some("200.00V")))),
            ("manual_range.yaml", Some((DCV, Some("20.000V")))),
            ("ncv_ef.yaml", None),
            ("ncv.yaml", None),
            ("ohm_body.yaml", Some(("Resistance(Ω)", Some("2.0000MΩ")))),
            ("ohm_short.yaml", Some(("Resistance(Ω)", Some("200.00Ω")))),
            ("rel.yaml", Some((DCV, Some("200.00V")))),
            // The scope, entered from Capacitance: its stale gear is no
            // reading.
            ("scope_after_cap.yaml", None),
            ("scope.yaml", None),
        ];
        assert_golden_rows("cms061", &CMS061, &want);
    }

    /// The table and range each CM2100B golden reading takes: the current
    /// rows by the meter's own labels.
    #[test]
    fn real_cm2100b_frames_take_their_rows() {
        const DCV: &str = "DC Voltage(V)";
        const ACV: &str = "AC Voltage(V)";
        const DCA: &str = "DC Current(A)";
        const ACA: &str = "AC Current(A)";
        const OHM: &str = "Resistance (Ω)";
        let want: [(&str, Want); 23] = [
            ("aca_100a.yaml", Some((ACA, Some("100.0A")))),
            ("aca_20a.yaml", Some((ACA, Some("20.00A")))),
            ("aca_2a.yaml", Some((ACA, Some("2.000A")))),
            ("acv.yaml", Some((ACV, Some("2.0000V")))),
            ("cap.yaml", Some(("Capacitance(F)", Some("2.000nF")))),
            // No table for continuity or diode.
            ("cont.yaml", None),
            ("dca_100a.yaml", Some((DCA, Some("100.0A")))),
            ("dca_20a.yaml", Some((DCA, Some("20.00A")))),
            ("dca_2a.yaml", Some((DCA, Some("2.000A")))),
            ("dcv_negative.yaml", Some((DCV, Some("200.00mV")))),
            ("dcv_short.yaml", Some((DCV, Some("200.00mV")))),
            ("dcv.yaml", Some((DCV, Some("200.00mV")))),
            ("diode.yaml", None),
            ("duty.yaml", Some(("Duty Cycle(%)", Some("0.1%-99.9%")))),
            ("hold.yaml", Some((ACV, Some("2.0000V")))),
            ("hz.yaml", Some(("Frequency (Hz)", Some("200.00Hz")))),
            ("key_zero.yaml", Some((DCA, Some("2.000A")))),
            ("ncv_ef.yaml", None),
            ("ncv.yaml", None),
            ("ohm_body.yaml", Some((OHM, Some("200.00Ω")))),
            // OL by the decimal-point code: the range is untold.
            ("ohm_ol.yaml", Some((OHM, None))),
            ("ohm_short.yaml", Some((OHM, Some("200.00Ω")))),
            ("zero_v.yaml", Some((DCV, Some("200.00mV")))),
        ];
        assert_golden_rows("cm2100b", &CM2100B, &want);
    }

    /// The table and row label a CM2100B frame takes: function/range word,
    /// status word and reading (spec §6.1).
    fn lookup6(gear: u16, status: u16) -> (Option<&'static str>, Option<&'static str>) {
        let [g0, g1] = gear.to_le_bytes();
        let [s0, s1] = status.to_le_bytes();
        let p = [g0, g1, s0, s1, 0x02, 0x00];
        let (m, reports) = capture_reports(|| decode::decode(&p, &CM2100B));
        assert!(reports.is_empty(), "{p:02X?}: {reports:?}");
        let m = m.unwrap();
        (
            table(CM2100B_TABLES, &m).map(|t| t.name),
            row(CM2100B_TABLES, &m).map(|r| r.label),
        )
    }

    /// On the CM2100B each function takes its own table, AC against DC,
    /// HOLD and REL the function's; the current ranges at the meter's point
    /// and not the printed one; diode, continuity and NCV none.
    #[test]
    fn each_cm2100b_function_takes_its_table() {
        use function::*;
        let gear = |f: u8, range: u16| 0xF000 | u16::from(f) << 6 | range;
        for (g, status, table_name, label) in [
            (gear(DC_V, 0x24), AUTO, "DC Voltage(V)", "2.0000V"),
            (gear(AC_V, 0x24), AUTO, "AC Voltage(V)", "2.0000V"),
            (gear(AC_V, 0x21), AUTO | HOLD, "AC Voltage(V)", "600.0V"),
            (gear(DC_V, 0x1A), REL, "DC Voltage(V)", "200.00mV"),
            (gear(DC_A, 0x23), 0, "DC Current(A)", "2.000A"),
            (gear(AC_A, 0x23), 0, "AC Current(A)", "2.000A"),
            (gear(AC_A, 0x22), 0, "AC Current(A)", "20.00A"),
            (gear(DC_A, 0x21), REL, "DC Current(A)", "100.0A"),
            (gear(OHMS, 0x2A), AUTO, "Resistance (Ω)", "200.00kΩ"),
            (gear(CAPACITANCE, 0x12), AUTO, "Capacitance(F)", "20.00µF"),
            (gear(CAPACITANCE, 0x1B), AUTO, "Capacitance(F)", "2.000mF"),
            (gear(HZ, 0x2C), AUTO, "Frequency (Hz)", "2.0000kHz"),
            (gear(DUTY, 0x21), AUTO, "Duty Cycle(%)", "0.1%-99.9%"),
        ] {
            assert_eq!(
                lookup6(g, status),
                (Some(table_name), Some(label)),
                "{g:#06X}"
            );
        }
        // 2.0000A, the printed point: the meter never sends it.
        assert_eq!(lookup6(gear(DC_A, 0x24), 0), (Some("DC Current(A)"), None));
        for g in [gear(DIODE, 0x24), gear(CONTINUITY, 0x21), gear(NCV, 0x20)] {
            assert_eq!(lookup6(g, 0), (None, None), "{g:#06X}");
        }
    }

    /// A reading through `Dmm` carries its row and its table's mode data:
    /// cms061/acmv.yaml, 26.28 mV AC, three frames in one notification.
    #[test]
    fn a_reading_through_dmm_carries_its_spec() {
        let acmv = hex("5A 00 F0 44 0A 00 A4 01 F0 23 04 00 00 00 00");
        let cable = MockTransport::new(vec![acmv.repeat(3)]);
        let entry = registry::find_device("cms061").unwrap();
        let mut dmm = crate::Dmm::new(cable, (entry.new_protocol)()).unwrap();
        let m = dmm.request_measurement().unwrap();
        assert_eq!((m.mode.as_ref(), m.unit.as_ref()), ("AC mV", "mV"));
        let spec = m.spec.expect("a row");
        assert!(std::ptr::eq(spec, &AC_VOLTAGE.ranges[0].spec));
        assert_eq!(spec.accuracy[0].accuracy, "0.6%+10");
        let mode = m.mode_spec.expect("mode data");
        assert!(std::ptr::eq(mode, &AC_VOLTAGE.mode));
        assert_eq!(m.spec_range, Some("200.00mV"));
        assert_eq!(m.range_label, "");
    }

    /// A CM2100B reading through `Dmm` carries its row and its table's mode
    /// data: cm2100b/acv.yaml, 0.0648 V AC. With no model code read, the
    /// stream shows its frame kind by three whole frames in a row.
    #[test]
    fn a_cm2100b_reading_through_dmm_carries_its_spec() {
        let acv = hex("64 F0 04 00 88 02");
        let cable = MockTransport::new(vec![acv.repeat(3)]);
        let entry = registry::find_device("cm2100b").unwrap();
        let mut dmm = crate::Dmm::new(cable, (entry.new_protocol)()).unwrap();
        let m = dmm.request_measurement().unwrap();
        assert_eq!((m.mode.as_ref(), m.unit.as_ref()), ("AC V", "V"));
        let spec = m.spec.expect("a row");
        assert!(std::ptr::eq(spec, &CM2100B_AC_VOLTAGE.ranges[0].spec));
        assert_eq!(spec.accuracy[0].accuracy, "0.8%+10");
        let mode = m.mode_spec.expect("mode data");
        assert!(std::ptr::eq(mode, &CM2100B_AC_VOLTAGE.mode));
        assert_eq!(mode.input_impedance, Some("≥10MΩ"));
    }

    /// One figure per CM2100B table, from the verified transcription.
    #[test]
    fn each_cm2100b_table_keeps_its_first_figure() {
        let tables: Vec<&ModeSpecs> = CM2100B_TABLES.iter().map(|(_, t)| *t).collect();
        crate::specs::assert_first_figures(
            &tables,
            &[
                ("DC Voltage(V)", "200.00mV", Some("0.7%+10")),
                ("AC Voltage(V)", "2.0000V", Some("0.8%+10")),
                ("DC Current(A)", "2.000A", Some("2%+8")),
                ("AC Current(A)", "2.000A", Some("3%+10")),
                ("Resistance (Ω)", "200.00Ω", Some("0.8%+10")),
                ("Capacitance(F)", "2.000nF", Some("4.0%+10")),
                ("Frequency (Hz)", "200.00Hz", Some("0.1%+5")),
                ("Duty Cycle(%)", "0.1%-99.9%", Some("1.2%+3")),
            ],
        );
    }

    /// The CMS101 reads the same frames against its own manual: every
    /// row a reading takes is on its sheet, and only the top current range
    /// differs from the CMS061's.
    #[test]
    fn the_cms101_reads_its_own_tables() {
        let proto = (CMS101.entry.new_protocol)();
        let sheet = proto.spec_sheet();
        let mut rows = 0;
        each_reading(&CMS101, |m| {
            if let Some(spec) = proto.spec_info(&m) {
                assert!(
                    sheet
                        .iter()
                        .flat_map(|t| &t.rows)
                        .any(|r| std::ptr::eq(r.spec, spec)),
                    "{}",
                    what(&m)
                );
                rows += 1;
            }
        });
        assert!(rows > 0);
        let differ: Vec<(&str, &str, &str)> = for_model(&CMS061)
            .iter()
            .zip(for_model(&CMS101))
            .flat_map(|((_, a), (_, b))| {
                a.ranges
                    .iter()
                    .zip(b.ranges)
                    .map(move |(x, y)| (a.name, x, y))
            })
            .filter(|(_, x, y)| x.label != y.label)
            .map(|(name, x, y)| (name, x.label, y.label))
            .collect();
        assert_eq!(
            differ,
            [
                ("DC Current (A)", "600A", "1000A"),
                ("AC Current (A)", "600A", "1000A"),
                ("Inrush Current(A)", "600A", "1000A"),
            ]
        );
        // The top range's frame: 1000A on the CMS101, 600A on the CMS061.
        let top = frame(g24(function::DC_A, 4, 0, false), 812, 0, 0, 0);
        let label = |model: &Model| {
            let m = decode15::decode(&top, model).unwrap();
            row(for_model(model), &m).map(|r| r.label)
        };
        assert_eq!(
            (label(&CMS061), label(&CMS101)),
            (Some("600A"), Some("1000A"))
        );
    }

    /// The models with tables list them in manual order; every other OWON
    /// model has no sheet and no spec, the CMS061's frames included.
    #[test]
    fn other_owon_models_have_no_sheet() {
        for model in MODELS {
            let sheet = (model.entry.new_protocol)().spec_sheet();
            if SHEETED.iter().any(|s| std::ptr::eq(*s, model)) {
                let tables = for_model(model);
                assert_eq!(sheet.len(), tables.len(), "{}", model.entry.id);
                for (t, (_, want)) in sheet.iter().zip(tables) {
                    assert!(std::ptr::eq(t.mode, &want.mode));
                }
                assert_eq!(tables[0].0, Kind::DcVoltage);
            } else {
                assert!(sheet.is_empty(), "{}", model.entry.id);
                assert!(for_model(model).is_empty(), "{}", model.entry.id);
            }
        }
        let dcv = frame(g24(function::DC_V, 4, 2, false), 2861, 0, 0, 0);
        let m = decode15::decode(&dcv, &OW69B).unwrap();
        let ow69b = (OW69B.entry.new_protocol)();
        assert!(ow69b.spec_info(&m).is_none() && ow69b.mode_spec_info(&m).is_none());
        let cms061 = (CMS061.entry.new_protocol)();
        assert_eq!(cms061.spec_info(&m).unwrap().resolution, "0.01V");
    }
}
