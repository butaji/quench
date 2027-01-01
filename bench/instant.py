"""Independent bounded app and optimization jobs for bench/against --instant."""

import argparse
import hashlib
import json
import multiprocessing
from multiprocessing.connection import wait
import os
from pathlib import Path
from collections import Counter, deque
import signal
import tempfile
import time


def event(args, seed, stage, **data):
    if not getattr(args, "instant", False):
        return
    if isinstance(seed, str) and seed.lstrip("-").isdigit():
        seed = int(seed)
    elapsed = round(time.monotonic() - args.started, 3)
    record = dict(seed=seed, stage=stage, elapsed=elapsed, generation=args.generation, **data)
    # A single append per event keeps concurrent writers independent.
    with (args.out / "events.jsonl").open("ab", buffering=0) as log:
        log.write((json.dumps(record, default=str) + "\n").encode())
    detail = " ".join(f"{key}={value}" for key, value in data.items() if key != "metrics")
    print(f"[{elapsed:7.3f}s] seed {seed} g{args.generation} {stage} {detail}", flush=True)


def cleanup(case):
    for name in ("aot", "clang", "before", "aot.blocks", "program.ll", "program.bc", "aot.s", "clang.s"):
        (case / name).unlink(missing_ok=True)
    for tmp in case.glob("*.tmp"):
        tmp.unlink(missing_ok=True)


def work(benchmark, args, seed, cpu, fixing):
    # The parent handles Ctrl-C once and sends SIGTERM to each live worker.
    signal.signal(signal.SIGINT, signal.SIG_IGN)
    signal.signal(signal.SIGTERM, signal.default_int_handler)
    if cpu is not None:
        os.sched_setaffinity(0, {cpu})
    case = args.out / str(seed)
    try:
        if not fixing:
            benchmark.stream(args, [seed], cpu, time.monotonic() + 52)
            return
        import instant_fix
        def expired(*_):
            raise TimeoutError("fix exceeded its time budget")
        signal.signal(signal.SIGALRM, expired)
        signal.alarm(58)
        try:
            change = instant_fix.attempt(args, case, seed, cpu, time.monotonic() + 56)
        finally:
            signal.alarm(0)
        (case / "fix.json").write_text(json.dumps(change, default=str, indent=2) + "\n")
    except KeyboardInterrupt:
        return
    except (Exception, SystemExit) as exc:
        case.mkdir(exist_ok=True)
        if fixing:
            (case / "fix.json").write_text(json.dumps(dict(status="error", error=str(exc))) + "\n")
        else:
            (case / "error.txt").write_text(str(exc) + "\n")


def driver_hashes(args):
    return {key: hashlib.sha256(getattr(args, key).read_bytes()).hexdigest()
            for key in ("quench", "printer")}


def publish(args, case, change):
    # Only the scheduler may advance a generation. The two paths switch together.
    metrics = change.get("metrics") or {}
    if any(metrics.get(key, {}).get("status") != "pass"
           for key in ("startup", "throughput", "memory")):
        raise ValueError("accepted fix lacks three confirmed wins")
    drivers = {key: Path(change[key]).resolve() for key in ("quench", "printer")}
    if any(not p.is_file() or not os.access(p, os.X_OK) for p in drivers.values()):
        raise ValueError("accepted fix lacks executable drivers")
    import instant_fix
    if instant_fix.compiler_base() != args.compiler_base:
        raise ValueError("compiler sources changed during trial")
    expected = json.loads((case / "times.json").read_text())["sha256"]
    for key, driver in drivers.items():
        if hashlib.sha256(getattr(args, key).read_bytes()).hexdigest() != expected[key]:
            raise ValueError("incumbent changed during trial")
        if hashlib.sha256(driver.read_bytes()).hexdigest() != change["drivers"][key]:
            raise ValueError("candidate driver changed during trial")
    command = list(args.command)
    for key, path in drivers.items():
        command[command.index("--" + key) + 1] = str(path)
    tmp = args.out / "drivers.tmp"
    tmp.write_text(json.dumps(dict(generation=args.generation + 1, **drivers), default=str) + "\n")
    tmp.replace(args.out / "drivers.json")
    args.command = command
    args.generation += 1
    args.driver_sha = change["drivers"]
    vars(args).update(drivers)


# A resume starts a new directory, preserving previous artifacts.
CONFIG = ("suite", "generator", "size", "complexity", "pressure", "trials", "rounds",
          "verify_only", "clang", "lua", "quench", "printer", "before")


def restore(args, parser):
    if args.seed is not None:
        parser.error("--resume takes its cursor from the saved session")
    path = args.resume
    if path.is_dir():
        path /= "resume.json"
    args.resume = path.parent.resolve()
    try:
        state = json.loads(path.read_text())
        for key in CONFIG:
            value = state["config"][key]
            if key in ("quench", "printer", "before") and value:
                value = Path(value)
            setattr(args, key, value)
        if state.get("driver_sha") != driver_hashes(args):
            raise ValueError("driver pair changed, start a fresh --instant session")
        if state.get("compiler_base"):
            import instant_fix
            if state["compiler_base"] != instant_fix.compiler_base():
                raise ValueError("compiler sources changed, start a fresh --instant session")
        pending = state["pending"]
        deferred = args.resume / "deferred.jsonl"
        if deferred.exists():
            pending += [json.loads(line)["seed"] for line in deferred.read_text().splitlines()]
        pending = list(dict.fromkeys(pending))
        args.seed = state["next_seed"]
        if not all(type(s) is int for s in [args.seed, *pending]):
            raise ValueError
        if args.count is None and state["remaining"] is not None:
            args.count = state["remaining"] + len(pending)
            if not args.count:
                parser.exit(0, "This finite session completed. Specify --count to continue.\n")
        return pending
    except (OSError, KeyError, ValueError, TypeError) as exc:
        parser.error(f"cannot resume {path} ({exc})")


def run(benchmark, args, cores, count, retry=()):
    """One fix at a time, up to jobs-1 more measurements while it runs."""
    args.out.mkdir(parents=True, exist_ok=True)
    args.out = Path(tempfile.mkdtemp(prefix=f"instant-{args.seed}.", dir=args.out)).resolve()
    args.started, args.generation = time.monotonic(), 0
    args.compact = args.compact or count is None
    args.driver_sha = driver_hashes(args)
    if args.resume:
        rejected = args.resume / "instant-fixes/rejected.json"
        if rejected.is_file():
            (args.out / "instant-fixes").mkdir()
            (args.out / "instant-fixes/rejected.json").write_bytes(rejected.read_bytes())
    if not args.verify_only:
        import instant_fix
        args.compiler_base = instant_fix.compiler_base()
    print(f"Live results {args.out / 'events.jsonl'}", flush=True)
    signal.signal(signal.SIGTERM, signal.default_int_handler)
    context = multiprocessing.get_context("fork")
    next_seed = args.seed
    active, totals = {}, Counter()
    available, queue, retries = deque(cores), deque(), deque(retry)

    def checkpoint():
        pending = [seed for _, _, seed, _, _ in active.values()]
        pending.extend(seed for _, seed, _, _ in queue)
        pending.extend(retries)
        state = dict(config={key: getattr(args, key) for key in CONFIG}, next_seed=next_seed,
                     compiler_base=getattr(args, "compiler_base", None), driver_sha=args.driver_sha,
                     pending=pending, remaining=None if count is None else max(0, count - len(retries)))
        tmp = args.out / "resume.tmp"
        tmp.write_text(json.dumps(state, default=str, indent=2) + "\n")
        tmp.replace(args.out / "resume.json")

    def finish(seed):
        if args.compact:
            cleanup(args.out / str(seed))

    def defer(job, seed, reason):
        totals["deferred"] += 1
        with (args.out / "deferred.jsonl").open("a") as f:
            f.write(json.dumps(dict(seed=seed, case=str(args.out / str(seed)), reason=reason)) + "\n")
        event(job, seed, "deferred", reason=reason)

    def dispatch():
        nonlocal next_seed, count
        fixing = any(item[-1] for item in active.values())
        while available:
            job = argparse.Namespace(**vars(args))
            phase = 0
            if queue and not fixing:
                generation, seed, phase, job.trial = queue.popleft()
                if generation != args.generation:
                    event(job, seed, "fix-result", status="superseded")
                    totals["fix-superseded"] += 1
                    defer(job, seed, "compiler generation superseded")
                    finish(seed)
                    continue
                fixing = True
                (job.out / str(seed) / "fix.json").unlink(missing_ok=True)
            elif count is None or count > 0:
                if retries:
                    seed = retries.popleft()
                else:
                    seed = next_seed
                    next_seed += 1
                if count is not None:
                    count -= 1
            else:
                break
            cpu = available.popleft()
            if phase:
                event(job, seed, "fix", cpu=cpu, trial=job.trial)
            else:
                event(job, seed, "generate", cpu=cpu)
            proc = context.Process(target=work, args=(benchmark, job, seed, cpu, phase))
            proc.start()
            active[proc.sentinel] = (proc, job, seed, cpu, phase)
        checkpoint()

    try:
        dispatch()
        while active:
            for handle in wait(list(active)):
                proc, job, seed, cpu, fixing = active.pop(handle)
                proc.join()
                available.append(cpu)
                case = args.out / str(seed)
                if fixing:
                    path = case / "fix.json"
                    try:
                        change = json.loads(path.read_text())
                        status = change["status"]
                        if status == "accepted":
                            publish(args, case, change)
                        elif status == "pending" and fixing >= 12:
                            raise ValueError("fix exceeded 12 bounded phases")
                        elif status not in ("pending", "unchanged", "error"):
                            raise ValueError("unknown optimizer status")
                    except (ValueError, KeyError, OSError, TypeError) as error:
                        status = "error"
                        change = dict(status=status, error=str(error))
                        path.write_text(json.dumps(change) + "\n")
                    event(job, seed, "fix-result", status=status, trial=job.trial,
                          metrics=change.get("metrics"), phase=change.get("phase", ""),
                          reason=change.get("reason", change.get("error", "")),
                          choice=change.get("choice", {}), active_generation=args.generation)
                    totals["fix-" + status] += 1
                    if status == "pending":
                        queue.appendleft((job.generation, seed, fixing + 1, job.trial))
                    elif status == "unchanged" and change.get("choice") and job.trial == 1:
                        queue.appendleft((job.generation, seed, 1, 2))
                    else:
                        if status != "accepted":
                            defer(job, seed, change.get("reason") or change.get("error") or status)
                        finish(seed)
                else:
                    row = benchmark.result(case)
                    status = row["status"]
                    if proc.exitcode or (status == "verified" and not args.verify_only):
                        status = "error"
                    totals[status] += 1
                    event(job, seed, "result", status=status, metrics=row.get("metrics"),
                          misses=row.get("misses", []))
                    if status == "miss" and len(queue) < len(cores):
                        queue.append((job.generation, seed, 1, 1))
                        event(job, seed, "queued", waiting=len(queue))
                    else:
                        if status == "miss":
                            defer(job, seed, "fix queue full")
                        finish(seed)
            dispatch()
    except KeyboardInterrupt:
        return 130
    finally:
        for proc, *_ in active.values():
            proc.terminate()
        for proc, _, seed, _, _ in active.values():
            proc.join(timeout=3)
            if proc.is_alive():
                proc.kill()
                proc.join()
            finish(seed)
        for _, seed, _, _ in queue:
            finish(seed)
        (args.out / "summary.json").write_text(json.dumps(totals, indent=2) + "\n")
        print(f"Completed {dict(totals)}  resume {args.out}", flush=True)
    return 1 if totals["error"] or totals["fix-error"] else 3 if totals["deferred"] else 0
