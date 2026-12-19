#!/bin/bash
# Per-operation cost of each primitive in bench/prims/: Ir per loop iteration,
# (Ir(N2) - Ir(N1)) / (N2 - N1), minus the empty loop's, for quench-exp, lua5.4 and luajit -joff.
# The target column is half the better of the two Luas (the performance goal is 2x).
# Usage: bench/prims.sh [primitive ...]   (default: every bench/prims/*.lua)
set -u
here=$(cd "$(dirname "$0")" && pwd)
source "$here/lib.sh"
if [[ -z ${QX:-} ]]; then bench_build --bin quench-exp || exit 2; fi
qx=${QX:-$(bench_bin quench-exp)}
N1=${N1:-1000}
N2=${N2:-21000}
ir() { valgrind --tool=callgrind --callgrind-out-file=/dev/null "$@" 2>&1 >/dev/null | grep -oP 'Collected : \K[0-9]+'; }
per_iter() { # engine... file -> Ir per iteration, or "-" when it does not run
  local a b
  a=$(ir "$@" "$N1") b=$(ir "$@" "$N2")
  if [[ -n $a && -n $b ]]; then echo "scale=1; ($b - $a) / ($N2 - $N1)" | bc; else echo -; fi
}
names=("$@"); [[ ${#names[@]} -eq 0 ]] && names=($(ls "$here/prims" | sed -n 's/\.lua$//p'))
declare -A base
for e in qx lua jit; do
  case $e in qx) cmd=("$qx");; lua) cmd=(lua5.4);; jit) cmd=(luajit -joff);; esac
  base[$e]=$(per_iter "${cmd[@]}" "$here/prims/loop.lua")
done
printf '%-14s %10s %10s %10s %10s %8s\n' primitive quench-exp lua5.4 luajit-joff target 'x best'
net() { [[ $1 == - || $2 == - ]] && echo - || echo "scale=1; $1 - $2" | bc; }
for n in "${names[@]}"; do
  f=$here/prims/$n.lua
  q=$(per_iter "$qx" "$f"); l=$(per_iter lua5.4 "$f"); j=$(per_iter luajit -joff "$f")
  [[ $n != loop ]] && { q=$(net "$q" "${base[qx]}"); l=$(net "$l" "${base[lua]}"); j=$(net "$j" "${base[jit]}"); }
  best=$(echo "if ($l < $j) $l else $j" | bc)
  target=$(echo "scale=1; $best / 2" | bc)
  ratio=$([[ $q == - ]] && echo - || echo "scale=2; $q / $best" | bc)
  printf '%-14s %10s %10s %10s %10s %8s\n' "$n" "$q" "$l" "$j" "$target" "$ratio"
done
