#!/usr/bin/env python3
"""awfy-js-bundle.py AWFY_CHECKOUT: write quench-bench/awfy-js/<bench>.js, the JS twins of quench-bench/lua/awfy.

Each file bundles the upstream benchmarks/JavaScript modules (smarr/are-we-fast-yet, the same commit as the
Lua bundles) behind a CommonJS shim and the Lua bundles' driver: `<engine> <bench>.js [iterations] [inner]`
prints `<Name> ok <iterations>`, so node, qjs and Quench all run the same file and match <bench>.expected.
"""
import pathlib, re, subprocess, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
AWFY = {"bounce": ("Bounce", 1500), "cd": ("CD", 250), "deltablue": ("DeltaBlue", 12000), "havlak": ("Havlak", 1500),
        "json": ("Json", 100), "list": ("List", 1500), "mandelbrot": ("Mandelbrot", 500), "nbody": ("NBody", 250000),
        "permute": ("Permute", 1000), "queens": ("Queens", 1000), "richards": ("Richards", 100), "sieve": ("Sieve", 3000),
        "storage": ("Storage", 1000), "towers": ("Towers", 600)}
DRIVER = """const __args = typeof scriptArgs !== 'undefined' ? scriptArgs.slice(1) : process.argv.slice(2);
const iterations = parseInt(__args[0] || '1', 10);
const inner = parseInt(__args[1] || '{inner}', 10);
const bench = __require('{module}').newInstance();
for (let i = 0; i < iterations; i += 1) {{
  if (!bench.innerBenchmarkLoop(inner)) throw new Error('{name}: incorrect result');
}}
console.log('{name} ok ' + iterations);
"""


def main(checkout):
    src = pathlib.Path(checkout) / "benchmarks" / "JavaScript"
    commit = subprocess.check_output(["git", "rev-parse", "--short=12", "HEAD"], cwd=checkout, text=True).strip()
    out = ROOT / "quench-bench" / "awfy-js"
    out.mkdir(exist_ok=True)
    for module, (name, inner) in AWFY.items():
        parts = [f"// AWFY {name} (smarr/are-we-fast-yet {commit}, benchmarks/JavaScript), bundled with its modules.",
                 "'use strict';", "const __modules = {}, __loaded = {};",
                 "function __require(name) {",
                 "  name = name.replace(/^\\.\\//, '');",
                 "  if (!(name in __loaded)) { const module = { exports: {} }; __loaded[name] = module.exports;",
                 "    __modules[name](module, module.exports); __loaded[name] = module.exports; }",
                 "  return __loaded[name];", "}"]
        for dep in ("som", "benchmark", module):
            body = (src / f"{dep}.js").read_text()
            body = re.sub(r"\brequire\(", "__require(", body)
            parts.append(f"__modules['{dep}'] = function (module, exports) {{\n{body}\n}};")
        parts.append(DRIVER.format(inner=inner, module=module, name=name))
        (out / f"{module}.js").write_text("\n".join(parts))
        expected = ROOT / "quench-bench" / "lua" / "awfy" / f"{module}.expected"
        (out / f"{module}.expected").write_text(expected.read_text())


if __name__ == "__main__":
    main(sys.argv[1])
