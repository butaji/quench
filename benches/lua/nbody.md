# NBody

Forces and movement of five bodies.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Forces of each pair | `NBodySystem:advance`, inner loop | `pair-forces` |
| Movement of each body | `NBodySystem:advance`, second loop | none yet |

## Numbers

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5, LuaJIT without JIT | 288.4 / 382.9 | 1.33 - | 0.43 + | 1248 / 2432 | 0.51 + |
| default | LuaJIT | 27.1 / 51.7 | 1.91 - | 0.38 + | 1864 / 2784 | 0.67 + |
| aot | C++ -O3 | 14.1 / 16.7 | 1.18 - | 0.19 + | 1248 / 3808 | 0.33 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `pair-forces` | 3.93 | 4.76 | 9.12 | 94.09 | 16.40 | 1.2 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot, default | Two floats are worked out at once | closed, default 23.8 to 19.5 ms |
| default | Tags of floats in memory: a C loop over the same tagged floats takes 13.1 ms, over plain ones 10.0, ours 14.0 to 14.4 | at its bound, the start is what is left |
| default | Loops are walked twice while they are compiled. Walked once, NBody gains 3 %, and three other programs lose 2 to 5 % | tried and dropped |
| aot | The divide and the root set the pace of the loop | open, about 1.4x of C++ by hand |
