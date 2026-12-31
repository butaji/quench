# Havlak

## Workload

The source is [`havlak.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/havlak.lua), AWFY revision `715573ac44d5`. `LoopTesterApp:main` builds a control-flow graph, adds dummy loops and repeatedly runs loop recognition. The finder walks predecessor and successor collections, identifies back edges, merges union-find sets and constructs nested loop structure. The standard parameter is 1,500. Most work is graph traversal, list/set updates, object allocation and recursive or indirect calls.

## Native shape and related kernels

A native C/LLVM implementation uses indexed node and edge records, adjacency storage, union-find parent/rank state and explicit loop records. [`bench/primitives/tree.c`](../../bench/primitives/tree.c) probes node insertion/search but omits graph joins and loop nesting. [`bench/primitives/chain.lua`](../../bench/primitives/chain.lua) only covers linked transfer. There is no faithful Havlak primitive in the current kernel set.

## QC and Linux evidence

At `845d5c54cb` on Linux x86-64, `target/aot/havlak` was **309,264 bytes**. The AOT trace recorded 5,089 fact walks and 158 open events, with 182,693 bytes of emitted AOT text. This is compiler accounting and does not show which blocks dominate runtime.

Relevant QC paths include table/list access in [`qc/lua/lists.qc`](../../qc/lua/lists.qc), comparisons in [`qc/lua/ops.qc`](../../qc/lua/ops.qc), and function specialization in [`qc/mix/mix.qc`](../../qc/mix/mix.qc). Check whether node/edge layouts and helper targets are stable, and whether adjacency traversal retains useful bounds. Graph reachability and union-find parents vary at runtime. The existing tree probe explicitly omits rotations and graph joins in [`bench/primitives/README.md`](../../bench/primitives/README.md).

The verified short run `target/aot/havlak 1 1` printed `Havlak ok 1`. The image-wide stripped binary is call-heavy, but does not identify the loop finder. Per-kernel code inspection, timing, RSS and C++ comparison are pending.
