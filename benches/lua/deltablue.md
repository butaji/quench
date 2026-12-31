# DeltaBlue

## Workload

The source is [`deltablue.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/deltablue.lua), AWFY revision `715573ac44d5`. Each iteration runs a chain test and projection test. The chain builds equality constraints, extracts a plan and propagates 100 edits through it. Projection builds source/destination variables joined by scale and offset constraints, then changes variables and checks the propagated values. The standard parameter is 12,000. Graph construction, constraint propagation, list walks and multiply-adds make up the main work.

## Native shape and related kernels

A native implementation uses explicit variable and constraint records, adjacency lists and a plan walk. The projection arithmetic is a multiply and add per link, but its state is connected by constraints rather than a simple numeric array. [`bench/primitives/affine.c`](../../bench/primitives/affine.c) is a useful multiply/add/store probe. [`bench/primitives/chain.lua`](../../bench/primitives/chain.lua) models linked-node transfers, not the planner or its propagation algorithm. There is no faithful isolated DeltaBlue C kernel yet.

## QC and Linux evidence

At `845d5c54cb` on Linux x86-64, `target/aot/deltablue` was **316,112 bytes**. Its AOT trace recorded 6,426 fact walks and 143 open events, with 181,529 bytes of emitted AOT text. The largest instrumented function had 662 source rows and 31,577 instruction bytes. These are compiler counts, not runtime measurements.

Relevant QC paths include numeric and compare rules in [`qc/lua/ops.qc`](../../qc/lua/ops.qc), table/list access in [`qc/lua/lists.qc`](../../qc/lua/lists.qc), and specialization in [`qc/mix/mix.qc`](../../qc/mix/mix.qc). Check stable layouts for variables and constraints, constant scale/offset values where applicable, and repeated plan shape. The graph and changing variable values are runtime data. The affine primitive's stated facts in [`bench/primitives/README.md`](../../bench/primitives/README.md) are limited to a bounded residue and private links.

The verified short run `target/aot/deltablue 1 1` printed `DeltaBlue ok 1`. Full timing, RSS, and C++ comparison are pending.
