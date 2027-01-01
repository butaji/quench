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

Current Linux gate cost ratios are in [the Lua section of RICE](../RICE.md#lua-per-workload-gate-cost-ratios). The table below is historical.

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5.1, LuaJIT without JIT | 185.8 / 495.8 | 2.67 + | 0.61 + | 21888 / 39380 | 0.56 + |
| default | Lua 5.5.1, LuaJIT | 202.2 / 361.3 | 1.79 - | 0.63 + | 23536 / 39396 | 0.60 + |
| aot | C++ -O3 | 17.1 / 24.4 | 1.43 - | 0.22 + | 12364 / 9416 | 1.31 - |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `virtual-calls` | 1.89 | 2.93 | 14.66 | 34.42 | 8.99 | 1.6 |
| `affine` | 1.05 | 1.54 | 2.16 | 13.33 | 7.89 | 1.5 |
| `hash-buckets` | 3.18 | 7.17 | 44.66 | 138.20 | 74.44 | 2.3 |
| `vector-append` | 0.55 | 2.05 | 2.78 | 11.46 | 4.89 | 3.7 |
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
