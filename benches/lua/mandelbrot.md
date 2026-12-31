# Mandelbrot

Counts the points of the Mandelbrot set.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Orbit of one point | inner loop | `orbit` |
| Bits put together to bytes | second loop | `bits-to-bytes` |

## Numbers

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5.1, LuaJIT without JIT | 134.4 / 197.3 | 1.47 - | 0.45 + | 1248 / 2376 | 0.53 + |
| default | LuaJIT | 22.3 / 48.9 | 2.19 + | 0.40 + | 1832 / 2600 | 0.70 + |
| aot | C++ -O3 | 14.9 / 49.3 | 3.31 + | 0.23 + | 1176 / 3816 | 0.31 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `orbit` | 85.76 | 87.99 | 89.04 | 512.74 | 101.50 | 1.0 |
| `bits-to-bytes` | 0.67 | 1.51 | 1.54 | 13.84 | 2.82 | 2.3 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot, default | Four points are worked out at once in wide registers | closed, 3.2x of C++ |
| no-jit | The interpreter goes round once per operation, and each float is taken out of its tag and put back | open |
| aot | Putting the bits into bytes takes 1.5x of C (20 against 13 instructions a bit). The largest group is the read of each escape from its table, with a nil test and a bounds test (about 4 instructions a bit), then the tagged-integer adjustments of the shift and add (2 to 3) | open, read off `round.py --code` |


## Source and QC evidence

The source is [`mandelbrot.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/mandelbrot.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb` on Linux x86-64, `target/aot/mandelbrot` was **64,320 bytes**. The AOT trace recorded 11 fact walks and 15 open events, with 19,236 bytes of emitted AOT text. The image-wide stripped disassembly contains `mulsd` and `addsd` instructions (6 and 10 respectively), consistent with floating arithmetic. Without symbols, those counts are not attributable exclusively to the recurrence.

Floating operations and numeric specialization use [`qc/lua/ops.qc`](../../qc/lua/ops.qc), [`qc/mix/mix.qc`](../../qc/mix/mix.qc) and [`qc/print/x86.qc`](../../qc/print/x86.qc). Inspect whether recurrence values retain floating kinds, constants 2.0 and 4.0 remain known, and the escape condition remains in the loop. Pixel coordinates and escape counts vary at runtime.

The verified short run `target/aot/mandelbrot 1 1` printed `Mandelbrot ok 1`. A named recurrence-body disassembly and Linux timing, RSS and C++ comparison are pending.
