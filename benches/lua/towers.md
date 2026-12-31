# Towers

## Workload

The source is [`bench/are-we-fast-yet/benchmarks/Lua/towers.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/towers.lua) at AWFY revision `715573ac44d5`.
`towers:benchmark` creates three pile heads, pushes 13 linked disk records onto the first pile, then calls `move_disks(13, 1, 2)`. The recursive Hanoi traversal performs 8,191 moves; each move pops the source top, validates and pushes it to a destination, then increments the move count. The AWFY outer count is 600.

## Native shape and related kernels

A direct C/LLVM shape keeps three pile-head pointers and 13 disk records with `size` and `next` fields. Recursive `move_disks` calls can be specialized by the disk count, while push/pop preserve the mutation and legality check. [`bench/primitives/chain.c`](../../bench/primitives/chain.c) exercises a similar pop-and-push link update, but Towers includes recursive ordering and the disk-size invariant.

## QC and Linux evidence

At `845d5c54cb`, peak row visits were 13,281. The largest function had 106 source rows, 1,455 residual rows and 6,262 instrumented instruction bytes. The AOT trace recorded 128 fact walks and 31 open events. Printed AOT text totaled 18,257 bytes versus 7,490 bytes of default JIT text. The AOT image was 59,632 bytes.

In the baseline output directory, `./quench --no-jit awfy/towers.lua 1 100` and `./aot/towers 1 100` both printed `Towers ok 1`.

Next, specialize `move_disks` across disk counts 13 through 1, preserve the three pile identities and prove the disk-size guard stays valid after each pop/push. The emitted move counter should still reach 8,191.
