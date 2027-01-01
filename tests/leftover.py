"""A finished program holds nothing of the interpreter: what takes a place in the program's rows is refused. Each plant leaves one: qx has to build
it, and `quench aot` has to refuse every program."""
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

def run(place, args, expected=None, refused=None):
    result = subprocess.run(["./quench", *args], cwd=place, capture_output=True, text=True)
    if refused:
        if result.returncode == 0 or refused not in result.stdout + result.stderr:
            sys.exit(f"leftover: {' '.join(args)} was not refused: {result.returncode} {result.stdout}{result.stderr}")
    elif result.returncode or result.stdout.strip() != expected:
        sys.exit(f"leftover: {' '.join(args)} failed: {result.returncode} {result.stdout}{result.stderr}")

for name, (file, old, new) in PLANTS.items():
    place = pathlib.Path("target/leftover") / name
    shutil.rmtree(place, ignore_errors=True)
    shutil.copytree("qc", place / "qc")
    text = (place / "qc" / file).read_text()
    assert text.count(old) == 1, f"{name}: nowhere to plant"
    (place / "qc" / file).write_text(text.replace(old, LEFT + new))
    (place / "one.lua").write_text("local t = {1, 2}\nlocal s = 0\nfor i = 1, #arg + 2 do s = s + (t[i] or 0) end\nprint(s)\n")
    (place / "hot.lua").write_text("local s=0\nfor i=1,100000 do s=s+i end\nprint(s)\n")
    subprocess.run([QX, f"quench/{HOST}.qc", "quench"], cwd=place, check=True)
    run(place, ["aot", "one.lua", "one"], refused="the interpreter is left")
    runs = ([(["--no-jit", "hot.lua"], "5000050000", None),
             (["hot.lua"], None, "the interpreter is left in a finished function")]
            if name == "operation" else [(["hot.lua"], "5000050000", None)])
    for args, expected, refused in runs:
        run(place, args, expected, refused)
