#!/usr/bin/env python3
"""What bounds a program: work, chains, branches or memory. Cycles that each of them alone would take, and the time measured.

benches/bound.py [--mode aot|no-jit] PROGRAM.lua ROUNDS...

work      instructions / 4, what the processor finishes at best in a cycle as a rule
chain     the stretches that run most, each as a loop through llvm-mca (Ice Lake server): values that wait for one another, and ports.
          Without JIT a step follows another one than itself, so there it is an upper bound
branches  wrongly guessed ones by Callgrind's simple model, 17 cycles each. A real processor guesses better: an upper bound
memory    misses of the first level 12 cycles each, of the last one 200, as if each were waited for: an upper bound
Of use where instructions stop to tell the time. Linux x86-64, needs valgrind, objdump and llvm-mca."""
import argparse, collections, pathlib, re, struct, subprocess, sys, tempfile, time

ROOT = pathlib.Path(__file__).resolve().parent.parent


def counted(command, room):
    out = room / "counts"
    subprocess.run(["valgrind", "--main-stacksize=200000000", "--tool=callgrind", "--branch-sim=yes", "--cache-sim=yes", "--dump-instr=yes",
                    "--compress-pos=no", f"--callgrind-out-file={out}", *command], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
    events, counts, called = [], collections.defaultdict(lambda: [0] * 13), False
    for line in out.open():
        if line.startswith("events:"):
            events = line.split()[1:]
        elif line.startswith("calls="):
            called = True
        elif line.startswith("0x"):
            if not called:
                address, _, *numbers = line.split()
                row = counts[int(address, 16)]
                for i, n in enumerate(numbers):
                    row[i] += int(n)
            called = False
    return events, counts


def code(binary, start, end, room):
    """The instructions from START up to END of a program's file."""
    data = binary.read_bytes()
    first, = struct.unpack_from("<Q", data, 32)
    for i in range(struct.unpack_from("<H", data, 56)[0]):
        kind, _, offset, at, _, size = struct.unpack_from("<IIQQQQ", data, first + 56 * i)
        if kind == 1 and at <= start < at + size:
            (room / "code").write_bytes(data[offset + start - at:offset + end - at + 16])
            text = subprocess.run(["objdump", "-D", "-b", "binary", "-mi386:x86-64", "-Mintel", "--no-show-raw-insn", f"--adjust-vma={start}", room / "code"],
                                  capture_output=True, text=True).stdout
            return [(int(m[1], 16), m[2]) for m in re.finditer(r"^\s*([0-9a-f]+):\s+(.*)$", text, re.M)]
    return []


def cycles(rows):
    """One round of ROWS as a loop: cycles, and whether values or ports are what it waits for."""
    lines = []
    for row in rows:
        row = re.sub(r"\[rip\+0x[0-9a-f]+\]", "[rip+256]", row.split("#")[0]).replace("rex.W ", "").strip()
        row = re.sub(r"^(j\w+|call)\s+0x\w+", r"\1 L1", row)
        if row.startswith("ret"):
            row = "nop"
        lines.append(row)
    text = ".intel_syntax noprefix\n" + "\n".join(lines) + "\nL1:\n"
    done = subprocess.run(["llvm-mca", "-mcpu=icelake-server", "-iterations=200", "-"], input=text, capture_output=True, text=True)
    if done.returncode:
        return len(rows) / 4, 0
    return int(re.search(r"Total Cycles:\s+(\d+)", done.stdout)[1]) / 200, float(re.search(r"Block RThroughput:\s+(\S+)", done.stdout)[1])


def stretches(counts, least):
    """Instructions that follow one another and run about as often."""
    runs = []
    for at in sorted(a for a in counts if counts[a][0] >= least):
        if runs and at - runs[-1][-1] < 16 and abs(counts[at][0] - counts[runs[-1][-1]][0]) < counts[at][0] / 10:
            runs[-1].append(at)
        else:
            runs.append([at])
    return runs


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--mode", choices=["aot", "no-jit"], default="aot")
    parser.add_argument("--quench", type=pathlib.Path, default=ROOT / "target/quench")
    parser.add_argument("--top", type=int, default=8)
    parser.add_argument("program")
    parser.add_argument("rounds", nargs="*")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as room:
        room = pathlib.Path(room)
        binary, command = args.quench, [args.quench, "--no-jit", args.program, *args.rounds]
        if args.mode == "aot":
            binary = room / "program"
            subprocess.run([args.quench, "aot", args.program, binary], check=True)
            command = [binary, *args.rounds]
        best = 9e9
        for _ in range(7):
            start = time.perf_counter()
            subprocess.run(command, stdout=subprocess.DEVNULL, check=True)
            best = min(best, time.perf_counter() - start)
        events, counts = counted(command, room)
        total = {name: sum(row[i] for row in counts.values()) for i, name in enumerate(events)}
        work, chain, rows = total["Ir"] / 4, 0, []
        for run in stretches(counts, total["Ir"] / 20000):
            often = sum(counts[a][0] for a in run) / len(run)
            listing = [(a, t) for a, t in code(binary, run[0], run[-1], room) if a in counts and run[0] <= a <= run[-1]]
            each, ports = cycles([t for _, t in listing])
            chain += often * each
            rows.append((often * each, often, len(run), each, ports, run[0], run[-1]))
        wrong = total["Bcm"] + total["Bim"]
        first, last = total["D1mr"] + total["D1mw"], total["DLmr"] + total["DLmw"]
        print(f"{pathlib.Path(args.program).stem} ({args.mode}): {total['Ir'] / 1e6:.1f} M instructions, {best * 1e3:.2f} ms with its start")
        print("Million cycles alone: " + ", ".join(f"{name} {value / 1e6:.1f}" for name, value in
              (("work", work), ("chain", chain), ("branches", wrong * 17), ("memory", first * 12 + last * 200))))
        print("Mcycles  times run  instructions  cycles  ports alone  where")
        for cost, often, n, each, ports, start, end in sorted(rows, reverse=True)[:args.top]:
            print(f"{cost / 1e6:7.2f} {often:10.0f} {n:13d} {each:7.1f} {ports:12.1f}  {start:x}-{end:x}")


if __name__ == "__main__":
    sys.exit(main())
