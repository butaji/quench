"""Compare verified algorithm kernels with optimized C on Apple silicon."""
import argparse
import os
from collections import Counter
from pathlib import Path
import statistics
import subprocess
import sys

from budgets import EVENT, native_cost
from goals import Gap, shared_reach
from operations import mac_costs

SOURCE = Path(__file__).resolve().parents[1] / "benches/primitives"
# Number of rounds in the shorter run. The longer one does ten times as much.
ROUNDS = dict(affine=2000, carry=2000, chain=50000, erase=10000, grid=100, orbit=10000,
              pairs=1000, prefix=5000, scan=50000, splice=20000, search=100, sieve=16, tree=400)


def run(*args, **kwargs):
    return subprocess.run(args, check=True, timeout=15, capture_output=True,
                          text=True, **kwargs).stdout


def blocks(data, names=None):
    offset = 0
    while offset < len(data):
        if len(data) - offset < EVENT.size:
            raise ValueError("truncated event")
        event, number, text, size, refs = EVENT.unpack_from(data, offset)
        offset += EVENT.size
        if event == 10:
            if not text or offset + text > len(data):
                raise ValueError("invalid QC name")
            if names is not None:
                names[number] = data[offset:offset + text].decode()
            offset += text
        elif event == 5:
            if text > size or text % 4 or offset + text > len(data):
                raise ValueError("invalid ARM64 block")
            yield number, data[offset:offset + text]
            offset += text


def assembly(path, mc, wanted=()):
    names, missing = {}, set(wanted)
    counts = Counter()
    with path.with_suffix(".s").open("w") as output:
        for number, code in blocks(path.read_bytes(), names):
            name = names.get(number, "")
            if wanted and name not in wanted:
                continue
            missing.discard(name)
            print(f"// function {number} {name}, {len(code)} bytes", file=output)
            source = " ".join(f"0x{b:02x}" for b in code)
            lines = run(mc, "--disassemble", "--triple=arm64-apple-darwin",
                        input=source).splitlines()
            if len(lines) * 4 != len(code):
                raise ValueError(f"incomplete disassembly of {number}")
            for line in lines:
                counts[line.split()[0]] += 1
                print(line, file=output)
    if missing:
        raise ValueError(f"no independently emitted body for {sorted(missing)}")
    if not counts:
        raise ValueError(f"{path}: no emitted code")
    return counts


def diff(path, reference, generated):
    # Clang's assembly indents instructions and directives, but not labels.
    native = Counter(line.split()[0] for line in reference.read_text().splitlines()
                     if line.startswith("\t") and line.strip() and line.split()[0][0].isalpha())
    with path.open("w") as output:
        print("mnemonic\tclang\tprinted\tdelta", file=output)
        for op in sorted(native.keys() | generated.keys()):
            print(op, native[op], generated[op], generated[op] - native[op],
                  sep="\t", file=output)


def sample(cmd, n, trials, expected):
    samples = [[], []]
    for i in range(trials):
        for j in (i % 2, 1 - i % 2):
            size = n if j == 0 else n * 10
            samples[j].append(native_cost([*cmd, str(size)], 12, expected[size]))
    return mac_costs(*[(statistics.median(x[0] for x in group),
                        max(x[1] for x in group)) for group in samples])


def solve(args, definitions, entries, violations):
    # The ratio of two differences avoids rounding a price per round.
    # A nonpositive saving can never amortize additional setup.
    src = args.out / "solve.qc"
    status = "0"
    for violation in violations:
        status = f"(+ {status} {violation})"
    src.write_text('(use "core/read.qc")\n' + '\n'.join(definitions) + r"""
(def (per-round gap rounds) (if gap (+ 1 (/ (- gap 1) rounds)) 0))
(def (break-even rounds setup saving)
  (if (<= saving 0) -1 (<= setup 0) 0 (+ 1 (/ (- (* rounds setup) 1) saving))))
(def (report label n)
  (tell label) (if (< n 0) (tell "never") (say-number n)) (tell "\n"))
(def (main sp)
""" + "\n".join(entries) + f"\n  {status})\n")
    image = args.out / "solve"
    run(args.bin / "qx", os.path.relpath(src, SOURCE.parents[1] / "qc"), image)
    run("codesign", "-fs", "-", image)
    result = subprocess.run([image], timeout=10, text=True, capture_output=True)
    print("QX estimates from verified instruction counts")
    print(result.stderr, end="")
    if result.returncode:
        if not 0 < result.returncode <= len(violations):
            result.check_returncode()
        sys.exit(f"{result.returncode} repeat instruction budgets exceeded")


def measure(name, args, definitions, entries, violations):
    n = ROUNDS[name]
    out = args.out
    c = out / name
    flags = ["-O3", "-ffp-contract=off", "-std=c11", SOURCE / f"{name}.c"]
    # LLVM's vector scatter expansion costs more than scalar byte stores here.
    if name == "sieve":
        flags.insert(1, "-fno-vectorize")
    run("clang", *flags, "-o", c)
    run("clang", *flags, "-S", "-o", c.with_suffix(".s"))
    expected = {size: run(c, str(size)) for size in (0, 1, n, 10 * n)}
    if expected[n] == expected[10 * n]:
        raise ValueError(f"{name}: insensitive checksum")
    ref = sample([c], n, args.trials, expected)
    print(f"{name:10} C       {ref[0]/(9*n):10.2f} {ref[1]:11} {ref[2]:10}", flush=True)
    languages = ["lua", "js"]
    if name in ("affine", "scan"):
        languages.append("js-local")
    for variant in languages:
        lang = variant.split("-")[0]
        src = SOURCE / f"{name}.{lang}"
        if not src.exists():
            continue
        exe = args.bin / ("quench-js" if lang == "js" else "quench")
        image = out / f"{name}-{variant}"
        if variant != lang:
            # A controlled scope experiment on these self-contained scripts only.
            body = src.read_text()
            src = image.with_suffix(".js")
            src.write_text("function localProbe() {\n" + body + "}\nlocalProbe();\n")
        for mode, cmd in (("no-jit", [exe, "--no-jit", src]),
                          ("default", [exe, src]), ("aot", [image])):
            key = f"{image.name}-{mode}"
            trace = out / (key + ".blocks")
            if mode == "aot":
                run(exe, "--blocks", trace, "aot", src, image)
            elif mode == "default":
                if run(exe, "--blocks", trace, src, str(10*n)) != expected[10*n]:
                    raise ValueError(f"{key}: traced output differs")
            if args.mc and mode != "no-jit":
                counts = assembly(trace, args.mc)
                diff(trace.with_suffix(".tsv"), c.with_suffix(".s"), counts)
                trace.with_suffix(".counts").write_text(
                    "".join(f"{op} {v}\n" for op, v in counts.most_common()))
            for size in (0, 1):
                if run(*cmd, str(size)) != expected[size]:
                    raise ValueError(f"{key}: wrong checksum at {size}")
            costs = sample(cmd, n, args.trials, expected)
            print(f"{name:10} {variant}/{mode:7} {costs[0]/(9*n):7.2f} {costs[1]:11} "
                  f"{costs[2]:10} {costs[0]/ref[0]:7.2f}x", flush=True)
            if mode == "no-jit":
                interpreted = costs
            if mode == "default":
                entries.append(f'  (report "{image.name} rounds to recover JIT setup vs interpreter " '
                               f'(break-even {9*n} {costs[1]-interpreted[1]} '
                               f'{interpreted[0]-costs[0]}))')
            bounds = []
            for metric, value, limit in zip(("instructions", "setup", "rss"), costs, ref):
                gap = Gap(metric, value, limit)
                gap.define(definitions, key)
                bounds.append(gap)
            shared_reach(definitions, key, bounds)
            if args.max_multiple:
                # Give the solver a signed allowance beyond parity.
                allowance = (args.max_multiple - 1) * ref[0]
                violations.append(f"(> ({key}-instructions {allowance}) 0)")
            entries.append(f'  (report "{key} instructions to remove per round vs C " '
                           f'(per-round ({key}-instructions 0) {9*n}))')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("names", nargs="*")
    parser.add_argument("--out", type=Path, default=Path("target/kernels"))
    parser.add_argument("--bin", type=Path, default=Path("target"))
    parser.add_argument("--trials", type=int, default=3)
    parser.add_argument("--blocks", type=Path,
                        help="disassemble named QC functions in a QX .blocks trace instead of benchmarking")
    parser.add_argument("--mc", help="path to llvm-mc to disassemble new blocks")
    parser.add_argument("--max-multiple", type=int,
                        help="fail if any repeat instruction count exceeds this multiple of C")
    args = parser.parse_args()
    if args.blocks:
        if not args.mc or not args.names or args.blocks.suffix != ".blocks":
            parser.error("--blocks needs a .blocks trace, --mc and function names")
        counts = assembly(args.blocks, args.mc, args.names)
        print(args.blocks.with_suffix(".s"), sum(counts.values()), "instructions")
        return
    if args.max_multiple is not None and not 1 <= args.max_multiple <= 1_000_000:
        parser.error("choose a positive multiplier up to 1000000")
    if set(args.names) - ROUNDS.keys() or len(set(args.names)) != len(args.names):
        parser.error(f"choose distinct kernels from {list(ROUNDS)}")
    if args.trials < 1 or not args.trials % 2:
        parser.error("use a positive odd trial count")
    args.out.mkdir(parents=True, exist_ok=True)
    definitions, entries, violations = [], [], []
    print("kernel     engine      inst/round  setup-inst  peak-bytes  vs C")
    for name in args.names or ROUNDS:
        measure(name, args, definitions, entries, violations)
    solve(args, definitions, entries, violations)


if __name__ == "__main__":
    try:
        main()
    except subprocess.CalledProcessError as e:
        sys.exit(f"{e}: {e.stderr}")
