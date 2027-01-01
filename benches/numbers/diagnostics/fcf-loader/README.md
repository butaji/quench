# fcf3967e42 no-JIT loader partition trial

I tested one source change on fcf3967e42: call `all-parted compiles` for every
language and mode, removing the `(or JS compiles)` guard in `qc/lua/compiler.qc`.
This adds the existing PAGE-stride partitioning to Lua no-JIT. The page-alone
probe, compiled-mode stride, far-image stride, and all heap rules stayed as
upstream defined them. The trial was reverted because startup missed four
full-workload gates.

## Pinned builds and checks

- Upstream Quench: 4,403,200 B, SHA-256
  `1152f21f87f0b3c4a7aa0d0d9430605052da5dfa24dfe07385aecc1ad4ef0862`.
- Candidate Quench: 4,403,200 B, SHA-256
  `6f5058724cf257343b5ca89aea343a014308e8a00f3588f920fe87ce6667f3d2`.
- `benches/kept.py --quench target/quench-candidate`: 155/155 goals kept.
- `bench/v8v7.py /tmp/v8v7 --runs 3`: all 24 JS outputs matched Node.
- The source guard is statically true for JS, so this edit leaves the JS
  `all-parted` call path unchanged. The retained output log is
  [`candidate-js-outputs.log`](candidate-js-outputs.log).

The Lua no-JIT board used CPU 1, 15 startup samples and 3 run samples for each
workload, with Lua 5.5.0 and LuaJIT 2.1.1737090214 as references. The four raw
batch logs are linked below. Across all 14 workloads, the candidate met 10/14
startup, 11/14 runtime and 14/14 RSS gates (35/42 total). The four startup
misses were Permute (1.36x), Sieve (0.80x), Storage (0.79x), and Towers
(0.81x). Runtime misses were Mandelbrot (1.63x), NBody (1.70x), and Towers
(1.90x). These startup ratios are relative to the fastest applicable Lua
reference and the required cap is 0.75x.

| Batch | Programs | Gates met |
| --- | --- | ---: |
| [`candidate-nojit-b1.log`](candidate-nojit-b1.log) | Bounce, CD, DeltaBlue, Havlak | 12/12 |
| [`candidate-nojit-b2.log`](candidate-nojit-b2.log) | Json, List, Mandelbrot, NBody | 10/12 |
| [`candidate-nojit-b3.log`](candidate-nojit-b3.log) | Permute, Queens, Richards, Sieve | 10/12 |
| [`candidate-nojit-b4.log`](candidate-nojit-b4.log) | Storage, Towers | 3/6 |

The repeated measurements are noisy near the startup boundary, but the full
board still records four misses, so the candidate is not a clean retained
change. The no-JIT partition reduced RSS enough to pass all fourteen memory
gates; it did not make startup consistently meet the cap. I rejected and
reverted it. These results do not explain the 1,175,552 B size difference
between the 114993aa08 image and this upstream image: both fcf builds have the
same 4,403,200 B size.

I also tested a 32 KiB stride for the far image region while preserving the
PAGE near and function-table stride. On JS Richards no-JIT, RSS rose to
643,072 B against a 510,976 B QuickJS-derived limit; the exact upstream image
measured 479,232 B in the paired run. This far-only change was rejected for a
clear JS RSS gate loss.
