#!/usr/bin/env python3
"""Write qc/kernel/lib/packed.qc: the Unicode, time zone and locale files that JavaScript reads, so quench needs no
file of this tree when it runs.

python3 tests/pack-data.py      (needs the submodules tests/ucd, tests/tz and tests/cldr; run it again when one moves)

Every file keeps its own format, so one reader takes a packed and a whole file. Comments, blanks, names and unread
rows go, and neighbouring ranges with the same values become one. Of the locales, English is packed whole and the
others with their number formats; the rest of tests/data-files is read from the tree.
"""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DATA = "tests/ucd/unicodetools/data/"
UCD = DATA + "ucd/17.0.0/"
WHOLE = ["PropertyValueAliases.txt", "PropertyAliases.txt", "SpecialCasing.txt", "CaseFolding.txt"]
RANGES = ["Scripts.txt", "ScriptExtensions.txt", "PropList.txt", "DerivedCoreProperties.txt", "DerivedNormalizationProps.txt",
          "extracted/DerivedGeneralCategory.txt", "extracted/DerivedBinaryProperties.txt", "emoji/emoji-data.txt"]
EMOJI = ["emoji-sequences.txt", "emoji-zwj-sequences.txt"]


def rows(path):
    for line in (ROOT / path).read_text(encoding="utf-8").splitlines():
        cells = [c.strip() for c in line.split("#")[0].split(";")]
        if cells != [""]: yield cells


def whole(name):
    keep = {"PropertyValueAliases.txt": lambda c: c[0] in ("gc", "sc"), "CaseFolding.txt": lambda c: c[1] in "CS"}.get(name, lambda c: True)
    return [";".join(c) for c in rows(UCD + name) if keep(c)]


def ranges(name):
    spans = {}
    for cells in rows(UCD + name):
        if len(cells) != 2: continue  # a property with a value of its own, which no regular expression names
        lo, _, hi = cells[0].partition("..")
        spans.setdefault(cells[1], []).append((int(lo, 16), int(hi or lo, 16)))
    out = []  # a range line keeps its "#": the reader looks for the next one from each line
    for value, list_ in spans.items():
        joined = []
        for lo, hi in sorted(list_):
            if joined and joined[-1][1] + 1 == lo: joined[-1][1] = hi
            else: joined.append([lo, hi])
        out += [(lo, f"{lo:04X}" + (f"..{hi:04X}" if hi > lo else "") + ";" + value + "#") for lo, hi in joined]
    return [text for _, text in sorted(out)]


def characters():
    # Code, combining class, decomposition and case mappings, each in its own place among 15 cells.
    for c in rows(UCD + "UnicodeData.txt"):
        if c[3] != "0" or c[5] or c[12] or c[13] or c[14]:
            yield ";".join(x if i in (0, 3, 5, 12, 13, 14) else "" for i, x in enumerate(c))


parts = [(UCD + n, whole(n)) for n in WHOLE] + [(UCD + n, ranges(n)) for n in RANGES] + [(UCD + "UnicodeData.txt", list(characters()))]
parts += [(DATA + "emoji/17.0/" + n, [";".join(c[:2]) for c in rows(DATA + "emoji/17.0/" + n)]) for n in EMOJI]
texts = [(path, "".join(line + "\n" for line in lines)) for path, lines in parts]


def listed():
    for line in (ROOT / "tests/data-files").read_text().splitlines():
        line = line.replace(" ", "")
        if line: yield from sorted(str(p.relative_to(ROOT)) for p in ROOT.glob(line)) if "*" in line else [line]


for path in dict.fromkeys(listed()):
    if path.startswith("tests/tz/"):
        code = (line.split("#")[0].rstrip() for line in (ROOT / path).read_text(encoding="utf-8").splitlines())
        texts.append((path, "".join(line + "\n" for line in code if line)))
    elif path.endswith(".json") and ("/main/" not in path or "/main/en/" in path or path.endswith("/numbers.json")):
        texts.append((path, json.dumps(json.loads((ROOT / path).read_text(encoding="utf-8")), separators=(",", ":"), ensure_ascii=False)))
texts.append(("tests/data-files", (ROOT / "tests/data-files").read_text()))


def literal(text): return '"' + text.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n") + '"'


with open(ROOT / "qc/kernel/lib/packed.qc", "w", encoding="utf-8") as out:
    out.write("(sig packed (-> (sym) (or sym nil)))\n(define (packed path)\n  (case path\n")
    for path, text in texts: out.write(f"    (({path}) {literal(text)})\n")
    out.write("    (else (quote ()))))\n")
for path, text in sorted(texts, key=lambda t: -len(t[1]))[:12]: print(len(text.encode()), path)
print(sum(len(t.encode()) for _, t in texts), "in", len(texts), "files")
