#!/bin/sh
# All that works so far. It only grows.
set -eu
cd "$(dirname "$0")/.."
cargo build --release --quiet
seed=target/release/seed
$seed tests/seed.qc
for f in seed read; do $seed tests/read.qc ../tests/$f.qc > /dev/null; done
