#!/bin/sh
# Check the suite runner without downloading any upstream files.
set -eu
dir=$(mktemp -d)
export QUENCH=target/quench SUITE_MODE=default SUITE_JOBS=1 SUITE_PROFILE=portable
reject_suite() {
    if sh tests/suite.sh "$@" >"$dir.log" 2>&1; then
        echo "suite accepted $*" >&2
        exit 1
    fi
}
trap 'rm -rf "$dir" "$dir.log"' EXIT
printf '%s\n' '# test' 'assert(_port and _soft)' > "$dir/example.lua"
: > "$dir/empty.lua"
reject_suite "$dir/nonexistent" example
reject_suite "$dir" example missing
[ "$(grep -c 'example (default)' "$dir.log")" = 0 ]
reject_suite "$dir" empty
reject_suite "$dir" '../example'
SUITE_MODE=all sh tests/suite.sh "$dir" example >"$dir.log"
[ "$(grep -c ': ok$' "$dir.log")" = 3 ]
echo 'assert(false)' > "$dir/fail.lua"
reject_suite "$dir" fail
echo 'return' > "$dir/all.lua"
reject_suite "$dir" all
echo "print('>>> testC not active: skipping opcode tests <<<')" > "$dir/code.lua"
sh tests/suite.sh "$dir" code | grep -q ': skip '
export SUITE_PROFILE=full
reject_suite "$dir" code
grep -q ': skip ' "$dir.log"
echo "assert(not _port and not _soft) coroutine.yield('b') return 'a'" > "$dir/big.lua"
sh tests/suite.sh "$dir" big | grep -q ': ok$'
export SUITE_PROFILE=portable
echo 'assert(_port)' > "$dir/attrib.lua"
sh tests/suite.sh "$dir" attrib | grep -q 'partial.*_port skips the C-library loadlib assertions'
echo 'assert(_port and _soft)' > "$dir/files.lua"
sh tests/suite.sh "$dir" files | grep -q 'partial.*large-file assertions.*shell-command assertions'
echo 'assert(_soft); return 10' > "$dir/verybig.lua"
sh tests/suite.sh "$dir" verybig | grep -q 'partial.*returns before large-program assertions'
