#!/usr/bin/env bash
# Train the standalone CLI and the shared Lua/JS/Wasm embedding on Linux x86-64.
# Requires rustup target add x86_64-unknown-linux-musl and Valgrind.
# The corpus controls placement only. Unobserved code remains demand-paged.
set -euo pipefail
cd "$(dirname "$0")/.."
export QUENCH_LAYOUT_PROFILE=measure QUENCH_LAYOUT_TARGET=x86_64-unknown-linux-musl
export QUENCH_LINK_ORDER=off
export PATH="$(dirname "$(rustc --print target-libdir)")/bin/gcc-ld:$PATH"
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER="$PWD/tools/ordered-ld/cc"
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_RUSTFLAGS="-D warnings -C relocation-model=static -C force-unwind-tables=no -Z relax-elf-relocations=yes -Z merge-functions=disabled -Z threads=4"
source tools/lib/layout.sh
output="$LAYOUT_DIR/$LAYOUT_PROFILE"
mkdir -p "$output"
# Retain the shared spans, then specialize the common order from this link.
cp crates/quench/link/x86_64-linux.order "$LAYOUT_ORDER"
: >"$LAYOUT_DATA"
images=$(mktemp -d)
trap 'rm -rf -- "$images"' EXIT
layout_capture_pair "$images"
bash tools/link-order.sh --lua-only "$images/quench-lua" "$images/primitive_probe"
bash tools/link-data.sh --lua-only "$images"
# Cargo fingerprints linker arguments. Name both inputs by their contents
# so retraining after a corpus change always relinks the affected images.
stamp=$(sha256sum "$LAYOUT_DATA" "$LAYOUT_ORDER" | sha256sum | cut -c1-24)
inputs="$output/layout-$stamp"
mkdir -p "$inputs"
cp "$LAYOUT_DATA" "$LAYOUT_ORDER" "$inputs/"
link=(-C link-arg=-fuse-ld=lld -C "link-arg=-Wl,-T,$inputs/runtime.ld"
      -C "link-arg=-Wl,--symbol-ordering-file=$inputs/runtime.order" -C link-arg=-Wl,--no-warn-symbol-ordering)
cargo rustc "${LAYOUT_BUILD[@]}" -p quench-lua --bin quench-lua "${LAYOUT_FEATURES[@]}" -- "${link[@]}"
cargo rustc "${LAYOUT_HOST[@]}" -- "${link[@]}"
echo "$output/quench-lua"
echo "$output/examples/primitive_probe"
