# Quench, the minimal version

QX builds one `target/quench` per platform. It contains the Lua and JavaScript
frontends, including the ECMAScript interpreter imported from a pinned
`v2-experimental` revision. The optimizing Lua and JavaScript paths share
QC (QuenchCode) rows and the partial evaluator `mix`.

## Build and run

QX is the universal QC compiler. The default Quench build includes only the printer and runtime for its host.
On Apple Silicon, QX builds [the macOS entry](qc/quench/mac.qc) with ARM64 and Mach-O.
On x86-64 Linux it builds [the Linux entry](qc/quench/linux.qc) with x86-64 and ELF.
Pass `--target <platform>` (`mac-arm64`, `linux-x86-64`, `linux-arm64`, or `mac-x86-64`) to cross-build
`quench`, `qx`, or any QC entry (for example `target/qx --target linux-x86-64 quench OUT`).
Missing host-native `qx-<platform>` cross-compilers are built beside `qx` on first use.

The build needs Rust and Cargo, Python 3.10+, Git, patch, tar and GNU coreutils.
The [frontend importer](tools/qc-import/README.md) reads a pinned Git commit
locally. Fetch `origin v2-experimental` if that commit is missing. Build with
`sh tests/run.sh build`, or split a cold build into these restartable stages.

```sh
sh tests/run.sh compiler   # bootstrap target/qx
sh tests/run.sh prepare    # expand the pinned frontend into target/js/full.qc
sh tests/run.sh build      # compile target/quench
target/quench --help
```

Run `prepare` before invoking QX directly to build Quench for a different target.
QX is also the entry point for QC source files. For example, from the repository
root, `target/qx ../tests/seed.qc target/qc-test` compiles the QC test and
`target/qc-test` runs it. QC input paths are relative to `qc/`.

For a quick edit and test cycle, run one no-JIT check from the repository root.
The first run builds what it needs. Later runs reuse up-to-date executables.

```sh
sh tests/run.sh quick                     # Lua regression tests
sh tests/run.sh quick bounce              # short verified AWFY run
sh tests/run.sh quick bounce 1500         # full Bounce workload
sh tests/run.sh quick path/to/file.lua 42 # pass arguments to a Lua file
```

Run `sh tests/run.sh` on Apple Silicon macOS or x86-64 Linux. It builds the Rust seed, bootstraps
`target/qx`, checks that the third build matches the first, and runs the QC and AWFY tests.
On macOS the script uses Apple's `codesign` for ad hoc signing. Sign new QC
executables from `target/qx` with `codesign -s - OUT` before launching them.

The suite uses short workloads and writes standalone programs to `target/aot`.
Run a full workload in each mode with the counts in `bench/awfy/programs.txt`.

```sh
target/quench --no-jit target/awfy/cd.lua 1 250 1
target/quench target/awfy/cd.lua 1 250 1
target/quench aot target/awfy/cd.lua target/aot/cd
target/aot/cd 1 250 1
```

`--no-jit` interprets Lua rows. The default mode scores entries and loop rounds.
Once a function is hot, the JIT samples its arguments and captured values.
Only arguments live on entry can require a parameter guard. A miss runs
the interpreter. After enough misses the compiler widens the failing
assumptions and replaces the native entry. AOT compiles all functions
in the source file and includes the QC runtime in the executable. Code supplied
later through `load` or `require` is compiled when loaded. On macOS the AOT
command signs its output automatically. For a Lua source file, `target/qx FILE.lua OUT`
runs the adjacent `quench aot FILE.lua OUT`.

## LLVM IR output

On Linux x86-64, build an LLVM-enabled Quench with the current QX. Run the
following from the repository root after `sh tests/run.sh quick`. Clang 19
can compile the standalone textual LLVM module directly.

```sh
target/qx --with-llvm quench/linux.qc target/quench-llvm
target/quench-llvm aot-llvm tests/cells.lua target/cells.ll
clang-19 -O2 target/cells.ll -lm -o target/cells-llvm
target/cells-llvm
LLVM_QUENCH=target/quench-llvm sh tests/llvm.sh
```

QX stores the LLVM definitions of closed QC functions in a separate read-only
segment of this compiler. The default build omits that segment. The
[LLVM printer](qc/print/llvm.qc) consumes the same specialized results as the
native printer. The module includes the reachable runtime functions and the
initial program data. It uses glibc for nonlocal jumps, libm for math,
the Linux x86-64 system call ABI and Quench's fixed address layout.
Changing the LLVM target triple alone cannot cross-compile it.

For quick checks, compile with `-O0`. Pass test names after `tests/llvm.sh`
to run a subset, for example `sh tests/llvm.sh llvm cells threads`. Set
`CLANG` to the compiler path if `clang-19` is outside your PATH.

### Compare generated Lua programs

From a clean checkout on Linux x86-64, use Rust with Cargo (edition 2024),
Python 3.10+, `cc`, Clang 19 and an independent PUC Lua 5.4 interpreter.
The wrapper builds both Quench drivers. Peak RSS measurements require
Linux `/proc` and permission to trace a child process with `ptrace`.

```sh
sh tools/install-lua-oracles.sh lua55
sh tools/install-lua-oracles.sh luajit
bench/against --matrix --seed 0 --trials 9 --jobs 3 --lua lua5.4 --clang clang-19
```

The matrix generates one app per size and complexity pair, from XS through
XXXL on each axis. Omit `--seed 0` for a random starting seed. Add
`--continuous` to keep running new groups of 49. For a quick correctness
check of one cell, run
`bench/against --generator portable --seed 0 --count 1 --lua lua5.4 --verify-only`.

Both `--matrix` and `--instant` default to `--generator portable`. All six
engines run the same Lua source and must match PUC Lua 5.4 output.
Quench compares `--no-jit` with PUC Lua 5.5, default with JIT-enabled
LuaJIT, and native AOT with Clang on Quench LLVM IR. Clang optimizes
the complete module with `-O3 -march=native`. Use `--generator v2`
to replay the full Lua 5.4 grammar against LLVM alone.
Open the printed directory under `target/against/apps-0.*/` for
`matrix.md`, `matrix.json` and per-seed replays. Reports distinguish
outright wins from confirmed **1.1× wins**. Quench needs at least 1.1×
each reference engine’s throughput and at most 1/1.1 of its startup time and peak RSS.
A separate interleaved trial checks the mode order on each metric. Default
must beat no-JIT and AOT must beat default on startup, throughput and peak
RSS. Ties fail this strict order. The median and at least 80% of five or
more pairs must meet each of the nine external and six internal targets.
A timed matrix exits 0 when every case meets all targets, 3 for missed
or uncertain targets and 1 for a failed job. See the
[benchmark guide](benches/README.md#seeded-lua-against-the-llvm-printer)
for retries, profiling and the optional `--improve` rule search.

For a live stream that starts the next application as soon as a worker is
free, use `bench/against --instant --lua lua5.4`. It defaults to three
workers and continues until interrupted; add `--seed N --count N` for a
bounded session. A confirmed target miss can launch an
isolated search of up to two compiler settings while other workers continue.
Only a verified 1.1× win on every metric in every comparison can become the driver pair
for later seeds in that session. Trial builds and patches stay under `instant-fixes/`; the QC
sources in the workspace are not changed. `events.jsonl` records stages and
times, and `resume.json` lets `bench/against --resume PATH` continue pending
or deferred seeds in a new output directory.

### Resource settings and workload influences

Version 2 combines three independently sampled workloads in each app.

| Inspiration | Work done by the generated app |
| --- | --- |
| JetStream | Decode runs or parse numeric fields from a wire record and serialize a summary during startup |
| Are We Fast Yet (AWFY) | Traverse sparse graph links, update constraints or integrate a particle step |
| V8 v7 | Dispatch tasks through rotating slots, score-dependent slots or promotion to the first slot |

These are original Lua workloads inspired by the suites. Their timings
apply to the generated files. The letters in `--pressure HLL` select high
launch work, low heap demand and low CPU work, in that order. The
generator varies wire records, graph and ticket storage, and inner-loop
ticks separately. Measured startup, RSS and speed can still interact.
Use a fixed `--rounds` count for comparisons across pressure settings.

Seeds 0–391 exercise all 49 size and complexity pairs at all eight
pressure settings. Across that corpus the 18 workload combinations
appear in 136 of the 144 possible combinations with pressure. The
[pressure tests](tests/test_lua_pressure.py) also inspect seeds
394, 485, 491, 493, 507, 625, 777 and 958, the first subsequent
examples of the remaining eight combinations. Run
`python3 tests/test_lua_pressure.py` to verify the emitted operations
and the independence of the generator settings.

### Inspect generated Lua 5.4 syntax

Generate all 49 v2 apps and check them with PUC Lua before timing. Pick a
fresh output directory for each run.

```sh
python3 bench/lua_grammar.py --seed 0 --lua lua5.4 --out target/corpus
```

The command runs every file at launch (`0`), after setup (`-1`) and for
one trip (`1`). A separate parser reads the emitted files. The report in
`target/corpus/grammar.json` records source hashes, reference answers,
witness seeds for every target and any gaps. It exits nonzero if any
target lacks a witness. Change the seed to vary the corpus. Add
`--matrices 8` for all 392 size, complexity and pressure combinations.

The [syntax ledger](bench/lua_grammar.py) covers all 25 productions in
[Lua 5.4 §9](https://www.lua.org/manual/5.4/manual.html#9). Its **113
syntax targets** include the 15 statement forms, 11 expression forms,
21 binary operators, 4 unary operators and 62 other production and
optional-form checks. It counts optional elements with and without their
contents, singleton and longer lists, and the `const` and `close`
attributes separately. The **17 lexical targets** cover identifiers,
decimal and hexadecimal numbers including fractions and exponents,
three string forms, five escape classes and two comment forms.
These counts describe syntax present across the corpus. They cannot
establish runtime branch coverage, every combination of constructs,
every spelling of a literal or exhaustive language conformance.

## JavaScript

Quench chooses the frontend before running any guest code. Ordinary `.js`
and `.cjs` files use the optimizing JavaScript subset. Use `--js` for the
broader ECMAScript interpreter. A `.mjs` file or `--module` requests module
evaluation. A preload runs in the same realm as the next script or module,
with independent parsing and strictness. All three options use the interpreter.
`scriptArgs[0]` names the entry file. Trailing arguments remain guest data.

```sh
echo 'print([1, 2, 3].map(n => n * n).join(","))' > target/squares.js
target/quench --js target/squares.js
target/quench --preload tests/preload.js tests/preloaded.js
echo 'export const value = 42; print(value)' > target/example.mjs
target/quench target/example.mjs
```

For the experimental [CommonJS host](tools/qc-import/README.md#commonjs-and-node-api-facts),
run `target/quench --node FILE ARGS..`. The same executable loads modules,
reads local files under the working directory and exposes the process
environment. Use trusted scripts. Only a subset of Node APIs is available.

The interpreter uses a bounded arena without garbage collection. Each input
is limited to 4 MiB. Module entry paths must be relative to the working directory.
See [host limits and optional Intl data](tools/qc-import/README.md).
AOT uses the optimizing subset, including for a file named `.mjs`. It does
not compile the interpreter's module graph.

The [Test262 runner](tests/test262.py) defaults to `--js` for all variants, including
raw and parse-negative tests. It requires PyYAML and the pinned submodule.

```sh
git submodule update --init tests/test262
python3 tests/test262.py --modules --typed-errors --agents language/literals/numeric
```

For a migration diagnostic run `python3 tests/test262.py --native language/expressions/template-literal`.
This uses ordinary `.js` dispatch and counts unsupported variants as non-passes.
The strict variant directive precedes the inline harness and source in one script.
This can affect harness strictness, source directives and hoisting. Raw scripts
and parse negatives omit the harness. Parse negatives use the same parser via
`aot` without executing the image. Native async scripts run the pinned
`doneprintHandle.js` with a private print binding. They need exactly one
successful `$DONE` and a clean exit after the job queue drains. Raw async
scripts, modules, dynamic imports, agent settings and typed runtime negatives
remain unsupported in this diagnostic. Keep counts separate from conformance runs.

### Optimizing subset

The optimizing Lua and JavaScript frontends use the same expression parser, register and scope management, closures, object storage,
collector, interpreter, specialization and code generation. [Lua](qc/lua/grammar.qc) and [JS](qc/js/grammar.qc) and [regular expressions](qc/js/pattern.qc)
are each one grammar written as data: words with their strength, and a rule for each part of a program. One small
[reader](qc/grammar/read.qc) says what a rule does, and mix makes each parser from the two. The JS side has the
tokens, operations and small library needed for the [examples](tests/basic.js).
The same rules also print: [`target/say`](qc/quench/say.qc), built by the tests, says a Lua or JS file again in either language, as far as its
[phrases](qc/grammar/phrases.qc) go. `target/say file.js lua` prints it, and what it has no phrase for is refused.
Both languages [run each operation on sample values](qc/grammar/same.qc): an operation is printed as the one that gives the same for all kinds
of values that it can get there, and where none does, the program is refused. Whole numbers are taken to stay below 2^53.

```sh
target/quench --no-jit tests/basic.js
target/quench tests/basic.js
target/quench aot tests/args.js target/args-js
target/args-js one two
```

The subset covers numeric and string expressions, 32-bit bitwise operations, simple declarations,
functions, closures, [constructors and prototype methods](tests/construct.js), dense array literals with `push`,
[throw and try/catch](tests/try.js), assignment expressions, conditionals, while, do/while and counted
for loops with an increment or decrement. It includes `console.log`, selected `Math` functions and
`scriptArgs`. The argument at index zero names the script or executable.

This is experimental. Jumps across protected scopes are unsupported. Constructors currently require
a simple or dotted name and parentheses.
Array length is set at construction and updated by `push`. Top-level functions that capture only globals are available before their declarations.
Nested declarations and functions that capture local bindings still depend on declaration order.
Scoping, coercion, missing values, numeric precision and
method calls can differ from ECMAScript. Some unsupported programs can produce incorrect results.

### Per-workload performance goals

Compare each mode with each reference independently. Require identical verified work,
median elapsed time at most 50% of the reference and median startup at most 75%.
Measure peak RSS in a fresh process for each run. Exclude AOT compilation from runtime.

| Suite | Mode | References | Maximum peak RSS ratio |
|---|---|---|---:|
| Lua/AWFY | No JIT | Lua 5.5.1 and LuaJIT with JIT off | 0.75 |
| Lua/AWFY | Default | Lua 5.5.1, LuaJIT with JIT on | 0.75 |
| Lua/AWFY | AOT | C++ `-O3` | 0.75 |
| JS/V8 v7 | No JIT | QuickJS 2026-06-04, Node v26.15.1 with `--jitless`, and Bun 1.5.0 with JIT off | 0.25 |
| JS/V8 v7 | Default | Node v26.15.1 and Bun 1.5.0 with JIT on | 0.25 |
| JS/V8 v7 | AOT | C, C++, and Bun 1.5.0 AOT | 0.75 |

For Bun, disable JIT with `BUN_JSC_useJIT=0` and build machine-code AOT with `bun build --compile --aot`. Keep its standalone executable separate from raw C or C++ output because the package includes the Bun runtime. Report runtime and image size as different artifact types. Current Linux JavaScript results are in [`benches/js/linux.md`](benches/js/linux.md).

For a compatibility check, run `python3 bench/v8v7.py DIR` with Node on
PATH and the original V8 v7 files in DIR. Run one workload per job, for example
`python3 bench/v8v7.py DIR navier-stokes`. Each workload runs setup, one iteration and teardown per case.
The command compares output with Node and exits nonzero on any failure.
Use `python3 bench/v8v7.py --measure-aot DIR crypto` for startup and full-run
medians from the same executable, peak RSS and image size. It reports build time
and first launch separately. A comparison against C requires `--reference aot COMMAND`.
See [results and limitations](bench/RESULTS.md) for coverage and Lua timings.

## Lua 5.4

By default, `sh tests/suite.sh FOLDER` runs the upstream Lua 5.4.9
suite in three modes, including the aggregate `all.lua` run. It runs
three jobs at a time and adapts `main.lua` for CLI timing and unavailable
C libraries. The [runner](tests/suite.sh) lists those adaptations.
Modules requiring the internal PUC test library can return early.

For explicit coverage reporting, use the [official Lua 5.4.6 tests](https://www.lua.org/tests/) from the
repository root. These commands assume Linux with GNU `timeout`, `xargs`
and the Rust toolchain described above.

```sh
sh tests/run.sh quick
curl -fsSL https://www.lua.org/tests/lua-5.4.6-tests.tar.gz -o target/lua-tests.tar.gz
echo '63ed5f5bcfd15dfd2f72e04c2f8c10585bb8de9e558df62b335cb9e5c1a4ef34  target/lua-tests.tar.gz' | sha256sum -c -
tar -xzf target/lua-tests.tar.gz -C target
suite=target/lua-5.4.6-tests
SUITE_PROFILE=portable sh tests/suite.sh "$suite"
SUITE_PROFILE=full sh tests/suite.sh "$suite"
```

Full mode exits nonzero if coverage is incomplete. Parts of the suite
require PUC Lua’s internal `T` extension and the shared libraries built
from `libs/`. The runner identifies missing coverage in its output.

| Profile | Default selection | Flags |
| --- | --- | --- |
| `portable` | 28 files, 84 jobs | `_port`, `_soft`, `_nomsg` |
| `host` | Same 28 files | `_soft`, `_nomsg` |
| `full` | Adds `api` and `main`, 90 jobs | None |

Each file runs independently in no-JIT, default and AOT modes. The
selection includes `bwcoercion`, a helper loaded by `bitwise`. Five jobs
run at once by default. Each has a 55-second limit including AOT
compilation. Use `SUITE_JOBS` to limit concurrency, `SUITE_MODE` to
select a mode and filenames without `.lua` to select modules.

```sh
SUITE_PROFILE=portable SUITE_JOBS=1 SUITE_MODE=no-jit sh tests/suite.sh "$suite" calls math
SUITE_PROFILE=full SUITE_MODE=aot sh tests/suite.sh "$suite" big
SUITE_PROFILE=full SUITE_MODE=default sh tests/suite.sh "$suite" all
```

`ok` indicates success under the chosen flags. The runner reports known
early returns as `skip` and omissions as `partial`, naming whether profile
flags, the missing `T` C test extension or host support caused them. For
example, `_soft` skips `big` entirely and returns from `verybig` before its
large-program checks. Only `full` treats reported skips and partials as
failures. All profiles fail on missing files, errors and timeouts (124).

Names and lines of a program are known only if it names `debug`; what an operand at fault is called is worked out when it happens.

`load`, `loadfile` and `quench FILE` also take what `luac` or `string.dump` of the original Lua 5.4 have written (64 bits): its instructions become the same rows
as a text ([qc/lua/chunk.qc](qc/lua/chunk.qc)). `string.dump` itself gives the text and which of its functions is meant.


## Self-improvement

```sh
python3 benches/improve.py --seconds 900            # again and again: patches that are worth it, in target/improve/proposals
python3 benches/improve.py --seconds 900 --keep     # puts the best into qc, and goes on from there
python3 benches/improve.py --seconds 900 --part 2/8       # one of 8 machines; then, with all their proposals in FOLDER: --keep --from FOLDER
python3 benches/improve.py --judge 'number qc/qx/blocks.qc MOST-ROUND-ROWS 1024'      # only says what it thinks of a change
python3 benches/limit.py                            # what of the work is needless, and which facts are missing for it (needs capstone)
```

It needs no benchmark: the programs that judge a change are made from the definition of Lua ([benches/probes.py](benches/probes.py)), and the interpreter says what
they have to print. Changes are lines of IDENTITIES that `kit/find.qc` finds in what is left of the interpreter, and the limits of mix. Run `sh tests/run.sh` on what
was kept before you commit it: the goals guard it, they don't steer it.

## One definition for each decision

Write the operation once in QC. Expose its inputs and the writes that can change them.
QX specializes the parts fixed by the system and host. When user facts become available,
`mix` can resolve more of the same definition. Keep the general operation wherever the
proof ends. Check the residual rows or data as well as the result.

QC string literals are immutable. The seed and QX share equal decoded byte strings within a program.
Use `room` for writable storage.

For example, [the collector](qc/rt/heap.qc) scans the used prefix of the root table.
[Specialization](qc/lua/facts.qc) extends it when a shared object needs a root.
The [saved state](qc/lua/compiler.qc) carries that extent in its ordinary object header.
[Startup](qc/lua/lib.qc) restores the same bound. Capacity limits sharing and never
determines how many words to copy or trace.

## Specialization checks

[tests/jones.qc](tests/jones.qc) exercises generation independently of the bootstrap.
It specializes `mix` against itself, executes the resulting generator, runs the
compiler it produces, and compares residual rows, constants and register facts
with direct specialization. It also checks that the generator reproduces itself.

The tests specialize the QC interpreter on small programs including a parsed Lua
identity function. Another Lua test binds an argument to the range of tagged
integers. All such arguments are true in Lua, so the residual of
`if x then return x else return 123 end` must match a direct return of `x`.
The test compares both bodies and executes the emitted code.

Both JIT and AOT use [the same projection](qc/lua/project.qc). They bind
the function directly to `execute`, the entry used by `--no-jit`. The Jones
suite also generates a compiler through self-application and compares
its output with direct binding. [The design notes](VISION.md) describe
what each projection can save and how to measure it.

The Jones test also [budgets compiler work and emitted code](bench/budgets.py).
Run `sh tests/run.sh` for Lua/AWFY. Inspect `target/sieve.cost` or the
corresponding file for each workload. After that build, run
`python3 bench/v8v7.py --budgets DIR navier-stokes` for JavaScript.
The six supported workloads have baselines. Each test checks the peak
per function and total across both settings of UNHURRIED. A rise above
125% of a measured baseline fails the test and identifies the largest
body by its zero-based position in parser order. Investigate the input
facts and residual before accepting a new baseline.

Row visits count work done by mix. ARM64 instruction counts use the
printer's text length divided by four, including cold code and excluding
the literal pool. On x86-64 the report gives text bytes and enforces
the row budget only, pending native calibration. These are static counts
for projections of individual functions. Whole-program analysis can
change both the facts and the number of versions. The budgets impose no
limit on ordinary compilation.

For whole builds, run a native compiler directly with `--costs FILE` as
the first option. Use a separate output path. The compiler truncates it.

```sh
target/quench --costs target/sample.trace aot target/awfy/sieve.lua target/sample
python3 bench/budgets.py --report target/sample.trace
```

The suite writes `target/system.cost` for QX building itself and both
Quench compilers. Each workload report includes AOT and default costs.
Lua also checks that the interpreter emits no compilation events.
`--costs` on the Python checker uses the trace filename stem to look up
[measurements](bench/costs.txt). Each line has the workload, phase, event
count, two totals and three peaks. Initial mix, opening and binding measure
visits and residual rows, with a third peak for registers. Print and reach
measure text and full block bytes, with a third peak for relocations.
For fact walks the totals are visits overall and visits to the busiest
function across walks. Peaks cover visits, facts and reader subscriptions.
The AOT layout record identifies the scanner and the selected blocks
from [blocks.qc](qc/qx/blocks.qc). It includes the number of compact
layouts and candidate method names. The scan line budgets just the
scanner's text bytes from reach. These bytes are already in the reach
total. For programs with compact layouts, the compact line budgets the
layout count, then totals and peaks for bytes reserved, cleared and
scanned. Each layout contributes once. The peak IDs name layouts.
Only reserved bytes include the header. These static costs exclude
execution frequencies and copying. The convergence line counts visits after the first walk of each
source function, including restarts.
IDs identify compiler slots within a run. Temporary slots can be reused.

The native limits allow 25% growth on macOS ARM64. Other hosts check
the phase set and report sizes pending calibration. These checks catch
growth after a run. They count compiler work and static output, without
counting instructions retired by the processor. Traced timings include
the cost of writing the records.

Static instruction addresses let `mix`
unfold dispatch, and constant frame offsets let it replace slots with values.

Binding follows the arguments of a call. A helper receiving the bound input
or a virtual slot must unfold. Once the frame is virtual, every direct helper
call must unfold. Calls selected by the input program can remain. When
emitting detached code, the printer rejects constants pointing into the
source record or its rows. The JIT narrows a private copy of the entry facts.

The tests compare every function in each AWFY bundle with direct specialization
and reject surviving interpreter calls, frames and references to the source
function or its rows. These checks do not prove optimality for every program.

## Benchmark

Lua 5.5.1 and LuaJIT are independent reference executables. The `luajit` comparison mode runs with `-joff` and checks that JIT is disabled. `lua` remains available as an optional Lua 5.4 comparison.

On Linux, install the pinned optional references with `sh tools/install-lua-oracles.sh lua55` and `sh tools/install-lua-oracles.sh luajit`. The executables are `target/lua5.5/lua` (PUC Lua 5.5.1, verified archive hash) and `target/luajit/bin/luajit` (LuaJIT 2.1 at a pinned upstream commit, JIT enabled). They are build outputs and are not tracked.

```sh
python3 bench/awfy/compare.py --lua55 target/lua5.5/lua --luajit target/luajit/bin/luajit --runs 1 sieve
python3 bench/awfy/compare.py --lua /path/to/lua5.4 --lua55 /path/to/lua5.5 --luajit /path/to/luajit --modes lua,lua55,luajit,luajit-on,no-jit,default,aot,cpp bounce
```

Build per-workload references with `bench/awfy/build-cpp target/awfy-cpp`, then run `python3 bench/awfy/board.py --lua55 /path/to/lua5.5 --luajit /path/to/luajit --cpp-dir target/awfy-cpp`. This measures all 126 targets. No-JIT competes separately against Lua 5.5.1 and LuaJIT with `-joff`. Default mode competes separately against Lua 5.5.1 and LuaJIT with JIT enabled. AOT competes against the matching C++ `-O3` program. The board also accepts `--lua` for an optional legacy Lua no-JIT reference. Current Linux Lua reference ratios are in [`benches/lua/linux.md`](benches/lua/linux.md).
Startup and peak RSS must each be at most 75% of the reference. Full workloads must run at
least twice as fast in every mode.
Add `--static-cpp-dir STATIC_DIR` to `bench/awfy/board.py` for 14 more checks. Each AOT file must be strictly smaller
in bytes than its corresponding static C++ executable.
Use one C++ executable per program in DIR, named by the first column of `bench/awfy/programs.txt`, with the same arguments and output
as the Lua script. Without `--cpp-dir` the shared C++ harness uses Bounce as a startup proxy for every program.

The default `compare.py` comparison includes Lua 5.5.1 and all three Quench modes. Use `--modes lua,...` to add the optional Lua 5.4 reference. Run one full workload per job. The runner uses the configured inner counts from `bench/awfy/programs.txt` and does not replace full work with diagnostic kernels.
The script checks each result and emits CSV.
Each program gets ten fresh zero-iteration startup runs and one outer iteration per
workload trial (three trials by default). Both use the
inner counts in `bench/awfy/programs.txt`. Wall time includes launch and exit. Peak RSS is
reported in MiB. Use `--quench PATH` for another build and `--modes aot --aot-dir DIR` for
standalone executables already compiled into `DIR` under the benchmark names.

The design is in [AGENTS.md](AGENTS.md), the one form of every program in [qc/core/rows.qc](qc/core/rows.qc).
`bench/awfy/bundle` writes the AWFY programs to `target/awfy`. MIT, see [LICENSE-MIT](LICENSE-MIT).

For a breakdown of Bounce, run `bench/awfy/bounce-primitives.lua` with each interpreter.
[benches](benches/README.md) takes every benchmark apart into its algorithms, with the best C beside each, numbers and what is still open.
It checks the result and reports process CPU milliseconds per million updates.
These diagnostic loops are separate from the full AWFY comparison.
