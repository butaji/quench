# CD

Simulated aircraft: finds collisions with a grid of cells and red-black trees.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Search in a balanced tree | `RedBlackTree:find_node` | `tree-lookup` |
| Insert, remove and turn in the tree | `RedBlackTree:put`, `remove` | `tree-update` |
| Vectors, each a new object | `Vector2D`, `Vector3D` | `vector-alloc` |
| Growing lists | `Vector:append` | `vector-append` |
| Cells of the grid, looked for in a tree | `CollisionDetector:put_into_map` | `tree-lookup` |

## Numbers

Current Linux gate cost ratios are in [the Lua section of RICE](../RICE.md#lua-per-workload-gate-cost-ratios). The table below is historical.

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5.1, LuaJIT without JIT | 612.4 / 1614.6 | 2.64 + | 0.32 + | 3008 / 6748 | 0.45 + |
| default | LuaJIT | 269.0 / 1273.0 | 4.73 + | 0.45 + | 5164 / 12972 | 0.40 + |
| aot | C++ -O3 | 36.4 / 41.5 | 1.14 - | 0.19 + | 1240 / 4408 | 0.28 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `tree-lookup` | 36.74 | 35.19 | 422.06 | 727.71 | 237.43 | 1.0 |
| `tree-update` | 18.18 | 19.85 | 253.66 | 335.73 | 973.49 | 1.1 |
| `vector-alloc` | 2.43 | 15.27 | 16.56 | 114.35 | 2.46 | 6.3 |
| `vector-append` | 0.55 | 2.05 | 2.78 | 11.46 | 4.89 | 3.7 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | A sum and a product of vectors: 95 instructions against 5 in C, which needs no objects for them. The header of a new object was written through its bare address, so its flags are asked for again (10 instructions). Written as the object: 95 to 83, Storage aot -3.8 % instructions, but CD +3.4 % and DeltaBlue +4 %, since more objects live through each collection (cause open). Known under both names in mix: wrong results with coroutines. Both dropped | open: an object that nobody keeps, the table of the class behind each method |
| aot, default | A growing list: 34 instructions an element against 10 in C. Growing is written as a seldom way, and it stayed one where the place was known to be the end, so the loop kept its count in memory. Mix now makes it a usual way there: 30 in aot, 42 instead of 65 in default | open: is the list watched, has it room, the count cut to 32 bits, two jumps a round |
| aot | Insert and remove take 1.7x of C (183 against 111 instructions a step). The largest groups are the nil tests on every node reference, and the colour kept as a pointer to a string that is stored on each change, where C stores one bit | open, read off `round.py --code` |


## Source and QC evidence

The source is [`cd.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/cd.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb` on Linux x86-64, `target/aot/cd` was **202,384 bytes**. The AOT trace recorded 3,574 fact walks and 97 open events. It reached 225 functions and emitted 92,363 bytes of AOT text. These counts describe compiler output, not runtime speed. The image-wide stripped disassembly has scalar floating operations (`mulsd=5`, `addsd=4`). Symbol-free counts do not attribute them to a specific method.

Relevant QC paths are numeric operations in [`qc/lua/ops.qc`](../../qc/lua/ops.qc), table/list access in [`qc/lua/lists.qc`](../../qc/lua/lists.qc), and generic instruction selection in [`qc/print/x86.qc`](../../qc/print/x86.qc). Inspect whether numeric coordinate kinds, voxel constants and object layouts are stable in specialized bodies. Tree contents, frame positions and bucket occupancy vary. `benches/primitives/README.md` describes the limits of the tree and pair probes.

The verified short run `target/aot/cd 1 2` printed `CD ok 1`. Two aircraft is the smallest checked input. `target/aot/cd 1 1` is not a valid check. Full timing, RSS and C++ comparison are pending.
