# Havlak

Finds the loops of a control flow graph.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Sets joined and found | `UnionFindNode:find_set` | `union-find` |
| A hash map written in Lua, keys are objects | `Dictionary:at`, `at_put` | `hash-buckets` |
| Growing lists | `Vector:append` | `vector-append` |
| Walk in depth first | `HavlakLoopFinder:do_dfs` | none yet |

## Numbers

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5, LuaJIT without JIT | 1302.7 / 5878.9 | 4.51 + | 0.45 + | 44980 / 74368 | 0.60 + |
| default | LuaJIT | 610.5 / 4659.3 | 7.63 + | 0.43 + | 47408 / 101952 | 0.47 + |
| aot | C++ -O3 | 106.2 / 119.6 | 1.13 - | 0.20 + | 19968 / 8776 | 2.28 - |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `union-find` | 3.38 | 10.44 | 25.17 | 131.28 | 14.53 | 3.1 |
| `hash-buckets` | 3.26 | 6.89 | 44.90 | 132.64 | 71.56 | 2.1 |
| `vector-append` | 0.56 | 2.16 | 4.25 | 11.79 | 4.90 | 3.9 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | The hash map takes 3x of C | open, cause to be worked out |
| aot | Sets joined and found take 3.5x of C, a growing list 4x | open, cause to be worked out |
| aot | Memory is about three times what is alive, since the collector copies | open |
