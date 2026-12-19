#!/bin/sh
# Exact instruction counts (callgrind Ir) of the cost law's compiles per AWFY program: the generated
# compiler (generate + residual) against the hand-written lua.qc (Vm::call minus generate).
# Ir is deterministic, unlike wall time, so the numbers are exact and comparable across runs.
# Usage: bench/lua-compile-ir.sh [stem ...]   (default: every bench/awfy/*.lua)
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
QX=$ROOT/target/x86_64-unknown-linux-musl/release-thin/qx
FN1='ql::qc::mix::project::generate'
FN2='ql::qc::boot::residual'
FN3='<ql::vm::Vm>::call'

if [ "${1:-}" = --job ]; then
  # --job STEM K: one callgrind run collecting only function K (1..3); writes its raw Ir to $T/r.STEM.K.
  stem=$2
  k=$3
  case $k in
    1) fn=$FN1 ;;
    2) fn=$FN2 ;;
    3) fn=$FN3 ;;
  esac
  cd /tmp
  QL_AWFY=$stem valgrind --tool=callgrind --callgrind-out-file="$T/cg.$stem.$k" \
    --toggle-collect="$fn" "$QX" law cost/generated_lua_compiler_is_cheapest \
    >"$T/log.$stem.$k" 2>&1 || true
  refs=$(awk '/refs:/ { gsub(",", "", $NF); print $NF }' "$T/log.$stem.$k")
  rm -f "$T/cg.$stem.$k"
  if [ -n "$refs" ]; then
    echo "$refs" >"$T/r.$stem.$k"
  fi
  exit 0
fi

if [ ! -x "$QX" ]; then
  echo "error: $QX missing; run: cargo build --profile release-thin --bin qx" >&2
  exit 1
fi

SELF=$(cd "$(dirname "$0")" && pwd)/$(basename "$0")
T=$(mktemp -d /tmp/lua-compile-ir.XXXXXX)
export T QX
trap 'rm -rf "$T"' EXIT

if [ $# -gt 0 ]; then
  stems=$*
else
  stems=$(for f in "$ROOT"/bench/awfy/*.lua; do b=${f##*/}; printf '%s ' "${b%.lua}"; done)
fi
for s in $stems; do
  [ -f "$ROOT/bench/awfy/$s.lua" ] || { echo "error: no bench/awfy/$s.lua" >&2; exit 1; }
done

J=$(nproc 2>/dev/null || echo 1)
for s in $stems; do
  for k in 1 2 3; do echo "$s $k"; done
done | xargs -P "$J" -L 1 sh "$SELF" --job

printf '%-14s %14s %14s %16s %14s %7s\n' program generate residual generated_total hand ratio
worst=0
worst_name=-
for s in $stems; do
  for k in 1 2 3; do
    [ -s "$T/r.$s.$k" ] || { echo "error: no Ir for $s (function $k), log: $T/log.$s.$k" >&2; exit 1; }
  done
  g=$(cat "$T/r.$s.1")
  r=$(cat "$T/r.$s.2")
  c=$(cat "$T/r.$s.3")
  row=$(awk -v g="$g" -v r="$r" -v c="$c" -v s="$s" 'BEGIN {
    gen = int(g / 3); res = int(r / 3); tot = gen + res; hand = int((c - g) / 3)
    printf "%-14s %14d %14d %16d %14d %7.2f", s, gen, res, tot, hand, (hand > 0 ? tot / hand : 0)
  }')
  echo "$row"
  ratio=$(echo "$row" | awk '{ print $NF }')
  if awk -v a="$worst" -v b="$ratio" 'BEGIN { exit !(b + 0 > a + 0) }'; then
    worst=$ratio
    worst_name=$s
  fi
done
echo "worst ratio: $worst ($worst_name)"
