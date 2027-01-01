# Linux V8 v7 reference board

## Method

The candidate is the shared Lua+JavaScript Quench binary from `8c482e2b42`, 4,853,760 bytes with SHA-256 `4b0efcdd8df3dcb5b0e96bf3afa8624c75a6a7463cbe6db07ecbbeecb939310c`. The original V8 suite is `7.0.276.38`. The board uses Node `v26.15.1`, QuickJS `2026-06-04`, Bun `1.5.0`, and native C/C++ references where available. No-JIT uses Node `--jitless`, QuickJS, and Bun `BUN_JSC_useJIT=0`; default uses Node and Bun; AOT uses native dynamic/static and `bun build --compile --aot` where available.

The board used three runs per workload and mode. CPU 4 was pinned and each workload job had a 58-second timeout. Logs and fallback details are in [`numbers/linux-8c/js`](../numbers/linux-8c/js/); provenance is in [`numbers/linux-8c/js/provenance.txt`](../numbers/linux-8c/js/provenance.txt). All eight workloads passed Quench output checks against Node in no-JIT, default, and AOT. Every AOT reference comparison also used three runs, including Richards.

## Results

The generated [JavaScript per-workload gate cost ratios](../RICE.md#javascript-per-workload-gate-cost-ratios) show no-JIT, default, and AOT startup, runtime, and RSS from the normalized gate rows. Strict full-reference passes are 0/8 no-JIT, 2/8 default, and 1/8 AOT. Compared with 44a, AOT Richards moves from miss to pass and AOT Splay moves from pass to miss.

Crypto Bun references fail verification in no-JIT, default, and AOT; the separate valid-reference log retains Node and QuickJS for no-JIT, Node for default, and no AOT fallback. DeltaBlue's Bun AOT startup fails because its compiled executable makes `Object.prototype` read-only; the separate valid-reference log retains the native dynamic/static comparisons. Earley-Boyer and RegExp AOT have no native reference. These incomplete-reference groups remain partial in the gate table.
