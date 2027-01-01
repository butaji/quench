# Vector operation probes

These C/Lua pairs separate growth/copy, index movement and dense reads in the
Vector implementation used by CD, DeltaBlue and Havlak. `vector-growth`
mirrors `JsonArray:add` through `Vector:append`; `vector-growth-call` keeps the
stock `alloc_array` helper and Lua method dispatch around that same append
loop. `vector-append` is retained as the earlier combined growth and read
proxy.

| Probe | One step | C | AOT | Default | No-JIT |
| --- | --- | ---: | ---: | ---: | ---: |
| `vector-append` | one element, with geometric growth and copy | 11.65 | 26.15 | 40.10 | 201.38 |
| `vector-growth` | one element with explicit capacity doubling and copy | 10.97 | 88.33 | 73.27 | 300.46 |
| `vector-growth-call` | one element with `alloc_array` and `Vector:append` calls | 10.97 | 119.59 | 166.13 | 595.76 |
| `vector-fields` | one first/last index update at bounded span | 3.50 | 15.04 | 20.17 | 219.81 |
| `vector-read` | one dense indexed element read | 0.64 | 7.00 | 15.02 | 71.11 |

Numbers are Callgrind instructions per step from `benches/round.py`. The first
four rows were measured on source revision `8c482e2b42` with the pinned release copies of
`target/round/shared/qx` (SHA-256
`c3a76fbcb64d3b66c69656ced3077a6f3a733c27cfa9cfe7e21ce1314ee4000a`) and
`quench` (SHA-256
`4b0efcdd8df3dcb5b0e96bf3afa8624c75a6a7463cbe6db07ecbbeecb939310c`).
The stock-call row was measured on `937a08bbe3` with the exact pinned Quench
image SHA-256 `9a6d0a2dabf0fa6053cec4754b19ec3b9da34389ef6643ec1c9b17ca6c14f627`.

All four probes matched their C checksums at 0, 1 and 7 rounds in C, AOT,
default and no-JIT: append/read printed 0, 500500 and 3503500; index movement
printed 0, 973980 and 6817860. `vector-fields` makes both index fields affect
the checksum and changes which index advances when their span reaches 32.
`vector-growth` starts with ten storage slots, doubles capacity, copies each
old dense prefix, and then sums the 1,000 values. This is the explicit
`storage.n` growth/copy path missing from the combined append proxy.
On the same 937a image, the direct `vector-growth` control was 10.97 / 90.01 /
77.80 / 297.18 instructions per element in C / AOT / default / no-JIT. The
stock-call variant is 10.97 / 119.59 / 166.13 / 595.76. The 8c `--code`
attribution below applies only to the direct growth probe.
`vector-growth-call` uses the same C worker and outputs, while the Lua source
uses the stock helper and metatable method boundary. It keeps the costs of
method lookup and `alloc_array` in the Lua count. Its 937a AOT trace attributes
38.95 instructions per element to copying, 36.95 to append/index work, 17.98
to caller and dispatch work, and 10.99 to summing; `alloc_array` is inlined,
while a direct `Vector:append` call remains. The other 14.72 includes setup,
growth and collection work.
The direct-growth AOT trace attributes 36.42 instructions per element to copying,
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
python3 benches/round.py vector-append vector-growth vector-growth-call vector-fields vector-read
```
