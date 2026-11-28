#!/bin/sh
# Richards Ir per run for each tier, side by side (projection law: every tier <= no-jit).
# Usage: tools/tier-ir.sh QUENCH_BINARY [rn.js] [modes...]
# Ir/run = (Ir at 6 runs - Ir at 2 runs) / 4, callgrind, fixed work.
set -e
Q=$1; JS=${2:-/tmp/claude-0/s1/rn.js}; shift 2 2>/dev/null || shift $#
MODES=${*:-no-jit default b-jit u-jit}
W=$(mktemp -d)
export XDG_CACHE_HOME=$W/xdg QUENCH_STARTUP_SNAPSHOT=off
for m in $MODES; do
  flag="--$m"; [ "$m" = default ] && flag=""
  for n in 2 6; do
    valgrind --tool=callgrind --dump-instr=no --smc-check=all --callgrind-out-file=$W/$m$n.out "$Q" $flag "$JS" $n > $W/$m$n.stdout 2> $W/$m$n.err &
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
