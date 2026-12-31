# Mandelbrot

Counts the points of the Mandelbrot set.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Orbit of one point | inner loop | `orbit` |
| Bits put together to bytes | second loop | none yet |

## Numbers

<!-- numbers -->
Historical Linux sample. Its no-JIT comparison used Lua 5.4 and LuaJIT without JIT. Refresh this table with Lua 5.5 using `bench/awfy/board.py` and `benches/fill.py` before treating it as current. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.4, LuaJIT without JIT | 90.9 / 144.9 | 1.59 - | 0.31 + | 1312 / 2672 | 0.49 + |
| default | LuaJIT | 14.4 / 34.2 | 2.39 + | 0.31 + | 1840 / 2688 | 0.68 + |
| aot | C++ -O3 | 10.4 / 33.7 | 3.25 + | 0.16 + | 1248 / 3968 | 0.31 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `orbit` | 57.51 | 58.41 | 59.57 | 350.21 | 65.58 | 1.0 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot, default | Four points are worked out at once in wide registers | closed, 3.2x of C++ |
| no-jit | The interpreter goes round once per operation, and each float is taken out of its tag and put back | open |


## Source and QC evidence

The source is [`mandelbrot.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/mandelbrot.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb` on Linux x86-64, `target/aot/mandelbrot` was **64,320 bytes**. The AOT trace recorded 11 fact walks and 15 open events, with 19,236 bytes of emitted AOT text. The image-wide stripped disassembly contains `mulsd` and `addsd` instructions (6 and 10 respectively), consistent with floating arithmetic. Without symbols, those counts are not attributable exclusively to the recurrence.

Floating operations and numeric specialization use [`qc/lua/ops.qc`](../../qc/lua/ops.qc), [`qc/mix/mix.qc`](../../qc/mix/mix.qc) and [`qc/print/x86.qc`](../../qc/print/x86.qc). Inspect whether recurrence values retain floating kinds, constants 2.0 and 4.0 remain known, and the escape condition remains in the loop. Pixel coordinates and escape counts vary at runtime.

The verified short run `target/aot/mandelbrot 1 1` printed `Mandelbrot ok 1`. A named recurrence-body disassembly and Linux timing, RSS and C++ comparison are pending.
