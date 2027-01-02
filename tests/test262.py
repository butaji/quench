"""Run Test262 scripts on Quench. Requires PyYAML.

git submodule update --init tests/test262
python3 tests/test262.py language/literals/numeric
python3 tests/test262.py --no-jit --shard 1/100

Paths are relative to the suite's test/ directory. QUENCH and TEST262
override target/quench and tests/test262. Every non-pass affects the exit code.
By default every variant uses quench --js, including raw and parse negatives.
Preloaded harness.js and case.js use the same realm,
with the strict directive applied only to case.js. Raw tests and parse
negatives get no harness. Use --modules for module fixtures, --typed-errors
for runtime and resolution diagnostics, and --agents for CanBlock settings.
Synchronous script completion and HostPromiseRejectionTracker notifications
are distinct. Report notified variants separately. Notifications never satisfy
negative expectations and still fail async tests and modules.
Unsupported tests still affect the exit code.

--native diagnoses scripts on the optimizing frontend. By default the strict
variant directive, harness and source form one script; this changes harness
strictness, hoisting and source directive handling, so these counts diagnose
migration gaps only. With --native --modules, modules use their original host
paths and harness includes are loaded with --preload. Script variants also use
--preload in that mode. Raw and parse-negative scripts omit the harness. Native
parse negatives use aot without running guest code. Native async scripts require
a clean exit and one completion from the pinned doneprintHandle.js, with its
output distinguished from ordinary print calls.
"""
import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from functools import partial
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
from tempfile import TemporaryDirectory

import yaml

ROOT = Path(__file__).resolve().parents[1]


def files(root, paths):
    selected = set()
    for path in paths or ["."]:
        start = root / path
        if not start.exists():
            raise ValueError(f"missing {start} (git submodule update --init tests/test262)")
        found = {p for p in ([start] if start.is_file() else start.rglob("*.js"))
                 if p.suffix == ".js" and "_FIXTURE" not in p.name}
        if not found:
            raise ValueError(f"no tests in {start}")
        selected.update(found)
    return sorted(selected)


def metadata(source):
    _, begin, rest = source.partition(b"/*---")
    data, end, _ = rest.partition(b"---*/")
    if not begin or not end:
        raise ValueError("missing Test262 frontmatter")
    meta = yaml.load(data, Loader=getattr(yaml, "CSafeLoader", yaml.SafeLoader))
    if not isinstance(meta, dict):
        raise ValueError("invalid Test262 frontmatter")
    for key in ("flags", "includes", "features"):
        values = meta.get(key, [])
        if not isinstance(values, list) or not all(isinstance(v, str) for v in values):
            raise ValueError(f"invalid {key}")
    if "negative" in meta:
        neg = meta["negative"]
        if (not isinstance(neg, dict) or neg.get("phase") not in ("parse", "runtime", "resolution")
                or not isinstance(neg.get("type"), str)):
            raise ValueError("invalid negative expectation")
    return meta


def modes(flags):
    if "module" in flags:
        return ["module"]
    if "raw" in flags or "noStrict" in flags:
        return ["sloppy"]
    return ["strict"] if "onlyStrict" in flags else ["sloppy", "strict"]


TYPED_EXITS = {"resolution": 3, "runtime": 4}
CAN_BLOCK = {"CanBlockIsTrue": b"true", "CanBlockIsFalse": b"false"}


def unsupported(flags, negative, modules=False, typed=False, agents=False):
    if "module" in flags and not modules:
        return "module"
    settings = CAN_BLOCK.keys() & flags
    if settings:
        if len(settings) > 1:
            raise ValueError("conflicting CanBlock flags")
        if not agents or "raw" in flags or (negative and negative["phase"] == "parse"):
            return "agent CanBlock"
    if negative is not None:
        if (typed and re.fullmatch(r"[a-zA-Z_$][a-zA-Z0-9_$]*", negative["type"])
                and (negative["phase"] == "runtime" or
                     (negative["phase"] == "resolution" and "module" in flags))):
            return None
        if negative != {"phase": "parse", "type": "SyntaxError"}:
            return f"negative {negative['phase']} {negative['type']}"


def prelude(harness, meta, marker=b""):
    flags = meta.get("flags", [])
    # A parse negative must fail on the test itself, never in an include.
    if "raw" in flags or meta.get("negative", {}).get("phase") == "parse":
        return b""
    names = ["assert.js", "sta.js"]
    if "async" in flags:
        names.append("doneprintHandle.js")
    names.extend(meta.get("includes", []))
    # The experimental host owns this setting in the fresh realm. Configure
    # it before includes can observe it. Preserve the test's directive prologue.
    setup = b"".join(b"$262.agent.setCanBlock(" + v + b");\n" for k, v in CAN_BLOCK.items() if k in flags)
    parts = [setup]
    for name in names:
        part = (harness / name).read_bytes() + b"\n"
        if marker and name == "doneprintHandle.js":
            # Only the harness sees this print binding. Ordinary print and
            # console output cannot stand in for an actual callback.
            part = (b'var print = console.log; var $DONE = (function(log) {\n'
                    b'function print(s) { log("' + marker + b'" + s); }\n'
                    + part + b'return $DONE; })(print);\n')
        parts.append(part)
    return b"".join(parts)


# Quench reserves this status for a normally completed script whose job
# queue still had an unhandled rejection. Guest process exit is unavailable.
NOTIFIED = 5


def verdict(run, negative, asynchronous, filename="case.js", module=False, native=False, marker=b""):
    notified = (not native and run.returncode == NOTIFIED and not module and not asynchronous
                and bool(run.stderr))
    completed = not run.returncode or notified
    # syntax-near in qc/lua/lex.qc. A generic exit 1, including an uncaught
    # thrown string "SyntaxError", is not evidence of a parse error.
    if negative and negative["phase"] in TYPED_EXITS:
        phase, error = negative["phase"], negative["type"]
        # Emitted after guest output, from realm or preload prototype identity. An
        # uncaught string, forged name or harness exception lacks this status.
        trailer = os.fsencode(f"\njs: {filename}: {phase} {error}\n")
        if run.returncode == TYPED_EXITS[phase] and run.stderr.endswith(trailer):
            return "pass", ""
        if completed:
            return "fail", f"expected {phase} {error}"
    elif negative:
        # Parse-only module checks use the module parser through aot. Since aot
        # never evaluates source, this diagnostic cannot be forged by a throw.
        if (native and module and negative["phase"] == "parse" and run.returncode == 1
                and re.match(rb"js: SyntaxError: .+", run.stderr)):
            return "pass", ""
        if (filename == "case.js" and run.returncode == 1 and b"too many " not in run.stderr
                and re.match(rb"js: case\.js:\d+: .+ near ", run.stderr)):
            return "pass", ""
        # The imported parser reports a typed, unpositioned parse failure.
        if (not native and run.returncode == 2 and b"too many " not in run.stderr
                and re.match(rb"js: " + re.escape(os.fsencode(filename)) + rb": SyntaxError: \S", run.stderr)):
            return "pass", ""
        if completed:
            return "fail", "expected parse SyntaxError"
    if notified:
        return "pass", run.stderr.decode(errors="replace")
    if run.returncode:
        detail = run.stderr[:240].decode(errors="replace").strip()
        return "fail", f"exit {run.returncode} {detail}"
    if asynchronous:
        messages = [s for s in run.stdout.splitlines() if s.startswith(marker + b"Test262:AsyncTest")]
        if messages != [marker + b"Test262:AsyncTestComplete"]:
            return "fail", "missing or invalid async completion"
    return "pass", ""


def script_tree(root, path, work):
    """Stage sibling fixtures and the original script identity in a private tree."""
    relative = path.relative_to(root)
    if ".." in relative.parts or root.resolve() / relative != path.resolve():
        raise ValueError(f"unsafe script origin {relative}")
    cwd = Path(work) / "test"
    parent = (cwd / relative).parent
    parent.mkdir(parents=True)
    for fixture in path.parent.glob("*_FIXTURE*"):
        if fixture == path or not stat.S_ISREG(fixture.lstat().st_mode):
            continue
        # Keep data fixtures byte-exact, regardless of their filename suffix.
        fd = os.open(fixture, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
        with os.fdopen(fd, "rb") as f:
            if not stat.S_ISREG(os.fstat(fd).st_mode):
                raise ValueError(f"invalid fixture {fixture}")
            (parent / fixture.name).write_bytes(f.read())
    return cwd, str(relative)


def check(path, suite, command, timeout, modules=False, typed=False, agents=False, native=False):
    results = []
    try:
        source = path.read_bytes()  # Preserve CR, CRLF, BOM and raw tests.
        meta = metadata(source)
        flags = meta.get("flags", [])
        negative = meta.get("negative")
        if native:
            typed = agents = False
        reason = unsupported(flags, negative, modules, typed, agents)
        parse_only = native and negative and negative["phase"] == "parse"
        if native and not reason and not parse_only:
            if "async" in flags and "raw" in flags:
                reason = "raw async host"
            elif "dynamic-import" in meta.get("features", []):
                reason = "dynamic import host"
        if reason:
            return [(mode, "unsupported", reason) for mode in modes(flags)]
        if not native:
            command = [*command, "--js"]
        marker = os.urandom(16).hex().encode() if native and "async" in flags and not parse_only else b""
        harness = prelude(suite / "harness", meta, marker)
        with TemporaryDirectory() as work:
            module = "module" in flags
            # Keep the original module path and import identities, including
            # self-import. Modules are strict without a prepended directive.
            cwd = suite / "test" if module else Path(work)
            filename = str(path.relative_to(cwd)) if module else "case.js"
            if modules and not module and "dynamic-import" in meta.get("features", []):
                cwd, filename = script_tree(suite / "test", path, work)
            native_preload = native and modules
            if harness and (not native or native_preload):
                preload = Path(work) / "harness.js"
                preload.write_bytes(harness)
                command = [*command, "--preload", str(preload) if cwd != Path(work) else preload.name]
            if module:
                command = [*command, "--module"]
            # A runtime throw can imitate the native syntax diagnostic exactly.
            # For parse negatives invoke the same parser without running the script.
            module_flag = ["--module"] if module else []
            invocation = ([command[0], *module_flag, "aot", filename, "probe"]
                          if parse_only else [*command, filename])
            for mode in modes(flags):
                directive = b'"use strict";\n' if mode == "strict" else b""
                if not module:
                    inline_harness = harness if native and not native_preload else b""
                    (cwd / filename).write_bytes(directive + inline_harness + source)
                try:
                    run = subprocess.run(invocation, cwd=cwd, timeout=timeout,
                                         stdin=subprocess.DEVNULL, capture_output=True)
                    results.append((mode, *verdict(run, negative, "async" in flags, filename, module, native, marker)))
                except subprocess.TimeoutExpired:
                    results.append((mode, "timeout", f"{timeout}s"))
    except (OSError, ValueError, KeyError, TypeError, yaml.YAMLError) as error:
        results.append(("setup", "error", str(error)))
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("paths", nargs="*")
    parser.add_argument("--native", action="store_true", help="diagnose scripts on the optimizing frontend")
    parser.add_argument("--typed-errors", action="store_true", help="check typed runtime and resolution negatives")
    parser.add_argument("--modules", action="store_true", help="enable --module FILE with original fixture paths")
    parser.add_argument("--agents", action="store_true", help="configure CanBlock flags via $262.agent.setCanBlock")
    parser.add_argument("--no-jit", action="store_true")
    parser.add_argument("--shard", default="1/1", metavar="I/N", help="one of N disjoint groups, numbered from 1")
    parser.add_argument("--timeout", type=float, default=5)
    parser.add_argument("-j", type=int, default=4)
    args = parser.parse_args()
    if args.native:
        if args.typed_errors or args.agents:
            parser.error("--native cannot use --typed-errors or --agents")
        if args.modules:
            print("Native diagnostic (scripts and modules, harness via --preload)")
        else:
            print("Native diagnostic (ordinary scripts, inline harness)")
    suite = Path(os.getenv("TEST262", ROOT / "tests/test262"))
    engine = Path(os.getenv("QUENCH", ROOT / "target/quench")).resolve()
    if not engine.is_file() or not os.access(engine, os.X_OK):
        parser.error(f"missing executable {engine}")
    if args.j < 1 or not 0 < args.timeout < 60:
        parser.error("use positive jobs and a timeout below 60s")
    try:
        index, count = map(int, args.shard.split("/"))
        if not 1 <= index <= count:
            raise ValueError("expected shard I/N with 1 <= I <= N")
        paths = files(suite / "test", args.paths)[index - 1::count]
    except ValueError as error:
        parser.error(str(error))
    if not paths:
        parser.error("empty shard")
    command = [engine] + (["--no-jit"] if args.no_jit else [])
    worker = partial(check, suite=suite, command=command, timeout=args.timeout, modules=args.modules,
                     typed=args.typed_errors, agents=args.agents, native=args.native)
    totals = Counter()
    notifications = 0
    with ThreadPoolExecutor(args.j) as pool:
        for path, results in zip(paths, pool.map(worker, paths)):
            for mode, status, detail in results:
                totals[status] += 1
                if status == "pass" and detail:
                    notifications += 1
                    print("unhandled-rejection", path.relative_to(suite / "test"), mode, detail, file=sys.stderr)
                elif status != "pass":
                    print(status, path.relative_to(suite / "test"), mode, detail)
    if notifications:
        print(f"{notifications} passed variants with unhandled rejection notifications", file=sys.stderr)
    print(len(paths), "files,", sum(totals.values()), "variants,",
          ", ".join(f"{totals[s]} {s}" for s in ("pass", "fail", "unsupported", "timeout", "error")))
    return int(totals["pass"] != sum(totals.values()))


if __name__ == "__main__":
    raise SystemExit(main())
