# Affine link instruction comparison

On Linux x86-64, `benches/round.py --code --language js affine` compared the
pinned 2dca Quench image with the 3a1 pre-regression image. Both probes used
the same `affine.js`, `affine.c`, round counts, compiler and Callgrind settings.
The runner reported identical answers in C, AOT, default and no-JIT modes.

| Mode | 3a1 | 2dca | Change |
| --- | ---: | ---: | ---: |
| C | 7.17 | 7.17 | 0.00% |
| AOT | 26.73 | 27.73 | +3.74% |
| Default | 44.51 | 45.53 | +2.29% |
| No-JIT | 202.39 | 206.50 | +2.03% |

The C hot loop is unchanged: multiply the scale, add the offset, mask the
12-bit residue and store it. In the 3a1 AOT hot path, the residue guard is
`test rcx,rcx; jge`, followed by the mask. The 2dca image uses
`cmp rcx,-1; jle` and reaches the mask through an `and rcx,0xfff; jmp` block.
That extra jump is on the positive-residue path and matches the one-instruction
AOT increase per step.

To isolate the identity added at 2dca, I also used the independently rebuilt
noidentity image from 2dca source with only
`(x<0)==0 => -1<x` removed. A seed-matched QX was built from that source, then
used to build Quench. Its SHA-256 is
`524f503d357fd69fa6cd6d2bbbab975d23f8042595e209e0bf86f67efb96ac91`
(4,931,584 bytes); its producer QX SHA-256 is
`2f82964acb7b1959d046fe510661e3a4a3b90fb99a6e8abcdbcc0b25f636a8ca`.
The noidentity mode counts are:

| Mode | 3a1 | 2dca with identity | 2dca without identity |
| --- | ---: | ---: | ---: |
| C | 7.17 | 7.17 | 7.17 |
| AOT | 26.73 | 27.73 | 26.73 |
| Default | 44.51 | 45.53 | 44.50 |
| No-JIT | 202.39 | 206.50 | 203.41 |

Removing the identity restores the AOT count and nearly restores default and
no-JIT counts. The noidentity AOT disassembly also returns to the `test/jge`
modulo guard. This isolates the new identity as the source of the affine
regression in this probe; it does not establish a full-workload result.

Pinned runtime SHA-256 values:

- 2dca with identity: `4129149495755d5b83faefe91a26d4e0ca9fbf13fd5d202cec4d1c48335eda8d`
  (4,915,200 bytes)
- 3a1: `7531628b93c28850a52dd566db8c17cc6cdb3b0c784538b25ccd58f1496f4d3d`
  (4,935,680 bytes)
- 2dca without identity: `524f503d357fd69fa6cd6d2bbbab975d23f8042595e209e0bf86f67efb96ac91`
  (4,931,584 bytes)

Reproduce each measurement with its pinned `target/round/shared/quench` and
`python3 benches/round.py --code --language js affine`.
