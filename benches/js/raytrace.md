# RayTrace

## Source and hot path

V8 7.0.276.38 `benchmarks/raytrace.js` registers `renderScene`. It constructs the scene and renders pixels. Hot work is ray/shape intersection, shading, and vector/color arithmetic. `Scene.render` and shape intersection methods are the loops to inspect.

## Candidate native shape

Use scalar multiply-adds and dot products over inlined vector components, with a compact per-pixel loop. Inline objects only after proving stable layouts and nonescaping temporaries. Ray and scene references still need ordinary object semantics.

## QC facts to establish

- Fixed scene shape and materials
- Loop bounds and vector field offsets
- Whether temporary vectors escape

The [pairs probe](../../bench/primitives/pairs.js) maps to nested-distance arithmetic with disjoint triples, an invariant outer point, and triangular bounds. It stops before collision or force response and does not model ray traversal or allocation.

## Linux baseline

At `845d5c54cb`, `python3 bench/v8v7.py /tmp/v8v7 raytrace` passed no-JIT, default, and AOT checks against Node. Single-run times were 43.96, 90.00, and 1.94 ms. AOT build time was 2.451 s. No separate projection budget was reviewed.
