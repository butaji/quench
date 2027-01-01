# Unified front-end startup and image profile

This profile supersedes the earlier `a0f4f3f939` startup note. It was rebuilt
from `b135a9bb5b` on Linux x86-64. The source has one Quench binary with the
JavaScript and Lua front ends selected by the source path. The same executable
ran both source files and generated both AOT programs.

## Bootstrap and image sizes

The seed produced `target/qx.0`; that executable produced the next QX, which
built Quench from `quench/linux.qc`. The final QX and Quench images were
589,824 B and 3,211,264 B. Quench generated a 52,416 B JavaScript AOT image and
a 52,480 B Lua AOT image. All four AOT outputs printed the expected `1` or
`lua` output when run.

The earlier profile reported a 3,149,824 B Quench image at `a0f4f3f939`. That
number is historical and is not the image size for this newer source.

## Startup and block traces

The same tiny fixtures were used for both modes:

```js
console.log(1)
```

```lua
print("lua")
```

| Mode | JavaScript | Lua |
| --- | ---: | ---: |
| `--no-jit` output | `1` | `lua` |
| `--no-jit` Callgrind instructions | 7,337 | 4,699 |
| `--blocks` printed code blocks | 28 | 12 |
| `--blocks` printed code bytes | 14,985 | 6,985 |

The `--blocks` files contain the normal cost events plus raw instruction bytes.
They did not contain event-10 name records for these two source fixtures, so
those traces do not identify individual `STEPS` and `STEPS-JS` functions.

The QX build cost trace for `quench/linux.qc` reports 5,118 initial functions,
3,134,568 initial visits, 478,375 initial rows, and 265,807 initial registers.
It opens 2,798 functions with 796,325 visits, 403,668 rows, and 225,637
registers. Printed and reached blocks total 1,581,486 text bytes, 1,621,352
block bytes, 34,001 relocations, and 39,866 data bytes.

A private single-value `either JS 0 0` build measured 2,756,608 B, 454,656 B
smaller than the dual-value Quench. It still printed `lua` for the Lua fixture,
and failed the JavaScript fixture because the JavaScript library mode was
removed. Its QX `--blocks` trace had 5,189 name records, 2,463 printed blocks, and
1,419,802 text bytes, compared with 5,571 name records, 2,798 printed blocks,
and 1,581,486 text bytes for the dual-value build. The step
family had 514 `STEPS` records, 89,668 open rows, and 343,476 text bytes in the
single-value build; the dual build had 488 records, 84,476 open rows, and
320,244 text bytes. This indicates the binary size reduction came from the
other front-end work, not a smaller step family. The probe was reverted; the
shipped image remains the dual-language build above.

## Step-family sharing probe

The actual QX build trace comes from `target/qx --blocks target/full.blocks
quench/linux.qc target/quench`. It contains named records, unlike `--blocks`
traces from the two tiny source fixtures. The dual-language image has 488
`STEPS`-named records. Their open pass accounts for 84,476 rows, and their
printed bodies total 320,244 text bytes, 327,920 block bytes, and 3,019
relocations. The largest body is 8,958 text bytes and 1,974 open rows.

I compared the emitted instruction bytes for those 488 bodies. There are 56
identical-byte groups, covering 118 records and 6,978 repeated text bytes, but
most groups have relocations or extra data. Only four groups (eight records)
have no relocations and no extra data, for 288 bytes of exact safe sharing.
That ceiling is too small to justify changing the family or its relocation
handling, so the deduplication probe was rejected.

## Integrated validation

At the merged source checkpoint, all 14 AWFY workloads passed output checks
in no-JIT, default, and AOT modes. The eight JavaScript compatibility workloads
passed in all three modes. `python3 benches/rice.py --check` passed. The full
suite reached the final image-size check and failed only because `target/quench`
was 3,211,264 B against the unchanged 2,424,832 B limit, an excess of
786,432 B. Operation and workload budget checks completed before that failure.

## Earlier integration record (`e09d16ecc0`)

The pre-merge integration trial measured a 3,153,920 B Quench image after
factoring the frontend step initializer and snapshot saver. Its full suite
reported Mandelbrot function #5 at 455,863 visits against 440,155, shared
function #19 at 129,741 against 129,026 for Storage, Bounce, DeltaBlue and
JSON, and default array-write at 9,000,000 instructions against 7,600,000.
This record is retained as history; the current unified architecture profile
above supersedes its source and results.

## Shipped spans and record metadata

A temporary `ship` record measured each retained function's row, constant, and
fact spans before relocation. The final production image has 423 shipped
functions with 468,208 row bytes, 60,432 constant bytes, and 252,944 fact bytes,
781,584 B total. The 124-function `blocks-kept` list uses 250 B, including its
zero terminator. No shipped function is `entry-only?`; no production `STEPS`
rows are present.

| Ship path | Functions | Rows | Row bytes | Constant bytes | Fact bytes | Total span |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `ASKS` | 202 | 26,358 | 210,864 | 27,904 | 113,944 | 352,712 B |
| `asks-form` | 98 | 25,713 | 205,704 | 25,104 | 105,400 | 336,208 B |
| catch-all (`-1`) | 118 | 6,094 | 48,752 | 6,800 | 31,560 | 87,112 B |
| `INWARD` | 5 | 361 | 2,888 | 624 | 2,040 | 5,552 B |

Across all shipped functions, 215 carry `GIVEN-AWAY`, 124 carry `ASKS-FORM`,
and 16 carry both flags. Those 16 spans total 47,560 B. The largest individual
row+constant+fact spans are `run-row` at 22,128 B and 21,464 B, `re-m` at
13,592 B, and two `run-ahead` spans at 11,328 B and 11,152 B. Exact duplicate
row spans total 3,728 B across 12 groups and 25 records, below a useful image
size reduction. The ELF file-backed segments cover all 3,211,264 bytes with no
file-offset gaps. RX segments account for 1,679,360 B and RW segments for
1,531,904 B.

## Constructor loop correctness probe

After upstream commit `4205f2ca1a`, the JS AOT output for
`tests/construct.js` changed in the constructor E loop. For `new E(i)` where
`E` writes `this.e` and `this.f` inside a loop and breaks at `i == 1`, expected
pairs included `0 0` and then `1 0`. AOT instead emitted `undefined 0` for the
first field while no-JIT and default matched the fixture. The other constructor
outputs remained correct.

The cause was an `overwritten` exemption keyed on an 8-byte store at offset
`+8` into a value object. That offset also holds the first ordinary property
(`this.e`), so the offset alone cannot prove that the store leaves the earlier
fact untouched. Restoring conservative overlap invalidation and the original
same-kind check made the full `construct.js` AOT output match again. The `as`
argument was removed from `overwritten` because the broad exemption was removed.

## Interim splice validation (`a452042136`)

This source includes the conservative alias correction from `7a4188baf2`, the
upper-step candidate fix from `1b12c38727`, and the `str-join-part` splice
specialization from `a452042136`. The splice probe kept output identical and
reduced its default Callgrind count from 250.28 to 179.90. Its AOT image fell
from 98,368 B to 96,768 B, while the shared Quench image grew by 4,096 B.

The full `tests/run.sh` run returned failure at list projection budgets. Both
reported `#0 UNHURRIED=1` at 699 per-source rows against a limit of 687, a
12-row excess. The decoded list records show 3,248 visits, 2,938 instruction
bytes, and 22 source rows for this body. The run reached the JavaScript
source-dispatch check, which passed in all three modes. The built
`target/quench` was 3,219,456 B against the unchanged 2,424,832 B ceiling, an
excess of 794,624 B. The QX image was 589,824 B.

The eight V8 v7 JavaScript workloads passed all 24 no-JIT, default, and AOT
output checks against Node. `tests/construct.js` also matched its expected
output in all three modes. `python3 benches/rice.py --check` passed with 57
scored rows. The upper-step change is a boundary correction for a live
threshold candidate and has no separate Sieve size change. Its focused Sieve
output and timing comparison is recorded in [the Sieve note](lua/sieve.md).

## 0e3027 RW file layout

On the non-splice control at `0e3027e58d`, the 3,215,360 B Quench ELF has
1,531,904 B of file-backed RW data in five LOAD segments. The segments account
for 8,192 B of headers and first records, 81,920 B and 278,528 B of table
records, 86,016 B of data, and 1,077,248 B of other image content. Their raw
zero-byte counts are 7,972; 54,006; 217,826; 52,035; and 573,704, respectively.
There are no fully zero 4 KiB pages in these segments. The total is 905,543 zero
bytes (59.1% of RW file bytes). This measures byte values only: zero fields may
be required sparse record contents, so it does not identify removable padding.
The earlier ship-span profile accounts for 781,584 B of rows, constants, and
facts; the remaining roughly 750,320 B is table and other image data.

## Projection-safe splice validation (`38f229d4e0`)

The current source keeps the `str-join-part` def fast path and marks
`str-join-raw` apart. The full suite no longer reports list projection errors.
The list body is 576 residual rows in both UNHURRIED modes, against 687. The
full suite reaches only the image-size failure: Quench is 3,207,168 B against
the unchanged 2,424,832 B ceiling, an excess of 782,336 B. QX remains 589,824 B.

The other suite checks passed, including all 14 AWFY output checks in AOT,
default, and no-JIT modes, proof and Jones checks, JavaScript source dispatch,
and per-image ceilings. An independent full-count no-JIT pass matched expected
output for all 14 AWFY programs. The eight V8 v7 JavaScript workloads passed all
24 mode checks, and `tests/construct.js` matched in all three modes. The
separate trailing checks passed with CD at 23.27x and Richards at 18.71x versus
the 15x threshold. Sieve AOT was 47,808 B against its 120,000 B limit.
`benches/rice.py --check` passed with 57 scored rows.

## Shared compiler helper size probe (`d13a7e784d`)

I changed `build-library` from `closed` to `def` to test whether sharing the
language-dependent library constructor would avoid duplicate specialization.
The full suite passed its proof, projection, dispatch, and per-program image
checks, then reported the Quench image at exactly 3,207,168 B, unchanged from
the pinned build. The probe was rejected and the source annotation was
restored; it produced no binary size saving.

## Rejected 32 KiB image-piece trial

On Linux x86-64 at 9bf78627ff, I changed `qc/qx/image.qc` from 16 KiB to 32 KiB pieces and rebuilt QX itself (`target/qx qx/main.qc target/qx32.0`, then `target/qx32.0 qx/main.qc target/qx32`) before building Quench. The 3,080,192-byte candidate is `target/quench-real32k`, SHA-256 `68b4cbbecd00d4e06dfb49a372a4825ef63bc2e14909e85e1d89b19c4eb9afbb`. Its ELF has 49 RW and 23 RX load segments; the baseline has 70 RW and 2 RX.

Eight alternating peak-RSS runs per image on CPU 1 (same launch commands and inputs) measured list default at 1,944–1,948 KiB baseline versus 1,992–1,996 KiB candidate, bounce default at 2,412 versus 2,456–2,460 KiB, and Richards default at 2,328–2,332 versus 2,364 KiB. JavaScript Richards no-JIT fell from 1,064 to 832 KiB. Startup instruction counts were unchanged: 254,977 for list, 1,137,041 for bounce, 917,279 for Richards, and 2,308,089 for JavaScript Richards. The complete Lua default board stayed at 14/14 startup, 14/14 runtime, and 7/14 RSS passes, the same pass counts as the 16 KiB board. This does not improve the Lua RSS set overall, so the change is rejected.

A 16 KiB rebuild was byte-identical to the baseline (SHA-256 `38a5fad162469c9e247a217d1f68dde61ad3deaad78be789fd6f108b4c13ca3c`). Its repeated RSS differed by file path/inode despite identical bytes and identical `readelf -lW` program headers: the copied rebuild read 1,844–1,848 KiB for list, 2,248 KiB for bounce, 2,164–2,168 KiB for Richards, and 736 KiB for JavaScript Richards. This variance is why the candidate comparison used alternating runs and why the earlier Quench-only 32 KiB attempt (built with the old QX) is discarded. The retained 32 KiB trial log is in [numbers/linux-9bf7/diagnostics/lua-default-real32k.log](numbers/linux-9bf7/diagnostics/lua-default-real32k.log).
