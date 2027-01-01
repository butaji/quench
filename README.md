# Quench, the minimal version

QX builds one `target/quench` per platform. It contains the Lua and JavaScript
frontends, including the ECMAScript interpreter imported from a pinned
`v2-experimental` revision. The optimizing Lua and JavaScript paths share
QC (QuenchCode) rows and the partial evaluator `mix`.

## Build and run

QX is the universal QC compiler. Each Quench build includes only the printer and runtime for its host.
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

The interpreter uses a bounded arena without garbage collection. Each input
is limited to 4 MiB. Module entry paths must be relative to the working directory.
See [host limits and optional Intl data](tools/qc-import/README.md).
AOT uses the optimizing subset, including for a file named `.mjs`. It does
not compile the interpreter's module graph.

The [Test262 runner](tests/test262.py) uses `--js` for all variants, including
raw and parse-negative tests. It requires PyYAML and the pinned submodule.

```sh
git submodule update --init tests/test262
python3 tests/test262.py --modules --typed-errors --agents language/literals/numeric
```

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

`sh tests/suite.sh FOLDER` runs the official test suite (lua-5.4.6-tests) in all three modes. 26 of its 28 files pass in each. `calls.lua` stops where it loads
bytecode of PUC Lua, and `math.lua` where it wants a field's name in an error message: names and lines are known only in programs that name `debug`.

## Self-improvement

```sh
python3 benches/improve.py --bootstrap target/qx --forget
python3 benches/improve.py --bootstrap target/qx
```

Run the command again to resume. Each invocation advances the persisted search
until it nears its 45-second limit. It builds a self-hosted QX from the current
QC, asks that QX's `kit/find` for rules, then builds and checks candidates in
separate trees under `target/improve`. The proof checker, Jones projection test,
and small Lua and JavaScript fixtures run in no-JIT, default, and AOT modes.
The search fingerprints QC, those fixtures, the script, and the bootstrap QX;
if any changes, it discards stale results and starts from the new accepted
source state. `--forget` clears that state explicitly.

The script never edits QC. It keeps failed candidates, review-ready patches,
and JSON evidence under `target/improve`. Evidence reports image bytes, AOT
build instructions, startup instructions, fixture instructions, startup and
fixture peak RSS, and both median times in separate groups. The score averages
log ratios for image bytes, AOT build work, fixture instructions and fixture
peak RSS. Startup instructions and startup peak RSS can veto a candidate.
Each potential winner also runs a separate sum loop in all six language and
mode combinations. The script checks the answers at two input sizes and
compares the extra instructions between them. That comparison can only veto
a candidate. Ratios above 1.01 fail, with a five-percent noise allowance for
RSS. Elapsed times are diagnostics. A review-ready patch is still only a proposal:
inspect it, apply it deliberately, and run `sh tests/run.sh` before shipping
or committing the accepted interpreter change. An accepted change changes the source
fingerprint and starts discovery again; nothing is installed from a sampled
identity alone.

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

```sh
python3 bench/awfy/compare.py --lua55 /path/to/lua5.5 --luajit /path/to/luajit --runs 1 sieve
python3 bench/awfy/compare.py --lua /path/to/lua5.4 --lua55 /path/to/lua5.5 --luajit /path/to/luajit --modes lua,lua55,luajit,luajit-on,no-jit,default,aot,cpp bounce
```

Build per-workload references with `bench/awfy/build-cpp target/awfy-cpp`, then run `python3 bench/awfy/board.py --lua55 /path/to/lua5.5 --luajit /path/to/luajit --cpp-dir target/awfy-cpp`. This measures all 126 targets. No-JIT competes separately against Lua 5.5.1 and LuaJIT with `-joff`. Default mode competes separately against Lua 5.5.1 and LuaJIT with JIT enabled. AOT competes against the matching C++ `-O3` program. The board also accepts `--lua` for an optional legacy Lua no-JIT reference. Current Linux Lua reference ratios are in [`benches/lua/linux.md`](benches/lua/linux.md).
Startup and peak RSS must each be at most 75% of the reference. Full workloads must run at
least twice as fast in every mode.
Add `--static-cpp-dir STATIC_DIR` for 14 more checks. Each AOT file must be strictly smaller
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
