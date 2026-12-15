#!/usr/bin/env bash
set -euo pipefail

root_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root_dir"

. "$root_dir/tools/lib/rg.sh"
rg_require "Rust linting"

tools/check-boundaries.sh
cargo run --quiet -p quench-lint

cargo fmt --all -- --check
# The host implementation is covered by its dedicated Node oracle; the
# node-test fixture crate pulls it into workspace resolution, so exclude both
# host packages from this interpreter-focused style gate.
cargo clippy --workspace --exclude quench --exclude quench-node-test --all-targets -- -D warnings
