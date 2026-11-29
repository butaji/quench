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
ENG="C no-jit b-jit u-jit default aot"
command -v node >/dev/null && ENG="$ENG node-jitless node"
command -v bun >/dev/null && ENG="$ENG bun-nojit bun"
W=$(mktemp -d)
export XDG_CACHE_HOME=$(mktemp -d) QUENCH_STARTUP_SNAPSHOT=off
export W Q DIR
export TIMER='import subprocess,sys,resource,time; o=sys.argv[1]; t=time.time(); subprocess.run(sys.argv[2:]); w=time.time()-t; open(o,"w").write("%.3f %d\n" % (w, resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss))'
for f in $FIX; do
  [ -f "$DIR/$f.js" ] && [ -f "$DIR/$f.c" ] || { echo "no fixture $f" >&2; exit 2; }
  # Build time is an AOT bar: `quench compile` vs `cc -O2` on the twin (wall, warm toolchains on both sides: the
  # symbol-keeping image, profiled for the Jones residue check, is built first and warms the runtime library).
  QUENCH_KEEP_SYMBOLS=1 XDG_CACHE_HOME="$(mktemp -d)" "$Q" compile "$DIR/$f.js" -o "$W/$f.aotsym" > "$W/$f.aot.log" 2>&1 || echo "aot (symbols) compile failed: $f (see $W/$f.aot.log)" >&2
  python3 -c "$TIMER" "$W/$f.cbuild" cc -O2 -fno-tree-vectorize -fno-unroll-loops -o "$W/$f.cbin" "$DIR/$f.c" -lm || exit 2
  python3 -c "$TIMER" "$W/$f.aotbuild" env XDG_CACHE_HOME="$(mktemp -d)" "$Q" compile "$DIR/$f.js" -o "$W/$f.aot" >> "$W/$f.aot.log" 2>&1
  [ -x "$W/$f.aot" ] || echo "aot compile failed: $f (see $W/$f.aot.log)" >&2
done

ops_of() { grep -o 'OPS_PER_ITER=[0-9]*' "$DIR/$1.js" | head -1 | cut -d= -f2; }

job() { # fixture engine N kind(cg|time)
  local f=$1 e=$2 n=$3 k=$4 out="$W/$1.$2.$3.$4" cmd
  case $e in
    C) cmd=("$W/$f.cbin" "$n") ;;
    aot) if [ "$k" = cg ]; then cmd=("$W/$f.aotsym" "$n"); else cmd=("$W/$f.aot" "$n"); fi ;;
    node-jitless) cmd=(node --jitless "$DIR/$f.js" "$n") ;;
    node) cmd=(node "$DIR/$f.js" "$n") ;;
    bun-nojit) cmd=(env BUN_JSC_useJIT=0 bun "$DIR/$f.js" "$n") ;;
    bun) cmd=(bun "$DIR/$f.js" "$n") ;;
    # Each Quench run gets its own empty cache, so no run reuses what a concurrent one wrote (exact Ir is the gate).
    *) local flag=(); [ "$e" = default ] || flag=("--$e"); cmd=(env XDG_CACHE_HOME="$(mktemp -d)" "$Q" "${flag[@]}" "$DIR/$f.js" "$n") ;;
  esac
  if [ "$k" = cg ]; then
    # Exact counts: synchronous codegen and no ASLR (see tools/tier-ir.sh); the timed runs stay as shipped.
    QUENCH_DEV=sync-compile setarch -R valgrind --tool=callgrind --dump-instr=no --smc-check=all --callgrind-out-file="$out.cg" \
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
  # Startup: the fixture at N=0 (no work), C and AOT, best of 5 runs each.
  for r in 1 2 3 4 5; do echo "$f C 0 time$r" >> "$JOBLIST"; echo "$f aot 0 time$r" >> "$JOBLIST"; done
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
printf '%-18s %10s %10s %10s %10s %10s %10s  %s\n' fixture no-jit b-jit u-jit default aot C notes
for f in $FIX; do
  declare -A v=()
  for e in C no-jit b-jit u-jit default aot; do v[$e]=$(ir "$f" "$e"); done
  notes=""
  for m in b-jit u-jit default; do
    [ "$(ops_of "$f")" = 0 ] && break   # startup cell: differences are noise, not a verdict
    if [ "${v[$m]}" != ERR ] && [ "${v[no-jit]}" != ERR ] &&
       awk -v x="${v[$m]}" -v y="${v[no-jit]}" 'BEGIN { exit !(x > y) }'; then
      notes="$notes FAIL($m>no-jit)"; fail=1
    fi
  done
  printf '%-18s %10s %10s %10s %10s %10s %10s  %s\n' "$f" "${v[no-jit]}" "${v[b-jit]}" "${v[u-jit]}" "${v[default]}" "${v[aot]}" "${v[C]}" "${notes# }"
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
# Table 3: the goal's verdict rows, per primitive (the same conditions as the whole bench; a primitive is solved
# only when all three pass). Score = 1/wall at N=6.
#   no-jit  vs best of node --jitless / bun JIT-off: score >= 1.5x and peak RSS <= 0.5x
#   default vs best of node / bun (JIT on):          score >= 1.5x and peak RSS <= 0.5x
#   aot     vs the C -O2 twin: parity on all four (score >= 1.0x, peak RSS, startup at N=0 and binary size and build time (quench compile vs cc -O2) each <= 1.0x)
#           and 100% Jones-optimal (AOT Ir/op <= C Ir/op, zero Ir in interpreter/dispatch/JIT runtime functions)
echo "== Table 3: goal verdicts (score ratio = rival wall / Quench wall; RSS ratio = Quench / rival)"
printf '%-18s %-34s %-34s %s\n' fixture "no-jit vs node/bun no-JIT" "default vs node/bun JIT" "aot vs C: score/RSS | startup | size | build | Jones"
verdict() { # fixture quench-engine rival... -> "score x / rss x PASS|FAIL"
  local f=$1 q=$2; shift 2
  local qr best="" e r
  qr=$(cat "$W/$f.$q.6.time.rss" 2>/dev/null) || { echo n/a; return; }
  for e in "$@"; do r=$(cat "$W/$f.$e.6.time.rss" 2>/dev/null) || continue
    best=$(awk -v b="$best" -v r="$r" 'BEGIN { split(r, x, " "); if (b == "") { print r; exit } split(b, y, " "); print (x[1] < y[1] ? r : b) }'); done
  [ -n "$best" ] || { echo "no rival"; return; }
  awk -v q="$qr" -v b="$best" -v s="$SCORE_MIN" -v m="$RSS_MAX" 'BEGIN { split(q, x, " "); split(b, y, " ");
    sc = y[1] / (x[1] > 0 ? x[1] : 0.001); rs = x[2] / y[2];
    printf "%.2fx / %.2fx %s", sc, rs, (sc >= s && rs <= m) ? "PASS" : "FAIL" }'
}
startup() { # fixture engine -> best wall (ms) of the N=0 runs
  cat "$W/$1.$2.0".time*.rss 2>/dev/null | awk 'NR == 1 || $1 < m { m = $1 } END { if (NR) printf "%.1f", m * 1000; else print "n/a" }'
}
# Jones optimality: the AOT image does no work the C twin does not. 100% when its Ir per op is at most C's and no
# instruction ran in interpreter, dispatch or JIT runtime code (the residue: functions of the engine's dynamic tiers).
RESIDUE='dispatch_fast|interpret|lane_|bjit|base_region|osr_|stencil|run_nested|enter_published|bytecode|callgrind_dummy_never'
jones() { # fixture -> "J% residue Ir"
  local f=$1 ops aotir cir res
  ops=$(ops_of "$f"); aotir=$(ir "$f" aot); cir=$(ir "$f" C)
  res=$(callgrind_annotate --threshold=100 --inclusive=no "$W/$f.aot.6.cg.cg" 2>/dev/null | grep -E '^ *[0-9,]+ ' | grep -E "$RESIDUE" | awk '{gsub(",","",$1); s+=$1} END {print s+0}')
  if [ "$ops" = 0 ] || [ "$aotir" = ERR ] || [ "$cir" = ERR ]; then echo "J n/a residue ${res}"; return; fi
  awk -v a="$aotir" -v c="$cir" -v r="$res" 'BEGIN { j = (a > 0 ? c / a * 100 : 0); if (j > 100) j = 100;
    printf "J %.0f%% residue %d %s", j, r, (j >= 100 && r == 0) ? "PASS" : "FAIL" }'
}
for f in $FIX; do
  a=$(SCORE_MIN=1.5 RSS_MAX=0.5 verdict "$f" no-jit node-jitless bun-nojit)
  b=$(SCORE_MIN=1.5 RSS_MAX=0.5 verdict "$f" default node bun)
  # AOT parity with C on all four bars: score, peak RSS, startup, binary size (each <= 1.0x C), and Jones at 100%.
  c=$(SCORE_MIN=1.0 RSS_MAX=1.0 verdict "$f" aot C)
  sa=$(startup "$f" aot); sc=$(startup "$f" C)
  st=$(awk -v a="$sa" -v c="$sc" 'BEGIN { if (a == "n/a" || c == "n/a") { print "start n/a FAIL"; exit } r = a / (c > 0 ? c : 0.1); printf "start %.1fx %s", r, r <= 1.0 ? "PASS" : "FAIL" }')
  sz=$( [ -f "$W/$f.aot" ] && awk -v a="$(stat -c %s "$W/$f.aot")" -v c="$(stat -c %s "$W/$f.cbin")" 'BEGIN { r = a / c; printf "size %.1fx %s", r, r <= 1.0 ? "PASS" : "FAIL" }' || echo "size n/a FAIL")
  j=$(jones "$f")
  bt=$(awk -v a="$(cut -d' ' -f1 "$W/$f.aotbuild" 2>/dev/null)" -v c="$(cut -d' ' -f1 "$W/$f.cbuild" 2>/dev/null)" 'BEGIN { if (a == "" || c == "") { print "build n/a FAIL"; exit } r = a / (c > 0 ? c : 0.001); printf "build %.1fx %s", r, r <= 1.0 ? "PASS" : "FAIL" }')
  printf '%-18s %-34s %-34s %s | %s | %s | %s | %s\n' "$f" "$a" "$b" "$c" "$st" "$sz" "$bt" "$j"
  case "$a$b$c$st$sz$bt$j" in *FAIL*|*n/a*) fail=1 ;; esac
done
echo
echo "Engines run: $ENG (node/bun omitted if not installed). Ir per op uses OPS_PER_ITER. profiles: $W"
exit $fail
