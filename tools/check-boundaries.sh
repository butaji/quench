#!/usr/bin/env bash
set -euo pipefail

root_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
runtime_dir="$root_dir/crates/quench-runtime"
. "$root_dir/tools/lib/rg.sh"
rg_require "boundary checks"

# Check actual dependencies independently of names in comments and guest fixtures.
dependencies=$(cd "$root_dir" && cargo tree --locked -p quench-runtime --edges normal,build --prefix none)
if grep -E '^quench-test262 ' <<<"$dependencies"; then
    printf 'quench-runtime must not depend on quench-test262\n' >&2
    exit 1
fi

# A direct path to the suite is forbidden even in a test.
check_sources() {
    local status
    if "$rg_bin" -n "$@"; then
        printf 'quench-runtime must remain independent of test262 and its harness\n' >&2
        exit 1
    else
        status=$?
        if (( status != 1 )); then exit "$status"; fi
    fi
}
check_sources --pcre2 '^(?!\s*(?://|# )).*?(?:quench-test262|tests/test262)' "$runtime_dir"
# Keep live harness references visible. Ignore standalone comments and test-only modules.
check_sources --glob '*.rs' --glob '!**/tests/**' --glob '!**/*_tests/**' \
    --glob '!**/*_tests.rs' --glob '!**/tests.rs' --glob '!**/test_{host,support}.rs' \
    --pcre2 -i '^(?:(?!//).)*?(test262|harness|conformance|stage[[:space:]_-]*[0-9]|\$262)' \
    "$runtime_dir/src"
