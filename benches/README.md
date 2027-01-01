# What the benchmarks consist of

The inventory behind the goals: each benchmark is taken apart into algorithms, each algorithm is compared with a hand-written C kernel, and the gap from generated machine code is recorded with its state. A round of work starts from a line here and ends with a fact or rule in [qc](../qc) and refreshed numbers.

- [lua](lua): one page for each of the 14 programs of AWFY. [js](js): one for each of the eight programs of V8 v7.
- [work.txt](work.txt): instructions of each finished algorithm, those of C, and the answer. The tests run [work.py](work.py), which refuses a build that takes over 2 % more anywhere. Put a gain in with `benches/work.py --write`.
- [kept.txt](kept.txt): for every goal that is met in the 22 programs and 3 modes, what it takes and up to where it stays met: memory, start, counted work. The tests run [kept.py](kept.py), which refuses a build that loses one; `python3 benches/kept.py` alone also counts the four finished JS programs that take seconds to build. Put a new board in with `benches/kept.py --write BOARD.tsv ..`.
- [parts.tsv](parts.tsv): how many steps of each primitive an open program takes. [parts.py](parts.py) weighs them: the share of the program, and how much of it would fall away at C's price. The largest comes first, so work starts there.
- [primitives.tsv](primitives.tsv): all algorithms, what one step of each is, and which programs share it. Each stands there once.
- [unified-startup.md](unified-startup.md): Linux x86-64 profile and current validation for one shared Lua/JavaScript executable, including QX-precomputed snapshots, step tables, and the remaining image and projection gates.
- [RICE.md](RICE.md): a reproducible priority queue for primitive and missing-probe work, with score inputs, workload coverage, and current Linux gate evidence.
- [primitives](primitives): hand-written C beside the same workload in Lua or JavaScript. [kernels.py](../bench/kernels.py) counts their instructions. The [LESS persistence trial](primitives/mix-less-persistence.md) was rejected after it raised instruction counts in three work algorithms. The [CLI startup deduplication trial](primitives/cli-startup.md) was rejected after its RSS change failed to reproduce.
- [ftlc.md](ftlc.md): what another compiler does about the same differences, and what came of trying it.
- [numbers](numbers): ns per step for C, our three modes and the rival, a file for each system.

```sh
benches/run.py pile-move ball-step
benches/run.py --language lua --write
benches/round.py --code chain              # one algorithm, exact instruction counts and hot code
benches/round.py --build-work --keep chain # AOT compile instructions and saved delta
benches/lacks.py target/awfy/list.lua     # which fact each branch lacks that mix could not decide
python3 bench/awfy/board.py --lua55 /path/to/lua5.5 --luajit /path/to/luajit --cpp-dir target/awfy-cpp > target/board.txt
benches/fill.py linux-x86_64 target/board.txt
```

The Linux Lua 5.5.0 and LuaJIT comparison in [lua/linux.md](lua/linux.md) is an older diagnostic baseline. Individual Lua pages retain an earlier Lua 5.5.1 snapshot. Build the per-workload C++ references first with `bench/awfy/build-cpp target/awfy-cpp`; the board's shared C++ harness is only a startup proxy.

`fill.py` writes only between the two marks of each page. The algorithm table and differences remain hand-maintained. The page-level no-JIT snapshot uses Lua 5.5.1 and LuaJIT with `-joff`; default mode uses LuaJIT with JIT on. Pass `--lua /path/to/lua5.4` only to add Lua 5.4 as a legacy no-JIT reference. The current Linux gate dataset below uses Lua 5.5.0; the per-page Lua 5.5.1 tables are historical snapshots. Use `benches/round.py --code NAME` to measure one primitive and inspect its hot code. Use `--cpp-dir target/awfy-cpp` to compare AOT against per-workload C++ binaries rather than the shared-harness startup proxy. Both languages use the single `target/quench` binary, or the same named binary in `--quench DIR`; the `.lua` or `.js` source suffix selects the front end. The number of a primitive is what one step costs once the program is warm. Startup and compilation are excluded.

`benches/round.py --build-work NAME` counts the instructions spent compiling that primitive to AOT, separately from its runtime slope. The flag uses the same AOT build command as the normal round and reports the delta from a value previously saved by `--build-work --keep`. Older `kept.json` files without a build count remain valid.

## Current JavaScript references

Use QuickJS `2026-06-04`, Node `v26.15.1` as the current latest stable release, and Bun `1.5.0`. Node no-JIT runs with `--jitless`. Bun no-JIT uses `BUN_JSC_useJIT=0`; default mode leaves JIT enabled. Bun's machine-code AOT build is `bun build --compile --aot`. The output is a standalone executable containing the Bun runtime, unlike a raw C or C++ executable. Compare execution time and RSS, and report file size separately as a packaged artifact.

The current Linux gate results use the shared `3a1fa645a3` Lua+JavaScript binary. The exact 4,935,680-byte image has SHA-256 `7531628b93c28850a52dd566db8c17cc6cdb3b0c784538b25ccd58f1496f4d3d`. Raw logs and provenance are in [numbers/linux-3a1](numbers/linux-3a1/); [numbers/linux-f835](numbers/linux-f835/), [numbers/linux-114](numbers/linux-114/), [numbers/linux-c41b](numbers/linux-c41b/), [numbers/linux-9bf7](numbers/linux-9bf7/), [numbers/linux-9d07](numbers/linux-9d07/) and [numbers/linux-122](numbers/linux-122/) remain earlier checkpoints. The Lua board uses Lua 5.5.0, LuaJIT 2.1.1737090214 and per-workload C++ references, with 15 starts and 3 runs per workload/mode. The JavaScript board uses Node v26.15.1, QuickJS 2026-06-04, Bun 1.5.0 and available native C++ references, with 3 samples per workload/mode. Each startup uses zero work and each full run uses one workload iteration (JavaScript AOT uses `0` and `1`). All 24 Quench JavaScript outputs match Node. Lua has complete references for all 42 workload-mode groups. JavaScript has 18 complete groups, 5 partial groups and 1 unavailable group: Crypto no-JIT/default and DeltaBlue AOT lack verified Bun references, Earley-Boyer and RegExp AOT lack native references, and Crypto AOT has no usable reference set. Partial and unavailable comparisons are not full-reference passes. Strict full-reference workload-mode passes are 23/66, up from 22/66 on f8355219a5 when its raw logs are normalized with the same reference-selection rules. Lua Bounce AOT and Storage no-JIT moved from miss to pass; JS Richards AOT moved from pass to miss. The earlier f835 normalized TSV predates the fallback selection fix, so its raw logs are the source for like-for-like normalization.

```sh
python3 bench/linux_gates.py benches/numbers/linux-3a1/lua \
  benches/numbers/linux-3a1/lua benches/numbers/linux-3a1/js \
  --baseline 3a1fa645a3 \
  --js-baseline 3a1fa645a3 \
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
