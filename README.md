<h3 align="center">Lua from one definition, written in QuenchCode.</h3>

<p align="center">
  <a href="https://quench.run">Website</a> ·
  <a href="https://quench.run/benchmarks/">Benchmarks</a> ·
  <a href="LICENSE-MIT">MIT</a>
</p>

---

This branch holds what runs Lua and the Lua programs of AWFY (Are We Fast Yet), and nothing else. Quench runs Lua from a definition written in **QuenchCode (QC)**, a small pure functional Lisp on a small kernel. The language is an interpreter in QC. One offline partial evaluator, `mix`, turns it into compiled code:

- **P1:** `mix(interpreter, program)` is the program compiled.
- **P2:** `mix(mix, interpreter)` is a compiler.
- **P3:** `mix(mix, mix)` is a compiler generator.

## Two programs

- **`qx`** is the developer tool: QC goes through `mix` and the printer, which writes the machine code, to the `quench` binary. No Cargo and no tests in that path.
- **`quench`** is the runtime that QX packages. It has two modes: the default and `--no-jit`.

## Rules

- **Less is more.** Of two designs that do one job, the one with fewer concepts and lines wins.
- **Rust is small.** It holds the seed and the VM core. QC never generates Rust.
- **Shared, not copied.** One `mix`, one analysis engine, one machine code printer, one definition of objects, calls, closures, exceptions and coroutines.
- **Facts at the edge.** A fact is proven where a value is written and trusted after that. A write that breaks it retires the code that relied on it. No checks while running.
- **No slow QC.** `qx` refuses any QC its analysis finds slow ([qc/kernel/LAWS.md](qc/kernel/LAWS.md)).
- **Size limits, shrink only.** They stand in [qc/qx/quench-limits.qc](qc/qx/quench-limits.qc).

## Build

```sh
git clone https://github.com/butaji/quench
cd quench
cargo build --release   # the Rust seed, once
git submodule update --init bench/are-we-fast-yet   # the AWFY programs
target/release/qx build target/quench
target/quench app.lua
target/quench --no-jit app.lua                # the second mode: no machine code is made while the program runs
```

## `qx`

`qx` is a short Rust seed; the tool itself is QC ([qc/qx/main.qc](qc/qx/main.qc)).

| Command | What it does |
| ------- | ------------ |
| `qx build OUT` | Write the `quench` binary to OUT |
| `qx show zero` | Name every untyped or impure place in the sources |
| `qx show copies` | Name what is written twice |
| `qx show read` / `alone` / `tree` | Show how the sources are read, what one file needs, and the tree of a program |
| `qx lint` / `qx lint limits` / `qx lint fix` | Check the one printed form of QC and the limits of [quench-limits.qc](qc/qx/quench-limits.qc); print the files in that form |

`bash push.sh` joins the tip of `v2-minimal`, checks, builds, runs `tests/results.sh` and pushes.

## Layout

| Path | What it is |
| ---- | ---------- |
| [`qc/kernel/`](qc/kernel) | The QC kernel: expander, `mix` (`bta.qc`, `spec.qc`, `clean.qc`), analysis (`facts.qc`, `slow.qc`), printer (`qs.qc`), heap, the core every language shares (`lang.qc`, `frame.qc`, `bytes.qc`), objects (`objects.qc`), Lua, grammars in `syntax/` |
| [`qc/qx/`](qc/qx) | `qx` in QC: driver, build, checks, limits |
| [`src/`](src) | Rust: the seeds, the kernel (reader, bytecode VM, memory, system calls) |
| [`tests/`](tests) | Lua programs that judge themselves, and `results.sh`, which runs them and every AWFY program with and without the JIT |
| [`bench/`](bench) | AWFY in Lua (`bench/awfy/bundle` writes the programs to `target/awfy` from the are-we-fast-yet submodule and `scale.patch`) |

## Contributing

Run a program, and if it breaks or is slow, [open an issue](https://github.com/butaji/quench/issues) with it. A small failing program is the most useful thing you can send.

---

<p align="center"><sub>MIT licensed · <a href="https://quench.run">quench.run</a></sub></p>
