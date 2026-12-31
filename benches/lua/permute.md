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
| no-jit | Lua 5.5, LuaJIT without JIT | 281.9 / 596.3 | 2.12 + | 0.38 + | 1248 / 2376 | 0.53 + |
| default | LuaJIT | 16.2 / 37.6 | 2.32 + | 0.43 + | 1796 / 2772 | 0.65 + |
| aot | C++ -O3 | 8.3 / 24.2 | 2.92 + | 0.20 + | 1248 / 3816 | 0.33 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `swap-recursion` | 2.23 | 1.10 | 2.16 | 38.26 | 3.79 | 0.5 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | None found: 0.6x of the time of C | closed |
