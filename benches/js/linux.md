# Linux V8 v7 reference board

## Method

The candidate is the shared Lua+JavaScript Quench binary from `937a08bbe3`, 4,870,144 bytes with SHA-256 `9a6d0a2dabf0fa6053cec4754b19ec3b9da34389ef6643ec1c9b17ca6c14f627`. The original V8 suite is `7.0.276.38`. The board uses Node `v26.15.1`, QuickJS `2026-06-04`, Bun `1.5.0`, and native C/C++ references where available. No-JIT uses Node `--jitless`, QuickJS, and Bun `BUN_JSC_useJIT=0`; default uses Node and Bun; AOT uses native dynamic/static and `bun build --compile --aot` where available.

The board used three runs per workload and mode. CPU 4 was pinned and each workload job had a 58-second timeout. Logs and fallback details are in [`numbers/linux-937a/js`](../numbers/linux-937a/js/); provenance is in [`numbers/linux-937a/js/provenance.txt`](../numbers/linux-937a/js/provenance.txt). All eight workloads passed Quench output checks against Node in no-JIT, default, and AOT. Every AOT reference comparison also used three runs, including Richards.

## Results

The generated [JavaScript per-workload gate cost ratios](../RICE.md#javascript-per-workload-gate-cost-ratios) show no-JIT, default, and AOT startup, runtime, and RSS from the normalized gate rows. Strict full-reference passes are 0/8 no-JIT, 2/8 default, and 1/8 AOT. Compared with 8c, strict full-reference totals are unchanged.

Crypto Bun references fail verification in no-JIT, default, and AOT; the separate valid-reference log retains Node and QuickJS for no-JIT, Node for default, and no AOT fallback. DeltaBlue's Bun AOT startup fails because the stock source assigns `Object.prototype.inheritsFrom`, which is read-only in the compiled executable; the separate valid-reference log retains the native dynamic/static comparisons. Earley-Boyer and RegExp AOT have no native reference. These incomplete-reference groups remain partial in the gate table.
