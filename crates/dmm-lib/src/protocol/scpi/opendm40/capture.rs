//! The SCPI family's capture steps.

use crate::flags::Flag;
use crate::protocol::steps::{self, Ohms, Volts};
use crate::protocol::{CaptureStep, Expect, command};

pub(super) fn steps() -> Vec<CaptureStep> {
    let [vdc, dcv_short, dcv_negative, ohm, ohm_body, ohm_short] = steps::gate_steps(
        Volts::DcV,
        CaptureStep::basic("dcv", "Tap V on the multimeter page for DC V."),
        Ohms::Symbol,
        CaptureStep::basic(
            "ohm",
            "Tap Ω on the multimeter page. Leave the leads open (the display shows OL).",
        ),
    );
    vec![
        vdc,
        dcv_short,
        dcv_negative,
        ohm,
        ohm_body,
        ohm_short,
        CaptureStep::basic("vac", "Tap V again for AC V").expect(Expect::mode("AC V")),
        CaptureStep::basic("vacdc", "Tap V again for AC+DC V").expect(Expect::mode("AC+DC V")),
        CaptureStep::basic("vauto", "Tap V again for AUTO V").expect(Expect::mode("AUTO V")),
        CaptureStep::basic("adc", "Tap A for DC A").expect(Expect::mode("DC A")),
        CaptureStep::basic("aac", "Tap A again for AC A").expect(Expect::mode("AC A")),
        CaptureStep::basic("aacdc", "Tap A again for AC+DC A").expect(Expect::mode("AC+DC A")),
        CaptureStep::basic("aauto", "Tap A again for AUTO A").expect(Expect::mode("AUTO A")),
        CaptureStep::basic(
            "diode",
            "Tap the diode / continuity button until Diode shows",
        )
        .expect(Expect::mode("Diode")),
        CaptureStep::basic(
            "cont",
            "Tap the diode / continuity button until Continuity shows",
        )
        .expect(Expect::mode("Continuity")),
        CaptureStep::basic("cap", "Tap the capacitance button").expect(Expect::mode("Capacitance")),
        CaptureStep::basic("freq", "Tap Hz / °C for Frequency").expect(Expect::mode("Frequency")),
        CaptureStep::basic(
            "temp_c",
            "The tool selects Temperature and sets the meter's temperature unit to °C.",
        )
        .expect(Expect::mode("°C")),
        CaptureStep::basic(
            "temp_f",
            "The tool sets the meter's temperature unit to °F.",
        )
        .expect(Expect::mode("°F")),
        CaptureStep::basic("power", "Tap W for the power meter").expect(Expect::mode("Power")),
        CaptureStep::with_command(
            "minmax",
            "The tool will start the MIN/MAX/AVG statistics session; the meter's timer turns orange REC.",
            command::MINMAX,
            3,
        )
        .starts_from(Expect::mode("DC V").flags(&[(Flag::Record, false)]))
        .expect(Expect::new().flags(&[(Flag::Record, true)])),
        CaptureStep::with_command(
            "minmax_off",
            "The tool will stop the MIN/MAX/AVG statistics session; the timer returns to T.",
            command::MINMAX,
            3,
        )
        .starts_from(Expect::mode("DC V").flags(&[(Flag::Record, true)]))
        .expect(Expect::new().flags(&[(Flag::Record, false)])),
    ]
}
