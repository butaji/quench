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
Historical Linux sample. Its no-JIT comparison used Lua 5.4 and LuaJIT without JIT. Refresh this table with Lua 5.5 using `bench/awfy/board.py` and `benches/fill.py` before treating it as current. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.4, LuaJIT without JIT | 135.7 / 548.6 | 4.04 + | 0.44 + | 28100 / 50172 | 0.56 + |
| default | LuaJIT | 145.5 / 406.5 | 2.79 + | 0.46 + | 29964 / 57456 | 0.52 + |
| aot | C++ -O3 | 15.8 / 24.3 | 1.54 - | 0.16 + | 11236 / 9612 | 1.17 - |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `virtual-calls` | 1.31 | 2.08 | 10.21 | 23.21 | 6.36 | 1.6 |
| `affine` | 0.70 | 1.01 | 1.62 | 9.71 | 5.13 | 1.4 |
| `hash-buckets` | 1.46 | 4.47 | 29.56 | 92.30 | 52.79 | 3.1 |
| `vector-append` | 0.38 | 1.53 | 2.68 | 8.08 | 3.21 | 4.0 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | A call with four possible targets takes 1.6x of C | open, cause to be worked out |
| aot | Memory is about three times what is alive, since the collector copies | open |


## Source and QC evidence

The source is [`deltablue.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/deltablue.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb` on Linux x86-64, `target/aot/deltablue` was **316,112 bytes**. Its AOT trace recorded 6,426 fact walks and 143 open events, with 181,529 bytes of emitted AOT text. The largest instrumented function had 662 source rows and 31,577 instruction bytes. These are compiler counts, not runtime measurements.

Relevant QC paths include numeric and compare rules in [`qc/lua/ops.qc`](../../qc/lua/ops.qc), table/list access in [`qc/lua/lists.qc`](../../qc/lua/lists.qc), and specialization in [`qc/mix/mix.qc`](../../qc/mix/mix.qc). Check stable layouts for variables and constraints, constant scale/offset values where applicable, and repeated plan shape. The graph and changing variable values are runtime data. The affine primitive's stated facts in [`bench/primitives/README.md`](../../bench/primitives/README.md) are limited to a bounded residue and private links.

The verified short run `target/aot/deltablue 1 1` printed `DeltaBlue ok 1`. Full timing, RSS, and C++ comparison are pending.
