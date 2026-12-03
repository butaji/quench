#!/bin/sh
# Residual-program fixtures: each "file args|status|output line|aot or engine" of quench-bench/residual-fixtures/expected.txt
# must hold in every mode and as a compiled AOT binary (an output line of "=node": node's whole output). Covers the implicit null check (a null field read ends the
# run as the TypeError, status 1) and a prototype method redefined mid-run (the closed-world method fact no longer
# holds, so the residual declines and the engine runs it).
# An "aot" fixture's image must be the residual's (its report's execution mode): a decline that falls back to the engine
# image, or a replay of a program that reads no input, is a failure, not a pass.
# Usage: tools/residual-fixtures.sh QUENCH_BINARY
Q=$1; ROOT=$(cd "$(dirname "$0")/.." && pwd); D=$ROOT/quench-bench/residual-fixtures; W=$(mktemp -d); fail=0
while IFS='|' read -r run status line kind; do
  file=${run%% *}; args=${run#* }; modes='--no-jit --b-jit --u-jit default'
  # An "engine" fixture is one the residual compiler declines: its AOT build is the engine image, not measured here.
  if [ "$kind" = aot ]; then modes="$modes aot"
    "$Q" compile --profile experiment "$D/$file" -o "$W/${file%.js}" --report "$W/${file%.js}.json" >/dev/null 2>&1 || { echo "FAIL $file: compile"; fail=1; continue; }
    # An "aot" fixture is one the residual compiler keeps: an image of another mode (the engine's, a replay) is a decline.
    grep -q '"execution_mode": "residual"' "$W/${file%.js}.json" || { echo "FAIL $file: compiled as $(grep -o '"execution_mode": "[a-z_-]*"' "$W/${file%.js}.json"), not the residual"; fail=1; }; fi
  for m in $modes; do
    case $m in aot) out=$("$W/${file%.js}" $args 2>&1);; default) out=$(XDG_CACHE_HOME="$W/xdg" "$Q" "$D/$file" $args 2>&1);;
      *) out=$(XDG_CACHE_HOME="$W/xdg" "$Q" $m "$D/$file" $args 2>&1);; esac
    code=$?; last=$(printf '%s\n' "$out" | grep -v '^$' | grep -v '^Node.js' | tail -1)
    # The engine names the error with its source excerpt and stack; the residual and AOT runs print the error line.
    # An expected line of "=node" asks for node's whole output, line for line.
    if [ "$line" = "=node" ]; then want=$(node "$D/$file" $args 2>&1 </dev/null); [ "$out" = "$want" ] && [ "$code" = "$status" ] || { echo "FAIL $run $m: status $code, output differs from node's"; fail=1; }; continue; fi
    printf '%s\n' "$out" | grep -qF "$line" && [ "$code" = "$status" ] || { echo "FAIL $run $m: status $code, last '$last'"; fail=1; }
  done
done < "$D/expected.txt"
[ $fail = 0 ] && echo "residual fixtures ok"
exit $fail
