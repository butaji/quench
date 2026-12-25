#!/bin/sh
# The WASI preview 1 suite (tests/wasi: WebAssembly/wasi-testsuite, branch prod/testsuite-base): sh tests/wasi.sh "QUENCH [FLAGS...]", paths absolute.
cd "$(dirname "$0")/wasi/tests" || exit 1
T=$(mktemp -d); Q=$1; n=0; bad=0
run() { timeout 60 $Q "$@" < /dev/null > "$T/out" 2> "$T/err"; }
for f in */testsuite/wasm32-wasip1/*.wasm; do
  name=$(basename "$f" .wasm); want=0; out=
  case $name in proc_exit-failure) want=33 ;; fd_write-to-stdout) out=hello ;; esac
  case $name in
    args*multiple*) run "$f" first 'the "second" arg' 3 ;;
    environ_get-multiple*) run --env=a=text '--env=b=escap " ing' "--env=c=new
line" "$f" ;;
    environ_sizes_get-multiple*) run --env=a=b --env=b=c --env=c=d "$f" ;;
    *) if grep -qs '"root"' "${f%.wasm}.json"; then rm -rf "$T/dir"; cp -r "$(dirname "$f")/fs-tests.dir" "$T/dir"; run "--dir=$T/dir::/" "$f"; else run "$f"; fi ;;
  esac
  got=$?; n=$((n + 1))
  if [ $got != $want ] || [ "${out:-$(cat "$T/out")}" != "$(cat "$T/out")" ]; then bad=$((bad + 1)); echo "FAIL $name: exit $got, $(head -c 300 "$T/err")"; fi
done
rm -rf "$T"
if [ $bad = 0 ] && [ $n -gt 0 ]; then echo "wasi suite ok: $n programs"; else echo "wasi suite: $bad of $n failed"; exit 1; fi
