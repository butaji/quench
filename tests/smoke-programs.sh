#!/bin/sh
# The programs of the smoke rows, each on its own, so that one that fails turns only its own row red: sh tests/smoke-programs.sh, in the root.
bad=0; types=0
ok() { "$@"; r=$?; [ $r = 0 ] || { bad=1; echo "exit $r: $*" | cut -c1-200 >&2; }; return $r; }
t() { ok timeout 60 target/quench-dev "$@"; }
same() { n=$1; shift; target/quench-dev "$@" --experimental-transform-types "tests/$n.ts" | ok cmp - "tests/$n.expected" || { bad=1; types=1; }; }
t tests/lua-hot-function.lua
t tests/lua-hot-loop.lua
t tests/lua-hot-loop-recursion.lua
t tests/lua-array-holes.lua
for m in "" --no-jit; do t $m tests/lua-shape-insert.lua; done
t tests/lua-hot-fill.lua
t tests/lua-gc-asleep.lua
t tests/lua-gc-asked.lua
for m in "" --no-jit; do t $m tests/lua-gc-segments.lua; done
for f in hot-loop-kinds type-metatables mixed-numbers shifts; do t tests/lua-$f.lua
t --no-jit tests/lua-$f.lua
done
t tests/lua-hot-address.lua
i=$(mktemp) && target/quench-dev tests/lua-stdin.lua input > "$i"; for m in '' --no-jit; do t $m tests/lua-stdin.lua < "$i"; done; rm -f "$i"
for m in '' --no-jit; do target/quench-dev $m tests/lua-finalizers.lua 2>/dev/null; t $m tests/lua-finalizers.lua leave; done
t tests/lua-hot-field-loop.lua
t tests/lua-hot-count.lua
t tests/lua-hot-empty-field.lua
t tests/js-array-holes.js
for m in '' --no-jit; do t $m tests/js-wasm-errors.js
t $m tests/js-large-texts.js
t $m tests/js-frame-starts.js
done
t tests/js-global-read.js
t tests/js-hot-class.js
for m in '' --no-jit; do t $m tests/js-for-of-frames.js; done
for m in '' --no-jit; do t $m tests/js-layouts.js; done
t tests/js-iterate.js
t --no-jit tests/js-iterate.js
t tests/js-loop-kinds.js
t tests/js-proto-chain.js
t tests/js-instanceof-classes.js
t --experimental-transform-types tests/ts-hot-function.ts
t tests/js-hot-function.js
t tests/js-hot-switch.js
t tests/js-hot-wide.js
t tests/js-names-like-tags.js
t --no-jit tests/js-names-like-tags.js
t tests/js-destruct.js
t --no-jit tests/js-destruct.js
t tests/js-old-queue.js
t --no-jit tests/js-old-queue.js
t tests/js-keys.js
t --no-jit tests/js-keys.js
t tests/js-hot-loop.js
t tests/js-hot-method.js
t --experimental-transform-types tests/ts-hot-types.ts
t tests/ts-module/main.mts
t --experimental-transform-types tests/ts-hot-types.ts module
t -e "$(cat tests/js-fixed-calls.js)"
t tests/js-hot-context.js
t tests/js-switch.js
t --no-jit tests/js-switch.js
t tests/js-timers.js
t tests/js-http.mjs
t tests/js-http2.mjs
t --no-jit tests/js-http2.mjs
t tests/js-worker.mjs
ok python3 tests/js-http.py target/quench-dev
t tests/js-prototype-changes.js
t --no-jit tests/js-prototype-changes.js
t tests/js-arguments.js
t --no-jit tests/js-arguments.js
for t in regexp-ways proto-kin int-bits int-product int32-edges array-append-loop; do t tests/js-$t.js
t --no-jit tests/js-$t.js
done
t tests/js-instanceof.js
t --no-jit tests/js-instanceof.js
t --no-jit tests/no-jit.lua
ok test "$(target/quench-dev tests/lua-arith-sites.lua)" = "$(target/quench-dev --no-jit tests/lua-arith-sites.lua)" && echo both modes answer alike
for m in '' --no-jit; do for t in ts-types ts-soft-calls; do same $t $m
done
done
[ $types = 0 ] && echo types keep every answer
for m in '' --no-jit; do t $m tests/js-shaped-json.js
done
if command -v strace > /dev/null; then ok sh tests/no-disk.sh target/quench-dev; fi
[ $bad = 0 ] && echo smoke programs end well
exit 0
