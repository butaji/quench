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
