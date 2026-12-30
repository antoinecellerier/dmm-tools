# Localization Design

dmm-gui and dmm-cli speak the user's language using [Fluent](https://projectfluent.org/): English, Brazilian Portuguese, French, Japanese, Simplified Chinese and Spanish. The first request came in [issue #35](https://github.com/antoinecellerier/dmm-tools/issues/35), from a reporter whose wrapper translated `capture`'s prompts and, by piping stdio, lost its review step and `detect`. The issue names the capture flow as the place translation helps most, for Brymen meters sold in Brazil under the Minipa brand, and came with an offer to contribute and review a pt-BR translation. `capture` now speaks the user's language, and its step instructions can be read in the user's own translation (see [Ruled out](#ruled-out)), so a run needs no wrapper.

One principle runs through every section. **Canonical English stays the data.** The library's strings stay what they are and keep serving as keys, file contents and saved settings. Translation happens in the apps, at the moment text reaches the screen or the terminal.

## What gets translated

Translated:

- GUI text: labels, tooltips, toasts, dialogs, accessibility names, the Linux desktop entry's comment
- `dmm_shared::help`, which both binaries print
- library labels: modes, ranges, sub-values, flags, links, meter keys
- library errors, device names, activation steps, alarm limits and breach notes
- spec-data notes, guarded (see [Library fixed text](#library-fixed-text))
- the CLI's stderr prose and `--help`, clap's headings and command-line errors included
- dmm-gui's `--help` and the command-line errors it prints before its window opens
- `capture`'s own prompts, notices and closing lines, which a shipped language may leave English

Stays English:

- every data format: CSV, JSON, replay, capture YAML, export file names
- `read`'s stdout line, `get --format json`, and every token typed on a command line, such as `set` arguments
- logs, including the library warnings shown by default
- in `capture`: the step instructions, unless the user translates them for themselves; the readings it echoes and the report; `--list-steps` and `triage`
- What's New (`CHANGELOG.md`), the shell completion scripts
- the user docs and their screenshots, but for the README and its picture (see [User documentation](#user-documentation))
- unit symbols, decimal points, timestamps — except in what a screen reader says (see [Writing messages](#writing-messages))
- theme names, which are also setting values, `--theme` arguments and file names

The messages split by source, one file or folder each under `i18n/<locale>/`:

| Source | Files |
|---|---|
| GUI | `gui/` |
| CLI prose | `cli/` |
| `capture`'s own text | `cli/capture.ftl` |
| CLI `--help` | `cli-help.ftl` |
| GUI `--help` | `gui-help.ftl`, `gui/command-line.ftl` |
| `dmm_shared::help`, clap's words and errors | `shared.ftl` |
| Library labels, keys and activation steps | `lib.ftl` |
| Spec text | `lib-specs.ftl`, `lib-spec-templates.ftl` |
| Library names, errors and alarms | `lib-names.ftl`, `lib-errors.ftl`, `lib-alarm.ftl` |

**Numbers keep their point.** The meter's LCD shows a `.`, input fields parse only `.`, and the reference-lines field accepts `,` (alongside `;` and a space) as a separator, so `1,5` reads as two values. A localized decimal comma would break all three.

**Logs stay English.** An issue report then always comes with diagnostics that can be read whatever the reporter's language. `triage` also parses library log lines as data.

## Library labels are identifiers too

`Measurement.mode`, `unit` and `range_label`, `AuxValue.label` and `Choice.label` are English `Cow<'static, str>` values. For the first three, see "Static strings in readings" in [architecture.md](architecture.md). Most come from static tables, but some families build them at run time. Each one is also:

- a match key for spec tables and capture expectations;
- the text a user types in `dmm-cli set mode`;
- a value in the CSV/JSON `mode` and `auxN_label` columns, and part of the export file name;
- a saved setting key: the GUI remembers the pinned sub-values and the traces drawn by mode and aux label.

`Flag` already separates the two roles: `name()` is the key and `label()` is the text. But the CSV `flags` cell holds the labels, and import reads them back, so they are part of the file format.

**Translate at display time.** Renaming a label at its source would change exported files, break saved settings and break the `set` arguments people already use. Looking up a translation just before drawing changes none of these.

**dmm-lib stays Fluent-free.** The library stays self-contained (`.claude/rules/protocol.md`). It provides English text and structure, and the apps provide the translations.

## Fluent in the apps

An `l10n` module in `dmm-shared` holds the loader, the language choice and the shared messages, because both binaries must agree on them. Resources go in `i18n/<locale>/`, one file per screen area, with `en-US` as the reference.

**Plain `fluent-bundle`.** It adds a dozen crates and reads several files per language into one bundle. `i18n-embed` with `i18n-embed-fl` checks message IDs at compile time, but adds over forty crates, fails `cargo deny` on an unmaintained dependency, and takes one file per crate. `fluent-templates` loads into a static and finds a broken file only at run time. In place of `fl!`, `tr!` takes only a literal ID, and a test checks every ID and variable used against the en-US files.

**Translations can be tried without a build** (`DMM_TOOLS_L10N_DIR`, [development.md](development.md#translations)), so a translator can check their work in a release binary.

**A handle in the GUI, one localizer per run in the CLI.** The GUI keeps its localizer in its app state and replaces it on a language switch, and tests build their own, so tests running in parallel don't race on shared state. A dmm-cli run speaks one language throughout, from every corner of the command tree, so `main` sets one process-wide (`crates/dmm-cli/src/l10n.rs`). dmm-gui builds its first localizer before parsing the command line, so `--help` and the errors before the window opens speak the window's language.

**Embedded resources.** The `.ftl` files are compiled into the binaries, so a release archive keeps working wherever it is unpacked.

**No bidi isolation marks.** By default Fluent wraps each placeable in U+2068/U+2069. egui hides them when drawing, but they would still end up in stderr, copied text, screen-reader names and test assertions. `set_use_isolating(false)` turns them off. The right-to-left scripts that need them are out of scope anyway (see [Scripts, fonts and layout](#scripts-fonts-and-layout)).

**Pre-formatted numbers.** A raw `f64` passed to Fluent loses the app's precision: `5.0` prints as "5". Readings and statistics go into messages as already-formatted strings. Formatted in Rust, they keep the English decimal point in every language (`1.5 h`, `1.2K`, a reading's decimals): locale number formatting is out of scope.

**No message cache.** Each frame formats its text again, about 0.2 µs per message: 25–70 µs a frame, against frames of 0.6–1.8 ms. A cache, and clearing it on a language switch, would pay off only past about 0.3 ms.

## Choosing the language

A `language` field in `SharedSettings` (empty means follow the system) is shared by both binaries. dmm-cli takes `--lang`, and the GUI's Settings has a Language row listing System, then each language by its own name. dmm-gui takes no `--lang`: its `--help` speaks the language its window would. The GUI switches immediately, because an immediate-mode UI redraws every label on the next frame anyway; a connection notice is worded on every frame from the failure it holds, so it follows too, and only a toast already on screen and a marker's recorded reading and alarm note keep their language.

Without a setting, `sys-locale` reports the system language: the UI language on Windows, the preferred-languages list on macOS, and the locale variables on Unix, where it returns `LANGUAGE` first and reduces `C.UTF-8` to "C", so it can't apply gettext's C-locale rule itself.

**C locale means English.** Scripts, cron jobs and the screenshot pipeline set `LC_ALL=C` and need English, even on Debian and Ubuntu desktops, which set `LANGUAGE`, so the apps apply gettext's rule themselves before asking `sys-locale`. They do so on every platform: the test helpers rely on it on the macOS and Windows runners too. The order, and the platforms where no variable set counts as C too, are `resolve` in `crates/dmm-shared/src/l10n/lang.rs`.

## Library fixed text

Each kind of library text is translated by the mechanism that fits it:

- **Enum labels.** `Flag`, `Link`, `MainLabel` and `Brand` are enums, so their names translate by variant, through an exhaustive `match` over the hand-written `lib-names.ftl`. Of the brands only the simulated meters' heading translates: real brands are names. `Stability` translates with the help text that tags device lists.
- **Strings.** Mode, range and aux labels, meter keys, device names, activation steps and spec notes are strings. The apps look them up the way gettext does, by their English text plus the kind of text the caller is drawing.

The key is the kind of text as well as its English: "Capacitance" is a mode on one meter and a sub-value on another, and translators may want different words for each. IDs are readable (`mode-capacitance`, `aux-period`), never hashed, and a label read from a replay or an import is found the same way as a live one. Lookup is case-sensitive. `Localizer::label` in `crates/dmm-shared/src/l10n/lib_index.rs` does the lookup.

**Unit-only labels are not listed.** A label made only of numbers, unit symbols and SI prefixes, such as "200mV", "-40~1000°C" or "kΩ", has nothing to translate, so it gets no message and shows as the library wrote it. That leaves out almost every range, and modes such as "mA". Words printed beside a unit, such as "AC", "DC", "Auto" and "REL", are listed, because some languages translate them. The rule is `is_units_only` in `lib_index.rs`.

**Mode qualifiers are translated once.** Some families build a mode by putting a word around another: "LPF" and "Peak" before it on OWON's meters, "peak" after it on ZOTEK's, "REL" after it on the UT181A. Their decoders accept every combination, most of which no real meter shows, and translators shouldn't face each one. So `lib.ftl` carries the word once, as a message with a `$mode` variable a translator may move, and leaves out the modes it composes; `Localizer::label` takes such a mode apart.

**Spec text that repeats is translated once.** Tables repeat one sentence with other values ("Fuse 10A 1000V", "Fuse 0.5A 250V") and one band with a display's mark after it ("30 - 100% of MR (4000 counts)"), and a message each would have translators redo one sentence per value. The hand-written `lib-spec-templates.ftl` holds a message with slots for each such shape, and `lib-specs.ftl` lists only what its text slots hold. The slot rules are in `crates/dmm-shared/src/l10n/spec_templates.rs`.

The en-US `lib.ftl` and `lib-specs.ftl`, which holds the spec text, are generated, so a label a family adds cannot go untranslated unseen:

- `dmm_lib::text::all_texts()` (behind `test-support`) lists every string the library can show, with its kind: device names and activation steps from the registry, notes from the spec tables, and labels from each family's `all_labels()`. That runs the family's label builder over every possible input, so labels built at run time from a finite set of parts are listed too. Fallbacks like `Unknown(0x..)` stay English.
- The `lib_ftl` test in `crates/dmm-shared/src/l10n/lib_ftl.rs` writes the files on request, the way dmm-cli's `docs_snippets.rs` keeps the docs' CLI examples current. It only adds entries and reports orphaned ones, never renaming an ID: whether a changed English keeps its translations is decided by hand, by the rule under [Translations](#translations), with the steps in [development.md](development.md#translations).
- Tests in `crates/dmm-lib/src/text.rs` check that every label the golden fixtures decode to is listed, and the families that build labels check theirs with its `assert_listed`.

**English text is the lookup key.** dmm-lib's strings and stored data don't change; for translation the library carries only `all_labels()` and the enumerator. Translators decide label by label, abbreviations and flags included. One lookup serves the whole reading area, so labels don't come out half-translated. A translator may keep "DC V" and "HOLD" as the meter prints them.

**Spec numbers survive translation.** A translated spec note, input or accuracy band must carry its English's numbers, each with its sign, ± and unit, in any order, since a translation may reorder clauses; a decimal comma counts as a point, regrouped thousands ("1 000") do not, and a text that fails is shown in English. The check can't catch a flipped comparison or a lost "typical", so the specifications panel shows the English on hover wherever the text differs. `Localizer::spec_text` in `lib_index.rs` holds the rules.

## Library run-time text

Some library errors build their English message at run time with `format!`, so their text cannot be looked up. They split by who reads them:

| Group | Errors | Treatment |
|---|---|---|
| Developer diagnostics | `InvalidResponse`, `Replay`, `Hid` | Lead-in translated, detail stays English |
| Built from sentences | `UnsupportedCommand`, `CommandRejected`, `WrongMeter`, `Bluetooth` | A reason enum per error |
| Already structured | the rest of `Error`'s variants | Translated by variant and fields |

The reason enums' details:

- `Bluetooth` keeps a variant that passes the Bluetooth stack's own error text through unchanged.
- Button names (RANGE, SELECT) inside a reason stay as the meter prints them.
- Mode labels inside a reason go through the lookup in [Library fixed text](#library-fixed-text).

The library's `Display` stays the English rendering, used by logs and by library users without Fluent. `crates/dmm-shared/src/l10n/errors.rs` renders each error and reason through the hand-written `lib-errors.ftl`, and tests check each en-US rendering against the library's English.

**Structure, not sentences.** The renderer is an exhaustive `match`, so a reason added without a message fails to compile. Matching on error text would fail silently instead.

**Alarm text comes from the breach's fields.** The library words an alarm's limits and breach notes with `format!`; `l10n/alarm.rs` words them again from `Breach`'s fields, through `lib-alarm.ftl`. A breach's marker note is written in the user's language, as a note they typed would be, since they read it and can edit it; recordings and exports keep it as written.

## Writing messages

- **Whole sentences.** A message never joins fragments. What would otherwise be assembled from pieces is one message using Fluent selectors and CLDR plural rules: the "{n} unexported {samples} and unsaved changes to {markers}" prompt, its plural nouns, and the screen reader's live-region summary.
- **Spoken units by name.** A screen reader spells a unit symbol out letter by letter ("mV" as "m V"), so the spoken reading and the plot's summary say units by name, in the language, and the screen keeps the symbols. One message per base unit takes the SI prefix's word: joining a prefix to a unit is the one fragment join allowed, as it holds in every language the apps speak. The rest is `spoken_unit` in `crates/dmm-gui/src/display/text.rs`.
- **Shortcuts after the sentence.** A tooltip says what its button does and never names the key: `tr_keys!` adds the key from the bindings through one message, `shortcuts-key-hint`, so a rebinding reaches it, macOS shows Cmd, an action left without a key drops the hint, and a language writes each sentence once.
- **Key names are messages.** Keyboards print their keys in the local language, so Ctrl, Space and the arrows each have a message (`shortcuts-key-*`); on a Mac the modifiers show as symbols.
- **Easy to miss:** the file-type names in rfd's save and open dialogs, accessibility names set through `WidgetInfo`, and the `Comment` line of the Linux desktop entry: the GUI writes the entry from `assets/dmm-tools.desktop`, which stays English, adding a `Comment[<locale>]` line for each language that translates `desktop-comment`, as the desktop picks the line by its own locale, not the app's.

## Scripts, fonts and layout

| Script | Coverage |
|---|---|
| Latin, Cyrillic | Bundled fonts (Ubuntu-Light, with Hack as fallback) |
| Greek | Partial in Ubuntu-Light; check before offering a Greek translation |
| Chinese, Japanese, Korean | A system font (`app/system_fonts.rs`), so it depends on the user's installed fonts |
| Arabic, Hebrew, Persian | Not possible: egui has no bidirectional text or right-to-left layout |

Most of the layout measures its text. The places longer strings strain are:

- fixed widths on toasts, the shortcut-help columns and the specs columns;
- truncated labels in the device and marker lists;
- the top bar, whose width sets the window's minimum width;
- the big meter, whose fit shrinks the reading when the notice title above it gets longer.

**A padding pseudo-locale finds layout bugs.** `fluent-pseudo` lengthens text by doubling lowercase vowels, which leaves capitals like HOLD, REL and AUTO, and the reading area full of them, at their original width, so the apps pad every message with a transform of their own instead. `DMM_TOOLS_PSEUDO_LOCALE` switches it on ([development.md](development.md#translations)); verify-gui can set it, and the pseudo-locale never appears in the Language row.

## Tests and pipelines

Many tests check English text or find a widget by its label. Each builds a localizer pinned to en-US, so a developer with a French desktop gets the same results. `scripts/doc-screenshots.sh` and verify-gui set `LC_ALL=C`, which the C-locale rule turns into English. Doc screenshots stay English, as their scenes click at positions that assume English widths, but for the README's hero, taken once per README language: its scene loads its state from the recording and clicks only an empty spot.

The checks on the resources, listed in [development.md](development.md#translations), fail the build on a broken translation (a wrong variable or plural, a lost `--option`, `code` span or spec number), on a `tr!` call naming no en-US message, and on a library label missing from `lib.ftl`. They never fail on a missing translation.

## Translations

- **Contributions** start as pull requests against the `.ftl` files, which are readable plain text. The `CONTRIBUTING.md` section covers how to add or update a language, and what a language needs to ship.
- **Machine-drafted languages ship marked.** A language is drafted offline from its glossary and style sheet (`i18n/<lang>/`), themselves built from meter manuals in that language and Microsoft's terminology and style guides. Until a native speaker has reviewed it, its `SHIPPED` entry says `reviewed: false`: the Language row marks it machine-translated, in its own words, and a line under the row asks its speakers to review it.
- **A message ID is renamed** when the meaning of the English changes, so stale translations fall back to English rather than saying the wrong thing. A correction that keeps the meaning keeps its ID and its translations.
- **A missing message** falls back to English one message at a time. A language ships complete, but for its specification text and `capture`'s text; text added after that shows in English until the translations are filled before the next release, so a change to the English never waits on them.

Translation has a running cost: every new or reworded string also touches `en-US/*.ftl`, and a language nobody on the project reads cannot be reviewed. Bug reports come with screenshots in other languages, which is why logs stay English and `--lang en-US` is there.

## User documentation

The README is translated, and the other user docs stay English. `scripts/package-docs.py` renders the user docs and the README's copies to HTML with pandoc for the release archives. `CHANGELOG.md` and `CONTRIBUTING.md` stay English whatever else is translated: the changelog changes every release and feeds What's New and the release notes, and contributions to the project are made in English.

**The README comes first.** It is the page a visitor and a search engine meet before anything is installed, and it is where a reader learns that the apps speak their language. A copy is `README.<lang>.md` beside the English, `<lang>` being the `i18n/` locale id: the usual convention, found in the root listing, and the English relative links work unchanged. A row under the badges names English and each language that has a copy, by its own name in the order of `SHIPPED`, and every copy carries the same row (`crates/dmm-cli/tests/readme_languages.rs`). A language may ship before its copy exists; the release check, dmm-shared's ignored `readme_translations_are_current`, asks for one and for every stale copy.

**A copy is refreshed at release.** Its first line records the `git hash-object` of the English it was translated from, so `git cat-file blob` gives that English back for a diff against the current one. The English changes on its own, and a copy may follow it early; before each release, with the messages, every copy whose hash is stale is brought up to date. A copy as of the last release describes the binary people download. The archives carry every copy beside the English, as Markdown and HTML.

What a copy keeps besides the prose:

- **Its program output.** `docs_snippets.rs` regenerates the `dmm-cli read` sample with the copy's `--lang`, so it shows that language's summary line. The device table is copied with the release refresh, its status words those of the language's `stability-*` messages.
- **Its picture.** The hero screenshot is the one taken in every README language (see [Tests and pipelines](#tests-and-pipelines)). The badges stay as they are: their services don't translate them.
- **Its own anchors.** Nothing outside a copy links into it, so its in-page links follow the anchors GitHub makes from its translated headings.
- **A note that the English is the reference,** a line under the row, since even a reviewed copy lags the English until the release. While the language's `reviewed` is false, it also says the page is machine-translated.

### Other user docs: agreed, not built

Nothing below exists yet: there is no `docs/i18n/`, and `package-docs.py` has no banner for a stale page. This is the design to build once the other user docs are translated, in this order:

| Doc | When |
|---|---|
| `docs/setup.md` | First: install, drivers and permissions are where a non-English user gets stuck |
| `docs/gui-reference.md` | Then, quoting the UI names from that language's `gui/` files |
| `docs/supported-devices.md` | Optional: mostly model names and tables |
| `docs/cli-reference.md` | With the GUI reference |

**Parallel Markdown files.** A translated doc would be a full copy at `docs/i18n/<lang>/<doc>.md`, with the README's hash line. `package-docs.py` would render it alongside the English, and put a banner linking the current English on a page whose hash is stale; the hash works in a shallow CI clone and survives a rebase. Links would go to the translated page where one exists and to the English page otherwise. Tools that split docs into PO entries paragraph by paragraph, such as po4a and mdpo, track changes more finely, but they add a toolchain to the release job, which pays off only once translators work in a tool such as Weblate.

What makes these harder than the README:

- **UI names have to match.** The docs quote labels in bold, such as **Alarm**. A translated page would use the words from that language's `gui/` files, and a check could flag a bold name that isn't in them.
- **Generated blocks.** The regeneration tests would have to cover the copies: today `docs_snippets.rs` covers the README's copies, and `docs_tables.rs` only the English README.
- **Screenshots stay English** (see [Tests and pipelines](#tests-and-pipelines)).
- **Anchors.** The apps link to `setup.md`, `supported-devices.md` and anchors in `cli-reference.md` on GitHub. Translated headings produce different anchors, and neither GitHub nor pandoc's GFM reader accepts `{#id}`. So a translated page would keep each English anchor as a raw `<a id="…"></a>` before its heading.

## Ruled out

**On-the-fly machine translation.** Firefox translates pages locally with Bergamot, which runs Marian models, and in Rust `candle` can run Marian models too. Here it would mean a heavy dependency tree and a model download of tens of MB per language. Short UI labels with no context ("Hold", "Range", "REL") are where neural translation does worst. And every string this design translates is fixed or structured, so it can all be drafted offline, with better quality and at no runtime cost.

**Shipping translated capture step instructions.** They are the largest translation job of all, and they change whenever a family's verification moves on. Only people running a guided capture for an issue read them, and a translated instruction cannot be checked against the meter here. Instead the user exports a meter's instructions, translates them by hand or by machine, and passes the file back in ([capture design](capture-design.md#instructions-in-the-users-words)). The file is theirs, so the project keeps no catalogue in sync. `capture`'s own prompts, which every run shares, are translated like the rest of dmm-cli.

**Right-to-left scripts**, until egui supports them (see [Scripts, fonts and layout](#scripts-fonts-and-layout)).

**Localized number formats**, for the reasons in [What gets translated](#what-gets-translated).

**Translated `set` arguments.** The English tokens have to keep working in scripts.
