#!/usr/bin/env python3
"""Writes qc/kernel/lib/ucd-pack.qc: the Unicode data a program needs away from this repository.
Rows keep the form of the UCD file they come from, without comments; what strings and patterns use most is a table.
Run from the repository root after tests/ucd changes; `--check` only compares."""
import re, sys
U = "tests/ucd/unicodetools/data/ucd/17.0.0/"
def rows(name): return [[c.strip() for c in l.split("#")[0].split(";")] for l in open(U + name, encoding="utf-8") if l.split("#")[0].strip()]
h = lambda s: " ".join(f"{int(x, 16):X}" for x in s.split())
data = rows("UnicodeData.txt"); special = rows("SpecialCasing.txt")
case = {r[0]: [r[12], r[13]] for r in data if r[12] or r[13]}
for r in special:
    if not r[4]: case[r[0]] = [r[3], r[1]]
excluded = set()
for r in rows("DerivedNormalizationProps.txt"):
    if r[1] == "Full_Composition_Exclusion":
        a = [int(x, 16) for x in r[0].split("..")]; excluded |= set(range(a[0], a[-1] + 1))
# Fixed-width rows of code points, four characters each from "0" on (six bits a character), in order of the first: ucd.qc searches them in place.
code = lambda n: "".join(chr(48 + (n >> k & 63)) for k in (18, 12, 6, 0))
codes = lambda text, n: "".join(map(code, ([int(x, 16) for x in text.split()] + [0] * n)[:n]))
table = lambda rows: ["".join(sorted(rows))]
canonical = {r[0]: (int(r[3]), r[5] if r[5][:1] != "<" else "") for r in data if r[3] != "0" or (r[5] and r[5][0] != "<")}
assert all(len(d.split()) < 3 for _, d in canonical.values()) and all(len(x.split()) < 4 for ul in case.values() for x in ul)

# A case is a row "first last step distance" for each run of characters that lie one step apart and move by one distance (plus 65536); what becomes more than one character is a row of its own in a second table.
def runs(field):
    out = []
    for c, to in sorted((int(c, 16), int(ul[field], 16)) for c, ul in case.items() if len(ul[field].split()) == 1):
        r = out[-1] if out else None
        if r and to - c == r[3] and (c - r[1] == r[2] or (r[0] == r[1] and c - r[1] < 3)): r[1], r[2] = c, c - r[1]
        else: out.append([c, c, 1, to - c])
    return ["".join(code(a) + code(z) + code(s) + code(d + 65536) for a, z, s, d in out)]
def many(field): return table(codes(c, 1) + codes(ul[field], 3) for c, ul in case.items() if len(ul[field].split()) > 1)

# Every property that \\p{} can name, one line each, "kind:Name steps": first and last of each span as steps from the number before, five bits a character, the last one below 94.
def among(name): return [(int(a[0], 16), int(a[-1], 16), *r[1:]) for r in rows(name) for a in [r[0].split("..")]]
def merged(xs):
    out = []
    for a, z in sorted(xs):
        if out and a <= out[-1][1] + 1: out[-1] = (out[-1][0], max(z, out[-1][1]))
        else: out.append((a, z))
    return out
def without(xs, ys): cut = {c for a, z in ys for c in range(a, z + 1)}; return merged((c, c) for a, z in xs for c in range(a, z + 1) if c not in cut)
def grouped(recs):
    out = {}
    for a, z, n in recs: out.setdefault(n, []).append((a, z))
    return out
def step(n): return (step5(n >> 5) if n >> 5 else "") + chr(35 + (n & 31))
def step5(n): return (step5(n >> 5) if n >> 5 else "") + chr(94 + (n & 31))
def steps(xs): flat = [c for x in xs for c in x]; return "".join(step(b - a) for a, b in zip([0] + flat, flat))
ALL = [(0, 0x10FFFF)]
gc = grouped(among("extracted/DerivedGeneralCategory.txt"))
gc |= grouped((a, z, k[0]) for k, xs in gc.items() for a, z in xs) | {"LC": gc["Lu"] + gc["Ll"] + gc["Lt"]}
sc = grouped(among("Scripts.txt")); sc["Unknown"] = without(ALL, sum(sc.values(), []))
aliases = [r for r in rows("PropertyValueAliases.txt") if r[0] in ("gc", "sc")]
script = {x: r[2] for r in aliases if r[0] == "sc" for x in r[1:]}
extended = [(a, z, script[n]) for a, z, ns in among("ScriptExtensions.txt") for n in ns.split()]
scx = {k: merged(grouped(extended).get(k, []) + without(xs, [r[:2] for r in extended])) for k, xs in sc.items()}
binary = grouped(r for f in ("PropList", "DerivedCoreProperties", "DerivedNormalizationProps", "extracted/DerivedBinaryProperties", "emoji/emoji-data") for r in among(f + ".txt") if len(r) == 3)
binary |= {"ASCII": [(0, 127)], "Any": ALL, "Assigned": without(ALL, gc["Cn"])}
spans = {f"{kind}:{k}": merged(xs) for kind, t in (("gc", gc), ("sc", sc), ("scx", scx), ("bin", binary)) for k, xs in t.items() if kind != "scx" or merged(xs) != merged(sc[k])}
names = [(r[0], x, r[1 + (r[0] == "sc")]) for r in aliases for x in r[1:]] + [("bin", x, r[1]) for r in rows("PropertyAliases.txt") if r[1] in binary for x in r]

# What the library asks for by itself is a text of its own, so that a program holds no other property for it.
OWN = {"cased": "bin:Cased", "ignorable": "bin:Case_Ignorable", "soft-dotted": "bin:Soft_Dotted"}
packs = {
    "upper": runs(0), "uppers": many(0), "lower": runs(1), "lowers": many(1),
    **{k: [steps(spans.pop(v))] for k, v in OWN.items()},
    "canon": table(codes(c, 1) + code(ccc) + codes(d, 2) for c, (ccc, d) in canonical.items()),
    "pairs": table(codes(d, 2) + codes(c, 1) for c, (_, d) in canonical.items() if len(d.split()) == 2 and int(c, 16) not in excluded),
    "compat": [f"{h(r[0])};{h(r[5].split('>')[1])}" for r in data if r[5][:1] == "<"],
    "special": [f"{h(r[0])};{h(r[1])};;{h(r[3])};{r[4]}" for r in special if r[4]],
    "fold": [f"{h(r[0])};{r[1]};{h(r[2])}" for r in rows("CaseFolding.txt") if r[1] in "CS"],
    "props": [""] + [f"{k} {steps(v)}" for k, v in sorted(spans.items())] + [""],
    "names": [""] + sorted({f"{k}:{x}={c}" for k, x, c in names if x != c or k == "gc"}) + [""],
}
assert not any('"' in l for ls in packs.values() for l in ls)
out = "".join(f'(define (UCD-{k.upper()}) "' + "\\n".join(l.replace("\\", "\\\\") for l in ls) + '")\n' for k, ls in packs.items())
path = "qc/kernel/lib/ucd-pack.qc"
def flat(s): return re.sub(r"\s+", " ", re.sub(r"\\\n *", "", s).replace("\\x20", " ")).strip()  # `qx lint fix` folds long texts
if "--check" in sys.argv: sys.exit(0 if flat(open(path).read()) == flat(out) else f"{path} is not what tests/ucd-pack.py writes")
open(path, "w").write(out); print({k: sum(map(len, ls)) + len(ls) for k, ls in packs.items()})
