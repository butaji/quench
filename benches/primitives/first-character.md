# RegExp first-character scan

The `first-character` probe runs `/#\d/` against seven 300-byte texts that
contain no `#`. The RegExp engine's `re-search` first-character path uses
`byte-at-or-end`, which calls the `scan-text` byte or word scanner before
running the rest of a pattern. The C reference measures the same miss case
with `memchr`.

This isolates the prefilter cost. It does not model full pattern matching,
captures, or successful matches. See [scan](scan.md) for the shared scanner
and its bounds checks, and the [full RegExp workload](../js/regexp.md) for
engine-level results.

Linux x86-64 `benches/round.py --code --language js first-character` measured
0.38 instructions per step in C, 3.50 in AOT, 3.67 in default, and 3.57 in
no-JIT. `benches/run.py` measured 0.03, 0.12, 0.09, and 0.12 ns per step in
the same order. The output matched across all modes. The emitted AOT body
uses the `re-search` first-character path and then returns on the end
sentinel; the C reference delegates the scan to `memchr`.
