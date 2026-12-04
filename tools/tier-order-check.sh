#!/bin/bash
# R-bs: tier order per scenario in exact Ir. For every primitive in tier-order-baseline.tsv, measure callgrind Ir in
# no-jit, b-jit, u-jit and default, and check b-jit <= no-jit, u-jit <= b-jit, default <= min(no-jit, b-jit).
# A pair may exceed 1.05 only as far as the baseline already records (known violation, shrink-only).
# Usage: tools/tier-order-check.sh [BIN] ; prints one line per violation and "tier-order ok=1|0".
Q=${1:-$(dirname "$0")/../target/experiment/quench}
P=$(cd "$(dirname "$0")/../quench-bench/primitives" && pwd)
B=$P/tier-order-baseline.tsv
XR=$(mktemp -d); trap 'rm -rf "$XR"' EXIT
unset NODE_OPTIONS BUN_OPTIONS
ir() { # name n mode -> Ir
  local fl=(); [ "$3" = default ] || fl=(--$3)
  XDG_CACHE_HOME=$(mktemp -d -p "$XR") valgrind --tool=callgrind --smc-check=all --callgrind-out-file=/dev/null \
    "$Q" "${fl[@]}" "$P/$1.js" "$2" 2>&1 >/dev/null | sed -n 's/.*I *refs: *//p' | tr -d ,
}
measure() { # name n -> "name nojit bjit ujit default"
  local m out=("$1"); for m in no-jit b-jit u-jit default; do out+=("$(ir "$1" "$2" $m)"); done; echo "${out[@]}"
}
export -f ir measure; export Q P XR
grep -v '^#' "$B" | awk 'NF{print $1, $2}' | xargs -P "${JOBS:-4}" -L1 bash -c 'measure "$0" "$1"' > "$XR/ir.txt"
python3 - "$B" "$XR/ir.txt" <<'EOF'
import sys
base = {}
for l in open(sys.argv[1]):
    if l.startswith('#') or not l.split(): continue
    f = l.split(); base[f[0]] = dict(zip(('bjit/nojit', 'ujit/bjit', 'default/min'), map(float, f[2:5])))
ok = True
for l in open(sys.argv[2]):
    f = l.split()
    if len(f) < 5 or not all(x.isdigit() for x in f[1:5]):
        print(f'{f[0]}: no Ir measured'); ok = False; continue
    nj, bj, uj, df = map(int, f[1:5])
    got = {'bjit/nojit': bj / nj, 'ujit/bjit': uj / bj, 'default/min': df / min(nj, bj)}
    for k, v in got.items():
        allowed = max(1.05, base[f[0]][k] * 1.02)
        if v > allowed: print(f'{f[0]} {k} {v:.3f} > {allowed:.3f}'); ok = False
        elif base[f[0]][k] > 1.05 and v < base[f[0]][k] * 0.95:
            print(f'{f[0]} {k} improved {base[f[0]][k]:.3f} -> {v:.3f}: lower the baseline')
print(f'tier-order ok={int(ok)}')
EOF
