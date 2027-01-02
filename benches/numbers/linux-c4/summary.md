# Linux board at c4df49167c

This is the latest complete 22-workload board in the repository. It measures source `c4df49167c`; later commits are not represented. See [provenance.txt](provenance.txt) for exact pins and protocol.

Each pass requires startup, runtime, and RSS to be at or below every applicable reference limit. Partial references are excluded.

| Suite | Mode | Pass | Fail | Incomplete |
|---|---|---:|---:|---:|
| Lua | no-JIT | 9/14 | 5 | 0 |
| Lua | default | 1/14 | 13 | 0 |
| Lua | AOT | 4/14 | 10 | 0 |
| JavaScript | no-JIT | 0/7 | 7 | 1 |
| JavaScript | default | 2/7 | 5 | 1 |
| JavaScript | AOT | 0/5 | 5 | 3 |

Across 66 workload-mode groups, 16 pass, 45 fail, and 5 are incomplete. Passes: Lua no-JIT CD, DeltaBlue, Havlak, JSON, List, Permute, Queens, Sieve, Storage; Lua default JSON; Lua AOT JSON, Mandelbrot, Permute, Storage; JavaScript default DeltaBlue and Richards. Individual external metric rows pass 114/183 complete-reference rows. Incomplete groups are Crypto no-JIT/default/AOT, DeltaBlue AOT, and RegExp AOT. The Earley-Boyer AOT override has verified dynamic/static C and Bun AOT references and is complete.

## Raw mode ordering

Strict comparisons use exact logged startup, full-run, and peak RSS values. Ties fail.

| Transition | Startup | Runtime | RSS |
|---|---:|---:|---:|
| AOT < default | 21/22 | 21/22 | 21/22 |
| Default < no-JIT | 7/22 | 18/22 | 0/22 |

No workload passes all three strict metrics. These results are separate from external reference gates.

Paired diagnostics do not replace board medians. Default < no-JIT startup/runtime/RSS: Lua Havlak 0/15, 5/5, 0/5; JS Earley-Boyer 12/15, 0/5, 0/5; JS RegExp 15/15, 3/5, 0/5; JS Splay 14/15, 4/5, 0/5. Paired TSVs retain each observation and input/image hash.
