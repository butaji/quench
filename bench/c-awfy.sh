#!/bin/bash
# The AOT column's bar: the AWFY C++ analogues (bench/c-awfy, from the AWFY project's C++ port),
# built with g++ -O2 and run with the same inner iterations as each bench/awfy/*.lua default.
# Prints wall seconds (best of 3) and peak RSS (KB). Usage: bench/c-awfy.sh [Bench ...]
set -u
here=$(cd "$(dirname "$0")" && pwd)
bin=${CAWFY:-/tmp/c-awfy}
src=$here/c-awfy
[[ $bin -nt $src/harness.cpp ]] || g++ -O2 -std=c++17 -I"$src" "$src"/harness.cpp "$src"/deltablue.cpp "$src"/richards.cpp "$src"/memory/*.cpp -o "$bin" || exit 2
rss=$here/../target/x86_64-unknown-linux-musl/release/peak-rss
# Class name : Lua file (inner iterations come from the Lua file's default).
pairs=(Bounce:bounce CD:cd DeltaBlue:deltablue Havlak:havlak Json:json List:list Mandelbrot:mandelbrot
       NBody:nbody Permute:permute Queens:queens Richards:richards Sieve:sieve Storage:storage Towers:towers)
printf '%-11s %7s %9s %8s\n' bench inner seconds rss_kb
for p in "${pairs[@]}"; do
  cls=${p%%:*} lua=${p##*:}
  [[ $# -gt 0 && ! " $* " =~ " $cls " ]] && continue
  inner=$(grep -oP 'local inner = tonumber\(arg and arg\[2\]\) or \K[0-9]+' "$here/awfy/$lua.lua")
  best=999
  for _ in 1 2 3; do
    s=$(date +%s.%N); "$bin" "$cls" 1 "$inner" >/dev/null 2>&1 || best=FAIL
    [[ $best == FAIL ]] && break
    t=$(echo "$(date +%s.%N) - $s" | bc); best=$(echo "if ($t < $best) $t else $best" | bc)
  done
  kb=$([[ -x $rss ]] && "$rss" "$bin" "$cls" 1 "$inner" 2>/dev/null | tail -1)
  printf '%-11s %7s %9s %8s\n' "$cls" "$inner" "$best" "$kb"
done
