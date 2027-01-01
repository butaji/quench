#!/bin/sh
# Standalone migration check on Linux x86-64. Never touch the production compiler.
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo=$(CDPATH= cd -- "$here/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
step=${1:-all}
case "$step:$#" in
    prepare:2) timeout 55 "$here/build.sh" "$repo" "$2"; exit ;;
    all:0) upstream="$work/upstream"; timeout 55 "$here/build.sh" "$repo" "$upstream" ;;
    manual:2|layouts:2|roots:2|lexer:2|parser:2|cli:2|inventory:2|expand:2|runtime:2) upstream=$(realpath "$2") ;;
    *) echo "usage: $0 [prepare|manual|layouts|roots|lexer|parser|cli|inventory|expand|runtime DIRECTORY]" >&2; exit 2 ;;
esac
qx=${QX:-$repo/target/qx}
if [ ! -x "$qx" ]; then
    echo "Build target/qx first with sh tests/run.sh or set QX to a built minimal qx." >&2
    exit 1
fi
qx=$(realpath "$qx")
cd "$upstream"
sha256sum --quiet -c inputs.sha256
unset RUN
expand() {
    EXPAND=$1 ENTRY="(list $2)" timeout 30 target/release/qx
}
names() {
    python3 -B "$here/probe.py" names "qc/kernel/$1.qc"
}
cp -R "$here/qc" "$work/"
for d in "$repo"/qc/*; do ln -s "$d" "$work/qc/"; done
if [ "$step" = roots ]; then
    EXPAND=js-parser ENTRY='(define obs-name tkind) (list tok-first js-src tsrc tkind theld obs-name)' \
        timeout 20 target/release/qx > "$work/roots.exp"
    expand qc/kernel/lib/weak.qc "wt-blank wt-fill wt-val wt-key wt-cap" > "$work/weak.exp"
    python3 -B "$here/roots.py" "$work/roots.exp" "$work/weak.exp" > "$work/qc/root-data.qc"
    cd "$work"
    timeout 25 "$qx" roots.qc roots
    timeout 5 ./roots
    echo "Root and collection checks passed"
    exit
fi
if [ "$step" = expand ] || [ "$step" = layouts ] || [ "$step" = manual ]; then
    surface="$upstream"
    if [ "$step" != expand ]; then
        sha256sum --quiet -c linked.sha256
        surface="$work/surface"
        python3 -B "$here/layouts.py" overlay "$surface"
    fi
    extract() (cd "$surface"; timeout 30 "$upstream/target/release/qx")
    EXPAND=js-parser ENTRY="$(cat "$here/statements.qc")" extract > "$work/parser.exp"
    # The kernel already has tree-names for modules. Keep qx's requested
    # builtin analysis distinct from that binding.
    EXPAND=js ENTRY="$(sed -e 's/(define (tree-names /(define (import-names /' \
                           -e 's/(define (plain-name? /(define (direct-name? /' qc/qx/js-names.qc
                       cat "$here/execute.qc")" extract > "$work/execute.exp"
    if [ "$step" != expand ]; then
        timeout 35 python3 -B "$here/$step.py" verify "$work/parser.exp" "$work/execute.exp"
        exit
    fi
    timeout 35 python3 -B "$here/runtime.py" "$work/parser.exp" "$work/execute.exp" > "$work/full.qc"
    mv "$work/full.qc" full.qc
    sha256sum full.qc inputs.sha256 "$here/runtime.py" "$here/lower.py" "$here/execute.qc" "$here/statements.qc" > linked.sha256
    echo "Linked experimental parser and runtime in $upstream/full.qc"
    exit
fi
if [ "$step" = runtime ]; then
    sha256sum --quiet -c linked.sha256
    cd "$work"
    timeout 12 "$here/execute-check.sh" "$repo/target/quench"
    echo "Execution checks passed"
    exit
fi
if [ "$step" = inventory ]; then
    expand js "js-ready js-script-by js-loop js-unit" > "$work/runtime.exp"
    python3 -B "$here/inventory.py" "$work/runtime.exp"
    # These kernel files already contain core let bindings.
    {
        echo '(let ('
        cat qc/kernel/layout.qc qc/kernel/shape.qc
        ends=
        printf ') '
        for key in ROOT ROOT-INSIDE INNER slot-first shape-root shape-count slot-next shape-add shape-slot shape-replaced; do
            printf '(%%cons %s ' "$key"
            ends=")$ends"
        done
        printf '(quote ())%s)\n' "$ends"
    } > "$work/shapes.exp"
    cd "$work"
    python3 "$here/lower.py" shapes.exp > qc/shapes.qc
    timeout 15 "$qx" memory-check.qc memory-check
    QC_IMPORT_PROBE=ok timeout 5 ./memory-check
    timeout 30 "$qx" shape-check.qc shapes
    timeout 5 ./shapes
    echo 'Shape checks passed'
    exit
fi
if [ "$step" = all ] || [ "$step" = lexer ]; then
    expand js-parser "src-of tkind tword theld tstart tend tprev tmore trank tsrc $(names syntax/js-lex) $(names lib/utf)" > "$work/syntax.exp"
    expand qc/kernel/lib/calendar.qc "md-day-of $(names lib/calendar)" > "$work/calendar.exp"
    python3 -B "$here/oracle.py" > "$work/qc/oracle.qc"
    (
        cd "$work"
        python3 "$here/lower.py" syntax.exp calendar.exp > qc/import.qc
        timeout 35 "$qx" driver.qc check
        timeout 5 ./check
    )
    if [ "$step" = lexer ]; then exit 0; fi
fi
EXPAND=js-parser ENTRY=js-parse-whole timeout 20 target/release/qx > "$work/parser.exp"
if [ "$step" != cli ]; then
    EXPAND=js ENTRY="$(cat "$here/numeric.qc")" timeout 30 target/release/qx > "$work/numeric.exp"
    python3 -B "$here/trees.py" > "$work/qc/trees-check.qc"
    (
        cd "$work"
        # A callback requiring resumption cannot be represented by an unwinding catch.
        echo '(let ((resume (fn (x) (reset (shift k (k x)))))) resume)' > resume.exp
        if python3 "$here/lower.py" resume.exp > reject.qc 2> reason; then
            echo "resumable shift accepted" >&2
            exit 1
        fi
        test ! -s reject.qc
        grep 'resumable continuation' reason
        python3 "$here/lower.py" parser.exp numeric.exp "$here/closures.exp" > qc/parser.qc
        timeout 45 "$qx" trees.qc trees
        timeout 5 ./trees
        echo 'Parser, closed arithmetic and closure checks passed'
    )
fi
if [ "$step" = cli ] || [ -n "${SYNTAX_CLI:-}" ]; then
    case "${SYNTAX_CLI:-}" in /*) ;; *) echo 'Set SYNTAX_CLI to an absolute path.' >&2; exit 2 ;; esac
    cd "$work"
    python3 "$here/lower.py" parser.exp > qc/parser.qc
    timeout 45 "$qx" parser-cli.qc "$SYNTAX_CLI"
    # Accumulating long non-decimal BigInts builds many temporary digit lists.
    python3 -c 'print("0x" + "f" * 600 + "n;")' > long.js
    timeout 5 "$SYNTAX_CLI" script < long.js
    echo 'export const x = 1;' | timeout 5 "$SYNTAX_CLI" module
    echo 'CLI checks passed'
fi
