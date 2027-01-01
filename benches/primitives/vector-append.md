# Dense vector append

The probe appends 1,000 values and then sums them. The C version reserves a
contiguous buffer and doubles capacity. The Lua version uses `list[#list + 1]`.

## Rejected fact

A trial fact extended the known dense prefix after a nonnil write to the exact
next integer key. It guarded for a new local table, an unaliased and
unredirected table, no `__newindex`, no possible hole or nil value, no prior
length observation, no write beyond the length cap, and a write that was
known to execute before any relevant read. The guards were required because
`COVER` feeds `all-filled?` reads globally. A later or conditional write cannot
justify a fact at an earlier read or on the path where the write was skipped.

The fact did not match the dynamic key produced by `#list + 1`. A 16-slot
literal-write probe increased AOT text from 6,568 to 6,572 bytes with unchanged
row counts. In the full probe, the candidate measured 2.29 ns/element default,
5.87 no-JIT, 1.01 AOT and 3.00 LuaJIT against 2.30, 6.05, 1.01 and 2.93 for
baseline. These differences do not show a workload win. Do not reuse the
prefix extension without a dominance proof and a matching exact-key fact.

A separate explicit-length Lua probe (`n = n + 1; list[n] = value`) measured
1.70 ns/element default and 2.34 LuaJIT, while AOT rose from 1.01 to 1.25.
That changes the workload source and does not establish a general table fact.

## d13a7e784d shared append-path trials

The older dense-prefix fact trial above did not apply to the `#list + 1` dynamic key. Two shared path changes were measured on that same Lua workload. First, changing `at-end?` from `def` to `ahead` did not change AOT cost (26.14 instructions per element), and increased the one recorded default/no-JIT probe slopes to 98.81/215.41 from the original 41.79/185.41. I rejected that scope change. Moving the `rarely i` annotation in `list-grows` below the successful `at-end?` branch was also neutral: 26.15/41.79/185.41 AOT/default/no-JIT versus original 26.14/41.79/185.41.

I then tried binding `n + 1` once in the shared `list-end-in` helper and using that value for both the list store and count update. The mix already commoned this expression: candidate and original both measured 11.65 C, 26.14 AOT, 41.79 default, and 185.41 no-JIT instructions per element. The probe's outputs matched in every mode. There is no JS `vector-append` probe; the primitive is Lua-only, with JS DeltaBlue as a mapped full workload.

Full workload checks found no attributable gain. Seven-run Havlak AOT checks verified `Havlak ok 1` for both candidate and original. The candidate measured 51.9 ms and 22,720 KiB peak RSS; the original measured 50.5 ms and the same 22,720 KiB. The dynamic C++ reference was 58.6 ms/6,656 KiB beside the candidate and 57.8 ms/6,656 KiB beside the original, so the candidate did not reduce the 3.41x AOT RSS ratio. Seven-run V8 DeltaBlue AOT checks verified against Node in both builds; candidate measured 0.483 ms run and 384 KiB, original 0.457 ms and 384 KiB. I reverted the helper change: it did not alter probe instructions or RSS and did not improve either full workload.
