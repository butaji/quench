# Benchmark notes

This index covers all 14 Lua/AWFY workloads and 8 JavaScript workloads in the benchmark runners. Notes describe the source entry point and hot algorithm, a possible C/LLVM shape, related primitive probes, specific QC facts to prove, and evidence gathered on this host.

## Evidence and reproduction

Baseline code is commit `845d5c54cb`. The host is Linux x86-64, AMD EPYC 9V45, with a cgroup quota of 4 CPUs and a 16 GiB memory limit. AWFY is pinned by `bench/are-we-fast-yet` at `715573ac44d5`. JavaScript sources are the original V8 `7.0.276.38` `benchmarks/` files. The Lua/AWFY suite has 14 successful AOT short checks. V8 has 24 successful compatibility checks across eight workloads and three modes. Full reference speed and RSS comparisons remain pending for both suites.

Run `git submodule update --init --depth 1 bench/are-we-fast-yet` and `sh tests/run.sh` to build AWFY bundles and AOT images and run correctness checks. The initial clean-baseline run passed its core and projection checks, then stopped at `bench/operations.py` because Valgrind had not been installed yet. The latest candidate passed all 14 AWFY workloads in all three modes. It passed 26 of 70 operation diagnostics and remained over budget in 44. The candidate uses shorter x86-64 IMUL and shift encodings. For Lua comparisons, use `python3 bench/awfy/board.py` with Lua 5.4 and LuaJIT on `PATH`, or use `bench/awfy/compare.py` for one workload. For V8 compatibility, use `python3 bench/v8v7.py DIR NAME` with the original V8 files in `DIR` and Node on `PATH`; see [Node diagnostics](js/linux.md).

The gates require identical verified work, median elapsed time at most 50% of each reference, and median startup at most 75%. Peak RSS is measured in fresh processes. Maximum RSS ratios are 0.75 for every Lua mode, 0.25 for JavaScript no-JIT and default, and 0.75 for JavaScript AOT. Lua AOT compares with C++ `-O3`; JavaScript AOT compares with C. AOT compilation time is excluded from runtime. Smoke checks and image sizes do not establish these relative goals.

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
