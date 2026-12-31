"""Bind each upper bound to one verified workload and one reference."""
from dataclasses import dataclass
from math import ceil
from pathlib import Path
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

    def define(self, definitions, prefix):
        # Preserve slack. A slower or larger candidate supplies a negative saving.
        need = ceil(self.actual - self.limit)
        definitions.append(f"(def ({prefix}-{self.metric} saved) (max 0 (- {need} saved)))")
        return need <= 0

    def describe(self):
        return f"{self.metric}={self.actual:.12g} limit={self.limit:.12g} remove={self.excess:.12g}"


def performance(suite, mode, measured, reference):
    if len(measured) != 3 or len(reference) != 3:
        raise ValueError("incomplete measurements")
    rss = 0.25 if suite == "js" and mode != "aot" else 0.75
    # Convert ms and KiB to ns and bytes. Keep half-ns medians exact.
    def units(value, scale):
        return round(2 * scale * value) / 2

    return [Gap(metric, units(actual, scale), share * units(rival, scale))
            for (metric, scale, share), actual, rival in zip(
                (("start-ns", 10**6, 0.75), ("run-ns", 10**6, 0.5), ("rss-bytes", 1024, rss)),
                measured, reference)]


def compare(suite, program, mode, rivals, measured, references, definitions):
    prefix = f"{program}-{mode}"
    for i, (rival, ref) in enumerate(zip(rivals, references), 1):
        gaps = performance(suite, mode, measured, ref)
        print(prefix, f"ref{i}", rival, *(g.describe() for g in gaps), flush=True)
        for gap in gaps:
            gap.define(definitions, f"{prefix}-ref{i}")
    best = [min(column) for column in zip(*references)]
    return [g.define(definitions, prefix) for g in performance(suite, mode, measured, best)]


def launcher(directory):
    launch = directory / "launch"
    source = Path(__file__).parent / "awfy/launch.c"
    subprocess.run(["cc", "-O2", source, "-o", launch], check=True)
    return launch


def measure(launch, commands, starts, runs):
    """Each command supplies (argv, expected bytes) for startup and full work."""
    if min(starts, runs) < 1:
        raise ValueError("need positive sample counts")
    samples = [[[], [], []] for _ in commands]
    with tempfile.TemporaryFile() as output:
        for stage, count in enumerate((starts, runs)):
            for _ in range(count):
                for pair, sample in zip(commands, samples):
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
                    if stage:
                        sample[2].append(rss / (1024 if sys.platform == "darwin" else 1))
    return [(statistics.median(s), statistics.median(t), max(m)) for s, t, m in samples]
