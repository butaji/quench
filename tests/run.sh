#!/bin/sh
# All that works so far. It only grows.
set -eu
cd "$(dirname "$0")/.."
cargo build --release --quiet
seed=target/release/seed
$seed tests/seed.qc
for f in seed read; do $seed tests/read.qc ../tests/$f.qc > /dev/null; done
# Lua with its tables, collector and interpreter is read without a type error.
$seed tests/read.qc lua/main.qc main > /dev/null
echo "print: itself, from the rows as read and from those that mix makes"
$seed tests/print.qc ../tests/print.qc
# The rows give the same results as the text, before mix and after it; mix, made by mix, makes the same as mix.
for mixed in 0 1; do
    $seed tests/run.qc ../tests/seed.qc $mixed
    $seed tests/run.qc ../tests/mix.qc $mixed ../tests/seed.qc test 2> target/mix.$mixed
done
$seed tests/mix.qc ../tests/seed.qc test 2> target/mix
# Where the program lies is no difference.
for f in target/mix target/mix.0 target/mix.1; do sed -i "s/= 1[0-9]\{12\}$/= an address/" $f; done
cmp target/mix target/mix.0
cmp target/mix target/mix.1
echo "mix: rows of all of mix, before and after"
$seed tests/mix.qc ../tests/mix.qc
