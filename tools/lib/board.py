#!/usr/bin/env python3
"""The benchmark and AOT tools' shared core: the clean run environment, the stock and K-run programs of the V8 v7
suite, the peak-RSS launcher, the image compile with its refusal reading, and callgrind runs of a program at fixed env.
Driver scripts import it from here (tools/lib is on their sys.path)."""
import json, os, shutil, subprocess, tempfile, time
from collections import namedtuple

import callgrind
from callgrind import CallgrindError

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SUITE = os.path.join(ROOT, "quench-bench", "js-engine-benchmark", "v8-v7")
C_DIR = os.path.join(ROOT, "quench-bench", "c-analogues")
CLEAN_ENV_UNSET = ("BUN_OPTIONS", "NODE_OPTIONS", "QUENCH_TRACE")
CLEAN_ENV = {k: v for k, v in os.environ.items() if k not in CLEAN_ENV_UNSET}
REASON_CHARS = 120  # longest refusal reason printed in a note row
Profile = namedtuple("Profile", "collected cg")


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


# Peak RSS is read by a small C launcher that traces the engine to its exit and reads its VmHWM there, while its memory
# is still mapped. Not ru_maxrss: Linux carries the forking process's resident high-water mark across execve (a child
# of this Python process would report Python's ~13 MB, a child of a C launcher its ~260 KB), and on kernels whose RSS
# counters are per CPU it reads a small process's peak as up to hundreds of KB low (a 96 KB image read 0 KB).
# VmHWM belongs to the image execve built, sums the per-CPU counters, and is the same reading for every engine.
LAUNCHER_C = r"""
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
#include <sys/ptrace.h>
#include <sys/wait.h>
static long peak_kb(pid_t pid) {
    char path[64], line[256]; long kb = -1;
    snprintf(path, sizeof path, "/proc/%d/status", pid);
    FILE *f = fopen(path, "r");
    while (f && fgets(line, sizeof line, f)) if (!strncmp(line, "VmHWM:", 6)) sscanf(line + 6, "%ld", &kb);
    if (f) fclose(f);
    return kb;
}
int main(int argc, char **argv) {
    pid_t pid = fork();
    if (pid == 0) { ptrace(PTRACE_TRACEME, 0, 0, 0); execvp(argv[2], argv + 2); _exit(127); }
    int status; long kb = -1;
    waitpid(pid, &status, 0);  /* the stop at execve */
    if (WIFSTOPPED(status)) {
        ptrace(PTRACE_SETOPTIONS, pid, 0, PTRACE_O_TRACEEXIT | PTRACE_O_EXITKILL);
        ptrace(PTRACE_CONT, pid, 0, 0);
        while (waitpid(pid, &status, 0) == pid && WIFSTOPPED(status)) {
            int sig = WSTOPSIG(status);
            if (status >> 8 == (SIGTRAP | (PTRACE_EVENT_EXIT << 8))) { kb = peak_kb(pid); sig = 0; }
            else if (sig == SIGTRAP) sig = 0;
            ptrace(PTRACE_CONT, pid, 0, sig);
        }
    }
    FILE *f = fopen(argv[1], "w"); fprintf(f, "%ld\n", kb); fclose(f);
    return WIFEXITED(status) ? WEXITSTATUS(status) : 128 + WTERMSIG(status);
}
"""
LAUNCHER = None


def launcher(work):
    global LAUNCHER
    if LAUNCHER is None:
        source, exe = os.path.join(work, "rss-run.c"), os.path.join(work, "rss-run")
        open(source, "w").write(LAUNCHER_C)
        subprocess.run(["cc", "-O2", "-o", exe, source], check=True)
        LAUNCHER = exe
    return LAUNCHER


def run(argv, env=None):
    """(stdout, exit status, peak RSS in KiB) of one run."""
    peak_file = LAUNCHER + ".peak"
    proc = subprocess.run([LAUNCHER, peak_file] + argv, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env or CLEAN_ENV)
    out = proc.stdout.decode(errors="replace")
    return out, proc.returncode, int(open(peak_file).read())


def compile_image(q, program, image, env):
    """Compiles `program` with `q` into `image`: (compiled, compile seconds, residual instructions, reason).
    reason is None only for a pure image (a residual image: every instruction a staged row or a static fold);
    otherwise it is the refusal's reason, cut to REASON_CHARS. A refused program writes no image."""
    report_path = image + ".report.json"
    command = [q, "compile", program, "-o", image, "--report", report_path]
    began = time.perf_counter()
    proc = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=env)
    seconds = time.perf_counter() - began
    try:
        report = json.load(open(report_path))
    except (OSError, ValueError):
        err = proc.stderr.decode(errors="replace").strip().splitlines()
        return False, None, None, (f"compile exit {proc.returncode}: {err[-1] if err else ''}")[:REASON_CHARS]
    residual = report.get("residual") or {}
    instructions = residual.get("instructions")
    if report.get("status") == "refused":
        return False, None, instructions, report.get("reason", "refused")[:REASON_CHARS]
    compiled = proc.returncode == 0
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
