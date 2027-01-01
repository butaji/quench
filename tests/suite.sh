#!/bin/sh
# The test suite of Lua 5.4 (lua.org/tests, lua-5.4.6-tests.tar.gz), each file in all three modes, four at a time: tests/suite.sh FOLDER [FILE ..]
# It runs as on any system that isn't asked for more than ISO C has (_port), and without what needs an hour or a terminal (_soft, _nomsg).
# Two files stop early: calls.lua reads machine code of PUC Lua, and math.lua wants the name of a field in a message of a program that doesn't name
# `debug`. Only those that do know names and lines (lua/told.qc): nobody else pays for them.
set -u
if [ "$1" = one ]; then
    name=$3 mode=$4 work=$(mktemp -d)
    cp -r "$2/." "$work"
    (
        cd "$work" || exit 1
        { printf '_port=true _soft=true _nomsg=true '; sed '1s/^#.*//' "$name.lua"; } > "run_$name.lua"
        case $mode in
            aot) timeout 50 "$QUENCH" aot "run_$name.lua" now && timeout 50 ./now ;;
            default) timeout 50 "$QUENCH" "run_$name.lua" ;;
            *) timeout 50 "$QUENCH" "$mode" "run_$name.lua" ;;
        esac
    ) > "$work.log" 2>&1 </dev/null
    status=$?
    [ "$status" = 0 ] && echo "$name ($mode): ok" || echo "$name ($mode): $status $(tail -n 4 "$work.log" | tr '\n' ' ' | cut -c1-300)"
    rm -rf "$work" "$work.log"
    [ "$status" = 0 ]
    exit
fi
from=$(cd "$1" && pwd)
shift
cd "$(dirname "$0")/.."
export QUENCH="${QUENCH:-$PWD/target/quench}"
[ "$#" != 0 ] || set -- attrib big bitwise bwcoercion calls closure code constructs coroutine cstack db errors events files gc gengc goto literals locals \
    math nextvar pm sort strings tpack utf8 vararg verybig
for name; do for mode in --no-jit default aot; do printf '%s\n' "$name $mode"; done; done | xargs -P 4 -L 1 sh "$0" one "$from"
