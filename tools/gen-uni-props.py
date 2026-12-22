#!/usr/bin/env python3
"""Generate qc/kernel/lib/uni-data.qc: the Unicode property tables of the RegExp \\p{...} escapes.

Source: the Unicode Character Database as perl ships it (offline, no network): To/Gc.pl, To/Sc.pl and To/Scx.pl
under UNICORE (default: the system perl's unicore directory). Each table is a flat list of inclusive code point
ranges (lo hi lo hi ...), sorted, keyed by the canonical value name. Unassigned code points, which the files leave
to their default value, are the complement of the listed ones.

Usage: python3 tools/gen-uni-props.py [UNICORE] > qc/kernel/lib/uni-data.qc
"""
import re
import sys

MAX_CP = 0x10FFFF
ENTRIES_PER_LINE = 6
DEFAULT_UNICORE = "/usr/share/perl/5.38.2/unicore"

# General_Category values: a short name's long alias, and the unions of the two-letter and one-letter groups.
GC_LONG = {
    "Cc": ["Control", "cntrl"], "Cf": ["Format"], "Cn": ["Unassigned"], "Co": ["Private_Use"],
    "Cs": ["Surrogate"], "Lu": ["Uppercase_Letter"], "Ll": ["Lowercase_Letter"], "Lt": ["Titlecase_Letter"],
    "Lm": ["Modifier_Letter"], "Lo": ["Other_Letter"], "Mn": ["Nonspacing_Mark"], "Mc": ["Spacing_Mark"],
    "Me": ["Enclosing_Mark"], "Nd": ["Decimal_Number", "digit"], "Nl": ["Letter_Number"], "No": ["Other_Number"],
    "Pc": ["Connector_Punctuation"], "Pd": ["Dash_Punctuation"], "Ps": ["Open_Punctuation"],
    "Pe": ["Close_Punctuation"], "Pi": ["Initial_Punctuation"], "Pf": ["Final_Punctuation"],
    "Po": ["Other_Punctuation"], "Sm": ["Math_Symbol"], "Sc": ["Currency_Symbol"], "Sk": ["Modifier_Symbol"],
    "So": ["Other_Symbol"], "Zs": ["Space_Separator"], "Zl": ["Line_Separator"], "Zp": ["Paragraph_Separator"],
    "L": ["Letter"], "M": ["Mark", "Combining_Mark"], "N": ["Number"], "P": ["Punctuation", "punct"],
    "S": ["Symbol"], "Z": ["Separator"], "C": ["Other"], "LC": ["Cased_Letter"],
}
GC_UNIONS = {
    "L": ["Lu", "Ll", "Lt", "Lm", "Lo"], "LC": ["Lu", "Ll", "Lt"], "M": ["Mn", "Mc", "Me"], "N": ["Nd", "Nl", "No"],
    "P": ["Pc", "Pd", "Ps", "Pe", "Pi", "Pf", "Po"], "S": ["Sm", "Sc", "Sk", "So"], "Z": ["Zs", "Zl", "Zp"],
    "C": ["Cc", "Cf", "Cs", "Co", "Cn"],
}
# Short codes whose long name is not in the table above, and the script codes the four-letter aliases map from.
SC_CODES = {"Qaai": "Inherited", "Qaac": "Coptic", "Zinh": "Inherited", "Zyyy": "Common", "Zzzz": "Unknown"}


def read_table(path):
    """(value, lo, hi) rows of a perl mapping file, in file order."""
    rows = []
    inside = False
    with open(path, encoding="utf-8") as f:
        for line in f:
            line = line.rstrip("\n")
            if line.startswith("return <<"):
                inside = True
                continue
            if line == "END":
                break
            if not inside or not line:
                continue
            start, end, value = (line.split("\t") + ["", ""])[:3]
            lo = int(start, 16)
            hi = int(end, 16) if end else lo
            rows.append((value, lo, hi))
    return rows


def ranges_of(rows, keep):
    """Merged sorted ranges of the code points whose value satisfies keep(value)."""
    out = []
    for value, lo, hi in sorted(rows, key=lambda r: r[1]):
        if not keep(value):
            continue
        if out and out[-1][1] + 1 >= lo:
            out[-1][1] = max(out[-1][1], hi)
        else:
            out.append([lo, hi])
    return out


def complement(rs):
    out, nxt = [], 0
    for lo, hi in rs:
        if lo > nxt:
            out.append([nxt, lo - 1])
        nxt = hi + 1
    if nxt <= MAX_CP:
        out.append([nxt, MAX_CP])
    return out


def union(*rss):
    pairs = sorted(p for rs in rss for p in rs)
    out = []
    for lo, hi in pairs:
        if out and out[-1][1] + 1 >= lo:
            out[-1][1] = max(out[-1][1], hi)
        else:
            out.append([lo, hi])
    return out


def flat(rs):
    return " ".join(str(x) for lo_hi in rs for x in lo_hi)


def gc_tables(unicore):
    rows = read_table(f"{unicore}/To/Gc.pl")
    names = sorted({v for v, _, _ in rows})
    tables = {}
    for name in names:
        tables[name] = ranges_of(rows, lambda v, n=name: v == n)
    tables["Cn"] = complement(union(*[tables[n] for n in tables]))
    for group, members in GC_UNIONS.items():
        tables[group] = union(*[tables[m] for m in members])
    return tables


def sc_tables(unicore):
    rows = read_table(f"{unicore}/To/Sc.pl")
    tables = {name: ranges_of(rows, lambda v, n=name: v == n) for name in {v for v, _, _ in rows}}
    tables["Unknown"] = complement(union(*tables.values()))
    return tables


def scx_tables(unicore, sc):
    """Script_Extensions: the listed scripts of a code point, else its Script (the file lists the others)."""
    rows = read_table(f"{unicore}/To/Scx.pl")
    listed = {}
    for value, lo, hi in rows:
        for cp in range(lo, hi + 1):
            listed[cp] = value.split()
    sc_rows = [(name, lo, hi) for name, rs in sc.items() for lo, hi in rs]
    scx_names = {}
    for name, lo, hi in sc_rows:
        for cp in range(lo, hi + 1):
            if cp not in listed:
                scx_names.setdefault(cp, [name])
    for cp, names in listed.items():
        scx_names[cp] = names
    out = {}
    for cp in sorted(scx_names):
        for name in scx_names[cp]:
            rs = out.setdefault(name, [])
            if rs and rs[-1][1] + 1 >= cp:
                rs[-1][1] = cp
            else:
                rs.append([cp, cp])
    return out


def short_aliases():
    """Long General_Category names and four-letter script codes, as (alias . canonical) pairs."""
    pairs = []
    for short, longs in GC_LONG.items():
        for name in [short] + longs:
            pairs.append((name, short))
    return pairs


def script_aliases(sc_names, path):
    """Four-letter script codes of the validation list of js-regex-class.qc, each with its long name."""
    text = open(path, encoding="utf-8").read()
    block = re.search(r"\(define \(rx-sc\? x\) \(case x \(\((.*?)\) 1\)", text).group(1)
    toks = block.split()
    pairs = []
    for i, tok in enumerate(toks):
        if re.fullmatch(r"[A-Z][a-z]{3}", tok) and i + 1 < len(toks) and toks[i + 1] in sc_names:
            pairs.append((tok, toks[i + 1]))
    for code, long_name in SC_CODES.items():
        if long_name in sc_names:
            pairs.append((code, long_name))
    return pairs


def wrap(items, per_line=ENTRIES_PER_LINE):
    for i in range(0, len(items), per_line):
        print("  " + " ".join(items[i:i + per_line]))


def emit_ranges(var, table):
    print(f"(define {var} (quote (")
    wrap([f"({name} {flat(table[name])})" for name in sorted(table)])
    print(")))")


def emit_pairs(var, pairs):
    print(f"(define {var} (quote (")
    wrap([f"({alias} {canon})" for alias, canon in sorted(set(pairs))])
    print(")))")


def main():
    unicore = sys.argv[1] if len(sys.argv) > 1 else DEFAULT_UNICORE
    repo = __file__.rsplit("/tools/", 1)[0]
    gc = gc_tables(unicore)
    sc = sc_tables(unicore)
    scx = scx_tables(unicore, sc)
    print("; qc/kernel/lib/uni-data.qc: the Unicode property tables of the RegExp \\p{...} escapes, generated by")
    print("; tools/gen-uni-props.py from the Unicode Character Database of the system perl (unicore). Each table is")
    print("; a list (NAME LO HI LO HI ...) of sorted inclusive code point ranges; uni-block builds the block that the")
    print("; matcher searches by bisection (uni-in?). The alias lists map every accepted name to its table's name.")
    emit_ranges("UNI-GC-RANGES", gc)
    emit_ranges("UNI-SC-RANGES", sc)
    emit_ranges("UNI-SCX-RANGES", scx)
    emit_pairs("UNI-GC-ALIASES", short_aliases())
    emit_pairs("UNI-SC-ALIASES", script_aliases(set(sc), f"{repo}/qc/kernel/syntax/js-regex-class.qc"))


if __name__ == "__main__":
    main()
