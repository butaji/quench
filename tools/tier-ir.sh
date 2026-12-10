#!/bin/sh
# Richards Ir per run for each tier, side by side (projection law: every tier <= no-jit).
# Usage: tools/tier-ir.sh QUENCH_BINARY [rn.js] [modes...]   (mode aot: the script's `quench compile` image)
# Ir/run = (Ir at 6 runs - Ir at 2 runs) / 4, callgrind, fixed work. Each mode also reports MODE:miss, its
# mispredicted branches per run (callgrind's branch simulator, Bcm + Bim): exact like Ir, and the count that
# rises when a predicated select turns back into an unpredictable branch while Ir falls (P1, 2026-11-30).
set -e
Q=$1; JS=${2:-/tmp/claude-0/s1/rn.js}; shift 2 2>/dev/null || shift $#
MODES=${*:-no-jit default b-jit u-jit}
W=$(mktemp -d)
# Each run gets its own empty cache: a shared one lets a run reuse what a concurrent run wrote, which moved
# Ir/run by up to 0.8M depending on the race (exact counts are the gate).
# Codegen runs on its own thread in a normal run, so when code is installed depends on scheduling (~0.1% drift
# in default). The measurement compiles synchronously (QUENCH_DEV=sync-compile) with ASLR off (setarch -R:
# address-keyed hashing), which pins a run to within ~100 Ir.
export QUENCH_STARTUP_SNAPSHOT=off QUENCH_DEV=sync-compile
case " $MODES " in *" aot "*) XDG_CACHE_HOME=$W/xdg-aot "$Q" compile "$JS" -o "$W/aot.image" > "$W/aot.compile" 2>&1 || true
  [ -e "$W/aot.image" ] || { echo "FAIL aot: compile refused or failed: $(head -n 1 "$W/aot.compile")"; MODES=$(echo " $MODES " | sed 's/ aot / /'); } ;; esac
for m in $MODES; do
  flag="--$m"; [ "$m" = default ] && flag=""
  run="$Q $flag $JS"; [ "$m" = aot ] && run="$W/aot.image"
  for n in 2 6; do
    XDG_CACHE_HOME=$W/xdg-$m-$n setarch -R valgrind --tool=callgrind --branch-sim=yes --dump-instr=no --smc-check=all --callgrind-out-file=$W/$m$n.out $run $n > $W/$m$n.stdout 2> $W/$m$n.err &
  done
done
wait
nj=0
for m in $MODES; do
  a=$(grep -o 'Collected : [0-9]*' $W/${m}2.err | grep -o '[0-9]*$'); b=$(grep -o 'Collected : [0-9]*' $W/${m}6.err | grep -o '[0-9]*$')
  per=$(( (b - a) / 4 )); [ "$m" = no-jit ] && nj=$per
  verdict=""; [ "$nj" -gt 0 ] && [ "$m" != no-jit ] && { [ "$per" -le "$nj" ] && verdict=pass || verdict="FAIL (+$(( per - nj )))"; }
  printf '%-8s %12d  %s  out=%s\n' "$m" "$per" "$verdict" "$(tail -1 $W/${m}6.stdout)"
  # Collected : Ir Bc Bcm Bi Bim
  ma=$(grep -o 'Collected : [0-9 ]*' $W/${m}2.err | awk '{print $5 + $7}'); mb=$(grep -o 'Collected : [0-9 ]*' $W/${m}6.err | awk '{print $5 + $7}')
  printf '%-8s %12d\n' "$m:miss" $(( (mb - ma) / 4 ))
done
echo "profiles: $W"
