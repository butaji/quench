# Havlak

Finds the loops of a control flow graph.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Sets joined and found | `UnionFindNode:find_set` | `union-find` |
| A hash map written in Lua, keys are objects | `Dictionary:at`, `at_put` | `hash-buckets` |
| Growing lists | `Vector:append` | `vector-append` |
| Capacity growth with the stock array helper and append method | `Vector:append`, `alloc_array` | `vector-growth-call` |
| First/last index movement | `Vector:append`, `remove_first` | `vector-fields` |
| Dense list element reads | `Vector:each`, `has_some` | `vector-read` |
| Walk in depth first | `HavlakLoopFinder:do_dfs` | `depth-walk` |
| A number into a small set | `Set:add`, `Set:contains` | `small-sets` |
| A number into a published ten-slot set | `Set.new`, `Vector.new(10)`, `Set:add` | `small-sets-eager` |
| Back edge or not | `HavlakLoopFinder:process_edges` | `edge-kinds` |
| A map filled and written again | `Dictionary:at_put`, `resize` | `hash-insert` |
| Objects with a list of one or two | `BasicBlock.new`, `UnionFindNode.new` | `short-lists` |
| A list of what there is to do | `find_loops`, the work list | `work-list` |

## Numbers

Current Linux gate cost ratios are in [the Lua section of RICE](../RICE.md#lua-per-workload-gate-cost-ratios). The table below is historical.

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5.1, LuaJIT without JIT | 1219.1 / 5952.6 | 4.88 + | 0.45 + | 47676 / 77944 | 0.61 + |
| default | Lua 5.5.1, LuaJIT | 829.3 / 5794.4 | 6.99 + | 0.65 + | 48564 / 74524 | 0.65 + |
| aot | C++ -O3 | 105.5 / 117.1 | 1.11 - | 0.19 + | 24324 / 8632 | 2.82 - |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `union-find` | 3.15 | 7.28 | 29.90 | 130.78 | 14.59 | 2.3 |
| `hash-buckets` | 3.18 | 7.17 | 44.66 | 138.20 | 74.44 | 2.3 |
| `vector-append` | 0.55 | 2.05 | 2.78 | 11.46 | 4.89 | 3.7 |
| `depth-walk` | 7.02 | 33.14 | 36.20 | 77.86 | 47.06 | 4.7 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | The hash map takes 3x of C | open, cause to be worked out |
| aot | Sets joined and found take 3.5x of C, a growing list 4x | open, cause to be worked out |
| aot | Memory is about three times what is alive, since the collector copies | open |
| aot | The walk takes 1.7x of C (83 against 48 instructions a node). The largest groups are the frames of the recursive calls, which are saved and reloaded around each call (about 20 instructions a node), and the nil and length checks on each table read of the edge lists | open, read off `round.py --code` |


## Source and QC evidence

The source is [`havlak.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/havlak.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb` on Linux x86-64, `target/aot/havlak` was **309,264 bytes**. The AOT trace recorded 5,089 fact walks and 158 open events, with 182,693 bytes of emitted AOT text. This is compiler accounting and does not show which blocks dominate runtime.

Relevant QC paths include table/list access in [`qc/lua/lists.qc`](../../qc/lua/lists.qc), comparisons in [`qc/lua/ops.qc`](../../qc/lua/ops.qc), and function specialization in [`qc/mix/mix.qc`](../../qc/mix/mix.qc). Check whether node/edge layouts and helper targets are stable, and whether adjacency traversal retains useful bounds. Graph reachability and union-find parents vary at runtime. The existing tree probe explicitly omits rotations and graph joins in [`benches/primitives/README.md`](../../benches/primitives/README.md).

The verified short run `target/aot/havlak 1 1` printed `Havlak ok 1`. The image-wide stripped binary is call-heavy, but does not identify the loop finder. Per-kernel code inspection, timing, RSS and C++ comparison are pending.
