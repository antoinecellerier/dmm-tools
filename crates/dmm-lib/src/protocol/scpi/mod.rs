//! Generic SCPI helpers shared by SCPI meters.
//!
//! The wire-level pieces of SCPI: newline-terminated line queries, the
//! `SYSTem:ERRor?` queue, `*IDN?` field splitting, `;`-separated reply fields
//! and numbers. Meter-specific dialects — poll queries, function and range
//! tables, sentinels, fingerprints and capture steps — live in their own
//! modules; opendm40 is in [`opendm40`].
//!
//! A descriptor-driven meter model that keeps those pieces as profile data
//! instead of a dedicated protocol type is a future enhancement
//! (`docs/future-improvements.md`, "SCPI meter profiles").

mod helpers;
pub(crate) mod opendm40;

pub(crate) use helpers::{Scpi, parse_idn, parse_number, split_fields};

/// Every label the family's meters build, for [`crate::text::all_texts`].
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn all_labels(out: &mut crate::text::Labels) {
    opendm40::all_labels(out);
}

/// Every unit the family's meters can carry, for [`crate::protocol::all_units`].
#[cfg(test)]
pub(crate) fn all_units(out: &mut crate::protocol::Units) {
    opendm40::all_units(out);
}
