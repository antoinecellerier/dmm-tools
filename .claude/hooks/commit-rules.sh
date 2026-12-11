#!/bin/sh
# PreToolUse hook on `git commit`: name the rule files that cover the
# files about to be committed.
#
# A path-scoped rule in .claude/rules/ loads only when a file it covers is
# read or edited with the file tools, and a compaction drops it. A file
# changed by a script, or by a subagent, reaches the commit with its rules
# never seen; this puts them in front of the assistant at the one point
# every change passes. It never blocks or fails: anything unexpected ends
# in silence and exit 0. settings.json runs it for `git commit` calls only.
#
# Docs are listed by name under their rule files, with the ask to judge each
# changed section whole; code is counted per rule file, so a wide commit
# stays a few lines.
#
# Of a rule's frontmatter it reads the form the rule files use, an indented
# `- "glob"` list under `paths:`, with `*` and `**` as the only wildcards.

exec 2>/dev/null
input=$(cat)
HOOK_INPUT=$input python3 -I - <<'PY' 2>/dev/null || exit 0
import json, os, re, signal, subprocess, sys
from pathlib import Path

# A glob from a checked-out branch can make a regex that never finishes:
# the alarm's default action ends the process, mid-match included.
signal.alarm(12)

# The most docs listed by name; a commit touching more gets a count.
MAX_LISTED = 20
# A doc is listed, and so shown, only if its name is made of these: what reaches the assistant
# must read as a path, never as a sentence, whatever an unpacked archive or
# a checked-out branch left in the tree.
PLAIN = re.compile(r"[\w./+@-]{1,200}", re.ASCII)
RULE_NAME = re.compile(r"[\w.-]{1,60}", re.ASCII)


def checkout():
    """The checkout the command runs in: a worktree's own, not the session's."""
    try:
        cwd = json.loads(os.environ.get("HOOK_INPUT", ""))["cwd"]
    except (KeyError, TypeError, ValueError):
        cwd = os.environ.get("CLAUDE_PROJECT_DIR", ".")
    top = subprocess.run(
        ("git", "-C", cwd, "rev-parse", "--show-toplevel"),
        capture_output=True,
        timeout=4,
    ).stdout
    return Path(os.fsdecode(top).rstrip("\n"))


def changed_files(top):
    """Files added or modified, staged or not: `git add … && git
    commit` stages inside the command this hook runs ahead of. Read without
    taking the index lock, so a git process beside it is left alone."""
    out = subprocess.run(
        ("git", "-C", str(top), "--no-optional-locks")
        + ("-c", "core.fsmonitor=false", "status", "--porcelain")
        + ("-z", "--no-renames", "--untracked-files=all"),
        capture_output=True,
        timeout=8,
    ).stdout
    files = []
    for entry in os.fsdecode(out).split("\0"):
        state, path = entry[:2], entry[3:]
        if path and "D" not in state:
            files.append(path)
    return sorted(files)


def patterns(rule):
    """The `paths:` globs in a rule file's frontmatter."""
    lines = rule.read_text(encoding="utf-8").splitlines()
    if not lines or lines[0] != "---":
        return []
    found, inside = [], False
    for line in lines[1:]:
        if line == "---":
            break
        if line.startswith("paths:"):
            inside = True
        elif inside and (m := re.match(r'\s+-\s+"?([^"]+)"?\s*$', line)):
            found.append(m.group(1))
        else:
            inside = False
    return found


def matcher(glob):
    """`**` crosses directories, `*` stays inside one."""
    parts = re.split(r"(\*\*|\*)", re.sub(r"\*{3,}", "**", glob))
    return re.compile(
        "".join(
            ".*" if p == "**" else "[^/]*" if p == "*" else re.escape(p)
            for p in parts
        )
    )


def main():
    top = checkout()
    files = changed_files(top)
    if not files:
        return
    rules = []
    for rule in sorted((top / ".claude/rules").glob("*.md")):
        if rule.is_file() and RULE_NAME.fullmatch(rule.name):
            rules.append((rule.name, [matcher(g) for g in patterns(rule)]))
    docs, code = {}, {}
    for path in files:
        found = [
            f".claude/rules/{name}"
            for name, globs in rules
            if any(g.fullmatch(path) for g in globs)
        ]
        if not found:
            continue
        if path.endswith(".md"):
            if PLAIN.fullmatch(path):
                docs[path] = found
        else:
            for rule in found:
                code[rule] = code.get(rule, 0) + 1

    lines = []
    if docs:
        # The ask first: a long list is cut from the end.
        lines.append(
            "This commit changes docs that have rule files. Before "
            "committing: Read any of these rule files not in context, then "
            "judge each changed section whole, as it will stand after the "
            "commit and against the sections around it, not only the lines "
            "this commit adds (`git diff origin/main -- <file>` shows what "
            "the unpushed work has added to it so far). Cut or move what the "
            "rules exclude first."
        )
        # Docs under the same rule files share a line.
        groups = {}
        for doc, found in list(docs.items())[:MAX_LISTED]:
            groups.setdefault(", ".join(found), []).append(doc)
        lines += [f"- {found}: {', '.join(names)}" for found, names in groups.items()]
        if len(docs) > MAX_LISTED:
            lines.append(f"- and {len(docs) - MAX_LISTED} more changed docs")
    if code:
        lines.append(
            "This commit changes code that has rule files. Read each one "
            "that is not in context (a compaction drops them), and check "
            "the diff against it before committing."
        )
        lines += [
            f"- {rule}: {n} changed file{'s' if n > 1 else ''}"
            for rule, n in sorted(code.items())
        ]
    if not lines:
        return
    print(
        json.dumps(
            {
                "hookSpecificOutput": {
                    "hookEventName": "PreToolUse",
                    "additionalContext": "\n".join(lines),
                }
            }
        )
    )

try:
    main()
except Exception:
    pass
PY
exit 0
