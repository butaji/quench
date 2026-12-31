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
| no-jit | Lua 5.5, LuaJIT without JIT | 339.2 / 1818.3 | 5.36 + | 0.44 + | 1932 / 4232 | 0.46 + |
| default | LuaJIT | 60.1 / 940.1 | 15.64 + | 0.43 + | 3284 / 5316 | 0.62 + |
| aot | C++ -O3 | 19.1 / 302.1 | 15.82 + | 0.19 + | 1248 / 4220 | 0.30 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `tree-arrays` | 1.42 | 5.14 | 11.78 | 36.99 | 124.01 | 3.6 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | Lists are made one after the other in one block; C++ asks the system's allocator for each | closed, 17x of C++ |
