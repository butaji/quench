// The address space a region allocator reserves up front: the kernel backs it only as it is
// touched. One definition, included by `quench-alloc` and by the AOT replay support
// (`quench/src/aot/replay_support/arena.rs`), which is compiled standalone and cannot depend
// on this crate.
const REGION_BYTES: usize = 1 << 36;
