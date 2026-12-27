#!/bin/sh
set -eu
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
# An unused function must not keep a block alive. The implicit integer
# formatter must keep the block it reads, even without a named call.
cat >"$T/graph" <<'EOF'
((let ((heap-packed (fn (f) f)) (heap-held (fn () 1))
       (start%u%main (fn () (%cons (linked%u%main) (quote ()))))
       (dead-data (%alloc 1)) (dead-write (%store dead-data 0 98765))
       (os.unused (fn () (%load dead-data 0)))
       (live-data (%alloc 1)) (live-write (%store live-data 0 12345))
       (os.sys-text@int (fn (i) (%add i (%load live-data 0))))) 0)
 (fn () (%sys-text (%sys-allocated))) whole)
EOF
target/release/qx show run "$T/graph" "$T/residual"
grep -Fq '(%store live-data 0 12345)' "$T/residual"
if grep -Eq 'dead-data|98765' "$T/residual"; then
    echo "unreachable initializer survived specialization" >&2
    exit 1
fi
# A returned closure captures an argument and returns itself in a pair.
cat >"$T/recursive" <<'EOF'
(unit (let () (fn () (let ((x (%sys-args)))
  (let ((f (fn (n) (if (%eq n 0) x (%cons f n))))) f)))) ())
EOF
target/release/qx show run "$T/recursive" "$T/local"
grep -q '(let ((\([^ ()]*\) (fn .*%cons \1 .*))) \1)' "$T/local"
# A loop variant can reference another function later in the same group.
cat >"$T/forward" <<'EOF'
(unit (let () (fn () (let ((g (fn (v) (f v))) (f (fn (v) (%add v 1)))) (g 6)))) ())
EOF
target/release/qx show run "$T/forward" "$T/folded"
grep -Fxq '(residual (let () (fn () 7)) ())' "$T/folded"
# A loop can return a pair without reading it. Either exit gives the caller an integer tail.
cat >"$T/carried" <<'EOF'
(unit (let ((go (fn (n p) (let ((_ (quote apart)))
         (if (%le n 1) p (if (%eq n 2) (%cons 5 6) (go (%sub n 1) p)))))))
  (fn () (if (%eq? (%kind (%cdr (go (%and (%sys-allocated) 7) (%cons 1 2)))) (quote int))
           (quote known) (quote lost)))) ())
EOF
target/release/qx show run "$T/carried" "$T/returned"
grep -Fq '(quote known)' "$T/returned"
if grep -Eq '%kind|\(quote lost\)' "$T/returned"; then
    echo "the caller lost the type of the returned pair's tail" >&2
    exit 1
fi
for lang in lua js ts; do
    target/quench-aot aot "tests/aot.$lang" "$T/$lang"
    (cd "$T" && "./$lang" x.img 'two words')
done
# An uncaught error must reach the launcher once, even when launched from another directory.
status=0
(cd "$T" && ./lua x.img changed) >"$T/out" 2>"$T/err" || status=$?
test "$status" = 1
test ! -s "$T/out"
printf '%s\n' 'quench: tests/aot.lua:1: assertion failed!' | cmp - "$T/err"
target/quench-aot aot tests/aot-rounding.lua "$T/rounding"
"$T/rounding" >"$T/out"
target/quench-dev --no-jit tests/aot-rounding.lua >"$T/ref"
cmp "$T/out" "$T/ref"
target/quench-aot aot tests/aot-global.js "$T/global"
"$T/global"
target/quench-aot aot tests/aot-console.js "$T/console"
"$T/console" >"$T/out" 2>"$T/err"
target/quench-dev tests/aot-console.js >"$T/ref" 2>"$T/ref-err"
cmp "$T/out" "$T/ref"
cmp "$T/err" "$T/ref-err"
echo aot console ok
small=0
while IFS= read -r line; do
    printf %s "$line" >"$T/log.js"
    target/quench-aot aot "$T/log.js" "$T/log"
    "$T/log" >"$T/out" 2>&1
    NODE_OPTIONS=--no-deprecation target/quench-dev "$T/log.js" >"$T/ref" 2>&1
    cmp "$T/out" "$T/ref"
    if [ "$(wc -c <"$T/log")" -lt 20000000 ]; then small=$((small + 1)); fi
done <tests/aot-logs.txt
echo aot logs 0 "$small"
target/quench-aot aot tests/aot-node.js "$T/node"
cd "$T"
status=0
printf 'one\nquit\n' | ./node --version x || status=$?
echo aot node exit "$status"
