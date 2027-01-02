"""Run each V8 v7 workload once in each mode and check completion against Node.

Usage: python3 bench/v8v7.py DIR [richards ...]
DIR contains the original base.js and individual benchmark files.
This is a compatibility check. It does not compute the V8 suite score.
"""
import argparse
import hashlib
from pathlib import Path
import shlex
import subprocess
import tempfile
from time import perf_counter

from goals import choices, compare, launcher, measure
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
        raise RuntimeError(" ".join(error[:2])[:150] if error else f"exit {result.returncode}")
    return result.stdout


def compare_runs(source, app, expected, mode, commands):
    """Startup loads the same definitions, without invoking the cases."""
    init = source.with_suffix(".start.js")
    versions = []
    for i, binary in enumerate(builds):
        if mode == "aot":
            full = app if not i else app.with_suffix(f".{i}")
            if i:
                run([binary, "aot", source, full])
                if run([full, "1"]) != expected:
                    raise RuntimeError(f"{binary} output differs from Node")
            versions.append([([full, "0"], b""), ([full, "1"], expected)])
        else:
            js = [binary] + (["--no-jit"] if mode == "no-jit" else [])
            versions.append([([*js, init], b""), ([*js, source], expected)])
    rivals = []
    for command in commands:
        argv = shlex.split(command.replace("{name}", app.name))
        # A native reference accepts the number of invocations.
        start, full = ("0", "1") if mode == "aot" else (init, source)
        rivals.append([([*argv, start], b""), ([*argv, full], expected)])
    results, startup_bytes = measure(launch, versions + rivals, args.runs, args.runs)
    if mode == "aot":
        start, elapsed, peak = results[0]
        print(app.name, "aot", f"start {start:.3f} ms run {elapsed:.3f} ms peak {peak:g} KiB",
              f"image {app.stat().st_size} bytes", flush=True)
    if not commands:
        return True
    return all(compare("js", app.name + "-js", mode, commands, results[0], results[len(builds):],
                       gaps, results[1:len(builds)], search, startup_bytes=startup_bytes))


def check(source, app, expected, mode):
    js = [builds[0]]
    label = app.name + "-js"
    traced = args.budgets and mode != "no-jit"
    if traced:
        trace = Path("target") / f"{label}-{mode}.trace"
        js.extend(["--costs", trace])
    build = ""
    if mode == "aot":
        start = perf_counter()
        run([*js, "aot", source, app])
        build = f" build {perf_counter() - start:.3f} s"
        command = [app, "1"] if references else [app]
    else:
        command = [*js, "--no-jit", source] if mode == "no-jit" else [*js, source]
    start = perf_counter()
    if run(command) != expected:
        raise RuntimeError("output differs from Node")
    elapsed = perf_counter() - start
    timing = "first" if mode == "aot" and references else "run"
    print(app.name, mode, "ok", f"{timing} {elapsed * 1000:.2f} ms{build}", flush=True)
    passed = not references or compare_runs(source, app, expected, mode, references[mode])
    if traced:
        check_costs(trace, definitions=gaps)
    return passed


parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("directory", type=Path)
parser.add_argument("--budgets", action="store_true", help="check generated bodies with the JS-enabled target/jones-js from tests/run.sh")
parser.add_argument("programs", nargs="*")
comparison = parser.add_mutually_exclusive_group()
comparison.add_argument("--measure-aot", action="store_true", help="measure one AOT image per workload without a C reference")
comparison.add_argument("--reference", nargs=2, action="append", metavar=("MODE", "COMMAND"),
                    help="measure gaps for this mode against COMMAND, repeat for more rivals")
parser.add_argument("--bun-aot", type=Path, help="build one Bun standalone machine-code AOT reference per workload")
parser.add_argument("--runs", type=int, default=3, help="fresh processes per measurement")
parser.add_argument("--gaps", type=Path, help="write QC definitions for measured goals")
parser.add_argument("--candidate", action="append", default=[], help="additional Quench JS build for --gaps")
args = parser.parse_args()
builds = ["target/quench", *args.candidate]
search = []
if args.runs < 1:
    parser.error("--runs must be positive")
if args.bun_aot and args.measure_aot:
    parser.error("--bun-aot and --measure-aot both select the AOT reference mode")
if args.bun_aot and args.budgets:
    parser.error("--bun-aot cannot be combined with --budgets")
if args.candidate and (not (args.reference or args.bun_aot) or not args.gaps or args.budgets):
    parser.error("candidate comparisons require a reference, --gaps, and no --budgets")
gaps = []
if args.gaps and not (args.reference or args.bun_aot or args.budgets):
    parser.error("--gaps needs --reference or --budgets")
modes = ("no-jit", "default", "aot")
references = {"aot": []} if args.measure_aot else {}
for mode, command in args.reference or []:
    if mode not in modes or not command.strip():
        parser.error("expected no-jit, default or aot followed by a reference command")
    references.setdefault(mode, []).append(command)
if set(args.programs) - set(programs):
    parser.error("choose from " + ", ".join(programs))
base = (args.directory / "base.js").read_text()
configured_aot = references.get("aot", []).copy()
if args.bun_aot:
    references.setdefault("aot", [])
failed = False
with tempfile.TemporaryDirectory(dir="target") as tmp:
    if references:
        launch = launcher(Path(tmp))
    for name in args.programs or programs:
        source = Path(tmp) / (name + ".js")
        driver = runner % (density if name == "navier-stokes" else "")
        definitions = base + "\n" + (args.directory / source.name).read_text() + "\n"
        source.write_text(definitions + driver)
        startup_source = source.with_suffix(".start.js")
        startup_source.write_text(definitions)
        input_hash = hashlib.sha256(source.read_bytes()).hexdigest()
        startup_hash = hashlib.sha256(startup_source.read_bytes()).hexdigest()
        aot_source = definitions + 'if (scriptArgs[1] === "1") {' + driver + '}\n'
        aot_hash = hashlib.sha256(aot_source.encode()).hexdigest()
        print(f"input-sha256 {name} full={input_hash} startup={startup_hash} aot={aot_hash}", flush=True)
        expected = run(["node", source])
        if not expected.strip() or (name == "navier-stokes" and len(expected.splitlines()) != 2):
            raise RuntimeError(f"{name} produced no reference output")
        if args.bun_aot:
            bun_source = source.with_suffix(".bun-aot.js")
            bun_app = Path(tmp) / (name + ".bun-aot")
            bun_source.write_text(definitions + 'if (process.argv.at(-1) === "1") {' + driver + '}\n')
            subprocess.run([str(args.bun_aot), "build", "--compile", "--aot", "--outfile", str(bun_app), str(bun_source)],
                           check=True, timeout=50)
            references["aot"] = [*configured_aot, shlex.quote(str(bun_app))]
        if args.budgets and name + "-js" not in BASE:
            print(name, "no reviewed projection budget, checking phase costs", flush=True)
            failed = True
        elif args.budgets:
            try:
                check_budget(name + "-js", run(["target/jones-js", source, "budget"]), definitions=gaps)
            except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired) as error:
                print(name, "budget", error, flush=True)
                failed = True
        for mode in references or modes:
            try:
                program = source
                if mode == "aot" and references:
                    # Exercise startup and work in the same image, just like the native reference.
                    program = source.with_suffix(".aot.js")
                    program.write_text(aot_source)
                if not check(program, Path(tmp) / name, expected, mode):
                    failed = True
            except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired) as error:
                print(name, mode, error, flush=True)
                failed = True
if args.candidate and len(search) == 3 * len(references) * len(args.programs or programs):
    choices(gaps, "js", builds, search)
if args.gaps:
    args.gaps.write_text("\n".join(gaps) + "\n")
raise SystemExit(int(failed))
