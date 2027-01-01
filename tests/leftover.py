"""A finished program holds nothing of the interpreter: what takes a place in the program's rows is refused. Each plant leaves one: qx has to build
it, and `quench aot` has to refuse every program. Quench goes only through what qx mixed from the interpreter: a qx that leaves a part of it unmixed
or takes its rows along has to refuse quench, and one-way.py a quench that goes around it. What qx wrote of the interpreter stays as it is: a write into
it stops quench (Linux on x86-64)."""
import concurrent.futures
import pathlib
import shutil
import subprocess
import sys

QX, HOST = pathlib.Path(sys.argv[1]).resolve(), sys.argv[2]
LEFT = "(room PLANTED 8)\n(rare (planted (pc place) (x val)) (store8 PLANTED 0 (+ (int pc) (int x))))\n"
RESULT = "(def (put-result op (pc place) at (x val) (y val) (z val)) val\n"
SHOWN = "(closed (shown (v val)) val\n"
PLANTS = {
    "operation": ("core/run.qc", RESULT, RESULT + "  (do (planted pc x) (put-planted op pc at x y z)))\n" + RESULT.replace("put-result", "put-planted")),
    "library": ("lua/lib.qc", SHOWN, SHOWN + "  (do (planted (pointer 64) v) (shown-planted v)))\n" + SHOWN.replace("shown", "shown-planted")),
}

UNMIXED = ("qx/reach.qc", "(if (load1 (+ HAS-STEPS n) 0) 0 ", "(if (or (load1 (+ HAS-STEPS n) 0) (& (load4 (fn n) 32) ASKS)) 0 ")
ROWS = ("qx/shared.qc", "(if (fn-rows (fn n)) (store8 (fn n) 0 WITH-QX))", "0")
READERS = "(call (+ ROW-READERS (min (row-op pc) ROW-KINDS)) pc at f)"
SITED = "(sited-rows (fn n) 0 0)"
WRITTEN = ("lua/compiler.qc", "(if (>= n (load8 FIRST-LUA 0)) " + SITED + ")", SITED)
AROUND = ("core/run.qc", READERS, "(if (= (row-op pc) 1) (row-read 1 pc at f) " + READERS + ")")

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
    text = (place / "qc" / file).read_text()
    assert text.count(old) == 1, f"{name}: nowhere to plant"
    (place / "qc" / file).write_text(text.replace(old, new))
    return place

def refused(name, plant, message):
    place = planted(name, *plant)
    subprocess.run([QX, "qx/main.qc", "qx"], cwd=place, check=True)
    run(place, ["./qx", f"quench/{HOST}.qc", "quench"], refused=message)

def around():
    place = planted("around", *AROUND)
    subprocess.run([QX, "--blocks", "ways.trace", f"quench/{HOST}.qc", "quench"], cwd=place, check=True)
    run(place, [sys.executable, pathlib.Path(__file__).resolve().parent / "one-way.py", "ways.trace"], refused="reached beside the mixed ones")

def written():
    place = planted("written", *WRITTEN)
    (place / "root.js").write_text("var s = 0, o = { g: Math.sqrt }\nfunction f(o, x) { return o.g(x) }\nfor (var i = 0; i < 300000; i++) s += f(o, i)\nconsole.log(Math.floor(s))\n")
    subprocess.run([QX, f"quench/{HOST}.qc", "quench"], cwd=place, check=True)
    run(place, [pathlib.Path("target/quench").resolve(), "root.js"], "109544237")
    run(place, ["./quench", "root.js"], refused="")

def left(name):
    file, old, new = PLANTS[name]
    place = planted(name, file, old, LEFT + new)
    (place / "one.lua").write_text("local t = {1, 2}\nlocal s = 0\nfor i = 1, #arg + 2 do s = s + (t[i] or 0) end\nprint(s)\n")
    (place / "hot.lua").write_text("local s=0\nfor i=1,100000 do s=s+i end\nprint(s)\n")
    subprocess.run([QX, f"quench/{HOST}.qc", "quench"], cwd=place, check=True)
    run(place, ["./quench", "aot", "one.lua", "one"], refused="the interpreter is left")
    runs = ([(["--no-jit", "hot.lua"], "5000050000", None),
             (["hot.lua"], None, "the interpreter is left in a finished function")]
            if name == "operation" else [(["hot.lua"], "5000050000", None)])
    for args, expected, refused in runs:
        run(place, ["./quench", *args], expected, refused)

with concurrent.futures.ThreadPoolExecutor() as pool:
    for job in [pool.submit(refused, "unmixed", UNMIXED, "a function can be opened that qx has not mixed"),
                pool.submit(refused, "rows", ROWS, "rows of the interpreter are left in an open program"), pool.submit(around), *([pool.submit(written)] if HOST == "linux" else []), *(pool.submit(left, name) for name in PLANTS)]:
        job.result()
