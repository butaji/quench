# Linux Lua 5.5 and LuaJIT board

Current shared Lua+JavaScript gate results use the `44a06cb8fa` binary, 4,931,584 bytes with SHA-256 `9fba387686ffb5b318a3809223f53e40c538fa4d199a7f5671e0309a2f2b7a38`. Combined board logs are in [`numbers/linux-44a/lua`](../numbers/linux-44a/lua/); provenance is in [`numbers/linux-44a/lua/provenance.txt`](../numbers/linux-44a/lua/provenance.txt).

The board ran on Linux x86-64, CPU 1 pinned. References were Lua 5.5.0, LuaJIT 2.1.1737090214, and per-workload C++ built from the pinned AWFY source. Each of 14 workloads ran in no-JIT, default, and AOT modes, with 15 startup samples and 3 full-run samples per mode under a 58-second per-job timeout. All 42 jobs exited successfully.

Runtime speed is reference time divided by Quench time, so larger is faster. The generated table reports cost ratios as Quench divided by reference for runtime, startup, and RSS; lower is better. The equivalent runtime speed limit is 2.00x, and startup/RSS cost limits are 0.75x.

AOT runtime uses each workload’s C++ executable; AOT startup and RSS use the same C++ reference and limits. The generated [Lua per-workload gate cost ratios](../RICE.md#lua-per-workload-gate-cost-ratios) and combined mode totals are in [RICE.md](../RICE.md). Strict full-reference passes are 4/14 no-JIT, 8/14 default, and 5/14 AOT. Compared with 3a1, default Richards moves from miss to pass; five no-JIT workloads (JSON, List, Permute, Queens, and Storage) move from pass to miss.
