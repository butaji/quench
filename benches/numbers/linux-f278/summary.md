# f278 Linux competitive board

Pinned source `f27804e067`; Quench SHA-256
`bce9bc1b08faf829d501b887bee417c884233e4a4fe6537bbaa452528217ef1b`
(5,267,456 bytes). Reference versions and run protocol are in
[provenance.txt](provenance.txt); fixture checksums are in
[fixtures.sha256](fixtures.sha256).

The normalized board has 198 rows: 195 measured and 3 unavailable. Twelve
partial rows carry `missing_ref` and are uncredited: Crypto no-JIT/default
(Bun), DeltaBlue AOT (Bun), and RegExp AOT (native C). Three Crypto AOT rows
are unavailable because both AOT references failed verification. No missing
reference is counted as a pass. The separate Earley-Boyer override adds
verified dynamic/static C references and Bun AOT; its original partial primary
log remains preserved.

Metric pass counts exclude every partial or unavailable reference. JavaScript
full-workload counts use all eight workloads in the denominator; complete-reference
counts are shown in parentheses.

| Suite | Mode | Metric passes | Full workload passes (all workloads) |
|---|---|---:|---:|
| Lua | no-JIT | 37/42 | 10/14 |
| Lua | default | 33/42 | 8/14 |
| Lua | AOT | 31/42 | 5/14 |
| JavaScript | no-JIT | 11/21 | 0/8 (0/7 complete-reference) |
| JavaScript | default | 15/21 | 2/8 (2/7 complete-reference) |
| JavaScript | AOT | 9/15 | 1/8 (1/5 complete-reference) |

Compared with linux-937a on common complete-reference rows, lower normalized
ratios (improvements) / higher ratios (regressions) / ties were: Lua no-JIT 26/16/0,
Lua default 31/11/0, Lua AOT 19/12/11; JavaScript no-JIT 13/8/0, default
14/7/0, AOT 4/6/2. The three newly complete Earley-Boyer AOT rows were not comparable
with linux-937a, where native C was missing. Whole-workload changes were Lua
no-JIT NBody pass→miss and Lua default Richards miss→pass. There were no
other complete-reference workload switches.
