#!/bin/sh
# Builds all from nothing into target/ and checks it. It only grows.
set -eu
cd "$(dirname "$0")/.."
case "$(uname -s)-$(uname -m)" in
    Darwin-arm64) driver=qx/mac.qc; host=mac ;;
    Linux-x86_64) driver=qx/main.qc; host=linux ;;
    *) echo "Supported hosts are macOS arm64 and Linux x86-64" >&2; exit 1 ;;
esac
# macOS requires a signature for each new arm64 executable. Give each
# generation the same identifier so the signatures also compare byte for byte.
finish() {
    if [ "$driver" = qx/mac.qc ]; then codesign -fs - -i "$2" "$1"; fi
}
cargo build --release --quiet
seed=target/release/seed
$seed tests/seed.qc
# qx made by the seed's interpreter, by itself, and by that one again: the first and the last are the same, byte for byte. (The one in between
# lies at other addresses, because its maker already lies where it would.)
$seed "qc/$driver" "$driver" target/qx
finish target/qx qx
target/qx "$driver" target/qx.2
finish target/qx.2 qx
target/qx.2 "$driver" target/qx.3
finish target/qx.3 qx
cmp target/qx target/qx.3
# What the forms of QC mean is the same in machine code.
target/qx ../tests/seed.qc target/seed-test
finish target/seed-test seed-test
target/seed-test
printf '(use "print/%s-live.qc") (use "../tests/jones.qc")\n' "$host" >target/jones.qc
target/qx ../target/jones.qc target/jones
finish target/jones jones
target/jones
reject() {
    if target/jones reject "$1" 2>target/reject.log; then exit 1; fi
    grep -qx "$2" target/reject.log
}
reject recursion 'static call escaped specialization'
reject call 'call outside the bound program'
reject frame 'dynamic frame in static function'
reject source 'source address escaped specialization'
echo "Jones, GPC and projection checks passed"
target/qx "lua/$host.qc" target/quench
finish target/quench quench
without=$([ "$host" = mac ] && echo no-overflow) || true
target/quench tests/guards.lua $without
target/quench --no-jit tests/guards.lua $without
target/quench --no-jit tests/lua.lua
target/quench tests/lua.lua
target/quench --mix tests/lua.lua
target/qx tests/lua.lua target/lua-test
target/lua-test
# A finished program that loads texts keeps the parser and the interpreter; one that asks for functions by a name it makes gets them from _G.
echo 'local t = "return string.for" .. "mat(\"%d %s\", math.ma" .. "x(3, 4), ...)" print(load(t)("a"), _G["ty" .. "pe"](1))' > target/loads.lua
target/quench aot target/loads.lua target/loads
[ "$(target/loads)" = "$(target/quench target/loads.lua)" ] && [ "$(target/loads)" = "4 a	number" ] || { echo "loads (aot): wrong output" >&2; exit 1; }
bench/awfy/bundle > /dev/null
cd target/awfy
mkdir -p ../aot
check_output() {
    label=$1 expected=$2
    shift 2
    result=$("$@") || { echo "$label: failed" >&2; return 1; }
    [ "$result" = "$expected" ] || { echo "$label: wrong output" >&2; return 1; }
}
# The programs and the ways to run them don't depend on each other, so they run side by side.
jobs=
check() { check_output "$@" & jobs="$jobs $!"; }
while read -r p title count modules; do
    f=$p.lua
    case $p in cd) inner=10 ;; towers) inner=100 ;; *) inner=1 ;; esac   # towers: until the collector has run
    ../jones "$f"
    expected=$(cat "$p.expected")
    rm -f "../aot/$p"
    ../quench aot "$f" "../aot/$p"
    check "$p (--no-jit)" "$expected" ../quench --no-jit "$f" 1 "$inner" 1
    check "$p (default)" "$expected" ../quench "$f" 1 "$inner" 1
    check "$p (--mix)" "$expected" ../quench --mix "$f" 1 "$inner" 1
    check "$p (aot)" "$expected" "../aot/$p" 1 "$inner" 1
done < ../../bench/awfy/programs.txt
for job in $jobs; do wait "$job"; done
# A finished program holds only what it reaches: neither the parser nor mix.
[ "$host" = mac ] || [ "$(wc -c < ../aot/sieve)" -lt 120000 ] || { echo "sieve (aot): too large" >&2; exit 1; }
echo "qx $(wc -c < ../qx | tr -d " ") bytes, quench $(wc -c < ../quench | tr -d " ") bytes, 14 AWFY programs passed in all 3 modes and --mix"
