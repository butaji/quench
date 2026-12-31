# What mix can now prove

The first projection specializes the definition with the program. A useful
byproduct is a testable account of what disappeared. For example, a caller
that asks whether two converted integers are ordered can lose both conversions
when the input ranges guarantee exact representation. The same caller with
unrestricted inputs must keep the rounding semantics. Neither decision needs
to know which language, execution mode or benchmark supplied the rows.

## Inventory

Each line names a distinct reason to remove work in [mix](../qc/mix/mix.qc).
Counts include the return row. They compare the same [QC bodies](../tests/proofs.qc)
with the mixer at `47368fe121` and `2647f4f1fc`. Each line shows one witness.
Signed and unsigned variants, operand permutations and additional uses of one
proof count together.

| # | Fact and consequence | Witness | Rows before → after |
| --- | --- | --- | --- |
| 1 | Give commutative integer operations one operand order so repeated results share a value | commute | 4 → 2 |
| 2 | Cancel a translation even when the common summand occupies opposite slots | cross | 4 → 2 |
| 3 | Subtract differences about a common origin, reversing order when the origin is on the left | same-origin | 4 → 2 |
| 4 | Eliminate the intermediate point from a sum of successive differences | telescoping | 4 → 2 |
| 5 | XOR by the same word preserves equality | xor-bijection | 4 → 2 |
| 6 | Odd multiplication preserves equality under word wraparound | odd-scale | 5 → 2 |
| 7 | Combine coefficients so the existing power-of-two rule can select a shift | factor | 4 → 3 |
| 8 | A forced bit or a range excluding zero justifies eliminating division or remainder | self-divide | 4 → 2 |
| 9 | A negative unit divisor leaves zero remainder | negative-mod | 5 → 2 |
| 10 | A nonnegative product proven to fit has a zero high half | upper-product | 5 → 2 |
| 11 | Squaring a value in the range 0 through 1 preserves it | bool-product | 3 → 2 |
| 12 | Toggling both sign bits converts unsigned order to signed order | unsigned-bias | 5 → 2 |
| 13 | Distribute bit operations over masks of one source and combine the masks | mask-join | 6 → 1 |
| 14 | Toggling exactly the bits just forced on clears them | bit-toggle | 4 → 3 |
| 15 | Disjoint masks have empty intersection even on unrelated sources | mask-disjoint | 6 → 2 |
| 16 | Discard a mask if every cleared bit shifts out | shift-mask | 5 → 3 |
| 17 | Compare the original word to an unsigned cutoff if the shifted bound round-trips | shift-bound | 5 → 3 |
| 18 | Excluding both strict integer orders proves equality | order-dual | 20 → 14 |
| 19 | Excluding equality and one strict order proves the other order | trichotomy | 20 → 14 |
| 20 | Applying floor twice gives the first result | floor-idempotent | 5 → 4 |
| 21 | Integer conversion to double always produces an integral value, even after rounding | floor-int | 4 → 3 |
| 22 | Within the exact integer interval of binary64, compare before conversion | float-exact-order | 7 → 5 |
| 23 | An integer converted to double cannot be NaN, so self-equality holds outside that interval too | nan-free | 3 → 2 |
| 24 | Repeating the same truncated store preserves a wider read that covers the byte | repeat-byte | 8 → 6 |

Across all 32 positive examples the total falls from **214 to 130 rows**.
Eight more cases exercise limits on cancellation, wraparound, masks, shifts,
overlapping writes and rounding. For example, 2⁵³ and 2⁵³ + 1 become equal on conversion. Using their
integer comparison would silently change the answer.

## Reproduction and next decision

Run `sh tests/run.sh`. The [checker](../tests/check-proofs.qc) executes source
and residual rows with the same interpreter for 576 input triples per body.
It checks the row ceilings in the fixture independently of the answers.
For a row listing on macOS, run the following in each checkout after building
QX, using the same fixture in both trees. On Linux replace mac with linux
and omit codesign.

```sh
printf '%s\n' '(use "print/mac-live.qc") (use "../tests/mix.qc")' >target/look.qc
target/qx ../target/look.qc target/inspect
codesign -fs - target/inspect
target/inspect ../tests/proofs.qc float-exact-order
```

The Jones question for a whole hot function remains open even when every
example here improves. Pick a slow workload, inspect the residual operations
and trace the first surviving interpreter decision back to its missing fact.
If the caller already had the fact, repair the transfer at the call or join.
If the fact depends on an observation, measure the cost of guarding it and
test the fallback with a counterexample. Add another algebraic rule only
when the facts already reach that operation and the operation still survives.

## Workload check

These paired Lua/AWFY timings isolate the first 23 changes at `0dc7c8cf51`
against parent `47368fe121`. The later overlapping-store experiment is
excluded from these timings. Both Quench executables measured 1,627,040 bytes
on the Apple M4. Each build used its own bootstrapped QX and compiled its
own full AOT inputs, including Havlak. The [AWFY harness](awfy/compare.py)
checked the output of each process. I rotated the modes and alternated which
build ran first within a mode. Each cell is baseline → candidate median wall
time in milliseconds for three fresh processes at the standard inner count.

| Lua | No JIT | Default | AOT |
| --- | --- | --- | --- |
| bounce | 269.82 → 272.21 | 41.89 → 43.14 | 13.15 → 13.43 |
| cd | 653.58 → 677.18 | 191.63 → 187.03 | 28.83 → 28.60 |
| deltablue | 147.06 → 149.67 | 121.66 → 125.55 | 16.36 → 16.44 |
| havlak | 811.38 → 856.97 | 398.37 → 362.24 | 78.14 → 77.43 |
| json | 233.72 → 251.45 | 54.30 → 61.64 | 15.80 → 17.15 |
| list | 161.22 → 160.73 | 43.72 → 43.67 | 15.89 → 15.04 |
| mandelbrot | 136.51 → 136.54 | 16.20 → 16.23 | 12.78 → 12.82 |
| nbody | 245.01 → 246.76 | 25.92 → 26.36 | 12.44 → 12.57 |
| permute | 213.47 → 215.32 | 13.32 → 13.35 | 10.26 → 10.36 |
| queens | 167.02 → 166.78 | 33.58 → 33.01 | 7.30 → 7.59 |
| richards | 910.19 → 960.52 | 119.75 → 111.48 | 42.55 → 41.23 |
| sieve | 223.73 → 227.99 | 44.46 → 43.78 | 14.38 → 14.99 |
| storage | 202.98 → 207.33 | 56.16 → 55.40 | 14.10 → 14.03 |
| towers | 228.51 → 231.21 | 39.89 → 38.44 | 13.65 → 13.60 |

Geometric mean elapsed time changed by +2.22%, −0.48% and +0.71% respectively.
For ten zero-outer launches the changes were +0.28%, +0.03% and +2.71%.
These measurements establish no overall speedup. On a loaded machine a
five-run repeat of the largest default-mode changes still favored Havlak
(515.75 → 493.82 ms) and Richards (160.67 → 156.50 ms). JSON's slowdown
shrank from 13.5% to 1.7% (71.53 → 72.72 ms). The absolute times moved
substantially. Recheck JSON on an idle host before attributing time to a rule.

The [V8 v7 check](v8v7.py) at the same revision matched Node on Richards,
DeltaBlue, RayTrace, Splay and NavierStokes in all three modes. Crypto,
EarleyBoyer and RegExp still stop in the parser as listed in
[the workload inventory](RESULTS.md). NavierStokes took 34.27 seconds
to compile and 254 ms to run once as AOT. The interpreter took 49 ms.
For this use case measuring the cost of producing code matters as much
as counting the instructions that survive.

At `2647f4f1fc` the full regression suite again passed all 14 Lua/AWFY
programs in three modes. A fresh V8 v7 run again matched five of eight in
each mode with the same three parse failures. NavierStokes built in 31.49
seconds and ran in 255 ms as AOT, 75 ms in default and 36 ms with no JIT.
These are single invocations with setup and teardown, outside V8's scoring loop.

## Follow-up measurements

These five changes use the same facts at more than one point in the walk.
The measurements below cover separate comparisons. The test suite now
executes 49 bodies against their residuals for 28,224 input triples.

| # | Decision | Evidence |
| --- | --- | --- |
| 25 | Build a guarded loop copy only where the result will run | The Jones loop requests a copy for emission and none during fact collection. A matched NavierStokes build fell from 39.93 to 12.52 seconds. |
| 26 | Use a covering register directly if its value fits the requested low field | At `4de8a897ec`, low-byte and low-half each fell from 7 to 6 rows. The same proof removed the partial store and reload in write-low, 7 to 5. |
| 27 | If both endpoints have the same prefix through a field, that field is constant | fixed-high and field-inside each fell from 9 to 8 rows. write-high fell from 11 to 7. The crossing and changed-field controls retain both results. |
| 28 | A callback key needs a real argument position. Slot zero describes the callee. | At `ed76d7b9ac`, NavierStokes went from 7 searches to 1 and 140,469,353 to 15,002,125 row visits in the facts-only walks. |
| 29 | Subscribe only to the declared argument slots. A listed function receives the list as one input. | At `21cff1ce92`, the final JSON search used 5,558 facts and 3,786 reader records, down from 5,931 and 4,156. |

The NavierStokes comparisons used separate bootstraps of each compiler
on the M4. For 25 the two builds used `c53c38fb03` with and without the
loop change from `f512a85da8`. Seven alternating launches of the resulting
images had medians of 31.9 and 31.0 ms. For 28 the comparison against
`4de8a897ec` took 12.95 and 2.41 seconds to build, then 29.7 and 29.5 ms
to run. All four images returned the same density checksum, 320561467.
Build times are single observations. The timings for the first launch
in the compatibility runner include the cost of starting a new image.

Temporary probes sampled ROWS-DONE after each walked function and the
fact and reader counts at the end of each search. Removing speculative
unrolling of outer loops barely changed the counts. Restricting all
optional opening reduced them but discarded useful distinctions. Neither
experiment shipped. The permanent [budget checks](../README.md#specialization-checks)
measure each function through the Jones test, which lacks whole-program
facts. They can reveal growth in a body even when the workload stays fast.

### 30. Price a guarded copy with the work already done

When a loop needs another round, mix knows how many rows the general
body just emitted. If that exceeds 5,000, keep one body for the rest of
this walk. The original loop still runs, and every ordinary proof still
applies. This limits optional duplication. The separate regression check
can fail a test without affecting production.

On the M4, restricting copies to innermost loops made full AWFY Mandelbrot
2.36 times slower. A 2,000-row ceiling also doubled its time in a focused
run. At 5,000 its image stayed at 100,352 bytes and its median time changed
by −1.6%. Against `417d67c0d6`, seven alternating full runs per build
gave a geometric mean AOT time ratio of 0.999 over 14 AWFY workloads.
Individual ratios ranged from 0.924 on Permute to 1.069 on Richards.
This is evidence for smaller projections with similar aggregate runtime.

| Peak per function in the Jones checks | ARM64 instructions before → after |
| --- | --- |
| Lua CD | 9,239 → 7,560 |
| Lua NBody | 14,724 → 12,324 |
| Lua Mandelbrot | 4,052 → 4,845 |
| JS RayTrace | 33,998 → 24,553 |
| JS NavierStokes | 38,034 → 36,764 |

The full NavierStokes AOT image fell from 1,150,976 to 1,134,560 bytes.
Seven alternating launches of already opened images gave 34.4 → 31.9 ms.
The checksum stayed 320561467. Keep the individual cases visible because
even a favorable total can conceal a more expensive function.

### 31. Ask whether a fact exists without creating it

A reader that must learn about a future write needs a place even for a
missing answer. A probe for the current answer alone can return immediately.
Both use the same hash lookup. Keep one empty slot so a miss always ends.

| Last search, matched inputs around 7894d41ca9 | Facts before | Facts after | Readers in both |
| --- | ---: | ---: | ---: |
| Lua Bounce | 1,629 | 1,548 | 351 |
| Lua Richards | 3,751 | 3,321 | 2,653 |
| Lua JSON | 5,558 | 4,881 | 3,786 |
| JS NavierStokes with density check | 7,225 | 6,553 | 28,334 |

### 32. Charge work where the compiler already knows its price

QX and Quench both have the final rows when mix returns, the size and
relocations when a block is placed, and the set of required blocks when
following calls. Record those answers directly. A build can grow by
reaching more closed code even if the printer did less work. A fact search
can grow without emitting a single extra row.

In the first [native measurements](costs.txt), NavierStokes AOT printed 95
blocks and reached 256. Havlak AOT visited 202,248,335 rows in fact walks.
The largest walk took 446,399 visits, while repeated walks of one function
took 48,413,663. Investigate which writes wake that reader and which part
of the answer it uses before changing a widening threshold. Recheck both
the generated body and runtime whenever spending less on proof.

### 33. Avoid paying twice for loop field promotion

After 9465b419a9 the Permute default build exceeded the opening budget.
The first walk can promote a field of a value defined before the loop.
When opening those rows, keep the ordinary loop-carried reads and skip
speculatively promoting another invariant base. In paired runs the binding
work stayed at 70,446 visits. Opening fell from 2,802 visits to 1,812,
the largest walk from 869 to 429, and text from 16,156 to 16,112 bytes.
This can forgo an opportunity visible only after opening. Reconsider if
a measured loop benefits from an additional parameter at that point.

### 34. Distinguish initialization from growth

An array literal writes its elements with `lua-field` and its length
explicitly. Only an indexed assignment can call `js-grow-length`.
Widening length at every constructor field cost Splay an extra body.
Printed text fell from 108,708 to 89,972 bytes in the two builds.
The same query now describes a nonnegative length for strings and arrays.

### 35. Preserve the representation a reader needs

A growing array must expose length by name to the generic runtime helper.
Share that restriction with push and pop. In the small regression in
[tests/basic.js](../tests/basic.js), setting element 8 of a three-element
array left length at 3 in AOT. All modes now print 9. The existing
`at-large` rule conservatively preserves other fields on that owner too.

### Calibration notes

The first JS DeltaBlue AOT observation had a 13,028-byte peak. A second
compiler built before the JS and loop changes already showed a 25,284-byte
peak and 130,132 total printed text bytes on the same driver. The baseline
uses the larger observation for each metric from these two earlier builds.
The newer 26,644-byte peak still deserves investigation. The reason that
earlier builds produced different versions remains open. Keep the raw
traces when investigating changes to the version set.

### 36. Widen toward program comparisons (#42 in the proposal)

A number used as data can sit between two successive bounds and force
another walk. Collect thresholds only from constants directly feeding
comparisons. Other bounds still widen conservatively. This can lose
precision for a loop whose limit is only implicit in the comparison rows.

| Paired fact search around 2e81efa02b | Visits before | Visits after | Reader peak, unchanged |
| --- | ---: | ---: | ---: |
| Lua JSON | 30,675,877 | 11,536,087 | 3,786 |
| Lua Havlak, short | 202,248,335 | 153,437,334 | 18,915 |
| Lua Richards | 3,934,162 | 2,843,076 | 2,653 |
| JS Splay | 22,577,107 | 10,433,057 | 2,043 |

### 37. Generate the scan boundary from writes (#56 in the proposal)

A compact layout already encodes a count of trailing unboxed words.
Continue backward over named slots proven to hold only booleans or
immediate integers. Stop at a missing proof, the six-bit count limit, an
inline list or a metatable in the final word. The layout carries the
constant header bits. Allocation combines them with size and numeric
tail length. The collector uses its existing loop without a new test.
Ordinary slots still get cleared before publication.

In a temporary instrumented collector, summing the extra skipped words
as compact objects passed through the copying scan gave 108,994 in short
Havlak and 1,376 in JSON (two runs with argument 1). These count word
checks avoided, not bytes saved or elapsed time. The scan-tail case in
tests/run.sh collects twice with the same field name at two different
sites. One site can hold a moving reference.

### 38. Subscribe readers at the point of use

Writing a field or a closure word contributes a value to a join. Only
a reader needs to see later changes. Preserve the existing subscription
for tables present before execution because library pruning checks which
names the program asked for. JS property owners read the home slot, so
that lookup subscribes too.

### 39. Share the array growth check

A list growth can update a JS array length. Share the lookup and conversion
in the existing helper by marking it rare. Here are the combined changes
from 38 and 39 with the same V8 v7 inputs against the build at 34ca412ac0.
The bytes cover printed AOT bodies. Reached system blocks have a separate
budget. These figures measure compiler work and output size.

| Workload | Peak readers | Printed text bytes |
| --- | ---: | ---: |
| Richards | 5,080 → 4,978 | 76,356 → 67,644 |
| DeltaBlue | 13,568 → 13,448 | 221,172 → 201,740 |
| Splay | 2,266 → 2,247 | 109,172 → 109,172 |
| RayTrace | 190,937 → 190,780 | 702,464 → 694,648 |
| NavierStokes | 33,764 → 29,766 | 1,054,112 → 894,252 |
| Crypto | 354,764 → 354,532 | 2,288,344 → 2,132,684 |

### 40. Look up lifetime evidence without allocating it

After facts settle, a missing metatable or field contributes no edge to
the loop's reachability search. Only marking an object as old needs to
create its stamp. A temporary probe read KNOWN-COUNT around rounds-seen
on the same inputs at 506f3f5f91 with 38 and 39 applied in both builds.
The search added 651 → 257 records for JSON, 525 → 209 for Richards and
917 → 500 for short Havlak. Each record occupies 56 bytes in an existing
fixed allocation. This leaves room for more facts within the same limit.

### Following a budget failure

The convergence line in bench/budgets.py counts every fact walk after
the first for each function ID across the trace, including restarts.
On JS DeltaBlue, 7,504 of 7,704 walks account for 262,046,428 of
263,329,190 visits. Inspect the changes waking the busiest function
before increasing any limit. Some revisits propagate genuinely new facts.

### 41. Select collector code from the program's layouts

Use the same block selection as regions and coroutine roots. A compact
header, a slim table with a separate list pointer, a compact suffix,
a fully immediate list and an ordinary numeric tail answer different
questions. The allocator, accessors and copying scan consume just the
answers they need. While discovering layouts both table forms remain
possible. An open compiler can itself construct numeric tables.

A paired Apple M4 experiment at ad4cf498ed added the same layout trace
record to the control. The first selection reduced scanner text on all
14 AWFY and six runnable V8 v7 cases. Permute went from 1,356 to 1,300
bytes. Sieve and Queens went from 1,356 to 1,304. Their reachable text
fell by 1,108 bytes each as compact accessors disappeared too. JS Splay
went from 1,356 to 1,316 scanner bytes. JS Richards went to 1,312. These
are static code measurements. The scanner still handles common objects,
forwarding and any shapes the program can produce.

### 42. Charge numeric tails to their final header

The first experiment enabled the ordinary numeric path whenever the
compiler placed a numeric field. The layout reports showed that List,
Bounce and Richards also selected compact suffix handling. Asking only
after the header is chosen saved another 20 scanner bytes in each.
Lua DeltaBlue and Havlak still require both paths. A table built once
as a shared metatable bypasses normal site selection and answers the
same question at its own construction.

### 43. Allocate metadata only for layouts that use it

A method lookup during discovery can leave candidate names even when
the program ends with zero compact layouts. JS RayTrace had 37 such
names. Skip both rooted blocks when the layout count is zero. This
avoids the three-word layout block and 38-word method block in that
case. When there are compact layouts but no names, omit the empty
method block. The two fixed root positions remain available.

### Recheck the decision

Run the full suite and the V8 v7 compatibility runner with budgets.
Compare layout and scan in each AOT report. The scan budget uses the
same 25% headroom as the other native phases. A separate limit keeps
scanner growth visible even in a large image. The scan-tail, late-meta
and changing-meta cases force collections across different layouts.
Inspect the program's allocation sites before removing another path.
A missing observation alone cannot prove a reference is absent.

### 44. Finish the allocation header at layout selection

The layout already determines the size of the object, the extent of
the numeric tail, the optional metatable word and the layout number.
Form one header there. Allocation, scanning and copying read the size
with the same definition. On M4 a single header load reduced reachable
text by 16 bytes on both JS Richards and Splay compared with separately
loading its ID and size in the first version.

### 45. Separate the end of clearing from the end of scanning

Unboxed numeric fields have a constructor write and cannot be scanned.
Omit zeroing them. Named immediate slots can still need initial nil,
so their scan exemption alone cannot remove a clear. In a temporary
instrumented build we filled the omitted interval with 0x45 bytes and
counted it on each allocation. Two runs with argument 1 gave the
following totals while preserving benchmark output.

| AWFY | Compact allocations with omitted clears | Bytes of clearing avoided |
| --- | ---: | ---: |
| Bounce | 202 | 6,416 |
| JSON | 1,736 | 13,920 |
| NBody | 10 | 560 |
| Richards | 30 | 368 |
| List | 62 | 496 |
| Havlak short | 274,962 | 2,950,896 |

JS Richards and Splay both gave zero. The first wrapper version missed
the Richards speed gate at 14.82x. The direct allocator passed. This
does not isolate the timing effect of the wrapper.

### 46. Let a zero cost remove a whole path

At each compact layout, report object bytes and the two payload lengths
to the budget checker. Require consecutive layout IDs and word-aligned
lengths with scan ≤ clear ≤ payload. Zero stays zero under headroom.
Bounce and Storage each have two compact layouts with no payload to
clear or scan. Their compiler can discard the clear and advance past
each compact object without decoding its suffix. The latter choice
cost four extra scanner text bytes on M4. Switching both loop arguments
to the start of the payload gave the same size. Keep the direct skip.

The mixed case matters. Across 78 short Havlak layouts, one instance
of each would reserve 2,920 bytes, clear 1,896 and scan 1,552. For
14 JS Richards layouts these totals are 616, 504 and 496. These figures
price the definitions. Use allocation counts before projecting a runtime
saving. With the changes together against 43d563e200, short Havlak
reached 208 fewer text bytes, while JSON reached 48 more. No existing
budget was raised.

### 47. Subscribe to the first value separately from later changes

When a reader traverses an object's fields, EVERY already reports the
first value of a new member. Subscribe individually only to members
that have values. The same traversal now serves unknown keys, objects
passed into the library and lists whose contents become distinguishable.
A temporary dump of the fact and reader arrays at 5404958987 found
247,690 subscriptions to empty named fields in JS Crypto. Skipping empty
members alone brought total reader records from 354,532 to 142,678.

### 48. Share a miss by the name being sought

An unknown receiver can search every escaped table for a name. Reuse
the existing name record for negative lookups on these tables. On the
first write to that name on an escaped table, spread wakes the readers.
The next lookup subscribes directly to the field. The normal escape
notification still covers a table that already has the field when it
escapes. Unknown writes and metatable fallbacks still contribute.
The late-field regression goes from a fallback to an integer to a
moving reference written through a callback.

**Experiments on M4** with the same workload inputs as 5404958987

| AOT workload | Peak facts before → after | Peak readers before → after |
| --- | ---: | ---: |
| JS RayTrace | 36,946 → 6,791 | 190,778 → 39,044 |
| JS Crypto | 31,133 → 11,247 | 354,532 → 70,874 |
| JS NavierStokes | 7,126 → 4,132 | 29,766 → 10,080 |
| Lua JSON | 4,879 → 4,842 | 3,785 → 3,721 |
| Lua Richards | 3,319 → 3,259 | 2,634 → 2,541 |

Watching whole tables for all misses took JSON from 1,573 to 1,760
walks. Restricting that approach to escaped tables restored JSON but
took NavierStokes from 945 to 997. Sharing by name restores both walk
counts. A shared name can still wake a reader on a different receiver.
Splay took 528 walks instead of 524. Monitor visits alongside reader
counts. Each reader occupies 16 bytes of reserved compiler space.
These counts measure capacity used. They do not measure peak RSS.
RayTrace's fact and reader budgets now use the lower observations.

### 49. Distinguish already consumed results from new information

The first read of a row result marks its unused link word on the same
undo trail as the fact. Spread walks backward. Changes after that read
wake the current function, including a later iteration widening the
result. Earlier changes already reached this walk. Other readers still
receive all changes. Discarding a loop trial rolls back its marker.
After convergence the word is free for table-use analysis.

Paired AOT runs with the sources at 7b9085ebd9 and the three changes
below used the same inputs. On these cases printed text and reachable
text were unchanged. Visits measure compiler work.

| Program | Fact row visits before → after |
| --- | ---: |
| Lua JSON | 11,463,549 → 9,323,703 |
| Lua Richards | 2,845,015 → 2,315,817 |
| JS Richards | 12,713,115 → 10,307,865 |
| JS DeltaBlue | 262,613,052 → 213,776,221 |
| JS Splay | 11,656,838 → 10,545,658 |
| JS RayTrace | 8,105,509 → 7,170,895 |
| JS NavierStokes | 60,967,539 → 58,753,765 |

### 50. Give the printer the same integer bounds as mix

The printer had a separate subset of arithmetic proofs. It now supplies
its own path intervals to core/bounds.qc. Exact words use calc when
safe. Speculation must not execute a potentially trapping divide.
A negative operand of OR supplies a lower bound even if the other
operand crosses zero. The negative-mask case folds to a constant and
return. The adjacent threshold in negative-boundary still depends on
the input. The proof harness checks sampled concrete results against
four interval shapes for all fifteen integer operations.

### 51. Check one observed property in one place

Decode entry, captured and direct-call assumptions at their sites.
Share the actual table, function and small integer tests. The endpoints
of the observed small integer range determine its unsigned membership
test. The recursive guards.lua case leaves the interval at each end.

### 52. A write becomes visible after evaluating its value

A function on the right of an assignment can capture the left hand
variable. Check for that capture after reading the value. The recursive
assignment and immediately invoked function in [basic.js](../tests/basic.js)
return 5. A capture after a completed assignment can still avoid a cell.

### 53. Defer only the exits that cross cleanup

A protected block already distinguishes falling through, returning
undefined and throwing. Keep that completion live through one copy of
the cleanup. Protect the handler only if a finally clause follows.
[try.js](../tests/try.js) covers fallthrough, rethrow, false, bare
return and an overriding return. This does not implement jumps from a
protected closure to an enclosing loop.

### 54. Keep the result of construction

Once the constructor and its layout update finish, the expression only
needs the selected result. Release the prototype, allocation and call
temporaries before reading another operand. A wide entry can still have
many simultaneous arguments. Size its evaluation frame from the function,
keeping the existing limit on speculative opening of callees.

### 55. Erase work already performed

The backward walk knows which values survive initialization. Pack their
loads and the remaining rows in place. Reuse the unused pool slots of
branch targets for their new positions. In a diagnostic build the
Earley-Boyer entry fell from 31,468 to 1,522 rows. Removing a contiguous
prefix alone left 29,505. Calls with no heap growth can also skip the
layout histogram. The heap and fuel checks still apply.

### 56. Make the subscriber list match the wakeup operation

One 64-bit mask names readers in a group of function numbers. A change
merges the mask directly into the pending work, excluding the reader
that already saw it where appropriate. A diagnostic Earley-Boyer walk
held 3,068,754 subscriptions in 147,333 sixteen-byte records before
timeout. The budget still counts all logical subscriptions. The old
hash buckets are gone. [Jones](../tests/jones.qc) checks duplicates,
rollback, indices 63, 64 and 65535, and waking other readers.

### 57. Visit each object once per question

The escape fact never belongs to the member chain. Use its spare link
as a traversal stamp for prototype and escape walks. This removes the
linear search through a fixed list of 8,192 visited objects. A first
query can create a fact, so watch peak facts as well as visits.

### 58. Carry the object through the loop

A moving object can keep its identity while its address changes.
Recreate the plain address where needed. Permute's default projection
at f0f303d7ec used 2,039 open visits, down from 2,588 before this change.
The two repeated walks fell from 683 and 691 visits to 410 and 415
with 355 and 356 residual rows in both cases. No budget was raised.

### 59. End the prototype lookup before reading the children

The same allocation rule now gives an array or constructor receiver
the first register freed by the prototype lookup. Nested arguments need
the receiver and callee. They can reuse all the other slots immediately.
A matched parser probe on the same sources and QX gave the following
entry frame sizes, with identical source row counts.

| Input | Before | After |
| --- | ---: | ---: |
| Earley-Boyer with base and diagnostic driver | 492 | 391 |
| Splay script | 40 | 23 |
| RayTrace script | 34 | 25 |
| Richards script | 34 | 17 |

[construct.js](../tests/construct.js) nests arrays inside constructor
arguments and constructors inside arrays. These are register counts.
The payloads themselves still consume heap space.

### 60. Specialize the layout budget to the allocation

For a budget of N equal layouts, a violation needs at least N + 1
table headers. Each occupies at least one word. A smaller allocation
proves the check without examining a single layout. Fuel and heap
limits still apply. For larger batches, clear only the 4,096 two-byte
counters. The old clear covered twice that storage.

A diagnostic build counted nonempty allocation probes during AOT.
The byte bound settled 8 of 9 for Bounce, 6 of 7 for List, 168 of
169 for Richards and 90 of 90 for Splay. These are avoided histogram
checks. They do not establish a runtime speedup.

### 61. Bind the price of a change to the program

[goals.py](goals.py) writes QC functions of a signed saving. Once the
measurement and target are known, only subtraction and a lower bound
remain. A negative saving consumes slack. Keep each reference separate
and use the tightest bound for the combined goal. Startup and elapsed
time use integer nanoseconds, RSS and file sizes use bytes.

### 62. Bound how many events must change

For an additive budget, even deleting the largest event saves at
most its own contribution. Sum the largest contributions until the
excess is covered. This yields a lower bound on the number of events
that must change if all others stay fixed. One optimization can change
several events. Reused function numbers are distinguished by event
position. The calculation runs only for missed totals.

### 63. Price the next whole-program search from this one

A search must finish propagating facts to all readers. Another search
is optional. Before changing call targets or discarding facts, charge
the last search's row visits against the remaining allowance of 2^27.
This estimate admits six restarts at most and can overshoot if the next
search grows. The allowance leaves room for the observed 119 million
visits of Havlak and rejects a second 104 million visit Earley-Boyer
search. It is an admission rule, never an early exit from a proof.

On Apple silicon, Earley-Boyer AOT matched Node in a 22.4 s build
with 103,917,275 fact visits. The earlier run exceeded 317 million
visits before timing out at 50 s. JS DeltaBlue went from seven searches
to four, 203,009,627 to 108,287,672 visits and 192,280 to 188,448
printed text bytes. It still exceeds the text budget. These comparisons
span upstream changes. They do not establish a runtime speedup.

Queens also exposed sensitivity to function numbering. Adding a helper
moved the largest bind to 232,716 visits with the same 2,462 residual
rows. Clearing the restart flag together with the facts eliminated a
helper and kept the peak below 185,356. Neither changing the read count
nor restricting slot narrowing alone fixed that peak.

### 64. Specialize a peak to every offending event

A peak can move when the largest block shrinks. Emit one obligation
per event above the same limit, in trace order starting at one.
DeltaBlue default binding has two offending walks, requiring 4,941
and 3,854 fewer visits. Fixing only the first leaves the second.
Reader and fact counts are cumulative gauges and keep one peak goal.

### 65. Derive the replacement size from untouched work

For a missed total, subtract the work outside the smallest set of
largest contributors from the limit. Emit a QC definition taking the
combined size of the proposed replacements. The comment above it
identifies exactly which events would be replaced. If those six
largest Richards JS reach events alone change, their replacements
can occupy just 385 text bytes combined. That suggests looking for
a shared source of excess work across more blocks. A change that
also affects other blocks needs a fresh trace.

### 66. Ask what a loop trial can deliver

A whole-program fact walk has no output body. It can join iterations
at a loop head without trying to lay out all the rounds first. The
ordinary loop proof still runs to convergence. A walk producing code
can still expand a known trip count. Joining earlier can widen facts,
so compare the printed code as well as the visits.

Splay JS exposed the distinction. Reducing the trial allowance to 64
left a peak of 196,508 visits. Abandoning a trial on seeing both a
back edge and an exit left 208,316. Removing that trial from proof
walks brought the peak from 322,442 to 167,616 against a limit of
184,523. No new profile, key or per-loop flag was needed.

### 67. Price a restart by its marginal share of versions

Cheaper proof walks allowed JS DeltaBlue to grow from four searches
to seven. Reserve the price of the last completed search. Of what
remains, let the fraction of versions just added pay for another
search of that price. Before any versions exist, use the full share.
The version count is a proxy for opportunity. It does not prove
that a new version will be faster. Check before changing call targets.

Charging the fraction against all visits already spent stopped Lua CD
before its final useful search and broke nine compiler bounds. Using
the remaining visits without the reserve let DeltaBlue grow again.
The combined rule passed the three-mode gate. Against 49e2c20897
on Apple silicon, the following JS AOT programs kept identical counts
of open rows and printed text bytes.

| Program | Fact visits before | After | Peak before | After |
| --- | ---: | ---: | ---: | ---: |
| DeltaBlue | 108,292,926 | 33,289,575 | 460,244 | 125,853 |
| Richards | 9,669,525 | 5,684,067 | 123,631 | 32,925 |
| Splay | 10,204,450 | 4,810,612 | 322,442 | 167,616 |

These are compiler work counts. Runtime, startup and RSS need separate
measurements.

### 68. Compare alternative proofs at their common boundary

A loop trial can disappear, changing every following event number.
Compare all the reviewed phase bounds for each candidate, including
the ones that were already met. Retain the original trace's local
event goals to explain what motivated the change. Reject an incomplete
comparison. The choice is made by the same QC definitions as for
runtime alternatives.

For six JS AOT programs with reviewed limits, QX evaluated 210
bounds from the control at 49e2c20897 and the new search policy.
It selected build 1 for progress and returned -1 for a solution.
The two peak visit misses closed without worsening another measured
shortfall. Treat that as evidence about these compiler costs only.

### 69. Run the same goal with the work removed

Reuse zero-invocation launches. Keep the maximum RSS the launcher
already reports, and compare that and median startup time with the
full workload's memory and time limits. These are conditional estimates.
Startup runs separately and can have a higher peak than a full run.
Never subtract this control from the scored measurements.

On macOS arm64, the peak before invoking Bounce, List, Mandelbrot,
Permute, Queens, Sieve and Towers already exceeded their AOT RSS
targets against the shared C++ harness. A QC image with just
`(def (main sp) 0)` also exceeded those seven limits at 1,441,792
bytes across five launches. Investigate image and launch costs first.
Storage left 24,576 bytes at startup but exceeded its full target by
155,648 bytes. This points to a different experiment with allocations.

For JS Splay default, startup used 1,949,696 bytes against a full
limit of 17,170,432 bytes (Node and Bun 1.4.4). Under that estimate,
even giving all remaining room to 2,560,000 payload elements allows
five whole bytes each. The full peak was 149,422,080 bytes. This
motivates testing sharing or elision with explicit observability
proofs. It does not establish that all elements must be stored.

### 70. Keep discarded computation on the bill

A speculative call can rewind its working rows. It cannot refund row
visits. Fail mix at the first visit beyond VISIT-BUDGET, including
discarded trials. Check SEARCH-BUDGET after every completed function
walk across all searches of a program. The restart estimate from 63
and 67 can underpredict. The hard check rejects the compilation before
using an incomplete proof. Both checks run without a cost trace.

### 71. Attribute emitted bytes before the block hides them

The four output cursors grow downward. Their sum before an ordinary
printer dispatch minus the sum afterward counts net emitted bytes
across all four paths. Fused operations pay together. Structural
control flow and nested bodies are checked at block granularity.
Check packed block bytes and relocation count independently when
printing and again when a block becomes reachable. The latter also
covers prebuilt blocks. A small block can have excessive relocations.

The five rejection probes in tests/jones.qc exercise the first
over-limit visit, search charge, operation and relocation. Packed
blocks are aligned to eight bytes, so a one-byte excess costs eight.
The corresponding exact-boundary probes succeed. Each failure prints
the local row or function number, observed count and bound, followed
by the component and units.

### 72. Bound expansion of each input and cumulative component work

The Apple M4 samples at `828b6abe64` add limits without changing
older limits. In `bench/budgets.py` each projection triple records
peak, total and maximum ratio to source rows rounded up. Bound each
body independently at 125% of the sampled rate times its own input
rows, rounded down. Apply this to row visits, residual rows and
ARM64 instructions. Check that both projections report the same
positive source length. A one-row Bounce input may leave at most
96 rows, even though the largest observed body had 6,223.

In `bench/costs.txt`, the three totals after the event count for
initial, open and bind are visits, rows and register slots. For
print and reach they are instruction bytes, block bytes and
relocations. For facts these three columns are total visits,
maximum visits to one source function and total visits after the
first walk of each function. The next three columns give the
individual peaks. The final column for facts bounds walks per function.
For print and reach the final column is the largest difference between
block bytes and instruction bytes **within one event**. This bounds
literal data and padding even if the totals stay fixed. The 72 peak
measurements come from the arm64 traces at `1cb780c9a5`.
A register slot count measures compiler demand,
not physical registers or resident bytes.

The same native 25% allowance applies. The extra checks run on
existing records with no new runtime counters. The 20 paired projection
files and 43 phase traces used for calibration included
26 existing JS phase overruns. Rechecking the same inputs preserved
every failure. Use `--gaps` to inspect the required reductions.

### 73. Bound the two launches before subtracting them

Callgrind measures N and 2N rounds. Subtracting the counts hides
any common setup, including compilation. Subtracting the measured
loop can also hide a slow loop. Hold each launch to a gross bound
using the historical loop and operation prices, the declared number
of operations per round, and a one-time allowance. A cheaper loop
does not raise any ceiling. Keep the marginal regression check too.

The setup allowances are initial engineering choices for the x86-64
instruction probe. A measured interpreter loop cost 1,902,896 and
2,058,896 instructions, implying 1,746,896 fixed instructions under
a linear model. The default loop measured 8,380,290 and 11,980,290.
Allow 2^22 and 2^26 instructions respectively for fixed work to
leave room for different hot bodies. The two gross bounds test
actual counts without assuming linearity. Revisit these caps with
more measurements. The historical 2% plus half-instruction allowance
is rounded down to tenths before multiplying by the execution count.

### 74. Solve an operation gap in whole instructions

Use the gross difference of the two launches as the measured work.
Add the measured loop to the allowed cost of the repeated operations.
This preserves fractional targets without assigning a negative price
to an operation when its loop is cheaper than the control. A regression,
short launch, long launch and desired cost have separate QC definitions.

In the x86-64 interpreter probe, 4,000 rounds of four integer additions
cost 424,000 incremental instructions, including 156,000 loop instructions.
The target permits 293,600. Replacing 268,000 instructions with 16,000
equal steps and no setup allows eight whole instructions per step.
QX checked the remaining gap at savings of 130,399 and 130,400.
The zero-argument call missed by 279,200 instructions over 8,000 calls.
These counts apply to this primitive probe, not a whole AWFY run.

The visit cap caught a separate regression in `tests/loops.lua`
at c713363d2b. More closed-call slots did not resolve it. Limiting
loop trials after 262,144 visits let the largest bind complete in
5,114,388 visits with 10,904 residual rows. Reserving visits for
completion at the bound-call decision in b9119da765 took 5,143,201
visits with 6,439 rows and the same verified output. Keep the latter
rule. There is no additional loop threshold.

### 75. Select a call by the target already in its row

Wide calls carry a target that identifies their arity. Use it as the
head of the same chains as other operations, including the first
unfused step. The Jones check follows the actual links, requires the
target to stay fixed and allows a plain call, tail return and fused
continuation. Instrumenting the wide-call candidates visited on the
same inputs before and after gave the following counts.

| Program | Before | After |
| --- | ---: | ---: |
| Lua Richards | 1,425 | 124 |
| Lua Bounce | 150 | 14 |
| Lua DeltaBlue | 3,175 | 331 |
| JS Richards | 500 | 53 |

These counts measure planner work. They say nothing about elapsed time.

### 76. Price an unfinished unroll by all its work

A discarded nested trial leaves few rows and can spend millions of
visits. Save the visit position at entry. If the loop can still continue,
allow another round only within the cost of one full entered call per
allowed loop row (500 × 400). The existing whole-bind limit still
applies inside a round. This reuses a field that only real loops need.

The two-depth extrapolation saved visits on tests/loops.lua but produced
26,496 bytes of peak text on Havlak against a 19,390-byte limit. A
one-depth forecast increased Havlak visits slightly. The cumulative
rule reduced Havlak AOT bind visits from 7,768,020 to 6,793,624 and
loop-test visits from 6,355,326 to 6,180,753. Its loop-test image went
from 215,264 to 198,848 bytes with the same checked output.

### 77. Budget branch repair by opportunities to shorten

The first x86 print counts eligible short jumps in the scan that already
finds them. Permit at most that many repairs, capped at four full
reprints. The cap prices repairs at twice the usual two passes. Check
the jump table before indexing it, and discard loop-copy decisions
once on the first repair. Jones checks both boundaries and rejects
one past each. Linux x86-64 AOT of tests/loops.lua matched its fixture.

### 78. Check phases independently of complete projection pairs

Earley-Boyer and RegExp now have Apple arm64 regression observations
for default and AOT phases, under the same 25% headroom as the other
workloads. RegExp also has 44 complete Jones pairs. Earley-Boyer
stopped at the register limit after 440 records of its first projection.
Keep that a failure and still emit the measured phase gaps. Its AOT
fact propagation spent 41,031,191 of 45,478,091 visits revisiting
functions. The next question is which changed fact requires each walk.

### 79. Ask how many changes a bound requires

For every measured bound, QX can evaluate
`(<name>-minimum saving fixed available)`. Give the net saving per
occurrence, the one-time cost of the change, and the number of eligible
occurrences. The result is the smallest count that closes the gap, zero
if existing slack pays for the change, or −1 if the inputs are invalid
or the available work cannot suffice. Use whole units of the same
metric. Count only savings that can occur together.

For example, at 7842818c85 one Havlak collection copied 5,768,088 bytes
including 119,041 tables. The measured RSS target was 5,283,840 bytes.
To fit just that live snapshot into the entire allowance, a change that
saves eight bytes per table would need at least 60,531 eligible tables.
Only 27,113 tables in that collection held an inline two-slot list.
Saving one word in each could recover at most 216,904 bytes.
A smaller graph still needs
a separate peak RSS measurement including code and copying space.

### 80. Let measured survival buy the next allocation window

On Splay a growing live set was being copied once per short allocation
window. When a full window exceeds HEADROOM, the live set exceeds that
window, and reclaimed bytes are less than half of new allocation, allow
twice the live set. Keep the pending request, thread charge and hard
space boundary. Explicit collections and unknown reclamation cannot
trigger this rule. The measurement includes dead objects from earlier
windows, so it gives a lower bound on how much new allocation survived.

In isolated Apple arm64 default builds from a76f859dc2, Splay went from
13 to 9 collections and from 109,136,328 to 43,206,216 bytes copied.
Five rotated runs gave median retired instructions 691,835,167 →
566,822,045 and RSS 105,365,504 → 78,741,504 bytes. The other seven JS
cases had flat RSS. Single-run Lua checks showed the tradeoff when growth
ends early. RSS rose by 800 KiB on DeltaBlue, 336 KiB on JSON and 16 KiB
on Havlak. The remaining Lua cases were flat.

### 81. Share an existing subscription across escaped metatables

A question that already follows all escaped tables needs one notification
when any of their metatables changes. A direct lookup still follows the
individual slot. Check both initial publication and later widening.
Earley-Boyer went from 1,515,747 readers to 928,460 with identical image
bytes and unchanged visits. Tighten the reader budget to the new count.
Five attempts to reorder walks increased visits to 56–93 million.

Pricing every entry like a loop round reduced some short JS runs but
pushed Lua DeltaBlue to 612 peak registers against 583 allowed and NBody
to four binds against three allowed. Restricting that price to straight
functions still broke DeltaBlue. Keep existing entry prices.

The Earley-Boyer Jones projection still reaches the register limit on
function 440. The source has 31,452 rows and 391 registers. Of the first
60,000 intermediate registers, 31,405 held constants. Investigate delaying
register assignment until the first residual use.

### 82. Charge a compilation for every projection before publishing it

A Navier-Stokes loop took 290,275 visits to bind and 4,857 more to
open. Reading ROWS-DONE after printing charged only the latter. Take
the difference of the visit counter at the boundaries of a compilation,
including guards and numbered versions. Reject a request that exceeds
the single-projection hard limit in aggregate. Verify the exact boundary
with two synthetic projections and reject one extra visit.

The soft lookup policy used to count mostly the last opening. Applying
its old threshold to all visits raised CD's peak to 78,205 against a
38,980 budget and broke DeltaBlue and Havlak. With full accounting
the lookup heuristic uses 128,000 visits instead of 16,000. Bodies
cheaper than WORTH can still widen after the minimum miss count.
No hard ceiling increased.

### 83. Release an empty copying destination before the peak

If filling the next allocation window would already require another
arena, release the empty outer space. Keep the copy boundary page.
A collection requested early can relocate at the current size. A failed
release leaves the old arena intact. Five isolated Splay runs on Apple
arm64 gave median peak RSS 75,251,712 → 64,946,176 bytes. Instructions
rose 0.05% and median cycles differed by less than 1%. A manual
collection with 550,000 live records preserved every checked field.

### 84. Ask one tag question about two loop operands

A small integer has all sixteen high bits set. Their intersection can
have this tag only when both inputs do. On the Linux x86-64 no-JIT
primitive the loop went from 39 to 38 instructions per iteration.
Integer addition still cost 16.8 after loop subtraction. Trying the
integer path first in JS addition made Navier-Stokes worse.

### 85. Verify a measured result and protect a met target

Every selected primitive now checks its result outside the loop.
The historical tolerance on an operation that met its goal can no
longer allow a regression beyond that goal. The length test checks
the exact ceiling and one instruction over it. All 35 operations passed
at 1, 18, 4,000 and 200,000 rounds in Lua 5.4.8 and both Quench modes.

### 86. Use the same object boundary for image traversal and collection

Running startup and one invocation from a single JS image exposed a
compiler stack overflow on Crypto. The last printed block was valid.
The image walker included class bits in the byte count. A 40-byte table
with class 1 appeared to occupy 4,294,967,336 bytes. The shared
`header-size` definition bounds both discovery and relocation.
The Jones test checks each offset and fails on the first excess word.

The single-image driver also removes a second compilation from AOT
comparisons. In the initial Earley-Boyer probe the separate startup
image took 29 s to build and was larger than the workload image.
See [the verified measurements](RESULTS.md#aot-measurements).

### 87. Separate a method's identity from demand for its code

Wildcard reads can expose JS methods without calling them. Record calls
in the same argument slot used to establish that a user function is
reachable. An unknown target keeps every candidate. Escaped methods and
internal callbacks keep their entries too. The image always follows the
public property cell, even when the body contributes no code.

Richards fell from 259 to 182 reachable blocks and 152,140 to 98,716
instruction bytes. The single-image executable fell from 231,680 to
182,432 bytes. Four reach bounds now pass. Three open and print bounds
still fail. All 24 JS compatibility checks passed, with 17 AOT and two
default budget violations remaining. No threshold changed.

### 88. Count reclaimed bytes when only the region rewinds

The collector adds occupied region bytes to heap usage before copying.
A separate region cursor leaves the heap allocation window intact.
Only programs that rewind the heap itself need the unknown reclamation
case. Give that question its own bit because the form reader reserves −1.

On macOS arm64 against `022d36d47e`, three fresh Splay AOT runs with
the same verified driver gave median retired instructions of 302,874,120
before and 268,768,368 after. Peak footprint went from 52,314,640 to
48,775,672 bytes. Both images were 116,768 bytes. Richards kept its
1,196,440-byte peak. A separate attempt to charge discounted expansions
by residual row count broke AOT compilation of the JS exception test
and a Lua test. That change was discarded.

### 89. Share the first matching byte

The lexer already finds the first match in eight bytes, even when
subtraction borrows into the next byte. Text search and JS literal
regular expressions can use that position directly. Mix removes line
and escape handling when neither matters. A negative delimiter leaves
byte zero available to search. Verify embedded zero, CR, LF and a final
partial word.

An arm64 RegExp probe against `ec9a843d9a` reduced retired instructions
from 708M to 678M without JIT, 1,135M to 1,104M by default and 581M to
552M in AOT. Extra set and jump-table rewrites gave no further gain.

### 90. Charge a restart for the original functions too

Search restarts visit original bodies as well as versions. Account for
both once versioning starts. A rule based only on visits per fact cut
RayTrace's search further but broke Lua CD, DeltaBlue and Havlak budgets.
Sharing a result across copies of a source call also broke those budgets.

On arm64 against `af7782f00e`, the cost rule gave these results for the
same single-invocation driver. Counts are visits during propagation.
Instructions are medians of nine alternating verified executions.

| JS AOT | Visits before | After | Image bytes before → after | Instructions before → after |
| --- | ---: | ---: | ---: | ---: |
| RayTrace | 40,462,448 | 27,333,432 | 986,816 → 822,656 | 37,325,056 → 37,160,264 |
| Crypto | 51,506,972 | 37,113,606 | 1,134,560 → 1,085,312 | 136,013,650 → 137,762,590 |
| DeltaBlue | 29,483,181 | 22,893,283 | 198,848 → 198,848 | 14,453,129 → 14,454,399 |

Crypto spent 1.3% more instructions at runtime. The measured cycle
median was within 0.1%. DeltaBlue's cycle median rose 5.2%. The
compiler savings do not establish a runtime speedup.

Four compact layout phases lacked baselines, preventing checks of all
their other costs. The two builds with and without the call-price probe
agreed on every per-site reserve, clear and scan count for Crypto,
Navier-Stokes, RayTrace and RegExp. Added only these four records.

### 91. Spend the same samples on more phases

A fixed stride of 64 can report a single argument kind forever on a
periodic stream. For ordinary calls take one observation per block of 64
and move its offset back one place every two blocks. Over 8,192 entries
the 128 scheduled observations cover each phase twice. Shannon entropy
of the sampled phase rises from zero to six bits. This is a property of
the schedule. It says nothing certain about the values. Short warmups
can stop before a full cycle and guards still check the actual arguments.

Loop scores can skip blocks. Rotating them as well cost Crypto about
10% more retired instructions on f489d49548. Sampling every crossed
block cost JS DeltaBlue about 68% more. Keep those scores on their
existing schedule. The Jones test enumerates a complete ordinary cycle.

### 92. Charge the running loop before buying the entire function

The entry estimate describes a cold function. Once a loop has compiled,
its measured visits are stronger evidence about how much of the observed
work remains. Use one balance for entry, loop and inlining decisions.
An entry must pass its usual price and have positive credit. No extra
profile storage. Charging the full entry estimate again on top of prior
spending increased Havlak instructions by 1.6% in the first probe.

In a RegExp trace the loop took 116,843 visits. A score of 107,851
still triggered a further 114,705 visits for the enclosing function.
Checking the balance removed that second bill even with phase rotation
disabled.

Mac arm64 against 9ec51f21c4, twelve paired fresh launches per program,
six in each order shuffled together, equal output. Median percentage
changes from time -l, with one suite run per launch.

| Workload | Instructions | Cycles | Peak RSS | Pairs with fewer cycles |
| --- | ---: | ---: | ---: | ---: |
| JS RegExp | −14.32% | −12.41% | −5.95% | 12/12 |
| Lua DeltaBlue | −1.31% | −2.28% | −0.12% | 11/12 |
| JS Richards | +0.43% | +0.28% | unchanged | 5/12 |
| JS Crypto | <0.01% | −0.06% | unchanged | 7/12 |

Under independent equally likely signs, two-sided exact sign tests on
the two cycle reductions give 0.00049 and 0.00635. These are exploratory
comparisons on workloads used to develop the rule. They measure
repeatability on this host, not performance on unseen programs.

### 93. Test whether removing a component could close the gap

Measure the work once without probes and separately with the process
CPU clock around compile-live and compiled-osr. Group the latter events
by source function number. Count every event after its first as repeat
work, including different loop entries. Some repeats are useful. This
is an optimistic screen for where to investigate, never a deduction
from a benchmark score.

Three fresh processes per measurement on arm64 at 22b971e84a. The gap
uses the earlier default-mode Node and LuaJIT reference medians from the
cebd086194 run. These are separate CPU and elapsed measurements in ms,
so close calls need fresh paired runs.

| Program | Elapsed gap | JIT CPU | Repeat CPU | First investigation |
| --- | ---: | ---: | ---: | --- |
| JS Crypto | 7.47 | 30.72 | 23.76 | Repeated exits |
| JS Earley-Boyer | 31.55 | 33.82 | 29.88 | Exits and residual code |
| JS Navier-Stokes | 33.13 | 24.66 | 0 | Loop body and first compilation |
| JS RegExp | 20.70 | 14.91 | 4.67 | Matching and string traffic |
| Lua Sieve | 16.99 | 2.98 | 1.44 | List access in the running loop |
| Lua Towers | 10.10 | 3.92 | 1.36 | Calls and table access |

### 94. Price the first lookup exit before paying for another projection

Tracking the reason at replacement exposed six exits for non-integer
keys across just three Crypto functions. Each function was rebuilt twice
for the same operation. Keeping every such lookup in native code cost
Lua Towers 9.25% more instructions. Instead, keep it when the estimated
cost of one replacement already passes the threshold used to settle
guards. The lookup still handles the actual key. The estimate changes
only where execution continues.

In the isolated probe against ac60cfb327, Crypto opened 12 bodies
instead of 17 and Earley-Boyer 29 instead of 32. Twelve pairs in
balanced shuffled order gave median cycle changes of −15.96% and
−5.89%. Lua DeltaBlue rose 0.64%, JSON fell 0.11% and Towers fell
0.38%. Crypto's largest opening still took 5,827 visits against 4,973
allowed. Removing repetitions leaves a separate peak to reduce.

That first probe failed the two-iteration Lua DeltaBlue check. Peak
binding reached 1,931 rows against a limit of 1,598. Restrict the
estimate to the first version. Later versions use recorded exits.
In a single-run trace this reduced Crypto from 17 openings to 13 and
Earley-Boyer from 32 to 31. The two-run DeltaBlue test now fits.

With this restriction against ac60cfb327, the median paired cycle
reductions were 12.54% for Crypto and 4.69% for Earley-Boyer. All
twelve pairs improved in each case. Lua DeltaBlue was 0.41% higher
and JSON 0.22% higher. The full suite passed without changing limits.

### 95. A mismatch supplies a necessary test for the next candidate

A 16-byte pattern with a repeated first byte exposed literal search in
both languages. C used memchr and two overlapping word comparisons.
Start at the far end when the first byte repeats. After a failed match,
the first different byte gives the next offset to search. Full words
must fit the candidate. A single byte needs no verification loop.

Lua default retired 7,901 instructions per search in the initial probe,
1,058 after reusing the mismatch, 665 after checking whole words and 503
after choosing the initial offset. JS default went from 6,797 to 592.
Clang used 58. The results use the prefix kernel, with 5,000 and 50,000
rounds, three samples each. The first build used b41a69d2be and the last
5245846871. See [benches/primitives](../benches/primitives) for the isolated programs.

### 96. Count the output before allocating it

If a global substitution deletes one literal byte, the survivor count
defines both the allocation and the last possible write. A rejected
byte can occupy the next unfilled slot because some subsequent survivor
must overwrite it. Return the input unchanged on a miss. A limited
substitution, character set or callback still uses its full definition.

The erase kernel includes misses, consecutive matches and trailing
deletions. Across 8cfa6d7d4e to 5245846871 Lua AOT went from 4,332 to
673 instructions per round and JS AOT from 1,625 to 1,041. C used 129.
The scalar C loop writes to a bounded stack buffer. QC also counts,
allocates the result and implements the language call.

### 97. Share the branch proof with arithmetic

The C loop advanced the cursor with CINC. The printed QC loop compared
twice, materialized two booleans and added. If a comparison has no
remaining user and its inputs have stayed the same, its flags can
increment the accumulator directly. Testing against zero reverses the
condition. Both the count and the fill use the rule. QX printed 91
instructions for without-byte, down from 97 before relocation. Lua
AOT went from 759 to 672 in the isolated probe. QX now records function
names in --blocks traces so closed code can be inspected separately.

### 98. A widening budget belongs to the growing range

Reversing the order of the fact walks and visiting small bodies first
both left the RegExp peak at 70 walks. The high bound of one integer
range changed 67 times. A unit increment after the range has opened
now asks for at least double the previous positive high bound before
rounding to a program threshold, capped at the largest immediate integer.
The isolated probe took 17 walks at peak and 7,664,990 visits in total,
down from 8,835,495. Crypto peaked at 48 instead of 66, still above its
limit. The RayTrace visit count was unchanged. All three image sizes
were unchanged. More aggressive widening after a cache line reached
14 walks on RegExp but discarded more range information.

### 99. Check why execution left a site before widening it

At 49bb9ca504 DeltaBlue's two-invocation check peaked at 23,704 bind
visits and 1,928 open visits. Removing the interval experiment gave the
same miss. A larger exit bitset reduced the open peak to 1,318. Testing
a second bit from the exit reason in the original word gave the same
open peak and 15,449 bind visits without expanding the table. The limits
remain 16,951 and 1,563. This is still approximate. A collision can keep
an unnecessary path compiled, so it must never prove a value or type.

Upstream 3b16c5e48a independently expanded the bitset to 16,384 bits.
The final build keeps that change. The two-bit experiment remains a
measured alternative if table space becomes a constraint.

### 100. Count both endpoints of a zero-based range

After bit masks joined the threshold set, the RegExp peak moved from
17 walks to 19, above 18 allowed. Doubling the number of values from
zero through the old high bound gives a new bound of twice the old
one plus one. This reaches an all-ones mask exactly from the previous
mask. The probe met the limit at 18 walks. Rounding to another whole
bit reached 16 but widened more ranges. The inclusive rule retains
the smaller interval and needs no bit scan.

### 101. Price a loop constant by its use

In the orbit primitive the AOT inner loop reloaded 4.0 every round.
An integer addend already available as a shifted fixed register was
occupying a loop register. Asking the printer's existing half-word
question before reserving a register shortens the ARM64 back edge
from 52 to 48 bytes. Five-trial repeat costs were 365.79 then 341.77
instructions, against Clang's 369.36. The full AWFY Mandelbrot test
changed by less than 0.1 percent. Sieve AOT also led the scalar C probe
at 69,162 versus 77,329. Relinking nodes still took 135.54 against 27.53.

### 102. Spend a store on each possible byte

The RegExp skip table has four words of membership per position.
Visit their set bits from the bottom and clear each bit once. Process
positions in order so the last matching position still wins. Four
stores per fill step and a separate loop over words put both fixed
trips within the existing unfolding allowance. Three million tables
of eight singleton sets took 16.79 billion retired instructions before
and 777 million after. Clang -O3 used 648 million. The full RegExp AOT
run moved only from 549 to 547 million before the next change.

### 103. Carry the bit position as one operation

Clang used RBIT and CLZ. QX isolated the bit, converted it to a double
and extracted its exponent. Giving ctz one row also gives mix a bound
of 0 through 64, or 63 at most when the input interval excludes zero.
Zero has 64 trailing zeros. The same sparse probe now takes about 705
million instructions. ARM64 still uses an extra address addition for
the second to fourth words and sixteen register-pair stores to fill
the table. The operation also serves register selection, string
comparison, parsing and loop exits. Test zero and all 64 positions.

### 104. Keep precision where it prevents a larger search

On 14032a0657, removing first-iteration separation during fact walks
raised RayTrace visits from 23,608,120 to 23,620,893. Skipping the
attempt to narrow a stable loop guess saved 222k visits on RegExp
but increased RayTrace to 29,164,697 and grew its image from 642,080
to 806,240 bytes. Neither change survived. Count the visits and
versions enabled by a weaker answer before dropping a proof.

### 105. Advance the address and the distance together

Skip positions are contiguous at RE-SET-NODE spacing. Carry the next
address and the decreasing distance instead of multiplying the ordinal
by the stride and subtracting it from the length at each position.
This preserves overwrite order. The sparse probe fell from 705 to 606
million instructions. Applying the same rewrite to C brought Clang from
648 to 522 million. The improved reference still leads, with vector
fill, precomputed byte bases and a shorter loop tail.

### 106. Stop pricing unrelated comparisons after the short index range

The inclusive counter rule still walked through thresholds as far apart
as 100, 1000, 2321 and 268435455 on RayTrace. At 4721cc6d02, going
directly to the integer tag limit on every rising unit step reduced its
fact visits from 23.61M to 21.27M but grew the JS Richards image from
116,768 to 133,184 bytes and increased Lua Havlak visits by 1.31M.

Keep doubling through the existing line of short indices. On another
unit step from that point, widen to the integer tag limit. This kept
Richards at 116,768 bytes. Havlak visits fell from 46.71M to 40.36M,
CD from 33.01M to 29.04M, RayTrace to 21.94M and Splay from 3.07M to
2.72M. RegExp peaked at 14 walks. This is a compile cost policy. It
only enlarges the bound and leaves exact joins unchanged.

### 107. Keep the incoming range until the back edge is known

A stack transfer advances a rotating index in 1 through 3. Clang kept
the index in a register. The loop's last tightening attempt in mix
joined the back edge with the already widened header, losing the bound.
Keep the incoming register number in the other half of the same word.
Check the new interval on entry and on every edge as before. The chain
probe fell from 135.5 to 42.46 AOT instructions per transfer versus
27.63 for C. Default still spends 645.26. The two-edge test requires
a value outside the initial interval on alternate trips.

### 108. Settle addition before probing strings

For two matching numeric tags the JS plus operation can dispatch
without asking whether either operand is a string. Grid default fell
from 78,736 to 66,300 instructions per stencil round. Interpreter
work fell 11 percent. The AOT probe grew 1.9 percent to 48,985 against
13,774 for Clang. The full Navier-Stokes density checksum remained
320561467 while retired instructions fell 6.5, 5.2 and 4.4 percent in
interpreter, default and AOT respectively. DeltaBlue and RayTrace
AOT runs grew about 1.3 percent in the isolated comparison.

### 109. Separate payload storage from tree manipulation

Eight thousand depth-five Splay payloads imply 504,000 object literals,
256,000 arrays and 512,000 string concatenations. These are source
operations. The runtime may share backing storage. A retained graph
traversal produced checksum 11220480 in JS and C. Peak RSS was 54.9 MB
for JS AOT, 50.3 MB with individual C allocations and 44.1 MB with
an arena. C used snprintf for construction, so the counts cannot isolate
allocation speed. No evidence justified merging mutable array identities.

### 110. Measure the retained graph after saving an allocation

Replacing the C probe's pair of formatted strings with one exact
allocation and copies reduced AOT's reference to 95M instructions and
37.95 MB peak. Constructing one immutable result per tree in C used
68.8M and 28.23 MB. Moving that computation by hand in the JS probe
brought AOT from 297M and 54.90 MB to 174M and 30.20 MB. A compiler
would need to establish unchanged primitive conversion across calls.

An experimental parser rule joined a literal prefix, value and literal
suffix in one allocation. The payload alone improved from 298M to
223M, but the complete Splay AOT run went from 268M and 49.12 MB to
303M and 78.77 MB. Giving high survival more room still took 284M and
72.79 MB. Rejected both changes. Fewer allocations do not by themselves
bound the live bytes copied during collection.

### 111. A string already has its text

JS conversion delegated strings to shown, which checked for strings
and delegated again to text-of, which returned the input. Returning it
at the original conversion removed those calls. Splay on 7022096ab6
took 567M then 537M instructions in default and 265M then 239M in AOT,
with peak RSS within one page. Moving the check after float conversion
took about 541M and 242M. No new parser or collection rule was needed.

### 112. Price the order of pending proofs

On 9838b93de5, repeatedly choosing the smallest pending function by
source row count raised RayTrace visits from 22.69M to 23.29M. Grouping
lengths by 64 reached 23.37M and always choosing the first pending bit
reached 28.21M. All three raised Splay visits. Retain the forward sweep
so a waiting function can receive several updates before it runs.

### 113. Clearing a subset cannot make a nonnegative integer negative

Search subtracts the least set bit from a free mask. For nonnegative
x, the subtraction x - (x & y) only clears bits. Keeping zero as a
lower bound cut default instructions per search from 20,726 to 17,950.
The proof checks either operand order and requires no sign fact on y.

### 114. Observe the sign of a small argument

A small argument seen only at nonnegative values can enter with a
narrower range. The entry and recursive guards must both check the
lower end. On a negative small argument, widen to the signed interval.
Search reached 16,220 instructions per round and its recursive body
fell from 920 to 440 bytes. Clang used about 8,762. The bit-mask probe
and AWFY Queens have different representations of the board.

### 115. Carry a unit-step proof across the linked back edge

The bottom test i < k implies i + 1 < k + 1. Only a back edge with
that exact immediate comparison on the same register skips the header
test. Keep the initial entry and tighter comparisons. The descending
case reverses both inequalities. On ARM64 the Lua AOT pairs probe
removed two instructions on each of 91 trips. Measured cost fell
from 4,077 to 3,899 against 1,666 for C. NBody already unrolled its
small inner loop and showed no material change.

### 116. Charge the final word to the copy only once on long slices

An unaligned slice of 8 to 16 bytes fits between two end loads. At
eight they coincide. Beyond 16, copy the whole words preceding the
last byte and cover the end with one overlapping word. The new splice
probe exercises 7, 8, 9, 15, 16, 17, 31 and 32 bytes at varying offsets.
All six guest modes saved about five instructions each. Lua AOT fell
from 226.9 to 221.5 and JS AOT from 512.4 to 507.1 against C at 60.6.
Changing only the word count lost ground. Specializing the first
operand of a join as well barely helped Splay and was dropped.

### 117. A constant can name a tagged object

The empty Lua result list and a pair can reach the same return.
Forgetting the identity of a tagged constant before combining the
answers let a caller see 2 as the second result of an empty return.
The separate count was correctly zero. Keeping the positive identity
in seen-what fixes tests/guards.lua under AOT without widening every
list access to include nil. The small example alone passed before the
repair, so run the complete guard program as an image too.

On 3ffcd07217 against 3e3f69d3dc, the default Queens run (1,000)
fell from 524.57M to 512.42M retired instructions (median of three).
Richards, NBody and Sieve were within 0.1%. The primitive wins leave
large gaps, especially JS pairs at 25,469 instructions per AOT round
versus 1,665 in C. With five Lua starts and three runs, the default
boards met 19/42 Lua and 19/24 JS targets. All 24 JS results matched
but 13 cost limits failed across Crypto and RayTrace.

### 118. Use the producer of a mixed object as the version boundary

Measure the cost of each additional whole-program search before
changing the limit. On a654b6c567, RayTrace went from 5.98B build
instructions with no restart to 12.89B with one and 23.06B with two.
Execution stayed near 33M. Splay gained from successive searches,
falling from 214.85M to 205.52M. Keep the opportunity to specialize.

For an object made here, a separate call site can distinguish its
allocation. A function forwarding mixed results can instead use facts
about its receiver and function arguments. Removing the unconditional
split for mixed results reduced RayTrace build instructions to 14.30B,
visits from 22.84M to 15.23M and image bytes from 806,240 to 527,168.
Restricting receivers to single objects alone left 22.50M visits.

That first cut broke CD's binding register budget (887 against 733).
Retaining call-site splits for exactly two known alternatives recovered
447 registers and kept RayTrace at 14.31B build instructions. Selecting
by function size failed CD on both sides of the threshold. Keep splits
for producers and binary alternatives. For wider sets ask which input
differs before making another copy.
