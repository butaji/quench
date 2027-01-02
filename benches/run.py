#!/usr/bin/env python3
"""Times each algorithm that the benchmarks consist of: hand-written C or C++, quench in its three modes, and the rival with a JIT.

benches/run.py [--quench DIR] [--language lua|js|wasm] [--write] [name ...]

DIR holds the binary `quench`. The number is ns per step: the slope between a run and one three times as long, so that start and
compiling don't count. C is the better one of gcc and clang. A primitive of WebAssembly is NAME.wat, whose `run` takes the rounds; its rival is the better one
of Node and Bun, and wasm-tools makes the module of it. --write puts the numbers into benches/numbers/SYSTEM.tsv, for the named ones or all.
"""
import argparse
import csv
import platform
import shutil
import subprocess
import sys
import time
from pathlib import Path

here = Path(__file__).resolve().parent
root = here.parent
FOLDERS = {"here": here / "primitives"}
COLUMNS = ["C", "aot", "default", "no-jit", "rival"]
SUFFIX = {"lua": "lua", "js": "js", "wasm": "wat"}
SHORTEST = 0.02          # seconds behind the start of the process: below that the start is most of it
TRIALS = 3


def inventory(names):
    with open(here / "primitives.tsv") as file:
        table = {row["name"]: row for row in csv.DictReader(file, delimiter="\t")}
    if unknown := set(names) - set(table):
        sys.exit(f"not in primitives.tsv: {', '.join(sorted(unknown))}")
    return table


def timed(command, rounds):
    start = time.perf_counter()
    done = subprocess.run([*command, str(rounds)], capture_output=True, text=True, check=True, timeout=50)
    return time.perf_counter() - start, float(done.stdout)


def per_round(command):
    rounds = 1
    start = min(timed(command, rounds)[0] for _ in range(TRIALS))
    while timed(command, rounds)[0] - start < SHORTEST and rounds < 1 << 40:
        rounds *= 4
    short, long = (min(timed(command, n)[0] for _ in range(TRIALS)) for n in (rounds, 3 * rounds))
    return (long - short) / 2 / rounds * 1e9


# What each program begins with. Its depth isn't known before it runs, so ahead of time nothing behind it is run either, as in the large benchmarks.
# The classes of a large benchmark are known before it runs, though: where a source says AT RUN TIME, only what stands behind that line is held back.
# And valgrind maps the stack only where the stack pointer has been, but our code writes below it.
START = {"lua": "local function deep(n) if n > 0 then return 3 - deep(n - 1) end return 0 end if deep(9000 * #arg) ~= 0 then error('deep') end\n",
         "js": "(function deep(n) { return n > 0 ? 3 - deep(n - 1) : 0; })(9000);\n"}


def quench_path(path):
    """Resolve either a target directory or a pinned Quench executable."""
    path = Path(path).absolute()
    return path / "quench" if path.is_dir() else path


# What starts a module. Quench reads the file as shells of engines do, Node and Bun through `fs`; `one` is a step that is called from here.
STARTS = """var at = '%s', bytes = typeof read === 'function' ? read(at, 'binary') : require('fs').readFileSync(at);
var made = new WebAssembly.Instance(new WebAssembly.Module(bytes), {env: {f: function (x) { return x + 3 | 0; }}}).exports;
function run(n) { var s = 0, one = made.one; for (var i = 0; i < n; i++) s = one(s); return s; }
console.log((made.run || run)(+scriptArgs[1]));
"""


def module(name, folder):
    """The script that runs a module, which lies beside it."""
    out = target("wasm")
    subprocess.run(["wasm-tools", "parse", folder / f"{name}.wat", "-o", out / f"{name}.wasm"], check=True)
    script = out / f"{name}.js"
    script.write_text(STARTS % (out / f"{name}.wasm"))
    return script


def target(language):
    out = root / "target/benches" / language
    out.mkdir(parents=True, exist_ok=True)
    return out


def finished(name, folder, language, quench, build_runner=None):
    out = target(language)
    source = module(name, folder) if language == "wasm" else out / f"{name}.{language}"
    if language != "wasm":
        text = (folder / source.name).read_text()
        first, end, rest = text.partition("\nend\n") if "\n-- AT RUN TIME\n" not in text else text.partition("\n-- AT RUN TIME\n")
        source.write_text(first + end + START[language] + rest if "load(" in first or "AT RUN TIME" in end else START[language] + first + end + rest)      # who loads texts late is interpreted
    command = [quench, "aot", source, out / name]
    (build_runner or subprocess.check_call)(command)
    return out / name


def by_hand(name, folder, out):
    machine = [] if platform.machine() == "arm64" else ["-march=x86-64-v3", "-no-pie"]
    c = []
    cpp = folder / f"{name}.cpp"
    native = cpp if cpp.exists() else folder / f"{name}.c"
    if not native.exists():
        return c
    for compiler in ("g++", "clang++") if cpp.exists() else ("gcc", "clang"):
        if shutil.which(compiler):
            c.append([out / f"{name}.{compiler}"])
            standard = ["-std=c++17"] if cpp.exists() else []
            subprocess.run([compiler, *standard, "-O3", *machine, "-ffp-contract=off", "-fwrapv", native, "-o", *c[-1], "-lm"], check=True)
    return c


def commands(name, folder, language, binaries, build_runner=None):
    quench = quench_path(binaries)
    aot, source = finished(name, folder, language, quench, build_runner), target(language) / f"{name}.{'lua' if language == 'lua' else 'js'}"
    rivals = [["luajit"]] if language == "lua" else [["bun", "--preload", here / "args.js"], *([["node", "--require", here / "args.js"]] if language == "wasm" else [])]
    return {"C": by_hand(name, folder, target(language)), "aot": [[aot]], "default": [[quench, source]], "no-jit": [[quench, "--no-jit", source]], "rival": [[*rival, source] for rival in rivals if shutil.which(rival[0])]}


def main():
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("--quench", default=root / "target")
    options.add_argument("--language", choices=list(SUFFIX))
    options.add_argument("--write", action="store_true")
    options.add_argument("names", nargs="*")
    options = options.parse_args()
    table = inventory(options.names)
    numbers = here / "numbers" / f"{platform.system().lower()}-{platform.machine()}.tsv"
    known = {}
    if numbers.exists():
        with open(numbers) as file:
            known = {row["name"]: row for row in csv.DictReader(file, delimiter="\t")}
    commit = subprocess.run(["git", "rev-parse", "--short=10", "HEAD"], cwd=root, capture_output=True, text=True, check=True).stdout.strip()
    print(f"{'ns per step':<18}" + "".join(f"{c:>9}" for c in COLUMNS) + f"{'aot / C':>9}")
    for name in options.names or table:
        row, folder = table[name], FOLDERS[table[name]["folder"]]
        for language in SUFFIX:
            if options.language not in (None, language) or not (folder / f"{name}.{SUFFIX[language]}").exists():
                continue
            ways = commands(name, folder, language, options.quench)
            if len({timed(command, 7)[1] for way in ways.values() for command in way}) > 1:
                sys.exit(f"{name}.{language}: the answers differ")
            ns = {column: min(map(per_round, way)) / int(row["steps"]) if way else None for column, way in ways.items()}
            key = f"{name}.{language}"
            known[key] = {"name": key, **{c: "" if v is None else f"{v:.2f}" for c, v in ns.items()}, "commit": commit}
            print(f"{key:<18}" + "".join(f"{known[key][c]:>9}" for c in COLUMNS) + (f"{ns['aot'] / ns['C']:>9.1f}" if ns["C"] else ""), flush=True)
    if options.write:
        numbers.parent.mkdir(exist_ok=True)
        with open(numbers, "w", newline="") as file:
            out = csv.DictWriter(file, ["name", *COLUMNS, "commit"], delimiter="\t", lineterminator="\n")
            out.writeheader()
            out.writerows(known[key] for key in sorted(known))


if __name__ == "__main__":
    main()
