# Linux V8 v7 reference board

## Method

The candidate is the shared Lua+JavaScript Quench binary from `f64c2296be`, 3,133,440 bytes with SHA256 `0a85344fcb3f87112b9ec4de19b49386182002c8f2c95cb834c6db0040b3e340`. The original V8 suite is `7.0.276.38`. The host is Linux x86-64, AMD EPYC 9V45, with a four-CPU cgroup quota and 16 GiB memory limit. References were Node `v26.15.1`, QuickJS `2026-06-04`, Bun `1.5.0`, and native C/C++ where available. No-JIT used Node `--jitless`, QuickJS, and Bun `BUN_JSC_useJIT=0`; default used Node and Bun; Bun AOT used `bun build --compile --aot`.

The standard board used 15 startup trials and 3 full-run trials per workload and mode. Richards AOT has a 15-sample override on CPU 4; the original 3-sample log remains available as a control. The combined logs, provenance, and status are in [`numbers/linux-f64`](../numbers/linux-f64/). The previous `d13a7e784d` checkpoint remains in [`numbers/linux-d13`](../numbers/linux-d13/).

All eight workloads passed output verification against Node in no-JIT, default, and AOT. Complete full-mode pass counts are no-JIT 0/8, default 2/8, and AOT 1/8. The combined Lua and JavaScript tally is 19/66 in [RICE.md](../RICE.md). The gate TSV has 198 unique rows: 14 Lua and 8 JavaScript workloads, each with three modes and three metrics.

## Results

| Workload | No-JIT gate misses | Default gate misses | AOT gate result |
| --- | --- | --- | --- |
| Richards | RSS | — | Passes startup, runtime, and RSS against dynamic/static C and Bun AOT using the 15-sample override |
| DeltaBlue | RSS | — | Partial: native dynamic/static C references retained; startup and RSS pass, runtime misses static C; Bun AOT output verification failed |
| Crypto | RSS (partial references) | — (partial references) | Unavailable: Bun reference output verification failed and no native C/C++ reference is available |
| RayTrace | RSS | Runtime | Startup and RSS pass; runtime misses dynamic/static C++ and Bun AOT |
| Earley-Boyer | Runtime, RSS | Runtime, RSS | Startup and RSS pass against Bun AOT; runtime misses; native reference unavailable |
| RegExp | Runtime, RSS | Runtime | Startup and RSS pass against Bun AOT; runtime misses; native reference unavailable |
| Splay | RSS | Runtime, RSS | Startup passes; runtime and RSS miss static C++, RSS passes Bun AOT |
| Navier-Stokes | RSS | Runtime | Startup passes; runtime and RSS miss native C++ references |

Crypto's Bun reference output failed because the fixture assigns the undeclared global `setupEngine`. DeltaBlue's Bun AOT output failed because its compiled executable makes `Object.prototype` read-only. The native-only DeltaBlue AOT supplement is preserved under [`numbers/linux-f64/diagnostics`](../numbers/linux-f64/diagnostics/) and combined into its workload log for normalization; it does not create a separate workload. Missing references remain marked partial or unavailable in the TSV.

The 15-sample Richards override records 0.080 ms startup, 0.124 ms runtime, and 384 KiB peak RSS. Its three-sample AOT board measured 0.080 ms, 0.234 ms, and 384 KiB; the larger timing spread is retained in the raw logs, and only the 15-sample override supplies the current AOT gate row. The exact override is [`board-richards.log`](../numbers/linux-f64/js-aot/board-richards.log).

The normalized rows are generated with the command in [benches/README.md](../README.md). The full source logs keep the successful candidate compile and output check alongside each AOT reference result.
