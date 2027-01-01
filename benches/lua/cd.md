# CD

Simulated aircraft: finds collisions with a grid of cells and red-black trees.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Search in a balanced tree | `RedBlackTree:find_node` | `tree-lookup` |
| Insert, remove and turn in the tree | `RedBlackTree:put`, `remove` | `tree-update` |
| One-coordinate vector evolution, with only `x` observed | `Vector3D` | `vector-alloc` |
| Full vector construction, plus, scale and dot | `Vector3D` | `vector-class` |
| Growing lists | `Vector:append` | `vector-append` |
| Capacity growth with the stock array helper and append method | `Vector:append`, `alloc_array` | `vector-growth-call` |
| First/last index movement | `Vector:append`, `remove_first` | `vector-fields` |
| Dense list element reads | `Vector:each`, `has_some` | `vector-read` |
| Cells of the grid, looked for in a tree | `CollisionDetector:put_into_map` | `tree-lookup` |
| Does a way touch a cell of the grid | `CollisionDetector:is_in_voxel` | `voxel-question` |
| Cells in a tree, found by a point | `Vector2D:compare_to`, `RedBlackTree:get`, `put` | `pair-keys` |

## Numbers

Current Linux gate cost ratios are in [the Lua section of RICE](../RICE.md#lua-per-workload-gate-cost-ratios). The table below is historical.

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5.1, LuaJIT without JIT | 687.8 / 1714.3 | 2.49 + | 0.52 + | 3464 / 6688 | 0.52 + |
| default | Lua 5.5.1, LuaJIT | 260.1 / 1441.5 | 5.54 + | 0.56 + | 4540 / 6676 | 0.68 + |
| aot | C++ -O3 | 35.4 / 42.7 | 1.21 - | 0.18 + | 1176 / 4396 | 0.27 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `tree-lookup` | 36.74 | 35.19 | 422.06 | 727.71 | 237.43 | 1.0 |
| `tree-update` | 18.18 | 19.85 | 253.66 | 335.73 | 973.49 | 1.1 |
| `vector-alloc` | 2.43 | 15.27 | 16.56 | 114.35 | 2.46 | 6.3 |
| `vector-append` | 0.55 | 2.05 | 2.78 | 11.46 | 4.89 | 3.7 |
<!-- end -->

## Vector construction probes

`vector-alloc.lua` is a separate one-coordinate observation: it evolves
three-field vectors but prints only `x`, so C removes the unobserved `y` and
`z` work. `vector-class.lua` mirrors the JS `vector-class.js` workload and
uses the full three-coordinate `Vector3D` with add, scale and dot. Both
languages use the same `vector-class.c` checksum. At 100,000 rounds, C, Lua,
and JS each print `13,847,378` for `vector-class`.
The work guard generator keeps its normal auto-sized 10,000-round Lua case
(`2,218,277` Quench instructions, `289,570` C instructions, answer
`1,259,985`); I did not hand-edit that generated row.

The exact c41 baseline `round.py --code` slopes, in instructions per round,
were:

| Probe | C | Lua AOT | Lua default | Lua no-JIT | JS AOT | JS default | JS no-JIT |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `vector-alloc.lua` | 5.00 | 95.71 | 253.54 | 1357.74 | — | — | — |
| `vector-class.lua` / `.js` | 15.00 | 123.81 | 306.60 | 1664.09 | 72.71 | 382.45 | 1702.60 |

These are measurements of `c41b778c40`, before upstream `96045a18c7` added
float folding. They record the baseline for this primitive comparison; the
newer compiler needs a fresh measurement before using these numbers to judge
a later optimization.

`round.py --code` shows why the gap remains. The C loop is 15 instructions
per round: three adds, three multiplies for scaling, three multiplies and two
adds for the dot product, one sum add, and the loop counter/branch. Lua AOT's
hot trace has 123.81 instructions per round. Each of the two new vectors per
round needs a bump-pointer capacity check and object/header/field stores. The
trace also retains layout and nil checks before reading the vector fields.
Those object and checked-field operations are absent from the C register loop.

I tested small shared-scope changes to `field-get` / `field-set`, `lua-table`,
`table-with-both`, `js-linked`, `meta-set`, and `js-settled`. None reduced
AOT or default instructions on the relevant probe. `lua-table` ahead added
34 no-JIT instructions to `vector-alloc`, `meta-set` ahead added 12, and
`js-linked` ahead added 24 no-JIT instructions to JS `vector-class`. I
reverted these changes. The scope edits did not remove the allocation and
checked-field work visible in the hot trace.

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | A fifth of the instructions copied what is alive, about 200 KB, again and again. Who collects often now waits longer, up to four times its budget, and earns that after fewer collections | done: 36.0 to 32.3 ms, peak memory 904 to 1,044 KB |
| aot | `isInVoxel` takes a quarter of the time: four divides, one after another, by two divisors | open, two or four at once would do |
| aot | A sum and a product of vectors: 95 instructions against 5 in C, which needs no objects for them. The header of a new object was written through its bare address, so its flags are asked for again (10 instructions). Written as the object: 95 to 83, Storage aot -3.8 % instructions, but CD +3.4 % and DeltaBlue +4 %, since more objects live through each collection (cause open). Known under both names in mix: wrong results with coroutines. Both dropped | open: an object that nobody keeps, the table of the class behind each method |
| aot, default | A growing list: 34 instructions an element against 10 in C. Growing is written as a seldom way, and it stayed one where the place was known to be the end, so the loop kept its count in memory. Mix now makes it a usual way there: 30 in aot, 42 instead of 65 in default | open: is the list watched, has it room, the count cut to 32 bits, two jumps a round |
| aot | Insert and remove take 1.7x of C (183 against 111 instructions a step). The largest groups are the nil tests on every node reference, and the colour kept as a pointer to a string that is stored on each change, where C stores one bit | open, read off `round.py --code` |


## Source and QC evidence

The source is [`cd.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/cd.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb` on Linux x86-64, `target/aot/cd` was **202,384 bytes**. The AOT trace recorded 3,574 fact walks and 97 open events. It reached 225 functions and emitted 92,363 bytes of AOT text. These counts describe compiler output, not runtime speed. The image-wide stripped disassembly has scalar floating operations (`mulsd=5`, `addsd=4`). Symbol-free counts do not attribute them to a specific method.

Relevant QC paths are numeric operations in [`qc/lua/ops.qc`](../../qc/lua/ops.qc), table/list access in [`qc/lua/lists.qc`](../../qc/lua/lists.qc), and generic instruction selection in [`qc/print/x86.qc`](../../qc/print/x86.qc). Inspect whether numeric coordinate kinds, voxel constants and object layouts are stable in specialized bodies. Tree contents, frame positions and bucket occupancy vary. `benches/primitives/README.md` describes the limits of the tree and pair probes.

The verified short run `target/aot/cd 1 2` printed `CD ok 1`. Two aircraft is the smallest checked input. `target/aot/cd 1 1` is not a valid check. Full timing, RSS and C++ comparison are pending.
