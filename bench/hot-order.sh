#!/bin/bash
# Writes link/hot.order, the lld symbol-ordering file that build.rs passes to every binary's link:
# the functions the profiled runs execute, in the order their first run reaches them, so the code
# every run executes is one run at the start of the text (the pages a run touches are few).
# Profile: the empty program and the AWFY programs below, under callgrind; a function is hot when
# it has self Ir. Names the binary does not define are dropped (a stale profile is harmless).
# Names carry the crate's build hash, so the profile must be the build that ships: the default is
# the fat `release` profile (QX_PROFILE overrides it; QX overrides the binary). Regenerate after a
# change to the code the profile runs, with `bench/hot-order.sh`.
set -u
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/.." && pwd)
export QX_PROFILE=${QX_PROFILE:-release}
source "$here/lib.sh"
if [[ -z ${QX:-} ]]; then bench_build --bin quench-exp || exit 2; fi
qx=${QX:-$(bench_bin quench-exp)}
empty=$(mktemp --suffix=.lua)
raw=$(mktemp); names=$(mktemp); syms=$(mktemp)
trap 'rm -f "$empty" "$raw" "$names" "$syms"' EXIT
runs=(
  "$empty"
  "$here/awfy/towers.lua 1 1 1"
  "$here/awfy/richards.lua 1 1 1"
  "$here/awfy/bounce.lua 1 70 1"
)
nm -n --defined-only "$qx" > "$syms"
# self-cost lines of each function in callgrind's output (a "calls=" line's cost is the callee's
# inclusive cost, so the line after it is skipped); names with a recursion suffix ('N) are merged.
for run in "${runs[@]}"; do
  # shellcheck disable=SC2086
  valgrind --tool=callgrind --demangle=no --compress-strings=no --callgrind-out-file=/dev/stdout \
    "$qx" $run 2>/dev/null |
    awk -v syms="$syms" '
      # Functions without a size (musl'"'"'s memcpy, memset) are named by callgrind only by address:
      # the defined name at that address stands in (a global name over a local alias).
      BEGIN { while ((getline l < syms) > 0) { split(l, f, " "); if (f[2] ~ /[TW]/ || !(f[1] in addr)) addr[f[1]] = f[3] } }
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
awk 'NF == 3 { print $3 }' "$syms" | sort -u > "$names"
awk '!seen[$0]++' "$raw" | grep -Fxf "$names" > "$root/link/hot.order"
echo "wrote $(wc -l < "$root/link/hot.order") functions to link/hot.order"
