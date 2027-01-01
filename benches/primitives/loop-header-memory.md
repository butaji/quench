# Loop-header memory facts

`loaded-by` estimates whether keeping a value in a register is useful across a
loop. Header values that are already in memory can change that estimate. A
`CALLS` loop forces carried values to memory in `print-repeated`, so counting
those values again as a special loop-header preference can make an inner branch
store and reload values unnecessarily.

A private CALLS-only guard reduced the `splice.lua` work count at 10,000 rounds
from 1,584,438 to 1,514,466 instructions. The 7abd control was 1,514,444; all
three versions printed `1024279`. The private guard skipped the header-memory
adjustment when the loop opener carried `CALLS`. A disassembly showed the
candidate carrying `r9` and `rsi` across the bounds branch instead of storing
and restoring them.

Upstream commit f4ef0e5fdb then supplied a broader condition: `loop-start`
returns a header only when at least eight values start in registers
(`CROWDED 8`). This subsumes the CALLS-only guard while retaining the
preference for loops with substantial register pressure. The integrated
CROWDED version is the shipped source and is validated by the release suite.
The private CALLS-only ablation used QX
`d4562176c1f45d437eb638f8ae0e0a2e0acc98b5bc957228704029e2899ea607` and Quench
`b8dabc79ebe946a193f23c7270d6096db8fd6656029be6b0d5614263f48b9b61`; it passed
all 97 work rows and the then-current 114-algorithm answers check. These hashes
are trial provenance, not the integrated release binaries.
