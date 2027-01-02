# Rejected capacity and chained-store trials

These are private diagnostics on the exact c4df control, not production changes.

## `roomy?` capacity arithmetic

Base: `ca3585bfb5c81749ed53768bdd0f692b9130d7f4`. Control Quench SHA-256 `08fdb157a0caa6f1b9f8df8290c237adac1e6e667812886fac13814406c6199d`; candidate SHA-256 `0dbec673ab13fad5482835682087d33b40d2b47ca13df93bf8f971f0c262e084`. Both images are 10,883,072 bytes. QX was identical: `76b2036a7549479c1050e2c56b542047e46a72fd609fbd35c6232b0e79c61322`.

The candidate replaced `(n+2)<<19 <= load8(b,0)` with `n <= (load8(b,0) >>> 19)-2`. The arithmetic is equivalent for the nonnegative 32-bit counts at all four call sites, with the original capacity shift representable. Boundary checks included capacities 0, 1, 2, 511, 512, 513 and adjacent counts, plus signed-header extremes.

Standard `round.py --code` vector-append results, instructions per step:

| Language | Mode | Control | Candidate | Delta |
| --- | --- | ---: | ---: | ---: |
| Lua | C | 11.65 | 11.65 | 0 |
| Lua | AOT | 25.12 | 26.12 | +1 |
| Lua | default | 32.85 | 33.85 | +1 |
| Lua | no-JIT | 194.61 | 195.62 | +1.01 |
| JS | C | 11.65 | 11.65 | 0 |
| JS | AOT | 24.80 | 25.80 | +1 |
| JS | default | 98.19 | 99.19 | +1 |
| JS | no-JIT | 432.42 | 433.43 | +1.01 |

Round output checks matched. queue-roots (400), Lua `lua.lua`, `lua-extra.lua`, `loaded.lua`, JS `shared.js`, `sized.js`, and AOT `growing-lists.lua` (262144) and `interleaved.lua` (524288) also matched. Reject: one extra instruction per step in every Quench mode on both faces.

## Guarded direct chained put-back

Base is `c4df49167c19b12c83e49341f74c7cc899fb8a32`; control Quench `d40abe218209c09d390f503a5f1448c6d98e926e8edbf8c1a7ef80838b83f0d6`, candidate `291de2f4ec104093b5bc7a72b1a9188811d3b905f6b6054602c5a590a1447d8e`, each 10,883,072 bytes; both use QX `76b2036a7549479c1050e2c56b542047e46a72fd609fbd35c6232b0e79c61322`.

The candidate added a `put-like` arm for an ordinary object whose inline layout word matches the site, retaining the existing `met-base` and setter fallback for other layouts. The arm was restricted to nonnegative layout words and `K-TABLE` objects, so it did not bypass Lua outside slots or non-table layouts. Focused `tests/updates.lua` and `tests/construct.js` output matched control in default and no-JIT. `round.py` verified answers in C and all Quench modes.

| Probe | Mode | Control | Candidate | Delta |
| --- | --- | ---: | ---: | ---: |
| Lua pairs | C | 10.68 | 10.68 | 0 |
| Lua pairs | AOT | 33.25 | 33.25 | 0 |
| Lua pairs | default | 160.73 | 160.73 | 0 |
| Lua pairs | no-JIT | 483.79 | 483.79 | 0 |
| Lua scalar-impulse | C | 2.38 | 2.38 | 0 |
| Lua scalar-impulse | AOT | 16.25 | 16.25 | 0 |
| Lua scalar-impulse | default | 67.40 | 67.40 | 0 |
| Lua scalar-impulse | no-JIT | 248.50 | 262.50 | +14.00 |
| Lua vector-class | C | 15.00 | 15.00 | 0 |
| Lua vector-class | AOT | 114.89 | 114.89 | 0 |
| Lua vector-class | default | 360.73 | 360.73 | 0 |
| Lua vector-class | no-JIT | 1629.14 | 1629.14 | 0 |
| JS pairs | C | 10.68 | 10.68 | 0 |
| JS pairs | AOT | 30.81 | 30.81 | 0 |
| JS pairs | default | 214.56 | 214.56 | 0 |
| JS pairs | no-JIT | 618.89 | 618.89 | 0 |
| JS vector-class | C | 15.00 | 15.00 | 0 |
| JS vector-class | AOT | 95.00 | 95.00 | 0 |
| JS vector-class | default | 477.31 | 477.31 | 0 |
| JS vector-class | no-JIT | 1758.26 | 1758.26 | 0 |
| Lua pair-forces | C | 36.00 | 36.00 | 0 |
| Lua pair-forces | AOT | 36.80 | 36.80 | 0 |
| Lua pair-forces | default | 134.36 | 134.36 | 0 |
| Lua pair-forces | no-JIT | 823.20 | 823.20 | 0 |

Reject: there is no improvement in the paired math probes or NBody consumers, and scalar-impulse no-JIT regressed by 14 instructions per edge.
