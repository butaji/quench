"""Run each V8 v7 workload once in each mode and check completion against Node.

Usage: python3 bench/v8v7.py DIR [richards ...]
DIR contains the original base.js and individual benchmark files.
This is a compatibility check. It does not compute the V8 suite score.
"""
import argparse
from pathlib import Path
import subprocess
import tempfile
from time import perf_counter

from budgets import BASE, check_costs, check as check_budget

programs = "richards deltablue crypto raytrace earley-boyer regexp splay navier-stokes".split()
# This workload publishes its grid to an empty callback and has no built-in check.
density = """
  solver.setDisplayFunction(function(field) {
    var sum = 0;
    for (var y = 0; y < 128; y++)
      for (var x = 0; x < 128; x++)
        sum += Math.round(field.getDensity(x, y) * 1000000);
    console.log(sum);
  });
"""
runner = """
var v7Suite = BenchmarkSuite.suites[0];
if (BenchmarkSuite.version !== '7' || BenchmarkSuite.suites.length !== 1) throw 'wrong suite';
for (var v7Index = 0; v7Index < v7Suite.benchmarks.length; v7Index++) {
  var v7Case = v7Suite.benchmarks[v7Index];
  v7Case.Setup();%s
  v7Case.run();
  v7Case.TearDown();
}
console.log(v7Suite.name, v7Index);
"""


def run(command):
    result = subprocess.run(command, capture_output=True, timeout=50)
    if result.returncode:
        error = result.stderr.decode(errors="replace").splitlines()
        raise RuntimeError(error[0][:150] if error else f"exit {result.returncode}")
    return result.stdout


def check(source, app, expected, mode):
    js = ["target/quench-js"]
    label = app.name + "-js"
    measure = args.budgets and label in BASE and mode != "no-jit"
    if measure:
        trace = Path("target") / f"{label}-{mode}.trace"
        js.extend(["--costs", trace])
    build = ""
    if mode == "aot":
        start = perf_counter()
        run([*js, "aot", source, app])
        build = f" build {perf_counter() - start:.3f} s"
        command = [app]
    else:
        command = [*js, "--no-jit", source] if mode == "no-jit" else [*js, source]
    start = perf_counter()
    if run(command) != expected:
        raise RuntimeError("output differs from Node")
    elapsed = perf_counter() - start
    if measure:
        check_costs(trace)
    return f"run {elapsed * 1000:.2f} ms{build}"


parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("directory", type=Path)
parser.add_argument("--budgets", action="store_true", help="check generated bodies with target/jones-js from tests/run.sh")
parser.add_argument("programs", nargs="*")
args = parser.parse_args()
if set(args.programs) - set(programs):
    parser.error("choose from " + ", ".join(programs))
base = (args.directory / "base.js").read_text()
failed = False
with tempfile.TemporaryDirectory(dir="target") as tmp:
    for name in args.programs or programs:
        source = Path(tmp) / (name + ".js")
        driver = runner % (density if name == "navier-stokes" else "")
        source.write_text(base + "\n" + (args.directory / source.name).read_text() + "\n" + driver)
        expected = run(["node", source])
        if not expected.strip() or (name == "navier-stokes" and len(expected.splitlines()) != 2):
            raise RuntimeError(f"{name} produced no reference output")
        if args.budgets and name + "-js" in BASE:
            try:
                check_budget(name + "-js", run(["target/jones-js", source, "budget"]))
            except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired) as error:
                print(name, "budget", error, flush=True)
                failed = True
        for mode in ["no-jit", "default", "aot"]:
            try:
                timing = check(source, Path(tmp) / name, expected, mode)
                print(name, mode, "ok", timing, flush=True)
            except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired) as error:
                print(name, mode, error, flush=True)
                failed = True
raise SystemExit(int(failed))
