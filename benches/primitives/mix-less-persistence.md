# LESS dropped-entry persistence trial (rejected)

Commit `440e829954` stored dropped `LESS` entry bits in the `BELIEFS` header so loop retries could skip rediscovering them. On the full work gate, the change exceeded the checked-in instruction counts for three algorithms:

| Workload | Count with persistence | Recorded count | Ratio | Result |
| --- | ---: | ---: | ---: | --- |
| `advect.js` (1 round) | 27,881,197 | 26,739,854 | 1.04x | over the 1.02x allowance |
| `sieve.lua` (10 rounds) | 3,151,702 | 2,820,530 | 1.12x | over the 1.02x allowance |
| `vector-append.lua` (100 rounds) | 3,401,302 | 2,804,197 | 1.21x | over the 1.02x allowance |

`tests/run.sh` therefore failed in `benches/work.py` with the optimization. Reverting only the `LESS` persistence change restored a green full suite; the work gate then completed without any above-limit workload. The saved work counts and 1.02x allowance were unchanged. The optimization is rejected and its runtime edits are reverted.
