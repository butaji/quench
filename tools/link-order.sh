#!/usr/bin/env bash
# Trains the dynamic x86_64 link order (crates/quench/link/x86_64-linux.order) the
# selected build links with: every function the layout corpus executes under --no-jit and
# in default mode (so the compiler's code is packed too),
# ordered within runtime and feature groups by how many corpus programs execute it,
# then by exactly which, then first
# appearance (symbol-order --sets), after the block a cold or warm start
# executes (between quench_start_text_begin and quench_start_text_end). Each JS program is profiled twice, with an empty compile
# cache (the parser, analysis, code generation and Wasm validation run) and warm (the cache
# decodes), so a run that compiles as it goes and one that decodes both find their code packed.
#
# usage: tools/link-order.sh [--start-only|--lua-only|--lua-run-only|--runtime-only|--extend-runtime] [BINARY [HOST]]   (default: target/experiment/quench)
#   --start-only retrains only the start's block and keeps the order's corpus part as it is
#   (a minute, not the corpus's half hour): for code changes on the start path.
#
#   --lua-only refreshes the shared order from a Lua-capable binary, preserving
#   the previously trained combined CLI spans. No npm install is needed.
#
#   --lua-run-only refreshes the Lua execution paths after the startup spans.
#   It needs only the CLI and retains the remaining embedding and JS order.
#
#   --runtime-only refreshes the shared JS, Lua and Wasm execution paths
#   from one combined CLI, without npm packages or embedding binaries.
#
#   --extend-runtime adds newly observed runtime symbols in use-set order
#   after the existing layout. Preserve the relative positions of prior hot paths.
#
# Corpus: the interpreter curriculum, the numbered micros, Node library modules compiled
# without running, tools/layout-corpus/rt-*.js and npm-*.js (packages from its package-lock.json,
# installed with `npm ci`), and the Wasm kernels. The scored engine suites are never run.
# Requires valgrind and npm with registry access; takes about 15-30 minutes on 4 cores. Rebuild
# afterwards (the order is a link input) and check tools/check-link-order.sh stays near 100%.
# The last stage profiles the corpus again across the runtime's phase ends (callgrind) and lays the
# order out by residency lifetime (quench-symbols phase-order).
set -euo pipefail
root_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root_dir"
# Set QUENCH_LAYOUT_PROFILE=measure to train the non-incremental stencil build.
source tools/lib/layout.sh
training=full
extend=false
case ${1:-} in
    --extend-runtime) training=--runtime-only; extend=true; shift ;;
    --start-only|--lua-only|--lua-run-only|--runtime-only|--phase-only) training=$1; shift ;;
esac
target="$LAYOUT_DIR"
if [[ $training == --lua-only && $# == 0 ]]; then
    cargo build "${LAYOUT_BUILD[@]}" -p quench-lua --bin quench-lua "${LAYOUT_FEATURES[@]}"
    set -- "$target/$LAYOUT_PROFILE/quench-lua"
fi
binary="$(realpath "${1:-$target/$LAYOUT_PROFILE/quench}")"
symbols="$LAYOUT_ROOT/$LAYOUT_PROFILE/symbol-order"
work="$target/link-order"
order="$LAYOUT_ORDER"
corpus="$work/corpus"
profiles="$work/profiles"
packages="$work/packages"
mkdir -p "$work"

write_hello_wasm() {
    printf '\x00asm\x01\x00\x00\x00\x01\x05\x01\x60\x00\x01\x7f\x03\x02\x01\x00\x07\x08\x01\x04main\x00\x00\x0a\x06\x01\x04\x00\x41\x2a\x0b' >"$1"
}

cargo build "${LAYOUT_TOOLS[@]}" -p quench-symbols --bin symbol-order >/dev/null

if [[ $training == --phase-only ]]; then
    cp "$order" "$work/order"
else
if [ "$training" != full ]; then
    # A phase-ordered file no longer keeps the start block before quench_start_text_end;
    # preserving phase markers lets phase-order retain prior Compile/Boot/Realm lifetimes
    # for unprofiled corpus symbols while fresh start symbols win deduplication.
    if grep -qx quench_run_text_end "$order"; then
        cp "$order" "$work/hashed.order"
    else
        sed '1,/^quench_start_text_end$/d' "$order" >"$work/hashed.order"
    fi
else
rm -rf "$corpus" "$profiles" "$work/homes"
mkdir -p "$corpus" "$profiles"
layout_copy_corpus "$corpus"
layout_install_packages "$packages"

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
            (cd "$corpus" && env -i PATH="$PATH" ${VALGRIND_LIB:+VALGRIND_LIB="$VALGRIND_LIB"} HOME="$home" QUENCH_LAYOUT_NODE_MODULES="$QUENCH_LAYOUT_NODE_MODULES" \
                timeout 900 valgrind --tool=cachegrind --cache-sim=no --demangle=no --smc-check=all \
                --cachegrind-out-file="$profiles/$mode-$state-$program.out" "$binary" "${flags[@]}" "$script" "${extra[@]}" >/dev/null 2>&1 || true)
        done
    done
}
export -f profile_one
{ (cd "$corpus" && ls -- *.js *.cjs); echo wasm-kernels; } | xargs -P "$(nproc)" -I{} bash -c 'profile_one {}'

# Keep the shared runtime together before feature-specific code, even when
# many more feature profiles exercise the same host APIs.
runtime=()
features=()
for profile in "$profiles"/*.out; do
    case ${profile##*/} in
        *-rt-*.js.out|*-wasm-kernels.out) runtime+=("$profile") ;;
        *) features+=("$profile") ;;
    esac
done
"$symbols" "$binary" "$work/hashed.order" --sets "${runtime[@]}" --sets "${features[@]}"
fi

# Pack the interpreter, the closed-program compiler and its image-cache path
# into the startup block between the marks in host::start_text.
start="$work/start"
rm -rf "$start"
# Resolve every profile against the executable that produced it. Both the
# combined CLI and the embedding host emit run-*.out for different links.
mkdir -p "$start/bin" "$start/home" "$start/profiles" "$start/runtime" "$start/embedding"
cp "$binary" "$start/bin/quench"
start_run() { local entry=$1; shift; env -i PATH="$PATH" ${VALGRIND_LIB:+VALGRIND_LIB="$VALGRIND_LIB"} HOME="$start/home" "$@" "$start/$entry" >/dev/null; }
# Profile execution at both depths. The interpreter and compiler share
# paths, so order by the set of (mode, program) pairs touching each symbol.
# Keep the interpreter-only startup spans independent of JIT compilation.
profile_runtime() {
    local profile="$start/runtime/run-$1-${program##*/}.out" output=$2
    shift 2
    env -i PATH="$PATH" ${VALGRIND_LIB:+VALGRIND_LIB="$VALGRIND_LIB"} HOME="$start/home" \
        valgrind --tool=cachegrind --cache-sim=no --demangle=no --smc-check=all \
        --cachegrind-out-file="$profile" "$start/bin/quench" "$@" \
        >"$output" 2>"$profile.log" || { cat "$profile.log" >&2; exit 1; }
    [[ -s $profile ]] || { echo "missing runtime profile: $profile" >&2; exit 1; }
}
programs=(tools/layout-corpus/rt-*.lua)
run_order="$work/lua-run.order"
if [[ $training == --runtime-only ]]; then
    # These standalone hosts need no package installation. The Wasm host
    # checks its GCD result and exercises the combined CLI's module loader.
    programs+=(tools/layout-corpus/rt-{async,gc,scopes,scopes-wasm,wasm}.js)
    run_order="$work/runtime.order"
fi
for program in "${programs[@]}"; do
    layout_modes "$start" profile_runtime "$program"
    case ${program##*/} in
        rt-scopes*) printf "86016\n" | cmp - "$start/default.stdout" ;;
    esac
done
"$symbols" "$start/bin/quench" "$run_order" --sets "$start/runtime"/run-*.out
if [[ $training == --lua-run-only || $training == --runtime-only ]]; then
    source tools/lib/layout-symbols.sh
    grep -qx quench_lua_start_text_end "$order"
    if [[ $extend == true ]]; then
        cat "$order"
        layout_symbols "" "$run_order"
    else
        sed '/^quench_lua_start_text_end$/q' "$order"
        layout_symbols "" "$run_order"
        sed '1,/^quench_lua_start_text_end$/d' "$order"
    fi | awk '!seen[$0]++' >"$work/order"
    mv "$work/order" "$order"
    tools/check-link-order.sh "$binary" "$order" 0
    exit
fi
if [ "$training" = --lua-only ]; then
    # Recover the two overlapping startup sets from their marks. The combined
    # CLI has entry points absent from a standalone link, so keep their membership.
    sed '/^quench_start_text_end$/q' "$order" >"$work/start.order"
    sed -n '/^quench_interpreter_start_text_begin$/,$p' "$work/start.order" >"$work/interpreter.order"
    sed -n '/^quench_lua_start_text_begin$/,/^quench_lua_start_text_end$/p' "$order" >"$work/previous-lua.order"
else
: >"$work/previous-lua.order"
# Keep the ambiguous .js entry independent of the build directory's package
# scope. It exercises syntax detection alongside the two explicit loaders.
printf '{}\n' >"$start/package.json"
# A closed program replaces the process with its image. Cachegrind never
# flushes on exec, so dump the compiler's work at the handoff. If the engine
# runs the program itself, Callgrind writes the profile at normal exit.
profile_default_start() {
    local entry=$1 state=$2 profile="$start/profiles/$2-$1.out"
    start_run "$entry" env XDG_CACHE_HOME="$start/cache-$entry" \
        valgrind --tool=callgrind --dump-before=execve --demangle=no --smc-check=all \
        --callgrind-out-file="$profile" "$start/bin/quench" 2>/dev/null
    if [ -s "$profile.1" ]; then mv "$profile.1" "$profile"; fi
    [ -s "$profile" ] || { echo "missing $state startup profile for $entry" >&2; exit 1; }
}
for entry in hello.cjs hello.mjs hello.js; do
    printf 'console.log(1, "ready")\n' >"$start/$entry"
    profile_default_start "$entry" cold
    profile_default_start "$entry" warm
    start_run "$entry" "$start/bin/quench" --no-jit
    profile="$start/profiles/no-jit-$entry.out"
    start_run "$entry" valgrind --tool=cachegrind --cache-sim=no --demangle=no --smc-check=all \
        --cachegrind-out-file="$profile" "$start/bin/quench" --no-jit 2>/dev/null
    [ -s "$profile" ] || { echo "missing startup profile: $profile" >&2; exit 1; }
done
"$symbols" "$start/bin/quench" "$work/start.order" --sets "$start/profiles"/*.out
"$symbols" "$start/bin/quench" "$work/interpreter.order" --sets "$start/profiles"/no-jit-*.out
fi
# The Lua start's code (between the Lua marks): every function a Lua start executes under --no-jit.
# A single text argument streams bytes directly. Multiple arguments take
# the conversion path. Keep both implementations in the startup span.
cp tools/layout-corpus/hello.lua "$start/hello.lua"
start_run hello.lua valgrind --tool=cachegrind --cache-sim=no --demangle=no --smc-check=all \
    --cachegrind-out-file="$start/lua.out" "$start/bin/quench" --no-jit 2>/dev/null
"$symbols" "$start/bin/quench" "$work/current-lua.order" --sets "$start/lua.out"
cat "$work/previous-lua.order" "$work/current-lua.order" >"$work/lua.order"
if [[ $training != --lua-only ]]; then
    write_hello_wasm "$start/hello.wasm"
    env -i PATH="$PATH" HOME="$start/home" \
        "$start/bin/quench" --no-jit --invoke=main "$start/hello.wasm" | cmp - <(printf '42\n')
    env -i PATH="$PATH" ${VALGRIND_LIB:+VALGRIND_LIB="$VALGRIND_LIB"} HOME="$start/home" \
        valgrind --tool=cachegrind --cache-sim=no --demangle=no --smc-check=all \
        --cachegrind-out-file="$start/wasm.out" "$start/bin/quench" --no-jit --invoke=main "$start/hello.wasm" >/dev/null 2>&1
    [ -s "$start/wasm.out" ] || { echo "missing wasm startup profile" >&2; exit 1; }
    "$symbols" "$start/bin/quench" "$work/wasm.order" --sets "$start/wasm.out"
else
    : >"$work/wasm.order"
fi
# Match the embedding's own symbol table before unifying names across links.
if [[ $# == 2 ]]; then
    host=$(realpath "$2")
else
    cargo build "${LAYOUT_HOST[@]}"
    host="$target/$LAYOUT_PROFILE/examples/primitive_probe"
fi
profile_embedding() {
    local profile="$start/embedding/$1-${2##*/}.out"
    shift
    env -i PATH="$PATH" ${VALGRIND_LIB:+VALGRIND_LIB="$VALGRIND_LIB"} HOME="$start/home" \
        valgrind --tool=cachegrind --cache-sim=no --demangle=no --cachegrind-out-file="$profile" \
        "$host" "$@" >/dev/null 2>&1
}
profile_entry() { profile_embedding host "$@"; }
profile_run() { profile_embedding run "$@"; }
layout_embedding "$host" profile_entry profile_run
"$symbols" "$host" "$work/host-run.order" --sets "$start/embedding"/run-*.out
"$symbols" "$host" "$work/host.order" --sets "$start/embedding"/host-*.out
# Crate hashes move with dependencies and features: the order names functions without them
# (tools/ordered-ld/cc resolves them in each link).
source tools/lib/layout-symbols.sh
unhash() { layout_symbols "" "$@" | { grep -v '^quench_[a-z_]*start_text_' || true; } | awk '!seen[$0]++'; }
for set in start interpreter lua wasm lua-run host; do unhash "$work/$set.order" >"$work/$set.names"; done
# Each start's span (its marks in `host::start_text`) is one run of the order: the block holds the code
# only the JIT's JavaScript start runs, then what the interpreter's runs and no Lua start does, then
# what both run; after the block, the code only a Lua start runs, then a Lua program's.
only() { grep -vxFf "$2" "$1" || true; }
# Restrict the embedding's guest-set order to a span without crossing its markers.
host_order() { grep -xFf "$1" "$work/host.names" || [[ $? == 1 ]]; }
host_last() { only "$1" "$work/host.names"; host_order "$1"; }
{
    echo quench_start_text_begin
    only "$work/start.names" "$work/interpreter.names" | { grep -vxFf "$work/lua.names" || true; }
    echo quench_interpreter_start_text_begin
    # At the edge of the JS-only span, cluster paths also used after Lua
    # startup. Both starts retain their contiguous spans, and the shared
    # paths no longer bring unrelated JS bootstrap pages into the run.
    only "$work/interpreter.names" "$work/lua.names" >"$work/js-only.names"
    # Within the JS-only span, pack embedding users against the shared edge.
    # The host order already groups functions by their exact set of guests.
    only "$work/js-only.names" "$work/lua-run.names" >"$work/js-private.names"
    host_last "$work/js-private.names"
    grep -xFf "$work/lua-run.names" "$work/js-only.names" >"$work/js-run.names" || true
    host_last "$work/js-run.names"
    echo quench_lua_start_text_begin
    grep -xFf "$work/lua.names" "$work/start.names" >"$work/common.names" || true
    host_order "$work/common.names"
    only "$work/common.names" "$work/host.names"
    echo quench_start_text_end
    only "$work/lua.names" "$work/start.names" >"$work/lua-only.names"
    host_last "$work/lua-only.names"
    echo quench_lua_start_text_end
    cat "$work/wasm.names"
    # Common API paths first, then the remaining standalone and embedding
    # paths. Keep previously trained symbols that this build did not reach.
    host_order "$work/lua-run.names"
    cat "$work/lua-run.names" "$work/host.names"
    # Additional embedding operations fill the next span. Their overlap
    # with startup must not displace a function from its first-touch group.
    unhash "$work/host-run.order"
    unhash "$work/hashed.order"
} | awk '!seen[$0]++' >"$work/order"
fi

# Lay the order out by residency lifetime (phase-order): each corpus program, a hello per
# front end and both modes, profiled across the runtime's phase ends, so each phase end
# (`quench_runtime::host::phase_end`) releases one contiguous tail of the text.
phases="$work/phases"
rm -rf "$phases"
mkdir -p "$phases/profiles" "$phases/secondary-profiles" "$phases/programs"
printf 'console.log("hi")\n' >"$phases/programs/hello.js"
printf '{}\n' >"$phases/programs/package.json"
cp tools/layout-corpus/hello.lua "$phases/programs/"
mkdir -p "$phases/programs/rt"
cp tools/layout-corpus/rt-*.lua "$phases/programs/rt/"
if [[ $training != --lua-only ]]; then
    cp tools/layout-corpus/rt-{async,gc,scopes}.js "$phases/programs/rt/"
fi
cargo build "${LAYOUT_TOOLS[@]}" -p quench-symbols --bin phase-order >/dev/null
export binary corpus phases
export QUENCH_LAYOUT_NODE_MODULES="${QUENCH_LAYOUT_NODE_MODULES:-$packages/node_modules}"
if [[ -n ${QUENCH_STARTUP_SNAPSHOT:-} ]]; then
    export QUENCH_STARTUP_SNAPSHOT
fi
phase_profile() {
    local script=$1 outdir=${2:-$phases/secondary-profiles} mode home
    shift $(( $# >= 2 ? 2 : $# ))
    for mode in no-jit default; do
        local flags=(--no-jit)
        [ "$mode" = default ] && flags=()
        flags+=("$@")
        home="$phases/homes/$mode-${script##*/}"
        mkdir -p "$home"
        (cd "${script%/*}" && env -i PATH="$PATH" ${VALGRIND_LIB:+VALGRIND_LIB="$VALGRIND_LIB"} ${QUENCH_STARTUP_SNAPSHOT:+QUENCH_STARTUP_SNAPSHOT="$QUENCH_STARTUP_SNAPSHOT"} HOME="$home" QUENCH_LAYOUT_NODE_MODULES="$QUENCH_LAYOUT_NODE_MODULES" \
            timeout 900 valgrind --tool=callgrind --demangle=no --smc-check=all \
            --dump-before=quench_pages_registered --dump-before=quench_program_prepared --dump-before=quench_realm_built --dump-before=quench_boot_done --dump-before=quench_entry_compiled \
            --callgrind-out-file="$outdir/$mode-${script##*/}.out" "$binary" "${flags[@]}" "$script" >/dev/null 2>&1 || true)
    done
}
export -f phase_profile
{
    printf '%s %s\n' "$phases/programs/hello.js" "$phases/profiles"
    printf '%s %s\n' "$phases/programs/hello.lua" "$phases/profiles"
    ls "$phases/programs/rt"/* | xargs -I{} printf '%s %s\n' "{}" "$phases/secondary-profiles"
    if [ -d "$corpus" ]; then ls "$corpus"/*.js "$corpus"/*.cjs | xargs -I{} printf '%s %s\n' "{}" "$phases/secondary-profiles"; fi
} | xargs -P "$(nproc)" -L1 bash -c 'phase_profile "$1" "$2"' _
if [[ $training != --lua-only ]]; then
    mkdir -p "$phases/wasm"
    write_hello_wasm "$phases/wasm/hello.wasm"
    phase_profile "$phases/wasm/hello.wasm" "$phases/profiles" --invoke=main
    phase_profile "$PWD/tools/layout-corpus/rt-wasm.js" "$phases/secondary-profiles"
    phase_profile "$PWD/tools/layout-corpus/rt-scopes-wasm.js" "$phases/secondary-profiles"
fi
secondary_profiles=()
phase_all_parts=()
shopt -s nullglob
secondary_profiles=("$phases/secondary-profiles"/*.out)
phase_all_parts=("$phases/profiles"/*.out* "$phases/secondary-profiles"/*.out*)
shopt -u nullglob
if (( ${#phase_all_parts[@]} )); then
    source tools/lib/layout-symbols.sh
    "$symbols" "$binary" "$work/phase-seen.order" --sets "${phase_all_parts[@]}"
    { cat "$work/order"; layout_symbols "" "$work/phase-seen.order"; } | awk '!seen[$0]++' >"$work/order.merged"
    mv "$work/order.merged" "$work/order"
fi
if (( ${#secondary_profiles[@]} )); then
    "$LAYOUT_ROOT/$LAYOUT_PROFILE/phase-order" "$work/order" "$work/phased.order" "$phases/profiles"/*.out -- "${secondary_profiles[@]}"
else
    "$LAYOUT_ROOT/$LAYOUT_PROFILE/phase-order" "$work/order" "$work/phased.order" "$phases/profiles"/*.out
fi
mv "$work/phased.order" "$order"
tools/check-link-order.sh "$binary" "$order" 0
