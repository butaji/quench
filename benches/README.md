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
  means there, and `clang-20 -O3` makes the code. Both programs are the same image but for that. With `ALONE=1` LLVM gets the rows from before mix proves anything of the whole program.
- [apps.py](apps.py): random Lua programs by size x complexity, XS to XXXL each, as people build them: modules, classes, data that stays. `apps.py --board` compares them through `llvm.py`:
  time at most 0.5, memory and start at most 0.75.
- [primitives.tsv](primitives.tsv): all algorithms, what one step of each is, and which programs share it. Each stands there once.
- [unified-startup.md](unified-startup.md): Linux x86-64 profile and current validation for one shared Lua/JavaScript executable, including QX-precomputed snapshots, step tables, and the remaining image and projection gates.
- [RICE.md](RICE.md): a reproducible priority queue for primitive and missing-probe work, with score inputs, workload coverage, and current Linux gate evidence.
- [primitives](primitives): hand-written C beside the same workload in Lua or JavaScript. [kernels.py](../bench/kernels.py) counts their instructions. The [Vector probes](primitives/vector-probes.md) split growth/copy, index movement and dense reads; [Splay payload probes](primitives/splay-payload.md) separate retained objects from allocation churn; the [listed-layout index fact](primitives/list-grows-listed-fact.md) records a guarded general `list-grows` optimization; the [Queens probes](primitives/board-occupancy.md) split occupancy lookup and restoration; [Storage and Havlak allocation probes](primitives/storage-set-allocation.md) cover random leaf sizes and eager set publication. The [LESS persistence trial](primitives/mix-less-persistence.md) was rejected after it raised instruction counts in three work algorithms. The [CLI startup deduplication trial](primitives/cli-startup.md) was rejected after its RSS change failed to reproduce.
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

The Linux Lua 5.5.0 and LuaJIT comparison in [lua/linux.md](lua/linux.md) is an older diagnostic baseline. Individual Lua pages retain an earlier Lua 5.5.1 snapshot. Build the per-workload C++ references first with `bench/awfy/build-cpp target/awfy-cpp`; the board's shared C++ harness is only a startup proxy.

`fill.py` writes only between the two marks of each page. The algorithm table and differences remain hand-maintained. The page-level no-JIT snapshot uses Lua 5.5.1 and LuaJIT with `-joff`; default mode uses LuaJIT with JIT on. Pass `--lua /path/to/lua5.4` only to add Lua 5.4 as a legacy no-JIT reference. The current Linux gate dataset below uses Lua 5.5.0; the per-page Lua 5.5.1 tables are historical snapshots. Use `benches/round.py --code NAME` to measure one primitive and inspect its hot code. Use `--cpp-dir target/awfy-cpp` to compare AOT against per-workload C++ binaries rather than the shared-harness startup proxy. Both languages use the single `target/quench` binary, or the same named binary in `--quench DIR`; the `.lua` or `.js` source suffix selects the front end. The number of a primitive is what one step costs once the program is warm. Startup and compilation are excluded.

`benches/round.py --quench PATH` lets you measure a pinned Quench binary directly; PATH can be the executable or its directory, and this skips the shared-runtime build. `benches/round.py --build-work NAME` counts the instructions spent compiling that primitive to AOT, separately from its runtime slope. The flag uses the same AOT build command as the normal round and reports the delta from a value previously saved by `--build-work --keep`. Older `kept.json` files without a build count remain valid.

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
