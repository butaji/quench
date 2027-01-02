# Selector trial decision

Reject the selector profile for release. The primary board was mixed (92 lower, 70 higher and 21 tied normalized metrics among 183 fully referenced metrics) and its three default Lua full-workload gains did not repeat in the corrected ABBA sample. Storage missed startup in both selector repeats. Towers no-JIT RSS also increased in one selector repeat. The trial reduced the static span occupied by selected functions, but that does not establish a runtime or residency win.

The first ABBA attempt is excluded: its control path had been overwritten with the candidate binary. Only the 16 hash-verified logs in `abba/` count as the corrected retest.
