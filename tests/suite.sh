#!/bin/sh
# The test suite of Lua 5.4 (lua.org/tests, lua-5.4.9-tests.tar.gz) at full strength, each file in all three modes, three at a time (errors.lua takes 4 GB): tests/suite.sh FOLDER [FILE ..]
# `all` is all.lua: the files in one run, most of them through string.dump, and big.lua, which can only run there. What can't apply to Quench:
#   api.lua, code.lua and parts of others need T, the library that only a lua built for its own tests has. They leave them out by themselves.
#   Libraries written in C can't be loaded: attrib.lua sees that by itself, and of main.lua the six lines below go.
# main.lua takes for granted that `lua` starts slower than `echo $!`, so what it stops with Ctrl-C starts a moment later. The input is a pipe that says nothing.
# A finished program isn't an interpreter, so there `arg` names the quench that main.lua and files.lua start again.
set -u
if [ -n "${SUITE_PROFILE:-}" ]; then
    exec sh "$(dirname "$0")/suite-profiles.sh" "$@"
fi
[ -n "${1-}" ] || { echo "usage: sh tests/suite.sh FOLDER [MODULE ...]" >&2; exit 2; }
if [ "$1" = one ]; then
    name=$3 mode=$4 work=$(mktemp -d) || exit 1
    trap 'rm -rf "$work" "$work.log" "$work.in"' EXIT
    [ -n "$2" ] && [ -s "$2/$name.lua" ] || exit 2
    cp -r "$2/." "$work" || exit 1
    mkfifo "$work.in" || exit 1
    (
        cd "$work" || exit 1
        sed 's/%s -e "%s" &/(sleep 0.1; exec %s -e "%s") \&/; /^-- test module names with version/,/^checkout/d' main.lua > main.new && mv main.new main.lua
        case $mode in
            aot)
                { printf 'arg = {[-1] = "%s", [0] = "%s.lua"} ' "$QUENCH" "$name"; sed '1s/^#.*//' "$name.lua"; } > "now_$name.lua"
                timeout 50 "$QUENCH" aot "now_$name.lua" now && timeout 50 ./now ;;
            default) timeout 50 "$QUENCH" "$name.lua" ;;
            *) timeout 50 "$QUENCH" "$mode" "$name.lua" ;;
        esac
    ) > "$work.log" 2>&1 <>"$work.in"
    status=$?
    [ "$status" = 0 ] && echo "$name ($mode): ok" || echo "$name ($mode): $status $(tail -n 4 "$work.log" | tr '\n' ' ' | cut -c1-300)"
    [ "$status" = 0 ]
    exit
fi
from=$(CDPATH= cd "$1" && pwd) || exit 2
shift
cd "$(dirname "$0")/.."
export QUENCH="${QUENCH:-$PWD/target/quench}"
[ "$#" != 0 ] || set -- all api attrib bitwise bwcoercion calls closure code constructs coroutine cstack db errors events files gc gengc goto literals \
    locals main math nextvar pm sort strings tpack utf8 vararg verybig
for name; do
    case $name in ''|*[!a-zA-Z0-9_]*) echo "invalid module: $name" >&2; exit 2 ;; esac
    [ -s "$from/$name.lua" ] || { echo "missing or empty $from/$name.lua" >&2; exit 2; }
done
for name; do for mode in --no-jit default aot; do printf '%s\n' "$name $mode"; done; done | xargs -P 3 -L 1 sh "$0" one "$from"
