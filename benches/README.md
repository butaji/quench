# Benchmark notes

This index covers all 14 Lua/AWFY workloads and 8 JavaScript workloads in the benchmark runners. Notes describe the source entry point and hot algorithm, a possible C/LLVM shape, related primitive probes, specific QC facts to prove, and evidence gathered on this host.

## Evidence and reproduction

Baseline code is commit `845d5c54cb`. The host is Linux x86-64, AMD EPYC 9V45, with a cgroup quota of 4 CPUs and a 16 GiB memory limit. AWFY is pinned by `bench/are-we-fast-yet` at `715573ac44d5`. JavaScript sources are the original V8 `7.0.276.38` `benchmarks/` files. The Lua/AWFY suite has 14 successful AOT short checks. V8 has successful compatibility checks across eight workloads. Full reference speed and RSS comparisons with Lua 5.5, current Node and Bun 1.5 remain pending.

Run `git submodule update --init --depth 1 bench/are-we-fast-yet` and `sh tests/run.sh` to build AWFY bundles and AOT images and run correctness checks. The latest candidate passed all 14 AWFY workloads in all three modes and the full operations diagnostics with Valgrind available. The x86-64 printer uses shorter immediate multiply and one-bit shift forms. For Linux Lua comparisons, supply Lua 5.5 and LuaJIT paths to `bench/awfy/board.py`. It tests LuaJIT with JIT disabled in no-JIT mode and enabled in default mode. `bench/awfy/compare.py` also keeps an optional legacy Lua 5.4 mode named `lua`.

The gates require identical verified work, median elapsed time at most 50% of each reference, and median startup at most 75%. Peak RSS is measured in fresh processes. Lua no-JIT compares with Lua 5.5 and LuaJIT `-joff`. Lua default compares with LuaJIT with JIT on. Lua AOT compares with C++ `-O3`. JavaScript no-JIT compares with QuickJS, the latest stable Node with `--jitless`, and Bun 1.5 with JIT off. JavaScript default compares with the latest stable Node and Bun 1.5 with JIT on. JavaScript AOT compares with C, C++ and Bun 1.5 AOT. Maximum RSS ratios are 0.75 for Lua modes, 0.25 for JavaScript no-JIT and default, and 0.75 for JavaScript AOT. AOT compilation time is excluded from runtime. Bun's `bun build --compile` output is a standalone package containing its runtime; do not treat its file size as equivalent to a raw C/C++ executable until packaging is verified for Bun 1.5. The Node 24 results in [Linux V8 diagnostics](js/linux.md) are historical compatibility measurements only, not the current Node baseline. Smoke checks and image sizes do not establish the relative performance goals.

## Lua / AWFY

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

## JavaScript / V8 v7

| Workload note | Algorithm |
| --- | --- |
| [richards](js/richards.md) | Simulate packet queues and task scheduling. |
| [deltablue](js/deltablue.md) | Propagate values through a constraint graph. |
| [crypto](js/crypto.md) | Exercise BigInteger limbs, RSA exponentiation, and modular reduction. |
| [raytrace](js/raytrace.md) | Trace rays through geometric primitives and shade pixels. |
| [earley-boyer](js/earley-boyer.md) | Run symbolic theorem-prover workloads with recursive list processing. |
| [regexp](js/regexp.md) | Search text with regular expressions and validate matches. |
| [splay](js/splay.md) | Mutate and traverse a self-adjusting binary search tree. |
| [navier-stokes](js/navier-stokes.md) | Update a two-dimensional fluid grid over repeated solver steps. |
