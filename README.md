<p align="center">
  <a href="https://quench.run">
    <img src="docs/assets/quench-logo.png" alt="quench." width="560">
  </a>
</p>

<h3 align="center">JavaScript and Lua from one definition each, written in QuenchCode.</h3>

<p align="center">
  <a href="https://quench.run">Website</a> ·
  <a href="https://quench.run/benchmarks/">Benchmarks</a> ·
  <a href="LICENSE-MIT">MIT</a>
</p>

---

Quench runs JavaScript and Lua from definitions written in **QuenchCode (QC)**, a small pure functional Lisp on a small kernel. Each language is an interpreter in QC. One offline partial evaluator, `mix`, turns those interpreters into compiled code for every language:

- **P1:** `mix(interpreter, program)` is the program compiled.
- **P2:** `mix(mix, interpreter)` is a compiler.
- **P3:** `mix(mix, mix)` is a compiler generator.

All three pass as laws today (`qx check law`). Done means **typed Jones optimal**: a compiled program keeps no interpreter dispatch and no boxing its types rule out. Lua and JS programs do not reach that yet.

### What is proven

`qx check jones-proof` proves typed Jones optimality per program, the same way for every front end. It takes the residual `mix` just made and the program's typed twin in QC, and [Lean](https://lean-lang.org) proves the theorem `Jones` of [proof/Jones.lean](proof/Jones.lean) about the two: on **every** input the twin answers, the residual gives the same answer, at a cost no higher than the twin's plus a stated slack. Cost is the count of `qc/qx/work.qc` taken along the run. A residual with a kind test, an allocation or a runtime call in its kernel cannot even be stated there.

| Front end | Proven | Slack |
| --- | --- | --- |
| QC (`mix` of the self-interpreter `eval.qc`) | 8 of 8 | none: Jones's own criterion |
| Lua | 6 of 8 | none for calls; for loops 4, and 8 for each 16,384 of the twin's cost (the collector's safepoint every 4096 passes) |
| JavaScript | 1 of 8 | 1 for the loop (its answer is left in a slot) |

The programs are those of `qc/qx/check/jones/` and `qc/qx/check/proof/`. For the rest the check says what the residual keeps. In Lua a call nested in a tail call (`ack`) keeps kind tests and argument lists, and a loop that carries two values hands them over in a list at each safepoint. In JavaScript functions and most loops still test kinds and box.

What this does not say: it is a proof for each program checked, not for all programs of a language, since `mix` itself is not verified. It is about the function that does the program's work; startup, `print` and the collector's own work are outside it, and so is the machine code the printer makes. Trusted are Lean, the semantics in `proof/Jones.lean`, and `read` and `term` in [proof/Cert.lean](proof/Cert.lean), which turn QC text into Lean terms. The rest of `Cert.lean` only guesses, and Lean refuses a wrong guess.

## Two programs

- **`qx`** is the developer tool: QC goes through `mix` and the Cranelift printer to the `quench` binary. No Cargo and no tests in that path.
- **`quench`** is the runtime that `qx build` writes.

## Rules

- **Less is more.** Of two designs that do one job, the one with fewer concepts and lines wins.
- **Rust is small.** It holds the seed, the VM core and a thin Cranelift binding. QC never generates Rust.
- **Shared, not copied.** One `mix`, one analysis engine, one Cranelift printer, one definition of objects, calls, closures, exceptions and coroutines for JS and Lua.
- **Facts at the edge.** A fact is proven where a value is written and trusted after that. A write that breaks it retires the code that relied on it. No checks while running.
- **No slow QC.** `qx` refuses any QC its analysis finds slow ([qc/kernel/LAWS.md](qc/kernel/LAWS.md)).
- **Size limits, shrink only.** About 24,000 lines: Rust 2,000, QC about 22,000 (of it the language-neutral core 3,500). Binary size, startup and memory limits are laws in [qc/qx/quench-limits.qc](qc/qx/quench-limits.kq).

## Status (22 December 2026)

Work order: correctness first (test262 for JS, the Lua 5.4 test suite for Lua), then tuning the interpreter and P1 to P3, then the benchmarks (AWFY, JetStream) on startup, memory and speed.

| | Today |
| --- | --- |
| Lua | In the `quench` binary. 86 of 86 files of `tests/lua` pass |
| JavaScript | Parsed by a QC grammar. In the `quench` binary. 54,111 of 54,111 files of test262 pass |
| `quench` (Lua) | 10.3 MB as `qx build` writes it (5.2 MB stripped), 5.1M instructions and 12.9 MB peak memory to start an empty script (commit 06511c8b83) |
| Speed | Correct, not tuned. About 100 to 280 times the instructions of `lua5.4` on AWFY today |
| Code | Rust 3,904 lines, QC 50,141 lines, both shrinking to the limits |

TypeScript, WebAssembly and AOT executables come later.

## Build

```sh
git clone https://github.com/butaji/quench
cd quench
cargo build --release --bin qx --bin quench   # the Rust seed, once
target/release/qx build                       # writes target/quench
target/quench app.lua
target/quench app.js
target/quench --no-jit app.lua                # the second mode: no machine code is made while the program runs
```

## `qx`

`qx` is a short Rust seed; the tool itself is QC ([qc/qx/main.qc](qc/qx/main.qc)).

| Command | What it does |
| ------- | ------------ |
| `qx build [OUT]` | Write the `quench` binary, with Lua and JavaScript in it |
| `qx check [WORD...]` | Run the checks, all QC programs in [qc/qx/check/](qc/qx/check) (`law`, `lua-suite`, `test262`, ...) |
| `qx check random lua\|js [COUNT] [SEED]` | Run random programs through the interpreter and P1, and shrink the first one that prints otherwise |
| `qx qc FILE [ARGS]` | Run a QC program |
| `qx kq-lua FILE` / `qx kq-js FILE` | Run Lua or JavaScript on the kernel |
| `qx kq-p1 FILE` | P1: specialize the Lua interpreter to a program |
| `qx parse LANG FILE` | Parse QC, Lua or JavaScript with the QC grammars |
| `qx show count [FILE]` | Count untyped places in every program, or in one. One unit is one operand of one operation in one function whose type is not proven; `qx show types FILE` lists them. `misfits` are stores and arguments outside their declared type. `live-functions` get and return values; when that number falls, a lower place count is not real |
| `qx show call-costs FILE` | Inspect the binding-time analysis of JS or Lua before specialization. Each named entry shows its cached size, whole-call mark and parameter classes. See `whole-mark`, `kept-call?` and `ann-param` for the encoding. These are compiler estimates, not measured instruction counts. |
| `qx check jones-lua` / `qx check jones-js` | Report excess syntax, untyped operands, work and conditionals per fixture. Subtract the empty program and paired QC reference before summing positive differences. Use `qx check jones-speed` for executed instruction budgets. |
| `qx check jones-proof` | Prove typed Jones optimality of each fixture in QC, Lua and JS, or say what the residual keeps. Needs the `lean` of `proof/lean-toolchain` on `PATH`, so it is not part of the push check. The certificates stay in `target/jones-proof/`. |
| `qx check residual-laws` | Run all residual checks with one mix image. For shorter runs use `ends-laws`, `parser-p1-laws`, `residual-p1-laws`, `typed-laws` or `step-laws` individually with `qx check`. |
| `qx prof CMD ARGS` | Instructions per QC function |

## Layout

| Path | What it is |
| ---- | ---------- |
| [`qc/kernel/`](qc/kernel) | The QC kernel: expander, `mix` (`bta.qc`, `spec.qc`, `clean.qc`), analysis (`facts.qc`, `slow.qc`), printer (`clif.qc`), heap, the shared JS and Lua core (`lang.qc`), the languages, grammars in `syntax/` |
| [`qc/qx/`](qc/qx) | `qx` in QC: driver, build, checks, limits |
| [`proof/`](proof) | The Lean theory of typed Jones optimality and the certificate writer |
| [`src/`](src) | Rust: the seeds, the kernel (reader, bytecode VM, memory, system calls), the Cranelift binding |
| [`tests/`](tests) | The Lua suite and test262 |
| [`bench/`](bench) | AWFY in Lua, primitives, the JetStream harness |

## Contributing

Run a program, and if it breaks or is slow, [open an issue](https://github.com/butaji/quench/issues) with it. A small failing program is the most useful thing you can send.

---

<p align="center"><sub>MIT licensed · <a href="https://quench.run">quench.run</a></sub></p>
