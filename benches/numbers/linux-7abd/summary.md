# Linux board: 7abd366e31

Pinned image: [provenance](provenance.txt), with fixture checksums in
[fixtures.sha256](fixtures.sha256). The raw 15-start Lua and 3-run JavaScript
logs are retained alongside the normalized [gate TSV](linux-gates.tsv).

The normalized board has 198 rows: 195 measured and 3 unavailable. Twelve
measured rows have incomplete references and are marked `missing_ref`; they are
not credited as complete comparisons. They are Crypto no-JIT/default (Bun),
DeltaBlue AOT (Bun), and RegExp AOT (native C). Three Crypto AOT rows are
unavailable because both AOT references failed output verification. The
separate Earley-Boyer override adds verified dynamic/static C and Bun AOT
references without replacing the partial primary log. Its 15-run sensitivity
result is retained separately; the normalized board uses the 3-run protocol.

Metric and full-workload pass counts exclude partial or unavailable
references. JavaScript full-workload columns use all eight workloads, with
the complete-reference denominator in parentheses.

| Suite | Mode | Metric passes | Full workloads passing (all workloads) |
|---|---|---:|---:|
| Lua | no-JIT | 38/42 | 10/14 |
| Lua | default | 33/42 | 7/14 |
| Lua | AOT | 31/42 | 5/14 |
| JavaScript | no-JIT | 9/21 | 0/8 (0/7 complete-reference) |
| JavaScript | default | 15/21 | 2/8 (2/7 complete-reference) |
| JavaScript | AOT | 9/15 | 1/8 (1/5 complete-reference) |

Compared with linux-f278 on common fully referenced rows, lower normalized
ratios (improvements) / higher ratios (regressions) / ties were: Lua no-JIT
15/27/0, default 16/26/0, AOT 9/22/11; JavaScript no-JIT 9/12/0, default
8/13/0, AOT 5/9/1. Whole-workload flips were Lua no-JIT Bounce miss→pass and
Towers pass→miss, and Lua default Richards pass→miss. No JavaScript or Lua AOT
full-workload pass changed.

The separate 15-run Earley-Boyer AOT sensitivity measured 8.342 ms against
20.520 ms in its 3-run override. Both measurements miss the native runtime
target; the sensitivity is evidence that the short run was noisy, not a
replacement for the primary board.

The 7abd JS RSS ratios versus the selected references are recorded per row in
the TSV. Against f278, the notable movements were no-JIT Richards 0.303→0.268,
default Earley-Boyer 0.243→0.221 and Richards 0.0441→0.0378; the comparison
uses the same pinned reference executables and does not credit any partial
reference row.
