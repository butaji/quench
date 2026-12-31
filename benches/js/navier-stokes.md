# NavierStokes

Moves a fluid on a grid of 128 x 128 cells.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Cell from its four neighbours | `lin_solve`, `lin_solve2`, most of the time | `grid-sweep`, `grid` |
| Values carried along by the flow | `advect` | no primitive yet |
| Differences of neighbours | `project` | no primitive yet |

## Numbers

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.25x, aot 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | QuickJS, Node and Bun without JIT | 26.1 / 52.0 | 1.99 - | 0.43 + | 3072 / 5432 | 0.57 - |
| default | Node, Bun | 29.4 / 17.8 | 0.61 - | 0.23 + | 4472 / 26248 | 0.17 + |
| aot | C++ -O3, Bun compiled ahead | 120.8 / 22.6 | 0.19 - | 0.13 + | 2920 / 3976 | 0.73 + |

| Primitive, ns per step | C | aot | default | no-jit | Bun | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `grid-sweep` | 2.70 | 11.99 | 17.78 | 25.30 | 3.94 | 4.4 |
| `grid` | 1.80 | 2.60 | 3.11 | 19.81 | 2.03 | 1.4 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | In `grid-sweep` the lists begin as whole zeros, so each value read may be whole or not, and every sum asks again: 12 ns a cell against 2.6 | closed: one form for each place (`form-of-all` in facts.qc), also where a copy of an item that is maybe not there brings nil (`x[i] = x0[i]`, `set_bnd`). Whole program 190.5 to 86.0 M instructions, 59.4 to 28.3 ms for four runs |
| aot | `left`, which goes round the loop, began as an item that is maybe nil, so each round packed and unpacked it: 24 cycles of sums became 33 | closed: the loop asks once and its rounds know a fraction (`wish` in mix.qc). `grid-sweep` 5.8 to 3.7 ns, C 2.7; program 29.1 to 23.0 ms for four runs |
| default | The same sum was compiled for whole numbers first, then again | partly closed: `fraction?` in ops.qc |
| no-jit | A local was copied before each use: 31.6 to 25.7 ms | closed: `uncopied` in parse.qc |
| default | Compiled too early: 61 to 28 ms | closed with Richards |
| no-jit | Moving the numeric list read before `F-PLACE` added 32,768 Callgrind instructions per grid round, exactly 32 per cell. The 100- and 300-round slopes both regressed from 349,618 to 382,386 instructions per round. Output and checksum matched. | rejected |

## Source and hot path

V8 7.0.276.38 `benchmarks/navier-stokes.js` uses `runNavierStokes` on the `FluidField` created by `setupNavierStokes`. Hot kernels are `lin_solve`, `advect`, `project`, `dens_step`, and `vel_step`, over density and velocity grids.

## Candidate native shape

Use flat numeric buffers with fixed stride, in-place stencil loops, and scalar loop-carried neighbor values. Keep boundary handling explicit. Prove current and scratch grid aliasing before merging or reordering passes.

## QC facts to establish

- Fixed width, height, and stride
- Numeric buffer contents
- Nonaliasing of scratch and current fields
- Iteration count and boundary values

The [grid probe](../../benches/primitives/grid.js) models 1,024 in-place stencil updates. Its needed facts are disjoint buffers, fixed stride, numeric cells, and a loop-carried left value. It does not prove fluid boundary conditions or the full solver.

## Linux baseline

At `845d5c54cb`, `python3 bench/v8v7.py /tmp/v8v7 navier-stokes` passed no-JIT, default, and AOT checks against Node. Single-run times were 36.62, 96.83, and 35.81 ms. AOT build time was 1.737 s. The driver adds a display callback to validate grid output.
