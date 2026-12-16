"""Attribute paired no-JIT kernels to actual Rust symbols in one primitive_probe image.

Build the same example against each revision, keeping the guest fixtures fixed.
Run tools/lua-board.py NEW --suite primitives --trace-core --before-probe OLD.
The two columns count instructions attributed to runtime methods, excluding
the outer host, CLI and compiler wrappers. Inlined code belongs to its caller.
The overlap column measures reachability within one build. Compare changes in
both columns before crediting an optimization to both languages.
For fixed setup work, use --benches startup alone. This includes the first
print and runtime-owned compilation functions, and is not a wall-time score.
For the counted recurrence, add --benches counted_step,scan_count
--require-shared 'UnitPrefix>::sum' to check reachability in the new image
and lower core costs in both languages against a pre-optimization build.
"""
import collections
import os
import subprocess
import tempfile

import callgrind


def profile(binary, script, args, expected):
    with tempfile.NamedTemporaryFile(suffix=".cg") as out:
        run = callgrind.profile([binary, script, *args], cg_out=out.name, check=True,
                                extra=("--compress-strings=no", "--demangle=no"), aslr_off=False)
        if run.stdout != expected:
            raise ValueError(f"{script} {args}: expected {expected!r}, got {run.stdout!r}")
        return callgrind.raw_self_costs([out.name])


def samples(binary, source, args):
    """Hold setup fixed. Scale complete rounds for a nested loop, blocks otherwise."""
    counts = {lang: [] for lang in ("lua", "js")}
    for blocks in (2, 32):
        if os.path.basename(source) == "counted_step":
            tail, work = [args[0], str(blocks)], (int(args[0]) - 1) * blocks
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
        if name.lstrip("<").startswith(("quench_runtime[", "quench_runtime_engine[")):
            _, mark, context = key.partition("'")
            costs[name + mark + context] += callgrind.per_iter(full[key], base[key], hi - lo)
    if not any("dispatch_fast" in key for key in costs):
        raise ValueError("no lane symbols found; use an unstripped lane build and Rust-aware c++filt")
    return costs


def require_shared(lua, js, symbol):
    """Compare concrete symbols, ignoring only Callgrind caller contexts."""
    def matching(costs):
        result = collections.Counter()
        for key, cost in costs.items():
            name = key.partition("'")[0]
            if symbol in name:
                result[name] += cost
        return result

    left, right = matching(lua), matching(js)
    shared = left & right
    if not shared:
        raise ValueError(f"{symbol!r} has no identical runtime symbol with positive costs "
                         f"in both traces (Lua {left.total():.6f}, JS {right.total():.6f})")
    for name in sorted(shared):
        print(f"Shared  Lua {left[name]:.6f}  JS {right[name]:.6f}  {name}")


def compare(runs, title, required=None):
    lua, js = (core_costs(runs[lang]) for lang in ("lua", "js"))
    shared = lua & js
    print(f"{title}  Lua {lua.total():.3f}  JS {js.total():.3f}  overlap {shared.total():.3f}")
    keys = dict(lua.most_common(4) + js.most_common(4) + shared.most_common(2))
    for key in keys:
        print(f"{lua[key]:9.3f} {js[key]:9.3f}  {key}")
    if required:
        require_shared(lua, js, required)
    return lua.total(), js.total()


def compare_builds(measure, binary, before, required, unit):
    current = compare(measure(binary), "current", required)
    if before:
        old = compare(measure(before), "before")
        saved = [a - b for a, b in zip(old, current, strict=True)]
        print(f"Runtime instructions saved per {unit}  Lua {saved[0]:.3f}  JS {saved[1]:.3f}")
        if required and min(saved) <= 0:
            raise ValueError("shared execution did not reduce both runtime costs")


def trace_startup(binary, source, expected, before=None, required=None):
    """A startup sample measures one whole invocation against zero invocations."""
    print("Runtime self instructions through first print, including runtime-owned compilation.")
    with tempfile.TemporaryDirectory() as directory:
        paths = {}
        for lang, code in (("lua", source), ("js", 'console.log("hi");\n')):
            paths[lang] = os.path.join(directory, "startup." + lang)
            with open(paths[lang], "w") as script:
                script.write(code)

        def measure(image):
            return {lang: [(0, collections.Counter()), (1, profile(image, path, [], expected))]
                    for lang, path in paths.items()}

        compare_builds(measure, binary, before, required, "startup")


def trace(binary, directory, cases, names, before=None, required=None):
    print("Runtime self instructions per input element. Both sizes checked against Lua 5.4.")
    print("Overlap sums the smaller positive cost for each matching symbol. Columns are Lua and JS.")
    for name in names:
        fixture, args, _ = cases[name]
        source = os.path.join(directory, fixture)
        print(f"\n{name}")
        compare_builds(lambda image: samples(image, source, args), binary, before, required, "element")
