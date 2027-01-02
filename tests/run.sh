#!/bin/sh
# Builds all from nothing into target/ and checks it. It only grows.
set -eu
case $0 in */*) cd "${0%/*}/.." ;; *) cd .. ;; esac
case "$(uname -sm)" in
    'Darwin arm64') driver=qx/mac.qc; host=mac ;;
    'Darwin x86_64') driver=qx/mac-x86.qc; host=mac-x86 ;;
    'Linux x86_64') driver=qx/main.qc; host=linux ;;
    'Linux aarch64') driver=qx/linux-arm64.qc; host=linux-arm64 ;;
    *) echo "Supported hosts are macOS arm64/x86-64 and Linux x86-64/aarch64" >&2; exit 1 ;;
esac
# macOS requires a signature for each new arm64 executable. Give each
# generation the same identifier so the signatures also compare byte for byte.
finish() {
    case $host in mac*) codesign -fs - -i "$2" "$1" ;; esac
}
build() {
    target/qx "$1" "$2"
    finish "$2" "${3:-${2##*/}}"
}
budgets="$PWD/bench/budgets.py"
system_build() {
    if [ "$host" = mac ]; then
        python3 "$budgets" --gaps "${3%.trace}-build.qc" --build "$@"
    else
        "$@"
    fi
}
check_output() (
    label=$1 expected=$2
    shift 2
    result=$("$@") || { echo "$label: failed" >&2; return 1; }
    [ "$result" = "$expected" ] || { echo "$label: wrong output" >&2; return 1; }
)
# Quick runs reuse current executables. The full suite always builds both from source.
mode=${1-}
case "$mode" in quick|build|prepare|compiler) reuse=1 ;; *) reuse=0 ;; esac
rebuild() {
    out=$1
    shift
    # macOS sh rounds -nt to seconds and misses rapid edits.
    [ "$reuse" = 0 ] || [ ! -f "$out" ] || ! newer=$(find "$@" -newer "$out" -print -quit) || [ -n "$newer" ]
}
seed="Cargo.toml Cargo.lock src"
if rebuild target/qx $seed qc/qx qc/mix qc/print qc/core qc/quench; then
    rm -f target/qx.0 target/qx.new
    if rebuild target/qx $seed; then
        cargo build --release --quiet
        # The seed-only entry only opens with mix; QX makes the production compiler.
        target/release/seed "qc/$driver" "$driver" target/qx.0
    else
        # Rebuild twice so quick edits keep the same addresses as a clean build.
        target/qx "$driver" target/qx.0
    fi
    finish target/qx.0 qx
    target/qx.0 "$driver" target/qx.new
    finish target/qx.new qx
    mv target/qx.new target/qx
    rm -f target/qx-reject.new
    rm -f target/qx-reject.log
    if target/qx "$driver" target/qx-reject.new plain >/dev/null 2>target/qx-reject.log; then
        echo "QX accepted a seed-only argument" >&2
        exit 1
    fi
    grep -F "usage: qx FILE.qc OUT" target/qx-reject.log >/dev/null
    [ ! -e target/qx-reject.new ]
    rm -f target/qx-target-reject.log
    if target/qx --target >/dev/null 2>target/qx-target-reject.log; then
        echo "QX accepted an incomplete target argument" >&2
        exit 1
    fi
    grep -F "usage: qx --target PLATFORM FILE OUT" target/qx-target-reject.log >/dev/null
    rm -f target/qx-mac-arm64 target/qx-linux-x86-64 target/qx-linux-arm64 target/qx-mac-x86-64
fi
[ "$mode" != compiler ] || exit 0
# Generate ordinary QC for the JavaScript frontend. The same source is
# used by every host driver, including subsequent qx and cross builds.
if [ ! -d target/js ]; then
    # Publish only a complete extraction, so interrupted builds can resume.
    stage=$(mktemp -d "$PWD/target/.js.XXXXXXXX")
    trap 'rm -rf "$stage"' EXIT
    CARGO_TARGET_DIR="$stage/input/target" tools/qc-import/test.sh prepare "$stage/input"
    mv "$stage/input" target/js
    rmdir "$stage"
    trap - EXIT
fi
if [ "$reuse" = 0 ] || [ ! -f target/js/linked.sha256 ] ||
   [ tools/qc-import/test.sh -nt target/js/full.qc ] ||
   ! (cd target/js && sha256sum --status -c linked.sha256); then
    tools/qc-import/test.sh expand target/js
fi
[ "$mode" != prepare ] || exit 0
if rebuild target/quench target/qx qc target/js/full.qc; then
    rm -f target/quench.new target/quench.3 target/quench-js
    system_build target/qx --costs target/lua.trace "quench/$host.qc" target/quench.new
    finish target/quench.new quench
    mv target/quench.new target/quench
fi
[ "$mode" != build ] || exit 0
short_run() {
    case $1 in cd) size="10 1" ;; towers) size="100 1" ;; *) size="1 1" ;; esac   # towers: until the collector has run
}
if [ "$mode" = quick ]; then
    shift
    if [ "$#" = 0 ]; then set -- tests/lua.lua; fi
    case $1 in
        *.lua|*/*) ;;
        *) short_run "$1"
           file=target/awfy/$1.lua
           if rebuild "$file" bench/awfy; then bench/awfy/bundle "$1"; fi
           set -- "$file" 1 ${2:-$size} ;;
    esac
    exec target/quench --no-jit "$@"
fi

for name in bad-constant-if bad-either-constant; do
    rm -f "target/$name"
    if target/qx "../tests/$name.qc" "target/$name" >"target/$name.log" 2>&1; then
        echo "QX accepted unsupported constant expression in $name" >&2
        exit 1
    fi
    grep -F "a constant is made with operations" "target/$name.log" >/dev/null
    [ ! -e "target/$name" ]
done

# All modes are one projection: a rule asks for a fact, not for the mode. These few places still do, and their number only falls.
asks=$(grep -rhEo "\(load8 (JIT|CLASSED|LEAVER|UNHURRIED|OUTPUT) 0\)" qc | wc -l)
[ "$asks" -le 6 ] || { echo "$asks places ask for the mode, 6 are left: ask for a fact" >&2; exit 1; }
# What the library's texts reach by a name of their own (JS-OWN) has each name once: of two, one would silently be the other.
twice=$(grep -oE '\("#[a-z]+" js-' qc/js/own.qc | sort | uniq -d)
[ -z "$twice" ] || { echo "named twice in JS-OWN: $twice" >&2; exit 1; }
# A question about a fact (F-) has a number of its own: two with one number would each get the other's answer.
twice=$(grep -rhoE "\(def F-[A-Z-]+ [1-9][0-9]*\)" qc | grep -oE "[0-9]+" | sort | uniq -d)
[ -z "$twice" ] || { echo "two facts have the number $twice" >&2; exit 1; }
# There is one JavaScript. What is left of the imported one goes into it part by part, and only shrinks.
second=$(find qc/js/import tools/qc-import -type f -exec cat {} + | wc -l)
[ "$second" -le 3830 ] || { echo "the second JavaScript has $second lines, 3830 are left: add it to the one (AGENTS.md, JavaScript, says where) and take it out here" >&2; exit 1; }
# What was measured on one machine or system changes no other: each builds without the files of the others, and all have the same names.
for pair in 'x86-64 arm64' 'linux mac'; do
    set -- $pair
    [ "$(grep -o '^(def [^ ]*' "qc/on/$1.qc")" = "$(grep -o '^(def [^ ]*' "qc/on/$2.qc")" ] || { echo "qc/on: $1 and $2 differ in names" >&2; exit 1; }
done
(
for pair in 'main x86-64 linux' 'mac arm64 mac' 'linux-arm64 arm64 linux' 'mac-x86 x86-64 mac'; do
    set -- $pair
    rm -rf "target/on-$1" && mkdir "target/on-$1" && cp -R qc "target/on-$1/qc" && rm "target/on-$1"/qc/on/*
    cp "qc/on/$2.qc" "qc/on/$3.qc" "target/on-$1/qc/on/"
    (cd "target/on-$1" && ../qx "qx/$1.qc" qx)
    rm -rf "target/on-$1"
done
) & jobs=$!
(
# Cross-platform Quench generation and executable header checks.
for p in mac-arm64 linux-x86-64 linux-arm64 mac-x86-64; do
    target/qx --target "$p" quench "target/xplat-quench-$p"
done
python3 -c '
import struct
checks = [
    ("mac-arm64", "macho", 0x0100000c),
    ("mac-x86-64", "macho", 0x01000007),
    ("linux-x86-64", "elf", 62),
    ("linux-arm64", "elf", 183),
]
for name, fmt, arch in checks:
    d = open(f"target/xplat-quench-{name}", "rb").read(64)
    if fmt == "macho":
        magic, cpu = struct.unpack_from("<II", d, 0)
        assert magic == 0xfeedfacf and cpu == arch, f"{name}: bad Mach-O {magic:#x} {cpu:#x}"
    else:
        assert d[:4] == b"\x7fELF", f"{name}: bad ELF magic"
        mach, = struct.unpack_from("<H", d, 18)
        assert mach == arch, f"{name}: bad ELF e_machine {mach}"
        entry, count = struct.unpack_from("<HH", d, 54)
        assert entry == 56 and 0 < entry * count <= 4096, f"{name}: ELF program headers exceed one page"
'
# What macOS gets on x86-64 is read, and run as far as that goes without a Mac.
[ "$host" != linux ] || python3 tests/mach.py target/qx target/xplat-quench-mac-x86-64
rm -f target/xplat-quench-mac-arm64 target/xplat-quench-linux-x86-64 target/xplat-quench-linux-arm64 target/xplat-quench-mac-x86-64
) & jobs="$jobs $!"
(
target/release/seed tests/seed.qc
# qx made with mix only opening, by itself, and by that one again: the first and the last are the same, byte for byte. (The one in between
# lies at other addresses, because its maker already lies where it would.)
rm -f target/qx.2 target/qx.3
build "$driver" target/qx.2 qx
system_build target/qx.2 --costs target/qx.trace "$driver" target/qx.3
finish target/qx.3 qx
cmp target/qx target/qx.3
rm -f target/quench.3
target/qx.3 "quench/$host.qc" target/quench.3
finish target/quench.3 quench
cmp target/quench target/quench.3
# Nothing goes around what qx mixed from the interpreter.
target/qx --blocks target/ways.trace "quench/$host.qc" target/quench.ways
python3 tests/one-way.py target/ways.trace
python3 benches/lacks.py target/ways.trace
# And nothing of the interpreter stays in a finished program.
python3 tests/leftover.py target/qx "$host"
# What the forms of QC mean is the same in machine code.
build ../tests/seed.qc target/seed-test
target/seed-test
build ../tests/apart.qc target/apart
target/apart
build ../tests/dead-regions.qc target/dead-regions
check_output "dead regions" "$(printf '130\n0\n123\n0')" sh -c 'target/dead-regions 2>&1'
# Loop constants must survive when more floats are live than there are registers.
awk 'BEGIN {
    print "(use \"core/rows.qc\") (room A 256) (rare (work p n) (rec go (j 0) (if (< j n) (let ("
    for (i=0; i<32; i++) printf "x%d (f+ (num (load8 p %d)) 1.25)\n", i, i*8
    print ")"
    for (i=0; i<32; i++) printf "(store8 p %d (int (f* x%d 2.0)))\n", i*8, i
    print "(go (+ j 1)))))) (def (main sp) (work A 3) (rec check (p A) (if (= p (+ A 256)) 0 (f= (num (load8 p 0)) 17.5) (check (+ p 8)) 1)))"
}' >target/spill.qc
build ../target/spill.qc target/spill
target/spill
) & jobs="$jobs $!"
# A number that is used as an address, one that an address becomes on its way through a room, and a number as a value of the language.
mixed() {
    printf '(use "core/rows.qc") %s\n' "$2" >target/mixed.qc
    if target/qx "${3+$3/../}../target/mixed.qc" target/mixed >target/mixed.log 2>&1; then exit 1; fi
    grep -q "$1" target/mixed.log
}
mixed 'rooms exceed their arena' '(room HUGE (<< 1 31)) (def (main sp) 0)'
mixed 'an address meets a number' '(def (main sp) (load8 (<< (load8 sp 0) 3) 0))'
mixed 'an address meets a number' '(room AT 8) (def (at) (load8 AT 0)) (def (main sp) (do (store8 AT 0 (own-of sp)) (>> (at) 3))) (def (own-of p) (+ p (load8 p 0)))'
# One place ends facts, one asks: who does it by hand is refused, in mix itself too.
mixed 'breach: only others may do this' '(room AT 8) (only (note! AT) ends) (def (note! p v) (store8 p 0 v)) (def (ends v) (note! AT v)) (def (breach v) (note! AT v)) (def (main sp) (do (ends 1) (breach 2)))'
for breach in '(note! FLOOR 0)' '(put 2 0 0 0)' '(put 3 0 0 0)'; do
    mixed 'breach: only others may do this' "(use \"core/read.qc\") (use \"mix/mix.qc\") (own \"print/$host-live.qc\") (def (breach) $breach) (def (main sp) (breach))"
done
# What a layer may name and change: mix names nothing of the runtime, neither its rooms nor what writes them, and nobody changes what is no `given` of mix.
runtime="(def JS 0) (def HEARS 0) (own \"print/$host-live.qc\") (use \"lua/compiler.qc\") (def (main sp) (breach))"
mixed 'HEAP is of a layer behind' "$runtime (def (breach) (store8 HEAP 0 0))" mix
mixed 'HEAP is of a layer behind' "$runtime (def MINE HEAP) (def (breach) (load8 MINE 0))" mix
mixed 'collect is of a layer behind' "$runtime (def (breach) (collect 0))" mix
for breach in '(store8 LOOPS 0 1)' '(let (p LOOPS) (load8 p 0))' '(clear-bytes LOOPS 8)'; do
    mixed 'a room of another layer is only read' "(use \"core/read.qc\") (use \"mix/mix.qc\") (def (breach) $breach) (def (main sp) (breach))" lua
done
# Facts tell a value by the one number of the form that made it.
mixed 'my-val is a form, but there for each language' '(either JS 0 1) (form (my-val n) val (if JS (val n) (val (+ n 1)))) (def (my? (v val)) (int v)) (def (my-of (v val)) (int v)) (def (main sp) (int (my-val (load8 sp 0))))'
mixed 'an argument has another type' '(def (word (v val)) (int v)) (def (main sp) (word (load8 sp 0)))'
# Only mix makes a result: what is printed is no number, no place in a program, and nothing that another function calls one.
result='(def (shown (r result)) (load8 r 0)) (def (made-so x) result x)'
mixed 'an argument has another type' "$result (def (main sp) (shown (+ sp 8)))"
mixed 'an argument has another type' "$result (def (run (pc place)) (shown pc)) (def (main sp) (run (pointer sp)))"
mixed 'an argument has another type' "$result (def (main sp) (shown (if (load8 sp 0) (made-so sp) sp)))"
mixed 'only mix makes a result' "$result (def (too x) result (+ x 8)) (def (main sp) (+ (shown (made-so sp)) (shown (too sp))))"
# And a place in a program becomes no number, and goes to nobody unknown.
mixed 'a place would be left in a program' '(def (at (pc place)) (int pc)) (def (main sp) (at (pointer sp)))'
mixed 'a place would be left in a program' '(def (at (pc place)) (call (load8 pc 0) pc)) (def (main sp) (at (pointer sp)))'
mixed 'a place would be left in a program' '(def (at (pc place)) (int (val pc))) (def (main sp) (at (pointer sp)))'
mixed 'a place would be left in a program' '(def (at (pc place)) (sys 3 pc)) (def (main sp) (at (pointer sp)))'
printf '(def JS 0) (def HEARS 0) (own "print/%s-live.qc") (use "../tests/jones.qc")\n' "$host" >target/jones.qc
build ../target/jones.qc target/jones
printf '(def JS 1) (def HEARS 0) (own "print/%s-live.qc") (use "js/syntax.qc") (use "../tests/jones.qc") (use "js/lib.qc")\n' "$host" >target/jones-js.qc
build ../target/jones-js.qc target/jones-js
target/jones-js tests/args.js budget >target/args-js.bodies
test -s target/args-js.bodies
target/jones-js tests/basic.js
target/jones-js tests/construct.js
target/jones-js tests/methods.js
printf '(use "print/%s-live.qc") (use "../tests/check-proofs.qc")\n' "$host" >target/check-proofs.qc
build ../target/check-proofs.qc target/check-proofs
target/check-proofs ../tests/proofs.qc
printf '(use "print/%s-live.qc") (use "core/read.qc") (own "mix/mix.qc") (use "../tests/const-rewind.qc")\n' "$host" >target/check-const.qc
build ../target/check-const.qc target/check-const
target/check-const
# Each question about facts has a number of its own.
twice=$(grep -ohE '\bF-[A-Z-]+ [0-9]+\b' qc/core/parts.qc qc/core/live.qc qc/rt/heap.qc qc/lua/compiler.qc | sort -u | sed 's/.* //' | sort | uniq -d)
[ -z "$twice" ] || { echo "two questions have the number $twice" >&2; exit 1; }
python3 tests/test_goals.py
python3 tests/test_improve.py
python3 tests/test_check_proofs.py
python3 tests/test_linux_gates.py
python3 tests/test_parts.py
python3 tests/test_round.py
python3 tests/test_usual.py
if [ "$host" = linux ]; then python3 tests/test_native_earley.py; fi
python3 tests/test_lua_programs.py
python3 tests/test_lua_grammar.py
python3 tests/test_lua_pressure.py
if [ "$host" = linux ]; then
    python3 tests/test_instant_fix.py
    python3 tests/test_against_instant.py
    sh tests/test_suite.sh
fi
build ../target/goals.qc target/check-goals
target/check-goals
(
target/jones
target/jones tests/lua.lua
target/jones tests/lua-extra.lua
reject() {
    if target/jones reject "$1" 2>target/reject.log; then exit 1; fi
    grep -qx "$2" target/reject.log
}
reject jumps 'function, branch retries, limit'
reject xlarge 'function, branch retries, limit'
reject issuance 'compilation function, visits, limit'
reject visits 'mix row, visits, limit'
reject operation 'printer row, bytes, limit'
reject propagation 'fact function, visits, limit'
reject data 'function, data bytes, limit'
reject words 'function, block bytes, limit'
reject links 'function, relocations, limit'
reject recursion 'static call escaped specialization'
reject call 'call outside the bound program'
reject ztarget 'call outside the function table'
reject table 'whole-program fact table full'
reject frame 'dynamic frame in static function'
reject source 'source address escaped specialization'
echo "Jones, GPC and projection checks passed"
) & jobs="$jobs $!"
# Each program with a text beside it says just that in each mode: a new test is two files and no line here.
for text in tests/*.txt; do name=$(basename "$text" .txt); [ -f "tests/$name.js" ] || continue; (
    expected=$(cat "tests/$name.txt")
    check_output "$name (no JIT)" "$expected" target/quench --no-jit "tests/$name.js"
    check_output "$name (default)" "$expected" target/quench "tests/$name.js"
    target/quench aot "tests/$name.js" "target/$name-js"
    check_output "$name (aot)" "$expected" "target/$name-js"
) & jobs="$jobs $!"; done
# Programs made by chance, the same ones each time, do the same in all modes. Other seeds, and Node beside them: tests/odd.py.
(python3 tests/odd.py --programs 64 --seconds 60) & jobs="$jobs $!"
# What is compiled while a program runs comes in the later rounds only.
(
for said in "richards Richards 1" "deltablue DeltaBlue 1" "crypto Crypto 2" "raytrace RayTrace 1" "earley-boyer EarleyBoyer 2" "regexp RegExp 1" "splay Splay 1" "navier-stokes NavierStokes 1"; do
    check_output "$said (default, 7 rounds)" "${said#* }" target/quench "bench/v8v7/${said%% *}.js" 7
done
) & jobs="$jobs $!"
(
# A second script shares globals, but does not impose strict mode on the first.
expected='8 8
ReferenceError'
target/quench --help | grep -q -- '--js'
check_output "JS script arguments" "2 --module" target/quench --js tests/args.js --module
check_output "Node-compatible interpreter in the single executable" "function undefined false" target/quench --node tests/native-node/ordinary.js
if [ -e target/quench-js ]; then echo "unexpected quench-js sidecar" >&2; exit 1; fi
check_output "JS preload" "$expected" target/quench --preload tests/preload.js tests/preloaded.js
check_output "JS preload (no JIT)" "$expected" target/quench --no-jit --preload tests/preload.js tests/preloaded.js
target/quench aot tests/args.js target/args-js
# A finished program has the texts of its modules with it.
(echo 'd runs'; sed -n '2,$p' tests/modules.txt | sed '$d') >target/module-run.txt
target/quench aot tests/modules/a.mjs target/module-aot
check_output "JS arguments (no JIT)" "2 one" target/quench --no-jit tests/args.js one
check_output "JS arguments (default)" "3 two" target/quench tests/args.js two three
dataview_whole_zero=$(cat tests/js-dataview-whole-zero.txt)
check_output "JS ToInteger zero normalization" "$dataview_whole_zero" target/quench tests/js-dataview-whole-zero.js
check_output "JS ToInteger zero normalization (no JIT)" "$dataview_whole_zero" target/quench --no-jit tests/js-dataview-whole-zero.js
target/quench aot tests/js-dataview-whole-zero.js target/js-dataview-whole-zero
check_output "JS ToInteger zero normalization (AOT)" "$dataview_whole_zero" target/js-dataview-whole-zero

typedarray_brand=$(cat tests/js-typedarray-brand.txt)
check_output "JS TypedArray getter brand checks" "$typedarray_brand" target/quench tests/js-typedarray-brand.js
check_output "JS TypedArray getter brand checks (no JIT)" "$typedarray_brand" target/quench --no-jit tests/js-typedarray-brand.js
target/quench aot tests/js-typedarray-brand.js target/js-typedarray-brand
check_output "JS TypedArray getter brand checks (AOT)" "$typedarray_brand" target/js-typedarray-brand

typedarray_species=$(cat tests/js-typedarray-species.txt)
check_output "JS TypedArray species semantics" "$typedarray_species" target/quench tests/js-typedarray-species.js
check_output "JS TypedArray species semantics (no JIT)" "$typedarray_species" target/quench --no-jit tests/js-typedarray-species.js
target/quench aot tests/js-typedarray-species.js target/js-typedarray-species
check_output "JS TypedArray species semantics (AOT)" "$typedarray_species" target/js-typedarray-species
native_probe=$(printf '%s\n' \
    'alias true true' \
    'mutation 17' \
    'direct eval function true' \
    'indirect eval undefined' \
    'escaped true' \
    'error Error MODULE_NOT_FOUND' \
    'error Error MODULE_NOT_FOUND' \
    'invalid TypeError ERR_INVALID_ARG_TYPE' \
    'global false false')
native_path=$(printf '%s\n' \
    'sep /' \
    'delimiter :' \
    'posix true' \
    'descriptor true true true function' \
    'normalize /a/c/' \
    'join /a/c' \
    'absolute true' \
    'dirname /a' \
    'basename b' \
    'extname .txt')
native_hoists=$(printf '%s\n' 'before declaration local' 'after declaration local nested')
native_vars=$(printf '%s\n' 'bare var function' 'initialized var 12' 'assignment 13')
check_output "Native CJS require (default)" "$native_probe" target/quench tests/native-node/require-probe.cjs
check_output "Native CJS require (no JIT)" "$native_probe" target/quench --no-jit tests/native-node/require-probe.cjs
target/quench aot tests/native-node/require-probe.cjs target/native-require
check_output "Native CJS require (AOT)" "$native_probe" target/native-require
native_resolve=$(cat tests/native-node/require-resolve.expected)
check_output "Native CJS require.resolve" "$native_resolve" target/quench tests/native-node/require-resolve.cjs
check_output "Native CJS require.resolve (no JIT)" "$native_resolve" target/quench --no-jit tests/native-node/require-resolve.cjs
target/quench aot tests/native-node/require-resolve.cjs target/native-require-resolve
check_output "Native CJS require.resolve (AOT)" "$native_resolve" target/native-require-resolve
check_output "Native CJS hoists" "$native_hoists" target/quench tests/native-node/require-hoists.cjs
check_output "Native CJS hoists (no JIT)" "$native_hoists" target/quench --no-jit tests/native-node/require-hoists.cjs
target/quench aot tests/native-node/require-hoists.cjs target/native-require-hoists
check_output "Native CJS hoists (AOT)" "$native_hoists" target/native-require-hoists
check_output "Native CJS var declarations" "$native_vars" target/quench tests/native-node/require-var.cjs
check_output "Native CJS var declarations (no JIT)" "$native_vars" target/quench --no-jit tests/native-node/require-var.cjs
target/quench aot tests/native-node/require-var.cjs target/native-require-var
check_output "Native CJS var declarations (AOT)" "$native_vars" target/native-require-var
check_output "Native CJS closure" "true b" target/quench tests/native-node/require-closure.cjs
check_output "Native CJS closure (no JIT)" "true b" target/quench --no-jit tests/native-node/require-closure.cjs
target/quench aot tests/native-node/require-closure.cjs target/native-require-closure
check_output "Native CJS closure (AOT)" "true b" target/native-require-closure
check_output "Native CJS path methods" "$native_path" target/quench tests/native-node/require-path.cjs
check_output "Native CJS path methods (no JIT)" "$native_path" target/quench --no-jit tests/native-node/require-path.cjs
target/quench aot tests/native-node/require-path.cjs target/native-require-path
check_output "Native CJS path methods (AOT)" "$native_path" target/native-require-path
native_path_parse=$(cat tests/native-node/require-path-parse-format.expected)
check_output "Native CJS path parse and format" "$native_path_parse" target/quench tests/native-node/require-path-parse-format.cjs
check_output "Native CJS path parse and format (no JIT)" "$native_path_parse" target/quench --no-jit tests/native-node/require-path-parse-format.cjs
target/quench aot tests/native-node/require-path-parse-format.cjs target/native-require-path-parse-format
check_output "Native CJS path parse and format (AOT)" "$native_path_parse" target/native-require-path-parse-format
native_path_resolve=$(cat tests/native-node/require-path-resolve-relative.expected)
check_output "Native CJS path resolve and relative" "$native_path_resolve" target/quench tests/native-node/require-path-resolve-relative.cjs
check_output "Native CJS path resolve and relative (no JIT)" "$native_path_resolve" target/quench --no-jit tests/native-node/require-path-resolve-relative.cjs
target/quench aot tests/native-node/require-path-resolve-relative.cjs target/native-require-path-resolve-relative
check_output "Native CJS path resolve and relative (AOT)" "$native_path_resolve" target/native-require-path-resolve-relative
check_output "Native CJS private require root survives allocation" "undefined true /b" target/quench tests/native-node/require-root-gc.cjs
check_output "Native CJS private require root survives allocation (no JIT)" "undefined true /b" target/quench --no-jit tests/native-node/require-root-gc.cjs
target/quench aot tests/native-node/require-root-gc.cjs target/native-require-root-gc
check_output "Native CJS private require root survives allocation (AOT)" "undefined true /b" target/native-require-root-gc
check_output "CJS strings and comments do not expose require" "require(\"path\") undefined false" target/quench tests/native-node/strings-comments.cjs
check_output "CJS strings and comments do not expose require (no JIT)" "require(\"path\") undefined false" target/quench --no-jit tests/native-node/strings-comments.cjs
target/quench aot tests/native-node/strings-comments.cjs target/native-cjs-no-require
check_output "CJS strings and comments do not expose require (AOT)" "require(\"path\") undefined false" target/native-cjs-no-require
check_output "Native CJS HTML comments and operator tokens" "true 2 --> in a string <!-- and --> in a template" target/quench tests/native-node/html-comments.cjs
check_output "Native CJS HTML comments and operator tokens (no JIT)" "true 2 --> in a string <!-- and --> in a template" target/quench --no-jit tests/native-node/html-comments.cjs
target/quench aot tests/native-node/html-comments.cjs target/native-html-comments
check_output "Native CJS HTML comments and operator tokens (AOT)" "true 2 --> in a string <!-- and --> in a template" target/native-html-comments
check_output "Module Function constructor uses Script parsing" "module dynamic Function ok" target/quench --module tests/native-node/html-comments-module.mjs
if target/quench --module tests/native-node/html-comments-module-error.mjs >target/native-html-comments-module-error 2>&1; then
    echo "module accepted an HTML comment" >&2; exit 1
fi
grep -q "HTML comments are not allowed in modules" target/native-html-comments-module-error
check_output "Ordinary JS has no require" "undefined undefined false" target/quench tests/native-node/ordinary.js
check_output "Ordinary JS has no require (no JIT)" "undefined undefined false" target/quench --no-jit tests/native-node/ordinary.js
target/quench aot tests/native-node/ordinary.js target/ordinary-no-require
check_output "Ordinary JS has no require (AOT)" "undefined undefined false" target/ordinary-no-require
if target/quench tests/native-node/require-lexical-error.cjs >target/native-require-error 2>&1; then
    echo "Native CJS lexical require declaration was accepted" >&2; exit 1
fi
grep -q "Identifier 'require' has already been declared" target/native-require-error
# The grammars say a program again in either language, and it does the same.
printf '(own "print/%s-live.qc") (use "quench/say.qc")\n' "$host" >target/say.qc
build ../target/say.qc target/say
expected=$(cat tests/said.txt)
target/say tests/said.js >target/said.js
target/say tests/said.js lua >target/said.lua
target/say target/said.lua js >target/said-again.js
(echo 'console = {log = print}'; cat target/said.lua) >target/said-run.lua
for said in tests/said.js target/said.js target/said-run.lua target/said-again.js; do check_output "$said" "$expected" target/quench "$said"; done
# What would do something else in Lua is not printed, one on each line.
while IFS= read -r text; do
    printf '%s\n' "$text" > target/unsaid.js
    if target/say target/unsaid.js lua >/dev/null 2>&1; then echo "printed with another meaning: $text" >&2; exit 1; fi
done < tests/unsaid.txt
# What is no program is refused, one on each line.
while IFS= read -r text; do
    printf '%s\n' "$text" > target/refused.js
    if target/quench target/refused.js >/dev/null 2>&1; then echo "accepted: $text" >&2; exit 1; fi
done < tests/refused.txt
check_output "JS arguments (aot)" "2 one" target/args-js one
check_output "JS arguments (aot, changed)" "3 two" target/args-js two three
cp tests/args.js target/args.mjs
cp tests/args.js target/args.cjs
echo 'export const n = 42; print(n, scriptArgs[1]);' >target/export.mjs
for mode in "" --no-jit; do check_output "JS global that is undefined $mode" "$(cat tests/undefined-global.txt)" target/quench $mode tests/undefined-global.js; done
check_output "JS module graph" "$(cat target/module-run.txt)" target/quench tests/modules/a.mjs
check_output "JS module graph (aot)" "$(cat target/module-run.txt)" target/module-aot
check_output "JS module" "42 one" target/quench target/export.mjs one
check_output "JS module goal" "42 two" target/quench --module target/export.mjs two
check_output "JS .mjs" "2 one" target/quench --no-jit target/args.mjs one
check_output "JS .cjs" "2 two" target/quench target/args.cjs two
target/quench aot target/args.mjs target/args-image.lua
check_output "JS AOT with misleading output suffix" "2 one" target/args-image.lua one
target/qx target/args.cjs target/args-qx.lua
check_output "qx dispatches .cjs AOT" "2 one" target/args-qx.lua one
target/qx tests/args.js target/args-from-qx.lua
check_output "qx dispatches .js AOT" "2 two" target/args-from-qx.lua two
check_output "JS --costs" "2 one" target/quench --costs target/dispatch-js.trace tests/args.js one
check_output "JS --blocks" "2 one" target/quench --blocks target/dispatch-js.blocks tests/args.js one
check_output "Lua --costs" "$(printf 'Lua fallback\ttests/basic.js')" target/quench --costs target/dispatch-lua.trace tests/lua-fallback.txt tests/basic.js
echo "Basic JavaScript passed in all 3 modes"
) & jobs="$jobs $!"
(
without=$([ "$host" = mac ] && echo no-overflow) || true
target/quench tests/guards.lua $without
target/quench --no-jit tests/guards.lua $without
target/quench aot tests/guards.lua target/guards-aot
target/guards-aot no-overflow
# A function can have more rows than the 16-bit register count.
awk 'BEGIN { print "local x=1"; for (i=0;i<37000;i++) print "x=x+1"; print "assert(x==37001)" }' >target/long.lua
target/quench --no-jit target/long.lua
# A loop that is longer than one walk goes in parts.
awk 'BEGIN { print "x = 0 function f(a) x = x + a end for _, v in ipairs(arg) do"; for (i=0;i<1200;i++) print "f(v // 1)"; print "end print(x)" }' >target/long-loop.lua
target/quench aot target/long-loop.lua target/long-loop
check_output "long loop (aot)" 3600 target/long-loop 1 2
target/quench --no-jit tests/lua.lua
target/quench tests/lua.lua
target/qx tests/lua.lua target/lua-test
target/lua-test
# Nothing is both writable and executable, and without the JIT nothing asks for that either.
if [ "$host" = linux ]; then
    target/qx ../tests/sealed.qc target/sealed
    target/sealed target/quench --no-jit tests/lua.lua
    target/sealed target/lua-test
    if target/sealed target/quench tests/lua.lua 2>/dev/null; then echo "sealed: the JIT got executable memory" >&2; exit 1; fi
fi
target/quench --no-jit tests/lua-extra.lua
target/quench tests/lua-extra.lua
target/quench aot tests/lua-extra.lua target/lua-extra
target/lua-extra
target/quench --no-jit tests/loaded.lua
target/quench tests/loaded.lua
target/quench aot tests/loaded.lua target/loaded
target/loaded
# The library, and coroutines: the .txt files are what Lua 5.4.6 printed.
for name in library threads objects rounds loops chains globals cells updates chunks rest-away reloads let-go loop-close; do
    printed=$(cat "tests/$name.txt")
    target/quench aot "tests/$name.lua" "target/$name"
    check_output "$name (no JIT)" "$printed" target/quench --no-jit "tests/$name.lua" x
    check_output "$name (default)" "$printed" target/quench "tests/$name.lua" x
    check_output "$name (aot)" "$printed" "target/$name" x
done
target/threads > target/threads.log
target/quench aot tests/ahead.lua target/ahead
target/ahead
target/quench aot tests/moved.lua target/moved
for pad in $(seq 0 40); do target/moved $pad; target/quench --no-jit tests/moved.lua $pad; done
# More than there is room for while the program is built: all of it happens at the run.
echo 'local m = {}
function m:rows() local t = {} for i = 1, 100 do t[i] = {i} end return #t end
function m:all(n) for _ = 1, n do if self:rows() ~= 100 then return "short" end end return "full" end
print(m:all(9000))' >target/roomy.lua
target/quench aot target/roomy.lua target/roomy
check_output "ahead (no room)" "full" target/roomy
# Loops are done ahead, too, but not those that need the arguments, make many objects alike or more than there is room for.
target/quench aot tests/early.lua target/early
check_output "loops ahead" "$(printf 'go\t18\t1.5\n2\t3\t3\t25\t8\t8\n17000\t9\t325\nnil\nq\t55\t3')" target/early q
echo 'local a, b = 7, arg[1]; local function f() return a, b end; print(f())' >target/capture.lua
target/quench aot target/capture.lua target/capture
check_output "capture (x)" "7	x" target/capture x
check_output "capture (y)" "7	y" target/capture y
# An object that nobody else gets lives in registers: here a function and what it changes. For six hours nothing did, and all outputs were right.
echo 'local size = collectgarbage
local function each(l, f) for i = 1, #l do f(l[i]) end end
local function sum(l) local s = 0 each(l, function(x) s = s + x end) return s end
local l = {#arg, 2, 3} local before = size("count") local s = sum(l) + sum(l) + sum(l) print(s, size("count") - before < 0.1)' >target/alone.lua
target/quench aot target/alone.lua target/alone
check_output "objects in registers" "15	true" target/alone
# A word of memory that goes round has a kind that holds before the first round too.
echo 'local function f(t, n) local c = 0 for i = 1, n do if t.a == 7 then c = c + 1 end t.a = i t.b = i * 1.5 end return c end
for j = 1, 6 do local t = {a = nil} t.a = nil print(f(t, j * 7)) end' >target/goes-round.lua
target/quench aot target/goes-round.lua target/goes-round
check_output "goes round" "0
1
1
1
1
1" target/goes-round
# K-VALS observation sees a cell at entry, but recursion can overwrite it before the caller reads it.
# Keep the sum load live after each nested call, even when it held an integer at entry.
echo 'local sum, calls = 0, 0
local function f(a, b) calls = calls + 1 if calls > 12000 then return 1 end local x = f(a, b - 1) sum = (sum + (tonumber(x) or 1)) % 100003 return a end
for r = 1, 10 do calls = 0 f(4, 2.5) end print(sum)' >target/deep.lua
check_output "deep (default)" 79958 sh -c 'ulimit -t 1; exec target/quench target/deep.lua'
# A deep stack is read by every collection, so there must be fewer of them: this took more than a minute, and takes 0.2 seconds.
echo 'local function f(a, b) local a = b if type(a) == "number" and a > 0 then s = s + f(a - 1, a) end return 1 end print(pcall(f, 1, 2.5))' >target/endless.lua
check_output "endless (default)" "false	stack overflow" sh -c 'ulimit -t 2; exec target/quench target/endless.lua'
target/quench aot tests/late.lua target/late
target/late
# Even a nearly empty heap must fit a single request larger than the initial budget.
awk 'BEGIN { printf "print(#(\""; for (i=0;i<70000;i++) printf "x"; print "\" .. arg[1]))" }' >target/large-string.lua
target/quench aot target/large-string.lua target/large-string
check_output "large string (aot)" 70002 target/large-string ab
# A descriptor read only from a syscall argument row is live on every iteration.
printf '%s\n' 'assert(io.write("a", "b", "c"))' >target/write-args.lua
check_output "write args (no jit)" abc target/quench --no-jit target/write-args.lua </dev/null
check_output "write args (default)" abc target/quench target/write-args.lua </dev/null
target/quench aot target/write-args.lua target/write-args
check_output "write args (aot)" abc target/write-args </dev/null
target/quench --no-jit tests/queue-roots.lua 400
target/quench tests/queue-roots.lua 400
target/quench aot tests/queue-roots.lua target/queue-roots
target/queue-roots 400
# Alternate growing and dropping lists, then force a copy with four survivors.
echo 'local n, keep = tonumber(arg[1]), {}
for j = 1, 12 do
  local t = {}
  for i = 1, n // j do t[i] = i + j end
  keep[j % 4] = t
  if j == 6 then collectgarbage() end
end
collectgarbage()
for j = 9, 12 do
  local t = keep[j % 4]
  assert(#t == n // j and t[1] == 1 + j and t[#t] == #t + j)
end' >target/growing-lists.lua
target/quench aot target/growing-lists.lua target/growing-lists
target/growing-lists 262144
# An interrupted append can require a replacement larger than all survivors.
echo 'local a, b = {}, {}
for i = 1, tonumber(arg[1]) do
  a[i] = i * 2
  if i % 512 == 0 then b[i // 512] = {i} end
end
print(#a, #b, a[#a], b[#b][1])' >target/interleaved.lua
target/quench aot target/interleaved.lua target/interleaved
check_output "growth after slide" "524288	1024	1048576	524288" target/interleaved 524288
# A join can bring more moves than the printer can prove in one branch.
awk 'BEGIN {
    printf "local x=tonumber(arg[1]) local a0"
    for (i=1;i<180;i++) printf ",a%d",i
    for (b=0;b<2;b++) {
        print b ? " else" : " if x>0 then"
        for (i=0;i<180;i++) printf "a%d=x%s%d\n",i,b?"-":"+",i
    }
    printf "end print(a0"
    for (i=1;i<180;i++) printf "+a%d",i
    print ")"
}' >target/join.lua
target/quench aot target/join.lua target/join
check_output "join (then)" 16290 target/join 1
check_output "join (else)" -16110 target/join 0
# The index survives both early exit and normal completion.
target/quench aot benches/primitives/orbit.lua target/orbit
check_output "orbit (early exit)" 2 target/orbit 1
check_output "orbit (mixed exits)" 242915 target/orbit 10000
# One function can hold more different values than there were places for them.
awk 'BEGIN { print "local t={}"; for (i=1;i<=8000;i++) printf "t[%d]=\"abc%d\"\n", i, i; print "print(#t, t[8000])" }' >target/many.lua
target/quench aot target/many.lua target/many
check_output "many (aot)" "8000	abc8000" target/many
# A function too long for one walk is made in parts, in both languages: locals, loops, `break`, closures and `return` go from part to part.
awk 'BEGIN { print "local t,n={},#arg\nlocal function f(a)\n local x,g=a,function(y) n=n+y return n end\n for k=1,4 do"
    for (i=0;i<300;i++) printf " x=(x*3+k+%d)%%1009 t[x%%7]=(t[k] or 0)+x if x==%d then break end if x==%d then goto on end if x==%d then return g(x) end\n", i, i, i+50, i+99
    print " ::on:: end return x+g(1),#t end\nfor i=1,40 do print(f(i)) end" }' >target/parts.lua
awk 'BEGIN { print "var t=[],n=scriptArgs.length-1; function f(a) { var x=a, g=function(y) { n+=y; return n }; for (var k=1; k<5; k++) {"
    for (i=0;i<300;i++) printf " x=(x*3+k+%d)%%1009; t[x%%7]=(t[k]||0)+x; if (x==%d) break; if (x==%d) continue; if (x==%d) return g(x);\n", i, i, i+50, i+99
    print "} return x+g(1)+t.length }\nfor (var i=1; i<41; i++) console.log(f(i))" }' >target/parts.js
for parts in target/parts.lua target/parts.js; do
    target/quench aot "$parts" target/parts
    result=$(target/quench --no-jit "$parts")
    check_output "$parts (default)" "$result" target/quench "$parts"
    check_output "$parts (aot)" "$result" target/parts
done
# A finished program keeps what it can ask for, also by a name that it makes: of the library, and of what loads texts.
finds() {
    echo "$2" > target/$1.lua
    target/quench aot target/$1.lua target/$1
    check_output "$1 (aot)" "$3" "target/$1"
    check_output "$1 (default)" "$3" target/quench "target/$1.lua"
}
# A list captured by the entry closure must survive repeated collections.
finds saved-list 'local function f(...)
  collectgarbage()
  collectgarbage()
  print(...)
end
f(1,2,3,4,5,6,7,8)' "$(printf '1\t2\t3\t4\t5\t6\t7\t8')"
# Fixed fields share a value only when all receivers agree.
finds fixed-fields 'local function read(t) return t.x, t.y end
local function make(v) return {x=140737488355327, y=-140737488355328, v=v} end
local a,b=make(1),{x=140737488355327, y=0}
local x,y=read(a)
assert(x==140737488355327 and y==-140737488355328 and a.v==1)
b.x=x
print((read(b)), b.y)' "$(printf '140737488355327\t0')"
# A two-element list stays in its owner. The third element forces a split.
system_build target/quench --costs target/embedded-aot.trace aot tests/embedded.lua target/embedded
python3 "$budgets" --gaps target/embedded.qc --costs target/embedded-aot.trace >target/embedded.cost
check_output "embedded (aot)" 10 target/embedded
check_output "embedded (default)" 10 target/quench tests/embedded.lua
check_output "embedded (no-jit)" 10 target/quench --no-jit tests/embedded.lua
finds argv 'local path = arg[0]
arg.extra = 42
collectgarbage()
assert(type(path) == "string" and path == arg[0] and #arg == 0)
print(arg.extra)' 42
echo 'local function pass(...) return ... end
arg[1] = "changed"
collectgarbage()
print(select("#", ...), pass(...))' >target/dots.lua
target/quench aot target/dots.lua target/dots
check_output "chunk args (aot)" "2	one	two" target/dots one two
check_output "chunk args (default)" "2	one	two" target/quench target/dots.lua one two
check_output "chunk args (no JIT)" "2	one	two" target/quench --no-jit target/dots.lua one two
finds unwind 'local t = setmetatable({}, {__close=function(_, e) print(e) end})
pcall(function() for i in function() return 1 end, nil, nil, t do error("closed", 0) end end)' closed
finds text 'local s = string.format("%%:%s%c%40s!", "abc", 0, "z") assert(s == "%:abc\0" .. string.format("%40s", "z") .. "!") print(#s, s:sub(-2))' "47	z!"
finds names 'local function pick(t, k) return t[k] end print(_G["ty" .. "pe"](1), pick(math, "ma" .. "x")(3, 4), pick("", "lo" .. "wer")("A"))' "number	4	a"
finds loads 'print(_G["lo" .. "ad"]("return string.for" .. "mat(\"%d %s\", math.ma" .. "x(3, 4), ...)")("a"))' "4 a"
# A finished program plans the steps of what it loads, wherever the rows lie in their page: each operation still says how many operands it has.
finds planned 'local bad = 0
for i = 1, 100 do
  local f = load("local d = debug return function(a, b) return (a or 1) + (b or 2) end")()
  if not pcall(f, 10, nil) then bad = bad + 1 end
end
print(bad)' 0
# A function passed to the runtime can add a name after its reader
# has already seen the metatable fallback. Later writes widen the value.
finds late-field 'local t = setmetatable({}, {__index={item=3}})
local function read(o) return o.item end
local function put(o,v) o.item=v end
print(read(t))
assert(pcall(put,t,9))
print(read(t))
assert(pcall(put,t,{n=17}))
collectgarbage()
print(read(t).n)' '3
9
17'
finds detached 'local rows, n = {}, tonumber(arg[1]) or 5
for i = 1, 32 do
  local t = {}
  for j = 1, n do t[j] = {string.rep("x", 4096+i)} end
  for j = 1, n do t[j] = false end
  rows[i] = t
end
collectgarbage()
print(collectgarbage("count") < 128 and #rows == 32 and #rows[1] == n)' true
# One site ends in immediates. The same key at another can hold a moving object.
finds scan-tail 'local n = tonumber(arg[1]) or 500
local rows = {}
for i=1,n do
  local a = {flag=true, rank=17}
  local b = {flag=true, rank=17}
  if i % 2 == 0 then b.rank = {v=i} end
  rows[i] = {a=a,b=b}
end
collectgarbage()
collectgarbage()
for i=1,n do
  local a,b = rows[i].a,rows[i].b
  assert(a.flag and a.rank == 17)
  if i % 2 == 0 then assert(b.rank.v == i) else assert(b.rank == 17) end
end
print(n)' 500
finds late-meta 'local proto={v=4}
local function make(i)
  local t={n=i}
  t.n=t.n+1
  if i%2==0 then setmetatable(t,{__index=proto}) end
  return t
end
local a,b=make(10),make(11)
collectgarbage()
print(a.n+b.n+a.v+(b.v or 0))
setmetatable(a,nil)
collectgarbage()
print(a.v or 0)' '27
0'
finds changing-meta 'local A,B={v=3},{v=7}
local function wrap(x) local o={x={z=x}} return setmetatable(o,{__index=A}) end
local function rewrap(x) local o=wrap(x) return setmetatable(o,{__index=B}) end
local function run(n)
  local s=0
  for i=1,n do
    local a,b=wrap(i),rewrap(i)
    if i%20==0 then collectgarbage() end
    s=s+a.x.z+a.v+b.v
  end
  return s
end
print(run(tonumber(arg[1]) or 300))' 48150
finds redirected-list 'local t=setmetatable({}, {__newindex=function(a,k,v) rawset(a,k,{v}) end})
for i=1,257 do t[i]=i end print(t[257][1],#t,rawlen(t))' "257	257	257"
finds redirect 'local function put(t,v) t.x=v return t.x end local d = {} local p = setmetatable({}, {__newindex=d}) for i=1,3 do print(put({x=1},i),put(p,i),d.x) end' "$(printf '1\tnil\t1\n2\tnil\t2\n3\tnil\t3')"
finds lifetimes "local n=0 for i=1,3 do if i>1 then $(seq -s " " -f 'local v%g=1' 80) n=n+v1+v80 end end print(n)" 4
finds opened 'local C = {} C.__index = C local k = 0
local function get() return #arg end
local function run(a, b, ...) k = k + 1 function C:get() return self.v + k end local o = setmetatable({v = get() + a}, C) if o:get() == 9 then return "early", b end print(o:get(), b, ...) return k, b end
function main(...) local function more(x) return function() return x + #arg end end print(run(1, 2, 3)) print((run(7))) print(more(5)(), select("#", ...)) if k > 1 then return end print("never") end
main(arg[1], nil) print(k, main == nil)' "$(printf '2\t2\t3\n1\t2\nearly\n5\t2\n2\tfalse')"
finds wide "local function f(a) return {$(seq -s ', ' -f 'w%g = a' 200)} end local n = 0 for i = 1, 9 do local o = f(i) o.w7 = o.w7 + o.w200 n = n + o.w7 end print(n)" 90
) & jobs="$jobs $!"
bench/awfy/bundle > /dev/null
cd target/awfy
mkdir -p ../aot
program() {
    f=$1.lua expected=$(cat "$1.expected")
    ../jones "$f" budget >"../$1.bodies"
    python3 "$budgets" --gaps "../$1-projection.qc" "$1" <"../$1.bodies" >"../$1.cost"
    rm -f "../aot/$1"
    system_build ../quench --costs "../$1-aot.trace" aot "$f" "../aot/$1"
    # Machine code runs the full size: small ones compile too little while running, and one NBody step hides the rounding of contracted operations.
    check_output "$1 (aot)" "$expected" "../aot/$1" 2 $count
    check_output "$1 (default)" "$expected" ../quench --costs "../$1-default.trace" "$f" 2 $count
    check_output "$1 (--no-jit)" "$expected" ../quench --costs "../$1-cold.trace" --no-jit "$f" 2 $size
    test ! -s "../$1-cold.trace"
    python3 "$budgets" --gaps "../$1-phases.qc" --costs "../$1-aot.trace" "../$1-default.trace" >>"../$1.cost"
}
# The programs run side by side: two small rounds each, so that one that misses its arguments, and runs one, fails.
while read -r p title count modules; do
    short_run "$p"
    program "$p" &
    jobs="$jobs $!"
done < ../../bench/awfy/programs.txt
# A strided fill can have seven stores left after the last group of eight.
sed 's/5000/4097/g;s/== 669/== 564/' sieve.lua > ../remainder.lua
../quench aot ../remainder.lua ../remainder
check_output 'strided fill remainder' 'Sieve ok 1' ../remainder 1 1
# Prepare the timed images with the other builds. Measure only after
# all jobs finish, keeping compiler traffic out of the speed checks.
build_timed() {
    (echo 'for i = 1, 3 do local x = i end print(1) local t0 = os.clock() local function main(...)'; cat "$1.lua"; echo 'end main(...) print(os.clock())') > "$1-timed.lua"
    ../quench aot "$1-timed.lua" "../aot/$1-timed"
}
for p in cd richards; do
    build_timed "$p" &
    jobs="$jobs $!"
done
# Native counters on Apple silicon, Callgrind on Linux x86-64.
if [ "$host" = linux ] || [ "$host" = mac ]; then
    (cd ../..
     set --
     if [ "$host" = mac ]; then
         python3 "$budgets" --gaps target/ops-build.qc --build target/quench aot benches/primitives/ops.lua target/ops
         set -- --mac --aot target/ops
     fi
     python3 bench/operations.py target/quench "$@" --gaps target/operations.qc >target/operations.cost) &
    jobs="$jobs $!"
fi
# A fact that mix only believes gives another answer in one mode.
(cd ../.. && python3 tests/answers.py >target/answers.cost) & jobs="$jobs $!"
# No goal that was met may be lost: memory, startup and counted work of all 22 programs in all modes.
# No algorithm of the benchmarks may take more instructions than it did, nor print anything else.
if [ "$host" = linux ]; then
    (cd ../.. && python3 benches/work.py >target/work.cost) & jobs="$jobs $!"
    (cd ../.. && python3 benches/kept.py --built 0 >target/kept.cost) & jobs="$jobs $!"
fi
status=0
for job in $jobs; do wait "$job" || status=1; done
[ "$status" = 0 ] || exit 1
[ "$host" != linux ] || (cd ../.. && python3 benches/kept.py --built 1 >>target/kept.cost)
(cd ../.. && python3 "$budgets" --gaps target/system-phases.qc --costs target/qx.trace target/lua.trace >target/system.cost)
(cd ../.. && python3 "$budgets" --gaps target/images.qc --binary target/aot/*)
# A finished program holds only what it reaches: neither the parser nor mix.
# A finished program knows what its objects hold: closing one runtime function whose result says that made CD 3 times slower and Richards 12 times.
# The loop and the print in front must not end what is done ahead, nor that all stands in a function: that made Richards 40 times slower.
# Both take less than a 15th of what the interpreter does: counted on Linux, where other work on the machine doesn't change it, else the quickest of five runs.
cost() {
    if [ "$host" = linux ]; then
        # Where the stack lies decides if Valgrind lets a program begin at all (bench/callgrind.py): one that has not printed its 1 tries the next place.
        for place in 0 512 1024 1536 2048 2560 3072 3584 4096; do
            counted=$(START=$(printf "%${place}s") valgrind --main-stacksize=200000000 --tool=callgrind --callgrind-out-file=/dev/null "$@" 2>&1) || :
            ! printf '%s\n' "$counted" | grep -qx 1 || break
        done
        printf '%s\n' "$counted" | awk '/refs/ { gsub(",", "", $NF); print $NF }'
    else
        "$@" | tail -1
    fi
}
knows() {
    (cost ../quench --no-jit "$1-timed.lua" 1 "$2"; for run in 1 ${3:-}; do cost "../aot/$1-timed" 1 "$2"; done) |
        awk -v name="$1" 'NR == 1 { steps = $1 } NR == 2 || (NR > 2 && $1 < best) { best = $1 } END { if (NR < 2 || best * 15 > steps) { print name " (aot): only " steps / best " times as fast as the interpreter"; exit 1 } }' >&2
}
if [ "$host" = linux ]; then
    knows cd 20 & one=$!
    knows richards 2
    wait "$one"
else
    knows cd 100 "2 3 4 5"
    knows richards 12 "2 3 4 5"
fi
[ "$host" = mac ] || [ "$(wc -c < ../aot/sieve)" -lt 120000 ] || { echo "sieve (aot): too large" >&2; exit 1; }
for cost in ../operations.cost ../work.cost ../kept.cost; do [ ! -f $cost ] || cat $cost; done
echo "qx $(wc -c < ../qx | tr -d " ") bytes, quench $(wc -c < ../quench | tr -d " ") bytes, 14 AWFY programs passed in all 3 modes"
