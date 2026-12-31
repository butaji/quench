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
| aot | `grid` costs 2.6 ns a cell and `grid-sweep` 12, and they do the same work. In the second the lists begin as whole zeros, so each value read may be whole or not, and every sum asks again | open, next: one form for each place |
| default | The same sum was compiled for whole numbers first, then again | partly closed: `fraction?` in ops.qc |
| no-jit | A local was copied before each use: 31.6 to 25.7 ms | closed: `uncopied` in parse.qc |
| default | Compiled too early: 61 to 28 ms | closed with Richards |
