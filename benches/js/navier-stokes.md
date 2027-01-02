# NavierStokes

Moves a fluid on a grid of 128 x 128 cells.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Cell from its four neighbours | `lin_solve`, `lin_solve2`, most of the time | `grid-sweep`, `grid` |
| Two-field copy and boundary handling | `lin_solve2` when `a === 0 && c === 1` | [`grid-copy`](../primitives/grid-copy.js) |
| Values carried along by the flow | `advect` | [`advect`](../primitives/advect.js) |
| Differences of neighbours and pressure correction | `project` | [`project`](../primitives/project.js) |
| Its first loop, what flows into a cell | `project` | `flow-differences` |
| Its last loop, pressure taken from the speeds | `project` | `pressure-subtract` |
| A place split into its cell and the rest, `x \| 0` | `advect` | `whole-part` |

## Numbers

Current Linux gate cost ratios are in [the JavaScript section of RICE](../RICE.md#javascript-per-workload-gate-cost-ratios). The table below is historical.

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.25x, aot 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | QuickJS, Node and Bun without JIT | 26.1 / 52.0 | 1.99 - | 0.43 + | 3072 / 5432 | 0.57 - |
| default | Node, Bun | 29.4 / 17.8 | 0.61 - | 0.23 + | 4472 / 26248 | 0.17 + |
| aot | static C++ -O3 | 4.9 / 2.9 | 0.59 - | 0.38 + | 3016 / 1425 | 2.17 - |

| Primitive, ns per step | C | aot | default | no-jit | Bun | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `grid-sweep` | 2.70 | 11.99 | 17.78 | 25.30 | 3.94 | 4.4 |
| `grid` | 1.80 | 2.60 | 3.11 | 19.81 | 2.03 | 1.4 |
| `advect` | 2.70 | 9.42 | 21.54 | 54.97 | — | 3.5 |
| `project` | 49.42 | 89.75 | 608.44 | 428.93 | — | 1.8 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | The last loop of `project` called a helper for each operation, about 500 instructions a cell against 80 in `pressure-subtract`: `vel_step` with all it opens had used the 20,480 registers up to which a function opens calls | closed: `MOST-INLINE-REGISTERS` 32,768 in mix.qc: 249.4 to 211.9 M instructions for three runs |
| all | `x \| 0` of a fraction called `js-bits-other`, which asked for the operation too: 32 instructions | closed: `js-bits` in syntax.qc, where a fraction is known: 211.9 to 197.5 M |
| aot, default | Each item read asks for its length and if it is there, and the word of the list is read again after each store | open: `new Array(n)` filled by a loop has no fact that all of it is there |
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

The [advect probe](../../benches/primitives/advect.js) preserves the 128 x
128 backtrace, clamping, and four-corner bilinear interpolation. The
[project probe](../../benches/primitives/project.js) preserves the 20
Gauss-Seidel pressure sweeps, divergence, gradient subtraction, and boundary
updates. Both C and JS variants matched in AOT, default, and no-JIT at zero,
one, and measured counts. Linux x86-64 Callgrind instructions per cell were
45.16/218.79/218.66/1,338.12 for advect and
321.16/1,850.45/2,361.59/9,446.06 for project in C/AOT/default/no-JIT.
The generated hot code keeps indexed JS array reads and bounds checks around
each neighbor, while the native loops use direct fixed-stride loads. On merged
revision `0e36d6ec6e`, project AOT cost fell from 5,028.83 to 1,850.45
instructions per cell against the earlier f5 board, while no-JIT cost rose from
8,831.20 to 9,446.06. Advect AOT stayed near 219 instructions per cell and
no-JIT rose from 1,131.02 to 1,338.12. The gain is concentrated in compiled
code; it does not establish a faster no-JIT path.

For a whole-workload reference, [benches/native/README.md](../native/README.md)
records a C++ adaptation with the exact 128 x 128 configuration, 20 pressure
iterations, one V8 update, and full 16,384-cell density checksum `320561467`.

## Linux baseline

The earlier `845d5c54cb` Node-only check measured no-JIT, default, and AOT at 36.62, 96.83, and 35.81 ms. The current 15-sample native comparison at `0e36d6ec6e`, including the checksum and references, is documented in [the native reference notes](../native/README.md).

## Rejected array-bounds fact

A private trial at `3b78bb6005` recorded exact length and capacity for known
small `new Array(size)` calls, kept `at-large` and hole loads, and skipped
length widening only for proven in-range writes. The quick suite and a focused
hole, shrink, reextend, and delete check matched Node. `round.py --code`
showed no generated-code change: Advect and Project AOT stayed at 218.79 and
1,850.45 instructions per step, and the hot reads retained their length and
physical-list checks. The fact did not fire on these kernels, so the change is
rejected.
