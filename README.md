<p align="center">
  <a href="https://quench.run">
    <img src="docs/assets/quench-logo.png" alt="quench." width="560">
  </a>
</p>

<h3 align="center">A JavaScript, TypeScript and WebAssembly runtime, written in Rust.</h3>

<p align="center">
  One interpreter defines what JavaScript means. Two JIT tiers and an AOT compiler are that interpreter, specialized.
</p>

<p align="center">
  <a href="https://github.com/tc39/test262"><img alt="Test262: 53,353 passing, 0 failing" src="https://img.shields.io/badge/Test262-53%2C353%20pass%20%C2%B7%200%20fail-EF5102?style=flat-square"></a>
  <a href="https://github.com/WebAssembly/spec"><img alt="Wasm spec: 67,124 / 67,124" src="https://img.shields.io/badge/Wasm%20spec-67%2C124%20%2F%2067%2C124-3C3C3C?style=flat-square"></a>
  <img alt="Written in Rust" src="https://img.shields.io/badge/engine-100%25%20Rust-3C3C3C?style=flat-square&logo=rust">
  <a href="LICENSE-MIT"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-3C3C3C?style=flat-square"></a>
  <a href="https://github.com/butaji/quench/stargazers"><img alt="GitHub stars" src="https://img.shields.io/github/stars/butaji/quench?style=flat-square&color=EF5102"></a>
</p>

<p align="center">
  <a href="https://quench.run">Website</a> ·
  <a href="https://quench.run/blog/">Blog</a> ·
  <a href="#built-for-agent-code-mode">For AI agents</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#benchmarks">Benchmarks</a> ·
  <a href="#how-it-works">How it works</a>
</p>

---

```console
$ quench app.ts                      # run TypeScript, JavaScript or WebAssembly
$ quench --build-aot app.ts -o app   # or compile the whole program to one native executable
$ ./app
```

## Why Quench

- **Conformant first.** Test262 passes 53,353 tests with zero failures, with the JIT off and on. The WebAssembly spec suite passes 67,124 of 67,124.
- **Small.** On the official V8-v7 board (13 December 2026, build `b598306d`), seven of eight benchmarks run with the JIT on in under half the memory of the smaller of Node and Bun.
- **Measured progress, not wins yet.** A benchmark counts as won only when every tier is a pure projection of the staged rows, and not every tier is one yet (the last purity-debt count was 104 on 13 December 2026; since 14 December hand-written paths are blocked by private types and crate boundaries rather than counted). On the official V8-v7 board of 13 December (build `b598306d`), with the JIT on, four of eight V8-v7 benchmarks reach the target of 1.5x the score at 0.5x the memory of the better of Node and Bun; crypto (0.07x) and earley-boyer (0.12x) are far behind. With the JIT off, none reaches both the score and the memory target yet.
- **One semantics.** The interpreter, b-jit, u-jit and AOT derive each opcode's meaning from one shared definition, so the tiers agree about what a program means. The few hand-written exceptions left are not counted; the types and crate boundaries are the only gate.
- **TypeScript types are kept.** Types are not erased before execution. A type annotation, or JSDoc in plain JavaScript, becomes a fact that is checked once and trusted by every tier, so typed code can start out specialized.
- **Native hot module replacement.** `quench --hmr app.ts` swaps an edited module in place when it or its importers accept the update through `import.meta.hot` or `module.hot`, and restarts the process otherwise. No bundler or dev server.
- **Native executables from one compiler.** `quench compile` is the u-jit's residual specializer applied to the whole closed program: every emitted instruction is a staged row or a static fold. A program it cannot compile purely is refused with the reason and no file; only programs that run `eval`, `with` or the `Function` constructor can ask for an image with the interpreter (`--engine-for-dynamic-code`). The earlier strict build-time evaluation and its replay image were deleted on 10 December 2026. Five V8 v7 benchmarks (richards, navier-stokes, deltablue, splay and raytrace) compile to pure residual images with output matching Node; in the official AOT board at build `62ed9fb328` (11 December 2026) richards 1.04x, navier-stokes 1.30x, deltablue 0.98x and raytrace 0.47x the score of their C versions (`cc -O2`), each with less peak memory and a 1.7x to 2.2x larger binary (measurements, not wins: a result is a win only when every tier is a pure projection and hot-path checks are 0). Residual images free escaped objects with a precise-root garbage collector. The goal for every program is under 1 MB and 1 ms.
- **Node-compatible.** `node:` APIs are implemented in Rust and checked against a local Node oracle, and the source is parsed by [OXC](https://github.com/oxc-project/oxc).

## Built for agent Code Mode

More and more agents write code and run it inside the harness instead of chaining tool calls one at a time. A busy machine can host hundreds of these agents, each running code nobody reviewed. That needs a JavaScript engine that lives inside the harness, stays small, runs without a JIT, and runs whatever the model wrote. That is the slot Quench is built for.

- **The QuickJS slot, with more speed.** Today the choice is QuickJS for small scripts or V8 for heavy ones. Quench aims at QuickJS's place (small, embedded, interpreter only) with an interpreter well ahead of the ones in V8 and JavaScriptCore: with the JIT off, V8-v7 scored 1.49x to 2.57x the best of `node --jitless` and Bun JIT-off on 14 November 2026 (1.37x geometric mean on 28 November), and five of the eight benchmarks peak at 6.4 to 8.2 MB, against 43 to 50 MB for Node and 16 to 26 MB for Bun. We have not benchmarked against QuickJS yet; that comparison is next, and it will be published either way.
- **Embeddable and Rust-native.** [`ql`](src/lib.rs) is a Rust library. The harness creates a `Runtime` with its own `Host`, exposes its tools as host functions, and can stop runaway code from another thread with an execution interrupt. Generated code runs in the harness's own process, with no subprocess and no IPC. It is not on crates.io yet and the API will still change.
- **No JIT required.** `--no-jit`, which is also the library's default mode, runs the interpreter only (WebAssembly included), so no machine code is generated while untrusted code runs. That takes JIT compiler bugs off the attack surface and gives an attacker far less control over the machine code that executes, which Spectre-style attacks rely on. The speed above is measured with the JIT off. The engine is still not a sandbox on its own: isolation and limits come from your host.
- **Full JavaScript and TypeScript.** Test262 passes 53,353 tests with zero failures, TypeScript runs directly with no build step, and `node:` APIs are there too. Code a model writes just runs: there is no "Lua needs a C extension for that" step, and models write JavaScript and TypeScript far better than Lua.

## Benchmarks

<p align="center">
  <img src="docs/assets/quench-nojit-v8v7.png" alt="V8-v7 with the JIT off: Quench scores 2.14x, 2.06x and 1.80x the best peer on raytrace, crypto and richards, at 7.1, 8.2 and 6.4 MB peak memory" width="880">
</p>

V8-v7 suite, interpreter only in every engine: `quench --no-jit` against `node --jitless` and Bun with `BUN_JSC_useJIT=0`. Score is relative to the faster of the two (higher is better); memory is peak RSS relative to the smaller of the two (lower is better). Measured 14 November 2026 on a 4-core Linux machine.

| Benchmark     | Quench score | Node `--jitless` | Bun JIT off | Score vs best | Quench RSS | RSS vs best |
| ------------- | -----------: | ---------------: | ----------: | ------------: | ---------: | ----------: |
| navier-stokes |        7,166 |            1,723 |       2,788 |     **2.57x** |     7.6 MB |   **0.38x** |
| raytrace      |        8,084 |            3,780 |       2,711 |     **2.14x** |     7.1 MB |   **0.28x** |
| crypto        |        3,520 |            1,232 |       1,706 |     **2.06x** |     8.2 MB |   **0.32x** |
| splay         |        6,940 |            3,722 |       2,995 |     **1.86x** |    58.7 MB |       1.07x |
| richards      |        2,759 |            1,220 |       1,529 |     **1.80x** |     6.4 MB |   **0.40x** |
| regexp        |        5,179 |            3,049 |         709 |     **1.70x** |    16.2 MB |   **0.50x** |
| deltablue     |        2,237 |            1,488 |       1,200 |     **1.50x** |     6.9 MB |   **0.28x** |
| earley-boyer  |        8,365 |            5,600 |       4,686 |     **1.49x** |    15.8 MB |   **0.55x** |

Not every row is a win yet: splay uses slightly more memory than Bun. On the larger [JetStream 3](https://quench.run/blog/where-quench-stands/) suite with the JIT off, Quench's geometric-mean score is 34.3 against Node's 39.7 and Bun's 32.2, at 28.5 MB peak memory against 110.1 MB and 47.7 MB. Closing that score gap is the current work.

## Quick start

Quench is early and has no packaged releases yet. Build it from source with the pinned Rust toolchain (`rust-toolchain.toml`, installed by `rustup` automatically):

```sh
git clone https://github.com/butaji/quench
cd quench
cargo build --release --bin qx --bin quench-exp   # the one optimized build (about 75 s cold on 4 cores, see below)
target/release/qx build                           # writes the runtime to target/quench
```

The repository is one Cargo package, `qx`: the library `ql` (`src/lib.rs`), the bootstrap `quench-exp`, and the developer tools `qx`, `peak-rss`, `test262` and `quench-js` (`src/bin/`). The engine is pure Rust.

Copy `target/quench` to the target machine with the same OS and CPU capabilities. QX emits one set of native handlers and freezes separate QC, Lua and JS startup heaps. Quench selects a heap by script extension, with Lua as the default. QX generates the JS compiler from the interpreter through the third and second Futamura projections. Quench runs that compiler on each input script. The separate `qx js` command runs the same generated compiler (`qc/gen/js-compiler.qc`). Pass `--no-jit` before the script to disable runtime tiering.

```sh
./target/quench app.qc
./target/quench app.lua
./target/quench app.js
./target/quench --no-jit app.js
```

## Development loop

There is one optimized profile, `release`: no LTO, four codegen units, incremental. A one-line Rust edit rebuilds in 15 to 20 s on 4 cores, and its Ir on the AWFY runs is 0.3% to 1.8% above the former fat-LTO build (`lto = "fat"`, 170 s per edit), short of the 0.5% goal. Every loop tool builds it and measures it:

- `qx prim [NAME...]` builds `quench-exp` under `release` and measures it.
- `qx watch` rebuilds `qx` and the bootstrap under `release` and re-executes the new `qx`.
- `bench/check.sh`, `bench/measure.sh`, `bench/prims.sh`, `bench/prims-asm.sh` and `bench/clif-ir.sh` build what they run through `bench/lib.sh`.
- `qx prof` builds its counting build (`prof` feature) under `release` in `target/prof`.
- The interpreter's handlers are `src/vm/ops_gen.rs`, printed by `qc/rust-ops.qc` from the op forms in `qc/ops/*.qc`. A change to `qc/ops` is: edit, `qx gen` (with the build you have), rebuild. The `generated_handlers_are_current` test fails until `qx gen` has run.

Official numbers are taken on the same profile. Numbers taken before this profile change (fat LTO, or the former `release-thin`) are not comparable to the current ones.

`cargo test` runs the `test` profile: our crate at opt-level 1, the dependencies at opt-level 3 (Cranelift and the parser run in-process in the tests), no debuginfo. The whole suite runs in about 45 s warm: the lib's tests about 16 s (118 s single-threaded in the debug profile), then `tests/jones.rs` 28 s, which compiles its regions on the one JIT thread (`src/vm/clif.rs`, `submit`). A one-file edit rebuilds the test binaries in about 5 s. The first build of the test profile compiles the dependencies once more (a few minutes). Never `cargo test --release`: it runs the optimized profile's tests, which are slow to build. Regenerate the generated compilers (`qc/gen/*.qc`) with `qx gen`, twice when one changes.

Bench scripts find binaries under `CARGO_TARGET_DIR` when it is set, else under cargo's target directory (`cargo metadata`), as `<target>/<triple>/<profile>/<name>`. `QX=PATH` overrides the engine a script runs.

The Test262 runner needs a checkout of tc39/test262: `qx test262 --root DIR`, or `TEST262_ROOT=DIR` in the environment.

Choose an execution tier with a flag. Every mode must print the same output:

| Flag        | What runs                                            |
| ----------- | ---------------------------------------------------- |
| *(default)* | Interpreter, tiering up to the native tiers when hot |
| `--no-jit`  | Interpreter only                                     |
| `--b-jit`   | Copy-and-patch baseline JIT                          |
| `--u-jit`   | Cranelift optimizing JIT                             |

## How it works

```
             TypeScript / JavaScript / Wasm
                          │  OXC parser, types kept
                          ▼
                  register bytecode
                          │
     ┌───────────────┬────┴──────────┬────────────────┐
     ▼               ▼               ▼                ▼
 interpreter       b-jit           u-jit             AOT
 one 64-bit     copy-and-patch    Cranelift      whole program →
 word / value     stencils       optimizing     native executable
     └───────────────┴──── one opcode definition ─────┘
```

Each opcode's meaning is written once, as a staged row over a `Stage` trait. The interpreter runs the row directly, b-jit instantiates it as prebuilt machine-code stencils, and u-jit and AOT emit it as Cranelift IR. These are [Futamura projections](https://en.wikipedia.org/wiki/Partial_evaluation#Futamura_projections) in practice: every native tier is the interpreter specialized to what is known about the program.

The engine follows a few laws, enforced by lints and tests in this repository:

- **Check once.** A fact about a value is proved at most once, then trusted by every later use and every later tier.
- **Reactive, not guarded.** Facts that rarely change, such as shapes, prototype chains and callee identity, are dependencies that invalidate code when they change, so the fast path pays nothing per use.
- **Measured against C.** Every operation has an instruction budget, with the C a programmer would write as the reference.

| Path | What it is |
| ---- | ---------- |
| [`src/vm/`](src/vm) | The interpreter: one handler per opcode, dispatch, the object model over the heap |
| [`src/qc/`](src/qc) | QuenchCode: the compilers, the partial evaluator (`mix`), the native library |
| [`src/clif/`](src/clif) | Cranelift handlers for the development `--clif` mode (feature `clif`) |
| [`src/lua/`](src/lua) · [`src/js/`](src/js) | The Lua and JavaScript front ends |
| [`src/image/`](src/image) | The executable image written beside the bootstrap |
| [`src/bin/qx/`](src/bin/qx) | The developer tool `qx`: laws, `prim`, `watch`, `build`, `prof` |
| [`qc/`](qc) | The QuenchCode sources (`.qc`), read from disk |
| [`bench/`](bench) | AWFY and primitive benchmarks, and the check and measure scripts |

## Conformance

The Test262 runner reports every raw outcome. 53 cases fail in exactly the way Node fails them (for example, Node has no `Error.prototype.stack` accessor); they are listed with reasons in `node-waivers.json`, which is not in this single-package tree yet, and stay counted as failures in every report. A waiver is rejected the moment its case starts passing or fails differently.

## Roadmap

- [x] Test262 with zero unexplained failures, JIT off and on
- [x] WebAssembly spec suite, 100%
- [ ] Interpreter ahead of `node --jitless` and Bun JIT-off on every V8-v7 row (met 14 November 2026; earley-boyer is behind at b598306d, 13 December 2026)
- [ ] Interpreter at 1.5x the best peer's score and half its memory on every V8-v7 and JetStream 3 row
- [ ] Each native tier faster than the one below it, with every u-jit operation at most 3x the equivalent C plus 6 instructions
- [ ] AOT executables within 5x of C on JetStream, under 1 MB, starting in 1 ms
- [ ] 100% Node API parity
- [ ] Packaged releases

## Contributing

The most useful thing you can send is a program that breaks or runs slowly: build Quench, point it at TypeScript or JavaScript you already have, and [open an issue](https://github.com/butaji/quench/issues). `quench-wasm`, `quench-regexp` and `quench-intl` are self-contained and good places to start on the engine.

---

<p align="center">
  <b>If an engine that is small, fast without a JIT and honest about its numbers is something you want to exist, please ⭐ star the repo.</b><br>
  It is how we know to keep going.
</p>

<p align="center">
  <a href="https://github.com/butaji/quench/stargazers"><img src="https://img.shields.io/github/stars/butaji/quench?style=social" alt="Star butaji/quench on GitHub"></a>
</p>

<p align="center"><sub>MIT licensed · <a href="https://quench.run">quench.run</a></sub></p>
