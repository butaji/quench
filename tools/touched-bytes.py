#!/usr/bin/python3 -I
"""Touched-bytes census: which pages of the binary's own mappings are resident at exit, by symbol.

  tools/touched-bytes.py BIN [--json OUT] [--top N] [-- ARGS...]

Runs BIN ARGS under gdb (env -i style: PATH and HOME=/tmp/mh only), stops at the
exit_group syscall so the process is still alive with its mappings intact, and reads
/proc/PID/maps, smaps (Rss per mapping) and pagemap. Every resident page of a mapping
backed by BIN is mapped to ELF virtual addresses (file offset through the PT_LOAD
headers), attributed to the ELF section it lies in, and to the symbols (nm -S) whose
bytes it holds. A byte is attributed to a symbol only if it lies inside the symbol's
extent; zero-size symbols extend to the next symbol. Text is grouped by crate: the first
path segment of the demangled name, C symbols as "c".

The report goes to stdout. --json OUT writes everything: mappings, sections, crates,
every resident function and rodata symbol, the unnamed ranges, and every resident page
with the symbols that overlap it.

Needs gdb, readelf, nm, and c++filt (binutils 2.42 demangles Rust v0 and legacy names);
rustfilt is used instead when it is on PATH, nm -C when neither filter exists.
The symbol table is cached in /tmp/touched-bytes-cache, keyed by binary mtime and size.
"""

import argparse
import bisect
import collections
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile

PAGE = 4096
EXIT_GROUP = 231  # x86_64 syscall number
HOME = "/tmp/mh"
CACHE_DIR = "/tmp/touched-bytes-cache"

# Runs inside gdb's Python. @OUT@ and @TARGET@ are replaced with repr() values.
GDB_SNAPSHOT = r'''
import gdb, json, re

OUT = @OUT@
TARGET = @TARGET@
res = {"error": None, "stop": None, "maps": [], "pages": {}}

gdb.execute("set pagination off")
gdb.execute("set confirm off")
gdb.execute("catch syscall exit_group")
try:
    gdb.execute("run")
except gdb.error as e:
    res["error"] = str(e)
pid = gdb.selected_inferior().pid
if pid == 0 and res["error"] is None:
    res["error"] = "no live process at the stop"
if pid:
    res["stop"] = gdb.execute("frame", to_string=True).strip().splitlines()[0]
    # The syscall number at the catchpoint: exit_group is 231 on x86_64. A static binary
    # exits through _Exit, so the frame's name alone does not say which exit it is.
    res["syscall"] = int(gdb.parse_and_eval("(long) $orig_rax"))
    maps = []
    cur = None
    for line in open("/proc/%d/smaps" % pid):
        if re.match(r"^[0-9a-f]+-[0-9a-f]+ ", line):
            p = line.split(None, 5)
            lo, hi = (int(x, 16) for x in p[0].split("-"))
            cur = {"start": lo, "end": hi, "perms": p[1], "offset": int(p[2], 16),
                   "path": p[5].strip() if len(p) > 5 else "", "rss_kb": 0}
            maps.append(cur)
        elif line.startswith("Rss:") and cur is not None:
            cur["rss_kb"] = int(line.split()[1])
    res["maps"] = maps
    with open("/proc/%d/pagemap" % pid, "rb") as pm:
        for m in maps:
            if m["path"] != TARGET:
                continue
            n = (m["end"] - m["start"]) // 4096
            pm.seek((m["start"] // 4096) * 8)
            data = pm.read(n * 8)
            present = []
            for i in range(n):
                entry = int.from_bytes(data[8 * i:8 * i + 8], "little")
                if (entry >> 63) & 1:
                    present.append(m["start"] + 4096 * i)
            res["pages"][hex(m["start"])] = present
with open(OUT, "w") as f:
    json.dump(res, f)
'''


def run(cmd, **kw):
    return subprocess.run(cmd, check=True, capture_output=True, text=True, **kw).stdout


def snapshot(binary, prog_args):
    """Run BIN ARGS under gdb and return the snapshot taken at exit_group."""
    work = tempfile.mkdtemp(prefix="touched-bytes.")
    script = os.path.join(work, "snapshot.py")
    out = os.path.join(work, "snapshot.json")
    log = os.path.join(work, "gdb.log")
    with open(script, "w") as f:
        f.write(GDB_SNAPSHOT.replace("@OUT@", repr(out))
                .replace("@TARGET@", repr(os.path.realpath(binary))))
    os.makedirs(HOME, exist_ok=True)
    env = {"PATH": os.environ.get("PATH", "/usr/bin:/bin"), "HOME": HOME}
    cmd = ["gdb", "-batch", "-nx", "-x", script, "--args", binary] + prog_args
    with open(log, "w") as lf:
        subprocess.run(cmd, env=env, stdin=subprocess.DEVNULL, stdout=lf,
                       stderr=subprocess.STDOUT, check=False)
    if not os.path.exists(out):
        sys.exit(f"gdb produced no snapshot; log at {log}")
    with open(out) as f:
        snap = json.load(f)
    if snap["error"]:
        sys.exit(f"gdb: {snap['error']}; log at {log}")
    if snap.get("syscall") != EXIT_GROUP:
        sys.exit(f"process stopped at '{snap['stop']}' (syscall {snap.get('syscall')}), "
                 f"not at exit_group; log at {log}")
    shutil.rmtree(work)
    return snap


def load_elf(binary):
    """PT_LOAD segments as (file offset, vaddr, filesz) and file-backed ALLOC sections."""
    segs = []
    for line in run(["readelf", "-lW", binary]).splitlines():
        t = line.split()
        if len(t) >= 7 and t[0] == "LOAD":
            off, va, _pa, fsz = (int(x, 16) for x in t[1:5])
            segs.append((off, va, fsz))
    secs = []
    for line in run(["readelf", "-SW", binary]).splitlines():
        m = re.match(r"^\s*\[\s*(\d+)\]\s+(.*)$", line)
        if not m or m.group(1) == "0":
            continue
        t = m.group(2).split()
        name, typ = t[0], t[1]
        addr, off, size = (int(x, 16) for x in t[2:5])
        flags = t[6] if len(t) > 6 and not t[6].isdigit() else ""
        secs.append({"name": name, "type": typ, "addr": addr, "off": off,
                     "size": size, "flags": flags})
    file_secs = [s for s in secs if "A" in s["flags"] and s["type"] != "NOBITS"
                 and s["size"] > 0 and s["addr"] > 0]
    file_secs.sort(key=lambda s: s["addr"])
    for a, b in zip(file_secs, file_secs[1:]):
        if a["addr"] + a["size"] > b["addr"]:
            sys.exit(f"sections {a['name']} and {b['name']} overlap")
    for off, va, _fsz in segs:
        if (va - off) % PAGE:
            sys.exit("PT_LOAD vaddr and file offset are not congruent mod the page size")
    return segs, file_secs


def demangle(names):
    """Map each mangled name to its demangled form. rustfilt, then c++filt, then nm -C."""
    if shutil.which("rustfilt"):
        out = run(["rustfilt"], input="\n".join(names) + "\n").split("\n")
        return dict(zip(names, out))
    if shutil.which("c++filt"):
        out = run(["c++filt"], input="\n".join(names) + "\n").split("\n")
        return dict(zip(names, out))
    return None


def load_symbols(binary):
    """Defined symbols as [addr, size, nm type, mangled name, demangled name], cached."""
    st = os.stat(binary)
    cache = os.path.join(CACHE_DIR, f"{os.path.basename(binary)}-{st.st_mtime_ns}-{st.st_size}.json")
    if os.path.exists(cache):
        with open(cache) as f:
            return json.load(f)
    raw = run(["nm", "-S", "--defined-only", binary]).splitlines()
    rows = []
    for line in raw:
        p = line.split(None, 3)
        if len(p) == 4:
            rows.append([int(p[0], 16), int(p[1], 16), p[2], p[3]])
        elif len(p) == 3:
            rows.append([int(p[0], 16), 0, p[1], p[2]])
    names = sorted({r[3] for r in rows})
    dem = demangle(names)
    if dem is None:
        demc = run(["nm", "-C", "-S", "--defined-only", binary]).splitlines()
        if len(demc) != len(raw):
            sys.exit("nm -C output does not line up with nm output")
        dem_rows = []
        for line in demc:
            p = line.split(None, 3)
            dem_rows.append(p[3] if len(p) == 4 else p[2])
        rows = [[r[0], r[1], r[2], r[3], d] for r, d in zip(rows, dem_rows)]
    else:
        rows = [[r[0], r[1], r[2], r[3], dem[r[3]]] for r in rows]
    os.makedirs(CACHE_DIR, exist_ok=True)
    tmp = f"{cache}.{os.getpid()}"
    with open(tmp, "w") as f:
        json.dump(rows, f)
    os.replace(tmp, cache)
    return rows


CRATE_RE = re.compile(r"^[<&*\[(\s]*([A-Za-z_][A-Za-z0-9_]*)(?:\[[0-9a-f]+\])?(?:::|$)")


def crate_of(mangled, demangled):
    if demangled == mangled:
        return "?" if mangled.startswith(("_R", "_ZN", "_ZST")) else "c"
    m = CRATE_RE.match(demangled)
    return m.group(1) if m else "?"


def display_name(demangled):
    name = re.sub(r"::h[0-9a-f]{16}$", "", demangled)
    return re.sub(r"\[[0-9a-f]{8,}\]", "", name)


def build_symbols(rows, file_secs):
    """Symbols in file-backed sections, with extents clamped to their section."""
    starts = [s["addr"] for s in file_secs]
    cand = []
    for addr, size, typ, mangled, dem in rows:
        i = bisect.bisect_right(starts, addr) - 1
        if i < 0 or not addr < file_secs[i]["addr"] + file_secs[i]["size"]:
            continue
        cand.append((addr, size, typ, mangled, dem, i))
    all_addrs = sorted({c[0] for c in cand})
    seen = {}
    for addr, size, typ, mangled, dem, i in cand:
        sec = file_secs[i]
        sec_end = sec["addr"] + sec["size"]
        if size == 0:
            # A marker covers the bytes up to the next symbol in its section, if any.
            k = bisect.bisect_right(all_addrs, addr)
            end = all_addrs[k] if k < len(all_addrs) and all_addrs[k] < sec_end else addr
        else:
            end = min(addr + size, sec_end)
        if end <= addr:
            continue
        key = (addr, end, i)
        rank = (typ == typ.upper(), -len(dem))  # prefer global, then shorter names
        if key not in seen or rank > seen[key][0]:
            seen[key] = (rank, mangled, dem)
    syms = []
    for (addr, end, i), (_rank, mangled, dem) in sorted(seen.items()):
        syms.append({"addr": addr, "end": end, "sec": i,
                     "mangled": mangled, "demangled": dem,
                     "name": display_name(dem),
                     "crate": crate_of(mangled, dem),
                     "exec": "X" in file_secs[i]["flags"]})
    return syms


def file_to_vaddr(segs, lo, hi):
    """ELF virtual address intervals of file bytes [lo, hi)."""
    out = []
    for off, va, fsz in segs:
        a, b = max(lo, off), min(hi, off + fsz)
        if a < b:
            out.append((va + (a - off), va + (b - off)))
    return out


def map_resident(snap, target, segs):
    """Resident BIN pages as merged ELF vaddr intervals, plus per-mapping rows."""
    mapped, maps_out = [], []
    for m in snap["maps"]:
        if m["path"] != target:
            continue
        pages = snap["pages"].get(hex(m["start"]), [])
        mapped_bytes = 0
        for p in pages:
            fo = m["offset"] + (p - m["start"])
            for a, b in file_to_vaddr(segs, fo, fo + PAGE):
                mapped.append((a, b))
                mapped_bytes += b - a
        maps_out.append({"start": hex(m["start"]), "end": hex(m["end"]), "perms": m["perms"],
                         "rss_kb": m["rss_kb"], "present_pages": len(pages),
                         "present_kb": len(pages) * PAGE // 1024,
                         "elf_mapped_kb": round(mapped_bytes / 1024, 1)})
    mapped.sort()
    merged = []
    for a, b in mapped:
        if merged and a <= merged[-1][1]:
            merged[-1][1] = max(merged[-1][1], b)
        else:
            merged.append([a, b])
    return merged, maps_out


def split_pieces(merged, file_secs):
    """Split resident intervals at section and page boundaries: (lo, hi, section or -1, page)."""
    sec_starts = [s["addr"] for s in file_secs]
    pieces = []
    for a, b in merged:
        for lo, hi, j in split_sections(a, b, file_secs, sec_starts):
            while lo < hi:
                pg = lo // PAGE * PAGE
                nxt = min(hi, pg + PAGE)
                pieces.append((lo, nxt, j, pg))
                lo = nxt
    return pieces


def split_sections(a, b, file_secs, sec_starts):
    """Partition [a, b) into (lo, hi, section index), with -1 for bytes in no section."""
    out = []
    cur = a
    i = max(bisect.bisect_right(sec_starts, a) - 1, 0)
    while i < len(file_secs) and file_secs[i]["addr"] < b:
        s = file_secs[i]
        lo, hi = max(a, s["addr"]), min(b, s["addr"] + s["size"])
        if lo < hi:
            if cur < lo:
                out.append((cur, lo, -1))
            out.append((lo, hi, i))
            cur = hi
        i += 1
    if cur < b:
        out.append((cur, b, -1))
    return out


def index_pages(syms):
    """Symbol ids by each vaddr page their extent touches."""
    page_syms = collections.defaultdict(list)
    for sid, s in enumerate(syms):
        for pg in range(s["addr"] // PAGE * PAGE, s["end"], PAGE):
            page_syms[pg].append(sid)
    return page_syms


def piece_gaps(lo, hi, ivs):
    """Sub-intervals of [lo, hi) that no interval in ivs covers."""
    cur, gaps = lo, []
    for a, b in sorted(ivs):
        if b <= cur:
            continue
        if a > cur:
            gaps.append((cur, a))
        cur = max(cur, b)
    if cur < hi:
        gaps.append((cur, hi))
    return gaps


def attribute(pieces, syms, page_syms, file_secs):
    """Bytes per symbol, per section (named and total), unnamed ranges, and per-page facts."""
    res = {"sym_bytes": collections.Counter(), "sec_bytes": collections.Counter(),
           "sec_covered": collections.Counter(), "unnamed": [], "pages": {}, "overlap_bytes": 0}
    for lo, hi, j, pg in pieces:
        res["sec_bytes"][j] += hi - lo
        ivs = []
        for sid in page_syms.get(pg, ()):
            s = syms[sid]
            a, b = max(lo, s["addr"]), min(hi, s["end"])
            if a < b:
                ivs.append((a, b))
                res["sym_bytes"][sid] += b - a
        gaps = piece_gaps(lo, hi, ivs)
        uncovered = sum(b - a for a, b in gaps)
        covered = (hi - lo) - uncovered
        res["sec_covered"][j] += covered
        res["overlap_bytes"] += sum(b - a for a, b in ivs) - covered
        res["unnamed"].extend((a, b, j) for a, b in gaps)
        page_add(res["pages"], pg, hi - lo, j, file_secs)
    return res


def page_add(pages, pg, nbytes, j, file_secs):
    entry = pages.setdefault(pg, {"bytes": 0, "sections": set(), "exec": False})
    entry["bytes"] += nbytes
    entry["exec"] |= j >= 0 and "X" in file_secs[j]["flags"]
    entry["sections"].add(file_secs[j]["name"] if j >= 0 else "(no section)")


def analyse(snap, binary, segs, file_secs, syms):
    target = os.path.realpath(binary)
    merged, maps_out = map_resident(snap, target, segs)
    pieces = split_pieces(merged, file_secs)
    page_syms = index_pages(syms)
    res = attribute(pieces, syms, page_syms, file_secs)
    res.update({"maps": maps_out, "page_syms": page_syms,
                "total_resident": sum(b - a for a, b in merged)})
    return res


def rng(lo, hi):
    return f"0x{lo:x}-0x{hi:x}"


def kb(b):
    return f"{b / 1024:9.1f}"


def trunc(s, n=100):
    return s if len(s) <= n else s[:n - 3] + "..."


def category(m, target):
    p = m["path"]
    if p == target:
        return "bin " + m["perms"]
    if p == "":
        return "anon"
    if p in ("[heap]", "[stack]"):
        return "anon (heap/stack)"
    if p.startswith("["):
        return "vdso/vvar/vsyscall"
    if p.endswith("libc.so.6"):
        return "libc"
    if "ld-linux" in p:
        return "ld.so"
    return "other files"


def process_block(binary, prog_args, snap, target):
    cats = collections.Counter()
    for m in snap["maps"]:
        cats[category(m, target)] += m["rss_kb"]
    out = [f"touched-bytes: {binary} {' '.join(prog_args)}".rstrip(),
           f"stopped at: {snap['stop']}", "",
           "== process at exit (smaps Rss, KB) =="]
    out += [f"  {k:<22}{cats[k]:9d}" for k in sorted(cats, key=lambda k: -cats[k])]
    out += [f"  {'total':<22}{sum(cats.values()):9d}", ""]
    return out, cats


def mapping_block(a, sec_bytes):
    out = ["== BIN mappings (smaps Rss vs resident pages vs ELF-mapped bytes, KB) ==",
           "  mapping                          Rss   pages  ELF-mapped   gap"]
    bin_rss = bin_pages = 0
    bin_elf = 0.0
    for m in a["maps"]:
        gap = m["present_kb"] - m["elf_mapped_kb"]
        out.append(f"  {m['start']}-{m['end']} {m['perms']}  {m['rss_kb']:6d} {m['present_kb']:7d}"
                   f" {m['elf_mapped_kb']:10.1f} {gap:6.1f}")
        bin_rss += m["rss_kb"]
        bin_pages += m["present_kb"]
        bin_elf += m["elf_mapped_kb"]
    out.append(f"  {'total':<32}{bin_rss:6d} {bin_pages:7d} {bin_elf:10.1f} {bin_pages - bin_elf:6.1f}")
    out.append(f"  Rss check: smaps {bin_rss} KB vs resident pages {bin_pages} KB"
               f" (diff {bin_rss - bin_pages} KB)")
    out.append(f"  resident ELF bytes {a['total_resident'] / 1024:.1f} KB; outside any section"
               f" (headers, padding) {sec_bytes[-1] / 1024:.1f} KB")
    if a["overlap_bytes"]:
        out.append(f"  note: {a['overlap_bytes']} bytes lie under more than one symbol")
    return out + [""]


def section_block(a, file_secs, idx, label):
    sec_bytes, sec_covered = a["sec_bytes"], a["sec_covered"]
    tot = sum(sec_bytes[j] for j in idx)
    cov = sum(sec_covered[j] for j in idx)
    out = [f"== {label} by section (KB resident / KB section) =="]
    for j in idx:
        s = file_secs[j]
        if sec_bytes[j]:
            out.append(f"  {s['name']:<22}{kb(sec_bytes[j])} / {kb(s['size'])}"
                       f"  {100.0 * sec_bytes[j] / s['size']:5.1f}%")
    out.append(f"  {'total ' + label:<22}{kb(tot)}")
    out.append(f"  {'named by symbol':<22}{kb(cov)}  (no symbol: {kb(tot - cov).strip()} KB)")
    return out + [""], tot, cov


def crate_block(a, syms, funcs):
    crate_kb, crate_n = collections.Counter(), collections.Counter()
    for b, i in funcs:
        crate_kb[syms[i]["crate"]] += b
        crate_n[syms[i]["crate"]] += 1
    crate_kb = collections.Counter(dict(sorted(crate_kb.items(), key=lambda kv: (-kv[1], kv[0]))))
    out = ["== text by crate (KB resident, functions) =="]
    out += [f"  {c:<28}{kb(b)} {crate_n[c]:7d}" for c, b in crate_kb.items()]
    out += [f"  {'total named text':<28}{kb(sum(crate_kb.values()))}", ""]
    return out, crate_kb, crate_n


def symbol_rows(top, rows, syms, file_secs, title, show_section):
    out = [f"== top {top} {title} =="]
    out.append("      KB   pct    size  section              name" if show_section
               else "      KB   pct    size  crate                name")
    for b, i in rows[:top]:
        s = syms[i]
        size = s["end"] - s["addr"]
        where = file_secs[s["sec"]]["name"] if show_section else s["crate"]
        out.append(f"  {kb(b)} {100.0 * b / size:5.1f} {size:7d}  {trunc(where, 19):<19}  "
                   f"{trunc(s['name'], 90)}")
    return out + [""]


def uncovered_ranges(a, file_secs, exec_flag):
    ranges = []
    for lo, hi, j in sorted(a["unnamed"]):
        if j < 0 or ("X" in file_secs[j]["flags"]) != exec_flag:
            continue
        if ranges and ranges[-1][1] == lo and ranges[-1][2] == j:
            ranges[-1][1] = hi
        else:
            ranges.append([lo, hi, j])
    return ranges


def unnamed_block(a, file_secs, top, text_tot, text_cov, rodata_tot, rodata_cov):
    nosym = {"text": [0, 0], "rodata": [0, 0]}
    for pg, info in a["pages"].items():
        if not a["page_syms"].get(pg):
            kind = "text" if info["exec"] else "rodata"
            nosym[kind][0] += 1
            nosym[kind][1] += info["bytes"]
    out = ["== unnamed bytes (resident, covered by no symbol) ==",
           f"  text:   {kb(text_tot - text_cov)} KB; pages with no symbol: {nosym['text'][0]}"
           f" holding {kb(nosym['text'][1]).strip()} KB",
           f"  rodata: {kb(rodata_tot - rodata_cov)} KB; pages with no symbol: {nosym['rodata'][0]}"
           f" holding {kb(nosym['rodata'][1]).strip()} KB", ""]
    rr = sorted(uncovered_ranges(a, file_secs, False), key=lambda r: -(r[1] - r[0]))
    out.append(f"== top {top} unnamed rodata/data ranges ==")
    out += [f"  {kb(hi - lo)} KB  {rng(lo, hi):<25}  {file_secs[j]['name']}" for lo, hi, j in rr[:top]]
    return out + [""]


def json_data(binary, prog_args, snap, a, file_secs, syms, cats, funcs, rods, crate_kb, crate_n, text_tot, rodata_tot):
    sec_bytes, sec_covered = a["sec_bytes"], a["sec_covered"]
    return {
        "binary": binary,
        "args": prog_args,
        "stop": snap["stop"],
        "process_rss_kb": dict(cats),
        "maps": a["maps"],
        "sections": [{"name": s["name"], "addr": s["addr"], "size": s["size"],
                      "exec": "X" in s["flags"], "resident_bytes": sec_bytes[j],
                      "named_bytes": sec_covered[j]}
                     for j, s in enumerate(file_secs)],
        "outside_sections_bytes": sec_bytes[-1],
        "text_resident_bytes": text_tot,
        "rodata_resident_bytes": rodata_tot,
        "crates": [{"crate": c, "bytes": crate_kb[c], "functions": crate_n[c]} for c in crate_kb],
        "functions": [{"name": syms[i]["name"], "mangled": syms[i]["mangled"],
                       "crate": syms[i]["crate"], "addr": syms[i]["addr"],
                       "size": syms[i]["end"] - syms[i]["addr"], "resident_bytes": b}
                      for b, i in funcs],
        "rodata_symbols": [{"name": syms[i]["name"], "mangled": syms[i]["mangled"],
                            "section": file_secs[syms[i]["sec"]]["name"],
                            "addr": syms[i]["addr"], "size": syms[i]["end"] - syms[i]["addr"],
                            "resident_bytes": b}
                           for b, i in rods],
        "unnamed_ranges": [{"section": file_secs[j]["name"], "lo": hex(lo), "hi": hex(hi),
                            "bytes": hi - lo, "exec": "X" in file_secs[j]["flags"]}
                           for lo, hi, j in (uncovered_ranges(a, file_secs, True)
                                             + uncovered_ranges(a, file_secs, False))],
        "pages": [{"vaddr": hex(pg), "resident_bytes": info["bytes"],
                   "sections": sorted(info["sections"]),
                   "symbols": [syms[sid]["name"] for sid in a["page_syms"].get(pg, [])]}
                  for pg, info in a["pages"].items()],
    }


def build_report(binary, prog_args, snap, a, file_secs, syms, top):
    target = os.path.realpath(binary)
    sym_bytes = a["sym_bytes"]
    text_idx = [j for j, s in enumerate(file_secs) if "X" in s["flags"]]
    data_idx = [j for j, s in enumerate(file_secs) if "X" not in s["flags"]]
    head, cats = process_block(binary, prog_args, snap, target)
    out = head + mapping_block(a, a["sec_bytes"])
    text_lines, text_tot, text_cov = section_block(a, file_secs, text_idx, "text")
    data_lines, rodata_tot, rodata_cov = section_block(a, file_secs, data_idx, "rodata/data")
    out += text_lines + data_lines
    out.append(f"resident bytes accounted: text {kb(text_tot).strip()} + rodata/data"
               f" {kb(rodata_tot).strip()} + outside sections {kb(a['sec_bytes'][-1]).strip()}"
               f" = {kb(a['total_resident']).strip()} KB")
    out.append("")
    funcs = sorted(((sym_bytes[i], i) for i, s in enumerate(syms) if s["exec"] and sym_bytes[i]),
                   key=lambda x: (-x[0], syms[x[1]]["name"]))
    crate_lines, crate_kb, crate_n = crate_block(a, syms, funcs)
    out += crate_lines
    out += symbol_rows(top, funcs, syms, file_secs, "functions by resident bytes", False)
    rods = sorted(((sym_bytes[i], i) for i, s in enumerate(syms) if not s["exec"] and sym_bytes[i]),
                  key=lambda x: (-x[0], syms[x[1]]["name"]))
    out += symbol_rows(top, rods, syms, file_secs, "rodata/data symbols by resident bytes", True)
    out += unnamed_block(a, file_secs, top, text_tot, text_cov, rodata_tot, rodata_cov)
    data = json_data(binary, prog_args, snap, a, file_secs, syms, cats, funcs, rods,
                     crate_kb, crate_n, text_tot, rodata_tot)
    return "\n".join(out) + "\n", data



def main(argv):
    if "--" in argv:
        k = argv.index("--")
        opts, prog_args = argv[:k], argv[k + 1:]
    else:
        opts, prog_args = argv, []
    ap = argparse.ArgumentParser(description="Resident text and rodata of BIN at exit, by symbol.")
    ap.add_argument("binary")
    ap.add_argument("--json", metavar="OUT", help="also write the full data as JSON")
    ap.add_argument("--top", type=int, default=40, help="rows in the top-N tables (default 40)")
    a = ap.parse_args(opts)
    binary = os.path.abspath(a.binary)

    snap = snapshot(binary, prog_args)
    segs, file_secs = load_elf(binary)
    syms = build_symbols(load_symbols(binary), file_secs)
    res = analyse(snap, binary, segs, file_secs, syms)
    text, data = build_report(binary, prog_args, snap, res, file_secs, syms, a.top)
    sys.stdout.write(text)
    if a.json:
        with open(a.json, "w") as f:
            json.dump(data, f, indent=1)


if __name__ == "__main__":
    main(sys.argv[1:])
