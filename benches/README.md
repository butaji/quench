# What the benchmarks consist of

The inventory behind the goals: each benchmark is taken apart into algorithms, each algorithm is compared with a hand-written C kernel, and the gap from generated machine code is recorded with its state. A round of work starts from a line here and ends with a fact or rule in [qc](../qc) and refreshed numbers.

- [lua](lua): one page for each of the 14 programs of AWFY. [js](js): one for each of the eight programs of V8 v7.
- [work.txt](work.txt): instructions of each finished algorithm, those of C, and the answer. The tests run [work.py](work.py), which refuses a build that takes over 2 % more anywhere. Put a gain in with `benches/work.py --write`.
- [kept.txt](kept.txt): for every goal that is met in the 22 programs and 3 modes, what it takes and up to where it stays met: memory, start, counted work. The tests run [kept.py](kept.py), which refuses a build that loses one; `python3 benches/kept.py` alone also counts the four finished JS programs that take seconds to build. Put a new board in with `benches/kept.py --write BOARD.tsv ..`.
- [parts.tsv](parts.tsv): how many steps of each primitive an open program takes. [parts.py](parts.py) weighs them: the share of the program, and how much of it would fall away at C's price. The largest comes first, so work starts there.
- [bound.py](bound.py): what bounds a program where instructions stop to tell the time: work, chains of values, branches or memory. `benches/bound.py target/awfy/nbody.lua 1 250000`.
- No benchmark is needed by [improve.py](improve.py), the loop that lets mix improve itself. Its programs come from the definition of Lua: [probes.py](probes.py). How far a
  program is from its limit, and which missing fact costs how much, [limit.py](limit.py) tells from its own run, and [lacks.py](lacks.py) from how it was made.
- [llvm.py](llvm.py): the finished program against the same rows through LLVM. [llvm.qc](../qc/kit/llvm.qc) prints what mix leaves as LLVM IR, [rows.ll](../qc/kit/rows.ll) says what each row
  means there, and `clang-20 -O3` makes the code. Both programs are the same image but for that.
- [apps.py](apps.py): random Lua programs by size x complexity, XS to XXXL each, as people build them: modules, classes, data that stays. `apps.py --board` compares them through `llvm.py`:
  time at most 0.5, memory and start at most 0.75.
- [primitives.tsv](primitives.tsv): all algorithms, what one step of each is, and which programs share it. Each stands there once.
- [unified-startup.md](unified-startup.md): Linux x86-64 profile and current validation for one shared Lua/JavaScript executable, including QX-precomputed snapshots, step tables, and the remaining image and projection gates.
- [RICE.md](RICE.md): a reproducible priority queue for primitive and missing-probe work, with score inputs, workload coverage, and current Linux gate evidence.
- [primitives](primitives): hand-written C beside the same workload in Lua or JavaScript. [kernels.py](../bench/kernels.py) counts their instructions. The [Vector probes](primitives/vector-probes.md) split growth/copy, index movement and dense reads; [Splay payload probes](primitives/splay-payload.md) separate retained objects from allocation churn; the [listed-layout index fact](primitives/list-grows-listed-fact.md) records a guarded general `list-grows` optimization; the [Queens probes](primitives/board-occupancy.md) split occupancy lookup and restoration; [Storage and Havlak allocation probes](primitives/storage-set-allocation.md) cover random leaf sizes and eager set publication. The [receiver-call probe](primitives/receiver-call.md) compares a stable JS method receiver with direct C calls for DeltaBlue, Richards and RayTrace. The [LESS persistence trial](primitives/mix-less-persistence.md) was rejected after it raised instruction counts in three work algorithms. The [CLI startup deduplication trial](primitives/cli-startup.md) was rejected after its RSS change failed to reproduce.
- [ftlc.md](ftlc.md): what another compiler does about the same differences, and what came of trying it.
- [numbers](numbers): ns per step for C, our three modes and the rival, a file for each system.

```sh
benches/run.py pile-move ball-step
benches/run.py --language lua --write
benches/round.py --code chain              # one algorithm, exact instruction counts and hot code
benches/round.py --language js --rounds 100 --code tree-payload-retain # exact 100/300 tree samples
benches/round.py --build-work --keep chain # AOT compile instructions and saved delta
benches/round.py --quench target/quench --code --language js grid-copy # pin one binary
benches/lacks.py target/awfy/list.lua     # which fact each branch lacks that mix could not decide
python3 bench/awfy/board.py --lua55 /path/to/lua5.5 --luajit /path/to/luajit --cpp-dir target/awfy-cpp > target/board.txt
benches/fill.py linux-x86_64 target/board.txt
```

Install reproducible Linux Lua references with `sh tools/install-lua-oracles.sh lua55` and `sh tools/install-lua-oracles.sh luajit`. They land at `target/lua5.5/lua` (official PUC Lua 5.5.1) and `target/luajit/bin/luajit` (pinned LuaJIT 2.1 with JIT enabled).

The Linux Lua 5.5.0 and LuaJIT comparison in [lua/linux.md](lua/linux.md) is an older diagnostic baseline. Individual Lua pages retain an earlier Lua 5.5.1 snapshot. Build the per-workload C++ references first with `bench/awfy/build-cpp target/awfy-cpp`; the board's shared C++ harness is only a startup proxy.

`fill.py` writes only between the two marks of each page. The algorithm table and differences remain hand-maintained. The page-level no-JIT snapshot uses Lua 5.5.1 and LuaJIT with `-joff`; default mode uses LuaJIT with JIT on. Pass `--lua /path/to/lua5.4` only to add Lua 5.4 as a legacy no-JIT reference. The current Linux gate dataset below uses Lua 5.5.0; the per-page Lua 5.5.1 tables are historical snapshots. Use `benches/round.py --code NAME` to measure one primitive and inspect its hot code. Use `--cpp-dir target/awfy-cpp` to compare AOT against per-workload C++ binaries rather than the shared-harness startup proxy. Both languages use the single `target/quench` binary, or the same named binary in `--quench DIR`; the `.lua` or `.js` source suffix selects the front end. The number of a primitive is what one step costs once the program is warm. Startup and compilation are excluded.

`benches/round.py --quench PATH` lets you measure a pinned Quench binary directly; PATH can be the executable or its directory, and this skips the shared-runtime build. `benches/round.py --build-work NAME` counts the instructions spent compiling that primitive to AOT, separately from its runtime slope. The flag uses the same AOT build command as the normal round and reports the delta from a value previously saved by `--build-work --keep`. Older `kept.json` files without a build count remain valid.

## Seeded Lua against the LLVM printer

On Linux x86-64 use the wrapper from the repository root. It builds missing
drivers and reuses current binaries. Clang 19 compiles the full program and
reachable runtime together in one LLVM module with `-O3 -march=native
-no-pie -lm`. No separate program modules require link-time optimization.

```sh
bench/against --seed 5770 --count 6 --jobs 3 --lua lua5.4
bench/against --continuous --jobs 3
bench/against --seed 5775 --rounds 5000000 --trials 13 --code
bench/against --edges
```

### Lua application matrix

`--suite apps` visits every pairing of seven sizes and seven complexities
once in any 49 consecutive seeds with both dimensions automatic. Size
changes fastest. The seed determines constants, operators, loop form,
application and library choices. The default `--matrix` and `--instant` generator
is `portable`. It uses one shared source per app for all six engines.
Compare NOJ against PUC Lua 5.5, DEF against JIT-enabled LuaJIT, and AOT
against optimized LLVM. Pass `--lua55 PATH` and `--luajit PATH` to override
the [installed references](../README.md#compare-generated-lua-programs).
Explicit `--generator v2` retains Lua 5.4 constant locals and the full
grammar for AOT against LLVM alone.
Use an external Lua 5.4 interpreter for the reference result.

```sh
bench/against --matrix --staged --seed 0 --lua lua5.4 --jobs 3 --trials 9
bench/against --matrix --staged --continuous --lua lua5.4 --jobs 3
bench/against --suite apps --lua lua5.4 --seed 42 --size XS --complexity XXXL
```

A matrix schedules 49 independent jobs with three workers by default. A worker
moves to the next seed when it finishes. Without `--staged`, each job has 52 seconds. A failed
cell leaves the rest runnable. Under the printed output directory, `matrix.md`
links to replays and `matrix.json` records each cell as it finishes. Both
list the seeds missing each target and count errors separately. For v2
the reports also count syntax and lexical forms in the generated sources,
including files that failed to compile. The JSON lists missing forms. Each
`case.json` records SHA-256 digests for the generated source and both
compiler drivers. The full results and raw samples are in `times.json`. An
interrupted sweep leaves pending cells visible. Repeat any misses, errors or
unfinished cells with `bench/against --retry PATH/TO/matrix.json --staged --lua lua5.4`.
Retry restores the saved seeds, generator, pressure settings and actual
trip count for each completed case. Use `--rounds` to override those counts.
Repeat any explicit `--trials` or driver overrides to keep those settings.
Use `--continuous` to advance by 49 seeds per matrix until a build or
correctness error, or Ctrl-C. `--verify-only` labels cases as verified and
makes no speed or memory claim.

Portable runs always use staged compilation. For other generators, append `--staged` to the sweep or retry command.
This gives Quench, Clang IR optimization, machine code generation and
measurement separate budgets of at most 58 seconds. Clang writes optimized
bitcode with `-O3 -march=native -emit-llvm -c`. Its backend runs with
`-O3 -march=native -no-pie -Xclang -disable-llvm-passes` on that bitcode
so the IR passes only run once. The link step includes `-lm`.
`tests/test_round.py` checks that this produces the same executable
as a single invocation on a test module.

Choose the labels independently. Size controls the number of generated
numeric statements per trip and the number of working array cells.
Complexity controls how the program processes and shares state.

| Label | Numeric statements | Array cells | Complexity adds |
| --- | ---: | ---: | --- |
| XS | 0 | 0 | Scalar recurrence |
| S | 4 | 64 | Word count, queue, tree walk or CSV transformation |
| M | 16 | 256 | One library or control-flow fragment |
| L | 64 | 1,024 | A second distinct fragment |
| XL | 192 | 16,384 | Dynamic dispatch to closures with separate running totals |
| XXL | 512 | 65,536 | A closing scope or an explicitly closed coroutine |
| XXXL | 1,024 | 262,144 | A history buffer that feeds previous events back to the closures |

Standalone `--suite apps` defaults to `--generator v2`. A zero-trip run decodes input records
and executes the grammar fragments before printing a result. Argument
`-1` also builds the graph and working array. Positive runs execute the
scheduler, numeric stages and application. The default trip count is
5,000,000 divided by 40 plus the statement count, ten times the zero-based
complexity level and the inner tick count, rounded down. See the
[resource and syntax guide](../README.md#resource-settings-and-workload-influences)
for pressure selection and independent Lua validation.

To replay the original generator use `--generator v1`. Its zero-trip
run prints the initial state immediately. Its trip count is 2,000,000
divided by one plus the statement count plus ten times the zero-based
complexity level, rounded down.

### Resource ranges in apps v2

`--pressure` takes three letters for launch, heap and CPU in order.
For example, compare `--pressure LHL` and `--pressure HHL` with the same
seed and `--rounds` to change launch work while retaining heap and CPU
parameters. All phases feed the checksum, so data and branch paths can
change. The letters select input ranges. Actual costs depend on the code
and runtime. The default rotates all eight bands in eight seeds. Across
392 consecutive seeds every size and complexity pair sees every band.

| Parameter | Low | High |
| --- | ---: | ---: |
| Launch records | 3–23 | 600–1,400 |
| Graph nodes | 32–256 | 164,000–320,000 |
| Retained task slots | 3–24 | 128–1,024 |
| Allocations per burst | 1–2 | 3–9 |
| Trips between bursts | 64–256 | 8–48 |
| Inner updates per trip | 1–4 | 48–160 |

The [generator](../bench/lua_pressure.py) draws data distribution,
algorithm and phase order independently of measured performance.
[AWFY](https://github.com/smarr/are-we-fast-yet) inspired sparse traversal,
constraint propagation and particle updates. V8 v7
[Richards](../bench/v8v7/richards.js) and [Splay](../bench/v8v7/splay.js)
inspired scheduling and promotion of recently accessed tasks. The parse
and stringify workloads in [JetStream 2.2](https://browserbench.org/JetStream2.2/JetStreamDriver.js)
inspired record decoding and summary serialization. These are original Lua
workloads. Their measurements do not represent scores for those suites.

### Other generator suites

For compatibility, a
single batch with an explicit seed uses the ten original integer-loop
families unless you request `--suite mixed`, a size or a complexity.
Use `--size small|medium|large|huge` and `--complexity simple|complex`
to focus the search. With `auto`, the seed selects each dimension.
For 5.4-specific features use `--suite lua54 --lua /path/to/lua5.4`.

```sh
bench/against --seed 17 --suite mixed --size large --complexity complex
bench/against --seed 1 --suite stress --size small --complexity simple
bench/against --seed 20 --suite stress --size small --complexity complex
```

In the mixed suite with both dimensions automatic, every eight seeds cover all
size and complexity combinations. Each size gets all 20 primary complex
workloads in 160 seeds. These include word counts, queues, tree walks,
CSV transformation, closures and coroutines. Each complex program combines
a primary workload with one or two additional fragments. The Lua 5.4 suite
also uses constant locals and alternates scope closing and coroutine closing
in complex cases. This samples a bounded subset of Lua programs.

| Size | Numeric functions × statements each | Live array cells |
| --- | ---: | ---: |
| Small | 0 | 0 |
| Medium | 2 × 4 | 256 |
| Large | 12 × 16 | 16,384 |
| Huge | 32 × 32 | 262,144 |

For positive trip counts every generated numeric function runs once per
trip. Its result feeds the next function and ultimately the workload loop.
The stress suite always runs the huge numeric pass and reads a 256 KiB
embedded text corpus. Here size controls only the array, so even a small
array case exercises more than 300 KB of source. The second stress example
also exercises dynamic `load`. Clang can exceed the per-command timeout
when compiling the additional Lua interpreter code. These failures retain
the source and LLVM module for investigation.

### Running and measuring cases

Each batch splits consecutive seeds across workers with separate CPU
affinities. An explicit seed alone runs one case. Otherwise each worker
gets one case by default. Continuous mode advances through performance
misses and refreshes drivers between batches. Ctrl-C, build failures and
wrong answers stop the search. Each batch has a 52-second limit.
Run `python3 bench/against.py` directly to use existing drivers, including
`--quench PATH --printer PATH` for an alternate build.

Use `--rounds N` to override the generator's workload-specific trip count.
The runner checks outputs at 0, 1, 4, 5, 6, 17 and the full trip count
against a Lua interpreter (v2 and portable also check −1 for setup). The interpreter is auto-detected in order as `lua5.4`, `texlua`,
then Quench `--no-jit`. Apps and lua54 require Lua 5.4. The runner checks every measured run too.
`--verify-only` skips timing. `--edges` instead compares signed quotients
and remainders with Python around the integer limits and exact multiples.

Each measurement reports an outright comparison and a stricter target.
An outright win requires a better median and better performance in at least
80% of five or more paired trials. Lower startup and peak memory win.
Higher throughput wins. A loss or tie needs the same paired support.
The runner labels mixed evidence inconclusive. A target miss can still be
an outright win. Matrix reports count both outcomes and list the seeds
that need work.

Each program must meet the **1.1× target** on all three metrics independently in each comparison.
The table gives raw ratio targets. Reports also show `factor`, reference cost divided by Quench cost, where higher wins for every metric.

| Metric | Target | Measurement |
| --- | --- | --- |
| Startup | ≤ 1/1.1 | Zero-trip process wall time, ns |
| Throughput | ≥ 1.1 | Trips per second using full time minus paired setup time (v2 and portable) or zero-trip time (v1) |
| Memory | ≤ 1/1.1 | Peak resident set of the full run, KiB |

In portable runs, a separate trial interleaves the three Quench modes.
For each metric the default must strictly beat no-JIT, and AOT must
strictly beat the default. This requires less startup time, higher
throughput and less peak RSS. Each step must have a factor above 1
at the median and in at least 80% of five or more pairs. This adds
six order checks to the nine external 1.1× checks. A tie cannot pass.
The order checks use the same app, trip counts, oracle and noise rules.

A small Linux helper built with `cc` measures from `posix_spawn` through
exit with a monotonic clock. Startup includes launch, initialization,
zero-trip output and teardown with warm file caches. Compilation and Python
overhead are excluded. Order alternates. Memory runs separately with
`ptrace` on the helper's own child. It reads Linux `/proc/PID/status`
`VmHWM` at the exit stop, before the address space goes away. This counts
shared resident pages and works on tiny images where `wait4` reports zero.
Hosts must allow child tracing. `--before PATH` adds samples for a saved
Quench executable without changing the targets.

The ratio of medians and at least 80% of five or more pairs must meet each
target. Throughput divides the reference’s median incremental time by Quench’s. If
either image has a nonpositive increment or its median increment is at
most three median absolute deviations of baseline or incremental time, or
at most a quarter of median baseline time (startup for v1, setup otherwise), throughput is unmeasurable. Increase
`--rounds` and repeat on an idle core. For v1 and v2, when no trip count was requested and the budget permits, the runner
repeats once at four times the work. It saves the original samples in
`calibration.json`, reports every metric from the longer run and updates
the replay command. A compiler may eliminate a loop entirely. Missing or inconclusive measurements never pass. A completed
batch exits 3 if any case falls short and 0 if all pass. The first
case’s `batch.json` lists every attempted case with its status and
missed metrics. Errors stop that worker and fail the batch separately.

Under `target/against/SEED` (with a fresh suffix on repeats), inspect
`case.json`, `program.lua`, `replay.txt`, the LLVM IR, images and
`times.json` with raw samples, per-metric verdicts and misses, or
`error.txt` on failure. Continuous mode discards passing builds unless
profiling. Every missed target saves unanswered questions from `--blocks`
and, with GNU objdump, assembly. `--code` uses Valgrind and objdump to
show hot instructions and per-iteration counts from the difference
between 5,000 and 15,000 iterations. Run `sh target/against/5775/replay.txt`
from the repository root to reproduce a case. Pass `--clang clang-19` to
select a specific compiler.

With `--improve`, a missed target advances the repository’s existing mix
rule search in `target/improve` within the remaining time.
It searches the Quench implementation, checks proof cases and measures
candidates in stages across invocations. Review candidate patches and replay
the original seed before accepting a change. The loop never edits QC sources.

### Live generate, compare and fix stream

`--instant` starts the app stream directly. It defaults to the portable
generator, staged work and three workers, and runs until interrupted unless
you give `--count N`. An explicit `--seed N` makes the starting point
repeatable. Each free worker immediately starts another seed while a
single worker can investigate a confirmed miss. This worker counts toward
the job limit. The wrapper uses the shared build checks to refresh stale
drivers and generated JavaScript input before starting.

```sh
bench/against --instant --lua lua5.4
bench/against --instant --seed 0 --count 3 --jobs 3 --lua lua5.4 --trials 9
bench/against --resume target/against/instant-0.SESSION --lua lua5.4
```

The default output is a fresh `target/against/instant-SEED.*` directory.
`events.jsonl` records generation, AOT, LLVM, Clang, oracle, measurement,
result and optimizer stages with elapsed time. `resume.json` captures the
settings, next seed, interrupted jobs and deferred misses. `--resume DIR`
also accepts `DIR/resume.json`; it continues in a new directory and leaves
the old session intact. `--compact` discards passing case artifacts and is
automatic for an unbounded stream. Unresolved misses, including inconclusive measurements and cases
that exceeded the queue limit, go to `deferred.jsonl`. Resume replays those
seeds from scratch. A completed run exits 3 for unresolved misses or 1 for
errors. Only a run without either exits 0.

A measured miss is sent to the fix lane only when at least five paired
samples support the miss in at least 80% of pairs. The trial changes one
soft compiler budget at a time (`MOST-OPEN`, `MOST-LOOP-ROWS` or
`MOST-ASKING`) in an isolated private compiler tree. It replays at least
seven paired measurements and needs a 5% gain on the missed metric with at
least 80% paired wins. Any greater than 5% regression on another metric,
paired loss, unavailable metric, slower LLVM comparison, or lost compiler
pass vetoes acceptance. Proofs, Lua and JavaScript smoke cases, an
independent XS case and all selected comparisons run before promotion.
Promotion requires the candidate to meet the mode order in portable runs and beat each matching reference by at least 1.1× on **each** of startup, peak RSS and throughput.
Each metric must meet the target at the median and in at least 80% of
the pairs. A partial gain leaves the incumbent unchanged.

After a rejection the worker may try a second distinct setting for the
same seed. Each trial has at most 12 bounded phases. Audit records stay
in `instant-fixes/SEED/` and `instant-fixes/SEED.2/`. A finite run drains
its queued trials. Only accepted driver pairs apply to later seeds in that
session. Repository QC sources remain unchanged.

The stream distinguishes a performance `miss` from an `error` in the app,
oracle or measurement stages. Optimizer `unchanged` means a candidate was
rejected or no eligible budget remains; it does not relabel the original
measurement as a pass. Compiler candidates that hit a resource ceiling
(such as too many rows or registers) are classified as rejected trials and
excluded from later attempts for that session. An optimizer `error` means
the trial could not complete its checks. A new session can use the same
incumbent drivers, and `--resume` carries forward the rejected-candidate
record.

The integration scheduler check is `python3 tests/test_against_instant.py`.
It exercises worker progression, replay creation and rejected-fix handling
without spending time on code generation. For real end-to-end timing,
inspect the session’s `events.jsonl`; `--verify-only` records correctness
results but provides no performance evidence.

## Current JavaScript references

Use QuickJS `2026-06-04`, Node `v26.15.1` as the current latest stable release, and Bun `1.5.0`. Node no-JIT runs with `--jitless`. Bun no-JIT uses `BUN_JSC_useJIT=0`; default mode leaves JIT enabled. Bun's machine-code AOT build is `bun build --compile --aot`. The output is a standalone executable containing the Bun runtime, unlike a raw C or C++ executable. Compare execution time and RSS, and report file size separately as a packaged artifact.

The current Linux gate results use the shared `937a08bbe3` Lua+JavaScript binary. The exact 4,870,144-byte image has SHA-256 `9a6d0a2dabf0fa6053cec4754b19ec3b9da34389ef6643ec1c9b17ca6c14f627`. Raw logs and provenance are in [numbers/linux-937a](numbers/linux-937a/); [numbers/linux-8c](numbers/linux-8c/), [numbers/linux-44a](numbers/linux-44a/), [numbers/linux-3a1](numbers/linux-3a1/), [numbers/linux-f835](numbers/linux-f835/), [numbers/linux-114](numbers/linux-114/), [numbers/linux-c41b](numbers/linux-c41b/), [numbers/linux-9bf7](numbers/linux-9bf7/), [numbers/linux-9d07](numbers/linux-9d07/) and [numbers/linux-122](numbers/linux-122/) remain earlier checkpoints. The Lua board uses Lua 5.5.0, LuaJIT 2.1.1737090214 and per-workload C++ references, with 15 startup and 3 runtime samples for each of 42 workload-mode groups. All 42 Lua jobs exited successfully. Lua full-workload passes are 11/14 no-JIT (the strictest of Lua 5.5 and LuaJIT -joff), 7/14 default (LuaJIT with JIT on) and 5/14 AOT (per-workload C++). Compared with 8c, only Lua NBody no-JIT moves from miss to pass; the other Lua mode totals are unchanged.

The JavaScript board uses Node v26.15.1, QuickJS 2026-06-04, Bun 1.5.0 and available native references, with 3 runs per workload-mode. All 24 Quench JavaScript output checks match Node. JavaScript has 18 complete groups, 5 partial groups and 1 unavailable group: Crypto and DeltaBlue retain valid-reference fallbacks for supported modes; Crypto AOT has no usable references; Earley-Boyer and RegExp AOT lack native references. DeltaBlue's Bun AOT executable fails startup because the stock source assigns `Object.prototype.inheritsFrom`, which is read-only in the compiled binary. Partial and unavailable comparisons are not full-reference passes. JS strict full-reference passes are 0/8 no-JIT, 2/8 default and 1/8 AOT. Combined strict passes are 26/66. Generated per-workload cost ratios and current totals are in [RICE.md](RICE.md).
```sh
python3 bench/linux_gates.py benches/numbers/linux-937a/lua \
  benches/numbers/linux-937a/lua benches/numbers/linux-937a/js \
  --baseline 937a08bbe3 \
  --js-baseline 937a08bbe3 \
  -o benches/numbers/linux-gates.tsv
```

## Rules

- C is the best we know how to write, not a translation: if a better method is found, it goes in, even if it moves the goal away.
- No primitive is ever named in `qc`, and nothing is tuned to one. They only show where to look; the programs decide.
- An algorithm of a program with no direct primitive says so in the page. Partial primitives do not stand in for the full benchmark.
- A difference stays in its page when it is closed or when a try was dropped, so that nobody tries it twice.

## Lua / AWFY workloads

| Workload note | Algorithm |
| --- | --- |
| [bounce](lua/bounce.md) | Move particles in a bounded rectangle and resolve wall collisions. |
| [cd](lua/cd.md) | Simulate aircraft and detect collisions through a red-black tree. |
| [deltablue](lua/deltablue.md) | Build and update a graph of equality and scale constraints. |
| [havlak](lua/havlak.md) | Construct a control-flow graph and discover nested loops. |
| [json](lua/json.md) | Parse JSON values and exercise object hash indexing. |
| [list](lua/list.md) | Apply Tak's recursive tail-selection algorithm with length comparisons. |
| [mandelbrot](lua/mandelbrot.md) | Evaluate a complex recurrence over an image grid. |
| [nbody](lua/nbody.md) | Advance pairwise gravity interactions among five bodies. |
| [permute](lua/permute.md) | Recursively enumerate permutations by swapping a six-element array. |
| [queens](lua/queens.md) | Backtrack through row and diagonal occupancy on an 8×8 board. |
| [richards](lua/richards.md) | Schedule six tasks while routing packets through linked queues. |
| [sieve](lua/sieve.md) | Mark composite values in a 5,000-entry sieve array. |
| [storage](lua/storage.md) | Recursively allocate a random-valued 4-ary tree. |
| [towers](lua/towers.md) | Solve a 13-disk Hanoi move sequence with linked pile stacks. |

## JavaScript / V8 v7 workloads

| Workload note | Algorithm |
| --- | --- |
| [richards](js/richards.md) | Simulate packet queues and task scheduling. |
| [deltablue](js/deltablue.md) | Propagate values through a constraint graph. |
| [crypto](js/crypto.md) | Exercise BigInteger limbs, RSA exponentiation and modular reduction. |
| [raytrace](js/raytrace.md) | Trace rays through geometric primitives and shade pixels. |
| [earley-boyer](js/earley-boyer.md) | Run symbolic theorem-prover workloads with recursive list processing. |
| [regexp](js/regexp.md) | Search text with regular expressions and validate matches. |
| [splay](js/splay.md) | Mutate and traverse a self-adjusting binary search tree. |
| [navier-stokes](js/navier-stokes.md) | Update a two-dimensional fluid grid over repeated solver steps. |
