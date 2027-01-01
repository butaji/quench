# Storage

A tree of small lists.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| A tree of lists | `build_tree_depth` | `tree-arrays` |
| Random leaf sizes | `Random:next`, leaf `{n = ...}` | `leaf-sizes` |

## Numbers

Current Linux gate cost ratios are in [the Lua section of RICE](../RICE.md#lua-per-workload-gate-cost-ratios). The table below is historical.

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5.1, LuaJIT without JIT | 280.4 / 1120.1 | 3.99 + | 0.49 + | 1780 / 4272 | 0.42 + |
| default | Lua 5.5.1, LuaJIT | 45.0 / 750.3 | 16.67 + | 0.55 + | 2256 / 4264 | 0.53 + |
| aot | C++ -O3 | 18.5 / 262.1 | 14.17 + | 0.18 + | 1240 / 4112 | 0.30 + |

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

The [leaf-size probe](../primitives/storage-set-allocation.md) now isolates all 4,096 PRNG-sized leaf records per tree. The C control uses a typed contiguous array; its printed checksum includes all leaf sizes and the final generator state.
