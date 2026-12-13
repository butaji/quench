#!/bin/bash
# Runs every invalidation case in the three modes: each prints `ok <case>` or throws.
# Usage: tests/invalidation/run.sh [quench binary]
bin=${1:-target/experiment/quench}; dir=$(dirname "$0")/../../crates/quench-tier-corpus/fixtures; fail=0
for f in "$dir"/invalidation-*.js; do name=$(basename "$f" .js); name=${name#invalidation-}; for m in --no-jit --b-jit ""; do
  out=$(XDG_CACHE_HOME=/dev/null timeout 120 "$bin" $m "$f" 2>&1)
  [ "$out" = "ok $name" ] || { echo "FAIL ${m:-default} $f: $(echo "$out" | head -3)"; fail=1; }
done; done
[ $fail = 0 ] && echo "all invalidation cases pass"; exit $fail
