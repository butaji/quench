#!/bin/sh
# Residual-program fixtures: each "file args|status|output line|aot or engine" of quench-bench/residual-fixtures/expected.txt
# must hold in every mode and as a compiled AOT binary (an output line of "=node": node's whole output). Covers the implicit null check (a null field read ends the
# run as the TypeError, status 1) and a prototype method redefined mid-run (the closed-world method fact no longer
# holds, so the residual declines and the engine runs it).
# An "aot" fixture's image must be the residual's (its report's execution mode): a refused compile is a failure, not a
# pass. An "engine" fixture is refused by the residual compiler, so it has no AOT build and runs in the modes only.
# Usage: tools/residual-fixtures.sh QUENCH_BINARY
Q=$1; ROOT=$(cd "$(dirname "$0")/.." && pwd); D=$ROOT/quench-bench/residual-fixtures; W=$(mktemp -d) || exit 1
trap 'rm -rf "$W"' EXIT
TIERS=$(QUENCH=$Q python3 "$ROOT/tools/lib/tiers.py" names)
fail=0; compiled=
while IFS='|' read -r run status line kind; do
  file=${run%% *}; case $run in *' '*) args=${run#* };; *) args=;; esac; modes=$TIERS
  # Adjacent cases vary argv, which is bound at execution. Share the compile outcome only.
  if [ "$kind" = aot ]; then
    if [ "$file" != "$compiled" ]; then
      compiled=$file; image="$W/$file.bin"; report="$W/$file.json"
      if ! "$Q" compile "$D/$file" -o "$image" --report "$report" >/dev/null 2>&1; then
        failure="compile refused or failed"
      elif ! grep -q '"execution_mode": "residual"' "$report"; then
        failure="expected residual, got $(grep -o '"execution_mode": "[a-z_-]*"' "$report")"
      else
        failure=
      fi
    fi
    if [ -n "$failure" ]; then
      echo "FAIL $run: $failure"; fail=1
    else
      modes="$modes aot"
    fi
  fi
  for m in $modes; do
    case $m in aot) out=$("$image" $args 2>&1);; default) out=$(XDG_CACHE_HOME="$W/xdg" "$Q" "$D/$file" $args 2>&1);;
      *) out=$(XDG_CACHE_HOME="$W/xdg" "$Q" --$m "$D/$file" $args 2>&1);; esac
    code=$?; last=$(printf '%s\n' "$out" | grep -v '^$' | grep -v '^Node.js' | tail -1)
    # The engine names the error with its source excerpt and stack; the residual and AOT runs print the error line.
    # An expected line of "=node" asks for node's whole output, line for line.
    if [ "$line" = "=node" ]; then want=$(node "$D/$file" $args 2>&1 </dev/null); [ "$out" = "$want" ] && [ "$code" = "$status" ] || { echo "FAIL $run $m: status $code, output differs from node's"; fail=1; }; continue; fi
    printf '%s\n' "$out" | grep -qF "$line" && [ "$code" = "$status" ] || { echo "FAIL $run $m: status $code, last '$last'"; fail=1; }
  done
done < "$D/expected.txt"
[ $fail = 0 ] && echo "residual fixtures ok"
exit $fail
