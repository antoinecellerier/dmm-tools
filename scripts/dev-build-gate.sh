#!/usr/bin/env bash
# Whether a dev build whose build matrix did not fully succeed may still be
# published: only when every job that did not succeed is a macOS one GitHub
# never found a runner for. A build that ran and broke still holds the
# release back.
#
# Reads the run's jobs on stdin, as the API lists them, one object after another:
#   gh api --paginate "repos/<owner>/<repo>/actions/runs/<id>/jobs" --jq '.jobs[]' \
#     | scripts/dev-build-gate.sh
set -euo pipefail

# "build / " is what the calling job's name puts before the matrix's own. The
# Android jobs may fail without failing the matrix (continue-on-error).
UNSUCCESSFUL=$(jq -s '
  [.[] | select(.name | startswith("build / "))
       | select(.name | contains("(Android)") | not)
       | select(.conclusion != "success")
       | {name, conclusion,
          no_runner: (.conclusion == "cancelled" and .runner_id == 0
                      and .steps == [] and any(.labels[]; startswith("macos")))}]')

jq -r '.[] | "\(.name): \(if .no_runner then "no runner available" else .conclusion end)"' \
  <<<"$UNSUCCESSFUL"

# An empty list means the matrix failed for a reason not seen here.
if jq -e 'length > 0 and all(.[]; .no_runner)' <<<"$UNSUCCESSFUL" >/dev/null; then
  echo "::warning::GitHub had no macOS runner; publishing without the macOS archives. Rerun the failed jobs to add them."
else
  echo "::error::the build failed for another reason than a missing macOS runner; not publishing"
  exit 1
fi
