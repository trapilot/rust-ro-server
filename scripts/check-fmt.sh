#!/usr/bin/env bash
# Fails when any code is not formatted, including the case where rustfmt
# crashes (e.g. out of memory on a huge generated file) but `cargo fmt` still
# exits 0 after printing `Diff in` blocks.
#
# CI calls this script so the same check runs locally:
#   ./scripts/check-fmt.sh
#
# CHECK_FMT_CMD overrides the command, only so tests can inject a fake one.
# CI never sets it.
set -uo pipefail

cmd="${CHECK_FMT_CMD:-cargo fmt --all -- --check}"

log="$(mktemp)"
trap 'rm -f "$log"' EXIT

echo "check-fmt: running: $cmd"
bash -c "$cmd" 2>&1 | tee "$log"
status=${PIPESTATUS[0]}

fail() {
    echo "check-fmt: FAILED: $1"
    exit 1
}

if [ "$status" -ne 0 ]; then
    fail "command exited with code $status"
fi
if grep -qE '^Diff in' "$log"; then
    fail "unformatted code found (a line starts with 'Diff in')"
fi
if grep -qE 'memory allocation of .* failed' "$log"; then
    fail "rustfmt ran out of memory ('memory allocation of ... failed')"
fi
if grep -qE 'rustfmt.*(abort|panicked)' "$log"; then
    fail "rustfmt aborted or panicked"
fi
if grep -qE '^error' "$log"; then
    fail "the output has a line starting with 'error'"
fi

echo "check-fmt: OK"
exit 0
