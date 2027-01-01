# 0ffacc Linux competitive board

The board measures the pushed 0ffacc release image pinned in [provenance.txt](provenance.txt). The normalized 198-row gate table is [linux-gates.tsv](linux-gates.tsv); raw logs and fixture hashes are retained beside it.

There are 12 partial JS rows and 3 unavailable Crypto AOT rows. Metric totals below exclude partial and unavailable reference sets. Full-workload totals use all workloads in the denominator, with complete-reference totals in parentheses.

| Suite | Mode | Metric passes | Full workloads passing |
|---|---|---:|---:|
| Lua | no-JIT | 36/42 | 9/14 |
| Lua | default | 34/42 | 7/14 |
| Lua | AOT | 31/42 | 5/14 |
| JavaScript | no-JIT | 9/21 | 0/8 (0/7 complete) |
| JavaScript | default | 15/21 | 2/8 (2/7 complete) |
| JavaScript | AOT | 9/15 | 1/8 (1/5 complete) |

Across the 66 suite/mode workload groups, 24 pass every metric. Across 183 fully referenced metric rows, 134 pass.

Compared with the common fully referenced rows in linux-7abd, lower/higher/equal normalized ratios are: Lua no-JIT 17/25/0, Lua default 26/16/0, Lua AOT 13/17/12; JavaScript no-JIT 6/15/0, JavaScript default 12/9/0, JavaScript AOT 6/7/2. Whole-workload switches are limited to Lua no-JIT: Bounce and JSON pass→miss, Towers miss→pass. No other complete-reference workload switched.
