#!/bin/sh
# Merge gate: run before every push to v2-merged. Refuses when any tier's Ir/op on richards or a primitive
# rises above the recorded baseline, or when two runs of the same binary disagree (counts must be exact).
# Also enforces the tier order (no-jit > b-jit > u-jit, default <= best) as a shrink-only count of violations.
# Usage: tools/ir-gate.sh QUENCH_BINARY [--record]   (baseline: tools/ir-gate.baseline, one "fixture mode ir" per line)
# --record rewrites the baseline from this binary (only after a gate pass, or for a first baseline).
# IR_GATE_AGAINST=FILE compares against FILE (a parent's measurement, tools/diff-gate.sh) instead of the baseline;
# IR_GATE_SAVE=FILE keeps this run's measurement there.
set -e
Q=$1; MODE=$2; ROOT=$(cd "$(dirname "$0")/.." && pwd); BASE=${IR_GATE_AGAINST:-$ROOT/tools/ir-gate.baseline}
# Canonical inputs only (2026-12-01, a census run without the V8 sources recorded checks 142 instead of ~12,000):
# the binary is an experiment-profile build (target/experiment/quench from `cargo quench`), and the V8 v7 sources the
# Jones/checks census reads are present. Either missing makes the measurement incomparable, so refuse.
case "$Q" in */experiment/quench) ;; *) echo "NOT CANONICAL: $Q is not <target>/experiment/quench (build with cargo quench)"; exit 7;; esac
for b in base richards deltablue crypto raytrace earley-boyer regexp splay navier-stokes; do
  [ -s "$ROOT/quench-bench/js-engine-benchmark/v8-v7/$b.js" ] || { echo "MISSING V8 SOURCE v8-v7/$b.js: git submodule update --init quench-bench/js-engine-benchmark"; exit 6; }; done
# A tree with merge-conflict markers never reaches v2-merged (19b61ba did, 2026-12-05): refuse any tracked file
# holding a conflict marker line, and any uncommitted merge.
if git -C "$ROOT" grep -nE '^(<<<<<<<|>>>>>>>)( |$)|^=======$' -- . ':!vendor' ':!quench-bench/js-engine-benchmark' >&2; then
  echo "CONFLICT MARKERS in tracked files (above): resolve them before pushing"; exit 8; fi
if [ -n "$(git -C "$ROOT" diff --name-only --diff-filter=U)" ]; then echo "UNMERGED PATHS: finish the merge first"; exit 8; fi
P=$ROOT/quench-bench/primitives; RN=${RN_JS:-$P/../richards-ir.js}
FIXTURES="richards:$RN p3_mono_call:$P/p3_mono_call.js p4_poly_dispatch:$P/p4_poly_dispatch.js p5_fixed_array:$P/p5_fixed_array.js p1_int_loop:$P/p1_int_loop.js p2_struct_fields:$P/p2_struct_fields.js"
OUT=$(mktemp)
# The V8 v7 benches join the fixtures (tier order per bench, user rule 2026-12-13 "by design it must be
# no-jit < b-jit < u-jit < aot"): each runs every benchmark of its suite 5 times per unit of the run count.
VF=$(mktemp -d); V8_FIXTURES=""
for b in richards deltablue crypto raytrace earley-boyer regexp splay navier-stokes; do
  { cat "$ROOT/quench-bench/js-engine-benchmark/v8-v7/base.js" "$ROOT/quench-bench/js-engine-benchmark/v8-v7/$b.js"
    echo 'var n = 5 * +process.argv[process.argv.length - 1]; BenchmarkSuite.suites.forEach(function (s) { s.benchmarks.forEach(function (b) { b.Setup(); for (var i = 0; i < n; i++) b.run(); b.TearDown(); }); });'; } > "$VF/$b.js"
  V8_FIXTURES="$V8_FIXTURES v8-$b:$VF/$b.js"
done
# The primitives whose AOT build is a residual image also measure it (mode aot), so the residual compiler's code is
# gated like every tier's. A fixture outside AOT_FIXTURES would be refused by the residual compiler (a pure residual image only).
AOT_FIXTURES=" p1_int_loop p2_struct_fields p3_mono_call p4_poly_dispatch "
measure() { # name js -> lines "name mode ir" (and "name mode:miss count", mispredicted branches per run)
  modes="no-jit default b-jit u-jit"; case $AOT_FIXTURES in *" $1 "*) modes="$modes aot";; esac
  "$ROOT/tools/tier-ir.sh" "$Q" "$2" $modes 2>/dev/null | awk -v n="$1" '$1!="profiles:"{print n, $1, $2}'
}
for f in $FIXTURES $V8_FIXTURES; do
  name=${f%%:*}; js=${f#*:}
  a=$(measure "$name" "$js"); b=$(measure "$name" "$js")
  # tolerance: 0.01% of each mode's own count (allocator/page noise); anything above is non-determinism
  # (a miss count, which is small, also takes 1% + 1000 of slack)
  [ "$a" = "$b" ] || { d=$(printf '%s\n%s\n' "$a" "$b" | awk '{k=$1" "$2; if (k in v) {x=$3-v[k]; if (x<0) x=-x; t=($2 ~ /:miss$/) ? v[k]/100+1000 : v[k]/10000; if (x > t) print k" "x} else v[k]=$3}');
    [ -z "$d" ] || { echo "VARIANCE $name: runs differ: $d"; echo "$a"; echo "$b"; exit 3; } }
  echo "$a" >> "$OUT"
done
# The census is fixed work, so it repeats exactly: each V8 benchmark runs 100 times (RunSuites would loop for 1000 ms of
# wall clock, so the compiled set followed host speed), compiles synchronously, with ASLR off and a fresh cache per run.
# Jones census (user rule 2026-11-29): no residual row may compute what the static input determines. Each compiled
# u-jit region and body reports its Static-only rows and static-trip loops (QUENCH_TRACE=jones, static_loops::static_rows);
# the total over the fixtures and the V8 v7 benches is shrink-only, recorded as the baseline's "jones total N" line.
V8=$ROOT/quench-bench/js-engine-benchmark/v8-v7; JW=$(mktemp -d)
jones() { { for f in $FIXTURES; do echo "${f#*:}"; done; for b in richards deltablue crypto raytrace earley-boyer regexp splay navier-stokes; do
    { cat "$V8/base.js" "$V8/$b.js"; echo 'BenchmarkSuite.suites.forEach(function (s) { s.benchmarks.forEach(function (b) { b.Setup(); for (var i = 0; i < 100; i++) b.run(); b.TearDown(); }); });'; } > "$JW/$b.js"
    echo "$JW/$b.js"; done; } | while read -r js; do for m in --u-jit ""; do
    QUENCH_STARTUP_SNAPSHOT=off QUENCH_DEV=sync-compile QUENCH_TRACE=jones XDG_CACHE_HOME="$JW/xdg-$(basename "$js")$m" setarch -R "$Q" $m "$js" 2 2>&1 | awk -v js="$(basename "$js") ${m:-default}" '/^QUENCH_JONES/ && !seen[$0]++ {
      split($0, a, "static_rows="); split(a[2], b, " "); split($0, c, "static_trips="); split(c[2], d, " "); n = b[1] + d[1]; if (n) print "JONES " js ": " $0; t += n }
      /^QUENCH_CHECKS/ && !seen[$0]++ { split($0, k, "checks="); split(k[2], v, " "); h += v[1] }
      /^QUENCH_BJIT_EXITS/ { key = $2 " " $3 " " $4; split($0, k, "exits="); split(k[2], v, " "); split($0, r, "rows="); split(r[2], w, " "); ex[key] = v[1]; ro[key] = w[1]; xs = 1 }
      END {print "jones " t+0; print "checks " h+0; if (xs) { for (code in ex) { x += ex[code]; y += ro[code] } print "bjit-exits " x+0 " " y+0 } }'; done; done | awk '/^JONES/ {print; next} $1=="jones" {t += $2} $1=="checks" {h += $2} $1=="bjit-exits" {x += $2; y += $3; xs = 1}
      END {print "jones total " t+0; print "checks total " h+0; if (xs) { print "bjit-exits installed " x+0 " of " y+0 " rows"; print "bjit-exits per-kilo-row " (y ? int(x * 1000 / y) : 0) } }'; }
# Second purity certificate (QUENCH_CHECKS, compiled/checks_certificate.rs): the run-time checks the compiled code keeps, target 0.
# Reported next to the Jones total; shrink-only once the baseline records it.
# Third census (QUENCH_BJIT_EXITS, checks_certificate::b_jit_exits): the exit edges of the b-jit's stitched rows,
# the guards its code still keeps. Only installed code counts: a recompile reports the same key (function, kind,
# first PC), and the last report of each key stands. The ratchet is exits per thousand compiled rows, so compiling
# more code does not raise it and a guard kept per row does; shrink-only once the baseline records it. A binary without the channel (one
# built before it) records no line, so its measurement leaves the census unrecorded rather than 0.
jones | tee "$OUT.jones"; for w in jones checks; do n=$(awk -v w="$w" '$1==w && $2=="total" {print $3}' "$OUT.jones"); [ -z "$n" ] || echo "$w total $n" >> "$OUT"; done
n=$(awk '$1=="bjit-exits" && $2=="per-kilo-row" {print $3}' "$OUT.jones"); [ -z "$n" ] || echo "bjit-exits per-kilo-row $n" >> "$OUT"
# --record only lowers (rule R-e, 2026-11-30): a line above the baseline, beyond the same slack the gate allows, is
# refused, a mismeasured old number included; that gap is closed in code, never by a higher baseline.
[ -z "$IR_GATE_SAVE" ] || cp "$OUT" "$IR_GATE_SAVE"
if [ "$MODE" = --record ] && [ -f "$BASE" ]; then
  raised=$(awk 'NR==FNR {old[$1" "$2]=$NF; next} {k=$1" "$2; if (k in old) { s=($2 ~ /:miss$/) ? old[k]/100+1000 : old[k]/10000; if ($NF > old[k]+s) print "RAISE " k " " old[k] " -> " $NF } }' "$BASE" "$OUT")
  [ -z "$raised" ] || { echo "$raised"; echo "REFUSED: --record never raises a baseline line"; exit 4; }
fi
if [ "$MODE" = --record ] || [ ! -f "$BASE" ]; then cp "$OUT" "$BASE"; echo "baseline recorded: $BASE"; cat "$BASE"; exit 0; fi
jnow=$(awk '/^jones total/ {print $3}' "$OUT"); jwas=$(awk '/^jones total/ {print $3}' "$BASE")
if [ -n "$jwas" ] && [ "$jnow" -gt "$jwas" ]; then echo "JONES RATCHET: $jnow Static-only residual rows > baseline $jwas"; fail_jones=1; else echo "jones ratchet ok: $jnow <= ${jwas:-unrecorded}"; fi
cnow=$(awk '/^checks total/ {print $3}' "$OUT"); cwas=$(awk '/^checks total/ {print $3}' "$BASE")
if [ -n "$cwas" ] && [ "$cnow" -gt "$cwas" ]; then echo "CHECKS RATCHET: $cnow hot-path checks > baseline $cwas"; fail_jones=1; else echo "checks ratchet ok: $cnow <= ${cwas:-unrecorded}"; fi
xnow=$(awk '/^bjit-exits per-kilo-row/ {print $3}' "$OUT"); xwas=$(awk '/^bjit-exits per-kilo-row/ {print $3}' "$BASE")
if [ -n "$xwas" ] && [ -z "$xnow" ]; then echo "BJIT-EXITS RATCHET: the binary reports no b-jit exits channel (baseline $xwas per 1000 rows)"; fail_jones=1; elif [ -n "$xwas" ] && [ "$xnow" -gt "$xwas" ]; then echo "BJIT-EXITS RATCHET: $xnow b-jit row exits per 1000 compiled rows > baseline $xwas"; fail_jones=1; else echo "bjit-exits ratchet ok: $xnow per 1000 rows <= ${xwas:-unrecorded}"; fi
fail=${fail_jones:-0}
# Tier order (user rule): interpreter > b-jit > u-jit > aot in Ir, and default <= the best of them, per fixture. Each broken
# link is an ORDER line; their count may only shrink against the baseline's (a ratchet until every link holds).
order() { awk '$1!="jones" && $1!="checks" && $1!="bjit-exits" {v[$1" "$2]=$3; f[$1]=1} END {n=0; for (x in f) { nj=v[x" no-jit"]; b=v[x" b-jit"]; u=v[x" u-jit"]; d=v[x" default"];
  best=(b<u?b:u); if (nj<best) best=nj;
  if (b>nj) {print "ORDER " x ": b-jit " b " > no-jit " nj; n++} if (u>b) {print "ORDER " x ": u-jit " u " > b-jit " b; n++}
  if (d>best) {print "ORDER " x ": default " d " > best " best; n++}
  a=v[x" aot"]; if (a != "" && a>u) {print "ORDER " x ": aot " a " > u-jit " u; n++} } print "order-violations " n}' "$1"; }
order "$OUT" | tee "$OUT.order"
now=$(awk '/^order-violations/ {print $2}' "$OUT.order"); was=$(order "$BASE" | awk '/^order-violations/ {print $2}')
if [ "$now" -gt "$was" ]; then echo "ORDER RATCHET: $now tier-order violations > baseline $was"; fail=1; else echo "order ratchet ok: $now <= $was"; fi
grep -v '^jones total\|^checks total\|^bjit-exits per-kilo-row' "$OUT" > "$OUT.ir"
while read -r name mode ir; do
  old=$(awk -v n="$name" -v m="$mode" '$1==n && $2==m {print $3}' "$BASE")
  [ -n "$old" ] || { echo "new  $name $mode $ir"; continue; }
  # A rise beyond 0.01% fails the gate; a miss count's beyond 1% + 1000 (a lost select costs ~1 per op).
  # The interpreter's and the stencils' miss counts follow code layout (callgrind's predictor is indexed by address),
  # so they are reported, not gated; the code a compiled tier emits (u-jit, default, aot) is gated.
  # Richards runs much of its code in the interpreter in every mode, so its miss counts are reported too.
  case $mode in no-jit:miss|b-jit:miss) echo "info $name $mode $old -> $ir"; continue;; esac
  case $name:$mode in richards:*:miss) echo "info $name $mode $old -> $ir"; continue;; esac
  slack=$(( old / 10000 )); case $mode in *:miss) slack=$(( old / 100 + 1000 ));; esac
  if [ "$ir" -gt $(( old + slack )) ]; then echo "RISE $name $mode $old -> $ir (+$(( ir - old )))"; fail=1; else echo "ok   $name $mode $old -> $ir"; fi
done < "$OUT.ir"
# Every merge also runs the residual fixtures (implicit null check, method redefinition).
sh "$ROOT/tools/residual-fixtures.sh" "$Q" || fail=1
python3 "$ROOT/tools/aot-pure.py" "$Q" || fail=1
exit $fail
