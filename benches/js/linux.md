# Linux V8 v7 diagnostics

## Method

Measured from clean baseline `845d5c54cb` with `bench/v8v7.py`, one workload per invocation, `--runs 3`, and alternating launch order. Each case ran setup, one iteration, and teardown. Output was checked against Node. Startup ran the same definitions without invoking the cases. Run time includes workload setup, one iteration, and teardown. Peak RSS is the highest full-run process measurement among three launches.

The fixture is V8 `7.0.276.38` from the tagged `v8/v8` repository. References were Node `--jitless` for no-JIT and Node for default. All 8 workloads passed output verification in both modes. Ratios below are Quench divided by its mode's reference. Limits are startup ≤0.75, run ≤0.50, and peak RSS ≤0.25. A ratio above its limit is a gate miss. Five of eight workloads meet every no-JIT gate. Three of eight meet every default gate.

Reproduce both Richards mode rows from the clean baseline tree with `timeout 59 python3 bench/v8v7.py --reference no-jit 'node --jitless' --reference default node --runs 3 /tmp/v8v7 richards`.

## Results

| Workload | Mode | Startup ms | Run ms | Peak RSS MiB | Reference ratios: start / run / RSS | Gate misses |
| --- | --- | ---: | ---: | ---: | --- | --- |
| Richards | no-JIT | 0.475 | 1.620 | 0.43 | 0.017 / 0.070 / 0.019 | — |
| Richards | default | 0.468 | 4.805 | 1.91 | 0.030 / 0.195 / 0.056 | — |
| DeltaBlue | no-JIT | 0.856 | 2.475 | 0.69 | 0.033 / 0.070 / 0.030 | — |
| DeltaBlue | default | 0.598 | 5.308 | 1.97 | 0.035 / 0.240 / 0.067 | — |
| Crypto | no-JIT | 1.170 | 31.290 | 0.97 | 0.063 / 0.350 / 0.041 | — |
| Crypto | default | 1.222 | 28.310 | 2.90 | 0.077 / 1.152 / 0.083 | run |
| RayTrace | no-JIT | 0.698 | 10.023 | 0.69 | 0.040 / 0.270 / 0.028 | — |
| RayTrace | default | 0.759 | 15.905 | 2.09 | 0.044 / 0.481 / 0.052 | — |
| Earley-Boyer | no-JIT | 3.759 | 29.043 | 10.01 | 0.194 / 0.482 / 0.303 | peak RSS |
| Earley-Boyer | default | 3.823 | 52.210 | 10.70 | 0.200 / 1.113 / 0.236 | run |
| RegExp | no-JIT | 2.258 | 35.661 | 8.40 | 0.111 / 0.527 / 0.271 | run, peak RSS |
| RegExp | default | 2.283 | 37.000 | 9.53 | 0.120 / 0.593 / 0.202 | run |
| Splay | no-JIT | 0.497 | 85.255 | 58.38 | 0.030 / 0.426 / 0.646 | peak RSS |
| Splay | default | 0.490 | 56.092 | 60.23 | 0.030 / 0.729 / 0.531 | run, peak RSS |
| Navier-Stokes | no-JIT | 0.840 | 21.409 | 3.05 | 0.055 / 0.299 / 0.105 | — |
| Navier-Stokes | default | 0.825 | 45.048 | 5.34 | 0.049 / 1.368 / 0.136 | run |

## Host and limits

Linux x86_64, kernel `6.18.64`, Debian glibc `2.41`, Node `v24.22.3`, Python `3.12.14`. CPU model is AMD EPYC 9V45. Container quota is 4 CPUs and 16 GiB memory. These are single-iteration compatibility and diagnostic measurements, not a steady-state score. AOT is not measured here.
