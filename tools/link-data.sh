#!/usr/bin/env bash
# Train the dynamic Linux CLI's read-only data order. Run from the same tree
# and toolchain as the final link. The map and traces must use the same ELF.
set -euo pipefail
cd "$(dirname "$0")/.."
target="${CARGO_TARGET_DIR:-target}"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cargo build --locked --profile experiment -p quench-symbols --bin data-order
cargo rustc --locked --profile experiment -p quench --bin quench -- -C "link-arg=-Wl,-Map=$work/link.map"
cp tools/layout-corpus/hello.lua "$work/hello.lua"
printf 'console.log(1, "ready")\n' >"$work/hello.cjs"
# Stream the accesses. Keeping the full instruction traces would require
# hundreds of megabytes even for these short layout fixtures.
trace_layout() {
    env -i PATH="$PATH" HOME="$work" ${VALGRIND_LIB:+VALGRIND_LIB="$VALGRIND_LIB"} \
        valgrind --tool=lackey --trace-mem=yes --log-fd=3 \
        "$target/experiment/quench" --no-jit "$@" 3>&1 >/dev/null
}
{
    trace_layout "$work/hello.lua"
    # Use the same programs as link-order. Bound allocation churn in
    # the memory trace while exercising the protected error path once.
    for program in tools/layout-corpus/rt-*.lua; do
        case ${program##*/} in
            rt-lua.lua) trace_layout "$program" 5 ;;
            *) trace_layout "$program" ;;
        esac
    done
    trace_layout "$work/hello.cjs"
} | "$target/experiment/data-order" "$work/link.map" >"$work/data.ld"
mv "$work/data.ld" crates/quench/link/x86_64-linux.ld
