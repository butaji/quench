#!/bin/bash
# Calibration of the Cranelift handlers (qx run --clif) against the LLVM ones: Ir per
# iteration of each bench/prims/*.lua (loop-subtracted, as prims.sh) and AWFY benchmark (as
# measure.sh), and the ratio. Both columns run the same binary, qx run (built with `--features clif`):
# its handlers are the LLVM ones; --clif replaces them from qc/ops on disk. The slope per iteration
# cancels the dev session's fixed startup, so the product's startup is not part of the ratio.
# Usage: bench/clif-ir.sh [name ...]   (default: every prim and AWFY benchmark)
set -u
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/.." && pwd)
source "$here/lib.sh"
qx=${QX:-$(bench_bin qx)} || exit 2
N1=${N1:-1000}
N2=${N2:-21000}
export QX_OPS=${QX_OPS:-$root/qc/ops}

ir() { valgrind --tool=callgrind --callgrind-out-file=/dev/null "$@" 2>&1 >/dev/null | grep -oP 'Collected : \K[0-9]+'; }
# per_iter MODE FILE N1 N2 DIVISOR: Ir per iteration under the LLVM (llvm) or Cranelift (clif) handlers.
per_iter() {
  local mode=$1 f=$2 a=$3 b=$4 d=$5 cmd=("$qx" run)
  [[ $mode == clif ]] && cmd=("$qx" run --clif)
  local x y; x=$(ir "${cmd[@]}" "$f" $a) y=$(ir "${cmd[@]}" "$f" $b)
  [[ -n $x && -n $y ]] && echo "scale=1; ($y - $x) / $d" | bc || echo -
}
row() { # NAME FILE A B DIV BASE_LLVM BASE_CLIF
  local l c
  l=$(per_iter llvm "$2" "$3" "$4" "$5"); c=$(per_iter clif "$2" "$3" "$4" "$5")
  [[ $l != - && $c != - ]] && { l=$(echo "$l - ${6:-0}" | bc); c=$(echo "$c - ${7:-0}" | bc); }
  printf '%-18s %12s %12s %8s\n' "$1" "$l" "$c" "$([[ $l == - || $c == - || $l == 0 ]] && echo - || echo "scale=2; $c / $l" | bc)"
}
printf '%-18s %12s %12s %8s\n' benchmark llvm clif ratio
bl=$(per_iter llvm "$here/prims/loop.lua" $N1 $N2 $((N2 - N1))); bc_=$(per_iter clif "$here/prims/loop.lua" $N1 $N2 $((N2 - N1)))
names=("$@")
[[ ${#names[@]} -eq 0 ]] && names=($(ls "$here/prims" | sed -n 's/\.lua$/ /p' | sed 's/^/prims\//; s/ $//') $(ls "$here/awfy" | sed -n 's/\.lua$//p' | sed 's/^/awfy\//'))
for n in "${names[@]}"; do
  case $n in
    awfy/*) row "$n" "$here/$n.lua" "1 1 1" "3 1 1" 2 ;;
    *) n=${n#prims/}; row "$n" "$here/prims/$n.lua" $N1 $N2 $((N2 - N1)) $([[ $n != loop ]] && echo "$bl $bc_") ;;
  esac
done
