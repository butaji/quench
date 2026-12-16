"""Attribute paired no-JIT kernels to actual Rust symbols in one primitive_probe image.

Build the same example against each revision, keeping the guest fixtures fixed.
Run tools/lua-board.py NEW --suite primitives --trace-core --before-probe OLD.
The two columns count instructions attributed to runtime methods, excluding
the outer host, CLI and compiler wrappers. Inlined code belongs to its caller.
The overlap column measures reachability within one build. Compare changes in
both columns before crediting an optimization to both languages.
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


def compare(binary, source, args, title):
    runs = samples(binary, source, args)
    lua, js = (core_costs(runs[lang]) for lang in ("lua", "js"))
    shared = lua & js
    print(f"{title}  Lua {lua.total():.3f}  JS {js.total():.3f}  overlap {shared.total():.3f}")
    keys = dict(lua.most_common(4) + js.most_common(4) + shared.most_common(2))
    for key in keys:
        print(f"{lua[key]:9.3f} {js[key]:9.3f}  {key}")
    return lua.total(), js.total()


def trace(binary, directory, cases, names, before=None):
    print("Runtime self instructions per input element. Both sizes checked against Lua 5.4.")
    print("Overlap sums the smaller positive cost for each matching symbol. Columns are Lua and JS.")
    for name in names:
        fixture, args, _ = cases[name]
        source = os.path.join(directory, fixture)
        print(f"\n{name}")
        current = compare(binary, source, args, "current")
        if before:
            old = compare(before, source, args, "before")
            print(f"Runtime instructions saved per element  Lua {old[0]-current[0]:.3f}  JS {old[1]-current[1]:.3f}")
