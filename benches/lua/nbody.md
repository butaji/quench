# NBody

Forces and movement of five bodies.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Forces of each pair | `NBodySystem:advance`, inner loop | `pair-forces` |
| Movement of each body | `NBodySystem:advance`, second loop | `body-move` |

## Numbers

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5.1, LuaJIT without JIT | 288.4 / 382.9 | 1.33 - | 0.43 + | 1248 / 2432 | 0.51 + |
| default | LuaJIT | 27.1 / 51.7 | 1.91 - | 0.38 + | 1864 / 2756 | 0.68 + |
| aot | C++ -O3 | 14.1 / 16.7 | 1.18 - | 0.19 + | 1240 / 3808 | 0.33 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `pair-forces` | 3.93 | 4.76 | 9.12 | 94.09 | 16.40 | 1.2 |
| `body-move` | 0.29 | 4.89 | 2.94 | 30.46 | 8.69 | 16.9 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot, default | Two floats are worked out at once | closed, default 23.8 to 19.5 ms |
| default | Tags of floats in memory: a C loop over the same tagged floats takes 13.1 ms, over plain ones 10.0, ours 14.0 to 14.4 | at its bound, the start is what is left |
| default | Loops are walked twice while they are compiled. Walked once, NBody gains 3 %, and three other programs lose 2 to 5 % | tried and dropped |
| aot | The divide and the root set the pace of the loop | open, about 1.4x of C++ by hand |
| aot | Moving a body takes 8.8x of C in time (2.5 against 0.29 ns a body). Not read off `round.py --code`: under valgrind the aot binary and the other quench modes fault on this program (reported as stack overflow), so the instruction counts are missing | open, cause not found |


## Source and QC evidence

The source is [`nbody.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/nbody.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb`, the baseline AOT projection visited 104,976 rows at its peak. The largest function had 159 source rows, 10,190 residual rows and 41,037 instrumented instruction bytes. Its AOT trace recorded 43 fact walks and 42 open events. The printed AOT text totaled 25,951 bytes, versus 2,879 bytes of default JIT text. The final AOT image was 84,480 bytes.

In the baseline output directory, `./quench --no-jit awfy/nbody.lua 1 1` and `./aot/nbody 1 1` both printed `NBody ok 1`.

Next, specialize the five-body pair traversal and show that the compiled path keeps the ten unordered pairs while eliminating table length and method lookup work. Check emitted rows and code in `target/nbody-aot.trace` against the dynamic-loop baseline.
