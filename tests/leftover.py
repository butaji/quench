"""A finished program holds nothing of the interpreter: a place in the program's rows that is left for its run is a type error, so qx refuses to build each
quench that one is planted in. Quench goes only through what qx mixed from the interpreter: a qx that leaves a part of it unmixed
or takes its rows along has to refuse quench, and one-way.py a quench that goes around it. A mix whose result depends on what it did before is refused by jones.qc. What qx wrote of the interpreter stays as it is: a write into
it stops quench (Linux on x86-64)."""
import concurrent.futures
import pathlib
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "bench"))
from qc_sources import stage_generated

QX, HOST = pathlib.Path(sys.argv[1]).resolve(), sys.argv[2]
DRIVER = "qx/main.qc" if HOST == "linux" else f"qx/{HOST}.qc"

def sign(path):
    if HOST.startswith("mac"):
        subprocess.run(["codesign", "-fs", "-", str(path)], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
LEFT = "(room PLANTED 8)\n(rare (planted (pc place) (x val)) (store8 PLANTED 0 (+ (int pc) (int x))))\n"
RESULT = "(def (put-result op (pc place) at (x val) (y val) (z val)) val\n"
SHOWN = "(closed (shown (v val)) val\n"
READERS = "(call (+ ROW-READERS (min (row-op pc) ROW-KINDS)) pc at f)"
PLANTS = {
    "operation": ("core/run.qc", RESULT, LEFT + RESULT + "  (do (planted pc x) (put-planted op pc at x y z)))\n" + RESULT.replace("put-result", "put-planted")),
    "reader": ("core/run.qc", READERS, "(if (= (row-op pc) 1) (row-read 1 pc at f) " + READERS + ")"),
    "library": ("lua/lib.qc", SHOWN, LEFT + SHOWN + "  (do (planted (pointer 64) v) (shown-planted v)))\n" + SHOWN.replace("shown", "shown-planted")),
}

UNMIXED = ("qx/reach.qc", "(if (load1 (+ HAS-STEPS n) 0) 0 ", "(if (or (load1 (+ HAS-STEPS n) 0) (& (load4 (fn n) 32) ASKS)) 0 ")
ROWS = ("qx/shared.qc", "(if (fn-rows (fn n)) (store8 (fn n) 0 WITH-QX))", "0")
SITED = "(sited-rows (fn n) 0 0)"
WRITTEN = ("lua/compiler.qc", "(if (>= n (load8 FIRST-LUA 0)) " + SITED + ")", SITED)
FIRST = "(val (first-step first at f))"
AROUND = ("lua/ahead.qc", FIRST, "(val (if (= (row-op first) 1) (row-read (row-d first) first at f) (first-step first at f)))")

HIDDEN = ("mix/mix.qc", "(if (and of-a (u< (+ rest 4096) 8192))", "(if (and of-a (> (load8 MIX-VISITS 0) 300000) (u< (+ rest 4096) 8192))")

def run(place, args, expected=None, refused=None):
    result = subprocess.run(args, cwd=place, capture_output=True, text=True)
    if refused is not None:
        if result.returncode == 0 or refused not in result.stdout + result.stderr:
            sys.exit(f"leftover: {args} was not refused: {result.returncode} {result.stdout}{result.stderr}")
    elif result.returncode or result.stdout.strip() != expected:
        sys.exit(f"leftover: {args} failed: {result.returncode} {result.stdout}{result.stderr}")

def planted(name, file, old, new):
    place = pathlib.Path("target/leftover") / name
    shutil.rmtree(place, ignore_errors=True)
    shutil.copytree("qc", place / "qc")
    stage_generated(ROOT, place)
    text = (place / "qc" / file).read_text()
    assert text.count(old) == 1, f"{name}: nowhere to plant"
    (place / "qc" / file).write_text(text.replace(old, new))
    return place

def refused(name, plant, message):
    place = planted(name, *plant)
    subprocess.run([QX, DRIVER, "qx"], cwd=place, check=True)
    sign(place / "qx")
    run(place, ["./qx", f"quench/{HOST}.qc", "quench"], refused=message)

def around():
    place = planted("around", *AROUND)
    # How far mix opens what is planted decides which of the two checks meets it first.
    built = subprocess.run([QX, "--blocks", "ways.trace", f"quench/{HOST}.qc", "quench"], cwd=place, capture_output=True, text=True)
    if built.returncode and "a place would be left in a program: in run-chain" in built.stdout + built.stderr:
        return
    if built.returncode:
        sys.exit(f"leftover: around failed: {built.stdout}{built.stderr}")
    run(place, [sys.executable, pathlib.Path(__file__).resolve().parent / "one-way.py", "ways.trace"], refused="reached beside the mixed ones")

def hidden():
    place = planted("hidden", *HIDDEN)
    (place / "tests").mkdir()
    shutil.copy("tests/jones.qc", place / "tests")
    (place / "jones.qc").write_text(f'(def JS 0) (def HEARS 0) (own "print/{HOST}-live.qc") (use "../tests/jones.qc")\n')
    subprocess.run([QX, "../jones.qc", "jones"], cwd=place, check=True)
    sign(place / "jones")
    run(place, ["./jones", pathlib.Path("tests/lua.lua").resolve()], refused="P1 differs")

def written():
    place = planted("written", *WRITTEN)
    (place / "root.js").write_text("var s = 0, o = { g: Math.sqrt }\nfunction f(o, x) { return o.g(x) }\nfor (var i = 0; i < 300000; i++) s += f(o, i)\nconsole.log(Math.floor(s))\n")
    subprocess.run([QX, f"quench/{HOST}.qc", "quench"], cwd=place, check=True)
    run(place, [pathlib.Path("target/quench").resolve(), "root.js"], "109544237")
    run(place, ["./quench", "root.js"], refused="")

def left(name):
    file, old, new = PLANTS[name]
    run(planted(name, file, old, new), [QX, f"quench/{HOST}.qc", "quench"], refused="a place would be left in a program")

with concurrent.futures.ThreadPoolExecutor() as pool:
    for job in [pool.submit(refused, "unmixed", UNMIXED, "a function can be opened that qx has not mixed"),
                pool.submit(refused, "rows", ROWS, "rows of the interpreter are left in an open program"), pool.submit(around), pool.submit(hidden), *([pool.submit(written)] if HOST == "linux" else []), *(pool.submit(left, name) for name in PLANTS)]:
        job.result()
