# Queens occupancy probes

These focused C/Lua probes split the three occupancy lists used by
`get_row_column` and `place_queen` from the recursive search around them.
Both use the first solution rows `1, 5, 8, 6, 3, 7, 2, 4`.

| Probe | One step | C | AOT | Default | No-JIT |
| --- | --- | ---: | ---: | ---: | ---: |
| `board-lookup` | one candidate tested across row and both diagonal lists | 5.33 | 28.72 | 51.23 | 276.88 |
| `board-restore` | one setter call, with one false and one true batch per round | 3.31 | 25.19 | 90.31 | 365.19 |

Numbers are Callgrind instructions per step from `benches/round.py`. They were
measured on source revision `8c482e2b42` with pinned release QX SHA-256
`c3a76fbcb64d3b66c69656ced3077a6f3a733c27cfa9cfe7e21ce1314ee4000a` and
Quench SHA-256
`4b0efcdd8df3dcb5b0e96bf3afa8624c75a6a7463cbe6db07ecbbeecb939310c`.

The lookup probe builds eight independent boards from successive prefixes of
the solution and asks all 64 candidate squares per round. Its checksum is
114 per round. The restore probe marks all eight queens false, checks one
round-selected row and both diagonals, restores them, and checks the same
three fields again. It returns 6 per round. C barriers after the two write
batches keep the opposing stores observable.

I also compared a C bitwise-`&` lookup, valid because these arrays contain only
zero and one. It measured 5.58 instructions per candidate versus 5.33 for the
short-circuit C version, so the latter remains the reference.

Both probes matched C at 0, 1 and 7 rounds in C, AOT, default and no-JIT:
lookup printed 0, 114 and 798; restore printed 0, 6 and 42.

Reproduce the instruction comparison with:

```sh
python3 benches/round.py board-lookup board-restore
```
