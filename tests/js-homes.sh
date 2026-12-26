# Every line is a program. The small runtime, or Node's when the program asks for it, must answer as Node's runtime does:
# output, errors and exit code. NODE_OPTIONS with an option that changes nothing always takes Node's.
Q=$PWD/target/quench-dev; T=$(mktemp -d); cp tests/js-homes.txt tests/aot-logs.txt tests/js-logs.txt "$T"; cd "$T"; bad=0; n=0
for f in js-homes.txt:ts aot-logs.txt:js js-logs.txt:js; do
  while IFS= read -r L; do
    n=$((n+1)); p=p$n.${f#*:}; printf '%s\n' "$L" > $p
    echo in | timeout 10 "$Q" $p $p b > a.o 2> a.e; a=$?; echo in | NODE_OPTIONS=--no-deprecation timeout 10 "$Q" $p $p b > n.o 2> n.e; b=$?
    [ $a = $b ] && cmp -s a.o n.o && cmp -s a.e n.e || { bad=1; echo "$p: $a, not $b: $L"; diff a.o n.o | head -4; diff a.e n.e | head -4; }
  done < ${f%:*}
done
cd /; rm -r "$T"; [ $bad = 0 ] && echo "js homes ok"
