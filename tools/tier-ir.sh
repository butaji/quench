#!/bin/sh
# Richards Ir per run for each tier, side by side (projection law: every tier <= no-jit).
# Usage: tools/tier-ir.sh QUENCH_BINARY [rn.js] [modes...]
# Ir/run = (Ir at 6 runs - Ir at 2 runs) / 4, callgrind, fixed work.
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
for m in $MODES; do
  flag="--$m"; [ "$m" = default ] && flag=""
  for n in 2 6; do
    XDG_CACHE_HOME=$W/xdg-$m-$n setarch -R valgrind --tool=callgrind --dump-instr=no --smc-check=all --callgrind-out-file=$W/$m$n.out "$Q" $flag "$JS" $n > $W/$m$n.stdout 2> $W/$m$n.err &
  done
done
wait
nj=0
for m in $MODES; do
  a=$(grep -o 'Collected : [0-9]*' $W/${m}2.err | grep -o '[0-9]*$'); b=$(grep -o 'Collected : [0-9]*' $W/${m}6.err | grep -o '[0-9]*$')
  per=$(( (b - a) / 4 )); [ "$m" = no-jit ] && nj=$per
  verdict=""; [ "$nj" -gt 0 ] && [ "$m" != no-jit ] && { [ "$per" -le "$nj" ] && verdict=pass || verdict="FAIL (+$(( per - nj )))"; }
  printf '%-8s %12d  %s  out=%s\n' "$m" "$per" "$verdict" "$(tail -1 $W/${m}6.stdout)"
done
echo "profiles: $W"
