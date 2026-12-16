#!/usr/bin/env bash
# Train the dynamic Linux CLI's read-only data order. Run from the same tree
# and toolchain as the final link. The map and traces must use the same ELF.
# --lua-only replaces only the standalone portion of a combined layout.
set -euo pipefail
cd "$(dirname "$0")/.."
# Set QUENCH_LAYOUT_PROFILE=measure to train the non-incremental stencil build.
source tools/lib/layout.sh
target="${CARGO_TARGET_DIR:-target}"
layout=crates/quench/link/x86_64-linux.ld
case "$#:${1:-}" in
    0:) prefix="" ;;
    1:--lua-only) prefix="$layout" ;;
    *) echo "usage: $0 [--lua-only]" >&2; exit 2 ;;
esac
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cargo build "${LAYOUT_BUILD[@]}" -p quench-symbols --bin data-order
cp tools/layout-corpus/hello.lua "$work/hello.lua"
printf 'console.log(1, "ready")\n' >"$work/hello.cjs"
# Stream the accesses. Keeping the full instruction traces would require
# hundreds of megabytes even for these short layout fixtures.
trace_layout() {
    env -i PATH="$PATH" HOME="$work" ${VALGRIND_LIB:+VALGRIND_LIB="$VALGRIND_LIB"} \
        valgrind --tool=lackey --trace-mem=yes --log-fd=3 \
        "$image" "${flags[@]}" "$@" 3>&1 >/dev/null
}
trace_corpus() {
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
    fi
}

# Resolve each trace with its own link map. The combined executable's
# first-touch order leads, followed by the standalone-only sections.
train() {
    local binary=$1 flags=(--no-jit)
    shift
    local map="$work/$binary.map" image="$work/$binary"
    cargo rustc "${LAYOUT_BUILD[@]}" -p "$binary" --bin "$binary" "${features[@]}" \
        -- -C "link-arg=-Wl,-Map=$map"
    # Later builds can replace Cargo's output while the corpus is running.
    cp "$target/$LAYOUT_PROFILE/$binary" "$image"
    trace_corpus | "$target/$LAYOUT_PROFILE/data-order" "$map" "$@"
}
if [[ -z $prefix ]]; then
    features=()
    prefix="$work/combined.ld"
    train quench >"$prefix"
fi
# Resolve the host's addresses with its own map. Only immutable section
# selectors cross the link boundary, after both CLI profiles.
image="$work/primitive_probe"
flags=()
cargo rustc "${LAYOUT_HOST[@]}" -- -C "link-arg=-Wl,-Map=$work/host.map"
cp "$target/$LAYOUT_PROFILE/examples/primitive_probe" "$image"
layout_embedding "$image" trace_layout | "$target/$LAYOUT_PROFILE/data-order" "$work/host.map" >"$work/host.ld"
features=("${LAYOUT_FEATURES[@]}")
train quench-lua "$prefix" "$work/host.ld" >"$work/data.ld"
mv "$work/data.ld" "$layout"
