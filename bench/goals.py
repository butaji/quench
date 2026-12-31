"""Bind each upper bound to one verified workload and one reference."""
from dataclasses import dataclass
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

    def describe(self):
        return f"{self.metric}={self.actual:.12g} limit={self.limit:.12g} remove={self.excess:.12g}"


def performance(suite, mode, measured, reference):
    if len(measured) != 3 or len(reference) != 3:
        raise ValueError("incomplete measurements")
    rss = 0.25 if suite == "js" and mode != "aot" else 0.75
    return [Gap(metric, actual, share * rival)
            for metric, actual, share, rival in zip(
                ("start-ms", "run-ms", "peak-KiB"), measured, (0.75, 0.5, rss), reference)]


def compare(suite, program, mode, rival, measured, reference):
    gaps = performance(suite, mode, measured, reference)
    print(program, mode, "vs", rival, *(g.describe() for g in gaps), flush=True)
    return all(not g.excess for g in gaps)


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
    return [tuple(map(statistics.median, sample)) for sample in samples]
