"""Run Callgrind with the bounded stack-placement retry used by Linux probes."""
import os
import subprocess
import time


def run_callgrind(command, output, *, extra=(), timeout=50, cwd=None):
    """Retry only exact Quench stack-overflow reports, within one time budget."""
    deadline = time.monotonic() + timeout
    last = None
    for start in range(0, 4097, 512):
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise subprocess.TimeoutExpired(command, timeout)
        # Code that calls nothing can write below the stack Valgrind grew automatically.
        # A fresh page placement keeps that write in bounds without changing the measured work.
        child_env = {**os.environ, "START": "x" * start}
        last = subprocess.run(
            ["valgrind", "--tool=callgrind", "--smc-check=all",
             "--main-stacksize=200000000", f"--callgrind-out-file={output}",
             *extra, *command],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
            timeout=remaining, env=child_env, cwd=cwd,
        )
        if last.returncode == 0 or "stack overflow" not in last.stderr:
            return last
    return last
