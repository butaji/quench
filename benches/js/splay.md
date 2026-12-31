# Splay

A tree of 8,000 nodes whose last asked node comes to the root; each node carries a small tree of data.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Way down with turns | `splay_` | `tree-splay` |
| Small trees made and dropped | `GeneratePayloadTree` | `tree-arrays` |
| Number turned into a text | `String(key)` | [number-text](../primitives/number-text.md) |

## Numbers

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.25x, aot 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | QuickJS, Node and Bun without JIT | 60.4 / 121.2 | 2.01 + | 0.30 + | 59892 / 47348 | 1.26 - |
| default | Node, Bun | 72.4 / 43.7 | 0.60 - | 0.16 + | 61992 / 57864 | 1.07 - |
| aot | C++ -O3, Bun compiled ahead | 31.5 / 46.5 | 1.48 - | 0.16 + | 47144 / 55348 | 0.85 - |

| Primitive, ns per step | C | aot | default | no-jit | Bun | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `tree-splay` | 70.14 | 83.69 | 115.83 | 332.03 | 111.04 | 1.2 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| all | An object of two fields takes 48 bytes, 24 in C++ | open |
| all | Each leaf joined its text again from the same parts: 42 % of what was alive. The last eight joins are kept until the next collection (`str-join`) | closed: finished 35 to 22.5 ms, 46.9 to 27.5 MB; no-jit 12 % faster |
| no-jit, default | Lists of constants are copied for each leaf only when written, but each object still carries its list and metatable word: 68 % of what is alive are objects of two fields | open |

## Source and hot path

V8 7.0.276.38 `benchmarks/splay.js` uses `SplayRun` on the tree created by `SplaySetup`. Hot methods include `insert`, `remove`, `find`, `splay_`, and `Node.prototype.traverse_`.

## Candidate native shape

Use direct pointer chasing and key comparisons with rotations expressed as local link rewrites. Allocation and tree shape remain data dependent. Do not flatten the tree or assume balance. Splay operations change the root on access.

## QC facts to establish

- Node field layout and key ordering
- Parent and child link updates
- Whether nodes escape
- Exact tree-size bounds

The [tree probe](../../benches/primitives/tree.js) covers inserts and searches with nullable children and common node layout. It omits rotations, deletion, and the benchmark's long-lived workload.

## Linux baseline

At `845d5c54cb`, `python3 bench/v8v7.py /tmp/v8v7 splay` passed no-JIT, default, and AOT checks against Node. Single-run times were 164.72, 165.69, and 83.92 ms. AOT build time was 0.425 s. Check the Splay projection budget separately before claiming a budget pass.
