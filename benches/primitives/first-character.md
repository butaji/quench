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
