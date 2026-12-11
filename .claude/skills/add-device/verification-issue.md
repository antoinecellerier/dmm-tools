# Verification issues

The template is the newest verification issue: `gh issue list --label "help wanted" --search "verification in:title" --limit 1` names it. Copy its sections, not an older issue's. How many issues and what they link: `docs/adding-devices.md`, Phase 7.

- **Title:** "Help wanted: <brand> <models> verification (real hardware needed)", naming every model a reader might search for, a rebrand that shares the issue in brackets. Label `help wanted`.
- **Sections, in order:**
  1. Summary: what the support was built from, what has run on a meter, the ask.
  2. What you need: the meter with its cable or Bluetooth, a computer, the bench items the steps call for.
  3. Before you start: switching the meter's data output or Bluetooth on.
  4. Run this: the command and the file to attach.
  5. What needs verification: the checklist.
  6. Protocol reference: the spec and the family's open checks.
- **Short:** about 350 words outside the step list. Only what is specific to this meter; `docs/setup.md` is linked for the rest.
- **Nothing the capture says on screen, and no ask for what its report holds.** One command, `capture --unverified`, and the file to attach. A "What to report" section or a trace only for what the report cannot hold.
- **"What needs verification"** is the `--list-steps --format md` output, pasted. Below it, at most four "Not covered by a capture step" bullets, taken from the family's `verification.md`.
- **Plain:** no protocol detail, no bold but a meter's key names.
- **Every platform.** A Linux-only command gets its Windows and macOS equivalent.
- **Nothing unsafe** in the issue's own prose either: no step touches mains with the leads or probes an outlet.
- **Dev builds:** the [dev build listing](https://github.com/antoinecellerier/dmm-tools/releases?q=prerelease%3Atrue), not a `dev-<sha>`, which expires before a reporter arrives.
- **A line added later** (an "also sold as" note) is one sentence: the meter, one source link, what to do. The evidence stays in `docs/research/`.
- **Links** go to manufacturer-owned pages, never a file-sharing mirror.
