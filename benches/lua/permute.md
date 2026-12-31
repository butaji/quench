# Permute

All orders of six numbers, by swaps and calls of itself.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Swaps and calls | `permute` | `swap-recursion` |

## Numbers

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.4, LuaJIT without JIT | 200.3 / 422.8 | 2.11 + | 0.29 + | 1248 / 2740 | 0.46 + |
| default | LuaJIT | 11.7 / 34.9 | 2.97 + | 0.28 + | 1864 / 2844 | 0.66 + |
| aot | C++ -O3 | 5.2 / 17.8 | 3.43 + | 0.15 + | 1312 / 3980 | 0.33 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `swap-recursion` | 1.54 | 0.94 | 1.77 | 29.14 | 2.89 | 0.6 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | None found: 0.6x of the time of C | closed |
