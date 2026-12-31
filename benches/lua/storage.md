# Storage

A tree of small lists.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| A tree of lists | `build_tree_depth` | `tree-arrays` |
| Random sizes | `Random:next` | none yet |

## Numbers

<!-- numbers -->
Historical Linux sample. Its no-JIT comparison used Lua 5.4 and LuaJIT without JIT. Refresh this table with Lua 5.5 using `bench/awfy/board.py` and `benches/fill.py` before treating it as current. A goal that is met has a +.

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


## Source and QC evidence

The source is [`storage.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/storage.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb`, peak row visits were 111,980. The largest function had 124 source rows, 6,114 residual rows and 31,565 instrumented instruction bytes. The AOT trace recorded 114 fact walks and 26 open events. Printed AOT text totaled 12,290 bytes versus 2,510 bytes of default JIT text. The AOT image was 55,280 bytes.

In the baseline output directory, `./quench --no-jit awfy/storage.lua 1 1` and `./aot/storage 1 1` both printed `Storage ok 1`.

Next, specialize depth and child count, then confirm the recursive construction visits exactly 5,461 nodes while retaining each leaf's PRNG-derived value. Track allocation and collector rows separately so any native arena optimization does not get mistaken for equivalent GC work.
