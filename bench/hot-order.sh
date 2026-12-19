#!/bin/bash
# Writes link/hot.order, the lld symbol-ordering file that build.rs passes to every binary's link.
# It lists what the profiled runs touch, so those pages form one run at the start of each section:
#   - functions the AWFY and empty runs execute (callgrind: self Ir > 0), in first-run order;
#   - named read-only and data symbols the empty run reads (lackey: loads and stores, inside a
#     symbol's range; the interpreter's dispatch table and the lexer's class table among them).
# Names carry the crate's build hash, so the profile must be the build that ships: the `release`
# profile, the one every build uses (QX overrides the binary). Names the binary does not define are
# dropped, so a stale profile is harmless. Regenerate after a change to the code the profile runs:
# `bench/hot-order.sh`, then rebuild.
set -u
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/.." && pwd)
source "$here/lib.sh"
qx=${QX:-$(bench_bin quench-exp)} || exit 2
empty=$(mktemp --suffix=.lua)
raw=$(mktemp); fns=$(mktemp); data=$(mktemp); sized=$(mktemp); syms=$(mktemp); trace=$(mktemp); accesses=$(mktemp)
trap 'rm -f "$empty" "$raw" "$fns" "$data" "$sized" "$syms" "$trace" "$accesses"' EXIT
runs=(
  "$empty"
  "$here/awfy/towers.lua 1 1 1"
  "$here/awfy/richards.lua 1 1 1"
  "$here/awfy/bounce.lua 1 70 1"
)
nm -n -S --defined-only "$qx" > "$syms"

# Functions: callgrind's self-cost lines per function. A "calls=" line's cost is the callee's
# inclusive cost, so the line after it is skipped. A recursion suffix ('N) is merged into its name,
# and a function callgrind names only by address (musl's memcpy and memset have no size) takes the
# defined name at that address (a global name over a local alias).
for run in "${runs[@]}"; do
  # shellcheck disable=SC2086
  valgrind --tool=callgrind --demangle=no --compress-strings=no --callgrind-out-file=/dev/stdout \
    "$qx" $run 2>/dev/null |
    awk -v syms="$syms" '
      # nm -S lines: address, size (sized symbols only), type, name.
      BEGIN { while ((getline l < syms) > 0) { n = split(l, f, " "); if (f[n - 1] ~ /[TW]/ || !(f[1] in addr)) addr[f[1]] = f[n] } }
      /^fn=/ {
        name = substr($0, 4); sub(/\x27[0-9]+$/, "", name)
        if (name ~ /^0x/) { name = addr[substr(name, 3) ""] }
        skip = 0; cur = name; next
      }
      /^calls=/ { skip = 1; next }
      /^[0-9+*-]/ {
        if (skip) { skip = 0; next }
        if ($2 + 0 > 0 && cur != "" && cur !~ /^0x|^\(below/) print cur
      }' >> "$raw"
done
awk '!seen[$0]++' "$raw" > "$fns"

# Data: the addresses the empty run loads or stores (lackey), as 16 hex digits, sorted and unique.
valgrind --tool=lackey --trace-mem=yes --log-file="$trace" "$qx" "$empty" >/dev/null 2>&1
awk '$1 == "L" || $1 == "S" || $1 == "M" { split($2, a, ","); print a[1] }' "$trace" |
  awk 'function hex2num(s,  n, i) { n = 0; for (i = 1; i <= length(s); i++) n = n * 16 + index("0123456789abcdef", substr(s, i, 1)) - 1; return n }
       { printf "%016x\n", hex2num(tolower($1)) }' | sort -u > "$accesses"
# The named data symbols (sized, in the image, not thread-local) that contain an access: a merge of
# the two sorted lists, in address order.
awk '$3 ~ /^[rRdD]$/ && NF == 4 && $1 >= "0000000000200000" { print $1, $2, $4 }' "$syms" > "$sized"
# A position-independent image is loaded by valgrind at 0x108000: its symbols are offsets from there.
base=0
readelf -h "$qx" | grep -q 'Type:.*DYN' && base=$((0x108000))
awk -v accesses="$accesses" -v base="$base" '
  function hex2num(s,  n, i) { n = 0; for (i = 1; i <= length(s); i++) n = n * 16 + index("0123456789abcdef", substr(s, i, 1)) - 1; return n }
  BEGIN { have = (getline acc < accesses) > 0; acc = have ? hex2num(acc) : 0 }
  {
    start = hex2num($1) + base; size = hex2num($2)
    while (have && acc < start) { have = (getline a < accesses) > 0; if (have) acc = hex2num(a) }
    if (have && acc < start + size) print $3
  }' "$sized" > "$data"

# One ordering: the data names first (they sit in the read-only and data sections, apart from the
# text), then the functions in first-run order, each name once, keeping those the binary defines.
{ cat "$data"; cat "$fns"; } | awk '!seen[$0]++' | grep -Fxf <(awk '{ print $NF }' "$syms" | sort -u) > "$root/link/hot.order"
echo "wrote $(wc -l < "$root/link/hot.order") symbols to link/hot.order ($(wc -l < "$data") data)"
