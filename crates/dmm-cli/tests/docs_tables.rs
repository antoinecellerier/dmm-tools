//! Keeps the device tables in `docs/cli-reference.md` and `README.md` honest
//! about the registry.
//!
//! Adding a meter used to mean hand-editing the same ids, aliases, names and
//! issue links in both files, and they drifted. Each file now delimits its
//! table with `<!-- devices:start -->` / `<!-- devices:end -->` (an HTML
//! comment, invisible on GitHub), but the two are treated differently: the CLI
//! reference's block is generated from the registry, while the README's stays
//! hand-written — it is editorial — and is checked for omissions and for the
//! issue each row links.
//!
//! `UPDATE_DOCS=1 cargo test -p dmm-cli` rewrites the generated block; a plain
//! run fails with a diff. This lives in `dmm-cli` because that is the binary
//! whose `--help` and reference the tables describe. The table is repository
//! markdown, not terminal help, so it is rendered here rather than in
//! `dmm_shared::help`; the tags come from there, shared with `--help`.
//!
//! The reference's `dmm-cli command` tables stay hand-written, as their
//! descriptions are, and are only checked against what each family advertises.

mod common;

use common::{repo_root, unified_diff};
use dmm_lib::protocol::{DeviceFamily, registry};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

const START: &str = "<!-- devices:start -->";
const END: &str = "<!-- devices:end -->";

/// The CLI reference's `--device` table: one row per selectable device,
/// grouped under a bold row per brand as `--help` groups them.
///
/// The Description column is the model name plus the same tag `--help`
/// appends ([`dmm_shared::help::device_tag`]), so the two cannot disagree
/// about which devices are experimental. Counts, form factor and which models
/// share a protocol table stay in `docs/supported-devices.md`, which the
/// reference links to.
fn cli_reference_table() -> String {
    let mut table = String::from("| Value | Aliases | Description |\n|---|---|---|");
    // Auto leads the table and carries the default tag: it is what `--device`
    // does when nothing names a meter, and the one value that is not a
    // registry entry. Its description links to the design the way the rows
    // below send a reader to `supported-devices.md`.
    table.push_str(&format!(
        "\n| `{}` |  | [{}](detection-design.md) (default) |",
        registry::AUTO_DEVICE_ID,
        dmm_shared::help::english().auto_description()
    ));
    for (brand, rows) in registry::brand_groups() {
        table.push_str(&format!("\n| **{}** |  |  |", brand.name()));
        for row in rows {
            let aliases: Vec<String> = row.aliases().iter().map(|a| format!("`{a}`")).collect();
            let tag = dmm_shared::help::english()
                .device_tag(row.device, true)
                .expect("every row is tagged");
            let description = format!("{} ({tag})", row.model_name());
            table.push_str(&format!(
                "\n| `{}` | {} | {description} |",
                row.id(),
                aliases.join(", ")
            ));
        }
    }
    table
}

/// A doc's full text and the byte range its marked block spans.
///
/// The markers sit on their own lines, so the block owns the newline after the
/// opening one and the one before the closing one.
fn marked_block(relative: &str) -> (PathBuf, String, std::ops::Range<usize>) {
    let path = repo_root().join(relative);
    let text = std::fs::read_to_string(&path).expect("read doc");
    let start = text.find(START).expect("start marker") + START.len();
    let end = start + text[start..].find(END).expect("end marker");
    (path, text, start..end)
}

/// Each hardware protocol family as `(its name, model display names)`, in
/// registry order.
fn hardware_families() -> Vec<(String, Vec<&'static str>)> {
    let mut families: Vec<(DeviceFamily, Vec<&'static str>)> = Vec::new();
    for device in registry::DEVICES {
        // The README answers "will my meter work"; the mock is not a meter.
        if !device.requires_hardware {
            continue;
        }
        match families.iter_mut().find(|(f, _)| *f == device.family) {
            Some((_, models)) => models.push(device.display_name()),
            None => families.push((device.family, vec![device.display_name()])),
        }
    }
    families
        .into_iter()
        .map(|(family, models)| (family.to_string(), models))
        .collect()
}

/// The display name and each model it lists: "Brymen BM829s/BM827s" names
/// the BM829s and the BM827s too. "UT71C/D/E" abbreviates, so a piece too
/// short to stand alone does not count.
fn listed_models(display_name: &str) -> impl Iterator<Item = &str> {
    let models = display_name.rsplit(' ').next().unwrap_or(display_name);
    std::iter::once(display_name).chain(models.split('/').filter(|m| m.len() > 3))
}

#[test]
fn cli_reference_device_table_matches_the_registry() {
    let relative = "docs/cli-reference.md";
    let rendered = cli_reference_table();
    let (path, text, block) = marked_block(relative);
    let wanted = format!("\n{rendered}\n");
    if text[block.clone()] == wanted {
        return;
    }
    if std::env::var_os("UPDATE_DOCS").is_some() {
        let updated = format!("{}{wanted}{}", &text[..block.start], &text[block.end..]);
        dmm_shared::write_atomic(&path, updated.as_bytes()).expect("rewrite doc");
        return;
    }
    panic!(
        "{relative} is out of date with the device registry:\n\n{}\nrun `UPDATE_DOCS=1 cargo test -p dmm-cli` to regenerate",
        unified_diff(relative, &text[block], &wanted, "from the registry")
    );
}

/// The README's table is hand-written on purpose — it abbreviates runs of
/// models ("UT161B/D/E"), prefixes the brand a reader would search for, and
/// gives each link a status no enum holds — so this checks what can be checked
/// without rendering it: nothing is missing, and every link is right.
///
/// Coverage is per protocol family, because the abbreviations mean a model
/// need not appear under its own display name: a family counts as listed when
/// the block names it (`DeviceFamily`'s `Display`) or any one of its models,
/// including one model of an entry that lists several ("Brymen BM829s/BM827s").
/// Every verification issue must be linked, so a new experimental family cannot
/// ship without a row pointing readers at where to help.
///
/// Links are per device: a row links one issue at most, and a row naming a
/// model links that model's issue, or none if it has none. A model an
/// abbreviation hides ("UT71A/B" for the UT71B) names no row, so only the
/// whole-table check covers its issue.
#[test]
fn readme_device_table_names_every_family_and_issue() {
    let (_, text, block) = marked_block("README.md");
    let block = &text[block];
    for (family_name, models) in hardware_families() {
        assert!(
            block.contains(&family_name)
                || models
                    .iter()
                    .flat_map(|m| listed_models(m))
                    .any(|m| block.contains(m)),
            "README device table names neither the {family_name} family nor any of its models {models:?}"
        );
    }
    for row in block.lines() {
        assert!(
            row.matches("/issues/").count() <= 1,
            "README device table row links more than one issue: {row}"
        );
    }
    for device in registry::DEVICES {
        if !device.requires_hardware {
            continue;
        }
        // With the closing bracket, so #1 does not match a link to #16.
        let link = ((device.new_protocol)().profile().verification_issue)
            .map(|issue| format!("/issues/{issue})"));
        if let Some(link) = &link {
            assert!(
                block.contains(link),
                "README device table has no link to verification issue {link} ({})",
                device.id
            );
        }
        for row in block.lines() {
            let Some(meter) = row.split('|').nth(1) else {
                continue;
            };
            if !listed_models(device.display_name()).any(|m| names_model(meter, m)) {
                continue;
            }
            match &link {
                Some(link) => assert!(
                    row.contains(link),
                    "README device table row names {} but does not link its issue {link}: {row}",
                    device.id
                ),
                None => assert!(
                    !row.contains("/issues/"),
                    "README device table row names {}, which has no issue, yet links one: {row}",
                    device.id
                ),
            }
        }
    }
}

/// Whether `cell` names `model` as a whole name: "UT71A" is not named by
/// "UT171A", nor "ZT-5B" by "ZT-5BQ" or "ZT-5B-X", nor "UT61B" by "UT61B+".
fn names_model(cell: &str, model: &str) -> bool {
    let part = |c: char| c.is_ascii_alphanumeric() || c == '+' || c == '-';
    cell.match_indices(model)
        .any(|(at, _)| !cell[..at].ends_with(part) && !cell[at + model.len()..].starts_with(part))
}

#[test]
fn cli_reference_table_lists_every_id_and_alias() {
    let table = cli_reference_table();
    // Pasted into markdown verbatim, so a stray leading or trailing
    // newline would move the `<!-- devices:end -->` marker.
    assert!(
        !table.starts_with('\n') && !table.ends_with('\n'),
        "{table}"
    );
    for line in table.lines() {
        assert!(line.starts_with("| ") && line.ends_with(" |") || line == "|---|---|---|");
        assert_eq!(line.matches('|').count(), 4, "{line}");
    }
    for device in registry::DEVICES {
        assert!(table.contains(&format!("`{}`", device.id)), "{}", device.id);
        for alias in device.aliases {
            assert!(table.contains(&format!("`{alias}`")), "{alias}");
        }
    }
}

/// `--help` and the reference table tag devices the same way; a mismatch
/// would have a user reading "verified" in the docs and a yellow warning
/// on the terminal.
#[test]
fn cli_reference_tags_default_experimental_and_mock() {
    let table = cli_reference_table();
    // The default is detection, not a model: `auto` carries the tag and
    // leads the table, and no meter claims it.
    let first_row = table.lines().nth(2).expect("a first device row");
    assert_eq!(
        first_row,
        "| `auto` |  | [Detect the connected meter](detection-design.md) (default) |"
    );
    assert!(table.contains("| UT61E+ (verified) |"), "{table}");
    assert!(
        table.contains(
            "| **Voltcraft** |  |  |\n| `vc650bt` | `vc-650bt` | VC650BT (experimental) |"
        ),
        "{table}"
    );
    assert_eq!(table.matches("default").count(), 1, "{table}");
    assert!(table.contains("| UT171A/B/C (experimental) |"), "{table}");
    assert!(table.contains("| UT181A (partly verified) |"), "{table}");
    assert!(
        table.contains("| Mock UT61E+ (no hardware required) |"),
        "{table}"
    );
}

/// The Description paragraph links every command section, in the order the
/// sections come.
#[test]
fn cli_reference_description_links_every_command_section() {
    let text = std::fs::read_to_string(repo_root().join("docs/cli-reference.md")).unwrap();
    let sections: Vec<&str> = text
        .lines()
        .filter_map(|l| l.strip_prefix("### dmm-cli "))
        .collect();
    let description = text
        .split("## Description\n")
        .nth(1)
        .and_then(|rest| rest.trim_start().split("\n\n").next())
        .expect("the Description paragraph");
    let linked: Vec<&str> = description
        .split("(#dmm-cli-")
        .skip(1)
        .filter_map(|rest| rest.split(')').next())
        .collect();
    assert_eq!(linked, sections);
}

/// The heading of the `dmm-cli command` table that lists `family`'s commands;
/// `None` for a family that takes none, and for the mock, whose commands are
/// the meter's it stands in for.
fn command_table(family: DeviceFamily) -> Option<&'static str> {
    match family {
        DeviceFamily::Ut61EPlus => Some("UT61E+ commands"),
        DeviceFamily::Ut181a => Some("UT181A commands"),
        DeviceFamily::Ut171 => Some("UT171 commands"),
        DeviceFamily::Vc880 | DeviceFamily::Vc890 => Some("VC-880 / VC650BT / VC-890 commands"),
        DeviceFamily::Zotek => Some("ZOTEK commands"),
        DeviceFamily::Eevblog121gw => Some("EEVblog 121GW commands"),
        DeviceFamily::Owon => Some("OWON and Voltcraft VC871 / VC891 / VC915 / VC925 PV commands"),
        DeviceFamily::Scpi => Some("opendm40 commands"),
        DeviceFamily::Ut8802
        | DeviceFamily::Ut8803
        | DeviceFamily::Ut80x
        | DeviceFamily::Bm78xbt
        | DeviceFamily::Bm86x
        | DeviceFamily::Bm82x
        | DeviceFamily::Bm52x
        | DeviceFamily::Mock => None,
    }
}

/// Each `#### ... commands` table of the `dmm-cli command` section, by heading:
/// the words in its first column.
fn documented_commands(reference: &str) -> BTreeMap<&str, BTreeSet<&str>> {
    let section = reference
        .split("### dmm-cli command\n")
        .nth(1)
        .and_then(|rest| rest.split("\n### ").next())
        .expect("the `dmm-cli command` section");
    let mut tables: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let mut heading = None;
    for line in section.lines() {
        if let Some(title) = line.strip_prefix("#### ") {
            heading = title.ends_with(" commands").then_some(title);
        } else if let Some(title) = heading
            && let Some(row) = line.strip_prefix("| `")
            && let Some((word, _)) = row.split_once('`')
        {
            tables.entry(title).or_default().insert(word);
        }
    }
    tables
}

/// Each family's table lists what its models advertise, together, and a family
/// with no table advertises nothing, so a command added to a profile can't go
/// undocumented and a table can't name one nobody takes.
#[test]
fn cli_reference_command_tables_match_the_profiles() {
    let text = std::fs::read_to_string(repo_root().join("docs/cli-reference.md")).unwrap();
    let mut advertised: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for device in registry::DEVICES {
        let protocol = (device.new_protocol)();
        let commands = protocol.profile().supported_commands;
        match command_table(device.family) {
            Some(heading) => advertised
                .entry(heading)
                .or_default()
                .extend(commands.iter().copied()),
            None if device.family == DeviceFamily::Mock => {}
            None => assert!(
                commands.is_empty(),
                "{} advertises {commands:?} but its family has no table",
                device.id
            ),
        }
    }
    assert_eq!(documented_commands(&text), advertised);
}
