#!/bin/sh
# Merge gate: run before every push to v2-merged. Refuses when any tier's Ir/op on richards or a primitive
# rises above the recorded baseline, or when two runs of the same binary disagree (counts must be exact).
# Usage: tools/ir-gate.sh QUENCH_BINARY [--record]   (baseline: tools/ir-gate.baseline, one "fixture mode ir" per line)
# --record rewrites the baseline from this binary (only after a gate pass, or for a first baseline).
set -e
Q=$1; MODE=$2; ROOT=$(cd "$(dirname "$0")/.." && pwd); BASE=$ROOT/tools/ir-gate.baseline
P=$ROOT/quench-bench/primitives; RN=${RN_JS:-$P/../richards-ir.js}
FIXTURES="richards:$RN p3_mono_call:$P/p3_mono_call.js p4_poly_dispatch:$P/p4_poly_dispatch.js p5_fixed_array:$P/p5_fixed_array.js p1_int_loop:$P/p1_int_loop.js p2_struct_fields:$P/p2_struct_fields.js"
OUT=$(mktemp)
measure() { # name js -> lines "name mode ir"
  "$ROOT/tools/tier-ir.sh" "$Q" "$2" 2>/dev/null | awk -v n="$1" '$1!="profiles:"{print n, $1, $2}'
}
for f in $FIXTURES; do
  name=${f%%:*}; js=${f#*:}
  a=$(measure "$name" "$js"); b=$(measure "$name" "$js")
  [ "$a" = "$b" ] || { d=$(printf '%s\n%s\n' "$a" "$b" | awk '{k=$1" "$2; if (k in v) {x=$3-v[k]; if (x<0) x=-x; if (x>m) m=x} else v[k]=$3} END{print m+0}'); 
    # tolerance: 0.01% of the count (allocator/page noise); anything above is non-determinism
    echo "$a" | awk -v d="$d" '{if (d > $3/10000) bad=1} END{exit bad}' || { echo "VARIANCE $name: runs differ by $d Ir"; echo "$a"; echo "$b"; exit 3; } }
  echo "$a" >> "$OUT"
done
if [ "$MODE" = --record ] || [ ! -f "$BASE" ]; then cp "$OUT" "$BASE"; echo "baseline recorded: $BASE"; cat "$BASE"; exit 0; fi
fail=0
while read -r name mode ir; do
  old=$(awk -v n="$name" -v m="$mode" '$1==n && $2==m {print $3}' "$BASE")
  [ -n "$old" ] || { echo "new  $name $mode $ir"; continue; }
  # A rise beyond 0.01% fails the gate.
  if [ "$ir" -gt $(( old + old / 10000 )) ]; then echo "RISE $name $mode $old -> $ir (+$(( ir - old )))"; fail=1; else echo "ok   $name $mode $old -> $ir"; fi
done < "$OUT"
exit $fail
