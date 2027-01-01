# Rejected usual-rank layout trial

This trial admitted exact primary and alternate function-family members from
`qc/quench/usual.txt`, then placed ranked functions earlier in the RX image.
The reader checked the resolved row against the exact face and family span, so
family gaps and stale ordinary offsets were rejected. Its correctness test
remains on a private trial branch; the placement change was not kept.

The matched 7abd control Quench image was
`91502fe4ca23c5e252104cb59807f7a38bb7826075ba0c64eb6a050be7a085a8`
(5,267,456 bytes). The candidate was
`b2e0db0b56f8bee96f246f7251deb9232830c3d1f8f3188c5347df123f905a39`
(5,267,456 bytes). The candidate was generated with a second QX pass so both
traces used the same program base. Event-12 traces had the same 4,319 placed
IDs, identical per-ID sizes, and the same 3,850,696-byte text total. Of 4,319 blocks, 1,614 changed address. The 1,278 ranked blocks touched 234
versus 193 4-KiB pages.

The page-count reduction did not improve the relevant gates consistently.

| Workload and mode | Control | Candidate | Result |
| --- | ---: | ---: | --- |
| Richards, default | 96.1 ms, 1,996 KiB | 94.4 ms, 1,996 KiB | Near-neutral |
| Bounce, no-JIT | 183.8 ms, 924 KiB | 181.6 ms, 1,052 KiB | RSS regressed; candidate missed the 0.75× memory gate at 0.84× |
| Towers, no-JIT | 179.3 ms, 732 KiB | 179.3 ms, 732 KiB | No change |
| Raytrace, no-JIT | 10.08 ms, 784 KiB | 11.18 ms, 800 KiB | Runtime and RSS regressed |

The trial predates the later 29c58f policy change. The Raytrace pair used the
same stock `/tmp/v8v7` source and three runs per
binary. Both completed and candidate output matched. Raw logs are
`/tmp/board-7abd/raytrace-nojit-control.log` and
`/tmp/board-7abd/raytrace-nojit-candidate.log`.
