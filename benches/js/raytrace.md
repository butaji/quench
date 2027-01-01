# RayTrace

Draws a scene of two balls and a plane, one ray for each pixel.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Vector made for one expression | `Vector.add`, `subtract`, `multiplyScalar` | `vector-class` |
| The same as the program writes it: class function, `apply`, `x ? x : 0` | `Flog.RayTracer.Vector` | `vector-default` |
| Ray against ball: products and a root | `Sphere.intersect`, `Plane.intersect` | `ray-ball` |
| Nearest hit among shapes | `Engine.testIntersection` | [`ray-nearest`](../primitives/ray-nearest.js) |
| Constructor that calls `initialize` with its arguments | `Class.create` | `class-initialize` |

## Numbers

Current Linux gate cost ratios are in [the JavaScript section of RICE](../RICE.md#javascript-per-workload-gate-cost-ratios). The table below is historical.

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
| aot | Each object made by `Class.create` is allocated, though it dies in the expression; its fields start as a sentinel and are stored again by `initialize` | open |
| default | The constructor got its arguments as a list, made twice from four values on, and was never opened where it is called | done: `known-here?` and `given-list` (qc/lua/rules.qc), `class-initialize` 35.5 to 15.3 ns. The list itself is still made |
| aot | Arguments passed by `apply` through `arguments` carry no kind, so the sum of integer fields is checked for overflow to a double on each add | open |
| aot | Each ray field is a number or a fraction, so every product is tested for its form before it is used | open |

## Source and hot path

V8 7.0.276.38 `benchmarks/raytrace.js` registers `renderScene`. It constructs the scene and renders pixels. Hot work is ray/shape intersection, shading, and vector/color arithmetic. `Scene.render` and shape intersection methods are the loops to inspect.

## Candidate native shape

Use scalar multiply-adds and dot products over inlined vector components, with a compact per-pixel loop. Inline objects only after proving stable layouts and nonescaping temporaries. Ray and scene references still need ordinary object semantics.

## QC facts to establish

- Fixed scene shape and materials
- Loop bounds and vector field offsets
- Whether temporary vectors escape

The [pairs probe](../../benches/primitives/pairs.js) maps to nested-distance arithmetic with disjoint triples, an invariant outer point, and triangular bounds. It stops before collision or force response and does not model ray traversal or allocation.

## Linux baseline

At `845d5c54cb`, `python3 bench/v8v7.py /tmp/v8v7 raytrace` passed no-JIT, default, and AOT checks against Node. Single-run times were 43.96, 90.00, and 1.94 ms. AOT build time was 2.451 s. No separate projection budget was reviewed.

## Current-source diagnostic

The later candidate diagnostic at `b499530514` measured QX AOT at 0.096 ms
startup, 1.602 ms runtime and 532 KiB peak RSS. Its image was 469,904 bytes.
It verified output against dynamic and static native C++ and Bun AOT. It passed
startup and RSS against the static C++ limits, but missed its runtime limit.
The raw diagnostic is
[`raytrace-b499530514.log`](../numbers/diagnostics/raytrace-b499530514.log).
The 15-sample f5d4fdc2d0 board remains the normalized gate comparison.
