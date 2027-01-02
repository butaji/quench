"""Bind each upper bound to one verified workload and one reference."""
from dataclasses import dataclass
from math import ceil
import os
from pathlib import Path
import shutil
import statistics
import subprocess
import sys
import tempfile


@dataclass(frozen=True)
class Gap:
    metric: str
    actual: float
    limit: float

    @property
    def excess(self):
        return max(0, self.actual - self.limit)

    @property
    def need(self):
        return ceil(self.actual - self.limit)

    def define(self, definitions, prefix):
        # Preserve slack. A slower or larger candidate supplies a negative saving.
        need = self.need
        name = f"{prefix}-{self.metric}"
        definitions.append(f"(def ({name} saved) (max 0 (- {need} saved)))")
        definitions.append(f"(def ({name}-unit removed fixed count) "
                           f"(let (room (- removed fixed {need})) "
                           f"(if (or (<= count 0) (< removed 0) (> removed {int(self.actual)}) "
                           f"(< fixed 0) (> fixed {int(self.limit)}) (< room 0)) -1 (/ room count))))")
        # Inverse question: how many identical savings must the rewrite reach?
        # Divide before comparing to avoid overflowing a candidate's total.
        definitions.append(f"(def ({name}-minimum saving fixed available) "
                           f"(if (or (<= saving 0) (< fixed 0) (> fixed {int(self.limit)}) (< available 0)) -1 "
                           f"(let (gap ({name} (- 0 fixed)) n (if gap (+ 1 (/ (- gap 1) saving)) 0)) "
                           f"(if (<= n (min available (/ {int(self.actual)} saving))) n -1))))")
        return need <= 0

    def describe(self):
        return f"{self.metric}={self.actual:.12g} limit={self.limit:.12g} remove={self.excess:.12g}"


def performance_shares(suite, mode):
    """Return the startup, runtime and RSS gate shares for this suite/mode."""
    rss = 0.25 if suite == "js" and mode != "aot" else 0.75
    return {"startup": 0.75, "runtime": 0.5, "rss": rss}


def performance(suite, mode, measured, reference):
    if len(measured) != 3 or len(reference) != 3:
        raise ValueError("incomplete measurements")
    shares = performance_shares(suite, mode)
    # Convert ms and KiB to ns and bytes. Keep half-ns medians exact.
    def units(value, scale):
        return round(2 * scale * value) / 2

    return [Gap(metric, units(actual, scale), share * units(rival, scale))
            for (metric, scale, share), actual, rival in zip(
                (("start-ns", 10**6, shares["startup"]),
                 ("run-ns", 10**6, shares["runtime"]),
                 ("rss-bytes", 1024, shares["rss"])),
                measured, reference)]


def choices(definitions, suite, builds, trials):
    """One build must satisfy every measured bound. Keep partial progress separate."""
    if len(builds) < 2 or not trials:
        raise ValueError("missing builds or trials")
    checks = []
    for prefix, bounds in trials:
        if len(bounds) != len(builds) or len({(b.metric, b.limit) for b in bounds}) != 1:
            raise ValueError("incomplete or incomparable trial")
        base = bounds[0]
        name = f"{prefix}-{base.metric}"
        # Subtract rounded obligations, so a half-ns median cannot round into a pass.
        cases = " ".join(f"{i} {base.need - b.need}" for i, b in enumerate(bounds[1:], 1))
        definitions.append(f"(def ({name}-left pick) ({name} (case pick {cases} 0)))")
        checks.append(f"{name}-left")
    for rule, op, test in [("fits", "and", "(= ({0} pick) 0)"),
                           ("safe", "and", "(<= ({0} pick) ({0} 0))"),
                           ("gains", "or", "(< ({0} pick) ({0} 0))")]:
        terms = " ".join(test.format(name) for name in checks)
        definitions.append(f"(def ({suite}-{rule} pick) ({op} {terms}))")
    for i, build in enumerate(builds):
        print(suite, "choice", i, build)
    for name, test in [("solution", "({0}-fits {1})"),
                       ("progress", "(and ({0}-safe {1}) ({0}-gains {1}))")]:
        cases = " ".join(f"{test.format(suite, i)} {i}" for i in range(len(builds)))
        definitions.append(f"(def ({suite}-{name}) (if {cases} -1))")


def shared_reach(definitions, prefix, bounds):
    """Least common application count for signed net savings per application."""
    # A deficit requires positive savings. Costs on other axes must fit their
    # slack at that same count. Divide first so a large proposal cannot wrap.
    args = " ".join(g.metric for g in bounds)
    needs, checks, count = [], [], "0"
    for g in bounds:
        unit = g.metric
        if g.need > 0:
            n = "n-" + unit
            needs.append(f"{n} ({prefix}-{unit}-minimum {unit} 0 available)")
            checks.append(f"(< {n} 0)")
            count = f"(max {count} {n})"
        else:
            checks.append(f"(< {unit} (- 0 (/ {-g.need} divisor)))")
        checks.append(f"(> {unit} (/ {int(g.actual)} divisor))")
    definitions.append(f"(def ({prefix}-reach available {args}) "
                       f"(let ({' '.join(needs)} n {count} divisor (max 1 n)) "
                       f"(if (< available 0) -1 (= n 0) {-1 if needs else 0} "
                       f"(or {' '.join(checks)}) -1 n)))")


def compare(suite, program, mode, rivals, measured, references, definitions, candidates=(), trials=None,
            *, startup_bytes=None):
    prefix = f"{program}-{mode}"
    for i, (rival, ref) in enumerate(zip(rivals, references), 1):
        gaps = performance(suite, mode, measured, ref)
        print(prefix, f"ref{i}", rival, *(g.describe() for g in gaps), flush=True)
        for gap in gaps:
            gap.define(definitions, f"{prefix}-ref{i}")
    best = [min(column) for column in zip(*references)]
    bounds = performance(suite, mode, measured, best)
    # Optimistic model for launch-only changes. Independent medians can invert.
    start, run, _ = bounds
    body = Gap("body-run-ns", max(0, run.actual - start.actual), run.limit)
    body.define(definitions, prefix)
    if run.excess:
        print(prefix, body.describe(), flush=True)
    # A zero-invocation launch is a control, not a deduction from the score.
    # What if all additional work and memory after startup disappeared?
    if startup_bytes is not None:
        for goal, init in zip(bounds[1:], (bounds[0].actual, startup_bytes)):
            control = Gap("init-" + goal.metric, init, goal.limit)
            control.define(definitions, prefix)
            if goal.excess:
                print(prefix, control.describe(), flush=True)
    if candidates:
        other = [performance(suite, mode, sample, best) for sample in candidates]
        trials.extend((prefix, column) for column in zip(bounds, *other))
    passed = [g.define(definitions, prefix) for g in bounds]
    shared_reach(definitions, prefix, bounds)
    return passed


def launcher(directory):
    launch = directory / "launch"
    source = Path(__file__).parent / "awfy/launch.c"
    static = ["-static"] * sys.platform.startswith("linux")  # a small one: its own pages are the floor of what is counted for the child
    subprocess.run(["cc", "-O2", *static, source, "-o", launch], check=True)
    return launch


def as_started(program):
    """Linux counts the whole block of cached file pages around a touched one. How large the blocks are depends on who
    read or wrote the file last: one and the same quench took 830 or 1876 KiB. So each program's file is read anew, by running it."""
    path = shutil.which(program)
    if path and hasattr(os, "posix_fadvise"):
        fd = os.open(path, os.O_RDONLY)
        try:
            os.fsync(fd)
            os.posix_fadvise(fd, 0, 0, os.POSIX_FADV_DONTNEED)
        finally:
            os.close(fd)


def measure(launch, commands, starts, runs):
    """Each command supplies (argv, expected bytes) for startup and full work."""
    if min(starts, runs) < 1:
        raise ValueError("need positive sample counts")
    samples = [[[], [], []] for _ in commands]
    startup_bytes = 0
    for program, command in {str(pair[0][0][0]): pair[0][0] for pair in commands}.items():
        as_started(program)
        subprocess.run(command, capture_output=True, timeout=55)
    with tempfile.TemporaryFile() as output:
        order = list(zip(commands, samples))
        for stage, count in enumerate((starts, runs)):
            for trial in range(count):
                for pair, sample in (reversed(order) if trial % 2 else order):
                    command, expected = pair[stage]
                    output.seek(0)
                    output.truncate()
                    fd = output.fileno()
                    result = subprocess.run([launch, str(fd), *command], pass_fds=(fd,),
                                            capture_output=True, timeout=55, check=True)
                    status, ns, rss = map(int, result.stdout.split())
                    output.seek(0)
                    if status or (expected is not None and output.read() != expected):
                        raise RuntimeError(f"{command} status {status}, verification failed")
                    sample[stage].append(ns / 1e6)
                    if sys.platform != "darwin":
                        rss *= 1024
                    if stage:
                        sample[2].append(rss / 1024)
                    elif sample is samples[0]:
                        startup_bytes = max(startup_bytes, rss)
    return [(statistics.median(s), statistics.median(t), max(m)) for s, t, m in samples], startup_bytes
