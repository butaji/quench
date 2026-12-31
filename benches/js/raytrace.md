# RayTrace

Draws a scene of two balls and a plane, one ray for each pixel.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Vector made for one expression | `Vector.add`, `subtract`, `multiplyScalar` | `vector-class` |
| Ray against ball: products and a root | `Sphere.intersect`, `Plane.intersect` | no primitive yet |
| Constructor that calls `initialize` with its arguments | `Class.create` | no primitive yet |

## Numbers

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.25x, aot 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | QuickJS, Node and Bun without JIT | 11.9 / 33.7 | 2.84 + | 0.36 + | 852 / 3512 | 0.24 + |
| default | Node, Bun | 15.1 / 15.9 | 1.05 - | 0.23 + | 2160 / 27568 | 0.08 + |
| aot | C++ -O3, Bun compiled ahead | 42.9 / 4.9 | 0.11 - | 0.16 + | 792 / 3880 | 0.20 + |

| Primitive, ns per step | C | aot | default | no-jit | Bun | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `vector-class` | 1.74 | 8.10 | 20.62 | 94.69 | 17.24 | 4.7 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | Fields hold whole numbers and fractions, so each read is tested for its form and each result is a value again | open, next: one form for each place |
| default | A vector is made in memory although it dies in the same expression | open |
| default | Compiled too early: 20 to 14.5 ms | closed with Richards |
