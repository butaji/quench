# Primitive share measurement checks

`benches/parts.py` uses one pair of round counts for the selected Quench mode
and every C implementation. It requires the exact same stdout at each count
before reporting a slope. Whole-program output, Callgrind status, positive
counts, timeouts, and missing C compilers are checked; failed rows are reported
as uncredited. The four-worker measurement path is retained.

On the pinned release image `4b0efcdd8df3dcb5b0e96bf3afa8624c75a6a7463cbe6db07ecbbeecb939310c`,
`benches/parts.py --quench target/round/shared/quench --mode aot deltablue`
verified the full DeltaBlue answer and reported 13,273,315 instructions. The
shared-size primitive slopes (C / Quench AOT instructions per step) were:

| Primitive | C | Quench AOT |
| --- | ---: | ---: |
| `plan-run` | 12.5 | 63.2 |
| `short-lists` | 20.5 | 205.5 |
| `work-list` | 11.0 | 158.0 |
| `constraint-choice` | 20.4 | 72.7 |

These shares are estimates of mapped regions, not full-workload attribution.
The sparse fill counterexample and rejected dynamic-fill trial are recorded in
[`lua-fill-sparse.md`](lua-fill-sparse.md).

These primitive slopes use each standalone source file as written. They do not
include the deep-recursion `START` prelude that `benches/run.py` adds to its
timed benchmark programs, so the two measurement scopes can produce different
slopes even with the same runtime image.
