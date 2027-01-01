# Linux Lua 5.5 and LuaJIT board

Current shared Lua+JavaScript gate results use the `937a08bbe3` binary, 4,870,144 bytes with SHA-256 `9a6d0a2dabf0fa6053cec4754b19ec3b9da34389ef6643ec1c9b17ca6c14f627`. Combined board logs are in [`numbers/linux-937a/lua`](../numbers/linux-937a/lua/); provenance is in [`numbers/linux-937a/provenance.txt`](../numbers/linux-937a/provenance.txt).

The board ran on Linux x86-64, CPU 1 pinned with nice +10. References were Lua 5.5.0, LuaJIT 2.1.1737090214, and per-workload C++ built from the pinned AWFY source. Each of 14 workloads ran in no-JIT, default, and AOT modes, with 15 startup samples and 3 full-run samples per mode under a 58-second per-job timeout. All 42 jobs exited successfully.

Runtime speed is reference time divided by Quench time, so larger is faster. The generated table reports cost ratios as Quench divided by reference for runtime, startup, and RSS; lower is better. The equivalent runtime speed limit is 2.00x, and startup/RSS cost limits are 0.75x.

AOT runtime uses each workload’s C++ executable; AOT startup and RSS use the same C++ reference and limits. The generated [Lua per-workload gate cost ratios](../RICE.md#lua-per-workload-gate-cost-ratios) and combined mode totals are in [RICE.md](../RICE.md). Strict full-reference passes are 11/14 no-JIT, 7/14 default, and 5/14 AOT. Compared with 8c, only no-JIT NBody moves from miss to pass; default and AOT totals are unchanged.
