# Lua 5.5 and LuaJIT diagnostics

The standalone Lua comparison below is historical (`845d5c54cb`). Current shared Lua+JavaScript gate results use the `f64c2296be` binary, 3,133,440 bytes with SHA256 `0a85344fcb3f87112b9ec4de19b49386182002c8f2c95cb834c6db0040b3e340`. Combined and mode-separated board logs are in [`numbers/linux-f64`](../numbers/linux-f64/); the previous `d13a7e784d` checkpoint remains in [`numbers/linux-d13`](../numbers/linux-d13/).

The current board ran on Linux x86-64, AMD EPYC 9V45, with a four-CPU cgroup quota and 16 GiB memory limit. References were Lua 5.5.0, LuaJIT 2.1.1737090214, and per-workload C++ built from the pinned AWFY source. Each workload used 15 startup samples and 3 full-run samples under a 58-second timeout.

Runtime speed is reference time divided by Quench time, so larger is faster. The generated table reports cost ratios as Quench divided by reference for runtime, startup, and RSS; lower is better. The equivalent runtime speed limit is 2.00x, and startup/RSS cost limits are 0.75x.

No-JIT passed all three checks for 8/14 workloads. Default passed all three for 4/14. AOT passed all three for 4/14. AOT runtime uses each workload’s C++ executable; AOT startup and RSS use the same C++ reference and limits.

The generated [Lua per-workload gate cost ratios](../RICE.md#lua-per-workload-gate-cost-ratios) are the current result table. It reports no-JIT, default, and AOT cost ratios for startup, runtime, and RSS from the same normalized gate rows used by the RICE queue.

The 19/66 full-mode pass tally across both suites is generated in [RICE.md](../RICE.md). DeltaBlue and Havlak have the largest AOT RSS misses at 1.60x and 3.40x. The board normalization command is in [benches/README.md](../README.md).
