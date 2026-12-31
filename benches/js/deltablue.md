# DeltaBlue

Keeps a chain and a projection of constraints satisfied while values change.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Method of an object chosen by its class | `Constraint` and its four kinds | `virtual-calls` |
| List that grows and is read by index | `OrderedCollection`, `Plan` | `vector-append` |
| Value goes down a chain of links | `Plan.execute`, `ScaleConstraint.execute` | `affine` |

## Numbers

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.25x, aot 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | QuickJS, Node and Bun without JIT | 3.0 / 7.7 | 2.57 + | 0.35 + | 840 / 3376 | 0.25 + |
| default | Node, Bun | 4.7 / 10.1 | 2.14 + | 0.20 + | 1968 / 22944 | 0.09 + |
| aot | C++ -O3, Bun compiled ahead | 4.4 / 3.0 | 0.70 - | 0.15 + | 544 / 3876 | 0.14 + |

| Primitive, ns per step | C | aot | default | no-jit | Bun | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| default | Compiled too early: 7.0 ms, 4.7 now | closed with Richards |
| aot | A constraint can be one of many classes, so its fields are found at run time | open |

## Source and hot path

V8 7.0.276.38 `benchmarks/deltablue.js` registers `deltaBlue`, which runs chain and projection tests. Hot work is in `Planner` propagation and constraint satisfaction, including `propagateFrom`, `addPropagate`, and the binary and scale constraints.

## Candidate native shape

Use stable field offsets and direct numeric field loads and stores inside propagation. Keep explicit worklists and graph links where constraints can be added or overridden.

## QC facts to establish

- Variable and constraint layouts
- Known strength ordering and propagation direction
- Worklist capacity
- When override links can change

The [affine probe](../../benches/primitives/affine.js) maps to DeltaBlue and tests 64 multiply/add/store links. Its facts are stable field offsets, bounded positive residues, and private bindings. It does not prove graph traversal, constraint ordering, or dynamic object layout.

## Linux baseline

At `845d5c54cb`, `python3 bench/v8v7.py /tmp/v8v7 deltablue` passed no-JIT, default, and AOT checks against Node. Single-run times were 22.62, 15.21, and 0.61 ms. AOT build time was 2.302 s. No reviewed projection budget is claimed here.
