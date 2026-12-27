#!/bin/sh
# Builds all from nothing into target/ and checks it. It only grows.
set -eu
cd "$(dirname "$0")/.."
cargo build --release --quiet
seed=target/release/seed
$seed tests/seed.qc
# qx made by the seed's interpreter, by itself, and by that one again: the first and the last are the same, byte for byte. (The one in between
# lies at other addresses, because its maker already lies where it would.)
$seed qc/qx/main.qc qx/main.qc target/qx
target/qx qx/main.qc target/qx.2
target/qx.2 qx/main.qc target/qx.3
cmp target/qx target/qx.3
# What the forms of QC mean is the same in machine code.
target/qx ../tests/seed.qc target/seed-test
target/seed-test
target/qx lua/main.qc target/quench
[ -d target/awfy ] || bench/awfy/bundle > /dev/null
cd target/awfy
# Interpreted, and with every function of the program through mix and the printer first.
for how in "" --mix; do
    jobs=
    for f in *.lua; do
        p=${f%.lua}
        case $p in cd) inner=10 ;; *) inner=1 ;; esac
        (../quench $how "$f" 1 $inner 1 2>&1 | tail -1 | grep -q " ok " || { echo "$p $how: wrong"; exit 1; }) &
        jobs="$jobs $!"
    done
    for j in $jobs; do wait "$j"; done
done
echo "qx $(stat -c %s ../qx) bytes, quench $(stat -c %s ../quench) bytes, 14 AWFY programs right, interpreted and mixed"
