#!/bin/bash
# Push gate for v2-merged (R-cq, R-cu): every check a push needs, run in order, with nothing cut off.
# Builds take turns through one lock (/tmp/quench-build.lock), so concurrent agent builds cannot OOM each other.
# Exits non-zero on the first failure: a build error, a staged_guards run without "test result: ok", any
# ir-gate failure or RISE line, or a V8 v7 fixture that does not print "ok N" in every mode.
# Usage: tools/push-gate.sh [--engine-lib]   (--engine-lib also builds and runs the engine lib test, one process per test)
set -u
ROOT=$(cd "$(dirname "$0")/.." && pwd); cd "$ROOT" || exit 2
LOCK=/tmp/quench-build.lock
LOG=$(mktemp -d)
fail() { echo "PUSH GATE FAIL: $*"; exit 1; }

flock "$LOCK" env RUSTC_WRAPPER="$ROOT/tools/build-cost.py" BUILD_COST_LOG="$LOG/cost.log" \
  cargo build --profile experiment -p quench -j3 > "$LOG/build.log" 2>&1 || { cat "$LOG/build.log"; fail "quench build"; }
# Compiler warnings fail; a build script's own notes (`warning: crate@version: ...`, such as a stencil shard
# compiled again after the kernel killed it) are cargo replaying its output, not a diagnostic of the code.
grep -E "^(warning|error)" "$LOG/build.log" | grep -vE "^warning: [a-z0-9_-]+@[0-9.]+: " && fail "quench build warnings"

# Build cost (tools/build-cost.py): each rebuilt crate's time and peak memory, and the engine's machine code
# by row family, which only shrinks (tools/build-cost.baseline).
tools/build-cost.py report --profile experiment --log "$LOG/cost.log" --baseline tools/build-cost.baseline || fail "engine text rose"

# Hot layout: the trained link order must still name the functions of this build (tools/link-order.sh retrains it),
# or the linker lays the hot code out by chance and the binary's resident pages grow.
tools/check-link-order.sh target/experiment/quench crates/quench/link/x86_64-linux.order || fail "link order stale"

flock "$LOCK" cargo test --profile test-cycle -j3 -p quench-runtime --test staged_guards > "$LOG/guards.log" 2>&1
grep -q "test result: ok" "$LOG/guards.log" || { cat "$LOG/guards.log"; fail "staged_guards"; }

# Census (quench-lint --census, the JIT completeness counts): measured with this tree's scanners on the v2-merged
# tip the push lands on and on this tree, every count must shrink or hold against the tip; a count that falls to 0
# fails as a scanner that reads nothing. GAP lines are the distance to census.txt's records, which never rise.
flock "$LOCK" cargo build --quiet -p quench-lint || fail "quench-lint build"
mkdir -p "$LOG/census-base"
git archive origin/v2-merged crates | tar -x -C "$LOG/census-base" || fail "census base tree"
(cd "$LOG/census-base" && "$ROOT/target/debug/quench-lint" --census > "$LOG/census-base.json" 2>/dev/null)
target/debug/quench-lint --census --against "$LOG/census-base.json" > "$LOG/census.json" 2> "$LOG/census.log"; census=$?
cat "$LOG/census.log"
[ $census -eq 0 ] || fail "census moved away from done against v2-merged"
echo "staged_guards ok; $(grep '# total' crates/quench-runtime/src/staged/derivation_debt.txt)"

tools/ir-gate.sh target/experiment/quench > "$LOG/ir.log" 2>&1; ir=$?
cat "$LOG/ir.log"
{ [ $ir -eq 0 ] && ! grep -q "^RISE" "$LOG/ir.log"; } || fail "ir-gate (exit $ir)"
python3 tools/purity.py --ir-log "$LOG/ir.log" || fail "purity rose (tools/purity.py)"

V8=$ROOT/quench-bench/js-engine-benchmark/v8-v7
FOOT='var n=0; BenchmarkSuite.suites.forEach(function (s) { s.benchmarks.forEach(function (b) { b.Setup(); for (var i = 0; i < 20; i++) b.run(); b.TearDown(); n++; }); }); print("ok " + n);'
bad=0
for b in richards deltablue crypto raytrace earley-boyer regexp splay navier-stokes; do
  { cat "$V8/base.js" "$V8/$b.js"; echo "$FOOT"; } > "$LOG/$b.js"
  for m in "" --no-jit --b-jit --u-jit; do
    out=$(timeout 600 target/experiment/quench $m "$LOG/$b.js" 2>&1 | tail -1)
    echo "v8 $b ${m:-default} $out"
    case $out in "ok "[0-9]*) ;; *) bad=$((bad + 1)) ;; esac
  done
done
[ $bad -eq 0 ] || fail "$bad V8 fixture runs did not finish ok"
echo "v8 32/32"

if [ "${1:-}" = --engine-lib ]; then
  flock "$LOCK" cargo test --profile test-cycle -j3 -p quench-runtime-engine --lib --no-run > "$LOG/engine.log" 2>&1 || { cat "$LOG/engine.log"; fail "engine lib test build"; }
  B=$(ls -t target/test-cycle/deps/quench_runtime_engine-* | grep -v '\.d$' | head -1)
  (cd crates/quench-runtime-engine && "$ROOT/$B" --list 2>/dev/null | sed -n 's/: test$//p' \
    | xargs -P3 -I{} sh -c "timeout 600 '$ROOT/$B' --exact '{}' --test-threads=1 >/dev/null 2>&1 && echo 'ok {}' || echo 'FAIL {}'") > "$LOG/engine.results"
  grep '^FAIL' "$LOG/engine.results"
  echo "engine lib: $(grep -c '^ok' "$LOG/engine.results") ok, $(grep -c '^FAIL' "$LOG/engine.results") fail"
fi
echo "push gate ok (logs: $LOG)"
