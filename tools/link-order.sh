#!/usr/bin/env bash
# Trains the dynamic x86_64 link order (crates/quench/link/x86_64-linux.order) the
# experiment build links with: every function the layout corpus executes under --no-jit and
# in default mode (so the compiler's code is packed too),
# ordered by how many corpus programs execute it, then by exactly which, then first
# appearance (symbol-order --sets), after the block a warm start that maps its startup image
# executes (between quench_start_text_begin and quench_start_text_end). Each program is profiled twice, with an empty compile
# cache (the parser, analysis, code generation and Wasm validation run) and warm (the cache
# decodes), so a run that compiles as it goes and one that decodes both find their code packed.
#
# usage: tools/link-order.sh [--start-only] [BINARY]   (default: target/experiment/quench)
#   --start-only retrains only the start's block and keeps the order's corpus part as it is
#   (a minute, not the corpus's half hour): for code changes on the start path.
#
# Corpus: the interpreter curriculum, the numbered micros, Node library modules compiled
# without running, tools/layout-corpus/rt-*.js and npm-*.js (packages from its package-lock.json,
# installed with `npm ci`), and the Wasm kernels. The scored engine suites are never run.
# Requires valgrind and npm with registry access; takes about 15-30 minutes on 4 cores. Rebuild
# afterwards (the order is a link input) and check tools/check-link-order.sh stays near 100%.
set -euo pipefail
root_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root_dir"
start_only=0
[ "${1:-}" = --start-only ] && { start_only=1; shift; }
binary="$(realpath "${1:-target/experiment/quench}")"
work="${CARGO_TARGET_DIR:-$root_dir/target}/link-order"
order=crates/quench/link/x86_64-linux.order
corpus="$work/corpus"
profiles="$work/profiles"
packages="$work/packages"
mkdir -p "$work"

cargo build --profile experiment -p quench-symbols --bin symbol-order >/dev/null

if [ "$start_only" = 1 ]; then
    # The corpus part as trained: the order after the start's block.
    sed '1,/^quench_start_text_end$/d' "$order" >"$work/hashed.order"
else
rm -rf "$corpus" "$profiles" "$work/homes"
mkdir -p "$corpus" "$profiles" "$packages"

printf '{"type": "commonjs"}\n' >"$corpus/package.json"
printf 'console.log(1)\n' >"$corpus/000-print.cjs"
cp quench-bench/deegen-curriculum/[0-9]*.js "$corpus/"
cp tools/layout-corpus/rt-*.js tools/layout-corpus/npm-*.js "$corpus/"
cp quench-bench/micros/payload.js "$corpus/micro-payload.js"
for micro in quench-bench/micros/[0-9]*.js; do cp "$micro" "$corpus/micro-$(basename "$micro")"; done
index=0
for module in path _http_server _http_outgoing repl buffer fs net internal/modules/esm/loader \
    internal/modules/cjs/loader internal/util/inspect internal/readline/interface internal/http2/core \
    internal/url internal/crypto/webcrypto internal/crypto/keys; do
    index=$((index + 1))
    [ -f "tests/node/lib/$module.js" ] || continue
    { printf 'function __compileOnly() {\n'; cat "tests/node/lib/$module.js"; printf '\n}\nconsole.log(typeof __compileOnly);\n'; } \
        >"$corpus/$(printf 'c-compile-%02d.js' "$index")"
done
cp tools/layout-corpus/package.json tools/layout-corpus/package-lock.json "$packages/"
(cd "$packages" && npm ci --ignore-scripts --silent)

export binary corpus profiles work
export QUENCH_LAYOUT_NODE_MODULES="$packages/node_modules"
profile_one() {
    local program=$1 script="$corpus/$1" extra=() mode
    [ "$program" = wasm-kernels ] && script="$PWD/quench-bench/wasm-micros/kernels.cjs" extra=(3)
    for mode in no-jit default; do
        local home="$work/homes/$mode-$program" flags=(--no-jit)
        [ "$mode" = default ] && flags=()
        mkdir -p "$home"
        for state in cold warm; do
            (cd "$corpus" && env -i PATH="$PATH" HOME="$home" QUENCH_LAYOUT_NODE_MODULES="$QUENCH_LAYOUT_NODE_MODULES" \
                timeout 900 valgrind --tool=cachegrind --cache-sim=no --demangle=no --smc-check=all \
                --cachegrind-out-file="$profiles/$mode-$state-$program.out" "$binary" "${flags[@]}" "$script" "${extra[@]}" >/dev/null 2>&1 || true)
        done
    done
}
export -f profile_one
{ (cd "$corpus" && ls -- *.js *.cjs); echo wasm-kernels; } | xargs -P "$(nproc)" -I{} bash -c 'profile_one {}'

target/experiment/symbol-order "$binary" "$work/hashed.order" --sets "$profiles"/*.out
fi

# The start's block, first and between two marks (`host::start_text`), packed so the start
# touches few code pages: every function a warm start of a file entry executes once it maps its startup
# image (`host::startup_image`), under --no-jit and in default mode. The image is built beside
# the executable by the first eligible run.
start="$work/start"
rm -rf "$start"
mkdir -p "$start/bin" "$start/home" "$start/profiles"
cp "$binary" "$start/bin/quench"
# Both module systems: a CommonJS entry and an ES module entry start through different loaders.
for entry in hello.cjs hello.mjs; do printf 'console.log(1)\n' >"$start/$entry"; done
start_run() { local entry=$1; shift; env -i PATH="$PATH" HOME="$start/home" "$@" "$start/$entry" >/dev/null; }
start_run hello.cjs "$start/bin/quench"
for _ in $(seq 1 60); do
    ls "$start/bin/.quench-startup"/*/*.qsi >/dev/null 2>&1 && break
    sleep 1
done
for entry in hello.cjs hello.mjs; do
    for mode in no-jit default; do
        flags=(--no-jit)
        [ "$mode" = default ] && flags=()
        start_run "$entry" "$start/bin/quench" "${flags[@]}"
        start_run "$entry" valgrind --tool=cachegrind --cache-sim=no --demangle=no --smc-check=all \
            --cachegrind-out-file="$start/profiles/$mode-$entry.out" "$start/bin/quench" "${flags[@]}" 2>/dev/null
    done
done
target/experiment/symbol-order "$start/bin/quench" "$work/start.order" --sets "$start/profiles"/*.out
target/experiment/symbol-order "$start/bin/quench" "$work/interpreter.order" --sets "$start/profiles"/no-jit-*.out
# The Lua start's code (between the Lua marks): every function a Lua start executes under --no-jit.
printf 'print(1)\n' >"$start/hello.lua"
start_run hello.lua valgrind --tool=cachegrind --cache-sim=no --demangle=no --smc-check=all \
    --cachegrind-out-file="$start/lua.out" "$start/bin/quench" --no-jit 2>/dev/null
target/experiment/symbol-order "$start/bin/quench" "$work/lua.order" --sets "$start/lua.out"
# A Lua program's run-time code (tools/layout-corpus/rt-*.lua) under --no-jit, packed after the
# Lua start's span: the Lua frontend's interpreter paths, which the JavaScript corpus orders apart.
for program in tools/layout-corpus/rt-*.lua; do
    env -i PATH="$PATH" HOME="$start/home" valgrind --tool=cachegrind --cache-sim=no --demangle=no \
        --smc-check=all --cachegrind-out-file="$start/lua-run-$(basename "$program" .lua).out" \
        "$start/bin/quench" --no-jit "$program" >/dev/null 2>&1
done
target/experiment/symbol-order "$start/bin/quench" "$work/lua-run.order" --sets "$start"/lua-run-*.out
# Crate hashes move with dependencies and features: the order names functions without them
# (tools/ordered-ld/ld.lld resolves them in each link).
unhash() { sed -E 's/Cs[0-9A-Za-z]+_/Cs_/g; s/\.llvm\.[0-9]+$//' "$@" | { grep -v '^quench_[a-z_]*start_text_' || true; } | awk '!seen[$0]++'; }
for set in start interpreter lua lua-run; do unhash "$work/$set.order" >"$work/$set.names"; done
# Each start's span (its marks in `host::start_text`) is one run of the order: the block holds the code
# only the JIT's JavaScript start runs, then what the interpreter's runs and no Lua start does, then
# what both run; after the block, the code only a Lua start runs, then a Lua program's.
only() { grep -vxFf "$2" "$1" || true; }
{
    echo quench_start_text_begin
    only "$work/start.names" "$work/interpreter.names" | { grep -vxFf "$work/lua.names" || true; }
    echo quench_interpreter_start_text_begin
    only "$work/interpreter.names" "$work/lua.names"
    echo quench_lua_start_text_begin
    grep -xFf "$work/lua.names" "$work/start.names" || true
    echo quench_start_text_end
    only "$work/lua.names" "$work/start.names"
    echo quench_lua_start_text_end
    cat "$work/lua-run.names"
    unhash "$work/hashed.order"
} | awk '!seen[$0]++' >"$work/order"
mv "$work/order" "$order"
tools/check-link-order.sh "$binary" "$order" 0
