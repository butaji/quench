# Lua 5.5 and LuaJIT diagnostics

Current shared Lua+JavaScript gate results use the `9d07efbe43` binary, 3,047,424 bytes with SHA256 `51f1ebd4724ec61793ba6a659732441872ffdcab3b050fe9e58550787e5a758b`. Combined board logs are in [`numbers/linux-9d07`](../numbers/linux-9d07/); the previous `122ffa7e20` checkpoint remains in [`numbers/linux-122`](../numbers/linux-122/).

The current board ran on Linux x86-64, AMD EPYC 9V45, with a four-CPU cgroup quota and 16 GiB memory limit. References were Lua 5.5.0, LuaJIT 2.1.1737090214, and per-workload C++ built from the pinned AWFY source. Each workload used 15 startup samples and 3 full-run samples under a 58-second timeout.

Runtime speed is reference time divided by Quench time, so larger is faster. The generated table reports cost ratios as Quench divided by reference for runtime, startup, and RSS; lower is better. The equivalent runtime speed limit is 2.00x, and startup/RSS cost limits are 0.75x.

AOT runtime uses each workload’s C++ executable; AOT startup and RSS use the same C++ reference and limits. The generated [Lua per-workload gate cost ratios](../RICE.md#lua-per-workload-gate-cost-ratios) and combined mode totals are in [RICE.md](../RICE.md). The board normalization command is in [benches/README.md](../README.md).
