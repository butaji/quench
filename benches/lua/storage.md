# Storage

A tree of small lists.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| A tree of lists | `build_tree_depth` | `tree-arrays` |
| Random sizes | `Random:next` | none yet |

## Numbers

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.4, LuaJIT without JIT | 186.9 / 774.5 | 4.14 + | 0.33 + | 1924 / 4040 | 0.48 + |
| default | LuaJIT | 42.2 / 550.1 | 13.04 + | 0.38 + | 3248 / 5368 | 0.61 + |
| aot | C++ -O3 | 11.6 / 202.3 | 17.45 + | 0.15 + | 1248 / 4256 | 0.29 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `tree-arrays` | 0.56 | 2.39 | 9.27 | 25.46 | 51.33 | 4.3 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | Lists are made one after the other in one block; C++ asks the system's allocator for each | closed, 17x of C++ |
