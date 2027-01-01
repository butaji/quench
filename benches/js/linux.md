# Linux V8 v7 reference board

## Method

The candidate was built from Quench `f5d4fdc2d0` in an isolated Linux x86-64
snapshot. The original V8 suite is `7.0.276.38`. The host is an AMD EPYC 9V45
with a four CPU cgroup quota and 16 GiB memory limit. References were Node
`v26.15.1`, QuickJS `2026-06-04`, and Bun `1.5.0`. No-JIT runs used Node
`--jitless`, QuickJS, and Bun `BUN_JSC_useJIT=0`. Default runs used Node and
Bun. Bun AOT used `bun build --compile --aot`.

Each workload used three fresh process samples in no-JIT, default and AOT.
Richards was also measured with 15 paired samples in all three modes. The
normalized rows are in [linux-gates.tsv](../numbers/linux-gates.tsv). JS rows
use baseline `f5d4fdc2d0`. Lua rows retain their separate `845d5c54cb`
baseline. Richards, RayTrace and Navier-Stokes have native references for AOT.
Richards uses dynamic and static C; RayTrace and Navier-Stokes use dynamic and
static C++ plus Bun AOT. The other four workloads without a native reference have no native C/C++ comparison. Their AOT rows are
marked with that missing reference in the TSV.

Run one workload per bounded invocation from the built candidate snapshot:

```sh
cd /tmp/quench-board-f5d4fdc2d0
timeout 58 env PATH=/tmp/js-runtimes/node/bin:$PATH python3 bench/v8v7.py \
  --reference no-jit '/tmp/js-runtimes/node/bin/node --jitless' \
  --reference no-jit /tmp/js-runtimes/quickjs/qjs \
  --reference no-jit 'env BUN_JSC_useJIT=0 /tmp/js-runtimes/bun/package/bin/bun' \
  --reference default /tmp/js-runtimes/node/bin/node \
  --reference default /tmp/js-runtimes/bun/package/bin/bun \
  --bun-aot /tmp/js-runtimes/bun/package/bin/bun --runs 3 /tmp/v8v7 richards
```

For Richards' 15-sample gate, add `--reference aot /tmp/richards-dynamic
--reference aot /tmp/richards-static` and change `--runs 3` to `--runs 15`.
The exact runner output and command are saved in
[`board-richards.log`](../numbers/aot-overrides/board-richards.log). The prior
15-sample snapshot from `dcafb077bd` is kept in the `aot-overrides/archive`
directory.

## Results

All eight workloads passed output verification against Node in each of the
three Quench modes. Bun's Crypto
reference output failed in no-JIT, default and AOT because the fixture assigns
the undeclared global `setupEngine`. Bun's DeltaBlue AOT reference failed
because its compiled executable makes `Object.prototype` read-only. The
Crypto no-JIT comparison uses Node and QuickJS, and its default comparison
uses Node. These failed Bun references are recorded as missing in the TSV.

| Workload | No-JIT gate misses | Default gate misses | AOT gate result |
| --- | --- | --- | --- |
| Richards | RSS | — | Passes startup, runtime and RSS against both C references and Bun AOT |
| DeltaBlue | RSS | Runtime | Bun AOT reference failed output verification; native reference missing |
| Crypto | RSS | Runtime | Bun AOT reference failed output verification; native reference missing |
| RayTrace | RSS | Runtime | Startup passes; runtime misses native C++ and Bun AOT; RSS misses static C++ |
| Earley-Boyer | Runtime, RSS | Runtime, RSS | Runtime miss against Bun AOT; native reference missing |
| RegExp | Runtime, RSS | Runtime | Runtime miss against Bun AOT; native reference missing |
| Splay | Runtime, RSS | Runtime, RSS | Startup passes; runtime misses both refs, RSS misses static C++ but passes Bun AOT |
| Navier-Stokes | Runtime, RSS | Runtime | Startup passes; runtime misses C++ and Bun AOT, RSS misses C++ |

The 15-sample Navier-Stokes rerun on `0e36d6ec6e` measured QX AOT at 0.128 ms
startup, 4.887 ms runtime and 3,016 KiB peak RSS. Its image was 606,944 bytes.
Every run verified the full 128 x 128 density checksum against Node, dynamic
and static C++, and Bun AOT. It passed startup, missed runtime against C++ and
Bun, and missed RSS against C++ while passing the Bun RSS limit. The exact
board output is saved in
[`navier-stokes-0e36d6ec6e.log`](../numbers/diagnostics/navier-stokes-0e36d6ec6e.log).

The 15-sample RayTrace rerun on `f5d4fdc2d0` measured QX AOT at 0.144 ms
startup, 1.768 ms runtime and 572 KiB peak RSS. Its image was 515,200 bytes.
It passed startup against dynamic and static C++ and Bun AOT, missed runtime
against all three, and missed the static C++ RSS limit while passing dynamic C++
and Bun RSS. The tightest-reference normalized rows are in the gate TSV. The
raw run is saved at
[`board-raytrace.log`](../numbers/aot-overrides/board-raytrace.log).

The 15-sample Richards result measured QX AOT at 0.124 ms startup, 0.168 ms
runtime and 384 KiB peak RSS. Its image was 112,896 bytes. It stayed below both
C startup and runtime limits and matched dynamic C RSS exactly. The separate
three-sample run measured 0.163 ms startup and 0.199 ms runtime. It narrowly
missed both the default runtime gate against Bun and the AOT runtime gate
against static C. This spread is recorded as run variation.

The 15-sample Splay AOT reference board on pinned f5d4fdc2d0 measured QX at
0.157 ms startup, 27.243 ms runtime and 46,876 KiB peak RSS. Static C++
measured 0.366 ms, 16.630 ms and 35,996 KiB; dynamic C++ measured 0.905 ms,
21.481 ms and 36,736 KiB. Bun AOT measured 1.604 ms, 22.315 ms and 47,804
KiB. Splay passed startup and missed runtime and RSS against the tightest
static C++ limits. The exact run is saved at
[`board-splay.log`](../numbers/aot-overrides/board-splay.log).

The Bun AOT images include the Bun runtime, so their file sizes are packaged
artifacts rather than raw native code sizes. The six workloads with successful
Bun AOT reference checks all passed startup. Five passed RSS; Splay missed
against static C++. Five missed the runtime gate, while Richards passed all
three gates against the complete C and Bun reference set.

## Unified binary checkpoint (`d13a7e784d`)

The current normalized table uses the single Lua+JS `target/quench` build at
`d13a7e784d` for both language suites. Raw board logs are kept in
[`numbers/linux-d13`](../numbers/linux-d13/). The AOT rows pass the candidate
compile and output checks; failed Bun references stay marked partial or
missing. One native AOT reference is enough when a workload has only a dynamic
or static C/C++ executable. DeltaBlue's Bun AOT check failed, and its native
AOT measurement is pending validation; it remains unavailable in the current
table.

Across the 66 full workload mode checks (startup, runtime, and RSS together),
15 passed against complete reference sets, 45 failed at least one complete
gate, four used partial reference sets, and two were unavailable. Per metric
counts and the generated queue are in [`RICE.md`](../RICE.md). The gate TSV
includes the missing-reference markers, so partial passes do not count as
wins.
