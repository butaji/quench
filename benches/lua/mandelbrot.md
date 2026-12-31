# Mandelbrot

## Workload

The sources are [`mandelbrot.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/mandelbrot.lua) and [`mandelbrot-fn-53.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/mandelbrot-fn-53.lua), AWFY revision `715573ac44d5`. The entry selects the Lua 5.3+ implementation and computes the image at the requested size. For each pixel, the kernel maps x/y to a complex coordinate, iterates `z = z² + c` up to 50 times, exits when the squared magnitude exceeds 4, then packs escape bits into bytes. The standard image size is **500**. Floating recurrence and the escape branch dominate.

## Native shape and related kernels

A direct C/LLVM shape uses nested row/column loops, scalar double variables for the recurrence, and a bit accumulator for the output. Preserve the loop-carried recurrence and early exit. The varying escape count prevents treating the inner loop as a fixed trip. [`bench/primitives/orbit.c`](../../bench/primitives/orbit.c) is the closest probe. It uses the same 50-step escape check but samples different coordinates and omits image-wide packing.

## QC and Linux evidence

At `845d5c54cb` on Linux x86-64, `target/aot/mandelbrot` was **64,320 bytes**. The AOT trace recorded 11 fact walks and 15 open events, with 19,236 bytes of emitted AOT text. The image-wide stripped disassembly contains `mulsd` and `addsd` instructions (6 and 10 respectively), consistent with floating arithmetic. Without symbols, those counts are not attributable exclusively to the recurrence.

Floating operations and numeric specialization use [`qc/lua/ops.qc`](../../qc/lua/ops.qc), [`qc/mix/mix.qc`](../../qc/mix/mix.qc) and [`qc/print/x86.qc`](../../qc/print/x86.qc). Inspect whether recurrence values retain floating kinds, constants 2.0 and 4.0 remain known, and the escape condition remains in the loop. Pixel coordinates and escape counts vary at runtime.

The verified short run `target/aot/mandelbrot 1 1` printed `Mandelbrot ok 1`. A named recurrence-body disassembly and Linux timing, RSS and C++ comparison are pending.
