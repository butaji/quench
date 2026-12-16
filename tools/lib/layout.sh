# Sourced by tools/link-order.sh and tools/bolt-layout.sh: the training corpus both orders are laid out from, so
# they train on the same programs. Callers cd to the repository root first.

# Node library modules the corpus compiles without running them: large modules whose parser, analysis and code
# generation paths a short script's own compilation does not reach.
COMPILE_ONLY_MODULES=(
    path _http_server _http_outgoing repl buffer fs net internal/modules/esm/loader
    internal/modules/cjs/loader internal/util/inspect internal/readline/interface
    internal/dtls/dtls internal/http2/core internal/url internal/crypto/webcrypto
    internal/crypto/keys
)

# layout_copy_corpus DIR: the interpreter curriculum, the numbered micros, the compile-only modules and the
# package workloads, copied into the empty DIR. The scripts load as CommonJS, as a script outside a package scope does.
layout_copy_corpus() {
    local corpus=$1 index=0 module micro
    printf '{"type": "commonjs"}\n' >"$corpus/package.json"
    printf 'console.log(1)\n' >"$corpus/000-print.cjs"
    cp quench-bench/deegen-curriculum/[0-9]*.js "$corpus/"
    cp quench-bench/micros/payload.js "$corpus/micro-payload.js"
    for micro in quench-bench/micros/[0-9]*.js; do cp "$micro" "$corpus/micro-$(basename "$micro")"; done
    for module in "${COMPILE_ONLY_MODULES[@]}"; do
        index=$((index + 1))
        [ -f "tests/node/lib/$module.js" ] || continue
        {
            printf '// compile-only corpus entry from tests/node/lib/%s.js\nfunction __compileOnly() {\n' "$module"
            cat "tests/node/lib/$module.js"
            printf '\n}\nconsole.log(typeof __compileOnly);\n'
        } >"$corpus/$(printf 'c-compile-%02d.js' "$index")"
    done
    cp tools/layout-corpus/rt-*.js tools/layout-corpus/npm-*.js "$corpus/"
}

# layout_install_packages DIR: the packages the npm workloads run on, installed from the lock file into the empty DIR.
layout_install_packages() {
    local dir=$1
    rm -rf "$dir"
    mkdir -p "$dir"
    cp tools/layout-corpus/package.json tools/layout-corpus/package-lock.json "$dir/"
    (cd "$dir" && npm ci --ignore-scripts --no-audit --no-fund --silent)
}

# Keep the traced image, its map and the embedding on the same profile.
# The measurement build links the default stencil layers, including for --no-jit.
LAYOUT_PROFILE=${QUENCH_LAYOUT_PROFILE:-experiment}
LAYOUT_BUILD=(--locked --profile "$LAYOUT_PROFILE")
case "$LAYOUT_PROFILE" in
    experiment) LAYOUT_FEATURES=(--no-default-features --features layers,lane,native-execution) ;;
    measure) LAYOUT_FEATURES=() ;;
    *) echo "unsupported layout profile: $LAYOUT_PROFILE" >&2; exit 2 ;;
esac
LAYOUT_FEATURES+=(--features quench-runtime/source,quench-layers/intl,quench-layers/wasm)
# A cross build runs the profilers on the build machine and trains the
# executable it will actually ship. Keep its orders out of the native tree.
LAYOUT_TOOLS=("${LAYOUT_BUILD[@]}")
LAYOUT_ROOT="${CARGO_TARGET_DIR:-$PWD/target}"
LAYOUT_DIR="$LAYOUT_ROOT"
LAYOUT_ORDER=crates/quench/link/x86_64-linux.order
LAYOUT_DATA=crates/quench/link/x86_64-linux.ld
if [[ -n ${QUENCH_LAYOUT_TARGET:-} ]]; then
    LAYOUT_BUILD+=(--target "$QUENCH_LAYOUT_TARGET")
    LAYOUT_DIR="$LAYOUT_ROOT/$QUENCH_LAYOUT_TARGET"
    LAYOUT_ORDER="$LAYOUT_DIR/$LAYOUT_PROFILE/runtime.order"
    LAYOUT_DATA="$LAYOUT_DIR/$LAYOUT_PROFILE/runtime.ld"
fi
LAYOUT_HOST=("${LAYOUT_BUILD[@]}" -p quench-lua --example primitive_probe "${LAYOUT_FEATURES[@]}")

# Check each guest against an independent answer before adding any trace.
layout_example() {
    local host=$1 visit=$2 expected=$3 actual
    shift 3
    actual=$("$host" "$@") || return 1
    if [[ "$actual" != "$expected" ]]; then
        echo "layout fixture $* returned '$actual', expected '$expected'" >&2
        return 1
    fi
    "$visit" "$@"
}

# The text trainer separates entry and execution. Data traces use one visitor
# to keep the combined first-touch order across both kinds of work.
layout_embedding() {
    local host=$1 visit=$2 run=${3:-$2} guest
    for guest in lua js wat; do
        layout_example "$host" "$visit" 21 "tools/layout-corpus/embedding/gcd.$guest" 462 1071 || return 1
        layout_example "$host" "$run" 116144 "tools/layout-corpus/embedding/energy.$guest" 7 32 || return 1
        layout_example "$host" "$run" 959 "tools/layout-corpus/embedding/pyramid.$guest" 4 17 || return 1
    done
}

# Capture each link map with its image before another Cargo invocation can
# replace the executable. Both layout projections consume the same pair.
layout_capture() {
    local destination=$1 artifact=$2
    shift 2
    cargo rustc "$@" -- -C "link-arg=-Wl,-Map=$destination.map"
    cp "$LAYOUT_DIR/$LAYOUT_PROFILE/$artifact" "$destination"
}

layout_capture_pair() {
    local dir=$1
    layout_capture "$dir/quench-lua" quench-lua "${LAYOUT_BUILD[@]}" \
        -p quench-lua --bin quench-lua "${LAYOUT_FEATURES[@]}"
    layout_capture "$dir/primitive_probe" examples/primitive_probe "${LAYOUT_HOST[@]}"
}

# A visitor streams its profile to stdout or a file and writes the guest's
# output to the supplied path. Compare only the guest output across modes.
layout_modes() {
    local dir=$1 visit=$2 mode flags
    shift 2
    for mode in no-jit default; do
        flags=()
        if [[ $mode == no-jit ]]; then flags=(--no-jit); fi
        "$visit" "$mode" "$dir/$mode.stdout" "${flags[@]}" "$@"
    done
    cmp "$dir/no-jit.stdout" "$dir/default.stdout" >&2 || {
        echo "layout training modes disagree on $1" >&2
        return 1
    }
}
