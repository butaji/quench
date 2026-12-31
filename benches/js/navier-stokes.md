# Navier-Stokes

## Source and hot path

V8 7.0.276.38 `benchmarks/navier-stokes.js` uses `runNavierStokes` on the `FluidField` created by `setupNavierStokes`. Hot kernels are `lin_solve`, `advect`, `project`, `dens_step`, and `vel_step`, over density and velocity grids.

## Candidate native shape

Use flat numeric buffers with fixed stride, in-place stencil loops, and scalar loop-carried neighbor values. Keep boundary handling explicit. Prove current and scratch grid aliasing before merging or reordering passes.

## QC facts to establish

- Fixed width, height, and stride
- Numeric buffer contents
- Nonaliasing of scratch and current fields
- Iteration count and boundary values

The [grid probe](../../bench/primitives/grid.js) models 1,024 in-place stencil updates. Its needed facts are disjoint buffers, fixed stride, numeric cells, and a loop-carried left value. It does not prove fluid boundary conditions or the full solver.

## Linux baseline

At `845d5c54cb`, `python3 bench/v8v7.py /tmp/v8v7 navier-stokes` passed no-JIT, default, and AOT checks against Node. Single-run times were 36.62, 96.83, and 35.81 ms. AOT build time was 1.737 s. The driver adds a display callback to validate grid output.
