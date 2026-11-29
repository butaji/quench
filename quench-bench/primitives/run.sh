#!/bin/bash
# Per-primitive cost across engines: Quench modes and C under callgrind (Ir), and every engine
# (Quench modes, C, Node, Bun) under a wall-clock/peak-RSS run.
# Usage: run.sh QUENCH_BINARY [fixture...]     (fixture = name without .js; default: all seven)
# Table 1, Ir per op: (Ir(N=6) - Ir(N=2)) / 4 / OPS_PER_ITER, callgrind as tools/tier-ir.sh.
#   p0_hello has OPS_PER_ITER=0: its cell is total Ir at N=2 (startup) instead.
#   FAIL: a compiled mode (b-jit, u-jit, default) has more Ir per op than no-jit.
# Table 2: wall seconds and peak RSS at N=6, one run per engine. Node/Bun are skipped when absent.
#   Bun: BUN_JSC_useJIT=0 for the no-JIT column. Node: --jitless for the no-JIT column.
# Checksum: every engine's last stdout line at N=6 must equal the C twin's (CHK-MISMATCH otherwise).
# Env: JOBS=2 (max parallel runs; the machine is shared with a build). /usr/bin/time is absent here,
# so wall/RSS come from a small python3 wrapper (ru_maxrss of the child, KB).
set -u
DIR=$(cd "$(dirname "$0")" && pwd)
[ $# -ge 1 ] || { echo "usage: $0 QUENCH_BINARY [fixture...]" >&2; exit 2; }
Q=$(readlink -f "$1"); shift
[ -x "$Q" ] || { echo "not executable: $Q" >&2; exit 2; }
ALL="p0_hello p1_int_loop p2_struct_fields p3_mono_call p4_poly_dispatch p5_fixed_array p6_harness_io"
FIX=${*:-$ALL}
ENG="C no-jit b-jit u-jit default"
command -v node >/dev/null && ENG="$ENG node-jitless node"
command -v bun >/dev/null && ENG="$ENG bun-nojit bun"
W=$(mktemp -d)
export XDG_CACHE_HOME=$(mktemp -d) QUENCH_STARTUP_SNAPSHOT=off
export W Q DIR
export TIMER='import subprocess,sys,resource,time; o=sys.argv[1]; t=time.time(); subprocess.run(sys.argv[2:]); w=time.time()-t; open(o,"w").write("%.3f %d\n" % (w, resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss))'
for f in $FIX; do
  [ -f "$DIR/$f.js" ] && [ -f "$DIR/$f.c" ] || { echo "no fixture $f" >&2; exit 2; }
  cc -O2 -fno-tree-vectorize -fno-unroll-loops -o "$W/$f.cbin" "$DIR/$f.c" -lm || exit 2
done

ops_of() { grep -o 'OPS_PER_ITER=[0-9]*' "$DIR/$1.js" | head -1 | cut -d= -f2; }

job() { # fixture engine N kind(cg|time)
  local f=$1 e=$2 n=$3 k=$4 out="$W/$1.$2.$3.$4" cmd
  case $e in
    C) cmd=("$W/$f.cbin" "$n") ;;
    node-jitless) cmd=(node --jitless "$DIR/$f.js" "$n") ;;
    node) cmd=(node "$DIR/$f.js" "$n") ;;
    bun-nojit) cmd=(env BUN_JSC_useJIT=0 bun "$DIR/$f.js" "$n") ;;
    bun) cmd=(bun "$DIR/$f.js" "$n") ;;
    *) local flag=(); [ "$e" = default ] || flag=("--$e"); cmd=("$Q" "${flag[@]}" "$DIR/$f.js" "$n") ;;
  esac
  if [ "$k" = cg ]; then
    valgrind --tool=callgrind --dump-instr=no --smc-check=all --callgrind-out-file="$out.cg" \
      "${cmd[@]}" > "$out.stdout" 2> "$out.err"
  else
    python3 -c "$TIMER" "$out.rss" "${cmd[@]}" > "$out.stdout" 2> "$out.err"
  fi
}
export -f job

JOBLIST=$W/jobs
: > "$JOBLIST"
for f in $FIX; do
  for e in $ENG; do
    if [ "$(ops_of $f)" = 0 ]; then echo "$f $e 2 cg" >> "$JOBLIST"
    else for n in 2 6; do echo "$f $e $n cg" >> "$JOBLIST"; done; fi
    echo "$f $e 6 time" >> "$JOBLIST"
  done
done
xargs -a "$JOBLIST" -P "${JOBS:-2}" -n 4 bash -c 'job "$@"' _

ir() { # fixture engine -> Ir per op, or startup Ir for OPS_PER_ITER=0
  local f=$1 e=$2 ops a b
  ops=$(ops_of "$f")
  a=$(grep -o 'Collected : [0-9]*' "$W/$f.$e.2.cg.err" 2>/dev/null | grep -o '[0-9]*$')
  if [ "$ops" = 0 ]; then echo "${a:-ERR}"; return; fi
  b=$(grep -o 'Collected : [0-9]*' "$W/$f.$e.6.cg.err" 2>/dev/null | grep -o '[0-9]*$')
  [ -n "$a" ] && [ -n "$b" ] || { echo ERR; return; }
  awk -v a="$a" -v b="$b" -v o="$ops" 'BEGIN { printf "%.2f", (b - a) / 4 / o }'
}
wr() { # fixture engine -> "wall/RSS" at N=6
  local r
  r=$(cat "$W/$1.$2.6.time.rss" 2>/dev/null) || { echo n/a; return; }
  awk -v r="$r" 'BEGIN { split(r, x, " "); printf "%.2fs/%dM", x[1], x[2] / 1024 }'
}
fail=0
echo "== Table 1: Ir per op (Quench modes and C; p0 shows startup Ir at N=2)"
printf '%-18s %10s %10s %10s %10s %10s  %s\n' fixture no-jit b-jit u-jit default C notes
for f in $FIX; do
  declare -A v=()
  for e in C no-jit b-jit u-jit default; do v[$e]=$(ir "$f" "$e"); done
  notes=""
  for m in b-jit u-jit default; do
    [ "$(ops_of "$f")" = 0 ] && break   # startup cell: differences are noise, not a verdict
    if [ "${v[$m]}" != ERR ] && [ "${v[no-jit]}" != ERR ] &&
       awk -v x="${v[$m]}" -v y="${v[no-jit]}" 'BEGIN { exit !(x > y) }'; then
      notes="$notes FAIL($m>no-jit)"; fail=1
    fi
  done
  printf '%-18s %10s %10s %10s %10s %10s  %s\n' "$f" "${v[no-jit]}" "${v[b-jit]}" "${v[u-jit]}" "${v[default]}" "${v[C]}" "${notes# }"
  unset v
done
echo
echo "== Table 2: wall time and peak RSS at N=6 (CHK: last stdout line vs C twin)"
hdr=""; for e in $ENG; do hdr="$hdr $(printf '%14s' "$e")"; done
printf '%-18s%s  %s\n' fixture "$hdr" notes
for f in $FIX; do
  row=""; notes=""
  cref=$(tail -1 "$W/$f.C.6.time.stdout" 2>/dev/null)
  for e in $ENG; do
    row="$row $(printf '%14s' "$(wr "$f" "$e")")"
    if [ "$e" != C ] && [ -f "$W/$f.$e.6.time.stdout" ] && [ "$(tail -1 "$W/$f.$e.6.time.stdout")" != "$cref" ]; then
      notes="$notes CHK-MISMATCH($e)"
    fi
  done
  printf '%-18s%s  %s\n' "$f" "$row" "${notes# }"
done
echo
echo "Engines run: $ENG (node/bun omitted if not installed). Ir per op uses OPS_PER_ITER. profiles: $W"
exit $fail
