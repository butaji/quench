"""Opt-in Linux x86-64 RSS lifecycle trace using the shared proc launcher."""
import platform
import subprocess
import sys
import tempfile
from pathlib import Path

from lib.proc import LAUNCHER_C


def release_trace(argv):
    if not sys.platform.startswith("linux") or platform.machine() != "x86_64":
        raise SystemExit("--release-trace requires Linux x86_64")
    if not argv:
        raise SystemExit("usage: rss-maps.py --release-trace PROGRAM [ARGS...]")
    with tempfile.TemporaryDirectory(prefix="rss-release-") as work:
        launcher = compile_launcher(Path(work))
        result = subprocess.run([launcher, "-", *argv])
    if result.returncode:
        print(f"--release-trace child failed with status {result.returncode}", file=sys.stderr)
    return result.returncode


def compile_launcher(work):
    source, launcher = work / "rss-run.c", work / "rss-run"
    source.write_text(LAUNCHER_C)
    command = ["cc", "-O2", "-DRSS_RELEASE_TRACE", "-o", str(launcher), str(source)]
    result = subprocess.run(command, capture_output=True, text=True)
    if result.returncode:
        detail = result.stderr.strip() or "compiler failed without diagnostics"
        raise SystemExit(f"--release-trace unsupported by this toolchain:\n{detail}")
    return str(launcher)
