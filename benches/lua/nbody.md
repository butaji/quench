# NBody

Forces and movement of five bodies.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Forces of each pair | `NBodySystem:advance`, inner loop | `pair-forces` |
| Movement of each body | `NBodySystem:advance`, second loop | `body-move` |

## Numbers

Current Linux gate cost ratios are in [the Lua section of RICE](../RICE.md#lua-per-workload-gate-cost-ratios). The table below is historical.

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5.1, LuaJIT without JIT | 185.4 / 347.5 | 1.87 - | 0.42 + | 1244 / 2364 | 0.53 + |
| default | Lua 5.5.1, LuaJIT | 24.5 / 43.5 | 1.78 - | 0.72 + | 1816 / 2364 | 0.77 - |
| aot | C++ -O3 | 13.3 / 15.3 | 1.15 - | 0.19 + | 1244 / 3932 | 0.32 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `pair-forces` | 4.00 | 4.09 | 9.16 | 99.34 | 16.98 | 1.0 |
| `body-move` | 0.28 | 1.82 | 2.75 | 33.87 | 9.46 | 6.5 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| no-jit | Two floats were asked for by two comparisons with a constant in memory. Now the float unit answers for both: what is no float gives no number, and so does the result. The copies of the rest that fused steps held for seldom ways are gone (quench 36 KB smaller), which made the room | done: 3 to 4 % fewer instructions, 3 to 5 % faster |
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
