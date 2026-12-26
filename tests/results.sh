#!/bin/sh
# Every program of tests/ that judges itself, with and without the JIT, on the binary that qx build-dev made: sh tests/results.sh, in the root.
# What passed on the same images is kept and not run again: a change of the Lua runtime runs only the Lua programs.
q=target/quench-dev; by=target/release/qx-by/by.quench
command -v sha256sum > /dev/null && sum=sha256sum || sum="shasum -a 256"
hash() { $sum | cut -c1-24; }
[ "$(ls tests/node | head -1)" ] || { echo "results FAIL this tree has no tests/node, so its binary holds no Node: git submodule update --init --depth 1 tests/node"; exit 1; }
kept=target/qx-results; mkdir -p "$kept"
lua=$(target/release/qx show images x.lua | grep img | sed 's|.*/||' | cat - "$by" | hash); js=$(hash < $q); bare=$(target/release/qx show image x.js | tail -1)
out=$(mktemp -d /tmp/qx.results.XXXXXX); trap 'rm -rf "$out"' EXIT
trap 'exit 143' TERM INT
# Left out are those that need words, input, a server or another binary: tests/smoke-programs.sh and the aot row run them.
# "-hot-function", "-hot-loop" and "-hot-method" ask for compiled code, no-jit.lua for none.
# The longest go first, so that none of them runs alone at the end.
long=$(ls tests/*-write-aliases.* tests/lua-hot-address.lua tests/js-text-rest.js tests/js-regexp-answers.js tests/js-hot-wide.js)
for f in $long $(ls tests/*.lua tests/*.js | grep -v -x -F "$long"); do
  modes="jit --no-jit"
  case $f in
    tests/aot* | tests/js-http.js | tests/js-read-empty-pipe.js | tests/lua-args.lua | tests/lua-finalizers.lua | tests/lua-stdin.lua) continue;;
    *-hot-function.* | *-hot-loop.* | *-hot-method.*) modes=jit;;
    tests/no-jit.lua) modes=--no-jit;;
  esac
  for m in $modes; do echo "$m $f"; done
done | xargs -P "${QX_RESULTS_AT_ONCE:-4}" -n 2 sh -c '
  q=$1; kept=$2; lua=$3; js=$4; out=$5; run="$6 $7"; sum=$8; m=$9; f=${10}
  case $f in *.lua) of=$lua;; *) of=$js;; esac
  # A program that asks for a bare world of JS is a script, not a module of Node.
  case $f in *.js) if grep -q -e "\$262" -e "^// script" "$f"; then q=$run; fi;; esac
  k="$kept/$of-$(echo "$m $f" | cat - "$f" | $sum | cut -c1-24)"
  [ ! -e "$k" ] || exit 0
  s=$out/$$; no=$m; [ "$m" != jit ] || no=
  timeout 50 $q $no "$f" > "$s" 2>&1 < /dev/null; r=$?
  if [ $r = 0 ]; then touch "$k" 2> /dev/null || true; else echo "results FAIL $f $m: exit $r: $(tail -n 3 "$s" | tr "\n" " " | cut -c1-200)"; exit 1; fi' \
  results "$q" "$kept" "$lua" "$js" "$out" "$by" "$bare" "$sum"
[ $? = 0 ] && echo "results: every program gives the right answer"
