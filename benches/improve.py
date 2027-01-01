#!/usr/bin/env python3
"""Discover, prove and measure reviewable mix rules without changing source.

Run repeatedly; each call advances persisted work. A manually accepted patch
changes the source fingerprint and starts discovery again from that state.
"""

import argparse, difflib, hashlib, json, math, re, shutil, subprocess, sys, time
from pathlib import Path

root = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(root / "bench"))
from callgrind import run_callgrind

WORK, RULES = root / "target/improve", "qc/mix/rules.qc"
END = '")\n;; The text in front of `=>`'
FIX = {
    "lua": ("tests/cells.lua", "tests/cells.txt", "print(1)\n"),
    "js": ("tests/call-effects.js", "tests/call-effects.txt", "console.log(1);\n"),
}
VERSION, DEADLINE = 4, 0
RSS_NOISE, MAX_LOST, LEAST_WON = 0.05, 1.01, 20


def run(argv, cwd, timeout=30, *, text=True):
    left = DEADLINE - time.monotonic()
    if DEADLINE and left <= 0:
        raise subprocess.TimeoutExpired(argv, 0)
    done = subprocess.run(
        list(map(str, argv)),
        cwd=cwd,
        capture_output=True,
        text=text,
        errors="replace" if text else None,
        timeout=min(timeout, left) if DEADLINE else timeout,
    )
    if done.returncode:
        output = done.stderr + done.stdout
        if not text:
            output = output.decode(errors="replace")
        output = output[-350:].strip()
        raise RuntimeError(
            f"{list(map(str, argv))} failed with exit {done.returncode}: {output}"
        )
    return done


def fingerprint(bootstrap):
    files = list((root / "qc").rglob("*.qc")) + [
        root / p
        for p in (
            "tests/jones.qc",
            "tests/proofs.qc",
            "tests/check-proofs.qc",
            "benches/improve.py",
            "benches/peak.c",
            "bench/callgrind.py",
        )
    ]
    files.extend(root / fixture for pair in FIX.values() for fixture in pair[:2])
    h = hashlib.sha256()
    for f in sorted(files):
        h.update(str(f.relative_to(root)).encode())
        h.update(f.read_bytes())
    h.update(bootstrap.read_bytes())
    h.update(sys.platform.encode())
    return h.hexdigest()


def stage(where, rule=None):
    where.mkdir(parents=True, exist_ok=True)
    shutil.copytree(root / "qc", where / "qc", dirs_exist_ok=True)
    shutil.copytree(root / "tests", where / "tests", dirs_exist_ok=True)
    if rule:
        p = where / RULES
        text = p.read_text()
        if rule in text or END not in text:
            raise RuntimeError("rule already present or insertion point changed")
        p.write_text(text.replace(END, rule + "\n" + END, 1))


def build_qx(where, bootstrap):
    (where / "target").mkdir(exist_ok=True)
    run([bootstrap, "qx/main.qc", "target/qx"], where, 45)


def build_quench(where):
    run([where / "target/qx", "quench/linux.qc", "target/quench"], where, 35)


def verify(where):
    qx, q = where / "target/qx", where / "target/quench"
    (where / "target/check-proofs.qc").write_text(
        '(use "print/linux-live.qc") (use "../tests/check-proofs.qc")\n'
    )
    run([qx, "../target/check-proofs.qc", "target/check-proofs"], where, 20)
    run([where / "target/check-proofs", "../tests/proofs.qc"], where, 20)
    (where / "target/jones.qc").write_text(
        '(def JS 0) (def HEARS 0) (own "print/linux-live.qc") (use "../tests/jones.qc")\n'
    )
    run([qx, "../target/jones.qc", "target/jones"], where, 20)
    run([where / "target/jones"], where, 20)
    for lang, (src, expected, _) in FIX.items():
        source, want = where / src, (where / expected).read_bytes()
        image = where / "target" / f"smoke-{lang}"
        run([q, "aot", source, image], where, 20)
        for cmd in modes(q, source, image).values():
            check_output(cmd, where, want)


def discover(where):
    run([where / "target/qx", "kit/find.qc", "target/find"], where, 20)
    lines = run(
        [where / "target/find", "quench/linux.qc", "3"], where, 35
    ).stderr.splitlines()
    existing, found = (where / RULES).read_text(), []
    for line in lines:
        m = re.fullmatch(r"\d+ (.*? => .*?)\s+; .*", line)
        if m and m[1] not in existing:
            found.append(m[1])
    return list(dict.fromkeys(found))


class CallgrindMeasurementTimeout(RuntimeError):
    """A bounded Callgrind job timed out before the shared phase deadline."""


def callgrind(command, cwd):
    remaining = DEADLINE - time.monotonic() if DEADLINE else 20
    if DEADLINE and remaining <= 0:
        raise subprocess.TimeoutExpired(command, 0)
    timeout = min(20, remaining) if DEADLINE else 20
    try:
        done = run_callgrind(
            list(map(str, command)), "/dev/null", timeout=timeout, cwd=cwd
        )
    except subprocess.TimeoutExpired as error:
        if DEADLINE and remaining <= 20:
            raise
        raise CallgrindMeasurementTimeout(
            f"Callgrind measurement timed out after {timeout:.1f}s: {error}"
        ) from error
    m = re.search(r"Collected : (\d+)", done.stderr)
    if done.returncode or not m or not int(m[1]):
        raise RuntimeError(f"Callgrind failed: {done.stderr[-180:]}")
    return int(m[1])


def peak_rss(program, cwd):
    peak_kib = int(run([WORK / "peak", *program], cwd, 10).stdout.strip())
    if peak_kib <= 0:
        raise RuntimeError(f"invalid peak RSS sample for {program}: {peak_kib}")
    return peak_kib


def median_ms(command, cwd):
    samples = []
    for _ in range(3):
        started = time.perf_counter()
        run(command, cwd, 8)
        samples.append((time.perf_counter() - started) * 1000)
    return sorted(samples)[1]


def modes(q, source, image):
    return {"no-jit": [q, "--no-jit", source], "default": [q, source], "aot": [image]}


def check_output(command, where, expected):
    got = run(command, where, text=False).stdout
    if got != expected:
        raise RuntimeError(f"{command} output mismatch: {got!r} != {expected!r}")


# The same compiled loop at two sizes. Only its extra work can veto a winner.
def holdout(where):
    target = where / "target"
    q = target / "quench"
    deltas = {}
    for lang, text in (
        ("lua", "local s=0 for i=1,tonumber(arg[1]) do s=(s+i)%256 end print(s)\n"),
        (
            "js",
            "var s=0, n=Number(scriptArgs[1]); "
            "for(var i=1; i<=n; i++) s=(s+i)%256; console.log(s);\n",
        ),
    ):
        source, image = target / f"sum.{lang}", target / f"sum-{lang}"
        source.write_text(text)
        run([q, "aot", source, image], where, 20)
        for mode, cmd in modes(q, source, image).items():
            counts = []
            for n in (10000, 20000):
                argv = [*cmd, str(n)]
                check_output(argv, where, f"{n * (n + 1) // 2 % 256}\n".encode())
                counts.append(callgrind(argv, where))
            if counts[1] <= counts[0]:
                raise RuntimeError(f"{lang}/{mode} invalid holdout counts {counts}")
            deltas[f"{lang}/{mode}"] = counts[1] - counts[0]
    return deltas


def measure(where, lang):
    q, target = where / "target/quench", where / "target"
    out = {
        "quench_bytes": q.stat().st_size,
        "aot_bytes": {},
        "aot_build_instructions": {},
        "startup_instructions": {},
        "startup_median_ms": {},
        "startup_peak_rss_kib": {},
        "fixture_instructions": {},
        "peak_rss_kib": {},
        "fixture_median_ms": {},
    }
    src, _, start_text = FIX[lang]
    source, start_src = where / src, target / f"start.{lang}"
    start_src.write_text(start_text)
    image, start_img = target / f"measure-{lang}", target / f"start-{lang}"
    out["aot_build_instructions"][lang] = callgrind([q, "aot", source, image], where)
    out["aot_bytes"][lang] = image.stat().st_size
    run([q, "aot", start_src, start_img], where, 20)
    starts = modes(q, start_src, start_img)
    for mode, program in modes(q, source, image).items():
        key = f"{lang}/{mode}"
        startup = starts[mode]
        check_output(startup, where, b"1\n")
        out["startup_instructions"][key] = callgrind(startup, where)
        out["startup_median_ms"][key] = median_ms(startup, where)
        out["startup_peak_rss_kib"][key] = peak_rss(startup, where)
        out["fixture_instructions"][key] = callgrind(program, where)
        out["peak_rss_kib"][key] = peak_rss(program, where)
        out["fixture_median_ms"][key] = median_ms(program, where)
    return out


def patch_text(rule):
    before = (root / RULES).read_text()
    if END not in before:
        raise RuntimeError("rule insertion point changed")
    after = before.replace(END, rule + "\n" + END, 1)
    return "".join(
        difflib.unified_diff(
            before.splitlines(True),
            after.splitlines(True),
            fromfile="a/" + RULES,
            tofile="b/" + RULES,
        )
    )


def initialize(base_hash):
    shutil.rmtree(WORK / "cases", ignore_errors=True)
    (WORK / "baseline.json").unlink(missing_ok=True)
    (WORK / "cases" / "case-000000000000").mkdir(parents=True)
    return {
        "version": VERSION,
        "base": base_hash,
        "phase": "base-bootstrap",
        "candidate_index": 0,
        "candidates": [],
        "proposals": [],
        "results": [],
    }


def failed(state, candidate_id, rule, phase, error):
    state["results"].append(
        {
            "id": candidate_id,
            "rule": rule,
            "phase": phase,
            "status": "rejected",
            "error": str(error),
        }
    )
    rejected = WORK / "rejections"
    rejected.mkdir(exist_ok=True)
    (rejected / f"{candidate_id}.patch").write_text(patch_text(rule))
    (rejected / f"{candidate_id}.json").write_text(
        json.dumps(state["results"][-1], indent=2) + "\n"
    )


def save(state):
    p = WORK / "state.tmp"
    p.write_text(json.dumps(state, indent=2, sort_keys=True) + "\n")
    p.replace(WORK / "state.json")


def merge_measures(previous, sample):
    if previous is None:
        return sample
    for key, value in sample.items():
        if isinstance(value, dict):
            previous.setdefault(key, {}).update(value)
    return previous


def reject_candidate(state, candidate_id, rule, phase, error):
    failed(state, candidate_id, rule, phase, error)
    state["active"] = {"id": candidate_id, "rule": rule, "failure": str(error)}
    state["phase"] = "candidate-next"
    return f"candidate {candidate_id} rejected at {phase}: {error}"


def evaluate_candidate(state, candidate_id, costs, base_hash):
    old = state["baseline"]
    ratios = [("quench_bytes", costs["quench_bytes"] / old["quench_bytes"])]
    guards = []
    scored = (
        "aot_bytes",
        "aot_build_instructions",
        "fixture_instructions",
        "peak_rss_kib",
    )
    checks = ("startup_peak_rss_kib", "startup_instructions")
    if "holdout_delta" in costs:
        checks += ("holdout_delta",)
    for group in scored + checks:
        target = ratios if group in scored else guards
        for key, before in old[group].items():
            ratio = costs[group][key] / before
            if group.endswith("rss_kib") and abs(ratio - 1) < RSS_NOISE:
                ratio = 1
            target.append((f"{group}/{key}", ratio))
    worst = max(ratios + guards, key=lambda item: item[1])
    score = sum(math.log(ratio) for _, ratio in ratios) / len(ratios) * 1_000_000
    decision = (
        "review-ready"
        if worst[1] <= MAX_LOST and score < -LEAST_WON
        else "measured-rejected"
    )

    active = state["active"]
    if decision == "review-ready" and "holdout_delta" not in costs:
        state["phase"] = "candidate-holdout"
        return f"candidate {candidate_id} passed initial costs; checking loop work"
    proposal = WORK / "proposals"
    proposal.mkdir(exist_ok=True)
    (proposal / f"{candidate_id}.patch").write_text(patch_text(active["rule"]))
    evidence = {
        "base": base_hash,
        "rule": active["rule"],
        "baseline": old,
        "candidate": costs,
        "guard": {
            "worst_ratio": worst,
            "max_lost": MAX_LOST,
            "rss_noise_fraction": RSS_NOISE,
        },
        "signed_mean_log_ratio_ppm": score,
        "decision": decision,
        "source_changed": False,
    }
    (proposal / f"{candidate_id}.json").write_text(
        json.dumps(evidence, indent=2, sort_keys=True) + "\n"
    )
    state["proposals"].append(candidate_id)
    state["results"].append(
        {
            "id": candidate_id,
            "rule": active["rule"],
            "status": decision,
            "score_ppm": score,
        }
    )
    if decision == "review-ready" and score < state.get("best_score", float("inf")):
        state["best_candidate"], state["best_score"] = candidate_id, score
    state["phase"] = "candidate-next"
    return f"candidate {candidate_id} measured: {decision}, score {score:+.0f} ppm; saved patch and cost JSON"


def step(state, bootstrap, base_hash):
    phase = state["phase"]
    base = WORK / "cases/case-000000000000"
    if phase == "discover":
        state["candidates"] = discover(base)
        state["phase"] = "candidate-start" if state["candidates"] else "exhausted"
        return f"kit/find found {len(state['candidates'])} not-yet-present rules"
    if phase == "candidate-start":
        index = state["candidate_index"]
        if index >= len(state["candidates"]):
            state["phase"] = "exhausted"
            return "all discovered candidates evaluated"
        rule = state["candidates"][index]
        candidate_id = hashlib.sha256(rule.encode()).hexdigest()[:12]
        state["active"] = {"id": candidate_id, "rule": rule}
        state["phase"] = "candidate-bootstrap"
        return f"started candidate {index + 1}/{len(state['candidates'])}"
    if phase == "candidate-next":
        state["candidate_index"] += 1
        state.pop("active", None)
        state["phase"] = "candidate-start"
        return "advanced the persisted candidate cursor; source unchanged"
    if phase == "exhausted":
        return "exhausted for this exact source and bootstrap fingerprint"

    kind, action = phase.split("-", 1)
    trial = kind == "candidate"
    active = state.get("active") if trial else None
    tree = WORK / "cases" / f"case-{active['id']}" if trial else base
    try:
        if action == "bootstrap":
            if trial:
                stage(tree, active["rule"])
            else:
                stage(tree)
            build_qx(tree, bootstrap)
            state["phase"] = f"{kind}-quench"
            return f"built {kind} self-hosted QX"
        if action == "quench":
            build_quench(tree)
            state["phase"] = f"{kind}-verify"
            return f"built {kind} Quench"
        if action == "verify":
            verify(tree)
            state["phase"] = f"{kind}-measure-lua"
            return f"{kind} proof, Jones projection and six fixture-mode checks passed"
        if action == "holdout":
            active["measures"]["holdout_delta"] = holdout(tree)
            return evaluate_candidate(
                state, active["id"], active["measures"], base_hash
            )
        if action.startswith("measure-"):
            lang = action.removeprefix("measure-")
            sample = measure(tree, lang)
            key = "measures" if trial else "baseline"
            state[key] = merge_measures(
                state.get(key) if not trial else active.get(key), sample
            )
            if trial:
                active[key] = state.pop(key)
            if lang == "lua":
                state["phase"] = f"{kind}-measure-js"
                return (
                    f"recorded {kind} Lua startup, RSS, build-work and fixture measures"
                )
            if trial:
                return evaluate_candidate(state, active["id"], active[key], base_hash)
            state["baseline"]["holdout_delta"] = holdout(tree)
            (WORK / "baseline.json").write_text(
                json.dumps(state["baseline"], indent=2, sort_keys=True) + "\n"
            )
            state["phase"] = "discover"
            return "recorded JS baseline measures; ready for kit/find discovery"
        raise RuntimeError(f"unknown evaluation phase {phase}")
    except CallgrindMeasurementTimeout as error:
        if not trial:
            raise
        return reject_candidate(state, active["id"], active["rule"], action, error)
    except (RuntimeError, subprocess.TimeoutExpired) as error:
        if DEADLINE and time.monotonic() > DEADLINE - 1:
            raise
        if not trial:
            raise
        return reject_candidate(state, active["id"], active["rule"], action, error)


def load_state(bootstrap, forget=False):
    current = fingerprint(bootstrap)
    state_file = WORK / "state.json"
    if forget:
        shutil.rmtree(WORK / "proposals", ignore_errors=True)
        shutil.rmtree(WORK / "rejections", ignore_errors=True)
    state = (
        initialize(current)
        if forget or not state_file.exists()
        else json.loads(state_file.read_text())
    )
    if state.get("version") != VERSION or state.get("base") != current:
        shutil.rmtree(WORK / "proposals", ignore_errors=True)
        shutil.rmtree(WORK / "rejections", ignore_errors=True)
        state = initialize(current)
    return current, state


def main():
    global DEADLINE
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--bootstrap",
        type=Path,
        default=root / "target/qx",
        help="existing QX used to build the candidate QX",
    )
    parser.add_argument(
        "--seconds",
        type=int,
        default=45,
        help="stop starting phases after this many seconds (max 50)",
    )
    parser.add_argument(
        "--forget", action="store_true", help="discard saved search state"
    )
    args = parser.parse_args()
    if not 1 <= args.seconds <= 50:
        parser.error("--seconds must be between 1 and 50")
    bootstrap = args.bootstrap.resolve()
    if not bootstrap.is_file():
        sys.exit(f"bootstrap QX not found: {bootstrap}; pass the current target/qx")
    WORK.mkdir(parents=True, exist_ok=True)
    subprocess.run(
        ["cc", "-O1", "-o", WORK / "peak", root / "benches/peak.c"], check=True
    )
    base_hash, state = load_state(bootstrap, args.forget)
    DEADLINE = time.monotonic() + args.seconds
    messages = []
    while time.monotonic() < DEADLINE and state["phase"] != "exhausted":
        try:
            message = step(state, bootstrap, base_hash)
        except subprocess.TimeoutExpired:
            message = (
                "phase hit the time limit; saved state will resume on the next call"
            )
            save(state)
            break
        messages.append(message)
        save(state)
    print(
        "\n".join(messages) if messages else "No phase began; rerun with more seconds."
    )
    print(
        f"phase={state['phase']} candidates={len(state['candidates'])} proposals={len(state['proposals'])}; source unchanged"
    )


if __name__ == "__main__":
    main()
