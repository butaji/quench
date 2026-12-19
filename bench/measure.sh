#!/bin/bash
# Measures quench-exp against lua5.4 and luajit -joff (interpreter only) on the three goal axes:
#   startup: whole-process instructions (callgrind Ir) of the empty program
#   memory:  peak RSS (KB) of the empty program and of each benchmark's small run
#   perf:    per-iteration Ir of each AWFY benchmark: (Ir(iterations=3) - Ir(iterations=1)) / 2
# Usage: bench/measure.sh [benchmark ...]   (default: every bench/awfy/*.lua)
set -u
here=$(cd "$(dirname "$0")" && pwd)
source "$here/lib.sh"
bench_build --bin quench-exp --bin peak-rss || exit 2
qx=${QX:-$(bench_bin quench-exp)}
peak_rss=$(bench_bin peak-rss)
awfy=$here/awfy
empty=$(mktemp --suffix=.lua); trap 'rm -f "$empty"' EXIT
declare -A engines=([quench-exp]="$qx" [lua5.4]="lua5.4" [luajit-joff]="luajit -joff")
order=(quench-exp lua5.4 luajit-joff)

ir() { valgrind --tool=callgrind --callgrind-out-file=/dev/null "$@" 2>&1 >/dev/null | grep -oP 'Collected : \K[0-9]+'; }
rss() { "$peak_rss" "$@" 2>/dev/null; }

printf '%-12s %14s %14s %14s\n' axis "${order[@]}"
row() { local label=$1; shift; printf '%-12s' "$label"; for e in "${order[@]}"; do printf ' %14s' "$("$@" "$e")"; done; echo; }
startup() { ir ${engines[$1]} "$empty"; }
memory() { rss ${engines[$1]} "$empty"; }
row startup-Ir startup
row empty-rss memory

per_iter() {
  local e=$1 f=$awfy/$bench.lua
  local one three
  one=$(ir ${engines[$e]} "$f" 1 1 1) three=$(ir ${engines[$e]} "$f" 3 1 1)
  [[ -n $one && -n $three ]] && echo $(( (three - one) / 2 )) || echo FAIL
}
bench_rss() { rss ${engines[$1]} "$awfy/$bench.lua" 1 1 1; }
names=("$@"); [[ ${#names[@]} -eq 0 ]] && names=($(ls "$awfy" | sed -n 's/\.lua$//p'))
for bench in "${names[@]}"; do
  row "$bench" per_iter
  row "  rss" bench_rss
done
