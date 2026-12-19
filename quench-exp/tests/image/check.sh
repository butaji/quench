#!/bin/bash
# Image check: `qx build -o OUT` must give a runtime whose output on each program matches lua5.4's
# expected output. Usage: tests/image/check.sh (QX overrides the qx path).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
qx=${QX:-$root/target/x86_64-unknown-linux-musl/release-thin/qx}
out=$(mktemp -d "$root/target/image-check.XXXXXX")
trap 'rm -rf "$out"' EXIT
"$qx" build -o "$out/quench" >/dev/null
fail=0
for lua in "$root/tests/lua/table_sort.lua" "$here/hi.lua"; do
  expected="${lua%.lua}.expected"
  if diff <(cd "$(dirname "$lua")" && "$out/quench" "$lua" 2>&1) "$expected"; then
    echo "PASS $lua"
  else
    echo "FAIL $lua"; fail=1
  fi
done
exit $fail
