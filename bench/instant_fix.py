"""Bounded, isolated mix trials for --instant optimizer workers."""
import copy
import difflib
import hashlib
import json
import re
import shutil
import subprocess
import sys
import time
from collections import Counter
from pathlib import Path

import against
from instant import DRIVERS, digest, driver_hashes, save
import lua_programs

ROOT = against.ROOT
sys.path.insert(0, str(ROOT / "benches"))
import instant_build as improve
from qc_sources import qc_sources
import lacks

POLICY = "qc/qx/blocks.qc"
# Only soft row budgets, never the hard safety ceilings. Each move is one
# step from the repository value, so accepted trials cannot drift unboundedly.
BUDGETS = {"call": "MOST-OPEN", "loop": "MOST-LOOP-ROWS", "ways met": "MOST-ASKING"}


def compiler_base():
    return improve.fingerprint(ROOT / "target/qx")


def confirmed(report):
    n = len(next(iter(report["samples"].values())))
    return [name for name, m in report["metrics"].items()
            if m["status"] in ("tie", "inversion") or (m["status"] == "miss" and against.supported(n - m["pairs_met"], n))]


def proposals(text, counts, misses):
    # More specialization for speed, less duplication for footprint.
    for sign in ((1, -1) if any(m.endswith("throughput") for m in misses) else (-1, 1)):
        for why, count in counts.most_common():
            if why not in BUDGETS:
                continue
            key = BUDGETS[why]
            pattern = rf"^\(def {key} (\d+)\)"
            match = re.search(pattern, text, re.M)
            if not match:
                continue
            original = re.search(pattern, (ROOT / POLICY).read_text(), re.M)
            if not original or match[1] != original[1]:
                continue
            old = int(match[1])
            new = old + sign * (old // 4)
            yield dict(reason=why, questions=count, key=key, old=old, new=new)


def edit(tree, choice):
    path = tree / POLICY
    old = path.read_text()
    key = choice["key"]
    before = f"(def {key} {choice['old']})"
    after = f"(def {key} {choice['new']})"
    if old.count(before) != 1:
        raise ValueError("row budget changed while staging")
    text = old.replace(before, after)
    path.write_text(text)
    (tree / "candidate.patch").write_text("".join(difflib.unified_diff(
        old.splitlines(True), text.splitlines(True), "a/" + POLICY, "b/" + POLICY)))


def scores(samples, rounds, lanes, left, right):
    metrics = {}
    for lane in lanes:
        pair = {"aot": samples[against.qualify(lane, left)], "clang": samples[against.qualify(lane, right)]}
        metrics.update(against.assess(pair, rounds, lane))
    return metrics


def gate(samples, rounds, misses, lanes=("",)):
    """Compare candidate vs incumbent with the same noise tests as --matrix."""
    metrics = scores(samples, rounds, lanes, "candidate", "aot")
    gains = []
    for name, m in metrics.items():
        if m["factor"] is None:
            return metrics, f"{name} unmeasurable"
        cost = 1 / m["factor"]
        if cost > 1.05 or m["outright"] == "loss":
            return metrics, f"{name} regression"
        if cost <= .95 and name in misses and m["outright"] == "win":
            gains.append(name)
    return metrics, None if gains or not misses else "no confirmed gain on missed metrics"


def discard(tree):
    """Only remove disposable products of a staged trial. Keep its audit trail."""
    for name in ("target", "qc", "tests"):
        shutil.rmtree(tree / name, ignore_errors=True)
    for name in ("candidate", "candidate.blocks", "clang", "program.ll", "program.bc", "holdout-aot", "holdout-candidate"):
        (tree / name).unlink(missing_ok=True)


def baseline(args, case):
    return dict(compiler=compiler_base(), **driver_hashes(args), source=digest(case / "program.lua"),
                report=digest(case / "times.json"), aot=digest(case / "aot"), clang=digest(case / "clang"))


def artifacts(tree):
    h = hashlib.sha256()
    for path in qc_sources(tree):
        h.update(str(path.relative_to(tree)).encode())
        h.update(b"\x01" + path.read_bytes() if path.is_file() else b"\x00")
    files = ("target/qx", "target/quench", "target/quench-llvm", "candidate", "clang",
             "program.lua", "program.ll", "program.bc", "candidate.patch")
    return dict(qc=h.hexdigest(), **{name: digest(tree / name) for name in files if (tree / name).is_file()})


def rejection_key(base, choice):
    return f"{base}/{choice['key']}/{choice['old']}/{choice['new']}"


def rejected(tree):
    path = tree.parent / "rejected.json"
    return json.loads(path.read_text()) if path.exists() else {}


def prepare(args, case, seed, cpu, report, tree, misses):
    counts = Counter(why for why, _ in lacks.lacks(case / "aot.blocks"))
    parent = Path(args.quench).resolve().parent.parent
    # A resumed session may still be using an earlier session's winning driver pair.
    resumed = getattr(args, "resume", None) and parent.parent.name == "instant-fixes"
    base = parent if parent.parent == tree.parent or resumed else ROOT
    if base != ROOT:
        previous = json.loads((base / "state.json").read_text())
        if (previous["status"] != "accepted" or digest(base / POLICY) != previous["policy"]
                or previous["inputs"]["compiler"] != compiler_base()
                or any(previous["drivers"][key] != report["sha256"][key] for key in DRIVERS)):
            raise ValueError("parent trial changed")
    choices = list(proposals((base / POLICY).read_text(), counts, misses))
    if not choices:
        return {"status": "unchanged", "reason": "no eligible budgets in trace"}
    excluded = rejected(tree)
    if getattr(args, "trial", 1) == 2:
        first = json.loads((tree.parent / str(seed) / "state.json").read_text())
        if first["base"] != report["sha256"]["quench"] or first["status"] != "unchanged":
            raise ValueError("invalid first trial")
        excluded[rejection_key(first["base"], first["choice"])] = first
    choices = [c for c in choices if rejection_key(report["sha256"]["quench"], c) not in excluded]
    if not choices:
        return {"status": "unchanged", "reason": "eligible settings exhausted"}
    prior = Counter()
    # Rotate eligible budgets using bounded recent trial history.
    for earlier in range(seed - 1, seed - 33, -1):
        result = tree.parent / str(earlier) / "state.json"
        if not result.exists():
            continue
        record = json.loads(result.read_text())
        if record.get("base") == report["sha256"]["quench"] and "choice" in record:
            c = record["choice"]
            prior[c["key"], c["new"]] += 1
    choice = min(choices, key=lambda c: prior[c["key"], c["new"]])
    tree.mkdir(parents=True, exist_ok=False)
    improve.stage(tree)
    if base != ROOT:
        shutil.copyfile(base / POLICY, tree / POLICY)
    edit(tree, choice)
    shutil.copyfile(case / "program.lua", tree / "program.lua")
    return dict(status="pending", phase="bootstrap", seed=seed, cpu=cpu, choice=choice,
                misses=misses, rounds=report["rounds"], parent=str(base), source=str(case / "program.lua"),
                base=report["sha256"]["quench"], sha256=report["sha256"],
                trace=digest(case / "aot.blocks"), patch=str(tree / "candidate.patch"),
                policy=digest(tree / POLICY), steps=[])


def replay(args, images, tree, state, name, holdout=False):
    rounds = state["rounds"]
    source = Path(state["source"])
    if holdout:
        # Independent input from the same generator, with a bounded source size.
        seed = state["seed"] ^ 0x5A5A
        spec = lua_programs.coverage(seed, "apps", "XS", "XS", args.generator)
        source = tree / "holdout.lua"
        source.write_text(lua_programs.render(seed, spec))
        rounds = lua_programs.rounds_for(spec)
        for label, driver in (("aot", args.quench), ("candidate", tree / "target/quench")):
            images[label] = tree / f"holdout-{label}"
            against.run(driver, "aot", source, images[label])
    lanes = against.modes(args.generator)
    # One alternating replay gives paired data both within and across modes.
    commands = {}
    for lane in lanes:
        group = against.commands(args, lane, source, images, tree / "target/quench")
        commands.update({against.qualify(lane, k): v for k, v in group.items()})
    samples = against.measure(args, commands, source, rounds)
    result = dict(samples=samples, rounds=rounds, source=digest(source))
    if holdout:
        metrics, reason = gate(samples, rounds, [], lanes)
    else:
        result["incumbent"] = scores(samples, rounds, lanes, "aot", "clang")
        llvm = against.qualify(lanes[-1], "clang")
        updated = against.qualify(lanes[-1], "updated_llvm")
        candidate = {**samples, llvm: samples.get(updated, samples[llvm])}
        result["candidate"] = scores(candidate, rounds, lanes, "candidate", "clang")
        if args.generator == "portable":
            for label, role in (("incumbent", "aot"), ("candidate", "candidate")):
                paired = {lane: samples[against.qualify(lane, role)] for lane in lanes}
                result[label].update(against.mode_order(paired, rounds))
        repeated = confirmed(dict(samples=samples, metrics=result["incumbent"]))
        misses = set(repeated) & set(state["misses"])
        # An inversion is fixed by improving the later mode, never slowing the earlier one.
        gains = {k.split(">")[0] + "." + k.split(".")[-1] if ">" in k else k for k in misses}
        metrics, reason = gate(samples, rounds, gains, lanes)
        if not misses:
            reason = "original miss did not repeat"
        if updated in samples:
            # Only the matched pair can establish a win for this policy.
            state["metrics"] = result["candidate"]
            remaining = against.unmet(state["metrics"], args.generator)
            if remaining and not reason:
                reason = "unconfirmed targets against matching references: " + ", ".join(remaining)
            guard, regression = gate({"aot": samples[llvm], "candidate": samples[updated]}, rounds, [])
            result["llvm_vs_incumbent"] = guard
            if regression:
                reason = "LLVM " + regression
        for k, m in result["incumbent"].items():
            if m["status"] == "pass" and result["candidate"][k]["status"] != "pass":
                reason = f"lost {k} target"
    result["candidate_vs_incumbent"] = metrics
    result["rejection"] = reason
    save(tree / f"{name}.json", result)
    return reason


def advance(args, case, tree, state):
    phase = state["phase"]
    target = tree / "target"
    driver, printer = target / "quench", target / "quench-llvm"
    images = {"aot": case / "aot", "candidate": tree / "candidate", "clang": case / "clang"}
    if phase == "bootstrap":
        improve.build_qx(tree, ROOT / "target/qx")
        return "build"
    if phase == "build":
        improve.build_quench(tree)
        return "compile"
    if phase == "compile":
        against.run(driver, "--blocks", tree / "candidate.blocks", "aot", case / "program.lua", images["candidate"])
        return "replay"
    if phase == "replay":
        if args.generator != "portable" and digest(images["candidate"]) == digest(images["aot"]):
            reason = "identical native image, no machine code change"
        else:
            reason = replay(args, images, tree, state, phase)
        if not reason:
            return "proofs"
    elif phase == "proofs":
        improve.verify(tree)
        source = tree / "tests/loop-close.lua"
        image = target / "loop-close"
        improve.run([driver, "aot", source, image], tree, 20)
        improve.check_output([image, "x"], tree, source.with_suffix(".txt").read_bytes())
        return "holdout"
    elif phase == "holdout":
        reason = replay(args, {}, tree, state, phase, holdout=True)
        if not reason:
            return "printer"
    elif phase == "printer":
        improve.run([target / "qx", "--with-llvm", "quench/linux.qc", printer], tree, 55)
        return "emit"
    elif phase == "emit":
        against.run(printer, "aot-llvm", case / "program.lua", tree / "program.ll")
        return "optimize"
    elif phase in ("optimize", "link"):
        against.run(*against.clang_steps(args.clang, tree / "program.ll", tree / "clang")[phase])
        return "link" if phase == "optimize" else "confirm"
    elif phase == "confirm":
        images["updated_llvm"] = tree / "clang"
        reason = replay(args, images, tree, state, phase)
        if not reason:
            state.update(status="accepted", quench=str(driver), printer=str(printer),
                         drivers={"quench": digest(driver), "printer": digest(printer)})
            return "done"
    else:
        raise ValueError("unknown trial phase")
    state.update(status="unchanged", reason=reason)
    return "done"


def attempt(args, case, seed, cpu, deadline):
    """The worker owns this directory and invokes again while pending."""
    case = Path(case).resolve()
    trial = getattr(args, "trial", 1)
    tree = Path(args.out).resolve() / "instant-fixes" / (str(seed) if trial == 1 else f"{seed}.{trial}")
    path = tree / "state.json"
    args = copy.copy(args)
    args.trials = max(7, args.trials)
    old = getattr(against, "deadline", 0), improve.DEADLINE
    against.deadline = improve.DEADLINE = deadline
    state = {}
    try:
        report = json.loads((case / "times.json").read_text())
        against.instant.check_engines(report.get("engines", {}))
        misses = confirmed(report)
        if not misses:
            return {"status": "unchanged", "reason": "miss lacks paired support"}
        inputs = baseline(args, case)
        if getattr(args, "compiler_base", inputs["compiler"]) != inputs["compiler"]:
            raise ValueError("compiler sources changed since session began")
        for label in (*DRIVERS, "source"):
            if inputs[label] != report["sha256"][label]:
                raise ValueError(f"stale {label}")
        if report["seed"] != seed:
            raise ValueError("wrong seed")
        if path.exists():
            state = json.loads(path.read_text())
            if state["inputs"] != inputs:
                raise ValueError("incumbent, report or compiler sources changed")
            if state["status"] in ("unchanged", "error"):
                return state
            if state["artifacts"] != artifacts(tree):
                raise ValueError("private trial files changed")
        else:
            state = prepare(args, case, seed, cpu, report, tree, misses)
            if state["status"] != "pending":
                return state
            state.update(inputs=inputs, artifacts=artifacts(tree))
            save(path, state)
        if (state["sha256"] != report["sha256"] or digest(tree / POLICY) != state["policy"]
                or digest(tree / "program.lua") != report["sha256"]["source"]):
            raise ValueError("trial inputs changed")
        while state["status"] == "pending":
            phase = state["phase"]
            # Avoid starting a large compiler stage at the end of a slice.
            reserve = 42 if phase in ("emit", "optimize", "link", "proofs") else 15
            if phase in ("build", "printer") or (args.generator == "portable" and phase in ("replay", "holdout", "confirm")):
                reserve = 50
            if deadline - time.monotonic() < reserve:
                break
            started = time.monotonic()
            against.instant.event(args, seed, "fix-phase", trial=trial, phase=phase, choice=state["choice"])
            state["phase"] = advance(args, case, tree, state)
            if state["status"] == "accepted" and baseline(args, case) != inputs:
                raise ValueError("compiler sources or measured inputs changed during trial")
            current = artifacts(tree)
            if any(current.get(key) != value for key, value in state["artifacts"].items()):
                raise ValueError("trial files changed during optimization")
            state["artifacts"] = current
            state["steps"].append(dict(phase=phase, seconds=time.monotonic() - started))
            save(path, state)
        if state["status"] == "unchanged" and getattr(args, "compact", False):
            discard(tree)
        return state
    except (RuntimeError, OSError, ValueError, KeyError, subprocess.TimeoutExpired) as exc:
        # A stale trial may contain a user's edits. Never overwrite or discard it.
        if isinstance(exc, (ValueError, KeyError, FileExistsError)) or not state:
            return dict(status="error", reason=str(exc)[:800])
        state.update(status="error", reason=str(exc)[:800])
        # A resource ceiling hit while building the compiler is independent
        # of the app. A timed miss or a neutral result on one input is not.
        if (state["phase"] in ("bootstrap", "build", "printer")
                and isinstance(exc, RuntimeError) and "failed with exit 1" in str(exc)
                and re.search(r"too many (registers|rows)|over budget", str(exc))):
            state.update(status="unchanged", reason="candidate build rejected: " + str(exc)[:800])
            failures = rejected(tree)
            failures[rejection_key(state["base"], state["choice"])] = dict(
                seed=seed, reason=state["reason"], patch=state["patch"])
            save(tree.parent / "rejected.json", failures)
        save(path, state)
        if getattr(args, "compact", False):
            discard(tree)
        return state
    finally:
        against.deadline, improve.DEADLINE = old
