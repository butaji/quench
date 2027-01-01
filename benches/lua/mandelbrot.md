# Mandelbrot

Counts the points of the Mandelbrot set.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Orbit of one point | inner loop | `orbit` |
| Bits put together to bytes | second loop | `bits-to-bytes` |

## Numbers

Current Linux gate cost ratios are in [the Lua section of RICE](../RICE.md#lua-per-workload-gate-cost-ratios). The table below is historical.

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5.1, LuaJIT without JIT | 124.5 / 193.3 | 1.55 - | 0.39 + | 1244 / 2364 | 0.53 + |
| default | Lua 5.5.1, LuaJIT | 20.6 / 52.5 | 2.55 + | 0.56 + | 1436 / 2364 | 0.61 + |
| aot | C++ -O3 | 14.1 / 47.1 | 3.34 + | 0.22 + | 1244 / 3840 | 0.32 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `orbit` | 86.73 | 86.75 | 88.31 | 737.37 | 101.90 | 1.0 |
| `bits-to-bytes` | 0.68 | 1.22 | 1.61 | 15.69 | 4.81 | 1.8 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| no-jit | Two floats were asked for by two comparisons with a constant in memory. Now the float unit answers for both: what is no float gives no number, and so does the result. The copies of the rest that fused steps held for seldom ways are gone (quench 36 KB smaller), which made the room | done: 3 to 4 % fewer instructions, 3 to 5 % faster |
| aot, default | Four points are worked out at once in wide registers | closed, 3.2x of C++ |
| no-jit | The interpreter goes round once per operation, and each float is taken out of its tag and put back | open |
| aot | Putting the bits into bytes takes 1.5x of C (20 against 13 instructions a bit). The largest group is the read of each escape from its table, with a nil test and a bounds test (about 4 instructions a bit), then the tagged-integer adjustments of the shift and add (2 to 3) | open, read off `round.py --code` |


## Source and QC evidence

The source is [`mandelbrot.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/mandelbrot.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb` on Linux x86-64, `target/aot/mandelbrot` was **64,320 bytes**. The AOT trace recorded 11 fact walks and 15 open events, with 19,236 bytes of emitted AOT text. The image-wide stripped disassembly contains `mulsd` and `addsd` instructions (6 and 10 respectively), consistent with floating arithmetic. Without symbols, those counts are not attributable exclusively to the recurrence.

Floating operations and numeric specialization use [`qc/lua/ops.qc`](../../qc/lua/ops.qc), [`qc/mix/mix.qc`](../../qc/mix/mix.qc) and [`qc/print/x86.qc`](../../qc/print/x86.qc). Inspect whether recurrence values retain floating kinds, constants 2.0 and 4.0 remain known, and the escape condition remains in the loop. Pixel coordinates and escape counts vary at runtime.

The verified short run `target/aot/mandelbrot 1 1` printed `Mandelbrot ok 1`. A named recurrence-body disassembly and Linux timing, RSS and C++ comparison are pending.

## Shared arithmetic dispatch trial

At `a42afd3439`, a Jones projection of the Lua workload reported a peak of 583,534 row visits, 6,784 residual rows and 29,309 emitted text bytes. After `a0f4f3f939` split Lua multiplication and subtraction at one outer JavaScript-mode check, the same projection reported 468,927 peak visits, 4,388 residual rows and 20,410 text bytes. The residual body shrank by 30.4%. The projection still misses the visit budget by 28,772.

The orbit timing used the same optimized `benches/primitives/orbit.c` source and `benches/run.py` command in both worktrees. The measured ns per step were:

| Revision | C | AOT | Default | No JIT |
| --- | ---: | ---: | ---: | ---: |
| `a42afd3439` before the split | 53.52 | 51.52 | 52.55 | 379.30 |
| `a0f4f3f939` after the split | 52.52 | 52.47 | 53.48 | 379.42 |

The projection has fewer visits and less emitted text. The orbit timings do not show a runtime improvement.

I also tried splitting Lua division and the truth predicate. Division changed the Mandelbrot projection by 222 visits and no emitted bytes, so that change was dropped. The truth split preserved nil and false behavior but produced the same projection. An earlier form that dispatched to JavaScript truth before those checks failed the JavaScript `false || 5` case and was reverted. Equality checks reach the JavaScript-mode branch only in the table metamethod fallback, after the common primitive cases.

To reproduce the projection numbers, run `target/jones target/awfy/mandelbrot.lua budget` and pass its output to `python3 bench/budgets.py --gaps /tmp/mandelbrot-projection.qc mandelbrot`. For the primitive timing run `python3 benches/run.py --quench /tmp/quench-before-times/target --language lua orbit` and repeat with the current Quench directory.
