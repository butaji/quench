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
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5, LuaJIT without JIT | 768.5 / 1851.3 | 2.41 + | 0.61 + | 2844 / 6672 | 0.43 + |
| default | LuaJIT | 281.9 / 1377.3 | 4.89 + | 0.47 + | 4868 / 13064 | 0.37 + |
| aot | C++ -O3 | 38.9 / 47.3 | 1.22 - | 0.19 + | 1248 / 4488 | 0.28 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `tree-lookup` | 36.70 | 36.86 | 386.31 | 708.69 | 230.57 | 1.0 |
| `vector-alloc` | 2.42 | 6.59 | 16.87 | 111.36 | 2.46 | 2.7 |
| `vector-append` | 0.56 | 2.16 | 4.25 | 11.79 | 4.90 | 3.9 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | A sum and a product of vectors take 3x of C, which needs no objects for them | open, cause to be worked out |
| aot | A growing list takes 4x of C | open, cause to be worked out |
