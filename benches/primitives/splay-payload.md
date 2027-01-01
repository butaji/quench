# Splay payloads

The V8 v7 Splay source builds a depth-five payload per node. Each tree has 63
objects; its 32 leaves hold a ten-element array and a string assembled from one
key tag. These probes isolate that payload work from the splay rotations.

`tree-payload-retain` keeps the most recent 64 payload roots and reads the
whole ring again after the build loop. `tree-payload-churn` drops each payload
after its first read and keeps only 64 scalar checksums. Both produce the same
checksum. The C worker uses typed node and string arrays, resetting a slot for
churn and replacing one slot at a time for retention.

## Callgrind instructions per payload tree

| Probe | C | AOT | Default | No-JIT |
| --- | ---: | ---: | ---: | ---: |
| `tree-payload-retain` | 5,432.31 | 12,573.94 | 149,101.14 | 93,085.94 |
| `tree-payload-churn` | 5,673.00 | 10,367.82 | 106,533.07 | 91,321.79 |

Measured on `937a08bbe3`, Quench SHA-256
`9a6d0a2dabf0fa6053cec4754b19ec3b9da34389ef6643ec1c9b17ca6c14f627`. The
sample used 100 and 300 payload trees with `benches/round.py --language js
--rounds 100`; both samples exceed the 64-root ring, so its extra final read is
a constant cost removed by the slope. The default-mode sample is a fixed-window
count and includes any JIT compilation triggered within that window; it is not
a steady-state runtime claim.

`--code` shows the AOT gap against C: C uses direct typed-node fields and
array/string reads, while Quench retains tagged-slot decoding, pointer-range
checks and calls on the field path. This is a focused payload comparison, not
a measurement of the full Splay tree algorithm.

The 91 primitive scripts matched across no-JIT, default and AOT at rounds 1,
3 and 40 using `tests/answers.py`. Both payload probes also matched C and all
Quench modes at rounds 63, 64 and 65, across the retention ring boundary; the
checksums were 301760, 306560 and 308992. The 100/300 samples printed 393280
and 881728 in every mode.
