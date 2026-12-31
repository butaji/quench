# Single-byte scan in RegExp

The `scan` kernel measures Json delimiter scanning and serves as a partial
RegExp first-character mapping. In `re-search`, the first-character path calls
`byte-at-or-end` to find a literal byte before trying the rest of the pattern.
`byte-at-or-end` calls `scan-text` with both line and escape handling disabled.
`scan-text` checks complete 8-byte words and then scans the tail byte by byte.
It returns the matching position or the end position as the no-match sentinel.

The RegExp caller already checks the end sentinel before entering the matcher
when a first-character search is active. I inspected this path for a direct
`position < end` fact and a second no-match check. The check is already
present in `re-search`; another equality check would repeat it. I found no
additional single-byte search fact that removes a bounds check safely, since
the word load in `scan-text` must remain guarded by `p + 8 <= end`.

The benchmark's `scan` source measures repeated delimiter searches with
`indexOf`. It is a cost probe for the same word scan, not a direct
measurement of the JS V8 v7 RegExp engine. The dedicated `first-character`
probe measures that RegExp prefilter on texts without its literal byte.

On Linux x86-64, `python3 benches/round.py --code --language js scan` measured
49.95 instructions per step in C, 171.11 in AOT, 247.63 in default, and
1,019.16 in no-JIT. GCC's C loop calls `strchr` for the delimiter. The QX
path handles one-byte `indexOf` through `text-in`, then `byte-at-or-end` and
the guarded 8-byte `scan-text` loop. Its hot code still includes length and
position setup around the scan; the primitive is a useful cost probe, not a
claim that this kernel matches the library call cost of C.
