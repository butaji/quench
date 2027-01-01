#!/bin/sh
# Add an extraction entry point to a disposable copy of the experimental QC seed.
set -eu
if [ "$#" -ne 2 ]; then
    echo "usage: $0 <repository> <new directory>" >&2
    exit 2
fi
revision=0c78121b41ff0162e76c06526747141fefd86b95
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
if ! git -C "$1" cat-file -e "$revision^{commit}" 2>/dev/null; then
    echo "Missing $revision. Fetch with git fetch origin v2-experimental" >&2
    exit 1
fi
mkdir -- "$2"
git -C "$1" archive "$revision" Cargo.toml Cargo.lock src qc | tar -xf - -C "$2"
cd "$2"
# The seed reader lacks the guest's apostrophe shorthand. The expander also
# reads words from unaligned byte strings, which require read_unaligned in Rust.
patch -p1 < "$here/seed.patch"
sed "/kernel::set_root/r $here/entry.rs" src/main.rs > src/expanded.rs
mv src/expanded.rs src/main.rs
export CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
RUSTUP_TOOLCHAIN=${RUSTUP_TOOLCHAIN:-stable} cargo build --release --locked
# Pin the expanded source, patched seed, extraction recipe and executable together.
find qc src -type f -print0 | sort -z | xargs -0 sha256sum > inputs.sha256
sha256sum Cargo.toml Cargo.lock target/release/qx "$here/build.sh" "$here/entry.rs" "$here/seed.patch" >> inputs.sha256
echo "Prepared experimental $revision in $PWD"
