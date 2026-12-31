/// One status flag, so consumers can enumerate flags instead of hand-listing fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Flag {
    Hold,
    Rel,
    AutoRange,
    Min,
    Max,
    Avg,
    LowBattery,
    HvWarning,
    PeakMax,
    PeakMin,
    LeadError,
    Comp,
    Record,
    LoZ,
    AtLoad,
    Void,
    Dc,
}

impl Flag {
    /// Every flag, in the order [`StatusFlags`]'s `Display` prints them; `Dc`
    /// last because it has no label and is never printed.
    pub const ALL: [Flag; StatusFlags::COUNT] = [
        Flag::Hold,
        Flag::Rel,
        Flag::AutoRange,
        Flag::Min,
        Flag::Max,
        Flag::Avg,
        Flag::LowBattery,
        Flag::HvWarning,
        Flag::PeakMax,
        Flag::PeakMin,
        Flag::LeadError,
        Flag::Comp,
        Flag::Record,
        Flag::LoZ,
        Flag::AtLoad,
        Flag::Void,
        Flag::Dc,
    ];

    /// Machine-readable snake_case name — the JSON/YAML key for this flag.
    /// Renaming one is a breaking change for downstream consumers.
    pub fn name(self) -> &'static str {
        match self {
            Flag::Hold => "hold",
            Flag::Rel => "rel",
            Flag::AutoRange => "auto_range",
            Flag::Min => "min",
            Flag::Max => "max",
            Flag::Avg => "avg",
            Flag::LowBattery => "low_battery",
            Flag::HvWarning => "hv_warning",
            Flag::PeakMax => "peak_max",
            Flag::PeakMin => "peak_min",
            Flag::LeadError => "lead_error",
            Flag::Comp => "comp",
            Flag::Record => "record",
            Flag::LoZ => "loz",
            Flag::AtLoad => "at_load",
            Flag::Void => "void",
            Flag::Dc => "dc",
        }
    }

    /// Short label as printed by [`StatusFlags`]'s `Display`.
    ///
    /// `None` for `Dc`: the DC/AC distinction is carried by the measurement
    /// mode, so it is never printed as a flag.
    pub fn label(self) -> Option<&'static str> {
        Some(match self {
            Flag::Hold => "HOLD",
            Flag::Rel => "REL",
            Flag::AutoRange => "AUTO",
            Flag::Min => "MIN",
            Flag::Max => "MAX",
            Flag::Avg => "AVG",
            Flag::LowBattery => "LOW BAT",
            Flag::HvWarning => "HV!",
            Flag::PeakMax => "P-MAX",
            Flag::PeakMin => "P-MIN",
            Flag::LeadError => "LEAD ERR",
            Flag::Comp => "COMP",
            Flag::Record => "REC",
            Flag::LoZ => "LoZ",
            Flag::AtLoad => "@load",
            Flag::Void => "VOID",
            Flag::Dc => return None,
        })
    }
}

/// The status annunciators a protocol family decodes from its frames.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StatusFlags {
    pub hold: bool,
    pub rel: bool,
    pub min: bool,
    pub max: bool,
    /// Average mode active (e.g. VC-880/VC-890 status byte 1 bit 1), the third
    /// step of the meter's MAX/MIN/AVG cycle.
    pub avg: bool,
    pub auto_range: bool,
    pub low_battery: bool,
    pub hv_warning: bool,
    pub dc: bool,
    pub peak_max: bool,
    pub peak_min: bool,
    pub lead_error: bool,
    pub comp: bool,
    pub record: bool,
    /// Low-impedance voltage measurement active (e.g. VC-890 byte 59 bit 2).
    pub loz: bool,
    /// The meter corrects V and P for its own voltage drop, so they are the
    /// load's (the DM40's power meter).
    pub at_load: bool,
    /// Reading marked invalid by the meter (e.g. VC-890 byte 59 bit 3, via
    /// misplug / reference-disconnect detection).
    pub void: bool,
}

impl StatusFlags {
    /// Number of flags in [`StatusFlags::as_pairs`] — i.e. every field.
    pub const COUNT: usize = 17;

    /// Value of a single flag. Exhaustive, so a new field fails to compile
    /// until it is wired into [`Flag`].
    pub fn get(&self, flag: Flag) -> bool {
        match flag {
            Flag::Hold => self.hold,
            Flag::Rel => self.rel,
            Flag::AutoRange => self.auto_range,
            Flag::Min => self.min,
            Flag::Max => self.max,
            Flag::Avg => self.avg,
            Flag::LowBattery => self.low_battery,
            Flag::HvWarning => self.hv_warning,
            Flag::PeakMax => self.peak_max,
            Flag::PeakMin => self.peak_min,
            Flag::LeadError => self.lead_error,
            Flag::Comp => self.comp,
            Flag::Record => self.record,
            Flag::LoZ => self.loz,
            Flag::AtLoad => self.at_load,
            Flag::Void => self.void,
            Flag::Dc => self.dc,
        }
    }

    /// Set a single flag. Exhaustive like [`StatusFlags::get`], for readers
    /// that rebuild the flags from an export's names or labels.
    pub fn set(&mut self, flag: Flag, on: bool) {
        let field = match flag {
            Flag::Hold => &mut self.hold,
            Flag::Rel => &mut self.rel,
            Flag::AutoRange => &mut self.auto_range,
            Flag::Min => &mut self.min,
            Flag::Max => &mut self.max,
            Flag::Avg => &mut self.avg,
            Flag::LowBattery => &mut self.low_battery,
            Flag::HvWarning => &mut self.hv_warning,
            Flag::PeakMax => &mut self.peak_max,
            Flag::PeakMin => &mut self.peak_min,
            Flag::LeadError => &mut self.lead_error,
            Flag::Comp => &mut self.comp,
            Flag::Record => &mut self.record,
            Flag::LoZ => &mut self.loz,
            Flag::AtLoad => &mut self.at_load,
            Flag::Void => &mut self.void,
            Flag::Dc => &mut self.dc,
        };
        *field = on;
    }

    /// The flags that are currently set, in [`Flag::ALL`] order.
    pub fn active(&self) -> impl Iterator<Item = Flag> + '_ {
        Flag::ALL.into_iter().filter(|&flag| self.get(flag))
    }

    /// Every flag as a `(machine-readable name, value)` pair, from [`Flag::ALL`].
    ///
    /// Exists so consumers that need to enumerate the flags — the CLI's JSON
    /// output, the capture report — don't each hand-maintain their own list.
    /// Those lists had already drifted: JSON was missing `loz` and `void`,
    /// and the capture report was missing five flags, so a VC-890 reading the
    /// meter had marked VOID looked clean in both.
    ///
    /// Names are snake_case and are part of those output formats; renaming one
    /// is a breaking change for downstream consumers.
    ///
    /// The element order is [`Flag::ALL`]'s, not the struct field order, and
    /// the JSON export writes its flags object in that order: reordering
    /// [`Flag::ALL`] changes the exported bytes, which `dmm-shared`'s export
    /// goldens pin.
    pub fn as_pairs(&self) -> [(&'static str, bool); Self::COUNT] {
        Flag::ALL.map(|flag| (flag.name(), self.get(flag)))
    }
}

impl std::fmt::Display for StatusFlags {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut first = true;
        for label in self.active().filter_map(Flag::label) {
            if !first {
                f.write_str(" ")?;
            }
            f.write_str(label)?;
            first = false;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// Every flag set through `set` reads back through `get`, and no other.
    #[test]
    fn set_reaches_every_flag() {
        for flag in Flag::ALL {
            let mut flags = StatusFlags::default();
            flags.set(flag, true);
            assert!(
                Flag::ALL.iter().all(|&f| flags.get(f) == (f == flag)),
                "{flag:?}"
            );
            flags.set(flag, false);
            assert_eq!(flags, StatusFlags::default());
        }
    }

    /// Every field set, spelled out as a full struct literal so that adding a
    /// field to `StatusFlags` breaks this helper until the flag is wired up.
    fn all_set() -> StatusFlags {
        StatusFlags {
            hold: true,
            rel: true,
            min: true,
            max: true,
            avg: true,
            auto_range: true,
            low_battery: true,
            hv_warning: true,
            dc: true,
            peak_max: true,
            peak_min: true,
            lead_error: true,
            comp: true,
            record: true,
            loz: true,
            at_load: true,
            void: true,
        }
    }

    #[test]
    fn display_hold_auto() {
        let flags = StatusFlags {
            hold: true,
            auto_range: true,
            ..Default::default()
        };
        assert_eq!(flags.to_string(), "HOLD AUTO");
    }

    #[test]
    fn display_only_auto() {
        let flags = StatusFlags {
            auto_range: true,
            ..Default::default()
        };
        assert_eq!(flags.to_string(), "AUTO");
    }

    #[test]
    fn new_flags_default_false() {
        let flags = StatusFlags::default();
        assert!(!flags.lead_error);
        assert!(!flags.comp);
        assert!(!flags.record);
    }

    #[test]
    fn display_lead_error() {
        let flags = StatusFlags {
            lead_error: true,
            ..Default::default()
        };
        assert!(flags.to_string().contains("LEAD ERR"));
    }

    #[test]
    fn display_comp_and_record() {
        let flags = StatusFlags {
            comp: true,
            record: true,
            ..Default::default()
        };
        let s = flags.to_string();
        assert!(s.contains("COMP"));
        assert!(s.contains("REC"));
    }

    #[test]
    fn all_flags_set_prints_every_label_in_order() {
        assert_eq!(
            all_set().to_string(),
            "HOLD REL AUTO MIN MAX AVG LOW BAT HV! P-MAX P-MIN LEAD ERR COMP REC LoZ @load VOID"
        );
    }

    #[test]
    fn active_covers_every_field() {
        assert_eq!(all_set().active().count(), StatusFlags::COUNT);

        let mut names: Vec<&str> = Flag::ALL.iter().map(|flag| flag.name()).collect();
        let total = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), total, "duplicate flag names in Flag::ALL");
    }

    /// Every variant, as an exhaustive match and as an array, so a new
    /// variant fails to compile here until it is listed.
    macro_rules! every_flag {
        ($($flag:ident),* $(,)?) => {{
            let _exhaustive = |f: Flag| match f {
                $(Flag::$flag)|* => {}
            };
            [$(Flag::$flag),*]
        }};
    }

    /// [`Flag::ALL`] is kept by hand; a flag it leaves out would vanish from
    /// JSON exports, capture reports and the golden fixtures' checks.
    #[test]
    fn all_lists_every_flag() {
        let every = every_flag!(
            Hold, Rel, AutoRange, Min, Max, Avg, LowBattery, HvWarning, PeakMax, PeakMin,
            LeadError, Comp, Record, LoZ, AtLoad, Void, Dc,
        );
        let all: HashSet<Flag> = Flag::ALL.into_iter().collect();
        assert_eq!(all.len(), Flag::ALL.len(), "ALL repeats a flag");
        assert_eq!(all, every.into_iter().collect());
    }

    #[test]
    fn as_pairs_names_match_flag_names() {
        let pairs = StatusFlags::default().as_pairs();
        let names = Flag::ALL.map(Flag::name);
        for (pair, name) in pairs.iter().zip(names.iter()) {
            assert_eq!(pair.0, *name);
        }

        for name in names {
            assert!(
                !name.is_empty()
                    && !name.starts_with('_')
                    && !name.ends_with('_')
                    && name
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
                "{name} is not snake_case ASCII"
            );
        }
    }

    #[test]
    fn dc_has_no_label_and_is_last() {
        assert!(Flag::Dc.label().is_none());
        assert_eq!(Flag::ALL.last(), Some(&Flag::Dc));
    }
}
