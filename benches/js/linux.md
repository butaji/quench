# Linux V8 v7 reference board

## Method

The candidate is the shared Lua+JavaScript Quench binary from `44a06cb8fa`, 4,931,584 bytes with SHA-256 `9fba387686ffb5b318a3809223f53e40c538fa4d199a7f5671e0309a2f2b7a38`. The original V8 suite is `7.0.276.38`. The board uses Node `v26.15.1`, QuickJS `2026-06-04`, Bun `1.5.0`, and native C/C++ references where available. No-JIT uses Node `--jitless`, QuickJS, and Bun `BUN_JSC_useJIT=0`; default uses Node and Bun; AOT uses native dynamic/static and `bun build --compile --aot` where available.

The board used three samples per workload and mode. CPU 4 was pinned and each job had a 58-second timeout. Logs, references, and fallback details are in [`numbers/linux-44a/js`](../numbers/linux-44a/js/); provenance is in [`numbers/linux-44a/js/provenance.txt`](../numbers/linux-44a/js/provenance.txt). All eight workloads passed Quench output checks against Node in no-JIT, default, and AOT. Crypto and DeltaBlue primary reference failures are preserved with separate valid-reference fallback logs. Partial references remain partial in the normalized gates.

## Results

The generated [JavaScript per-workload gate cost ratios](../RICE.md#javascript-per-workload-gate-cost-ratios) are the result table. It shows no-JIT, default, and AOT startup, runtime, and RSS ratios from the normalized gate rows used by the RICE queue. Strict full-reference passes are 0/8 no-JIT, 2/8 default, and 1/8 AOT. Crypto no-JIT/default and DeltaBlue AOT have valid fallback measurements, but their missing Bun references keep those groups partial. AOT Splay moves from miss to pass compared with 3a1. Partial rows do not count as passes.

Crypto's stock Bun reference output fails; its separate valid-reference log retains the remaining engines. DeltaBlue's Bun AOT output fails verification; its separate native-only fallback retains the native comparisons. Earley-Boyer and RegExp AOT have no native reference and remain partial. Primary failures and fallback reasons are recorded in the raw logs.
