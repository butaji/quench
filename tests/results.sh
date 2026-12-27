#!/bin/sh
# Every AWFY program and every program of tests/, with and without the JIT, on the binary that qx build-dev made: sh tests/results.sh [BINARY], in the root.
# An AWFY program says itself whether each round is right; its last line is compared too. With the JIT it runs long enough to meet compiled code.
q=$(realpath "${1:-target/quench-dev}")
[ -x "$q" ] || { echo "results FAIL no binary $q"; exit 1; }
bench/awfy/bundle || exit 1
out=$(mktemp -d /tmp/quench.results.XXXXXX); trap 'rm -rf "$out"' EXIT; trap 'exit 143' TERM INT
{
  while read -r name _ inner _; do
    case $name in cd) inner=100;; havlak) inner=1;; esac
    echo "jit 6 $name $inner"; echo "--no-jit 1 $name $inner"
  done < bench/awfy/programs.txt
  for f in tests/*.lua; do
    # "-hot-function", "-hot-loop" and "-hot-method" ask for compiled code, no-jit.lua for none.
    case $f in *-hot-function.* | *-hot-loop.* | *-hot-method.*) modes=jit;; tests/no-jit.lua) modes=--no-jit;; *) modes="jit --no-jit";; esac
    for m in $modes; do echo "$m 0 $f 0"; done
  done
} | xargs -P "${QX_RESULTS_AT_ONCE:-4}" -n 4 sh -c '
  q=$1; out=$2; m=$3; rounds=$4; name=$5; inner=$6; s=$out/$$; no=$m; want=; [ "$m" != jit ] || no=
  if [ "$rounds" = 0 ]; then
    f=$name; from=/dev/null; set --
    case $f in
      tests/lua-args.lua) set -- one "two words";;
      tests/aot.lua) set -- x.img "two words";;
      tests/lua-finalizers.lua) set -- leave;;
      tests/lua-stdin.lua) from=$s.in; "$q" "$f" input > "$from";;
    esac
    timeout 50 "$q" $no "$f" "$@" > "$s" 2>&1 < "$from"; r=$?
  else
    f=target/awfy/$name.lua
    timeout 55 "$q" $no "$f" "$rounds" "$inner" 1 > "$s" 2>&1 < /dev/null; r=$?
    want=$(sed "s/ 1$/ $rounds/" "target/awfy/$name.expected"); [ "$r" != 0 ] || [ "$(cat "$s")" = "$want" ] || r="other text"
  fi
  [ "$r" = 0 ] || { echo "results FAIL $f $m: exit $r: $(tail -n 3 "$s" | tr "\n" " " | cut -c1-200)"; exit 1; }' results "$q" "$out" &&
  echo "results: every program gives the right answer"
