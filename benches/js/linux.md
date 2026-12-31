# Linux V8 v7 reference board

## Method

Ran each original V8 `7.0.276.38` workload from `/tmp/v8v7` against clean baseline `845d5c54cb`. The board used three fresh processes per measurement and checked output against Node. No-JIT references were QuickJS `2026-06-04`, Node `v26.15.1 --jitless`, and Bun `1.5.0` with `BUN_JSC_useJIT=0`. Default references were Node and Bun. AOT included a per-workload Bun executable built with `bun build --compile --aot`.

The host was Linux x86_64, kernel `6.18.64`, glibc `2.41`, AMD EPYC 9V45, 4 CPU quota, and 16 GiB memory. Current references were downloaded or built under `/tmp/js-runtimes`. Bun's no-JIT environment setting was checked by running a CPU loop with and without `BUN_JSC_useJIT=0`; Bun has no `--jitless` switch. The runner compares output and startup, run time, and peak RSS. The gates are startup ≤75%, run ≤50%, and RSS ≤25% of the best mode reference. AOT RSS gate is 75%.

Reproduce the Richards board against the clean baseline binaries with:

```sh
cd /tmp/clean-quench-baseline && PATH=/tmp/js-runtimes/node/bin:$PATH timeout 59 python3 /workspace/quench/bench/v8v7.py --reference no-jit '/tmp/js-runtimes/node/bin/node --jitless' --reference no-jit '/tmp/js-runtimes/quickjs/qjs' --reference no-jit 'env BUN_JSC_useJIT=0 /tmp/js-runtimes/bun/package/bin/bun' --reference default '/tmp/js-runtimes/node/bin/node' --reference default '/tmp/js-runtimes/bun/package/bin/bun' --bun-aot /tmp/js-runtimes/bun/package/bin/bun --runs 3 /tmp/v8v7 richards
```

Run one workload per invocation. The runner makes a temporary Bun AOT image per workload. Those standalone images include the Bun runtime, so their file sizes are package sizes and do not compare directly with raw native binaries.

## Output and gate results

All eight workloads passed output verification with Node, QuickJS, and Bun in no-JIT mode where those references ran. All passed with Node and Bun in default mode except Bun Crypto. Bun AOT output verification passed for six workloads. Crypto fails in Bun because the fixture assigns undeclared global `setupEngine`; DeltaBlue fails because the compiled executable makes `Object.prototype` read-only.

| Workload | No-JIT gate misses | Default gate misses | Bun AOT output and gate |
| --- | --- | --- | --- |
| Richards | — | run | passes output and all gates |
| DeltaBlue | RSS | run | output fails on read-only `Object.prototype` |
| Crypto | RSS | run | output fails on undeclared `setupEngine` |
| RayTrace | RSS | run | passes output; run misses |
| Earley-Boyer | run, RSS | run | passes output; run misses |
| RegExp | startup, run, RSS | run, RSS | passes output; run and RSS miss |
| Splay | run, RSS | run, RSS | passes output; run and RSS miss |
| Navier-Stokes | run, RSS | run | passes output; run misses |

The Bun AOT builder is diagnostic evidence. Bun's compiler reported approximately 71 MiB output for the standalone runtime. The six successful images had startup below the gate; Richards alone met all three AOT gates.

## Runtime notes

Node `v26.15.1` was the latest stable release verified for this board. Bun was `1.5.0`; `BUN_JSC_useJIT=0` was used for no-JIT mode. `bun build --compile --aot` generates a standalone executable with machine-code AOT. `--compile` alone packages the runtime, and `--bytecode` is not machine-code AOT. QuickJS was upstream `2026-06-04`. Bun's Crypto incompatibility and DeltaBlue AOT restriction are fixture/runtime limitations; the original V8 files were not edited.
