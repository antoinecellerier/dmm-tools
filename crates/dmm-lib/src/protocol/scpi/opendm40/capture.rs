//! The SCPI family's capture steps.

use crate::flags::Flag;
use crate::protocol::steps::{self, Ohms, Volts};
use crate::protocol::{CaptureStep, Expect, Need, command};

pub(super) fn steps() -> Vec<CaptureStep> {
    let [vdc, dcv_short, dcv_negative, ohm, ohm_body, ohm_short] = steps::gate_steps(
        Volts::DcV,
        CaptureStep::basic("dcv", "Tap V on the multimeter page for DC V."),
        Ohms::Symbol,
        CaptureStep::basic(
            "ohm",
            "Tap Ω on the multimeter page. Leave the leads open (the display shows OL).",
        ),
    )
    .map(CaptureStep::verified);
    vec![
        vdc,
        dcv_short,
        dcv_negative,
        ohm,
        ohm_body,
        ohm_short,
        CaptureStep::basic("vac", "Tap V again for AC V")
            .expect(Expect::mode("AC V"))
            .verified(),
        CaptureStep::basic("vacdc", "Tap V again for AC+DC V")
            .expect(Expect::mode("AC+DC V"))
            .verified(),
        CaptureStep::basic("vauto", "Tap V again for AUTO V")
            .expect(Expect::mode("AUTO V"))
            .verified(),
        CaptureStep::basic("adc", "Tap A for DC A")
            .expect(Expect::mode("DC A"))
            .verified(),
        CaptureStep::basic("aac", "Tap A again for AC A")
            .expect(Expect::mode("AC A"))
            .verified(),
        CaptureStep::basic("aacdc", "Tap A again for AC+DC A")
            .expect(Expect::mode("AC+DC A"))
            .verified(),
        CaptureStep::basic("aauto", "Tap A again for AUTO A")
            .expect(Expect::mode("AUTO A"))
            .verified(),
        CaptureStep::basic(
            "diode",
            "Tap the diode / continuity button until Diode shows",
        )
        .expect(Expect::mode("Diode"))
        .verified(),
        CaptureStep::basic(
            "cont",
            "Tap the diode / continuity button until Continuity shows",
        )
        .expect(Expect::mode("Continuity"))
        .verified(),
        CaptureStep::basic("cap", "Tap the capacitance button")
            .expect(Expect::mode("Capacitance"))
            .verified(),
        CaptureStep::basic("freq", "Tap Hz / °C for Frequency")
            .expect(Expect::mode("Frequency"))
            .verified(),
        CaptureStep::basic(
            "temp_c",
            "The tool selects Temperature and sets the meter's temperature unit to °C.",
        )
        .expect(Expect::mode("°C"))
        .verified(),
        CaptureStep::basic(
            "temp_f",
            "The tool sets the meter's temperature unit to °F.",
        )
        .expect(Expect::mode("°F"))
        .verified(),
        CaptureStep::basic("power", "Tap W for the power meter (DC coupling)")
            .expect(Expect::mode("DC Power"))
            .verified(),
        CaptureStep::with_command(
            "atload",
            "The tool will turn At load on; the meter marks its voltage @load.",
            super::ATLOAD,
            3,
        )
        .starts_from(Expect::mode("DC Power").flags(&[(Flag::AtLoad, false)]))
        .expect(Expect::new().flags(&[(Flag::AtLoad, true)])),
        CaptureStep::with_command(
            "atload_off",
            "The tool will turn At load off; the @load marks go.",
            super::ATLOAD,
            3,
        )
        .starts_from(Expect::mode("DC Power").flags(&[(Flag::AtLoad, true)]))
        .expect(Expect::new().flags(&[(Flag::AtLoad, false)])),
        CaptureStep::basic(
            "power_ac",
            "Power a load from a low-voltage AC source — a transformer's secondary, or the meter's own signal generator. The V lead across the load, the A lead in series. Tap W for the power meter, then W again for AC.",
        )
        .needs(&[Need::AcSource])
        .expect(Expect::mode("AC Power"))
        .verified(),
        CaptureStep::basic(
            "power_acdc",
            "Keep the AC load. Tap W again for AC+DC.",
        )
        .needs(&[Need::AcSource])
        .expect(Expect::mode("AC+DC Power"))
        .verified(),
        CaptureStep::with_command(
            "minmax",
            "The tool will start the MIN/MAX/AVG statistics session; the meter's timer turns orange REC.",
            command::MINMAX,
            3,
        )
        .starts_from(Expect::mode("DC V").flags(&[(Flag::Record, false)]))
        .expect(Expect::new().flags(&[(Flag::Record, true)]))
        .verified(),
        CaptureStep::with_command(
            "minmax_off",
            "The tool will toggle the MIN/MAX/AVG statistics session off; the timer returns to T.",
            command::MINMAX,
            3,
        )
        .starts_from(Expect::mode("DC V").flags(&[(Flag::Record, true)]))
        .expect(Expect::new().flags(&[(Flag::Record, false)]))
        .verified(),
        CaptureStep::with_command(
            "minmax_stop",
            "Start the MIN/MAX/AVG statistics session on the meter (the timer turns orange REC): the tool will then stop it with its stop command, and the timer returns to T.",
            command::EXIT_MINMAX,
            3,
        )
        .starts_from(Expect::mode("DC V").flags(&[(Flag::Record, true)]))
        .expect(Expect::new().flags(&[(Flag::Record, false)]))
        .verified(),
        CaptureStep::with_command(
            "range",
            "The tool will press AUTO as the meter's key does: in autorange it fixes the present range, otherwise it steps up one range.",
            command::RANGE,
            3,
        )
        .starts_from(Expect::mode("DC V").flags(&[(Flag::AutoRange, true)]))
        .expect(Expect::new().flags(&[(Flag::AutoRange, false)]))
        .verified(),
        CaptureStep::with_command(
            "auto",
            "The tool will return DC V to autorange; the meter shows AUTO.",
            command::AUTO,
            3,
        )
        .starts_from(Expect::mode("DC V").flags(&[(Flag::AutoRange, false)]))
        .expect(Expect::new().flags(&[(Flag::AutoRange, true)]))
        .verified(),
        CaptureStep::basic(
            "burden",
            "Tap A for DC A. Pass a current through the A socket: a battery and a resistor in series.",
        )
        .needs(&[Need::DcSource])
        .expect(Expect::mode("DC A"))
        .verified(),
    ]
}
