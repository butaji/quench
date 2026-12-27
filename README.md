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

The projection equations and the absence of interpreter overhead are separate claims. `qx check pure-laws` still rejects P2 and P3 when interpreter syntax survives specialization. **Typed Jones optimality** also requires the generated code to eliminate dispatch, boxing and other work that its types an

## Two programs

- **`qx`** is the developer tool: QC goes through `mix` and the printer, which writes the machine code, to the `quench` binary. No Cargo and no tests in that path.
- **`quench`** is the runtime that QX packages. It has two modes: the default and `--no-jit`. Release builds currently fail because the linked compiler retains its interpreter annotation. Use `qx build-dev` for local testing.

## Rules

- **Less is more.** Of two designs that do one job, the one with fewer concepts and lines wins.
- **Rust is small.** It holds the seed and the VM core. QC never generates Rust.
- **Shared, not copied.** One `mix`, one analysis engine, one machine code printer, one definition of objects, calls, closures, exceptions and coroutines.
- **Facts at the edge.** A fact is proven where a value is written and trusted after that. A write that breaks it retires the code that relied on it. No checks while running.
- **No slow QC.** `qx` refuses any QC its analysis finds slow ([qc/kernel/LAWS.md](qc/kernel/LAWS.md)).
- **Size limits, shrink only.** About 24,000 lines: Rust 2,000, QC about 22,000 (of it the language-neutral core 3,500). Binary size, startup and memory limits are laws in [qc/qx/quench-limits.qc](qc/qx/quench-limits.qc).

## Build

```sh
git clone https://github.com/butaji/quench
cd quench
cargo build --release   # the Rust seed, once
target/release/qx build-dev                       # writes target/quench-dev
target/quench-dev app.lua
target/quench-dev aot app.lua app                 # one standalone binary; needs only quench, not this repository
target/quench-dev --no-jit app.lua                # the second mode: no machine code is made while the program runs
```

## `qx`

`qx` is a short Rust seed; the tool itself is QC ([qc/qx/main.qc](qc/qx/main.qc)).

| Command | What it does |
| ------- | ------------ |
| `qx build [OUT [LANG...]]` | Refuse an unproved unit compiler before caching images or replacing the output. Run `qx check pure-laws` for outstanding obligations. |
| `qx build-dev [LANG...]` | Write an unverified diagnostic runtime to `target/quench-dev`. Omit languages for the full development build. |
| `qx check [WORD...]` | Run the checks, all QC programs in [qc/qx/check/](qc/qx/check) (`law`, `awfy`, ...) |
| `qx check pure-core` | Exercise self-application, P1–P3 and Typed Jones evidence on the QC and tagged interpreters. This focused check omits linked images. Use `qx check pure-laws` for the full suite. |
| `qx check projection-laws` | Check shared specialization inputs, function metadata and syntax escapes without building all language images |
| `qx check pure-laws` | Run the shared checks and test direct P1, P2 generation, P3 self-application and linked compiler evidence |
| `qx check random lua [COUNT] [SEED]` | Run random programs through the interpreter and P1, and shrink the first one that prints otherwise |
| `qx show c FILE` | Print the compiled program as C. What has no C form is named in a `// not C` line with the reason. `show c-direct` prints what `mix` itself makes (P1), `show c-generated` what the compiler written by the compiler generator makes (P3); `show c` is the compiler's own (P2) |
| `qx qc FILE [ARGS]` | Run a QC program |
| `qx kq-lua FILE` | Run Lua on the kernel |
| `qx kq-p1 FILE` | P1: specialize the Lua interpreter to a program |
| `qx parse LANG FILE` | Parse QC or Lua with the QC grammars |
| `qx show count [FILE]` | Count untyped places in every program, or in one. One unit is one operand of one operation in one function whose type is not proven; `qx show types FILE` lists them. `misfits` are stores and arguments outside their declared type. `live-functions` get and return values; when that number falls, a lower place count is not real |
| `qx show call-costs FILE` | Inspect the binding-time analysis of Lua before specialization. Each named entry shows its cached size, whole-call mark and parameter classes. See `whole-mark`, `kept-call?` and `ann-param` for the encoding. These are compiler estimates, not measured instruction counts. |
| `qx show reasons FILE` | Group the remaining operations by reason and list each one that lacks evidence. |
| `qx show jones-checked FILE` | Return the Jones cost tuple and the number of unexplained operations in the same residual. The QC and Lua Jones checks require zero unexplained operations for every fixture, including the empty program, before baseline subtraction. |
| `qx show jones-places FILE` | List the type checker findings for generated Lua functions counted by the second field of `qx show jones FILE`. P1 includes the runtime bindings from the language entry point. An unbound operand in a generated function fails the Jones measurement before baseline subtraction. |
| `qx check jones-proof` | Check the QC reference series once, then check Lua against it. Missing measurements, unexplained operations, residual syntax or untyped places fail the check. Structural costs are compared only for a fully verified series. |
| `qx check jones-lua` | Require zero residual syntax and zero untyped places in each fixture, including the empty program and paired QC reference. Separately report positive differences in syntax, untyped places, work and conditionals after subtracting both baselines. Use `qx check jones-speed` for executed instruction budgets. |
| `qx check residual-laws` | Run all residual checks with one mix image. For shorter runs use `ends-laws`, `parser-p1-laws`, `residual-p1-laws`, `typed-laws`, `step-laws` or `whole-laws` individually with `qx check`. |
| `qx prof CMD ARGS` | Instructions per QC function |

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
