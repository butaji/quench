"""Opt-in Linux x86-64 RSS lifecycle trace using the shared proc launcher."""
import platform
import subprocess
import sys
import tempfile
from pathlib import Path

from lib.proc import LAUNCHER_C


def release_trace_cli(argv, maps=False):
    output_boundaries = False
    if argv[:1] == ["--output-boundaries"]:
        if maps:
            raise SystemExit("--output-boundaries is available only with --release-trace")
        argv = argv[1:]
        output_boundaries = True
    return release_trace(argv, maps, output_boundaries)


def release_trace(argv, maps=False, output_boundaries=False):
    option = "--release-maps" if maps else "--release-trace"
    if not sys.platform.startswith("linux") or platform.machine() != "x86_64":
        raise SystemExit(f"{option} requires Linux x86_64")
    if not argv:
        raise SystemExit(f"usage: rss-maps.py {option} PROGRAM [ARGS...]")
    with tempfile.TemporaryDirectory(prefix="rss-release-") as work:
        launcher = compile_launcher(Path(work), maps, output_boundaries)
        result = subprocess.run([launcher, "-", *argv])
    if result.returncode:
        print(f"{option} child failed with status {result.returncode}", file=sys.stderr)
    return result.returncode


def compile_launcher(work, maps=False, output_boundaries=False):
    source, launcher = work / "rss-run.c", work / "rss-run"
    source.write_text(LAUNCHER_C)
    command = ["cc", "-O2", "-DRSS_RELEASE_TRACE"]
    if maps:
        command.append("-DRSS_RELEASE_MAPS")
    if output_boundaries:
        command.append("-DRSS_TRACE_OUTPUT_BOUNDARIES")
    command += ["-o", str(launcher), str(source)]
    result = subprocess.run(command, capture_output=True, text=True)
    if result.returncode:
        detail = result.stderr.strip() or "compiler failed without diagnostics"
        option = "--release-maps" if maps else "--release-trace"
        raise SystemExit(f"{option} unsupported by this toolchain:\n{detail}")
    return str(launcher)
