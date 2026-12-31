# CD

## Workload

The source is [`cd.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/cd.lua), AWFY revision `715573ac44d5`. `cd:benchmark` simulates 200 frames for the requested aircraft count. Each frame creates aircraft positions using sine and cosine, maps motions to voxels, recursively visits neighboring voxels and groups motions in red-black trees. `reduce_collision_set` keeps motion groups from candidate buckets. `handle_new_frame` tests each within-group motion pair with `Motion:find_intersection`, appends actual `Collision` records and returns that vector. The benchmark adds the collision-vector size across frames. The standard input is 250 aircraft. The hot path combines allocation, tree and vector traversal, coordinate arithmetic, recursive calls, pair tests and collision grouping.

## Native shape and related kernels

A direct C/LLVM shape needs the same per-frame positions and tree/set behavior. `sin` and `cos` are computed per frame. The loop over aircraft is pairwise by aircraft index. A flat grid can change allocation and tree costs, so it is a separate experiment. [`bench/primitives/tree.c`](../../bench/primitives/tree.c) compares tree insertion and search. [`bench/primitives/pairs.c`](../../bench/primitives/pairs.c) compares squared-distance scans. Neither includes voxel recursion, tree balancing or collision response.

## QC and Linux evidence

At `845d5c54cb` on Linux x86-64, `target/aot/cd` was **202,384 bytes**. The AOT trace recorded 3,574 fact walks and 97 open events. It reached 225 functions and emitted 92,363 bytes of AOT text. These counts describe compiler output, not runtime speed. The image-wide stripped disassembly has scalar floating operations (`mulsd=5`, `addsd=4`). Symbol-free counts do not attribute them to a specific method.

Relevant QC paths are numeric operations in [`qc/lua/ops.qc`](../../qc/lua/ops.qc), table/list access in [`qc/lua/lists.qc`](../../qc/lua/lists.qc), and generic instruction selection in [`qc/print/x86.qc`](../../qc/print/x86.qc). Inspect whether numeric coordinate kinds, voxel constants and object layouts are stable in specialized bodies. Tree contents, frame positions and bucket occupancy vary. `bench/primitives/README.md` describes the limits of the tree and pair probes.

The verified short run `target/aot/cd 1 2` printed `CD ok 1`. Two aircraft is the smallest checked input. `target/aot/cd 1 1` is not a valid check. Full timing, RSS and C++ comparison are pending.
