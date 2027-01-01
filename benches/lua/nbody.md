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
| no-jit | Lua 5.5.1, LuaJIT without JIT | 208.9 / 517.5 | 2.48 + | 0.38 + | 1176 / 2448 | 0.48 + |
| default | Lua 5.5.1, LuaJIT | 25.5 / 48.2 | 1.89 - | 0.47 + | 1412 / 2360 | 0.60 + |
| aot | C++ -O3 | 13.2 / 15.7 | 1.19 - | 0.28 + | 1176 / 3844 | 0.31 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `pair-forces` | 4.00 | 4.09 | 9.16 | 99.34 | 16.98 | 1.0 |
| `body-move` | 0.28 | 1.82 | 2.75 | 33.87 | 9.46 | 6.5 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| no-jit | Two floats were asked for by two comparisons with a constant in memory. Now the float unit answers for both: what is no float gives no number, and so does the result. The copies of the rest that fused steps held for seldom ways are gone (quench 36 KB smaller), which made the room | done: 3 to 4 % fewer instructions, 3 to 5 % faster |
| no-jit | A field read in front of arithmetic was asked for nil by itself, and the ways that find nothing held registers all through the step. Nil is no fraction either, so the one question at the end of the arithmetic answers for it too, and the other ways stand apart (`run-chain`, `found-out`) | done: `o.k = o.k - a * p.l * b` 60 to 49 instructions, 204.2M to 185.7M, 197.2 to 184.0 ms |
| aot, default | Two floats are worked out at once | closed, default 23.8 to 19.5 ms |
| default | Tags of floats in memory: a C loop over the same tagged floats takes 13.1 ms, over plain ones 10.0, ours 14.0 to 14.4 | at its bound, the start is what is left |
| default | Loops are walked twice while they are compiled. Walked once, NBody gains 3 %, and three other programs lose 2 to 5 % | tried and dropped |
| aot | The divide and the root set the pace. By hand with all ten distances first, four roots and divides at once and a body in one wide register (`benches/native/nbody-pairs.c`, same result to the bit): 11.0 ms against ours 13.1 and C++ 19.0 in the same minute. A step needs the speeds of the step before, so its length is a chain of about 110 cycles | at most about 1.7x, 2x is out of reach with exact results |
| aot | Moving a body takes 8.8x of C in time (2.5 against 0.29 ns a body). Not read off `round.py --code`: under valgrind the aot binary and the other quench modes fault on this program (reported as stack overflow), so the instruction counts are missing | open, cause not found |


## Source and QC evidence

The source is [`nbody.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/nbody.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb`, the baseline AOT projection visited 104,976 rows at its peak. The largest function had 159 source rows, 10,190 residual rows and 41,037 instrumented instruction bytes. Its AOT trace recorded 43 fact walks and 42 open events. The printed AOT text totaled 25,951 bytes, versus 2,879 bytes of default JIT text. The final AOT image was 84,480 bytes.

In the baseline output directory, `./quench --no-jit awfy/nbody.lua 1 1` and `./aot/nbody 1 1` both printed `NBody ok 1`.

Next, specialize the five-body pair traversal and show that the compiled path keeps the ten unordered pairs while eliminating table length and method lookup work. Check emitted rows and code in `target/nbody-aot.trace` against the dynamic-loop baseline.
