# CD

Simulated aircraft: finds collisions with a grid of cells and red-black trees.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Search in a balanced tree | `RedBlackTree:find_node` | `tree-lookup` |
| Insert, remove and turn in the tree | `RedBlackTree:put`, `remove` | none yet |
| Vectors, each a new object | `Vector2D`, `Vector3D` | `vector-alloc` |
| Growing lists | `Vector:append` | `vector-append` |
| Cells of the grid, looked for in a tree | `CollisionDetector:put_into_map` | `tree-lookup` |

## Numbers

<!-- numbers -->
Historical Linux sample. Its no-JIT comparison used Lua 5.4 and LuaJIT without JIT. Refresh this table with Lua 5.5 using `bench/awfy/board.py` and `benches/fill.py` before treating it as current. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.4, LuaJIT without JIT | 586.1 / 1265.9 | 2.16 + | 0.38 + | 2836 / 5900 | 0.48 + |
| default | LuaJIT | 197.8 / 1075.2 | 5.43 + | 0.40 + | 5032 / 12916 | 0.39 + |
| aot | C++ -O3 | 28.6 / 30.8 | 1.08 - | 0.21 + | 1312 / 4512 | 0.29 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `tree-lookup` | 26.86 | 25.37 | 277.11 | 503.40 | 162.32 | 0.9 |
| `vector-alloc` | 1.49 | 4.53 | 11.37 | 78.55 | 1.53 | 3.0 |
| `vector-append` | 0.38 | 1.53 | 2.68 | 8.08 | 3.21 | 4.0 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | A sum and a product of vectors take 3x of C, which needs no objects for them | open, cause to be worked out |
| aot | A growing list takes 4x of C | open, cause to be worked out |


## Source and QC evidence

The source is [`cd.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/cd.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb` on Linux x86-64, `target/aot/cd` was **202,384 bytes**. The AOT trace recorded 3,574 fact walks and 97 open events. It reached 225 functions and emitted 92,363 bytes of AOT text. These counts describe compiler output, not runtime speed. The image-wide stripped disassembly has scalar floating operations (`mulsd=5`, `addsd=4`). Symbol-free counts do not attribute them to a specific method.

Relevant QC paths are numeric operations in [`qc/lua/ops.qc`](../../qc/lua/ops.qc), table/list access in [`qc/lua/lists.qc`](../../qc/lua/lists.qc), and generic instruction selection in [`qc/print/x86.qc`](../../qc/print/x86.qc). Inspect whether numeric coordinate kinds, voxel constants and object layouts are stable in specialized bodies. Tree contents, frame positions and bucket occupancy vary. `bench/primitives/README.md` describes the limits of the tree and pair probes.

The verified short run `target/aot/cd 1 2` printed `CD ok 1`. Two aircraft is the smallest checked input. `target/aot/cd 1 1` is not a valid check. Full timing, RSS and C++ comparison are pending.
