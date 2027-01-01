# Same-width memory test fusion

The x86-64 printer now uses `test dword ptr [address], imm32` for the existing
`&`-then-branch case when its source is a prior `load4` and the mask is a
32-bit word. The test keeps the original 32-bit width: upper bits of the
immediate cannot affect zero versus nonzero after the source's zero extension.
Other load widths and cases without the existing proof keep their old path.

This was measured on the same `a0bb6449b9` source with a two-stage QX build.
Control Quench SHA-256 is
`4951b44cbbabf61a773e54036640be79ed4579596e9efb7f12cf9c4b8c686b1a`; trial
Quench SHA-256 is
`65725abe472585fff6a9f2497a1930ea5752cfb022020ab35c038bdce255de0e`.
Both images are 4,878,336 bytes; QX is 581,632 bytes in both builds.

| Verified workload and mode | Input | Control instructions | Trial instructions | Change | Image bytes |
| --- | --- | ---: | ---: | ---: | ---: |
| Havlak AOT | `1 1 1` | 1,009,966,150 | 1,002,716,241 | −7,249,909 | 350,368 → 349,776 |
| DeltaBlue AOT | `1 1000` | 13,271,456 | 13,216,471 | −54,985 | 330,848 → 330,400 |
| CD AOT | `1 10` | 10,755,673 | 10,742,015 | −13,658 | 212,064 → 212,240 |

Matched full-run Callgrind instruction deltas were −1,482 for DeltaBlue no-JIT
`1 10`, −11,294 for DeltaBlue default `1 10`, −3,616 for CD no-JIT `1 2`,
−24,718 for CD default `1 2`, −121,330 for JS vector-append no-JIT at 60,
−121,577 for its default run, and −1,206 for its AOT run. The AOT
vector-append image remained 78,896 bytes.

The JS vector-append `benches/round.py --code --language js` comparison matched
all outputs. Candidate C / AOT / default / no-JIT slopes were 11.65 / 25.59 /
97.97 / 415.86 instructions per step; matched control slopes were 11.65 / 25.61
/ 98.99 / 417.88. The C control is unchanged. CD's AOT text shrank from
201,414 to 201,234 bytes and its blocks from 204,912 to 204,760, but the final
ELF grew 176 bytes because `qx/lines.qc` packed code into 16-byte lines and
recalculated legal starts. Havlak's final ELF shrank 592 bytes.

Candidate work checks passed 64/64, and all hard operation gates passed. Seed
case 25 covers a high-bit mask, a partial store, and a rare call; the generated
path preserves the old load across both mutations. The full release suite
passed on the candidate.
