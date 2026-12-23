#!/usr/bin/env python3
"""Writes qc/kernel/lib/ucd-pack.qc: the Unicode data a program needs away from this repository.
Every row keeps the form of the UCD file it comes from, without comments, so ucd.qc reads both the same way.
Run from the repository root after tests/ucd changes; `--check` only compares."""
import re, sys
U = "tests/ucd/unicodetools/data/ucd/17.0.0/"
def rows(name): return [[c.strip() for c in l.split("#")[0].split(";")] for l in open(U + name, encoding="utf-8") if l.split("#")[0].strip()]
h = lambda s: " ".join(f"{int(x, 16):X}" for x in s.split())
span = lambda s: "..".join(f"{int(x, 16):X}" for x in s.split(".."))
data = rows("UnicodeData.txt"); special = rows("SpecialCasing.txt")
case = {r[0]: [r[12], r[13]] for r in data if r[12] or r[13]}
for r in special:
    if not r[4]: case[r[0]] = [r[3], r[1]]
excluded = set()
for r in rows("DerivedNormalizationProps.txt"):
    if r[1] == "Full_Composition_Exclusion":
        a = [int(x, 16) for x in r[0].split("..")]; excluded |= set(range(a[0], a[-1] + 1))
canon = [f"{h(r[0])};{r[3]};{'' if r[5][:1] == '<' else h(r[5])};{'x' if int(r[0], 16) in excluded else ''}" for r in data if r[3] != "0" or (r[5] and r[5][0] != "<")]
packs = {
    "case": [f"{h(c)};{h(u)};{h(l)}" for c, (u, l) in case.items()],
    "canon": canon,
    "compat": [f"{h(r[0])};{h(r[5].split('>')[1])}" for r in data if r[5][:1] == "<"],
    "special": [f"{h(r[0])};{h(r[1])};;{h(r[3])};{r[4]}" for r in special if r[4]],
    "fold": [f"{h(r[0])};{r[1]};{h(r[2])}" for r in rows("CaseFolding.txt") if r[1] in "CS"],
    "core": [f"{span(r[0])};{r[1]}" for r in rows("DerivedCoreProperties.txt") if r[1] in ("Cased", "Case_Ignorable")],
    "gc": [f"{span(r[0])};{r[1]}" for r in rows("extracted/DerivedGeneralCategory.txt")],
    "gc-names": [";".join(r) for r in rows("PropertyValueAliases.txt") if r[0] == "gc"],
}
assert not any('"' in l or "\\" in l for ls in packs.values() for l in ls)
out = "".join(f'(define (UCD-{k.upper()}) "' + "\\n".join(ls) + '")\n' for k, ls in packs.items())
path = "qc/kernel/lib/ucd-pack.qc"
if "--check" in sys.argv: sys.exit(0 if open(path).read() == out else f"{path} is not what tests/ucd-pack.py writes")
open(path, "w").write(out); print({k: sum(map(len, ls)) + len(ls) for k, ls in packs.items()})
