#!/bin/bash
# Per-operation Ir of the hand-assembled primitives (examples/prims.rs), as bench/prims.sh measures
# the Lua ones: (Ir(N2) - Ir(N1)) / (N2 - N1), minus the empty loop's.
set -u
here=$(cd "$(dirname "$0")" && pwd)
source "$here/lib.sh"
bench_build --example prims || exit 2
px=$(bench_example prims)
N1=${N1:-1000}
N2=${N2:-21000}
ir() { valgrind --tool=callgrind --callgrind-out-file=/dev/null "$px" "$@" 2>&1 >/dev/null | grep -oP 'Collected : \K[0-9]+'; }
per() { local a b; a=$(ir "$1" "$N1") b=$(ir "$1" "$N2"); echo "scale=1; ($b - $a) / ($N2 - $N1)" | bc; }
names=("$@"); [[ ${#names[@]} -eq 0 ]] && names=($(ls "$here/prims" | sed -n 's/\.lua$//p'))
base=$(per loop)
for n in "${names[@]}"; do
  p=$(per "$n")
  [[ $n != loop ]] && p=$(echo "scale=1; $p - $base" | bc)
  printf '%-14s %8s\n' "$n" "$p"
done
