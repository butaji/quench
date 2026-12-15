#!/bin/bash
# Per-primitive cost across engines: Quench modes and C under callgrind (Ir), and every engine
# (Quench modes, C, Node, Bun) under a wall-clock/peak-RSS run.
# Usage: run.sh QUENCH_BINARY [fixture...]     (fixture = name without .js; default: all of ALL)
# Table 1, Ir per op: (Ir(N=6) - Ir(N=2)) / 4 / OPS_PER_ITER, callgrind as tools/tier-ir.sh.
#   p0_hello has OPS_PER_ITER=0: its cell is total Ir at N=2 (startup) instead.
#   FAIL: a compiled mode (b-jit, u-jit, default) has more Ir per op than no-jit.
# Table 2: wall seconds and peak RSS at N=6, best of WALL_RUNS sequential runs per engine (a startup fixture: best of START_RUNS, in ms,
#   Quench warm as shipped). Node/Bun are skipped when absent.
#   Bun: BUN_JSC_useJIT=0 for the no-JIT column. Node: --jitless for the no-JIT column.
# Checksum: every engine's last stdout line at N=6 must equal the C twin's (CHK-MISMATCH otherwise).
# Env: JOBS=2 (max parallel runs; the machine is shared with a build). wall/RSS come from a C launcher (ru_maxrss of the child, KB).
set -u
DIR=$(cd "$(dirname "$0")" && pwd)
[ $# -ge 1 ] || { echo "usage: $0 QUENCH_BINARY [fixture...]" >&2; exit 2; }
Q=$(readlink -f "$1"); shift
[ -x "$Q" ] || { echo "not executable: $Q" >&2; exit 2; }
ALL="p0_hello p1_int_loop p2_struct_fields p3_mono_call p4_poly_dispatch p5_fixed_array p6_harness_io p7_ordered_collection p8_proto_chain_call p9_int32_am3 p10_bignum_shift p11_float_vector p12_small_object_alloc p13_cons_list p14_closure_call p15_string_build p16_regexp_exec p17_splay_tree p18_f64_stencil p19_field_across_join p20_receiver_across_call p21_receiver_across_dispatch p22_tail_call p23_nullable_key_compare p24_forin_extend p25_growing_store p26_cons_mixed_kinds p27_number_text p28_escaped_lifetime p29_payload_leaves p30_plan_execute p50_nullable_union_null p51_inherited_override p52_closure_or_undefined p53_union_field_nullable p54_union_field_absent p55_ctor_site_kinds p56_closure_window_locals p57_loose_nullish_identity p58_arguments_length p59_static_capture_copy p60_arguments_kind_groups p61_static_trip_unroll p62_union_table_throw_arm p63_once_global_const p64_arguments_past_params p65_nullable_walk"
FIX=${*:-$ALL}
TIERS=$(QUENCH=$Q python3 "$DIR/../../tools/lib/tiers.py" names); CG="$DIR/../../tools/lib/callgrind.py"
ENG="C $TIERS aot"
command -v node >/dev/null && ENG="$ENG node-jitless node"
command -v bun >/dev/null && ENG="$ENG bun-nojit bun"
W=$(mktemp -d)
export XDG_CACHE_HOME=$(mktemp -d) QUENCH_STARTUP_SNAPSHOT=off
# Runs use a copy of the binary in the work directory, so the startup image beside it is this run's own: an image
# another binary left beside the original passed for this one's, and its cold start was counted (`warm_start`).
mkdir -p "$W/bin" && cp "$Q" "$W/bin/quench" && QR="$W/bin/quench"
export W Q QR DIR PIDNS
# Wall and peak RSS come from a tiny C launcher (fork, exec, wait4): a child forked from Python would carry
# Python's ~13 MB high-water mark across execve as the floor of every engine's peak (see tools/bench-board.py).
cat > "$W/rss-run.c" <<'C'
#include <stdio.h>
#include <time.h>
#include <unistd.h>
#include <sys/wait.h>
#include <sys/resource.h>
int main(int argc, char **argv) {
    struct timespec a, b; clock_gettime(CLOCK_MONOTONIC, &a);
    pid_t pid = fork();
    if (pid == 0) { execvp(argv[2], argv + 2); _exit(127); }
    int status; struct rusage usage; wait4(pid, &status, 0, &usage);
    clock_gettime(CLOCK_MONOTONIC, &b);
    FILE *f = fopen(argv[1], "w");
    fprintf(f, "%.6f %ld\n", (b.tv_sec - a.tv_sec) + (b.tv_nsec - a.tv_nsec) / 1e9, usage.ru_maxrss); fclose(f);
    return WIFEXITED(status) ? WEXITSTATUS(status) : 128 + WTERMSIG(status);
}
C
cc -O2 -o "$W/rss-run" "$W/rss-run.c" || exit 2
unset BUN_OPTIONS NODE_OPTIONS QUENCH_TRACE
for f in $FIX; do
  [ -f "$DIR/$f.js" ] && [ -f "$DIR/$f.c" ] || { echo "no fixture $f" >&2; exit 2; }
  # Build time is an AOT bar: `quench compile` vs `cc -O2` on the twin (wall, warm toolchains on both sides: the
  # symbol-keeping image, profiled for the Jones residue check, is built first and warms the runtime library).
  QUENCH_KEEP_SYMBOLS=1 XDG_CACHE_HOME="$(mktemp -d)" "$Q" compile "$DIR/$f.js" -o "$W/$f.aotsym" > "$W/$f.aot.log" 2>&1 || echo "aot (symbols) compile refused or failed: $f (see $W/$f.aot.log)" >&2
  "$W/rss-run" "$W/$f.cbuild" cc -O2 -fno-tree-vectorize -fno-unroll-loops -o "$W/$f.cbin" "$DIR/$f.c" -lm || exit 2
  "$W/rss-run" "$W/$f.aotbuild" env XDG_CACHE_HOME="$(mktemp -d)" "$Q" compile "$DIR/$f.js" -o "$W/$f.aot" >> "$W/$f.aot.log" 2>&1
  [ -x "$W/$f.aot" ] || echo "aot compile refused or failed: $f (see $W/$f.aot.log)" >&2
done

ops_of() { grep -o 'OPS_PER_ITER=[0-9]*' "$DIR/$1.js" | head -1 | cut -d= -f2; }

# Profiles run in a fixed environment: a start reads it, so the shell's would move the counts from one run to the next.
fixed_env() { env -i PATH=/usr/bin:/bin HOME="$HOME" QUENCH_STARTUP_SNAPSHOT="$QUENCH_STARTUP_SNAPSHOT" "$@"; }
# And in their own process-ID space where one can be made: glibc names each thread's stack mapping with its thread ID
# (allocatestack.c name_stack_maps), so the digits of the IDs the system hands out moved a start by ~11 Ir each.
PIDNS=; unshare --pid --fork true 2> /dev/null && PIDNS="unshare --pid --fork"
# The startup image a profile maps is its own command's (keyed by command line and environment): settle it first.
# A build can take minutes beside the other jobs; a profile that stops waiting counts a cold start, so it says so.
settle_images() {
  local _; for _ in $(seq 1 600); do ls "$W/bin/.quench-startup"/*/*.lock > /dev/null 2>&1 || return; sleep 1; done
  echo "startup image still building after 600 s; this profile counts a cold start" >&2
}
job() { # fixture engine N kind(cg|time)
  local f=$1 e=$2 n=$3 k=$4 out="$W/$1.$2.$3.$4" cmd envs=()
  case $e in
    C) cmd=("$W/$f.cbin" "$n") ;;
    aot) if [ "$k" = cg ]; then cmd=("$W/$f.aotsym" "$n"); else cmd=("$W/$f.aot" "$n"); fi ;;
    node-jitless) cmd=(node --jitless "$DIR/$f.js" "$n") ;;
    node) cmd=(node "$DIR/$f.js" "$n") ;;
    bun-nojit) cmd=(env BUN_JSC_useJIT=0 bun "$DIR/$f.js" "$n") ;;
    bun) cmd=(bun "$DIR/$f.js" "$n") ;;
    # Each callgrind run gets its own empty cache, so no run reuses what a concurrent one wrote (exact Ir is the gate).
    # Timed runs measure as shipped: the mode's own compile cache per fixture, which the first run fills and later
    # runs reuse (best of WALL_RUNS is a warm run, as a repeated `quench script.js` is). A startup fixture
    # (OPS_PER_ITER=0) also has the startup image beside the binary, warmed before the jobs (`warm_start`).
    no-jit|b-jit|u-jit|default) local flag=(); [ "$e" = default ] || flag=("--$e"); cmd=("$QR" "${flag[@]}" "$DIR/$f.js" "$n")
       if [ "$(ops_of "$f")" = 0 ]; then envs=(XDG_CACHE_HOME="$W/xdg-$e");
       elif [ "$k" = cg ]; then envs=(XDG_CACHE_HOME="$(mktemp -d)"); else envs=(XDG_CACHE_HOME="$W/xdg-$e-$f"); fi ;;
    *) echo "job: unknown engine $e" >&2; return 2 ;;
  esac
  if [ "$k" = cg ]; then
    # Exact counts: synchronous codegen and no ASLR (see tools/tier-ir.sh); the timed runs stay as shipped. A
    # startup fixture runs no compiled code, and its start under a development switch maps no startup image.
    local dev=(QUENCH_DEV=sync-compile); [ "$(ops_of "$f")" = 0 ] && dev=()
    local profile=(fixed_env "${envs[@]}" "${dev[@]}" $PIDNS setarch -R valgrind)
    [ "$(ops_of "$f")" = 0 ] && for _ in 1 2; do
      "${profile[@]}" --tool=callgrind --callgrind-out-file=/dev/null "${cmd[@]}" > /dev/null 2>&1; settle_images; done
    "${profile[@]}" --tool=callgrind --dump-instr=no --smc-check=all --callgrind-out-file="$out.cg" \
      "${cmd[@]}" > "$out.stdout" 2> "$out.err"
  else
    env "${envs[@]}" "$W/rss-run" "$out.rss" "${cmd[@]}" > "$out.stdout" 2> "$out.err"
  fi
}
export -f job ops_of fixed_env settle_images

# A startup fixture's Quench runs start as shipped: each mode's compile cache warm and the startup image built
# beside the binary by the first eligible run of each (host/startup_image.rs), which this waits for (bounded).
warm_start() { # fixture
  local e flag
  for e in $TIERS; do
    flag=(); [ "$e" = default ] || flag=("--$e")
    # An image is per command line and environment: these are the timed runs' (N=6, as shipped); a profile settles its own.
    for _ in 1 2; do env XDG_CACHE_HOME="$W/xdg-$e" "$QR" "${flag[@]}" "$DIR/$1.js" 6 > /dev/null 2>&1; done
  done
  # Every image the runs scheduled: a builder holds its image's lock until the image is written.
  local images="$W/bin/.quench-startup"
  for _ in $(seq 1 60); do
    ls "$images"/*/*.qsi > /dev/null 2>&1 && ! ls "$images"/*/*.lock > /dev/null 2>&1 && break; sleep 1
  done
}
# Timed runs each engine makes of a fixture: its wall and peak RSS are the best of them. They run one at a
# time after the parallel jobs, engines interleaved, so no run shares the machine with a profile and a noisy
# stretch hits every engine alike. A startup fixture's wall is a few milliseconds, so it takes more runs.
START_RUNS=20
WALL_RUNS=5
runs_of() { [ "$(ops_of "$1")" = 0 ] && echo $START_RUNS || echo $WALL_RUNS; }
JOBLIST=$W/jobs
STARTLIST=$W/start-jobs
: > "$JOBLIST"; : > "$STARTLIST"
for f in $FIX; do
  [ "$(ops_of $f)" = 0 ] && warm_start "$f"
  for e in $ENG; do
    if [ "$(ops_of $f)" = 0 ]; then echo "$f $e 2 cg" >> "$JOBLIST"
    else for n in 2 6; do echo "$f $e $n cg" >> "$JOBLIST"; done; fi
  done
  # Startup: the fixture at N=0 (no work), C and AOT, best of 5 runs each.
  for r in 1 2 3 4 5; do echo "$f C 0 time$r" >> "$JOBLIST"; echo "$f aot 0 time$r" >> "$JOBLIST"; done
done
xargs -a "$JOBLIST" -P "${JOBS:-2}" -n 4 bash -c 'job "$@"' _
for f in $FIX; do
  for r in $(seq 1 "$(runs_of "$f")"); do for e in $ENG; do echo "$f $e 6 time$r" >> "$STARTLIST"; done; done
done
xargs -a "$STARTLIST" -P 1 -n 4 bash -c 'job "$@"' _
# A fixture's row: the best wall of its runs, with that run's output and the lowest peak RSS.
for f in $FIX; do
  for e in $ENG; do
    cat "$W/$f.$e.6".time[0-9]*.rss 2>/dev/null | sort -n | awk 'NR == 1 { w = $1 } NR == 1 || $2 < r { r = $2 } END { if (NR) printf "%.6f %d\n", w, r }' > "$W/$f.$e.6.time.rss"
    [ -s "$W/$f.$e.6.time.rss" ] || rm -f "$W/$f.$e.6.time.rss"
    cp "$W/$f.$e.6.time1.stdout" "$W/$f.$e.6.time.stdout" 2>/dev/null
  done
done

ir() { # fixture engine -> Ir per op, or startup Ir for OPS_PER_ITER=0
  local f=$1 e=$2 ops a b
  ops=$(ops_of "$f")
  a=$(python3 "$CG" total "$W/$f.$e.2.cg.err" 2>/dev/null)
  if [ "$ops" = 0 ]; then echo "${a:-ERR}"; return; fi
  b=$(python3 "$CG" total "$W/$f.$e.6.cg.err" 2>/dev/null)
  [ -n "$a" ] && [ -n "$b" ] || { echo ERR; return; }
  awk -v a="$a" -v b="$b" -v o="$ops" 'BEGIN { printf "%.2f", (b - a) / 4 / o }'
}
wr() { # fixture engine -> "wall/RSS" at N=6
  local r
  r=$(cat "$W/$1.$2.6.time.rss" 2>/dev/null) || { echo n/a; return; }
  # A startup fixture's wall is a few milliseconds: shown in them.
  if [ "$(ops_of "$1")" = 0 ]; then awk -v r="$r" 'BEGIN { split(r, x, " "); printf "%.2fms/%.1fM", x[1] * 1000, x[2] / 1024 }'
  else awk -v r="$r" 'BEGIN { split(r, x, " "); printf "%.2fs/%dM", x[1], x[2] / 1024 }'; fi
}
fail=0
echo "== Table 1: Ir per op (Quench modes and C; p0 shows startup Ir at N=2)"
printf '%-18s %10s %10s %10s %10s %10s %10s  %s\n' fixture no-jit b-jit u-jit default aot C notes
for f in $FIX; do
  declare -A v=()
  for e in C $TIERS aot; do v[$e]=$(ir "$f" "$e"); done
  notes=""
  # Tier order (user rule): no-jit > b-jit > u-jit, default <= the best of them, in Ir per op.
  if [ "$(ops_of "$f")" != 0 ] && [ "${v[b-jit]}" != ERR ] && [ "${v[u-jit]}" != ERR ] && [ "${v[default]}" != ERR ]; then
    awk -v b="${v[b-jit]}" -v u="${v[u-jit]}" 'BEGIN { exit !(u > b) }' && { notes="$notes ORDER(u-jit>b-jit)"; fail=1; }
    awk -v d="${v[default]}" -v b="${v[b-jit]}" -v u="${v[u-jit]}" -v n="${v[no-jit]}" 'BEGIN { m = b < u ? b : u; if (n < m) m = n; exit !(d > m) }' && { notes="$notes ORDER(default>best)"; fail=1; }
  fi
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
  # A startup fixture compares whole-run Ir at N=2 (`ir` gives that for it), from its one profiled run.
  local f=$1 n=6 aotir cir res
  [ "$(ops_of "$f")" = 0 ] && n=2
  aotir=$(ir "$f" aot); cir=$(ir "$f" C)
  res=$(callgrind_annotate --threshold=100 --inclusive=no "$W/$f.aot.$n.cg.cg" 2>/dev/null | grep -E '^ *[0-9,]+ ' | grep -E "$RESIDUE" | awk '{gsub(",","",$1); s+=$1} END {print s+0}')
  if [ "$aotir" = ERR ] || [ "$cir" = ERR ]; then echo "J n/a residue ${res}"; return; fi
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
