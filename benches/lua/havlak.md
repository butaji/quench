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
| no-jit | Lua 5.4, LuaJIT without JIT | 761.6 / 4390.0 | 5.76 + | 0.37 + | 44988 / 64256 | 0.70 + |
| default | LuaJIT | 437.5 / 4878.5 | 11.15 + | 0.39 + | 47132 / 102132 | 0.46 + |
| aot | C++ -O3 | 73.8 / 85.4 | 1.16 - | 0.17 + | 19976 / 8804 | 2.27 - |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `union-find` | 2.14 | 7.40 | 20.61 | 85.65 | 10.21 | 3.5 |
| `hash-buckets` | 1.46 | 4.47 | 29.56 | 92.30 | 52.79 | 3.1 |
| `vector-append` | 0.38 | 1.53 | 2.68 | 8.08 | 3.21 | 4.0 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | The hash map takes 3x of C | open, cause to be worked out |
| aot | Sets joined and found take 3.5x of C, a growing list 4x | open, cause to be worked out |
| aot | Memory is about three times what is alive, since the collector copies | open |
