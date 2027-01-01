#!/bin/sh
# Lua 5.4.6 modules in isolated working directories. See README for profiles.
set -eu
profile=${SUITE_PROFILE:-portable}
case $profile in
    portable) flags='_port=true _soft=true _nomsg=true' ;;
    host) flags='_soft=true _nomsg=true' ;;
    full) flags='' ;;
    *) echo "unknown SUITE_PROFILE: $profile" >&2; exit 2 ;;
esac
check_module() {
    case $2 in ''|*[!a-zA-Z0-9_]*) echo "invalid module: $2" >&2; exit 2 ;; esac
    [ -n "$1" ] && [ -f "$1/$2.lua" ] && [ -s "$1/$2.lua" ] || { echo "missing or empty $1/$2.lua" >&2; exit 2; }
}
if [ "${1-}" = --one ]; then
    check_module "$2" "$3"
    name=$3 mode=$4
    work=$(mktemp -d)
    trap 'rm -rf "$work" "$work.log"' EXIT
    cp -R "$2/." "$work"
    cd "$work"
    file=run_$name.lua
    if [ "$name" = big ] && [ "$profile" = full ]; then
        # The two resumptions and return values are part of all.lua.
        echo 'local f = coroutine.wrap(assert(loadfile("big.lua"))); assert(f() == "b"); assert(f() == "a")' > "$file"
    else
        # Keep line numbers stable. Some upstream tests silently omit T branches.
        case $name in
            cstack|locals|main) flags="$flags if not T then print('>>> testC not active <<<') end" ;;
        esac
        printf '%s ' "$flags" > "$file"
        sed '1s/^#.*//' "$name.lua" >> "$file"
    fi
    # Host file tests require non-seekable stdin. Bound compile and run together.
    status=0
    : | (
        case $mode in
            aot) timeout 55 sh -c '"$QUENCH" aot "$1" now && ./now' sh "$file" ;;
            default) timeout 55 "$QUENCH" "$file" ;;
            *) timeout 55 "$QUENCH" "$mode" "$file" ;;
        esac
    ) > "$work.log" 2>&1 || status=$?
    if [ "$status" != 0 ]; then
        echo "$name ($mode): $status $(tail -n 4 "$work.log" | tr '\n' ' ' | cut -c1-300)"
        exit 1
    fi
    if [ "$name" = all ] && ! grep -qx 'final OK !!!' "$work.log"; then
        echo "$name ($mode): missing final OK marker" >&2
        exit 1
    fi
    # A zero exit can mean that Lua returned before testing anything, or
    # that an upstream _soft/_port flag omitted an assertion block.
    result=ok
    reason=$(grep -E '>>> .*(testC|skipping|cannot load|not available)|locale not found|skipping file tests' "$work.log" | tr '\n' ' ' | cut -c1-220)
    case $name:$profile in
        big:portable|big:host) result='skip (profile flags: _soft returns before tests)' ;;
        main:portable) result='skip (profile flags: _port returns before tests)' ;;
        *)
            if [ -n "$reason" ]; then
                case $name in
                    api|code) result="skip (testC extension unavailable: $reason)" ;;
                    attrib|literals|strings) result="partial (host support unavailable: $reason)" ;;
                    *) result="partial (testC extension unavailable: $reason)" ;;
                esac
            fi ;;
    esac
    omissions=
    case $profile:$name in
        portable:attrib) omissions='_port skips the C-library loadlib assertions' ;;
        portable:files) omissions='_soft skips large-file assertions and _port skips shell-command assertions' ;;
        portable:errors|host:errors) omissions='_soft skips deep stack-overflow assertions' ;;
        portable:coroutine|host:coroutine) omissions='_soft skips large unpack stack-limit assertions' ;;
        portable:gc) omissions='_soft skips the long-list stress and _port skips host-specific assertions' ;;
        host:gc) omissions='_soft skips the long-list stress' ;;
        portable:math) omissions='_soft skips long-numeral assertions and _port skips nonportable remainder assertions' ;;
        host:math) omissions='_soft skips long-numeral assertions' ;;
        portable:pm|host:pm) omissions='_soft skips large-string pattern assertions' ;;
        portable:strings) omissions='_port skips nonportable number and locale assertions' ;;
        portable:verybig|host:verybig) omissions='_soft returns before large-program assertions' ;;
    esac
    if [ -n "$omissions" ]; then
        case $result in
            ok) result="partial (profile flags: $omissions)" ;;
            partial*) result="$result; profile flags: $omissions" ;;
        esac
    fi
    echo "$name ($mode): $result"
    [ "$profile" != full ] || [ "$result" = ok ]
    exit
fi

[ -n "${1-}" ] || { echo "usage: sh tests/suite.sh FOLDER [MODULE ...]" >&2; exit 2; }
from=$(CDPATH= cd "$1" && pwd)
shift
root=$(CDPATH= cd "$(dirname "$0")/.." && pwd)
export QUENCH="${QUENCH:-$root/target/quench}"
case $QUENCH in /*) ;; */*) QUENCH=$PWD/$QUENCH ;; esac
command -v "$QUENCH" >/dev/null || { echo "Build Quench with sh tests/run.sh quick or set QUENCH" >&2; exit 2; }
jobs=${SUITE_JOBS:-5}
case $jobs in ''|*[!0-9]*|0*) echo "SUITE_JOBS must be a positive integer" >&2; exit 2 ;; esac
selected_mode=${SUITE_MODE:-all}
case $selected_mode in all|no-jit|default|aot) ;; *) echo "SUITE_MODE must be all, no-jit, default or aot" >&2; exit 2 ;; esac
if [ "$#" = 0 ]; then
    set -- attrib big bitwise bwcoercion calls closure code constructs coroutine cstack db errors events files gc gengc goto literals locals \
        math nextvar pm sort strings tpack utf8 vararg verybig
    [ "$profile" != full ] || set -- "$@" api main
fi
# Validate the complete selection before launching any workers.
for name; do check_module "$from" "$name"; done
for name; do
    case $selected_mode in
        all) for mode in --no-jit default aot; do printf '%s\n' "$name $mode"; done ;;
        no-jit) printf '%s\n' "$name --no-jit" ;;
        default) printf '%s\n' "$name default" ;;
        aot) printf '%s\n' "$name aot" ;;
    esac
done | xargs -P "$jobs" -L 1 sh "$root/tests/suite-profiles.sh" --one "$from"
