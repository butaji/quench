# Queens

## Workload

The source is [`bench/are-we-fast-yet/benchmarks/Lua/queens.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/queens.lua) at AWFY revision `715573ac44d5`.
`queens:benchmark` calls `queens` ten times. Each call initializes occupancy arrays for rows and both diagonal families, then `place_queen` recursively tries rows for each of eight columns. `get_row_column` checks the three occupancy arrays; `set_row_column` marks and backtracks. The AWFY outer count is 1,000.

## Native shape and related kernels

A direct C/LLVM shape uses three fixed boolean arrays (8 rows and 15 positions per diagonal), an eight-entry placement array, and a recursive column search. Three integer bitmasks are also a valid representation if they preserve the same search and success result. [`bench/primitives/search.c`](../../bench/primitives/search.c) implements bitmask backtracking and counts solutions. AWFY instead returns on its first solution, so the primitive is an analogue, not an equivalent benchmark.

## QC and Linux evidence

At `845d5c54cb`, the AOT trace recorded 144 fact walks and 29 open events. Peak row visits were 33,482. The largest function had 55 source rows, 1,431 residual rows and 7,200 instrumented instruction bytes. AOT printed 30,812 text bytes versus 5,633 bytes of default JIT text. The AOT image was 72,688 bytes.

In the baseline output directory, `./quench --no-jit awfy/queens.lua 1 1` and `./aot/queens 1 1` both printed `Queens ok 1`.

Next, keep column `c` in 1 through 8 and prove diagonal indices `c + r` and `c - r + 8` stay in 2 through 16 and 1 through 15. Confirm the emitted search has no generic array bounds or method-dispatch path for those accesses.
