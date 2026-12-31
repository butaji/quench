# NBody

## Workload

The source is [`bench/are-we-fast-yet/benchmarks/Lua/nbody.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/nbody.lua) at AWFY revision `715573ac44d5`.
The entry is `nbody:inner_benchmark_loop` (line 167). It creates five bodies, advances the system by `dt = 0.01` for 250,000 steps, and checks the final energy. The hot work is `NBodySystem:advance` (line 106). For each unordered body pair it computes the distance and updates both velocities, then updates positions. `energy` (line 138) supplies the result check. The fixed five-body shape means ten pair interactions per step, and pair updates depend on prior velocity writes.

## Native shape and related kernels

A direct C/LLVM shape is a fixed array of five body records, a triangular pair loop with scalar `dx/dy/dz`, squared distance and `sqrt`, followed by a five-element position loop. LLVM can inline the tiny accessors and keep body fields in registers, but must preserve pair ordering and IEEE double behavior. [`bench/primitives/pairs.c`](../../bench/primitives/pairs.c) is a useful pair-loop layout analogue. [`bench/primitives/orbit.c`](../../bench/primitives/orbit.c) shows a scalar floating-point recurrence. Neither reproduces NBody's gravitational update.

## QC and Linux evidence

At `845d5c54cb`, the baseline AOT projection visited 104,976 rows at its peak. The largest function had 159 source rows, 10,190 residual rows and 41,037 instrumented instruction bytes. Its AOT trace recorded 43 fact walks and 42 open events. The printed AOT text totaled 25,951 bytes, versus 2,879 bytes of default JIT text. The final AOT image was 84,480 bytes.

In the baseline output directory, `./quench --no-jit awfy/nbody.lua 1 1` and `./aot/nbody 1 1` both printed `NBody ok 1`.

Next, specialize the five-body pair traversal and show that the compiled path keeps the ten unordered pairs while eliminating table length and method lookup work. Check emitted rows and code in `target/nbody-aot.trace` against the dynamic-loop baseline.
