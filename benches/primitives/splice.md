# Splice and bounded string facts

The splice probe slices a varying range and prefixes it with `item:`. Its
source slice starts at offsets 0 through 3 and has lengths around 8-byte
boundaries. The current implementation allocates a fresh result and keeps
its last word within the allocated string. JavaScript does not expose that
allocation identity, so a source view can be equivalent.

## Modulo bound rule

I tried the QC rule `(x%y)<u y => 1 : -1<x, 0<y`, then the signed QC rule
`(x%y)<y => 1 : -1<x, 0<y`. JavaScript has no unsigned comparison operator;
the added JS condition used its exact signed `<`. For both QC rules, the
rule-on and rule-off counts were identical on Linux x86-64, revision
`1063d7c59e`:

| Mode | C | AOT | Default | No-JIT |
| --- | ---: | ---: | ---: | ---: |
| Instructions per step | 35.38 | 225.58 | 469.67 | 1,976.83 |

These counts include the explicit always-true JS condition added for the
probe, not the canonical source. The generated hot body still contains the
comparison and branch. Neither relation produced a useful fact in this
consumer, so both rule attempts were rejected. The canonical probe remains
unchanged.

I also tested a source-view implementation privately. It reads a fixed prefix
or the source at a shifted offset and allocates no slice or concatenated
string. At 100,000 steps, its checksum matched C, AOT, Quench default and
no-JIT, and Node. The observed instructions per step fell from
200.58/387.66/1294.83 to 71.12/141.00/369.65 in AOT/default/no-JIT. Timings
fell from 8.10/14.14/56.06 ns to 5.23/6.88/16.37 ns. This remains a private
diagnostic; the canonical JS and Lua probes keep their slice and concat.

## String copy paths

`str-part` already returns the cached empty string when its requested length
is zero. `str-join` already returns the other operand when either operand is
empty. Those paths do not copy bytes, so there is no zero-length copy to
remove. Nonempty `str-part` copies the requested bytes into fresh storage;
`str-join` copies the first part and appends the second, with a short-tail
path for fewer than eight bytes. These helpers are closed, so caller-specific
length facts do not reach their bodies. I found no additional general fact
that removes their length checks while preserving the boundary cases.

I changed `str-join` to use one load and one store when its left string has
between one and eight bytes. Those bytes are already padded to a full word.
The splice workload uses this path for its five-byte prefix. On Linux x86-64,
the code counts fell from 200.58 to 193.58 instructions per step in AOT,
387.66 to 380.66 in default, and 1,294.83 to 1,287.83 in no-JIT. C stayed at
35.38. Its checksum matched in all modes, the full test suite passed, and the
system images stayed at 585,728 / 2,027,520 / 2,068,480 bytes for qx, quench,
and quench for JavaScript. The same one-word copy preserves padding for left strings of
length one through eight.

Paired `benches/run.py --language js splice` diagnostics measured C/AOT/default/
no-JIT at 1.77/7.98/17.07/84.90 ns per step before and
1.58/7.77/14.77/54.77 after. These wall-clock numbers are noisy; the
instruction counts above are the more stable result. On the full JS V8 v7
RegExp workload, two one-run diagnostics had median no-JIT/default times of
40.00/42.40 ms before and 39.40/40.28 ms after. AOT full-run diagnostics were
51.27 and 61.83 ms before, and 53.93 and 63.17 ms after, with enough spread
that they do not show a whole-workload AOT gain. The generated RegExp image
was 1,047,584 bytes before and after.

## 7a4188baf2 call-scope trial

I changed `str-join-part` from `closed` to `def` so callers can specialize its
known values. The JS splice probe kept its checksum in C, AOT, default, and
no-JIT. Callgrind instructions per step were:

| Mode | Closed | Def | Change |
| --- | ---: | ---: | ---: |
| Optimized C | 35.38 | 35.38 | 0.00 |
| AOT | 314.56 | 315.56 | +1.00 |
| Default | 250.28 | 179.90 | -70.38 |
| No-JIT | 831.15 | 831.15 | 0.00 |

Three alternating `benches/run.py --language js splice` pairs measured
default at 7.45/7.54/7.49 ns per step for `closed` and 5.80/5.92/5.85 for
`def`. AOT medians were 10.60 and 10.34 ns; no-JIT medians were 37.43 and
35.32 ns. Those wall times are secondary to the instruction counts. The
generated splice AOT image fell from 98,368 to 96,768 bytes, and total emitted
AOT text fell from 28,005 to 26,380 bytes. The relevant change is the function
scope; the measurement does not isolate which generated body accounts for
each byte or instruction. The shared Linux `quench` image grew by 4,096 bytes,
from 3,215,360 to 3,219,456; `qx` stayed at 589,824 bytes.

With the `def` version, full V8 v7 RegExp and Splay outputs matched Node 26.15.1
in AOT, default, and no-JIT. The Lua splice probe also matched its C and
Quench-mode checks before Callgrind hit its existing Lua stack overflow.

## Projection-safe split

The `def` trial was integrated temporarily as `a452042136`. Its full suite
exposed a list projection regression: `#0 UNHURRIED=1` had 22 source rows,
3,248 visits, and 699 residual rows against a 687-row per-source limit. The
same 699 rows occurred in both `UNHURRIED=0` and `UNHURRIED=1`. A focused
follow-up changed `str-join-raw` from `closed` to `apart` while keeping the
`str-join-part` def fast path. The list body fell to 576 residual rows in both
UNHURRIED values, below the limit. Visits fell to 3,077 and emitted text fell
to 2,355 bytes. The shared Linux executable shrank from 3,219,456 to 3,207,168
bytes, a 12,288-byte reduction. The full suite has now passed all checks except
the overall Quench image ceiling, at 3,207,168 B against 2,424,832 B.

The splice kernel retained the JS default reduction at
35.38/315.56/179.90/832.15 instructions per step for C/AOT/default/no-JIT.
The Lua kernel measured 35.38/256.50/321.43/708.37, compared with
35.38/249.50/307.47/708.37 with both helpers closed. This focused result adds
seven Lua AOT instructions and fourteen default instructions. The AOT count is
four lower than the rejected `def` plus `closed` variant at 260.50.

Five alternating full AWFY JSON runs per mode all returned `Json ok 2`. Median
times in ms for closed+closed at `0e3027e58d`, def+closed at `a452042136`, and
def+apart at `38f229d4e0` were:

| Mode | Closed+closed | Def+closed | Def+apart |
| --- | ---: | ---: | ---: |
| AOT | 17.37 | 17.35 | 17.35 |
| Default | 81.06 | 83.05 | 84.21 |
| No-JIT | 345.46 | 343.50 | 351.26 |

The final split kept AOT flat against def+closed and added 1.16 ms to default
and 7.76 ms to no-JIT versus closed+closed. The candidate is retained for its
List projection-budget fix, JS splice kernel default reduction, and 12,288 B
shared-image reduction. The full Lua JSON measurements are a regression in
default and no-JIT and remain a material tradeoff.

## `str-join-part` apart trial at `d13a7e784d`

I tried changing the helper from `def` to `apart`, leaving `str-join-raw` apart.
This exposes the helper body to callers without the `def` call-scope specialization.
On Linux x86-64, `benches/round.py splice` kept the Lua counts exactly at
35.38/256.50/321.43/708.37 (C/AOT/default/no-JIT). The JS probe still matched
all mode checks, but changed from the d13 baseline 35.38/315.56/179.90/832.15
to 35.38/334.53/304.28/832.15. The generated Lua splice body therefore showed
no gap closed by this scope change, while JS AOT and default regressed. I
rejected it and restored the `def` definition. The `str-join-raw` apart scope
was preserved for the d13 List projection result: 576 residual rows under the
687-row limit, with 3,077 visits. This earlier trial did not test closing both
helpers together. The follow-up closed+closed trial recovered seven AOT
instructions per splice step (69,994 over 10,000 steps), bringing the strict
`splice.lua` work gate back under its recorded threshold. Keep both helpers
closed and reject the earlier apart scope for this gate.

The pinned d13 Lua JSON gate was refreshed against Lua 5.5.0, LuaJIT 2.1.1737090214,
and the per-workload C++ references. With 15 starts and 3 runs, Quench JSON was
168.3/59.7/8.2 ms in no-JIT/default/AOT; all three outputs were `Json ok 1`.
This is the d13 comparison point for the trial; its unchanged Lua instruction
counts gave no basis for claiming a JSON improvement. The committed full
14-workload logs are in `benches/numbers/linux-d13/lua/`.
