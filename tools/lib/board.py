#!/usr/bin/env python3
"""The benchmark and AOT tools' shared core: the clean run environment, the stock and K-run programs of the V8 v7
suite, the peak-RSS launcher, the image compile with its refusal reading, and callgrind runs of a program at fixed env.
Driver scripts import it from here (tools/lib is on their sys.path)."""
import hashlib, json, os, shutil, tempfile
from contextlib import contextmanager
from collections import namedtuple

import callgrind
from callgrind import CallgrindError
from proc import run
from tiers import guest_command, interpreter_flag, quench_path

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SUITE = os.path.join(ROOT, "quench-bench", "js-engine-benchmark", "v8-v7")
C_DIR = os.path.join(ROOT, "quench-bench", "c-analogues")
CLEAN_ENV_UNSET = ("BUN_OPTIONS", "NODE_OPTIONS", "QUENCH_TRACE")
CLEAN_ENV = {k: v for k, v in os.environ.items() if k not in CLEAN_ENV_UNSET}
REASON_CHARS = 120  # longest refusal reason printed in a note row
Profile = namedtuple("Profile", "collected cg")


@contextmanager
def fresh_environment(no_jit=True):
    """One empty cache per invocation, including instruction and RSS runs."""
    with tempfile.TemporaryDirectory() as cache:
        env = dict(CLEAN_ENV, XDG_CACHE_HOME=cache)
        if no_jit:
            env.update(QUENCH_STARTUP_SNAPSHOT="off", BUN_JSC_useJIT="0")
        yield env


class BenchmarkImage:
    """Identify a benchmark executable and detect replacement between runs."""

    def __init__(self, path):
        requested = quench_path(path)
        self.path = quench_path(os.path.realpath(requested))
        with open(self.path, "rb") as binary:
            fd = binary.fileno()
            self.identity = self._identity(os.fstat(fd))
            if hasattr(os, "posix_fadvise"):
                os.posix_fadvise(fd, 0, 0, os.POSIX_FADV_RANDOM)
            digest = hashlib.sha256()
            for chunk in iter(lambda: binary.read(1024 * 1024), b""):
                digest.update(chunk)
            self.sha256 = digest.hexdigest()
            if hasattr(os, "posix_fadvise"):
                os.posix_fadvise(fd, 0, 0, os.POSIX_FADV_DONTNEED)
        self.check()

    def require_combined_cli(self, no_jit=False):
        # Use the same unscored GCD in each guest, outside the measured cache.
        corpus = os.path.join(ROOT, "tools", "layout-corpus")
        with open(os.path.join(corpus, "combined-cli.json")) as stream:
            probe = json.load(stream)
        flag = interpreter_flag(self.path) if no_jit else None
        with fresh_environment(no_jit) as env:
            for guest in probe["guests"]:
                path = os.path.join(corpus, guest["source"])
                command = guest_command(self.path, flag, path, guest.get("export"))
                result = run([*command, *probe["arguments"]], env=env, timeout=30)
                if result.status or result.out.strip() != probe["expected"]:
                    raise ValueError(f"{self.path} failed the combined quench CLI check for {path}: "
                                     f"{(result.err or result.out)[:180]}")
        self.check()

    @staticmethod
    def _identity(stat):
        return stat.st_dev, stat.st_ino, stat.st_size, stat.st_mtime_ns, stat.st_ctime_ns

    def check(self):
        if self._identity(os.stat(self.path)) != self.identity:
            raise ValueError(f"quench executable changed during measurement: {self.path}")


def fresh_copy(image, work):
    """A new copy of `image` in its own new directory under `work`, so no earlier run's files sit beside it."""
    copy = os.path.join(tempfile.mkdtemp(dir=work), os.path.basename(image))
    shutil.copy2(image, copy)
    return copy


STOCK_RUNNER = ('var r=[];BenchmarkSuite.RunSuites({NotifyResult:function(n,s){r.push(n+": "+s)},'
          'NotifyError:function(n,e){r.push("ERR "+n+" "+e)},NotifyScore:function(s){r.push("Score "+s)}});'
          'console.log(r.join("\\n"))')
K_RUNNER = """
var __quenchK = +process.argv[process.argv.length - 1];
if (!(__quenchK >= 1)) __quenchK = 1;
var __quenchSuites = BenchmarkSuite.suites;
for (var __quenchS = 0; __quenchS < __quenchSuites.length; __quenchS++) {
  var __quenchBenches = __quenchSuites[__quenchS].benchmarks;
  for (var __quenchB = 0; __quenchB < __quenchBenches.length; __quenchB++) {
    var __quenchBench = __quenchBenches[__quenchB];
    __quenchBench.Setup();
    for (var __quenchI = 0; __quenchI < __quenchK; __quenchI++) __quenchBench.run();
    __quenchBench.TearDown();
  }
}
console.log("done " + __quenchK);
"""

# Ordered: the first matching bucket wins (case-insensitive).

def js_program(bench):
    """The program of one V8 v7 bench under the K runner: base.js, the bench, then K_RUNNER."""
    with open(os.path.join(SUITE, "base.js")) as base, open(os.path.join(SUITE, bench + ".js")) as bench_js:
        return base.read() + bench_js.read() + K_RUNNER


def compile_image(q, program, image, env, *, static_source=False):
    """Compiles `program` with `q` into `image`: (compiled, compile seconds, residual instructions, reason).
    reason is None only for a pure image (a residual image: every instruction a staged row or a static fold);
    otherwise it is the refusal's reason, cut to REASON_CHARS. A refused program writes no image."""
    report_path = image + ".report.json"
    flags = ["--static-source"] if static_source else []
    done = run([q, "compile", program, *flags, "-o", image, "--report", report_path], env=env)
    seconds = done.seconds
    try:
        report = json.load(open(report_path))
    except (OSError, ValueError):
        err = done.err.strip().splitlines()
        return False, None, None, (f"compile exit {done.status}: {err[-1] if err else ''}")[:REASON_CHARS]
    residual = report.get("residual") or {}
    instructions = residual.get("instructions")
    if report.get("status") == "refused":
        return False, None, instructions, report.get("reason", "refused")[:REASON_CHARS]
    compiled = done.status == 0
    if report.get("execution_mode") != "residual" or residual.get("status") != "image":
        return compiled, seconds, instructions, "not a pure residual image"
    return compiled, seconds, instructions, None


def profile_env(work):
    """The fixed environment of a callgrind run: PATH and HOME only, a fresh cache, no startup snapshot."""
    return {"PATH": "/usr/bin:/bin", "HOME": os.environ.get("HOME", "/"), "QUENCH_STARTUP_SNAPSHOT": "off",
            "XDG_CACHE_HOME": tempfile.mkdtemp(dir=work)}


def profile_run(label, argv, work, cg, expect=None):
    """The Profile of one clean callgrind run: exit 0 and, when `expect` is given, that line of stdout.
    Raises CallgrindError naming `label` otherwise."""
    try:
        done = callgrind.profile(argv, env=profile_env(work), cg_out=cg)
    except CallgrindError as error:
        raise CallgrindError(f"{label} run not clean\n{error}") from error
    if done.returncode or (expect and expect not in done.stdout.splitlines()):
        raise CallgrindError(f"{label} run not clean (exit {done.returncode})\n{done.stdout + done.stderr}")
    return Profile(done.ir, cg)


def timing_ratios(elapsed, full, cold, start, peak, rss):
    """Project a checked pair of fresh-process measurements onto the three gates."""
    if not all(0 < v < float("inf") for v in (elapsed, full, cold, start, peak, rss)):
        raise ValueError("expected positive finite process measurements")
    return full / elapsed, cold / start, peak / rss
