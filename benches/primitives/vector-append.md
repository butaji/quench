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

I then tried binding `n + 1` once in the shared `list-end-in` helper and using that value for both the list store and count update. The mix already commoned this expression: candidate and original both measured 11.65 C, 26.14 AOT, 41.79 default, and 185.41 no-JIT instructions per element. The probe's outputs matched in every mode. At that revision there was no JS `vector-append` probe; only Lua had the primitive, with JS DeltaBlue as a mapped full workload.

Full workload checks found no attributable gain. Seven-run Havlak AOT checks verified `Havlak ok 1` for both candidate and original. The candidate measured 51.9 ms and 22,720 KiB peak RSS; the original measured 50.5 ms and the same 22,720 KiB. The dynamic C++ reference was 58.6 ms/6,656 KiB beside the candidate and 57.8 ms/6,656 KiB beside the original, so the candidate did not reduce the 3.41x AOT RSS ratio. Seven-run V8 DeltaBlue AOT checks verified against Node in both builds; candidate measured 0.483 ms run and 384 KiB, original 0.457 ms and 384 KiB. I reverted the helper change: it did not alter probe instructions or RSS and did not improve either full workload.

## JS dense append probe and named length update

The JS companion is [`vector-append.js`](vector-append.js). Each round creates a new array, pushes 1,000 integers, and sums the entries; C, Lua, and JS all print `50050000` at 100 rounds. Its work guard is `vector-append.js 10 3231513 257305 5005000`. The existing `vector-append` row in `primitives.tsv` supplies its source-generation registration, so no other work caps changed.

Exact Callgrind slopes in instructions per appended element were:

| Path | C | AOT | Default | No-JIT |
| --- | ---: | ---: | ---: | ---: |
| Lua baseline | 11.65 | 26.14 | 41.97 | 184.44 |
| JS baseline | 11.65 | 331.41 | 473.98 | 562.66 |
| JS, named length update | 11.65 | 295.37 | 437.94 | 526.59 |

The AOT gap remains large: the named length update reduces JS from 28.4x C to 25.4x C, while Lua is 2.2x C. The JS AOT body still pays for `push` call setup, array and length checks, and the generic element write. The C control has a direct dense-buffer loop. The single named-field store removes only the final length write's detour through generic list growth.

I tried making `js-push` `ahead` so an exact one-argument call could remove the vararg loop. It did not change the measured AOT/default/no-JIT slopes (331.41/473.98/562.66), grew the Quench image by 4,096 bytes, and left the probe image at 75,808 bytes. I reverted that scope change.

The measured shared change is a `js-length-set` helper that binds the known `js-length` key and updates its freshly reacquired field slot with `field-set`. It is used by `js-push`, `js-pop`, `js-sized`, array construction, and the split result. `js-push` still stores each element through `raw-set`; after those stores finish, the helper looks up the length slot and returns the new length. This does not carry an interior slot address across allocation. Empty push, two-argument push, extracted-method `call`, `Array.prototype.push.call` on `{length: 0}`, pop, shift, unshift, and array constructors matched baseline output in no-JIT, default, and AOT modes.

Compared with the push-only inline `field-set`, the shared two-argument helper costs about one extra Callgrind instruction per append (295.37 versus 294.39 AOT) and gives up about 0.3% in the probe. It is simpler and updates the same named field in all supported array-length paths. The Quench image remains 3,162,112 bytes; the probe AOT image is 75,552 bytes versus 75,808 baseline. A timing run measured 10.65/16.13/18.06 ns per element AOT/default/no-JIT; these wall times vary between runs, so the instruction slopes are the comparison used here. The timing row is explicitly attributed to the unmodified `122ffa7e20` binary; RICE is generated from the current full-workload gate table.

## Shared list path on 9d07efbe43

The Linux board refresh changed the shared `list-grows` helper to `ahead` and `list-2` to `ahead`. On that exact merged build, the JS probe counted 3,480,216 instructions at 10 rounds, above the original 3,231,513 work value. Moving only the shared `list-grows` helper from `ahead` to `late` reduced the count to 3,321,616. Changing the shared `list-2` helper from `ahead` to `def` removed one 9-instruction call group per append from generated AOT code and brought the count to 3,231,667. That is within the unchanged 1.02 work allowance; the guard value stays 3,231,513.

The final generated slopes are 11.65 C, 295.37 AOT, 420.95 default, and 514.60 no-JIT instructions per element. The exact 9-instruction group was the call that allocated the two-cell argument list for `push`; making the shared helper `def` let mix inline its body. Both changes are general shared rules: neither names the probe nor special-cases JavaScript arrays. The 9d07 baseline image is 3,047,424 bytes; the candidate image is 3,055,616 bytes. The construct edge-output regression and all 61 work guards passed.

## Reusing a verified named-field place

On the 9bf78627ff private snapshot, I tried carrying the numeric place of the
array's `length` key through `js-push`. The first version had a push-only
`field-set` path and reduced the JS probe to 279.36/404.99/498.65 AOT,
default, and no-JIT instructions per appended element, from 295.37/420.95/
514.60. It passed `round.py` and the unchanged `vector-append.js` work guard,
but duplicated the length-store path.

The retained trial adds a numeric hint argument to the shared `js-length-set`;
all other callers pass zero and keep the generic `field-slot` path. Since the
length key is a string, `js-push` computes `checked-place` directly from the
current layout, reads `slot-at` when present, and otherwise reads `hash-slot`
directly (avoiding a second place lookup on the miss path). After appending,
the shared setter checks `key-at?` against the current layout and obtains a
fresh `slot-at` only after that check. It carries an integer place across
element writes, not an interior pointer across possible GC. If the layout no
longer has the key at that place, it falls back to `field-slot`, including
its hash path. This keeps one `field-set` definition for array length updates.

The shared setter measured 11.65 C, 273.37 AOT, 399.98 default, and 493.62
no-JIT instructions per appended element. The probe answers matched in all
four modes, and `benches/work.py vector-append.js` passed its unchanged guard
(12.6 instructions per C instruction; 0 of 1 guards over budget). The binary
image is 3,088,384 bytes, 8,192 bytes larger than the 9bf baseline. I also
tried factoring the hint check through a separate helper; it measured 305.41/
420.99/524.65 and was rejected. Moving `js-length-set`, `checked-place`, or
`key-at?` between `closed` and `def`/`ahead` alone had no measurable effect.
Factoring the slot-or-hash selection into the shared `slot-or-hash` helper,
used by both `field-slot` and `js-push`, was also neutral: 273.37/399.98/493.62
AOT/default/no-JIT, with the same 3,088,384-byte image.

A focused output comparison against the unmodified 9bf runtime covered empty
push, two arguments, extracted `push.call`, a generic object, and a sparse
array in default, no-JIT, and AOT. Candidate and baseline outputs matched.
The initially reported generic-object AOT discrepancy was incomplete: the
push call alone works in AOT. It needs a preceding native output call. The
separate regression in `tests/call-effects.js` preserves that minimal context.
The unchanged vector-append work guard also passed on the merged `e49cc27563`
control build (after building its runtime from that worktree's source).

## Generic receiver passed through `call`

The minimal two-value-output form is `console.log(1); var o={length:2};
Array.prototype.push.call(o,4,5); console.log(o.length,o[2]);`. Node, default,
and no-JIT print `1` then `4 4`; stock 9bf and e49 AOT print `1` then
`2 undefined`. The three-value form adds `o[3]` to the final log; stock AOT
prints `2 undefined undefined`. The standalone push call without the preceding
`console.log` works. Using the push return value does not fix the writes: AOT
returns `4` while the object remains at length 2.

`what-done` had classified `js-call` as `KEEPS ACTS`, while `js-apply` was
`HANDS 8 ACTS`. Both forward the receiver and arguments to an arbitrary
callable; a native callee can mutate or retain a passed table, including one
that predates the call. Giving `js-call` the same conservative effects as
`js-apply` fixes the AOT case. `HANDS ACTS` alone still fails, so the `8` bit
for passing along non-program-owned tables is required here. The change does
not specialize `push` or the benchmark. The new `tests/call-effects.js`
regression matches Node in default, no-JIT, and AOT after the fix; stock 9bf
and e49 pass its JIT modes but fail AOT. The vector-append work guard remains
under its existing cap (12.6 instructions per C instruction).

## Rejected hint-free slot factoring on 0150598357

I removed the numeric hint argument from `js-length-set` and used a shared
`named-slot` helper for both the initial length read and final length write.
The helper uses `checked-place (layout-of t) k` and `slot-or-hash`, which
avoids the generic key-tag check but recomputes the place after the append
loop. Baseline slopes were 11.65 C, 273.38 AOT, 399.96 default, and 491.57
no-JIT. The hint-free candidate measured 11.65, 281.38, 406.94, and 498.54.
Its full work-guard run put vector-append at 3,092,376 instructions against
the 3,011,642 allowance (1.03x); the exact baseline probe passed.

A second factoring supplied `home-of` once from `js-push` and used a shared
`checked-slot` helper to validate it against the current layout for both the
read and write. Other `js-length-set` callers derived `home-of` when given no
hint. This was slower still: 11.65 C, 288.39 AOT, 413.95 default, and 505.56
no-JIT. Its vector-append work count was 3,162,477 (1.05x the 3,011,642
allowance). Both candidates passed sparse-array, generic-object, and 30,000
object append output comparisons in default, no-JIT, and AOT against baseline
and Node. I rejected both; carrying a validated place in the earlier shared
setter remains faster on this probe.

## 114993aa08 residual append work

On the clean 114993aa08 source, `round.py --code --language js vector-append`
measured 11.65 C, 72.44 AOT, 259.29 default, and 378.02 no-JIT instructions
per appended element. The unchanged JS work guard passes at 11.7 instructions
per C instruction (0.27 of its recorded allowance). The AOT trace still spends
about 16 instructions before its list write, 8 around the loop increment,
10 reading the length field, and 15 in the generic indexed write path. It
then spends about 11 more in the length growth checks and 6 in the final
length store. The C control writes a contiguous buffer element in 7
instructions per append.

I tested skipping `js-length-set` after `raw-set` when `meta-of a` equals the
array prototype, assuming the indexed write had already extended length. The
assumption is false: the exact prototype match does not prove that the write
updated the receiver's own `length`. The default and no-JIT answers became
zero, while C and AOT still returned the expected sum. I reverted this trial.
The baseline recheck returned the same slopes above and `work.py` reported
zero of one guards over budget. This shortcut does not safely remove the
remaining JS-to-C instruction gap.

## Compiler work and remaining open facts on 780e227bf3

`benches/round.py --code --build-work --language {lua,js} vector-append`
counted the AOT build and runtime on the same local Quench image. The compiler
spent 915,896,612 Callgrind instructions on Lua and 764,068,490 on JS. Runtime
slopes were:

| Front end | C | AOT | Default | No-JIT | AOT / C |
| --- | ---: | ---: | ---: | ---: | ---: |
| Lua | 11.65 | 26.15 | 40.07 | 202.25 | 2.24x |
| JS | 11.65 | 69.56 | 329.81 | 429.87 | 5.97x |

The C AOT probe writes directly into its reserved buffer (7 instructions in
the hot append loop). Lua's hot append path stores the element and updates the
length directly; JS's path still resolves the array field and checks the
generic indexed write. `benches/lacks.py` counted 3,265 Lua and 7,135 JS open
questions. The largest categories were `ways met` (970 Lua, 2,536 JS), words
of a room (489, 614), and loop facts (281, 607); caller facts accounted for
210 and 217. These counts point to broad unresolved facts around loop and
array access rather than one named primitive.

At 100 rounds, C, AOT, default, and no-JIT all printed `50050000` for each
front end. Reproduce the compiler and runtime measurements with the command
above; inspect the open facts with `benches/lacks.py benches/primitives/vector-append.lua benches/primitives/vector-append.js`.

## Handwritten x86-64 append loop on afb4a223b6

`vector-append-x86_64.S` supplies the same `double run(long)` routine as the C
control. `VECTOR_APPEND_ASM` omits only the C `run` body, so the executable
keeps the existing C `main` and output formatting. The assembly starts each
round at capacity 0, reallocates to 4 and doubles at each full boundary through
1024, writes values 1 through 1000, reduces the array, and frees it. The sum
uses four AVX2 lanes, matching the x86-64-v3 code generation target used by the
C control. It preserves the System V callee-saved registers and has no
per-element stack spills.

Both executables matched at 0, 1, 7, and 100 rounds (`0`, `500500`,
`3503500`, and `50050000`). Callgrind totals at 100 and 300 rounds gave these
slopes per appended element:

| Implementation | 100 rounds | 300 rounds | Instructions / element |
| --- | ---: | ---: | ---: |
| C control | 1,305,838 | 3,635,837 | 11.65 |
| x86-64 assembly | 810,229 | 2,149,028 | 6.69 |

The assembly's append body is four instructions: increment length, store the
value, compare against the current batch limit, and branch. It checks capacity
once at each full boundary, not on every element. The C compiler's hot loop
uses seven instructions per append, with amortized allocation work accounting
for the 11.65 slope. Lua AOT's recurring element path has the store and length
update plus its list-capacity checks. JS AOT additionally resolves the array
backing store and performs generic index and length checks; those hot groups
include a 16-instruction slot-resolution path and an 11-instruction growth
check. The captured AOT append paths showed no stack spills; their excess is
the checks and generic array access rather than register spilling. Full probe
slopes were 26.15 Lua AOT and 69.56 JS AOT instructions per element.

Rebuild the hand-written variant with the common driver using:

```sh
gcc -O3 -std=c11 -fwrapv -march=x86-64-v3 -no-pie -D VECTOR_APPEND_ASM \
  benches/primitives/vector-append.c benches/primitives/vector-append-x86_64.S \
  -lm -o target/vector-append-asm
```

The C control was compiled with the same flags without the macro and assembly
file. The Callgrind slope is `(300-round total - 100-round total) / 200000`.

## Two-way constant push ablation

This disposable JS probe appends alternating known integers through the same
`push` path, then reads every element. Save the source as
`/tmp/vector-append-trick.js` and run
`target/quench /tmp/vector-append-trick.js 1`; it prints `10500`. The timed
probe matched in AOT, default, and no-JIT modes.

```js
var rounds = +scriptArgs[1];
var sum = 0;
for (var r = 0; r < rounds; ++r) {
  var list = [];
  for (var i = 0; i < 1000; ++i) {
    if (i & 1) list.push(1); else list.push(2);
  }
  for (var j = 0; j < list.length; ++j) sum += list[j];
}
console.log(sum);
```

The source is a temporary probe, not a new benchmark or gate. On the `ec2af3d305`
private build, the baseline and the guarded `split-val` extension had identical
slopes: C 2.64, AOT 71.07, default 331.81, and no-JIT 461.38 instructions per
append. The extension prevented differing known INT values from merging at an
unbound split landing outside proving mode. It changed no measured work, so I
rejected it. The ordinary `vector-append` baseline on that build was 11.65 C,
69.56 AOT, 329.81 default, and 426.87 no-JIT instructions per append.

I also tried using the previously checked `length` slot directly in
`js-length-set`, skipping its `key-at?` revalidation after `push`'s raw element
writes. On the ordinary probe that kept AOT at 69.56 but increased default and
no-JIT from 329.81/426.87 to 333.81/430.87. More importantly, the slot hint
was computed before the writes; raw writes, conversions, or collection can
change the layout, so the earlier check does not prove that the slot is still
valid. Keep the revalidation unless a stable-layout fact covers those effects.

## A nonnegative length at a known slot

On Linux x86-64 at `494d0549a0`, the known-slot arm of `push-at` read the
length once as an integer `x`, then took `max(0, x)`. QC defines `max(a, b)`
by testing `a < b`. Writing `max(x, 0)` asks whether the length is negative.
When the length range starts at zero, mix can answer that question immediately.
For either order the result is zero for negative inputs and at equality,
and `x` for positive inputs. Only the constant changes position. The lookup,
conversion and writes still run once in their original order.

| Instructions per append | C | AOT | Default | No-JIT |
| --- | ---: | ---: | ---: | ---: |
| JavaScript before | 11.65 | 69.53 | 99.00 | 417.88 |
| JavaScript after | 11.65 | 65.53 | 99.00 | 417.88 |
| Lua both | 11.65 | 26.15 | 40.10 | 201.38 |

The JS AOT probe shrank from 81,776 to 81,712 bytes. Its hot loop dropped
the comparison against tagged zero. It still costs 5.62 times C. Lua AOT
stayed at 68,640 bytes. Both Quench executables were 4,861,952 bytes.
The two builds gave the same answers in every mode. A separate Node check
also matched all three modes for negative, zero, positive, fractional and
string lengths passed through single and multiple pushes and a pop.

The measurements used the release QX and Quench built as in `tests/run.sh`,
copied in that order into `target/round/shared/` before running
`python3 benches/round.py --code --language js vector-append` and the Lua
equivalent. The release Quench SHA-256 values were
`05dd5a121d394b5ef8fed24573449b7757d880e99e3e8e56913caf7dd2cd2850` before and
`e178b08c4dd87f71d094d5734786a50e34d53a944e7fbcc937707db3ec249ce6` after.
