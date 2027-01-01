# Loop form unboxing

Commit `ebd7c22a0e` added preheader unboxing in `slot-guessed`. On the Linux
Callgrind operations probe, it improved the empty loop but added spills to
the ordinary default-mode boolean and call cases. Restricting that unboxing
to questions with no form wish (`q+32 == 0`) removes the extra spills where a
speculative side exit may need the tagged value.

| Case, default instructions per operation | 8c comparison | ebd7 unguarded | guarded |
| --- | ---: | ---: | ---: |
| Empty loop, net | 18.0 | 16.0 | 18.0 |
| `if truth`, gross / net | — | 28 / 3.0 | 27 / 2.2 |
| `if not`, gross / net | — | 24 / 2.0 | 23 / 1.2 |
| `call 3`, gross / net | — | 21 / 2.5 | 21 / 1.5 |

No-JIT remained unchanged in all four cases: 33.0, 15.2, 9.2, and 116.0.
The unguarded boolean cases add a spill and reload. Their gross operation
cost drops by one instruction with the guard, and their net cost returns to
the 8c comparison. `call 3` has the same gross count in both variants; its
net comparison changes with the loop intercept. The guard also gives up the
two-instruction empty-loop gain. This is a targeted correction, not an
across-the-board improvement.

The measurements came from the existing operations suite with
`python3 bench/operations.py QUENCH --report --mode default --operation 'if truth' --operation 'if not' --operation 'call 3'`.
The 8c and ebd7 releases differ by four commits and eight source files, so
their comparison is not an isolated attribution. The guarded comparison is
isolated to the `q+32 == 0` condition on the ebd7 preheader-unbox branch. The
guarded image was rebuilt from current source. Existing release gates are
kept unchanged.
