"""Build a private compiler one stage at a time so an instant trial can resume."""
import hashlib
import json
import shutil
import subprocess
import sys
import time

import improve
from qc_sources import stage_js

DEADLINE = 0
# Match the argument lists used by tests/run.sh. Both fixtures inspect argv.
SMOKE = {"tests/cells.lua": ("x",), "tests/call-effects.js": ()}


def fingerprint(bootstrap):
    # Include optional usual.txt and exactly the same inputs as the full search.
    h = hashlib.sha256(json.dumps(improve.state(), sort_keys=True).encode())
    h.update(bootstrap.read_bytes())
    h.update(sys.platform.encode())
    for name in (*SMOKE, "tests/loop-close.lua"):
        source = improve.root / name
        h.update(source.read_bytes())
        h.update(source.with_suffix(".txt").read_bytes())
    return h.hexdigest()


def run(argv, tree, timeout=30):
    if DEADLINE:
        timeout = min(timeout, DEADLINE - time.monotonic())
        if timeout <= 0:
            raise subprocess.TimeoutExpired(argv, 0)
    result = subprocess.run(argv, cwd=tree, capture_output=True, timeout=timeout)
    if result.returncode:
        output = (result.stderr + result.stdout)[-350:].decode(errors="replace").strip()
        raise RuntimeError(f"{argv} failed with exit {result.returncode}: {output}")
    return result.stdout


def stage(tree):
    stage_js(improve.root, tree)
    for folder in ("qc", "tests"):
        shutil.copytree(improve.root / folder, tree / folder)


def build_qx(tree, bootstrap):
    (tree / "target").mkdir(exist_ok=True)
    run([bootstrap, "qx/main.qc", "target/qx"], tree, 45)


def build_quench(tree):
    run(["target/qx", "quench/linux.qc", "target/quench"], tree, 55)


def check_output(command, tree, expected):
    if run(command, tree) != expected:
        raise RuntimeError(f"{command} output mismatch")


def verify(tree):
    # Keep generated proof entry points outside the fingerprinted QC sources.
    for name, flags in (("check-proofs", ""), ("jones", "(def JS 0) (def HEARS 0) ")):
        unit = f"target/{name}.qc"
        action = "own" if flags else "use"
        (tree / unit).write_text(f'{flags}({action} "print/linux-live.qc") (use "../tests/{name}.qc")\n')
        run(["target/qx", f"../{unit}", f"target/{name}"], tree, 20)
        run([f"target/{name}", *([] if flags else ["../tests/proofs.qc"])], tree, 20)
    for name, arguments in SMOKE.items():
        source = tree / name
        image = tree / "target" / source.stem
        expected = source.with_suffix(".txt").read_bytes()
        run(["target/quench", "aot", source, image], tree, 20)
        for command in (["target/quench", "--no-jit", source], ["target/quench", source], [image]):
            check_output([*command, *arguments], tree, expected)
