"""Attribute paired no-JIT kernels to actual Rust symbols in one quench CLI.

Build the same CLI against each revision, keeping the guest fixtures fixed.
Run tools/lua-board.py NEW --suite primitives --trace-core --before-cli OLD.
The language columns count instructions attributed to runtime methods, excluding
the outer host, CLI and compiler wrappers. Inlined code belongs to its caller.
The overlap column measures reachability within one build. Compare changes in
all columns before crediting an optimization to all frontends.
Add --with-wasm --benches counted_step to include the validated WAT guest.
For a three-way setup trace, --with-wasm --benches startup prints an i32.
For fixed setup work, use --benches startup alone. This includes the first
print and runtime-owned compilation functions, and is not a wall-time score.
For the counted recurrence, add --benches counted_step,scan_count
--require-shared 'UnitPrefix>::sum' to check reachability in the new image
and lower core costs in both languages against a pre-optimization build.
"""
import collections
import functools
import operator
import os
import re
import subprocess
import tempfile

import callgrind
from tiers import interpreted
from board import fresh_environment


def profile(binary, script, args, expected):
    command = interpreted(binary, script, "run" if script.endswith(".wat") else None)
    with tempfile.NamedTemporaryFile(suffix=".cg") as out, fresh_environment() as env:
        run = callgrind.profile(command + args, cg_out=out.name, check=True, env=env,
                                extra=("--compress-strings=no", "--demangle=no"), aslr_off=False)
        if run.stdout != expected:
            raise ValueError(f"{script} {args}: expected {expected!r}, got {run.stdout!r}")
        return callgrind.raw_self_costs([out.name])


def samples(binary, source, args, languages):
    """Hold setup fixed. Scale complete rounds for a nested loop, blocks otherwise."""
    counts = {lang: [] for lang in languages}
    for blocks in (2, 32):
        if os.path.basename(source) == "counted_step":
            tail, work = [args[0], str(blocks)], (int(args[0]) - 1) * blocks
        elif os.path.basename(source) == "kernel":
            work = max(1, int(args[0]) * blocks // 1024)
            tail = [str(work), *args[1:]]
        else:
            work = 1024 * blocks
            tail = [str(work), *args[1:]]
        expected = subprocess.check_output(["lua5.4", source + ".lua", *tail], text=True)
        for lang, runs in counts.items():
            runs.append((work, profile(binary, source + "." + lang, tail, expected)))
    return counts


def core_costs(runs):
    (lo, base), (hi, full) = runs
    keys = [key for key in full.keys() | base.keys() if key and "quench_runtime" in key]
    # A host shim can mention the runtime in a type argument. Attribute by the
    # defining path or receiver, retaining the full instantiation and context.
    raw = "".join(key.partition("'")[0] + "\n" for key in keys)
    names = subprocess.check_output(["c++filt", "-s", "rust"], input=raw, text=True)
    costs = collections.Counter()
    for key, name in zip(keys, names.splitlines(), strict=True):
        if name.lstrip("<").startswith((
            "quench_runtime[", "quench_runtime_engine[",
            "quench_runtime::", "quench_runtime_engine::",
        )):
            _, mark, context = key.partition("'")
            costs[name + mark + context] += callgrind.per_iter(full[key], base[key], hi - lo)
    lane_entry = any("dispatch_fast" in key and value > 0 for key, value in costs.items())
    closed_entry_pattern = (
        r"::scalar_realm::closed::ClosedProgram"
        r"(?:<[^<>]+::scalar_realm::closed::(?:Bare|Module)>)?"
        r">::(?:run|execute|execute_lua)(?:::|$)"
    )
    closed_entry = any(
        re.search(closed_entry_pattern, name) and value > 0
        for key, value in costs.items()
        for name in (key.partition("'")[0],)
    )
    if not (lane_entry or closed_entry):
        raise ValueError("no lane or closed-runner entry symbol found in runtime trace")
    return costs


LABELS = {"lua": "Lua", "js": "JS", "wat": "Wasm"}


def columns(values):
    return "  ".join(f"{LABELS[lang]} {value:.3f}" for lang, value in values.items())


def require_shared(traces, symbol):
    """Compare concrete symbols, ignoring only Callgrind caller contexts."""
    def matching(costs):
        result = collections.Counter()
        for key, cost in costs.items():
            name = key.partition("'")[0]
            if symbol in name:
                result[name] += cost
        return result

    matches = {lang: matching(costs) for lang, costs in traces.items()}
    shared = functools.reduce(operator.and_, matches.values())
    if not shared:
        totals = columns({lang: costs.total() for lang, costs in matches.items()})
        raise ValueError(f"{symbol!r} has no identical positive-cost runtime symbol in every trace ({totals})")
    for name in sorted(shared):
        print(f"Shared  {columns({lang: costs[name] for lang, costs in matches.items()})}  {name}")


def compare(runs, title, required=None):
    traces = {lang: core_costs(pair) for lang, pair in runs.items()}
    shared = functools.reduce(operator.and_, traces.values())
    totals = {lang: costs.total() for lang, costs in traces.items()}
    print(f"{title}  {columns(totals)}  overlap {shared.total():.3f}")
    keys = dict(item for costs in traces.values() for item in costs.most_common(4))
    keys.update(shared.most_common(2))
    for key in keys:
        print(" ".join(f"{costs[key]:9.3f}" for costs in traces.values()), key)
    if required:
        require_shared(traces, required)
    return totals


def compare_builds(measure, binary, before, required, unit):
    current = compare(measure(binary), "current", required)
    if before:
        old = compare(measure(before), "before")
        saved = {lang: old[lang] - value for lang, value in current.items()}
        print(f"Runtime instructions saved per {unit}  {columns(saved)}")
        if required and min(saved.values()) <= 0:
            raise ValueError("shared execution did not reduce every runtime cost")


def trace_startup(binary, source, expected, before=None, required=None, with_wasm=False):
    """A startup sample measures one whole invocation against zero invocations."""
    print("Runtime self instructions through first print, including runtime-owned compilation.")
    with tempfile.TemporaryDirectory() as directory:
        paths = {}
        scripts = {"lua": source, "js": 'console.log("hi");\n'}
        if with_wasm:
            expected = "1\n"
            scripts = {"lua": "print(1)", "js": "console.log(1);",
                       "wat": '(module (func (export "run") (result i32) i32.const 1))'}
        for lang, code in scripts.items():
            paths[lang] = os.path.join(directory, "startup." + lang)
            with open(paths[lang], "w") as script:
                script.write(code)

        def measure(image):
            return {lang: [(0, collections.Counter()), (1, profile(image, path, [], expected))]
                    for lang, path in paths.items()}

        compare_builds(measure, binary, before, required, "startup")


def trace(binary, directory, cases, names, before=None, required=None, with_wasm=False):
    print("Runtime self instructions per input element. Both sizes checked against Lua 5.4.")
    languages = tuple(LABELS) if with_wasm else ("lua", "js")
    print("Overlap sums the minimum positive cost per matching symbol. Columns:", *map(LABELS.get, languages))
    for name in names:
        fixture, args, _ = cases[name]
        source = os.path.join(directory, fixture)
        print(f"\n{name}")
        compare_builds(lambda image: samples(image, source, args, languages), binary, before, required, "element")
