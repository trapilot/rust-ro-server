#!/usr/bin/env bash
# Tests for scripts/check-fmt.sh using fake commands, no cargo needed.
#   ./scripts/test-check-fmt.sh
set -uo pipefail

script="$(cd "$(dirname "$0")" && pwd)/check-fmt.sh"
failures=0

expect() {
    local want="$1" name="$2" cmd="$3"
    local out got
    out="$(CHECK_FMT_CMD="$cmd" "$script" 2>&1)"
    got=$?
    if [ "$got" -eq "$want" ]; then
        echo "ok   $name (exit $got)"
    else
        echo "FAIL $name: want exit $want, got $got"
        echo "$out" | sed 's/^/     | /'
        failures=$((failures + 1))
    fi
}

expect 0 "clean output passes" 'echo all good'
expect 1 "diff printed with exit 0 fails (PL-37 false green)" 'printf "Diff in /x.rs at line 1:\n"'
expect 1 "out of memory with exit 0 fails" 'sh -c "echo memory allocation of 123 bytes failed; exit 0"'
expect 1 "rustfmt panic with exit 0 fails" 'echo "thread main panicked at rustfmt/src/lib.rs"; echo "rustfmt panicked"'
expect 1 "rustfmt abort with exit 0 fails" 'echo "rustfmt: abort (core dumped)"'
expect 1 "error line with exit 0 fails" 'echo "error: failed to parse"'
expect 1 "non-zero exit fails" 'false'

if [ "$failures" -ne 0 ]; then
    echo "test-check-fmt: $failures failed"
    exit 1
fi
echo "test-check-fmt: all passed"
