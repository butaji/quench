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

# The indirect functions' resolvers of a static executable: the C runtime's start code calls every
# one (its IRELATIVE relocations) before `main`, so they belong with the start code. An indirect
# function's symbol (type i) holds its resolver's address; the resolver is the function there.
layout_start_resolvers() {
    nm --defined-only "$1" | awk '
        $2 == "i" { resolver[$1] = 1; next }
        ($2 == "t" || $2 == "T") { name[$1] = name[$1] " " $3 }
        END { for (address in resolver) if (address in name) print substr(name[address], 2) }
    ' | tr ' ' '\n' | LC_ALL=C sort -u
}

# Pre-link for the constant data: the map names every input section, and --emit-relocs keeps the
# relocations that say which code and constants reach each one. The executable stays at the output.
layout_project() {
    local map=$1
    shift
    cc "$@" -Wl,--strip-debug,--print-map,--emit-relocs >"$map"
}
