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
| no-jit | Lua 5.5.1, LuaJIT without JIT | 317.7 / 672.0 | 2.12 + | 0.48 + | 1244 / 2612 | 0.48 + |
| default | Lua 5.5.1, LuaJIT | 47.7 / 144.3 | 3.03 + | 0.72 + | 1800 / 2592 | 0.69 + |
| aot | C++ -O3 | 13.7 / 14.9 | 1.09 - | 0.19 + | 1176 / 3836 | 0.31 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `ball-step` | 4.34 | 3.48 | 11.04 | 40.47 | 16.71 | 0.8 |
| `random-balls` | 6.61 | 10.30 | 30.20 | 149.57 | 85.61 | 1.6 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | All 50 rounds of 8 balls at once, 32 bits for each number, kept in registers: `benches/native/bounce-rounds.c` takes 6.5 to 7.2 ms in all, of which 2.1 fill the list (ours 1.5). Needed: 7.4 ms. It asks for the two loops to change places: the balls are distinct and a step touches only its own ball, both are known facts here. Four balls at once are not enough (11.9), nor two coordinates (12.3) | closed: a loop over distinct objects does all rounds of 16 at once (`qc/mix/each.qc`), 13.4 to 7.0 ms |
| aot | The four seldom ways of a step stood in the middle of the loop as soon as one held a question of its own: 12.1 to 19.7 ms with the same number of instructions | closed: a way counts all it stores, except one with a loop or one that goes round |
| aot | Filling the list takes 1.7x of C (75 against 43 instructions a ball). The largest group is building each ball as a heap object: a header word, the allocation check, four field stores and the pointer into the list, about 14 instructions; the collector's zero-scan adds about 1.5 | open, read off `round.py --code` |
| no-jit | A conditional add multiplied; it masks now. What an operation gives is known from the operation, not compared at run time | closed, 262 to 254 ms |
| default | Memory: 112 KB of compiler code too many. An order of its functions by calls gives at most 64 KB | open, one way tried and dropped |
| default | About 10 ms of each run are compiling | open |


## Source and QC evidence

The source is [`bounce.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/bounce.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb` on Linux x86-64, the AOT image was **54,640 bytes**. The generated artifact is `target/aot/bounce`. The AOT trace recorded 38 fact walks and 22 open events. The largest instrumented function had 124 source rows and 31,565 instruction bytes. These are compiler counts, not runtime costs.

Relevant shared paths include numeric operations in [`qc/lua/ops.qc`](../../qc/lua/ops.qc), table/list access in [`qc/lua/lists.qc`](../../qc/lua/lists.qc), and branch and call emission in [`qc/print/x86.qc`](../../qc/print/x86.qc). Facts to inspect in the generated body include numeric kinds for the ball fields, a stable method target, and whether the fixed list extent is carried into the loop. The field values change every pass.

The verified short run `target/aot/bounce 1 1` printed `Bounce ok 1`. Image disassembly includes integer multiply instructions and calls, but the image has no symbols, so those instructions cannot be assigned to `Ball:bounce`. Per-kernel block inspection and Lua/C++ timing and RSS comparisons remain pending.
