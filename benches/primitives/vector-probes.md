# Vector operation probes

These C/Lua pairs separate growth/copy, index movement and dense reads in the
Vector implementation used by CD, DeltaBlue and Havlak. `vector-growth`
mirrors `JsonArray:add` through `Vector:append`; `vector-append` is retained as
the earlier combined growth and read proxy.

| Probe | One step | C | AOT | Default | No-JIT |
| --- | --- | ---: | ---: | ---: | ---: |
| `vector-append` | one element, with geometric growth and copy | 11.65 | 26.15 | 40.10 | 201.38 |
| `vector-growth` | one element with explicit capacity doubling and copy | 10.97 | 88.33 | 73.27 | 300.46 |
| `vector-fields` | one first/last index update at bounded span | 3.50 | 15.04 | 20.17 | 219.81 |
| `vector-read` | one dense indexed element read | 0.64 | 7.00 | 15.02 | 71.11 |

Numbers are Callgrind instructions per step from `benches/round.py`. They were
measured on source revision `8c482e2b42` with the pinned release copies of
`target/round/shared/qx` (SHA-256
`c3a76fbcb64d3b66c69656ced3077a6f3a733c27cfa9cfe7e21ce1314ee4000a`) and
`quench` (SHA-256
`4b0efcdd8df3dcb5b0e96bf3afa8624c75a6a7463cbe6db07ecbbeecb939310c`).

All four probes matched their C checksums at 0, 1 and 7 rounds in C, AOT,
default and no-JIT: append/read printed 0, 500500 and 3503500; index movement
printed 0, 973980 and 6817860. `vector-fields` makes both index fields affect
the checksum and changes which index advances when their span reaches 32.
`vector-growth` starts with ten storage slots, doubles capacity, copies each
old dense prefix, and then sums the 1,000 values. This is the explicit
`storage.n` growth/copy path missing from the combined append proxy.
The AOT hot-loop trace attributes 36.42 instructions per element to copying,
26.96 to insertion and index work, and 10.99 to the sum: 74.36 of 88.33.
The rest is initialization, allocation, resize entry and collection work.
Capacity doubling copies 1,270 prior elements per 1,000 appends; 1,263 copies
are in the repeated hot path. Count, nil and room checks remain around the
append path.
`vector-read.c` uses one memory barrier after each 1,000-element scan so the C
compiler may vectorize within the scan but cannot reuse one scan for every
round.

Reproduce the instruction comparison with:

```sh
python3 benches/round.py vector-append vector-growth vector-fields vector-read
```
