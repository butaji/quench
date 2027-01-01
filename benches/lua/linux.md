# Lua 5.5 and LuaJIT diagnostics

The snapshot below is a historical standalone Lua comparison (`845d5c54cb`).
The current shared Lua+JS binary results and normalized gate rows use
`d13a7e784d`; its raw Lua board logs are in
[`numbers/linux-d13/lua`](../numbers/linux-d13/lua/), and the unified table is
[`linux-gates.tsv`](../numbers/linux-gates.tsv).

Baseline is `845d5c54cb` in `/tmp/clean-quench-baseline`. Host is Linux x86-64, AMD EPYC 9V45, cgroup quota 4 CPUs and memory limit 16 GiB. Lua is 5.5.0 built from lua.org source. LuaJIT is Debian trixie `2.1.0+openresty20250117-2`. Each workload ran separately with three full-run trials and 15 startup trials per mode, under a 59-second timeout.

Speed ratio is reference elapsed time divided by Quench elapsed time, so larger is faster. Startup and RSS ratios are Quench divided by the reference, so smaller is better. Pass limits are speed at least 2.00x, startup at most 0.75x, and RSS at most 0.75x. Bold ratios miss their limit.

No-JIT passed all three checks for 10/14 workloads. Default passed all three for 8/14. Both modes passed all three for the same 8/14. AOT passed all three checks for 3/14 workloads. Each AOT comparison used its own C++ executable built from the pinned AWFY source with `bench/awfy/build-cpp`.

| Workload | No-JIT startup | No-JIT speed | No-JIT RSS | Default startup | Default speed | Default RSS | AOT startup / speed / RSS |
|---|---:|---:|---:|---:|---:|---:|---|
| bounce | 0.45x | 2.17x | 0.70x | 0.35x | 2.09x | **1.19x** | 0.15x / **1.52x** / 0.25x |
| cd | 0.43x | 2.14x | 0.53x | 0.44x | 4.29x | 0.39x | 0.26x / **1.04x** / 0.35x |
| deltablue | 0.54x | 3.78x | 0.74x | 0.47x | 2.60x | 0.64x | 0.15x / **1.19x** / **1.50x** |
| havlak | 0.40x | 5.45x | 0.61x | 0.54x | 10.51x | 0.47x | 0.27x / **1.06x** / **2.99x** |
| json | 0.44x | 2.10x | 0.68x | 0.50x | 2.78x | 0.51x | 0.16x / **1.93x** / 0.40x |
| list | 0.44x | 2.75x | 0.41x | 0.29x | 5.27x | **1.13x** | 0.21x / **1.39x** / 0.25x |
| mandelbrot | 0.34x | **1.69x** | 0.43x | 0.33x | 2.57x | **1.14x** | 0.19x / 3.54x / 0.25x |
| nbody | 0.36x | **1.46x** | 0.41x | 0.33x | **1.90x** | **1.35x** | 0.15x / **1.16x** / 0.25x |
| permute | 0.34x | 2.14x | 0.41x | 0.32x | 3.00x | 0.56x | 0.14x / 2.98x / 0.25x |
| queens | 0.35x | **1.79x** | 0.41x | 0.38x | 2.63x | **1.12x** | 0.14x / **1.35x** / 0.25x |
| richards | 0.40x | 2.16x | 0.54x | 0.50x | 6.38x | 0.71x | 0.14x / **1.27x** / 0.25x |
| sieve | 0.37x | 2.63x | 0.37x | 0.31x | 2.70x | 0.58x | 0.14x / **1.13x** / 0.25x |
| storage | 0.38x | 3.80x | 0.61x | 0.37x | 12.49x | 0.72x | 0.14x / 20.97x / 0.20x |
| towers | 0.33x | **1.84x** | 0.41x | 0.34x | 2.66x | **0.86x** | 0.14x / **1.06x** / 0.25x |

AOT speed is the per-program C++ `inner_benchmark_loop` reference divided by AOT time. AOT startup and RSS use the same inverse ratio definitions and gates as the other modes. Three workloads met all three AOT limits: Mandelbrot, Permute, and Storage. The largest RSS misses came from DeltaBlue at 1.50x and Havlak at 2.99x. Detailed measurements are in `/tmp/quench-runtimes/board-cpp-final`.
