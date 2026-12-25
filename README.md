<p align="center">
  <a href="https://quench.run">
    <img src="docs/assets/quench-logo.png" alt="quench." width="560">
  </a>
</p>

<h3 align="center">JavaScript, Lua and WebAssembly from one definition each, written in QuenchCode.</h3>

<p align="center">
  <a href="https://quench.run">Website</a> ·
  <a href="https://quench.run/benchmarks/">Benchmarks</a> ·
  <a href="LICENSE-MIT">MIT</a>
</p>

---

Quench runs JavaScript, Lua and WebAssembly from definitions written in **QuenchCode (QC)**, a small pure functional Lisp on a small kernel. Each language is an interpreter in QC. One offline partial evaluator, `mix`, turns those interpreters into compiled code for every language:

- **P1:** `mix(interpreter, program)` is the program compiled.
- **P2:** `mix(mix, interpreter)` is a compiler.
- **P3:** `mix(mix, mix)` is a compiler generator.

The projection equations and the absence of interpreter overhead are separate claims. `qx check pure-laws` still rejects P2 and P3 when interpreter syntax survives specialization. **Typed Jones optimality** also requires the generated code to eliminate dispatch, boxing and other work that its types and known inputs make unnecessary. The proofs below cover individual numeric kernels in QC, Lua and JS.

### What is proven

`qx check jones-proof` proves typed Jones optimality per program, the same way for every front end. It takes the residual `mix` just made and the program's typed twin in QC, and [Lean](https://lean-lang.org) proves the theorem `Jones` of [proof/Jones.lean](proof/Jones.lean) about the two: on **every** input the twin answers, the residual gives the same answer, at a cost no higher than the twin's plus a stated slack. Cost is the count of `qc/qx/work.qc` taken along the run. A residual with a kind test, an allocation or a runtime call in its kernel cannot even be stated there.

QX requires Lean to check both the cost and result theorem (`optimal`) and the initial argument relation (`starts`). An empty suite, a missing result or a single unproved case fails the check. For mutual recursion the certificate generator can follow inlined calls until it returns to the function being proved. The proof must account for that recursive call.

| Front end | Proven | Slack |
| --- | --- | --- |
| QC (`mix` of the self-interpreter `eval.qc`) | 16 of 16 | none: Jones's own criterion |
| Lua | 16 of 16 | none for calls; for loops 4 for each 16,384 of the twin's cost (the collector's safepoint every 4096 passes) |
| JavaScript | 16 of 16 | none |

The programs are those of `qc/qx/check/jones/` and `qc/qx/check/proof/`: calls with up to three arguments, mutual and nested recursion, helpers, and loops over one, two and three values, one inside the other included. There are two rules, the same for all front ends. In the first (`in_step`) the residual and the twin run in step; a call of the twin may be opened where the residual has it in place, and a loop may test before the pass or after it. The second (`counted`) is a counted loop with safepoints.

**The twin of a JavaScript program is read over doubles.** Doubles are the only numbers JavaScript has, so `n` in the source is a double, and the twin's `%add`, `%le` and `2` become `%fadd`, `%fle` and `2.0`. It is not a proof against the twin on 64-bit integers, which is another program: it gives other answers past 2^53. QC and Lua are compared with the twin as it is written.

What this does not say:

- It is a proof for each program checked, not for all programs of a language, since `mix` itself is not verified. A program with tables, objects or strings in its kernel is outside it, and other programs may keep kind tests.
- It is about the program specialized ahead of time (`qx show p1`), not about what `quench app.js` compiles while it runs.
- It is about the function that does the program's work. Startup, the call from outside (converting its arguments and result, and at most one call that only hands them on), `print`, the collector's own work and the machine code the printer makes are outside it.
- JavaScript gets there only in a script that cannot make or change code behind the compiler's back (no classes, `new`, object literals, `this`, `import()` or computed members, and no standard global but `console`, `Math` and `print`), and only for functions and loops on numbers alone ([js-number.qc](qc/kernel/js-number.qc)). Everything else runs as before.

Trusted are Lean, the semantics in `proof/Jones.lean`, and the extraction of QC terms in [proof/Cert.lean](proof/Cert.lean). This includes `read`, `term`, `doubles` and `foldedWord`. For an exact integer progression, the extractor follows the initialized slot to the argument of both call paths. Lean checks the literal against the original typed integer recurrence. This proof covers the arithmetic kernel only.

## 50 TypeScript apps against Bun and Node

[bench/ts/apps](bench/ts/apps) holds 50 small command-line programs of the kinds people write: a commit hook, a CSV report, a webhook signature check, a rate limiter, an i18n catalogue, a cron calculator. Each reads a small file from `bench/ts/data`, and all three runtimes must print the same. Every one of them passes `qx types`: no `any`, and each claim that a type cannot prove is tested as the program runs (`"use sound"`). The goal for each app, against the better of Bun and Node: at most 0.75 of the startup time, 0.25 of the memory and 0.5 of the time for the whole job.

| | Apps that meet the goal | Mean ratio | Worst app | Quench | Bun 1.4.5 | Node 22.24 |
| --- | --- | --- | --- | --- | --- | --- |
| Startup (`--help`) | 50 of 50 | 0.19 | 0.64 | 1.4 ms | 7.1 ms | 52.3 ms |
| Peak memory | 47 of 50 | 0.22 | 0.89 | 6.8 MB | 28.8 MB | 60.0 MB |
| Whole job | 47 of 50 | 0.23 | 0.61 | 1.8 ms | 7.5 ms | 52.7 ms |

47 of 50 apps meet all three. Three don't: `40-slugify`, `47-metrics` and `49-sse-stream`. They print values that the parser can't prove to be text, so they start Node's whole library (about 25 MB) to be able to print an object as Node does.

Compiled first with `quench aot`, the mean ratios are 0.10, 0.17 and 0.13, and the same three apps miss the memory goal; compiling is not counted.

These are medians of 15 runs on one 4-core Linux machine (25 December 2026, a `build-dev` binary), means over the apps; ratios are geometric means. `QUENCH=target/quench-dev python3 bench/ts/run.py [--aot] [-n RUNS]` repeats them.

**The lead is in short jobs.** On the same programs with larger inputs it shrinks and turns round (whole job, ms, median of 5):

| | Input | Quench | Bun | Node |
| --- | --- | --- | --- | --- |
| CSV report | 10x | 11.5 | 12.4 | 75.3 |
| | 100x | 72.4 | 31.1 | 80.8 |
| Access log | 10x | 4.9 | 11.4 | 72.6 |
| | 100x | 44.8 | 28.8 | 76.6 |
| Cache simulation | 10x | 7.7 | 11.2 | 72.6 |
| | 100x | 62.9 | 32.8 | 74.5 |
| Payment check | 10x | 13.2 | 10.9 | 73.3 |
| | 100x | 110.4 | 22.9 | 97.0 |

At 100 times the input Bun is 1.6 to 4.8 times faster than Quench, and Node is faster on the payment check.

### Compiled programs as C

`qx check c-alike` looks at the same goal from the other side, on generated programs instead of chosen ones: a Lua or JS program written like C has to compile to what a C compiler would be given. The sample covers whole-number and float arithmetic, `%` and `//` by constants and variables, bit operations, `for`, `while` and `do` loops, nested branches, functions, mutual recursion, module variables, booleans and printed text.

JS numbers are doubles, but a loop of whole numbers should not call `fmod`. Where the ranges prove that values stay whole, below 2^53 and never `-0`, `mix` computes them with integers ([qc/kernel/exact.qc](qc/kernel/exact.qc)). Eight programs in [qc/qx/check/c/whole](qc/qx/check/c/whole) (primes, digits, gcd, modular power) must compile to C without `fmod` or `floor`. A loop without such a bound, like Collatz, keeps doubles, and its `%` divides integers when both sides turn out whole.

It is a test of a sample, not a proof. Arrays, tables, objects and strings that a program computes are not in it: they have no C form yet. Neither are functions with more than 8 live numbers of one kind in a loop, boolean parameters of JS functions, and `math.floor` of any float in Lua.

## Two programs

- **`qx`** is the developer tool: QC goes through `mix` and QS, our own machine code printer, to the `quench` binary. No Cargo and no tests in that path.
- **`quench`** is the runtime that QX packages. It has two modes: the default and `--no-jit`. JavaScript and TypeScript run with Node's API and npm packages in both. Release builds currently fail because the linked compiler retains its interpreter annotation. Use `qx build-dev` for local testing.

## Rules

- **Less is more.** Of two designs that do one job, the one with fewer concepts and lines wins.
- **Rust is small.** It holds the seed, the VM core and QS, the machine code printer. QC never generates Rust.
- **Shared, not copied.** One `mix`, one analysis engine, one machine code printer (QS), one definition of objects, calls, closures, exceptions and coroutines for JS and Lua.
- **Facts at the edge.** A fact is proven where a value is written and trusted after that. A write that breaks it retires the code that relied on it. No checks while running.
- **No slow QC.** `qx` refuses any QC its analysis finds slow ([qc/kernel/LAWS.md](qc/kernel/LAWS.md)).
- **Size limits, shrink only.** About 24,000 lines: Rust 2,000, QC about 22,000 (of it the language-neutral core 3,500). Binary size, startup and memory limits are laws in [qc/qx/quench-limits.qc](qc/qx/quench-limits.qc).

## Status (22 December 2026)

Work order: correctness first (test262 for JS, the Lua 5.4 test suite for Lua), then tuning the interpreter and P1 to P3, then the benchmarks (AWFY, JetStream) on startup, memory and speed.

| | Today |
| --- | --- |
| Lua | In the `quench` binary. 86 of 86 files of `tests/lua` pass |
| JavaScript | Parsed by a QC grammar. In the `quench` binary. 54,111 of 54,111 files of test262 pass |
| WebAssembly | In the `quench` binary and as `WebAssembly` in JS: `.wasm`, `.wat` and `.wast` files, WASM 3 with SIMD, garbage collection, exceptions, tail calls and 64-bit memories. The WebAssembly test suite (`tests/wast`) passes, with the JIT and with `--no-jit`; `tests/wasm` gives Node's results, interpreted and specialized. WASI preview 1 runs from the command line (`--dir=HOST::GUEST` gives a program a folder, `--env=NAME=VALUE` a variable) and as `node:wasi`: on Linux all 72 programs of the WASI test suite (`tests/wasi.sh`) pass, with the JIT and with `--no-jit`. A program sees only the folders it was given; the kernel holds every path inside them (`openat2`, Linux 5.6). On macOS a program can write to its output and read the clock, nothing more |
| Node.js | In `quench` itself. Node v22.24.0's own `lib/*.js` (`tests/node`), unchanged, on the bindings in [`node/`](node): about 4,000 lines. TypeScript files are read by the engine itself, by their name: enums, namespaces, parameter properties, `.tsx`, imports without an ending and tsconfig's `paths` work without an option, and native addons built for Node-API load. TLS, certificates and all of `node:crypto` are the system's OpenSSL 3, loaded when first used. `node:zlib` is the system's zlib, Brotli and zstd, and `node:http2` its nghttp2, in the same way. No addons built against V8 or libuv, TLS pre-shared keys or renegotiation asked by the client. A `Worker` is a process: a `SharedArrayBuffer` is brought up to date at each `Atomics` call |
| `quench` (Lua) | 10.3 MB as `qx build` writes it (5.2 MB stripped) (commit 06511c8b83); 0.19M instructions and 2.9 MB peak memory to start an empty script (commit 370e9d483a) |
| Speed | Lua on 13 AWFY programs, JIT on: 0.37 to 1.70 times the CPU time of `lua5.4`, geometric mean 0.83; best storage, queens and list, worst deltablue, cd and json. CPU of the program itself: the compiler beside it is not counted (best of 3 runs, commit ab2a49cad0) |
| Code | Rust 2,560 lines, QC 44,888 lines, both shrinking to the limits |

## TypeScript

`quench app.ts` runs with no build step. A `.ts` file that imports or exports is a module, as is every `.mts` file; any other `.ts` file is a script. Running a file does not check its types: `qx types app.ts` does, and refuses what it cannot prove. A file whose first statement is `"use sound"` may also claim what no type proves, and each claim is tested as the program runs: `x!`, `(record[name]!)`, a write inside a list or a record such as `items[i]! = v`, `JSON.parse(text) as T`, and `x as T` where `T` is a plain type such as `"low" | "high" | number`. A claim that does not hold throws a TypeError. `T` may be made of plain types, arrays, tuples, records, unions, `keyof`, enums, and object types and interfaces declared in that file, or be `Error`; another class, a function or a generic type cannot be tested, so the checker refuses that cast. Node and `tsc` read the same file and ignore the word.

A brand, such as `type Id = string & { readonly [tag]: "Id" }`, exists only in types: `text as Id` is allowed wherever `text` is proven to be a string, nothing else becomes an `Id` by accident, and the brand itself cannot be read. A method that uses `this` cannot be taken off its object, but the functions of `Math`, `JSON`, `console`, `Date`, `Number`, `String`, `Object` and `Array` can. A method that returns `this` gives the type it was called on, so it may only return its own object. `const k = Symbol()` at the top of a file is a field name of its own. `yield` may give `undefined`, because a loop sends nothing. An object type with a field of type `never` has no values, so a `Result<never, E>` fits any `Result<T, E>`. A rest parameter must hold an array, and a type with a setter takes only objects that have one. The library states the web's own objects (`fetch`, `Request`, `Response`, `Headers`, `AbortController`) and the everyday parts of `fs`, `fs/promises`, `http`, `crypto`, `events`, `os`, `url`, `util`, `assert` and `timers/promises`; other modules need a declaration file.

`number` makes a program faster and never changes its answers. A variable that the types show to hold a float stays a raw float, so arithmetic skips the whole-number test that JS needs after each step. A value that breaks its annotation takes the JS path ([tests/ts-types.ts](tests/ts-types.ts)).

| Program | JS ms | TS ms | Gain | CPU gain |
| --- | --- | --- | --- | --- |
| mandelbrot | 291 | 213 | 1.37 | 1.40 |
| spring | 427 | 316 | 1.35 | 1.53 |
| spectral | 398 | 324 | 1.23 | 1.22 |
| rays | 685 | 611 | 1.12 | 1.18 |
| nbody | 752 | 709 | 1.06 | 1.09 |
| matmul | 529 | 516 | 1.03 | 1.03 |
| sieve | 644 | 658 | 0.98 | 1.00 |
| geometric mean | | | 1.15 | 1.20 |

Medians of 15 runs on 4 shared cores: `python3 bench/ts_gain.py --runs 15`. sieve has no floats, so types change nothing there. With `--no-jit` a typed program runs exactly as its JS twin.

## Build

```sh
git clone https://github.com/butaji/quench
cd quench
cargo build --release   # the Rust seed, once
git submodule update --init tests/node        # Node's sources, for its lib/ and headers
target/release/qx build-dev                       # writes target/quench-dev
target/quench-dev app.lua
target/quench-dev app.js                         # or app.ts, app.mts, a tool from node_modules/.bin: Node's API and npm packages
target/quench-dev app.wasm sum 1 2               # an exported function and its arguments; without a name, main
target/quench-dev --dir=data::/ --env=LANG app.wasm in.txt   # a WASI program (it exports _start): its folders, variables and arguments
target/quench-dev aot app.lua app                 # one standalone binary; needs only quench, not this repository
target/quench-dev aot app.ts app                  # .js, .mjs, .ts, .mts; the modules it imports are linked into the one program
target/quench-dev aot app.js app                  # the specializer on the closed program, then the same QS printer; a program that asks for more of Node than fs, http and env gets the whole Node API
target/quench-dev --no-jit app.lua                # the second mode: no machine code is made while the program runs
```

## `qx`

`qx` is a short Rust seed; the tool itself is QC ([qc/qx/main.qc](qc/qx/main.qc)).

| Command | What it does |
| ------- | ------------ |
| `qx build [OUT [LANG...]]` | Refuse an unproved unit compiler before caching images or replacing the output. Run `qx check pure-laws` for outstanding obligations. |
| `qx build-dev [LANG...]` | Write an unverified diagnostic runtime to `target/quench-dev`. Omit languages for the full development build. With `js` it needs glibc on Linux x86-64, and OpenSSL 3 for `crypto` and `tls`. |
| `qx check [WORD...]` | Run the checks, all QC programs in [qc/qx/check/](qc/qx/check) (`law`, `lua-suite`, `test262`, ...) |
| `qx check pure-core` | Exercise self-application, P1–P3 and Typed Jones evidence on the QC and tagged interpreters. This focused check omits linked images. Use `qx check pure-laws` for the full suite. |
| `qx check projection-laws` | Check shared specialization inputs, function metadata and syntax escapes without building all language images |
| `qx check pure-laws` | Run the shared checks and test direct P1, P2 generation, P3 self-application and linked compiler evidence |
| `qx check random lua\|js [COUNT] [SEED]` | Run random programs through the interpreter and P1, and shrink the first one that prints otherwise |
| `qx show c FILE` | Print the compiled program as C. What has no C form is named in a `// not C` line with the reason. `show c-direct` prints what `mix` itself makes (P1), `show c-generated` what the compiler written by the compiler generator makes (P3); `show c` is the compiler's own (P2) |
| `qx check c-alike` | Write 100 Lua and 100 JS programs in the style of C, each with its C twin ([sample.qc](qc/qx/check/c/sample.qc)). Each must print as C with no call into the interpreter, give the twin's answer, and do no more counted work than the twin plus 16, 8 for each loop started and 1 for each 1,024 passes. Doing less is fine. 20 of each must be the same C from P1, P2 and P3 |
| `qx check c-seeds lua\|js [COUNT] [SEED]`, `c-layers` | The same for other programs of the sample. The texts are left in `target/qx-c/` |
| `qx check c-parts [lua\|js] [NAME...] [watch]` | 41 single primitives (a loop, a remainder, a branch in a loop, a call, ...) against a hand-written C function each, with no slack: the printed C must not do, and not execute, more than it. One NAME also prints the program, its twin and the C. `watch` runs again at every change of the sources |
| `qx qc FILE [ARGS]` | Run a QC program |
| `qx kq-lua FILE` / `qx kq-js FILE` | Run Lua or JavaScript on the kernel |
| `qx kq-p1 FILE` | P1: specialize the Lua interpreter to a program |
| `qx parse LANG FILE` | Parse QC, Lua or JavaScript with the QC grammars |
| `qx show count [FILE]` | Count untyped places in every program, or in one. One unit is one operand of one operation in one function whose type is not proven; `qx show types FILE` lists them. `misfits` are stores and arguments outside their declared type. `live-functions` get and return values; when that number falls, a lower place count is not real |
| `qx show call-costs FILE` | Inspect the binding-time analysis of JS or Lua before specialization. Each named entry shows its cached size, whole-call mark and parameter classes. See `whole-mark`, `kept-call?` and `ann-param` for the encoding. These are compiler estimates, not measured instruction counts. |
| `qx show reasons FILE` | Group the remaining operations by reason and list each one that lacks evidence. |
| `qx show jones-checked FILE` | Return the Jones cost tuple and the number of unexplained operations in the same residual. The QC, Lua and JS Jones checks require zero unexplained operations for every fixture, including the empty program, before baseline subtraction. |
| `qx show jones-places FILE` | List the type checker findings for generated JS or Lua functions counted by the second field of `qx show jones FILE`. P1 includes the runtime bindings from the language entry point. An unbound operand in a generated function fails the Jones measurement before baseline subtraction. |
| `qx check jones-lua` / `qx check jones-js` | Require zero residual syntax and zero untyped places in each fixture, including the empty program and paired QC reference. Separately report positive differences in syntax, untyped places, work and conditionals after subtracting both baselines. Use `qx check jones-speed` for executed instruction budgets. |
| `qx check jones-proof` | Prove typed Jones optimality of each fixture in QC, Lua and JS, or say what the residual keeps. Needs the `lean` of `proof/lean-toolchain` on `PATH`, so it is not part of the push check. The certificates stay in `target/jones-proof/`. |
| `qx check residual-laws` | Run all residual checks with one mix image. For shorter runs use `ends-laws`, `parser-p1-laws`, `residual-p1-laws`, `typed-laws`, `step-laws` or `whole-laws` individually with `qx check`. |
| `qx prof CMD ARGS` | Instructions per QC function |

## Layout

| Path | What it is |
| ---- | ---------- |
| [`qc/kernel/`](qc/kernel) | The QC kernel: expander, `mix` (`bta.qc`, `spec.qc`, `clean.qc`), analysis (`facts.qc`, `slow.qc`), printer (`qs.qc`), heap, the core every language shares (`lang.qc`, `frame.qc`, `bytes.qc`), JS and Lua objects (`objects.qc`), the languages, grammars in `syntax/` |
| [`qc/qx/`](qc/qx) | `qx` in QC: driver, build, checks, limits |
| [`proof/`](proof) | The Lean theory of typed Jones optimality and the certificate writer |
| [`node/`](node) | What Node's C++ gives to its JavaScript, in plain JS over one system call: files, sockets, processes, parsers, codecs, hashes. `facts.mjs` reads every number, name and option from Node's sources and the system's headers |
| [`src/`](src) | Rust: the seeds, the kernel (reader, bytecode VM, memory, system calls), QS (machine code) |
| [`tests/`](tests) | The Lua suite, test262 and Node's sources |
| [`bench/`](bench) | AWFY in Lua (`bench/awfy/bundle` writes the programs to `target/awfy` from the are-we-fast-yet submodule and `scale.patch`), primitives, the JetStream harness, TypeScript against its erased JS |
| [`blog/`](blog), [`docs/`](docs) | quench.run. A post is one file in `blog/posts`; `target/node blog/post.mjs` writes the whole site to `target/site`, `... post.mjs publish` puts it on `v2-merged`, where it is served from |

## Contributing

Run a program, and if it breaks or is slow, [open an issue](https://github.com/butaji/quench/issues) with it. A small failing program is the most useful thing you can send.

---

<p align="center"><sub>MIT licensed · <a href="https://quench.run">quench.run</a></sub></p>
