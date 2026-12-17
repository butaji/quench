#!/usr/bin/env bash
# Train the Linux CLI's read-only data order. Run from the same tree
# and toolchain as the final link. The map and traces must use the same ELF.
# --lua-only replaces only the standalone portion of a combined layout.
# --combined-only prepends the current CLI observations to the existing
# profile while retaining standalone and other build configurations.
set -euo pipefail
cd "$(dirname "$0")/.."
# Set QUENCH_LAYOUT_PROFILE=measure to train the non-incremental stencil build.
source tools/lib/layout.sh
layout="$LAYOUT_DATA"
case "$#:${1:-}" in
    0:) prefix="" ;;
    1:--lua-only|2:--lua-only) prefix="$layout" ;;
    1:--combined-only|2:--combined-only) prefix="" ;;
    *) echo "usage: $0 [--lua-only|--combined-only [CAPTURE_DIR]]" >&2; exit 2 ;;
esac
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cargo build "${LAYOUT_TOOLS[@]}" -p quench-symbols --bin data-order
cp tools/layout-corpus/hello.lua "$work/hello.lua"
printf 'console.log(1, "ready")\n' >"$work/hello.cjs"
# Stream the accesses. Keeping the full instruction traces would require
# hundreds of megabytes even for these short layout fixtures.
trace_mode() {
    local output=$2
    shift 2
    env -i PATH="$PATH" HOME="$work" ${VALGRIND_LIB:+VALGRIND_LIB="$VALGRIND_LIB"} \
        valgrind --tool=lackey --smc-check=all --trace-mem=yes --log-fd=3 \
        "$image" "$@" 3>&1 >"$output"
}
trace_layout() {
    layout_modes "$work" trace_mode "$@"
}
trace_corpus() {
    if [[ $binary == quench ]]; then
        trace_layout tools/layout-corpus/rt-wasm.js
    fi
    trace_layout "$work/hello.lua"
    # Use the same programs as link-order. Bound allocation churn in
    # the memory trace while exercising the protected error path once.
    for program in tools/layout-corpus/rt-*.lua; do
        case ${program##*/} in
            rt-lua.lua) trace_layout "$program" 5 ;;
            *) trace_layout "$program" ;;
        esac
    done
    if [[ $binary == quench ]]; then
        trace_layout "$work/hello.cjs"
        # One allocation round covers JS object, closure and collection paths
        # without streaming the full GC stress run through Lackey.
        layout_example "$image" trace_layout "rt-gc 3798 3" tools/layout-corpus/rt-gc.js 1
    fi
}

# Resolve each trace with its own link map. The combined executable's
# first-touch order leads, followed by the standalone-only sections.
train() {
    local binary=$1 dir=$2
    shift 2
    local map="$dir/$binary.map" image="$dir/$binary"
    trace_corpus | "$LAYOUT_ROOT/$LAYOUT_PROFILE/data-order" "$map" "$@"
}
if [[ -z $prefix ]]; then
    if [[ $# != 2 ]]; then
        layout_capture "$work/quench" quench "${LAYOUT_BUILD[@]}" -p quench --bin quench
    fi
    if [[ ${1:-} == --combined-only ]]; then
        train quench "${2:-$work}" /dev/null "$layout" >"$work/data.ld"
        mv "$work/data.ld" "$layout"
        exit
    fi
    prefix="$work/combined.ld"
    train quench "$work" >"$prefix"
fi
# Resolve the host's addresses with its own map. Only immutable section
# selectors cross the link boundary, after both CLI profiles.
images=${2:-$work}
if [[ $# != 2 ]]; then
    layout_capture_pair "$images"
fi
image="$images/primitive_probe"
trace_host() { trace_mode host /dev/null "$@"; }
layout_embedding "$image" trace_host | "$LAYOUT_ROOT/$LAYOUT_PROFILE/data-order" "$images/primitive_probe.map" >"$work/host.ld"
train quench-lua "$images" "$prefix" "$work/host.ld" >"$work/data.ld"
mv "$work/data.ld" "$layout"
