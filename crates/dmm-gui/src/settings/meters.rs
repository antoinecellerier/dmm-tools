//! What the user chose for one meter in one of its modes, under the
//! `meters` key of the settings file:
//!
//! ```json
//! "meters": {"ut181a": {"modes": {"V DC": {"pins": {"Max": true, "Min": false}}}}}
//! ```
//!
//! The meter is its registry id, the mode and the sub-values the library's
//! English names. Keys this build does not know are kept at every level, so
//! a file a newer build wrote loses nothing here.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The settings kept per meter, by its registry id.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Meters(BTreeMap<String, MeterSettings>);

/// One meter's settings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct MeterSettings {
    /// By the mode's name as a reading carries it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    modes: BTreeMap<String, ModeSettings>,
    #[serde(flatten)]
    unknown: BTreeMap<String, serde_json::Value>,
}

/// One mode's settings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct ModeSettings {
    /// Which sub-values stay in view when the others are folded, by name:
    /// both the pinned and the unpinned, so that a value the meter starts
    /// sending later is told from one the user turned off.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pins: BTreeMap<String, bool>,
    #[serde(flatten)]
    unknown: BTreeMap<String, serde_json::Value>,
}

impl MeterSettings {
    fn is_empty(&self) -> bool {
        self.modes.is_empty() && self.unknown.is_empty()
    }
}

impl ModeSettings {
    fn is_empty(&self) -> bool {
        self.pins.is_empty() && self.unknown.is_empty()
    }
}

impl Meters {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Which of `labels`, the sub-values `meter` sends in `mode`, the user
    /// pinned; `None` while the choice is automatic.
    ///
    /// Some meters send different sub-values under one mode name (a UT181A's
    /// comparison, then its MIN/MAX, both in `V DC`): a choice made for the
    /// one says nothing of the other, which stays automatic. Beside a value
    /// it names, one it does not is off.
    pub(crate) fn pins(&self, meter: &str, mode: &str, labels: &[&str]) -> Option<Vec<bool>> {
        let pins = &self.0.get(meter)?.modes.get(mode)?.pins;
        labels
            .iter()
            .any(|label| pins.contains_key(*label))
            .then(|| {
                labels
                    .iter()
                    .map(|label| pins.get(*label).copied().unwrap_or(false))
                    .collect()
            })
    }

    /// Keep the user's choice for every value on offer, on or off.
    pub(crate) fn set_pins<'a>(
        &mut self,
        meter: &str,
        mode: &str,
        pins: impl IntoIterator<Item = (&'a str, bool)>,
    ) {
        let meter = self.0.entry(meter.to_owned()).or_default();
        let mode = meter.modes.entry(mode.to_owned()).or_default();
        for (label, on) in pins {
            mode.pins.insert(label.to_owned(), on);
        }
    }

    /// Back to automatic for `labels`, the values on offer: what was chosen
    /// for others the meter sends under the same mode name stands.
    pub(crate) fn clear_pins(&mut self, meter: &str, mode: &str, labels: &[&str]) {
        let Some(kept) = self.0.get_mut(meter) else {
            return;
        };
        if let Some(settings) = kept.modes.get_mut(mode) {
            for label in labels {
                settings.pins.remove(*label);
            }
            if settings.is_empty() {
                kept.modes.remove(mode);
            }
        }
        if kept.is_empty() {
            self.0.remove(meter);
        }
    }
}

/// Read the settings per meter, falling back to none on a value of another
/// shape: that is not worth refusing the whole settings file for.
pub(super) fn lenient<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Meters, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(value).unwrap_or_else(|e| {
        log::warn!("the settings file's choices per meter cannot be read, using none: {e}");
        Meters::default()
    }))
}

#[cfg(test)]
mod tests {
    use super::super::Settings;
    use super::*;

    const COMP: [&str; 3] = ["COMP INNER", "High", "Low"];
    const MIN_MAX: [&str; 3] = ["Max", "Average", "Min"];

    fn json(meters: &Meters) -> String {
        serde_json::to_string(meters).unwrap()
    }

    #[test]
    fn a_mode_never_chosen_for_is_automatic() {
        let mut meters = Meters::default();
        assert_eq!(meters.pins("ut181a", "V DC", &MIN_MAX), None);
        meters.set_pins("ut181a", "V DC", [("Max", true), ("Min", false)]);
        assert_eq!(meters.pins("ut181a", "V AC", &MIN_MAX), None);
        assert_eq!(meters.pins("ut171a", "V DC", &MIN_MAX), None);
    }

    #[test]
    fn a_value_the_choice_does_not_name_is_off_beside_one_it_names() {
        let mut meters = Meters::default();
        meters.set_pins("ut181a", "V DC", [("Max", true), ("Min", false)]);
        assert_eq!(
            meters.pins("ut181a", "V DC", &MIN_MAX),
            Some(vec![true, false, false])
        );
    }

    /// A UT181A names its mode `V DC` through a comparison and a MIN/MAX
    /// alike: each keeps a choice of its own, and going back to automatic
    /// takes only the one on screen.
    #[test]
    fn a_comparison_and_min_max_under_one_mode_do_not_mix() {
        let mut meters = Meters::default();
        meters.set_pins("ut181a", "V DC", COMP.map(|l| (l, l != "Low")));
        assert_eq!(meters.pins("ut181a", "V DC", &MIN_MAX), None);
        meters.set_pins("ut181a", "V DC", MIN_MAX.map(|l| (l, l == "Average")));
        assert_eq!(
            meters.pins("ut181a", "V DC", &COMP),
            Some(vec![true, true, false])
        );
        meters.clear_pins("ut181a", "V DC", &COMP);
        assert_eq!(meters.pins("ut181a", "V DC", &COMP), None);
        assert_eq!(
            meters.pins("ut181a", "V DC", &MIN_MAX),
            Some(vec![false, true, false])
        );
        meters.clear_pins("ut181a", "V DC", &MIN_MAX);
        assert!(meters.is_empty(), "left {}", json(&meters));
    }

    /// Every value unpinned is a choice, not the lack of one.
    #[test]
    fn nothing_pinned_is_still_a_choice() {
        let mut meters = Meters::default();
        meters.set_pins("ut181a", "V DC", MIN_MAX.map(|l| (l, false)));
        assert_eq!(
            meters.pins("ut181a", "V DC", &MIN_MAX),
            Some(vec![false; 3])
        );
    }

    #[test]
    fn the_shape_in_the_file() {
        let mut settings = Settings::default();
        let file = |s: &Settings| serde_json::to_value(s).unwrap();
        assert!(file(&settings).get("meters").is_none(), "written empty");
        settings.meters.set_pins(
            "opendm40",
            "AC+DC Power",
            [("Voltage", true), ("PF", false)],
        );
        let saved = file(&settings);
        assert_eq!(
            saved["meters"],
            serde_json::json!({
                "opendm40": {"modes": {"AC+DC Power": {"pins": {"Voltage": true, "PF": false}}}}
            })
        );
        let read: Settings = serde_json::from_value(saved).unwrap();
        assert_eq!(read.meters, settings.meters);
    }

    /// What a newer build keeps beside the pins, at both levels, outlives a
    /// choice made here and a return to automatic.
    #[test]
    fn nested_keys_this_build_does_not_know_are_kept() {
        let text = r#"{"ut181a":{"modes":{"V DC":{"pins":{"Max":true},"traces":{"Max":true}}},"nickname":"bench"}}"#;
        let mut meters: Meters = serde_json::from_str(text).unwrap();
        assert_eq!(json(&meters), text);
        meters.set_pins("ut181a", "V DC", [("Max", false)]);
        assert_eq!(json(&meters), text.replacen("true", "false", 1));
        meters.clear_pins("ut181a", "V DC", &MIN_MAX);
        assert_eq!(
            json(&meters),
            r#"{"ut181a":{"modes":{"V DC":{"traces":{"Max":true}}},"nickname":"bench"}}"#
        );
    }

    /// The rest of the file is read all the same.
    #[test]
    fn a_malformed_value_is_automatic() {
        for bad in [
            r#""all""#,
            "null",
            "[1]",
            r#"{"ut181a":{"modes":{"V DC":{"pins":["Max"]}}}}"#,
        ] {
            let text = format!(r#"{{"zoom_pct":130,"meters":{bad}}}"#);
            let settings: Settings = serde_json::from_str(&text).unwrap();
            assert!(settings.meters.is_empty(), "{bad}");
            assert_eq!(settings.zoom_pct, 130, "{bad}");
        }
    }
}
