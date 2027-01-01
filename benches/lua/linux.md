# Lua 5.5 and LuaJIT diagnostics

Current shared Lua+JavaScript gate results use the `122ffa7e20` binary, 3,162,112 bytes with SHA256 `ebaaca658c4d9fd7fbbe09824f2ce173fea422da43c557bf63623742b9dc9c5a`. Combined board logs are in [`numbers/linux-122`](../numbers/linux-122/); the previous `f64c2296be` checkpoint remains in [`numbers/linux-f64`](../numbers/linux-f64/).

The current board ran on Linux x86-64, AMD EPYC 9V45, with a four-CPU cgroup quota and 16 GiB memory limit. References were Lua 5.5.0, LuaJIT 2.1.1737090214, and per-workload C++ built from the pinned AWFY source. Each workload used 15 startup samples and 3 full-run samples under a 58-second timeout.

Runtime speed is reference time divided by Quench time, so larger is faster. The generated table reports cost ratios as Quench divided by reference for runtime, startup, and RSS; lower is better. The equivalent runtime speed limit is 2.00x, and startup/RSS cost limits are 0.75x.

AOT runtime uses each workload’s C++ executable; AOT startup and RSS use the same C++ reference and limits. The generated [Lua per-workload gate cost ratios](../RICE.md#lua-per-workload-gate-cost-ratios) and combined mode totals are in [RICE.md](../RICE.md). The board normalization command is in [benches/README.md](../README.md).
