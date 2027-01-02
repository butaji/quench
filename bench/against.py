#!/usr/bin/env python3
"""Compare seeded Lua programs across Quench execution modes and matched reference engines."""

import argparse
import json
import os
import platform
import random
import shlex
import shutil
import signal
import statistics
import subprocess
import sys
import tempfile
import time
from collections import Counter
from concurrent.futures import FIRST_COMPLETED, ProcessPoolExecutor, wait
from contextlib import redirect_stdout
from pathlib import Path

import instant
import lua_programs
import lua_pressure

ROOT = Path(__file__).resolve().parents[1]
# The complete program and runtime are in one module, optimized together.
FLAGS = ["-O3", "-march=native", "-no-pie"]


def local(name):
    path = ROOT / "target" / name
    return str(path) if os.access(path, os.X_OK) else None


def compiler():
    return (local("clang-19") or shutil.which("clang-19") or shutil.which("clang") or
            str(Path.home() / "llvm/usr/bin/clang-19"))


def edges():
    """Python divmod and Lua //,% both round towards minus infinity."""
    divisors = [3, 4, 31, 997, 65537, (1 << 47) - 1, 1 << 47]
    limit = 1 << 63
    values = {0, 1, -1, -limit, 1 - limit, limit - 1, limit - 2}
    for d in divisors:
        for x in (d, ((limit - 1) // d) * d):
            values.update(sign * (x + k) for sign in (1, -1) for k in (-1, 0, 1)
                          if -limit <= sign * (x + k) < limit)
    values = sorted(values)
    rows = ", ".join(hex(x % (2 * limit)) for x in values)
    body = "".join(f"  print(a // {d}, a % {d})\n" for d in divisors)
    want = "".join(f"{x // d}\t{x % d}\n" for x in values for d in divisors)
    return f"local t = {{{rows}}}\nfor i = 1, #t do\n  local a = t[i]\n{body}end\n", want.encode()


def run(*cmd, want=None, probe=False):
    left = deadline - time.monotonic()
    if left <= 0:
        raise RuntimeError("time budget exhausted, retry the last seed separately")
    # A timeout must also stop the image launched by a probe or Clang's linker.
    with subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True) as proc:
        try:
            out, err = proc.communicate(timeout=left)
        except BaseException:
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            proc.wait()
            raise
    if proc.returncode:
        raise RuntimeError(f"{cmd} exited {proc.returncode}\n{err[-1500:].decode(errors='replace')}")
    if want is not None and out != want:
        raise RuntimeError(f"{cmd} output mismatch\nexpected {want[:300]!r}\nreceived {out[:300]!r}")
    if probe:
        try:
            return int(err)
        except ValueError:
            raise RuntimeError(f"invalid probe result {err[:200]!r}")
    return out


def clang_steps(clang, ir, image):
    # Optimize the module once. Both ordinary runs and resumable fixes then
    # generate machine code from that bitcode without repeating the IR passes.
    bc = ir.with_suffix(".bc")
    return {"optimize": (clang, *FLAGS, "-emit-llvm", "-c", ir, "-o", bc),
            "link": (clang, *FLAGS, "-Xclang", "-disable-llvm-passes", bc, "-lm", "-o", image)}


def link(args, ir, image):
    global deadline
    if not args.staged:
        run(args.clang, *FLAGS, ir, "-lm", "-o", image)
        return
    for stage, command in clang_steps(args.clang, ir, image).items():
        deadline = time.monotonic() + instant.STAGE_SECONDS
        details = {"ir_bytes": ir.stat().st_size} if stage == "optimize" else {}
        instant.event(args, ir.parent.name, stage, **details)
        run(*command)
    deadline = time.monotonic() + instant.STAGE_SECONDS


def build(args, case, source):
    global deadline
    images = {"aot": case / "aot", "clang": case / "clang"}
    instant.event(args, case.name, "aot")
    run(args.quench, "--blocks", case / "aot.blocks", "aot", source, images["aot"])
    if args.before:
        images["before"] = case / "before"
        run(args.before, "aot", source, images["before"])
    ir = case / "program.ll"
    if args.staged:
        deadline = time.monotonic() + instant.BUILD_SECONDS
    instant.event(args, case.name, "llvm")
    run(args.printer, "aot-llvm", source, ir)
    link(args, ir, images["clang"])
    return images


def diagnose(case, images, code):
    facts = run(sys.executable, ROOT / "benches/lacks.py", case / "aot.blocks")
    (case / "facts.txt").write_bytes(facts)
    print(f"{case} {facts.decode().strip()}\n  replay: sh {shlex.quote(str(case / 'replay.txt'))}", flush=True)
    if code:
        # Reuse the primitive benchmarks' differential instruction counts.
        sys.path.insert(0, str(ROOT / "benches"))
        import round as profile
        profile.out = case
        counts = profile.per_step({k: [v] for k, v in images.items()}, "loop", 1,
                                  rounds=5000, deadline=deadline)
        with (case / "hot.txt").open("w") as hot:
            for name, image in images.items():
                print(f"{case} {name} {sum(counts[name].values()):.2f} instructions/iteration", flush=True)
                with redirect_stdout(hot):
                    profile.show(name, image, counts[name])
    elif platform.system() == "Linux" and platform.machine() == "x86_64" and shutil.which("objdump"):
        for name, image in images.items():
            flags = ["-d"] if name == "clang" else ["-D", "-b", "binary", "-mi386:x86-64"]
            (case / f"{name}.s").write_bytes(run("objdump", *flags, image))


# Raw ratios use Quench/reference. Throughput inverts work time.
WIN_NUM, WIN_DEN = 11, 10
WIN = WIN_NUM / WIN_DEN
TARGETS = {"startup": WIN_DEN / WIN_NUM, "throughput": WIN, "memory": WIN_DEN / WIN_NUM}


# The compiled pair comes from build(). Interpreted modes share the script.
MODES = {"NOJ": (("--no-jit",), "lua55", "lua5.5/lua"), "DEF": ((), "luajit", "luajit/bin/luajit")}
LANES = (*MODES, "AOT")
ORDER = {f"{later}>{earlier}": (later, earlier) for earlier, later in zip(LANES, LANES[1:])}


def modes(generator):
    return LANES if generator == "portable" else ("",)


def qualify(lane, key):
    if not lane:
        return key
    label = {"aot": "quench", "clang": "reference"}.get(key, key)
    return f"{lane}.{label}"


def commands(args, lane, source, images, candidate=None):
    if lane not in MODES:
        return images
    switches, engine, _ = MODES[lane]
    pair = {"aot": (args.quench, *switches, source)}
    if candidate:
        pair["candidate"] = (candidate, *switches, source)
    if not candidate or "clang" in images:
        pair["clang"] = (getattr(args, engine), source)
    return pair


def measure(args, images, source, rounds, outputs=None):
    images = {k: p if isinstance(p, tuple) else (p,) for k, p in images.items()}
    oracle = [args.lua] if args.lua else [args.quench, "--no-jit"]
    outputs = {} if outputs is None else outputs
    probes = [("startup_ns", "0")]
    if args.generator in lua_programs.PROFILED:
        probes.append(("setup_ns", "-1"))
    probes.append(("full_ns", str(rounds)))
    for n in dict.fromkeys([*(n for _, n in probes), "1", "4", "5", "6", "17"]):
        if n not in outputs:
            outputs[n] = run(*oracle, source, n)
        if not outputs[n]:
            raise RuntimeError(f"{source} produced no result")
        for image in images.values():
            run(*image, n, want=outputs[n])

    if args.verify_only:
        return None
    instant.event(args, source.parent.name, "measure", rounds=rounds, trials=args.trials)
    samples = {name: [] for name in images}
    for trial in range(args.trials):
        order = 1 if trial % 2 == 0 else -1
        for name in list(images)[::order]:
            times = {}
            for key, n in probes[::order]:
                times[key] = run(args.probe, "ns", *images[name], n, want=outputs[n], probe=True)
            samples[name].append(times)
        for name in list(images)[::-order]:
            samples[name][-1]["peak_kib"] = run(args.probe, "rss", *images[name], str(rounds),
                                                want=outputs[str(rounds)], probe=True)
    return samples


def mad(xs):
    mid = statistics.median(xs)
    return statistics.median(abs(x - mid) for x in xs)


def meets(native, reference):
    return WIN_NUM * native <= WIN_DEN * reference


def supported(count, total):
    return total >= 5 and count * 5 >= total * 4


def targets(generator):
    goals = {qualify(lane, name): value for lane in modes(generator) for name, value in TARGETS.items()}
    if generator == "portable":
        goals.update({qualify(step, name): 1 for step in ORDER for name in TARGETS})
    return goals


def unmet(metrics, generator=None):
    return [name for name in targets(generator) if metrics.get(name, {}).get("status") != "pass"]


def mode_order(samples, rounds):
    """Only compare modes timed in the same alternating trials."""
    scores = {}
    for step, (later, earlier) in ORDER.items():
        if later in samples and earlier in samples:
            scores.update(assess(dict(aot=samples[later], clang=samples[earlier]), rounds, step))
    return scores


def assess(samples, rounds, lane=""):
    strict = lane in ORDER
    metrics = {}
    for metric, target in TARGETS.items():
        noise = []
        values = {}
        for name in ("aot", "clang"):
            rows = samples[name]
            if metric == "throughput":
                baseline = [row.get("setup_ns", row["startup_ns"]) for row in rows]
                xs = [row["full_ns"] - b for row, b in zip(rows, baseline)]
                # Do not attribute launcher variance to an optimized-away loop.
                if min(baseline) <= 0 or statistics.median(xs) <= max(
                        3 * mad(xs), 3 * mad(baseline), statistics.median(baseline) / 4):
                    noise.append(name)
            elif metric == "memory":
                xs = [row["peak_kib"] for row in rows]
            else:
                xs = [row["startup_ns"] for row in rows]
            if min(xs) <= 0 and name not in noise:
                noise.append(name)
            values[name] = xs
        result = dict(target=1 if strict else target, status="unmeasurable", ratio=None, factor=None, noisy=[qualify(lane, n) for n in noise],
                      outright="unmeasurable", pairs_won=0, pairs_lost=0)
        metrics[qualify(lane, metric)] = result
        if noise:
            continue
        native, reference = values.values()
        n = len(native)
        a, b = map(statistics.median, (native, reference))
        # Keep historical ratios alongside a higher-is-better factor for all costs.
        won = sum(x < y for x, y in zip(native, reference))
        lost = sum(x > y for x, y in zip(native, reference))
        wins = won if strict else sum(meets(x, y) for x, y in zip(native, reference))
        comparison = "win" if a < b else "loss" if a > b else "tie"
        count = {"win": won, "loss": lost, "tie": n - won - lost}[comparison]
        status = "miss" if not meets(a, b) else "pass" if supported(wins, n) else "inconclusive"
        if strict:
            status = {"win": "pass", "tie": "tie", "loss": "inversion"}[comparison] if supported(count, n) else "inconclusive"
        speed = metric == "throughput"
        result.update(outright=comparison if supported(count, n) else "inconclusive",
                      pairs_won=won, pairs_lost=lost, status=status, ratio=b / a if speed else a / b,
                      pairs_met=wins, factor=b / a, aot=rounds * 1e9 / a if speed else a, clang=rounds * 1e9 / b if speed else b)
        if lane:
            left, right = ORDER.get(lane, ("quench", "reference"))
            result[left], result[right] = result.pop("aot"), result.pop("clang")
    return metrics


def compare(args, seed, case, cpu):
    global deadline
    started = time.monotonic()
    source = case / "program.lua"
    if seed == "edges":
        text, want = edges()
        source.write_text(text)
        for image in build(args, case, source).values():
            run(image, want=want)
        print(f"{case} {len(want.splitlines())} signed divmod pairs agree with Python")
        return True
    spec = lua_programs.coverage(seed, args.suite, args.size, args.complexity, args.generator, args.pressure)
    rounds = args.rounds or lua_programs.rounds_for(spec)
    meta = dict(spec, seed=seed, rounds=rounds, win_factor=WIN,
                oracle=args.lua or "Quench --no-jit",
                clang=args.version, host=platform.platform(), cpu=cpu, flags=FLAGS, staged=args.staged)
    text = lua_programs.render(seed, spec)
    source.write_text(text)
    if args.generator == "v2":
        import lua_grammar
        meta["grammar"] = lua_grammar.coverage(text)
    if args.generator == "portable":
        meta["engines"] = args.engines
    if args.generator in lua_programs.PROFILED:
        meta["throughput_baseline"] = "setup_ns"
    meta["sha256"] = dict(source=instant.digest(source), **instant.driver_hashes(args))
    if args.instant and any(meta["sha256"][k] != value for k, value in args.driver_sha.items()):
        raise RuntimeError("compiler drivers changed during the search")
    instant.save(case / "case.json", meta)
    instant.event(args, seed, "generated", size=meta["size"], complexity=meta["complexity"],
                  band=meta.get("pressure", {}).get("band"))
    metrics, samples, errors = {}, {}, {}
    built = 0
    outputs, direct = {}, {}
    for lane in modes(args.generator):
        try:
            if lane:
                deadline = time.monotonic() + instant.STAGE_SECONDS
                instant.event(args, seed, "lane", lane=lane)
            if lane in MODES:
                images = commands(args, lane, source, {})
            else:
                before = time.monotonic()
                try:
                    images = build(args, case, source)
                finally:
                    built = time.monotonic() - before
            instant.event(args, seed, "oracle")
            measured = measure(args, images, source, rounds, outputs)
            if measured is not None:
                direct[lane] = images["aot"]
                scores = assess(measured, rounds, lane)
                metrics.update(scores)
                samples.update({qualify(lane, name): rows for name, rows in measured.items()})
                if lane:
                    instant.event(args, seed, "measured", lane=lane, metrics=scores,
                                  wins={k: m.get("factor") for k, m in scores.items()},
                                  misses=[k for k, m in scores.items() if m["status"] != "pass"])
        except (RuntimeError, OSError, subprocess.TimeoutExpired) as error:
            if not lane:
                raise
            errors[lane] = str(error)
            instant.event(args, seed, "lane-error", lane=lane, error=str(error)[:500])
    if any(set(pair) <= direct.keys() for pair in ORDER.values()):
        deadline = time.monotonic() + instant.STAGE_SECONDS
        instant.event(args, seed, "order", modes=list(direct))
        try:
            paired = measure(args, direct, source, rounds, outputs)
            samples.update({f"order.{k}": v for k, v in paired.items()})
            ordering = mode_order(paired, rounds)
            metrics.update(ordering)
            instant.event(args, seed, "ordered", metrics=ordering,
                          verdicts={k: m["status"] for k, m in ordering.items()})
        except (RuntimeError, OSError, subprocess.TimeoutExpired) as error:
            errors["order"] = str(error)
    elapsed = time.monotonic() - started
    if args.generator == "portable":
        if (case / "program.ll").exists():
            meta["ir_bytes"] = (case / "program.ll").stat().st_size
        meta["images"] = {name: instant.digest(case / name) for name in ("aot", "clang") if (case / name).exists()}
        meta["expected_stdout"] = {n: v.decode("ascii") for n, v in outputs.items()}
    if errors:
        meta["errors"] = errors
        (case / "error.txt").write_text(json.dumps(errors, indent=2))
    if args.verify_only:
        if args.compact and not errors:
            instant.cleanup(case)
        print(f"{case} {'failed' if errors else 'verified'} in {elapsed:.2f}s", flush=True)
        return not errors
    # One longer attempt when launcher noise obscures the work. The choice
    # depends only on measurability. Always keep the full second result.
    if (args.generator != "portable" and args.rounds is None and metrics["throughput"]["status"] == "unmeasurable"
            and deadline - time.monotonic() > 5 * (elapsed - built) + 2):
        calibration = dict(meta, samples=samples, metrics=metrics)
        instant.save(case / "calibration.json", calibration)
        rounds *= 4
        print(f"{case} retrying noisy throughput at {rounds} trips", flush=True)
        meta["rounds"] = rounds
        instant.save(case / "case.json", meta)
        replay = case / "replay.txt"
        replay.write_text(f"{replay.read_text().strip()} --rounds {rounds}\n")
        samples = measure(args, images, source, rounds)
        metrics = assess(samples, rounds)
        elapsed = time.monotonic() - started
    misses = unmet(metrics, args.generator)
    report = dict(meta, passed=not misses, misses=misses, metrics=metrics, samples=samples,
                  build_seconds=built, elapsed_seconds=elapsed)
    instant.save(case / "times.json", report)
    results = []
    for name, m in metrics.items():
        ratio = f'{m["factor"]:.3f}x' if m["ratio"] is not None else ",".join(m["noisy"])
        gate = ">1×" if m["target"] == 1 else f"{WIN}×"
        results.append(f'{name} {ratio} {m["outright"]} ({gate} {m["status"]})')
    print(f"{case} Quench win factors  {'  '.join(results)}  build {built:.2f}s total {elapsed:.2f}s", flush=True)
    if args.compact and args.matrix and not args.code and "AOT" not in errors:
        for name in ("aot.blocks", "program.ll", "program.bc"):
            (case / name).unlink(missing_ok=True)
    elif not errors and (args.code or (misses and not args.instant)):
        diagnose(case, images, args.code)
    elif not misses and args.compact:
        instant.cleanup(case)
    return not misses


def result(case):
    row = dict(case=str(case), replay=str(case / "replay.txt"), status="verified")
    if (case / "case.json").exists():
        meta = json.loads((case / "case.json").read_text())
        row.update({k: meta[k] for k in ("generator", "pressure", "grammar", "sha256", "rounds") if k in meta})
    if (case / "times.json").exists():
        data = json.loads((case / "times.json").read_text())
        if "errors" in data:
            row["errors"] = data["errors"]
        row.update(status="pass" if data["passed"] else "miss", rounds=data["rounds"],
                   metrics=data["metrics"], misses=data["misses"])
    if (case / "error.txt").exists():
        row.update(status="error", error=(case / "error.txt").read_text())
    return row


def save_matrix(path, rows):
    generator = next(iter(rows.values())).get("generator")
    keys = targets(generator)
    misses = {name: [seed for seed, r in rows.items() if name in r.get("misses", [])] for name in keys}
    measured = [r["metrics"] for r in rows.values() if r.get("metrics")]
    outright = {name: Counter(m[name]["outright"] for m in measured if name in m) for name in keys}
    passes = {name: sum(name in m and m[name]["status"] == "pass" for m in measured) for name in keys}
    triples = sum(all(m.get(k, {}).get("outright") == "win" for k in keys) for m in measured)
    report = dict(win_factor=WIN, targets=keys, cases=list(rows.values()), misses=misses,
                  passes=passes, outright=outright, outright_triples=triples,
                  status=Counter(r["status"] for r in rows.values()))
    evidence = [r["grammar"] for r in rows.values() if "grammar" in r]
    coverage = []
    if evidence:
        import lua_grammar
        report["grammar"] = {}
        counts = []
        for kind, expected in (("syntax", lua_grammar.SYNTAX_KEYS), ("lexical", lua_grammar.LEXICAL_KEYS)):
            hits = set().union(*(case[kind] for case in evidence))
            report["grammar"][kind] = dict(hits=sorted(hits), missing=sorted(expected - hits))
            counts.append(f"{len(hits)}/{len(expected)} {kind}")
        coverage = [f"Source coverage across {len(evidence)} generated files — " + ", ".join(counts) + ".", "",
                    "These counts include sources with build errors. Bands describe launch, heap and CPU pressure.", ""]
    instant.save(path, report)
    label = "NOJ/Lua5.5 · DEF/LuaJIT · AOT/LLVM" if generator == "portable" else "AOT/LLVM"
    headings = [f"{k} > 1" if v == 1 else f"{k} ≥ {WIN}" for k, v in keys.items()]
    table = [f"# Lua apps · {label}", "", *coverage,
             f"{WIN}× wins and all required mode checks — {report['status']['pass']} of {len(measured)} measured cases.", "",
             f"Passes by metric — " + ", ".join(f"{k} {v}" for k, v in passes.items()), "",
             f"Outright wins on every target — {triples} of {len(measured)} measured cases.", "",
             "Outright wins by metric — " + ", ".join(f"{k} {v['win']}" for k,v in outright.items()), "",
             f"Each cell shows the cost factor (higher wins), outright verdict and target verdict.",
             f"Median and 80% of at least five pairs must meet each heading. Mode comparisons require strict improvement.", "",
             f"Cases by target status " + ", ".join(f"{k} {v}" for k, v in sorted(report["status"].items())), "",
             "Measured seeds below target or without a reliable pass by metric", "",
             *[f"- {name} — {', '.join(map(str, seeds)) or 'none'}" for name, seeds in misses.items()], "",
             "| Seed | Size | Complexity | Band | " + " | ".join(headings) + " | Status |",
             "| ---: |" + " --- |" * (4 + len(keys))]
    for row in rows.values():
        seed = row["seed"]
        fields = [f"[{seed}]({seed}/replay.txt)" if "replay" in row else str(seed), row["size"], row["complexity"],
                  (row.get("pressure") or {}).get("band", "—")]
        for name in keys:
            metric = row.get("metrics", {}).get(name)
            if not metric:
                fields.append("—")
            else:
                ratio = "" if metric["ratio"] is None else f'{metric["factor"]:.3f} '
                fields.append(ratio + metric["outright"] + " / " + metric["status"])
        fields.append(f"[error]({seed}/error.txt)" if row["status"] == "error" else row["status"])
        table.append("| " + " | ".join(fields) + " |")
    path.with_suffix(".md").write_text("\n".join(table) + "\n")


def improve(seconds):
    if seconds < 2:
        sys.exit("No time for the full mix search. Use bench/against --instant for bounded app trials.")
    print("Advancing mix proof search under target/improve", flush=True)
    try:
        code = subprocess.call([sys.executable, ROOT / "benches/improve.py", "--seconds", str(seconds)],
                               timeout=seconds + 5)
    except subprocess.TimeoutExpired:
        code = 1
    if code:
        print("Full mix search did not complete. Use bench/against --instant for bounded app trials.", file=sys.stderr)
    return code


def saved_pressure(rows, requested):
    """A saved matrix either rotated profiles or pinned one band."""
    bands = {row["pressure"]["band"] for row in rows}
    if not bands <= set(lua_pressure.BANDS):
        raise ValueError
    if requested == "auto" and len(bands) == 1:
        return bands.pop()
    for row in rows:
        if lua_pressure.profile(row["seed"], requested)["band"] != row["pressure"]["band"]:
            raise ValueError
    return requested


def matrix(args, pool, cores):
    """One bounded job per app. A failure in one cell leaves the others runnable."""
    saved_rounds = {}
    if args.retry:
        try:
            previous = json.loads(args.retry.read_text())["cases"]
            selected = [r["seed"] for r in previous if r["status"] != "pass"]
            saved_rounds = {r["seed"]: r["rounds"] for r in previous if r.get("rounds") is not None}
            if not all(type(n) is int and n > 0 for n in saved_rounds.values()):
                raise ValueError
            if not all(type(seed) is int for seed in selected) or len(selected) != len(set(selected)):
                raise ValueError
        except (ValueError, KeyError, TypeError) as error:
            raise RuntimeError(f"{args.retry} is not a matrix report") from error
    else:
        selected = range(args.seed, args.seed + lua_programs.MATRIX_SIZE)
    if not selected:
        print("No unpassed cases in this matrix.")
        return 0
    args.out.mkdir(parents=True, exist_ok=True)
    args.out = Path(tempfile.mkdtemp(prefix=f"apps-{selected[0]}.", dir=args.out))
    path = args.out / "matrix.json"
    print(f"Matrix {path}", flush=True)
    rows = {}
    for seed in selected:
        meta = lua_programs.coverage(seed, "apps", generator=getattr(args, "generator", "v1"),
                                     pressure=getattr(args, "pressure", "auto"))
        rows[seed] = dict(seed=seed, size=meta["size"], complexity=meta["complexity"],
                          generator=meta["generator"], pressure=meta.get("pressure"),
                          rounds=getattr(args, "rounds", None) or saved_rounds.get(seed),
                          status="pending", case=str(args.out / str(seed)))
    if len({(r["size"], r["complexity"]) for r in rows.values()}) != len(rows):
        raise RuntimeError("matrix does not cover every size and complexity pair")
    save_matrix(path, rows)
    seeds = iter(rows)
    pending = {}
    def submit(cpu):
        seed = next(seeds, None)
        if seed is not None:
            job = args
            if seed in saved_rounds and not getattr(args, "rounds", None):
                job = argparse.Namespace(**vars(args))
                job.rounds = saved_rounds[seed]
                job.command = [*getattr(args, "command", []), "--rounds", str(job.rounds)]
            future = pool.submit(stream, job, [seed], cpu, time.monotonic() + instant.BUILD_SECONDS)
            pending[future] = (seed, cpu)
    for cpu in cores:
        submit(cpu)
    while pending:
        for future in wait(pending, return_when=FIRST_COMPLETED).done:
            seed, cpu = pending.pop(future)
            _, _, cases = future.result()
            rows[seed].update(result(cases[0]) if cases else dict(status="error"))
            submit(cpu)
            save_matrix(path, rows)
    print(f"{path} " + " ".join(f"{s} {sum(r['status']==s for r in rows.values())}"
                                  for s in ("pass", "miss", "error", "verified")), flush=True)
    if any(r["status"] == "error" for r in rows.values()):
        return 1
    if any(r["status"] == "miss" for r in rows.values()):
        return 1 if args.improve and improve(35) else 3
    return 0


def main():
    global deadline
    parser = argparse.ArgumentParser(description=__doc__,
        epilog=f"A pass requires a {WIN}× win on each metric, with at least 80% support from five or more paired trials.")
    parser.add_argument("--quench", type=Path, default=ROOT / "target/quench")
    parser.add_argument("--printer", type=Path, default=ROOT / "target/quench-llvm")
    parser.add_argument("--before", type=Path, help="also measure this earlier Quench build")
    parser.add_argument("--clang", default=compiler())
    parser.add_argument("--lua", default=local("lua5.4") or shutil.which("lua5.4") or shutil.which("texlua"),
                        help="external oracle (auto: lua5.4, texlua, then Quench --no-jit)")
    for _, engine, path in MODES.values():
        parser.add_argument("--" + engine, help=f"portable reference engine (default target/{path})")
    parser.add_argument("--out", type=Path, default=ROOT / "target/against")
    parser.add_argument("--seed", type=int, help="first seed (default: a random starting point)")
    parser.add_argument("--resume", type=Path, help="resume a live session in a new directory")
    parser.add_argument("--instant", action="store_true", help="stream independent app, LLVM, measurement and fix jobs until stopped or --count")
    parser.add_argument("--matrix", action="store_true", help="one independent app per size × complexity pair")
    parser.add_argument("--staged", action="store_true", help="give IR optimization and code generation separate budgets")
    parser.add_argument("--retry", type=Path, metavar="MATRIX_JSON", help="repeat all unpassed app seeds in this report")
    parser.add_argument("--generator", choices=lua_programs.GENERATORS, help="portable compares three engine pairs (matrix and instant default), v2 exercises Lua 5.4 grammar")
    parser.add_argument("--pressure", choices=("auto", *lua_pressure.BANDS), default="auto",
                        help="launch, heap, CPU pressure in that order, e.g. HLL")
    parser.add_argument("--suite", choices=("legacy", "mixed", "lua54", "stress", "apps"))
    parser.add_argument("--size", choices=("auto", *lua_programs.SIZES, *lua_programs.LEVELS), default="auto")
    parser.add_argument("--complexity", choices=("auto", "simple", "complex", *lua_programs.LEVELS), default="auto")
    parser.add_argument("--compact", action="store_true", help="discard passing builds (automatic in continuous mode)")
    parser.add_argument("--continuous", action="store_true", help="repeat bounded batches until interrupted or a check fails")
    parser.add_argument("--count", type=int, help="consecutive seeds per batch (default: one per worker)")
    parser.add_argument("--jobs", type=int, default=3, help="parallel seed streams, one core per worker")
    parser.add_argument("--improve", action="store_true", help="advance the mix proof search after a missed target")
    parser.add_argument("--rounds", type=int, help="override workload-specific trip count")
    parser.add_argument("--trials", type=int, default=5)
    parser.add_argument("--code", action="store_true", help="profile hot instructions with Valgrind and objdump")
    parser.add_argument("--verify-only", action="store_true", help="compare outputs without timing")
    parser.add_argument("--edges", action="store_true", help="check signed division boundaries only")
    args = parser.parse_args()
    levels = lua_programs.LEVELS
    pending = []
    if args.resume:
        args.instant = True
        pending = instant.restore(args, parser)
    limit = args.count
    if args.instant:
        if args.retry or args.matrix or args.edges or args.continuous or args.improve:
            parser.error("--instant is a standalone continuous search, use --count to stop")
        args.suite = args.suite or "apps"
        args.staged = True
    if args.retry:
        if args.seed is not None or args.continuous:
            parser.error("--retry takes its seeds from a single saved matrix")
        args.matrix = True
    if args.matrix:
        if args.edges or args.count is not None or (args.size, args.complexity) != ("auto", "auto"):
            parser.error("--matrix selects all sizes and complexities, omit --count, --edges, --size and --complexity")
        args.count = lua_programs.MATRIX_SIZE
    if args.matrix or args.size in levels or args.complexity in levels or args.generator in lua_programs.PROFILED or args.pressure != "auto":
        if args.suite not in (None, "apps"):
            parser.error("--matrix and XS through XXXL require --suite apps")
        args.suite = "apps"
    if args.suite is None:
        args.suite = "mixed" if args.continuous or args.seed is None or (args.size, args.complexity) != ("auto", "auto") else "legacy"
    if args.retry:
        try:
            rows = json.loads(args.retry.read_text())["cases"]
            saved = {row.get("generator", "v1") for row in rows}
            if len(saved) != 1 or not saved <= set(lua_programs.GENERATORS):
                raise ValueError
        except (ValueError, KeyError, TypeError, AttributeError):
            parser.error("expected a matrix with one generator version")
        if not args.generator:
            args.generator = saved.pop()
        elif args.generator not in saved:
            parser.error("--retry requires the original generator version")
        if args.generator in lua_programs.PROFILED:
            try:
                args.pressure = saved_pressure(rows, args.pressure)
            except (ValueError, TypeError, KeyError):
                parser.error("--retry requires the original pressure bands")
    if not args.generator:
        args.generator = ("portable" if args.matrix or args.instant else "v2") if args.suite == "apps" else "v1"
    if args.generator == "portable":
        args.staged = True
        for _, engine, path in MODES.values():
            program = getattr(args, engine) or local(path) or shutil.which(Path(path).name if engine == "luajit" else "lua5.5")
            if not program:
                parser.error(f"use --{engine} PATH or install target/{path}")
            setattr(args, engine, str(Path(shutil.which(program) or program).absolute()))
    if args.pressure != "auto" and args.generator == "v1":
        parser.error("--pressure requires v2 or portable")
    if args.suite == "legacy" and (args.size, args.complexity) != ("auto", "auto"):
        parser.error("legacy loops have a fixed size and complexity")
    if (args.instant or args.suite in ("apps", "lua54")) and (not args.lua or Path(args.lua).name == "texlua"):
        parser.error(f"--suite {args.suite} requires --lua PATH to a Lua 5.4 interpreter")
    if args.count is None:
        args.count = 1 if args.seed is not None and not (args.continuous or args.instant) else args.jobs
    if args.staged and args.count > args.jobs and not (args.matrix or args.instant):
        parser.error("--staged supports one case per worker or --matrix")
    if args.seed is None:
        args.seed = random.randrange(1 << 30) if not args.retry else 0
    if args.continuous and args.edges:
        parser.error("--edges is a fixed test, incompatible with --continuous")
    if min(args.jobs, args.count, args.rounds if args.rounds is not None else 1, args.trials) < 1:
        parser.error("jobs, count, rounds and trials must be positive")
    # Repeat through the same frontend. The wrapper refreshes modified drivers.
    entry = ["bench/against"] if os.getenv("QUENCH_AGAINST_WRAPPER") else [sys.executable, sys.argv[0]]
    for key, value in vars(args).items():
        if key not in ("seed", "count", "jobs", "continuous", "compact", "matrix", "retry", "instant", "resume") and value:
            entry.append("--" + key.replace("_", "-"))
            if value is not True:
                entry.append(str(value))
    args.command = entry
    if args.continuous:
        # Fresh bounded jobs. Ctrl-C also stops compilers and profilers in the active batch.
        signal.signal(signal.SIGTERM, signal.default_int_handler)
        command = [*args.command, "--compact", "--jobs", str(args.jobs)]
        command.extend(["--matrix"] if args.matrix else ["--count", str(args.count)])
        while True:
            child = subprocess.Popen([*command, "--seed", str(args.seed)],
                                     start_new_session=True)
            try:
                if child.wait() not in (0, 3):
                    return 1
            except KeyboardInterrupt:
                os.killpg(child.pid, signal.SIGTERM)
                child.wait()
                return 130
            args.seed += args.count
    started = time.monotonic()
    deadline = started + instant.BUILD_SECONDS
    if (args.instant or args.suite in ("apps", "lua54")) and run(args.lua, "-e", "print(_VERSION)").strip() != b"Lua 5.4":
        parser.error("use --lua PATH with a Lua 5.4 interpreter")
    if args.generator == "portable":
        args.engines = {}
        for lane, (_, engine, _) in MODES.items():
            path = getattr(args, engine)
            probe = "assert(jit.status()); print(jit.version)" if engine == "luajit" else "print(_VERSION)"
            version = run(path, "-e", probe).decode().strip()
            if not version.startswith("LuaJIT " if engine == "luajit" else "Lua 5.5"):
                parser.error(f"unexpected --{engine} version {version}")
            args.engines[lane] = dict(path=path, version=version, sha256=instant.digest(Path(path)))
    args.version = run(args.clang, "--version").decode().splitlines()[0]
    oracle = "Python divmod" if args.edges else args.lua or "Quench --no-jit"
    run_name = f"retry {args.retry}" if args.retry else f"first seed {args.seed}"
    if args.resume:
        run_name = f"resume {args.resume}, {len(pending)} interrupted or deferred, next new seed {args.seed}"
    label = "NOJ/Lua5.5 DEF/LuaJIT AOT/LLVM" if args.generator == "portable" else "AOT/LLVM"
    if args.generator == "portable":
        label += ", strict NOJ < DEF < AOT"
    print(f"{args.version}  {shlex.join(FLAGS)} -lm  oracle {oracle}  {run_name}"
          + ("" if args.verify_only or args.edges else f"  {WIN}× win required on startup, throughput and peak RSS ({label}, higher wins)"), flush=True)
    seeds = ["edges"] if args.edges else range(args.seed, args.seed + args.count)
    cores = sorted(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else [None]
    jobs = min(len(cores), len(seeds), args.jobs)
    with tempfile.TemporaryDirectory() as tmp, ProcessPoolExecutor(jobs) as pool:
        if not args.verify_only and not args.edges:
            args.probe = Path(tmp) / "probe"
            run("cc", "-O2", ROOT / "bench/against.c", "-o", args.probe)
        if args.instant:
            return instant.run(sys.modules[__name__], args, cores[:jobs], limit, pending)
        if args.matrix:
            return matrix(args, pool, cores[:jobs])
        futures = [pool.submit(stream, args, seeds[i::jobs], cores[i], deadline) for i in range(jobs)]
        results = [f.result() for f in futures]
    count = sum(n for n, _, _ in results)
    elapsed = time.monotonic() - started
    cases = [case for _, _, group in results for case in group]
    summary = [result(case) for case in cases]
    if cases:
        path = cases[0] / "batch.json"
        instant.save(path, dict(requested=len(seeds), cases=summary))
        print(f"Batch report {path}", flush=True)
    misses = sum(row["status"] == "miss" for row in summary)
    print(f"{count}/{len(seeds)} completed, {misses} missed targets, {len(seeds)-count} failed or unfinished"
          f" in {elapsed:.2f}s ({count/elapsed:.2f}/s, {jobs} workers)")
    passed = count == len(seeds) and all(ok for _, ok, _ in results)
    if count != len(seeds):
        return 1
    if args.improve and misses and improve(min(35, int(deadline - time.monotonic()) - 5)):
        return 1
    return 0 if passed else 3


def stream(args, seeds, cpu, end):
    global deadline
    deadline = end
    if cpu is not None:
        os.sched_setaffinity(0, {cpu})
    cases = []
    passed = True
    for i, seed in enumerate(seeds):
        if time.monotonic() >= deadline:
            print(f"resume at seed {seed}", flush=True)
            return i, False, cases
        case = args.out / str(seed)
        try:
            case.mkdir(parents=True)
        except FileExistsError:
            case = Path(tempfile.mkdtemp(prefix=f"{seed}.", dir=args.out))
        cases.append(case)
        select = [] if args.edges else ["--seed", str(seed), "--count", "1", "--jobs", "1"]
        replay = shlex.join([*args.command, *select])
        (case / "replay.txt").write_text(replay + "\n")
        started = time.monotonic()
        try:
            passed &= compare(args, seed, case, cpu)
        except (RuntimeError, OSError, subprocess.TimeoutExpired, SystemExit) as error:
            ir = case / "program.ll"
            size = f", {ir.stat().st_size} bytes LLVM IR" if ir.exists() else ""
            (case / "error.txt").write_text(f"{error}\n{time.monotonic()-started:.2f}s elapsed{size}\n")
            replay = (case / "replay.txt").read_text().strip()
            print(f"{case} failed: {error}\nreplay with {replay}", file=sys.stderr, flush=True)
            return i, False, cases
    return sum(not (case / "error.txt").exists() for case in cases), passed, cases


if __name__ == "__main__":
    try:
        sys.exit(main())
    except KeyboardInterrupt:
        sys.exit(130)
    except (RuntimeError, OSError, subprocess.TimeoutExpired) as error:
        sys.exit(str(error))
