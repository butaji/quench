# Storage

## Workload

The source is [`bench/are-we-fast-yet/benchmarks/Lua/storage.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/storage.lua) at AWFY revision `715573ac44d5`. Its pseudo-random generator is in the bundled `som` module. `storage:benchmark` creates a random generator and recursively builds a full 4-ary tree to depth 7. Leaves carry a generated `n` value. Internal nodes carry `n = 4`. The checked result is 5,461 constructed nodes, repeated 1,000 times by the AWFY harness. The workload is primarily object creation, table field writes and recursive calls.

## Native shape and related kernels

A direct C/LLVM shape can allocate 5,461 node records per run, fill children in preorder and preserve each generated leaf value. A flat arena makes allocation cheap but changes what this benchmark measures, so compare allocator strategy explicitly. There is no exact tree-construction primitive in `bench/primitives`; `bench/primitives/chain.c` is a useful allocation-and-link comparison only. The general collector behavior is described in [`qc/rt/heap.qc`](../../qc/rt/heap.qc).

## QC and Linux evidence

At `845d5c54cb`, peak row visits were 111,980. The largest function had 124 source rows, 6,114 residual rows and 31,565 instrumented instruction bytes. The AOT trace recorded 114 fact walks and 26 open events. Printed AOT text totaled 12,290 bytes versus 2,510 bytes of default JIT text. The AOT image was 55,280 bytes.

In the baseline output directory, `./quench --no-jit awfy/storage.lua 1 1` and `./aot/storage 1 1` both printed `Storage ok 1`.

Next, specialize depth and child count, then confirm the recursive construction visits exactly 5,461 nodes while retaining each leaf's PRNG-derived value. Track allocation and collector rows separately so any native arena optimization does not get mistaken for equivalent GC work.
