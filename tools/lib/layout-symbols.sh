# Training and coverage read stable names. With a rank file, emit the
# corresponding ELF names for this exact link, including LLVM promotions.
layout_symbols() {
    local ranks=$1
    shift
    awk -v ranks="$ranks" '
        NF {
            key = $NF
            gsub(/Cs[0-9A-Za-z]+_/, "Cs_", key)
            sub(/\.llvm\.[0-9]+$/, "", key)
            if (!ranks) print key
            else if (FILENAME == ranks) {
                if (!(key in rank)) rank[key] = ++count
            } else if (key in rank) print rank[key], $NF
        }
    ' "$@"
}

# Linkers expand a name to all local copies. Feeding each name once
# also lets BOLT number its local functions once in symbol-table order.
layout_resolve() {
    nm --no-sort --defined-only --just-symbols "$1" |
        layout_symbols "$2" "$2" - | LC_ALL=C sort -u -k1,1n -k2,2 | cut -d' ' -f2-
}

# Derive this link's data layout from LLD's live sections. Keep any caller
# map for the final link, which also applies the resolved function order.
layout_project() {
    local script=$1
    shift
    cc "$@" -Wl,--strip-debug,--print-map |
        "$QUENCH_LAYOUT_PROJECTOR" --project-layout "$script"
}
