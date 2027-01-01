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

The 937a AOT `--code` trace separates the gap from C. Retention spends 5,417.50
of 12,573.94 instructions per tree scanning and forwarding 61.82 objects.
Churn spends 563.47 instructions on that scan/copy work, but 3,650.02 in
`str-join-part` and 469.05 in `join-again`. Both inner array loops take six
instructions for each of 288 remaining elements. Those loops have no generic
field calls or per-element checks. The retained case is led by copying
collection work; the churn case is led by string assembly. This is a focused
payload comparison, not a measurement of the full Splay tree algorithm.

## Default-mode window sizes

A larger low/high window reduced the default-mode slope as hot code became
available: retained/churn measured 147,814 / 106,200 instructions per tree at
100→300 rounds, 61,332 / 56,837 at 500→1,000, and 33,123 / 28,694 at
3,000→5,000. No-JIT at 3,000→5,000 measured 94,328 / 90,899. These are
`run_callgrind` instruction slopes from `run.START['js']` plus the probe, on
Quench SHA-256 `d5b8516ec67c09b32d3662b71964759d3cb150f0427d0cc7c74f2c6ceb017c7f`.
Checksums matched for every window. The first short default window includes
JIT compilation work and must not be read as a warm-loop cost.

The independent native `--costs` run emitted its first two blocks (2,545 B)
at 254 retained / 318 churn rounds; the next two blocks (3,368 B) appeared at
1,230 rounds in both. Four blocks were still emitted at 30,000 rounds. This
confirms the tree-size contribution depends on the sampled window.

The 91 primitive scripts matched across no-JIT, default and AOT at rounds 1,
3 and 40 using `tests/answers.py`. Both payload probes also matched C and all
Quench modes at rounds 63, 64 and 65, across the retention ring boundary; the
checksums were 301760, 306560 and 308992. The 100/300 samples printed 393280
and 881728 in every mode.
