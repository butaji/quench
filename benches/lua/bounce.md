# Bounce

100 balls move 50 times in a box and count how often they turn at a wall.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Move and turn | `Ball:bounce` | `ball-step` |
| Random numbers | `Random:next` | `random-balls` |
| Objects in a list | start of `bounce:benchmark` | `random-balls` |

## Numbers

Current Linux gate cost ratios are in [the Lua section of RICE](../RICE.md#lua-per-workload-gate-cost-ratios). The table below is historical.

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5.1, LuaJIT without JIT | 334.5 / 689.3 | 2.06 + | 0.46 + | 1248 / 2608 | 0.48 + |
| default | Lua 5.5.1, LuaJIT | 49.1 / 101.3 | 2.06 + | 0.59 + | 1928 / 2608 | 0.74 + |
| aot | C++ -O3 | 13.5 / 15.7 | 1.16 - | 0.10 + | 1248 / 3928 | 0.32 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `ball-step` | 4.34 | 3.48 | 11.04 | 40.47 | 16.71 | 0.8 |
| `random-balls` | 6.61 | 10.30 | 30.20 | 149.57 | 85.61 | 1.6 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | A step is as fast as the C version, so 2x of C++ needs a better method than C's: two balls at once, or the coordinates apart from the objects | open |
| aot | Filling the list takes 1.7x of C (75 against 43 instructions a ball). The largest group is building each ball as a heap object: a header word, the allocation check, four field stores and the pointer into the list, about 14 instructions; the collector's zero-scan adds about 1.5 | open, read off `round.py --code` |
| no-jit | A conditional add multiplied; it masks now. What an operation gives is known from the operation, not compared at run time | closed, 262 to 254 ms |
| default | Memory: 112 KB of compiler code too many. An order of its functions by calls gives at most 64 KB | open, one way tried and dropped |
| default | About 10 ms of each run are compiling | open |


## Source and QC evidence

The source is [`bounce.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/bounce.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb` on Linux x86-64, the AOT image was **54,640 bytes**. The generated artifact is `target/aot/bounce`. The AOT trace recorded 38 fact walks and 22 open events. The largest instrumented function had 124 source rows and 31,565 instruction bytes. These are compiler counts, not runtime costs.

Relevant shared paths include numeric operations in [`qc/lua/ops.qc`](../../qc/lua/ops.qc), table/list access in [`qc/lua/lists.qc`](../../qc/lua/lists.qc), and branch and call emission in [`qc/print/x86.qc`](../../qc/print/x86.qc). Facts to inspect in the generated body include numeric kinds for the ball fields, a stable method target, and whether the fixed list extent is carried into the loop. The field values change every pass.

The verified short run `target/aot/bounce 1 1` printed `Bounce ok 1`. Image disassembly includes integer multiply instructions and calls, but the image has no symbols, so those instructions cannot be assigned to `Ball:bounce`. Per-kernel block inspection and Lua/C++ timing and RSS comparisons remain pending.
