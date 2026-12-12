---
paths:
  - "docs/architecture.md"
  - "docs/*-design.md"
  - "docs/development.md"
  - "docs/adding-devices.md"
  - "docs/protocol.md"
  - "docs/future-improvements.md"
  - "docs/future-improvements-ruled-out.md"
  - "docs/egui-upstream-opportunities.md"
  - "docs/README.md"
---

# Developer doc rules

A contributor reads these to learn how the pieces fit and why, then goes to
the code for the rest. The doc names the type or file to open; the
mechanism, edge cases and constants live in that file's doc comments, where
they change with the code.

- A sentence that must change when a private function is renamed or a
  constant retuned belongs in the code, not here.
- A pointer names a file, a module or a type. A private function or constant
  is named only where the file's name is not enough to find it, or where its
  comment cites the doc back.
- A procedure (`docs/development.md`, `docs/adding-devices.md`) holds the
  steps a person runs and why each exists. A step that restates what a
  script or its header says becomes a pointer to the script.
- One owner per topic. Other docs link to it instead of restating it. A doc
  never sends its reader to a rule file or a skill: what a contributor needs
  is in a doc, a manifest or the code. A rule file or a skill holds whole
  what must be in context when it fires (a format, a checklist, a trap), and
  links a doc for the background.
- Updating a section means rewriting the paragraph so it still reads whole,
  never appending a clause. A section past about a screen pushes detail down
  into the code.
- Table cells are one line: a cell is where clauses pile up unseen. A
  family's internals are its `mod.rs` docs.
- Design docs describe the current design. A reason stays, with its issue
  number when there is one; dated investigation logs go to the issue.
- A design decision is a bold label and its reasons in one paragraph of
  about five rendered lines, cited by label, never by number or letter:
  those shift when a decision is added or merged, and every citation breaks
  silently. Sections and a procedure's steps are cited the same way: a
  numbered step opens with a bold name, and citations use the name.
- A section of decisions opens with a sentence or two on what its part is
  for and a link to the reference. The decisions that shape the part are
  paragraphs; the rest go in a closing "Smaller choices" list, each still a
  bold label with its reason. Equal weight for all hides the ones that matter.
- No count of content (messages, words, steps) and no pinned dependency
  version, unless a decision rests on the number: they drift with every
  change.
- A picture in a design doc is a wireframe of the decision's shape, never a
  screenshot: a screenshot shows one build's details, which a reader takes
  for the guideline. Screenshots belong to the references, and a design doc
  links there. A wireframe is an SVG file in `docs/sketches/`, linked as an
  image (GitHub strips inline `<svg>`) and drawn by
  `docs/sketches/sketches.py`: add or change a sketch there and run it,
  never edit the SVG. Render the result and look at it before committing.
- A worked example of a file format loads as written or is marked as an
  excerpt, and names the type that defines the format.
- No path under `references/`: no clone has it. The measured result stays,
  and the issue is the evidence.
- In `docs/future-improvements.md` and its ruled-out companion:
  - Only an entry's label lines (`**Complexity:**`) are bold. UI names in
    the prose and a list's lead-in terms stay plain, and a design decision
    is cited in quotes with a link to its doc.
  - An evaluation keeps its month ("Checked 2026-09"): the date tells a
    reader it may be stale.
  - An entry may link other tools as feature references: what they offer,
    never how their protocol code works.
- A doc describes the work, not an assistant's conduct. "Ask first", "wait
  for confirmation" and "with the maintainer's approval" belong in
  `CLAUDE.md`, `.claude/rules/` or a skill; check they are there before
  cutting them from a doc.
- `docs/architecture.md` is device-agnostic: no byte offsets, flag bits,
  per-meter quirks or model examples. They live in the family spec or the
  family's code, and architecture links. A family's type named as the place
  a shared pattern lives is a pointer, and stays.
- The module map in `docs/architecture.md` lists every module, to the file
  or folder: a missing one is an error.
- `docs/README.md` is the index: one line per doc saying what it answers. A
  new doc gets its line there in the same change.
- `docs/egui-upstream-opportunities.md` is a catalogue of gaps in egui, each
  entry written to be filed upstream as it stands. The altitude rules above
  do not apply to it; the rules on dates, counts and conduct do.
- Before cutting text, find where each fact lives afterwards: a comment
  stating it, a new comment beside the code it explains, or the owner doc.
  Code that merely does something holds a *what*, never a *why*.
