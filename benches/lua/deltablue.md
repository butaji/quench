# DeltaBlue

A solver for one-way constraints: plans are lists of objects whose methods are called in turn.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Method calls on objects of several classes | `Plan:execute`, `Constraint:satisfy` | `virtual-calls` |
| A chain of multiply, add and store | `ScaleConstraint:execute` | `affine` |
| A hash map written in Lua, keys are objects | `Dictionary:at`, `at_put` | `hash-buckets` |
| Growing lists | `Vector:append` | `vector-append` |

## Numbers

<!-- numbers -->
Linux sample against Lua 5.5.1 and LuaJIT with JIT disabled. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5.1, LuaJIT without JIT | 216.3 / 620.1 | 2.87 + | 0.48 + | 28116 / 39352 | 0.71 + |
| default | LuaJIT | 228.6 / 398.6 | 1.74 - | 0.52 + | 29812 / 53836 | 0.55 + |
| aot | C++ -O3 | 27.5 / 26.2 | 0.95 - | 0.20 + | 11232 / 9576 | 1.17 - |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `virtual-calls` | 1.93 | 3.17 | 15.57 | 38.19 | 8.48 | 1.6 |
| `affine` | 1.21 | 1.34 | 2.11 | 13.88 | 7.94 | 1.1 |
| `hash-buckets` | 3.26 | 6.89 | 44.90 | 132.64 | 71.56 | 2.1 |
| `vector-append` | 0.56 | 2.16 | 4.25 | 11.79 | 4.90 | 3.9 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | A call with four possible targets takes 1.6x of C | open, cause to be worked out |
| aot | Memory is about three times what is alive, since the collector copies | open |


## Source and QC evidence

The source is [`deltablue.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/deltablue.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb` on Linux x86-64, `target/aot/deltablue` was **316,112 bytes**. Its AOT trace recorded 6,426 fact walks and 143 open events, with 181,529 bytes of emitted AOT text. The largest instrumented function had 662 source rows and 31,577 instruction bytes. These are compiler counts, not runtime measurements.

Relevant QC paths include numeric and compare rules in [`qc/lua/ops.qc`](../../qc/lua/ops.qc), table/list access in [`qc/lua/lists.qc`](../../qc/lua/lists.qc), and specialization in [`qc/mix/mix.qc`](../../qc/mix/mix.qc). Check stable layouts for variables and constraints, constant scale/offset values where applicable, and repeated plan shape. The graph and changing variable values are runtime data. The affine primitive's stated facts in [`benches/primitives/README.md`](../../benches/primitives/README.md) are limited to a bounded residue and private links.

The verified short run `target/aot/deltablue 1 1` printed `DeltaBlue ok 1`. Full timing, RSS, and C++ comparison are pending.
