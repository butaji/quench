#!/usr/bin/env python3
"""Slow-path census: per primitive (quench-bench/lua/primitives, a Lua and a JS twin), the calls
per iteration into the runtime's generic fallbacks, from callgrind call counts at N and at 0.
A fallback is a step the fast rows did not answer: a lane miss to the general step, the
interpreter's general step, or a generic operator. The total is the shrink-only number."""
import argparse, os, re, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PRIMITIVES = os.path.join(ROOT, "quench-bench", "lua", "primitives")
# Generic fallbacks: function-name suffixes as callgrind shows them.
FALLBACKS = {
    "lane miss": re.compile(r"miss_handlers::general_step(_in_lane)?('\d+)?$"),
    "general step": re.compile(r"<quench_runtime::vm::Vm>::step_unlisted('\d+)?$"),
    "generic binary": re.compile(r"<quench_runtime::vm::Vm>::binary_without_guest('\d+)?$"),
    "boxed number": re.compile(r"<quench_runtime::heap::heap_state::Heap>::alloc_in_new_slot('\d+)?$"),
}


def calls(argv):
    with tempfile.NamedTemporaryFile(suffix=".cg") as out:
        subprocess.run(["valgrind", "--tool=callgrind", f"--callgrind-out-file={out.name}", *argv],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
        names, counts, target = {}, {k: 0 for k in FALLBACKS}, None
        counts["Ir"] = next(int(line.split()[1]) for line in open(out.name, errors="replace")
                            if line.startswith("summary:"))
        for line in open(out.name, errors="replace"):
            m = re.match(r"cfn=\((\d+)\)(?: (.*))?", line)
            if m:
                if m.group(2):
                    names[m.group(1)] = m.group(2).strip()
                target = names.get(m.group(1), "")
                continue
            m = re.match(r"c?fn=\((\d+)\) (.*)", line)
            if m:
                names[m.group(1)] = m.group(2).strip()
            if line.startswith("calls=") and target is not None:
                n = int(line.split("=")[1].split()[0])
                for kind, pattern in FALLBACKS.items():
                    if pattern.search(target.split(" [")[0]):
                        counts[kind] += n
                target = None
        return counts


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("quench")
    ap.add_argument("--n", type=int, default=20000)
    ap.add_argument("--mode", default="--no-jit")
    a = ap.parse_args()
    total = 0.0
    print("| primitive | lang | " + " | ".join(FALLBACKS) + " | per iteration | Ir/iter | lua5.4 Ir/iter |")
    print("|---|---|" + "---:|" * (len(FALLBACKS) + 3))
    for name in sorted(f[:-4] for f in os.listdir(PRIMITIVES) if f.endswith(".lua")):
        for ext in ("lua", "js"):
            program = os.path.join(PRIMITIVES, f"{name}.{ext}")
            base = calls([a.quench, a.mode, program, "0"])
            full = calls([a.quench, a.mode, program, str(a.n)])
            per = {k: (full[k] - base[k]) / a.n for k in FALLBACKS}
            row = sum(per.values())
            ir = (full["Ir"] - base["Ir"]) / a.n
            rival = ""
            if ext == "lua":
                lua0, lua1 = calls(["lua5.4", program, "0"]), calls(["lua5.4", program, str(a.n)])
                rival = f"{(lua1['Ir'] - lua0['Ir']) / a.n:.0f}"
            total += row
            print(f"| {name} | {ext} | " + " | ".join(f"{per[k]:.2f}" for k in FALLBACKS) + f" | {row:.2f} | {ir:.0f} | {rival} |")
    print(f"\nslow-path total {total:.2f}")


if __name__ == "__main__":
    sys.exit(main())
