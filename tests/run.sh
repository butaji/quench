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
mkdir -p target/aot
# checked WAY COMMAND..: tests/lua.lua, then each AWFY program. In the command, % is the name of the program.
checked() {
    way=$1; shift
    $(echo "$*" | sed s,%,lua,g) || { echo "tests/lua.lua, $way: wrong"; exit 1; }
    jobs=
    for f in target/awfy/*.lua; do
        p=$(basename "$f" .lua)
        case $p in cd) inner=10 ;; *) inner=1 ;; esac
        ($(echo "$*" | sed "s,%,$p,g") 1 $inner 1 2>&1 | tail -1 | grep -q " ok " || { echo "$p, $way: wrong"; exit 1; }) &
        jobs="$jobs $!"
    done
    for j in $jobs; do wait "$j"; done
}
ln -sf ../../tests/lua.lua target/aot/lua.lua
for f in target/awfy/*.lua; do ln -sf ../awfy/$(basename "$f") target/aot/; done
# Interpreted; with hot code compiled while it runs; with everything compiled first; as a finished program of its own.
checked nojit target/quench --no-jit target/aot/%.lua
checked default target/quench target/aot/%.lua
checked mix target/quench --mix target/aot/%.lua
for f in target/aot/*.lua; do target/qx "$f" "${f%.lua}"; done
checked aot target/aot/%
echo "qx $(stat -c %s target/qx) bytes, quench $(stat -c %s target/quench) bytes, 14 AWFY programs right in all four ways"
