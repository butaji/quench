#!/bin/sh
# Exercise the standalone IR path. Build QX with tests/run.sh quick first.
set -eu
cd "$(dirname "$0")/.."
case "$(uname -sm)" in
  'Linux x86_64') ;;
  *) echo 'LLVM output requires Linux x86-64' >&2; exit 1 ;;
esac
clang=${CLANG:-clang-19}
dir=${LLVM_TEST_DIR:-target/llvm-tests}
mkdir -p "$dir"
compiler=${LLVM_QUENCH:-"$dir/quench-llvm"}
if [ -z "${LLVM_QUENCH:-}" ]; then
  target/qx --with-llvm quench/linux.qc "$compiler"
fi

if [ "$#" = 0 ]; then set -- llvm llvm-frame llvm-roots llvm-literal cells chains rounds moved loaded threads; fi
for test in "$@"; do
  file="$dir/$test"
  echo "LLVM $test"
  "$compiler" aot-llvm "tests/$test.lua" "$file.ll"
  # Exercise optimization on short programs. Large dynamic modules also
  # exercise the calling convention without optimizer assistance.
  case "$test" in
    cells|rounds) opt=-O2 ;;
    *) opt=-O0 ;;
  esac
  "$clang" "$opt" "$file.ll" -lm -o "$file"
  case "$test" in
    llvm) "$file" 100000 ;;
    llvm-roots) "$file" 400 ;;
    llvm-literal)
      # A tagged integer is the integer minus 2^47. It may initialize a
      # table field but must not occupy a cross-block register spill slot.
      marker=$((123456789 - (1 << 47)))
      if grep -F "store i64 $marker, ptr %r" "$file.ll"; then
        echo 'fixed literal materialized in a mutable slot' >&2
        exit 1
      fi
      "$file" 100 ;;
    moved) "$file" 4000 ;;
    llvm-frame|loaded) "$file" ;;
    *) "$file" x >"$file.out"; diff -u "tests/$test.txt" "$file.out" ;;
  esac
done
