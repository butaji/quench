#!/usr/bin/env python3
"""The V8 v7 benchmarks, one at a time, in fresh processes: startup, peak memory, score.

python3 bench/v8v7.py DIR ENGINE... [--only richards,splay] [--runs 3] [--limit 50]

DIR holds the V8 v7 sources (base.js, richards.js, ...). ENGINE is NAME=COMMAND, e.g. qjs=/usr/bin/qjs.
  startup  process start until the first iteration can start (the program is loaded, ms, best of 5 x runs)
  memory   peak RSS of the whole process while it scores (KiB, wait4's ru_maxrss, median)
  score    the suite's own score of that benchmark (at least one second of runs, median)
A benchmark is won when startup < 0.75 x, memory < 0.25 x and score > 2 x the best of the other engines.
An engine that fails, or passes --limit seconds, gets the reason in place of the number.
"""
import argparse, os, resource, shlex, statistics, subprocess, sys, tempfile, threading, time
from pathlib import Path

BENCHES = ["richards", "deltablue", "crypto", "raytrace", "earley-boyer", "regexp", "splay", "navier-stokes"]
SAY = "var say_ = typeof print === 'function' ? print : function (x) { console.log(x); };\n"
READY = SAY + "say_('READY');\n"
SCORE = SAY + """BenchmarkSuite.RunSuites({
  NotifyResult: function (name, result) { say_('RESULT ' + name + ' ' + result); },
  NotifyError: function (name, error) { say_('ERROR ' + name + ' ' + error); },
  NotifyScore: function (score) { say_('SCORE ' + score); } });
"""


def once(command, limit):
    """Runs one process: (milliseconds, peak KiB, output) or (None, None, reason)."""
    with tempfile.TemporaryFile() as out:
        start = time.monotonic_ns()
        p = subprocess.Popen(command, stdout=out, stderr=subprocess.STDOUT)
        late = threading.Event()
        timer = threading.Timer(limit, lambda: (late.set(), p.kill()))
        timer.start()
        _, status, used = os.wait4(p.pid, 0)
        took = (time.monotonic_ns() - start) / 1e6
        timer.cancel()
        p.returncode = os.waitstatus_to_exitcode(status)
        out.seek(0)
        text = out.read().decode(errors="replace").strip()
    if late.is_set():
        return None, None, f">{limit}s"
    if p.returncode:
        return None, None, (text.splitlines() or [f"exit {p.returncode}"])[0][:60]
    return took, used.ru_maxrss, text


def measure(command, ready, score, runs, limit):
    row = {}
    times = [once(command + [ready], limit) for _ in range(5 * runs)]
    bad = [t[2] for t in times if t[0] is None or t[2] != "READY"]
    row["startup"] = bad[0][:60] if bad else min(t[0] for t in times)
    scores, peaks = [], []
    for _ in range(runs):
        _, peak, text = once(command + [score], limit)
        said = [line for line in text.splitlines() if line.startswith("SCORE ")]
        if not said or "ERROR" in text:
            row["score"] = row["memory"] = text.splitlines()[0][:60] if text else "no score"
            return row
        scores.append(float(said[0].split()[1]))
        peaks.append(peak)
    row["score"], row["memory"] = statistics.median(scores), statistics.median(peaks)
    return row


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("dir", type=Path)
    ap.add_argument("engines", nargs="+")
    ap.add_argument("--only", default=",".join(BENCHES))
    ap.add_argument("--runs", type=int, default=3)
    ap.add_argument("--limit", type=float, default=50)
    a = ap.parse_args()
    engines = [(n, shlex.split(c)) for n, c in (e.split("=", 1) for e in a.engines)]
    base = (a.dir / "base.js").read_text()
    with tempfile.TemporaryDirectory() as tmp:
        for bench in a.only.split(","):
            text = base + "\n" + (a.dir / f"{bench}.js").read_text() + "\n"
            # Node and Bun run a .cjs file as sloppy code; the suite assigns globals it never declares.
            for ext in ("js", "cjs"):
                Path(tmp, f"{bench}-ready.{ext}").write_text(text + READY)
                Path(tmp, f"{bench}-score.{ext}").write_text(text + SCORE)
            for name, command in engines:
                ext = "cjs" if Path(command[0]).name in ("node", "bun") else "js"
                row = measure(command, f"{tmp}/{bench}-ready.{ext}", f"{tmp}/{bench}-score.{ext}", a.runs, a.limit)
                cells = [f"{row[k]:>12.1f}" if isinstance(row[k], float) or isinstance(row[k], int) else f"{row[k]:>12}"
                         for k in ("startup", "memory", "score")]
                print(f"{bench:14} {name:8}", *cells, flush=True)


if __name__ == "__main__":
    main()
