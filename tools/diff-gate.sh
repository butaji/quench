#!/bin/sh
# Differential merge gate (rule R-aa, 2026-12-01): the candidate is measured against its parent with the same tool and
# build mode, never against a stored number, so a gauge (Ir per tier, jones, checks, tier order) needs no recorded
# baseline: the candidate may not exceed the parent, beyond ir-gate's own noise slack.
# Usage: tools/diff-gate.sh CANDIDATE_BINARY [PARENT_REF]   (PARENT_REF: origin/v2-merged by default)
# The parent's measurement is a cache keyed by (parent commit, gate tools' hash, build mode) in $GATE_CACHE. A pass
# stores the candidate's under HEAD's key, so once HEAD is pushed the next merge's parent hits it. On a miss, set
# PARENT_BIN to a binary built at PARENT_REF in the same build mode and it is measured in this run.
# The user's absolute targets (tools/ir-gate.baseline) are reported as gaps over 0.1% (Ir lines), not gated here.
set -e
Q=$1; REF=${2:-origin/v2-merged}; ROOT=$(cd "$(dirname "$0")/.." && pwd)
CACHE=${GATE_CACHE:-/mnt/project-files/gate-cache}; MODE=${BUILD_MODE:-experiment-incremental}
tools=$(cat "$ROOT/tools/ir-gate.sh" "$ROOT/tools/tier-ir.sh" "$ROOT/tools/diff-gate.sh" | sha256sum | cut -c1-12)
# Input manifest (R-ae): the fixtures and V8 v7 sources the gauges read are part of the key, so a run over a different
# input set (a missing submodule, an edited fixture) misses the cache instead of comparing unlike measurements.
V8=$ROOT/quench-bench/js-engine-benchmark/v8-v7; P=$ROOT/quench-bench/primitives
inputs=$(for b in base richards deltablue crypto raytrace earley-boyer regexp splay navier-stokes; do cat "$V8/$b.js"; done |
  cat - "$ROOT/quench-bench/richards-ir.js" "$P"/p[1-5]_*.js | sha256sum | cut -c1-12)
key() { echo "$CACHE/$(git -C "$ROOT" rev-parse "$1")-$tools-$inputs-$MODE.ir"; }
# Freshness (R-af): a binary older than any source cargo built it from (its dep-info, QUENCH.d) measures other code.
[ -s "$Q.d" ] || { echo "STALE BINARY: no dep-info $Q.d; rebuild with cargo quench"; exit 9; }
stale=$(cut -d: -f2- "$Q.d" | tr ' ' '\n' | grep -v '^$' | while read -r dep; do if [ -e "$dep" ] && [ "$dep" -nt "$Q" ]; then echo "$dep"; break; fi; done)
[ -z "$stale" ] || { echo "STALE BINARY: $stale is newer than $Q; rebuild with cargo quench"; exit 9; }
# AOT support (R-ab): the feature set a residual image's support builds with must compile; the measured fixtures reuse
# a cached support artifact, so nothing else here rebuilds it.
(cd "$ROOT" && RUSTC_BOOTSTRAP=1 cargo check -q -j2 -p quench --no-default-features --features native-execution --lib) >/dev/null 2>&1 ||
  { echo "AOT SUPPORT FAIL: cargo check -p quench --no-default-features --features native-execution --lib"; exit 8; }
parent=$(key "$REF"); mkdir -p "$CACHE"
if [ ! -s "$parent" ]; then
  [ -n "$PARENT_BIN" ] || { echo "NO PARENT: no cached measurement of $REF ($parent); set PARENT_BIN"; exit 5; }
  echo "measuring parent $REF with $PARENT_BIN"
  IR_GATE_SAVE="$parent.tmp" IR_GATE_AGAINST=/dev/null sh "$ROOT/tools/ir-gate.sh" "$PARENT_BIN" >/dev/null || true
  [ -s "$parent.tmp" ] && mv "$parent.tmp" "$parent"
fi
out=$(mktemp); status=0
IR_GATE_AGAINST="$parent" IR_GATE_SAVE="$out" sh "$ROOT/tools/ir-gate.sh" "$Q" || status=$?
awk 'NR==FNR {t[$1" "$2]=$3; next} ($1" "$2) in t && $2 !~ /:miss$/ && $3 > t[$1" "$2] * 1.001 {printf "gap  %s %s %d vs target %d (+%.1f%%)\n", $1, $2, $3, t[$1" "$2], ($3/t[$1" "$2]-1)*100}' \
  "$ROOT/tools/ir-gate.baseline" "$out"
if [ "$status" = 0 ]; then cp "$out" "$(key HEAD)"; echo "diff gate PASS against $REF; stored $(key HEAD)"; else echo "diff gate FAIL against $REF"; fi
exit $status
