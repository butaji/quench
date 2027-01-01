# Storage

A tree of small lists.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| A tree of lists | `build_tree_depth` | `tree-arrays` |
| Random sizes | `Random:next` | none yet |

## Numbers

Current Linux gate cost ratios are in [the Lua section of RICE](../RICE.md#lua-per-workload-gate-cost-ratios). The table below is historical.

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5.1, LuaJIT without JIT | 271.0 / 1110.3 | 4.10 + | 0.48 + | 2148 / 4248 | 0.51 + |
| default | Lua 5.5.1, LuaJIT | 44.2 / 802.2 | 18.15 + | 0.55 + | 2332 / 4252 | 0.55 + |
| aot | C++ -O3 | 18.9 / 268.5 | 14.21 + | 0.22 + | 1176 / 4104 | 0.29 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `tree-arrays` | 1.44 | 5.07 | 12.38 | 37.14 | 65.89 | 3.5 |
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
