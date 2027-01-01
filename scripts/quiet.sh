#!/usr/bin/env bash
# Keeps timings apart from builds and tests when several run on one machine.
#
# Usage:
#   scripts/quiet.sh busy <cmd...>   # a build or a test suite: any number at once
#   scripts/quiet.sh time <cmd...>   # a timing: waits for the busy ones, then runs alone
#
# Only commands run through this script wait for each other. Build with `busy`
# first and time the program it built, so a timing holds the others back briefly.
# It runs any command, so it never goes on a permission allowlist, and commits
# go without it, as the hooks that read a command look for `git commit`.
set -euo pipefail
[ $# -ge 2 ] || { sed -n 2,11p "$0" >&2; exit 2; }
[ -z "${DMM_QUIET:-}" ] || { echo "quiet: already inside quiet.sh, which would wait for itself" >&2; exit 2; }
export DMM_QUIET=1
kind=$1; shift
door="${XDG_RUNTIME_DIR:?}/dmm-quiet.door" lock="$XDG_RUNTIME_DIR/dmm-quiet.lock"
exec 8>"$door" 9>"$lock"
case $kind in
    # The door stays shut while a timing waits, or a stream of builds would keep it out.
    time) flock -x 8; flock -x 9; echo "quiet: load $(cut -d' ' -f1 /proc/loadavg)" >&2 ;;
    busy) flock -s 8; flock -s 9; flock -u 8 ;;
    *) sed -n 2,11p "$0" >&2; exit 2 ;;
esac
"$@" 8>&- 9>&-
