# NBody

Forces and movement of five bodies.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Forces of each pair | `NBodySystem:advance`, inner loop | `pair-forces` |
| Movement of each body | `NBodySystem:advance`, second loop | none yet |

## Numbers

<!-- numbers -->
Historical Linux sample. Its no-JIT comparison used Lua 5.4 and LuaJIT without JIT. Refresh this table with Lua 5.5 using `bench/awfy/board.py` and `benches/fill.py` before treating it as current. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.4, LuaJIT without JIT | 204.0 / 267.3 | 1.31 - | 0.30 + | 1312 / 2696 | 0.49 + |
| default | LuaJIT | 19.3 / 35.8 | 1.86 - | 0.30 + | 1872 / 2868 | 0.65 + |
| aot | C++ -O3 | 10.0 / 12.0 | 1.20 - | 0.14 + | 1312 / 3984 | 0.33 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `pair-forces` | 2.80 | 3.37 | 6.23 | 68.16 | 10.78 | 1.2 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot, default | Two floats are worked out at once | closed, default 23.8 to 19.5 ms |
| default | Tags of floats in memory: a C loop over the same tagged floats takes 13.1 ms, over plain ones 10.0, ours 14.0 to 14.4 | at its bound, the start is what is left |
| default | Loops are walked twice while they are compiled. Walked once, NBody gains 3 %, and three other programs lose 2 to 5 % | tried and dropped |
| aot | The divide and the root set the pace of the loop | open, about 1.4x of C++ by hand |


## Source and QC evidence

The source is [`nbody.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/nbody.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb`, the baseline AOT projection visited 104,976 rows at its peak. The largest function had 159 source rows, 10,190 residual rows and 41,037 instrumented instruction bytes. Its AOT trace recorded 43 fact walks and 42 open events. The printed AOT text totaled 25,951 bytes, versus 2,879 bytes of default JIT text. The final AOT image was 84,480 bytes.

In the baseline output directory, `./quench --no-jit awfy/nbody.lua 1 1` and `./aot/nbody 1 1` both printed `NBody ok 1`.

Next, specialize the five-body pair traversal and show that the compiled path keeps the ten unordered pairs while eliminating table length and method lookup work. Check emitted rows and code in `target/nbody-aot.trace` against the dynamic-loop baseline.
