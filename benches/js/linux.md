# Linux V8 v7 reference board

## Method

The candidate is the shared Lua+JavaScript Quench binary from `122ffa7e20`, 3,162,112 bytes with SHA256 `ebaaca658c4d9fd7fbbe09824f2ce173fea422da43c557bf63623742b9dc9c5a`. The original V8 suite is `7.0.276.38`. The host is Linux x86-64, AMD EPYC 9V45, with a four-CPU cgroup quota and 16 GiB memory limit. References were Node `v26.15.1`, QuickJS `2026-06-04`, Bun `1.5.0`, and native C/C++ where available. No-JIT used Node `--jitless`, QuickJS, and Bun `BUN_JSC_useJIT=0`; default used Node and Bun; Bun AOT used `bun build --compile --aot`.

The board used 15 startup trials and 3 full-run trials per workload and mode. Richards AOT has a 15-sample override on CPU 4; the original 3-sample log remains available as a control. The combined logs, provenance, and status are in [`numbers/linux-122`](../numbers/linux-122/). The previous `f64c2296be` checkpoint remains in [`numbers/linux-f64`](../numbers/linux-f64/).

All eight workloads passed candidate output verification against Node in no-JIT, default, and AOT. The generated mode totals and combined Lua/JavaScript pass tally are in [RICE.md](../RICE.md).

## Results

The generated [JavaScript per-workload gate cost ratios](../RICE.md#javascript-per-workload-gate-cost-ratios) are the current result table. It shows no-JIT, default, and AOT startup, runtime, and RSS ratios from the same normalized gate rows used by the RICE queue.

Crypto's Bun reference output failed because the stock fixture assigns the undeclared global `setupEngine`. DeltaBlue's Bun AOT output failed because its compiled executable makes `Object.prototype` read-only. The native-only DeltaBlue AOT supplement is preserved under [`numbers/linux-122/diagnostics`](../numbers/linux-122/diagnostics/) and combined into its workload log for normalization; it does not create a separate workload. Missing references remain marked partial or unavailable in the TSV.

The 15-sample Richards override records 0.073 ms startup, 0.118 ms runtime, and 384 KiB peak RSS. Its three-sample AOT board measured 0.076 ms, 0.154 ms, and 384 KiB; only the 15-sample override supplies the current AOT gate row. The exact override is [`board-richards.log`](../numbers/linux-122/js-aot/board-richards.log).

The normalized rows are generated with the command in [benches/README.md](../README.md). The full source logs keep the successful candidate compile and output check alongside each AOT reference result.
