# Loop-header memory facts

`loaded-by` estimates whether keeping a value in a register is useful across a
loop. For a loop that repeats without calls, it can use the loop header's
memory-only values to adjust that estimate. A loop marked `CALLS` always calls
on a returning path before it repeats or exits, and `print-repeated` forces its
carried values to memory. The header estimate adds no useful distinction there
and can make an inner branch hold/reload values unnecessarily.

`loop-start` now returns no header fact for a `CALLS` opener. It retains the
upstream adjustment for loops without calls. This is deliberately narrower
than `MAY-CALL`, where only some path may call.

On the merged Linux x86-64 source, the unguarded printer change raised
`splice.lua` at 10,000 rounds from 1,514,444 instructions on the 7abd control
to 1,584,438. The guarded version measured 1,514,466 with output `1024279`.
A disassembly check showed the guarded body carries `r9` and `rsi` again
instead of storing and restoring those values around the bounds branch.

The pinned private trial used QX
`d4562176c1f45d437eb638f8ae0e0a2e0acc98b5bc957228704029e2899ea607` and guarded
Quench `b8dabc79ebe946a193f23c7270d6096db8fd6656029be6b0d5614263f48b9b61`.
The candidate passed all 97 `benches/work.py` rows and
`tests/answers.py` (114 algorithms in no-JIT, default, and AOT). The full
release suite is the integration check for this change.
