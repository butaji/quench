# Bounce

## Workload

The source is [`bounce.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/bounce.lua), AWFY revision `715573ac44d5`. The entry `bounce:benchmark` creates 100 balls from a deterministic LCG and advances them for 50 passes. `Ball:bounce` updates x and y by velocity, clamps each coordinate to 0 or 500, flips the corresponding velocity sign at a wall, and reports whether it bounced. One invocation performs 5,000 ball updates. The full input repeats the invocation 1,500 times, for 7.5 million ball updates. Its cost centers on field loads and stores, integer addition and comparisons, branches and method calls.

## Native shape and related kernels

A direct C/LLVM shape uses an array of 100 ball records, an outer pass loop and an inner ball loop. Keep x, y and velocities in local scalar variables for one update, then store them back. Branches implement the clamps and hit count. The closest existing probe is [`bench/awfy/bounce-primitives.lua`](../../bench/awfy/bounce-primitives.lua), which separately times bounds checks, LCG, list access, field updates, method calls and allocation. [`bench/primitives/pairs.c`](../../bench/primitives/pairs.c) is unrelated to this benchmark's update loop.

## QC and Linux evidence

At `845d5c54cb` on Linux x86-64, the AOT image was **54,640 bytes**. The generated artifact is `target/aot/bounce`. The AOT trace recorded 38 fact walks and 22 open events. The largest instrumented function had 124 source rows and 31,565 instruction bytes. These are compiler counts, not runtime costs.

Relevant shared paths include numeric operations in [`qc/lua/ops.qc`](../../qc/lua/ops.qc), table/list access in [`qc/lua/lists.qc`](../../qc/lua/lists.qc), and branch and call emission in [`qc/print/x86.qc`](../../qc/print/x86.qc). Facts to inspect in the generated body include numeric kinds for the ball fields, a stable method target, and whether the fixed list extent is carried into the loop. The field values change every pass.

The verified short run `target/aot/bounce 1 1` printed `Bounce ok 1`. Image disassembly includes integer multiply instructions and calls, but the image has no symbols, so those instructions cannot be assigned to `Ball:bounce`. Per-kernel block inspection and Lua/C++ timing and RSS comparisons remain pending.
