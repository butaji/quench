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
