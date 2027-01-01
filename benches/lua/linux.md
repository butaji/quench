# Lua 5.5 and LuaJIT diagnostics

The standalone Lua comparison below is historical (`845d5c54cb`). Current shared Lua+JavaScript gate results use the `f64c2296be` binary, 3,133,440 bytes with SHA256 `0a85344fcb3f87112b9ec4de19b49386182002c8f2c95cb834c6db0040b3e340`. Combined and mode-separated board logs are in [`numbers/linux-f64`](../numbers/linux-f64/); the previous `d13a7e784d` checkpoint remains in [`numbers/linux-d13`](../numbers/linux-d13/).

The current board ran on Linux x86-64, AMD EPYC 9V45, with a four-CPU cgroup quota and 16 GiB memory limit. References were Lua 5.5.0, LuaJIT 2.1.1737090214, and per-workload C++ built from the pinned AWFY source. Each workload used 15 startup samples and 3 full-run samples under a 58-second timeout.

Speed is reference time divided by Quench time, so larger is faster. Startup and RSS are Quench divided by the reference. Pass limits are speed at least 2.00x, startup at most 0.75x, and RSS at most 0.75x. Bold ratios miss their limit.

No-JIT passed all three checks for 8/14 workloads. Default passed all three for 4/14. AOT passed all three for 4/14. AOT runtime uses each workload’s C++ executable; AOT startup and RSS use the same C++ reference and limits.

| Workload | No-JIT startup | No-JIT speed | No-JIT RSS | Default startup | Default speed | Default RSS | AOT startup / speed / RSS |
|---|---:|---:|---:|---:|---:|---:|---|
| bounce | 0.35x | 2.21x | **0.93x** | 0.34x | 2.19x | **1.69x** | 0.10x / **1.44x** / 0.25x |
| cd | 0.39x | 2.27x | 0.62x | 0.37x | 4.29x | 0.42x | 0.11x / **1.08x** / 0.35x |
| deltablue | 0.46x | 2.90x | 0.74x | 0.41x | 2.38x | 0.59x | 0.10x / **1.25x** / **1.60x** |
| havlak | 0.39x | 6.14x | 0.62x | 0.38x | 10.44x | 0.48x | 0.10x / **1.09x** / **3.40x** |
| json | 0.39x | 2.17x | 0.74x | 0.41x | 2.85x | 0.61x | 0.10x / 2.01x / 0.40x |
| list | 0.32x | 2.94x | 0.69x | 0.26x | 4.81x | **1.74x** | 0.10x / **1.34x** / 0.25x |
| mandelbrot | 0.35x | **1.69x** | **0.95x** | 0.30x | 2.73x | **1.72x** | 0.09x / 4.03x / 0.25x |
| nbody | 0.31x | **1.46x** | **0.78x** | 0.29x | **1.98x** | **1.97x** | 0.10x / **1.09x** / 0.25x |
| permute | 0.31x | 2.19x | 0.69x | 0.26x | 4.06x | **0.79x** | 0.09x / 2.83x / 0.25x |
| queens | 0.28x | **1.97x** | 0.69x | 0.24x | 2.36x | **1.72x** | 0.10x / **1.14x** / 0.25x |
| richards | 0.36x | 2.22x | **0.89x** | 0.30x | 6.14x | **1.16x** | 0.10x / **1.25x** / 0.25x |
| sieve | 0.28x | 2.49x | 0.62x | 0.24x | 2.64x | **0.88x** | 0.10x / **1.13x** / 0.25x |
| storage | 0.37x | 4.13x | **0.76x** | 0.34x | 17.62x | **0.91x** | 0.10x / 21.44x / 0.20x |
| towers | 0.29x | 2.02x | 0.69x | 0.26x | 2.61x | **1.59x** | 0.09x / **1.04x** / 0.25x |

The 19/66 full-mode pass tally across both suites is generated in [RICE.md](../RICE.md). DeltaBlue and Havlak have the largest AOT RSS misses at 1.60x and 3.40x. The board normalization command is in [benches/README.md](../README.md).
