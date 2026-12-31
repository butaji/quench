# Squared pair distances

## Workload

One round creates sixteen points, computes the squared Euclidean distance for every `i < j` pair (all 120 distances), then sums those values. It preserves the actual per-pair arithmetic; the checksum is not replaced with a closed-form aggregate.

## C layouts and timing

I compared five C shapes on Linux x86-64 with 15 alternating pairs of 100,000 and 300,000 rounds. Each value is the slope in nanoseconds per round. All versions returned `0`, `573223`, `3975686`, and `57635332` at 0, 1, 7, and 100 rounds.

| C shape | ns/round | Change from malloc baseline |
| --- | ---: | ---: |
| Heap AoS, one malloc per round | 79.83 | baseline |
| Stack AoS, materialized 120 distances | 78.10 | -2.2% |
| Stack SoA, scalar loop, materialized distances | 71.81 | -10.0% |
| Stack SoA, AVX2 with per-block scatter | 68.12 | -14.7% |
| Stack SoA, AVX2 vector accumulation | 48.13 | -39.7% |

The current C source keeps coordinates in stack-local `x`, `y`, and `z` arrays. It computes each pair's `dx*dx + dy*dy + dz*dz` in AVX2 lanes, masks out `j <= i`, and horizontally sums the result once. It skips the lower eight point lanes when `i >= 7`. The scalar fallback also uses stack coordinates. GCC's x86-64-v3 disassembly contains `vpmulld`, `vpaddd`, and `vpcmpgtd` in the distance loop.

Coordinate ranges bound a distance to 26,960. A vector lane accumulates at most 22 such values across the two blocks, so the signed 32-bit lane sum stays below 600,000. The final round sum also fits in a signed 32-bit word.

## JS and Lua code shape

`python3 benches/round.py --code --language js pairs` and the Lua equivalent showed these Callgrind dynamic instructions per distance for the original top-level JS probe and the local Lua probe.

| Mode | JS top-level probe | Lua locals |
| --- | ---: | ---: |
| AOT | 237.31 | 35.26 |
| Default | 1,190.79 | 167.88 |
| No-JIT | 1,473.47 | 483.62 |

The current AVX2 C implementation recorded **10.68 Callgrind instructions per distance**, down from 14.92 for the vector-scatter version.

A private JS-only scope test wrapped the same loop in an IIFE. Its counts fell to 166.30 AOT, 283.99 default, and 612.43 no-JIT, with identical answers. The checked-in JS source remains top-level so this probe does not silently change its scope model. The actual NBody pair loop, Bounce `Ball:bounce`, and RayTrace vector/shape methods already run inside functions with local variables. Their shared hot work is object-field reads and numeric arithmetic, not top-level variable lookup.

The focused kernels measured 36.60 instructions per pair for Lua NBody forces, 36.24 per ball step for Lua Bounce, and 473.91 per ray/shape for JS RayTrace. The RayTrace probe also allocates temporary `Vector` values. These are kernel diagnostics and do not identify a single cause for the full-workload gaps.
