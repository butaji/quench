# What should survive specialization?

Take this Lua function.

```lua
function choose(x, y)
    if x then return 42 else return 123 end
end
```

Warm it with two small integers. The native body can return 42 without
reading either parameter. Change just `y` to false and that body still works.
Change `x` to false and it must return 123.

There are three different answers to “what does this function need?”

| Question | Answer for this call |
| --- | --- |
| Which inputs can the source read before overwriting them? | x |
| Which property justifies the constant answer? | Lua truth of x |
| Which inputs does the specialized body read to compute 42? | None |

The guard belongs to the middle row. Looking only at the profile guards
too much. Looking only at the printed body loses the condition that made
the optimization correct.

**Make every specialization say what must hold for its answer to be valid.**
The answer includes the code, the facts given to its caller and the effects
it promises. Represent these requirements with the facts already attached
to rows and functions. Keep a dependency only as long as a consumer needs it.

## The first saving

[read-later](qc/core/write.qc) already computes the live inputs while
walking backward for [sited-rows](qc/lua/compiler.qc). Return its first
word before releasing scratch space. All argument slots fit there.
Before binding, widen each unread ordinary parameter to the full range
with no kind or layout. [The guard](qc/lua/heat.qc), the specialized body
and direct callers now see the same assumption. The closure is separate.
There is no extra walk, persistent mask or new guard operation.

On Apple Silicon, using the example above and the same QX for both source
trees, the following changed from the implementation at `565ea6542c`.

| Probe | Before | With entry liveness |
| --- | ---: | ---: |
| Rows from binding guard-call to guard-spec | 26 | 20 |
| Misses after changing only y | 1 | 0 |
| Additional misses after changing x | 1 | 1 |

[check-guards](tests/jones.qc) checks the two transitions against the live
miss counter and checks both results. The row count is a local diagnostic.
It says nothing about elapsed time across AWFY. The implementation still
guards the observed numeric range of x. Accepting every truthy x would be
a further improvement.

## One definition, several useful results

Write `M(f, a)` for binding the first input of f with mix. The
[Futamura projections](https://profs.sci.univr.it/~giaco/download/jones-notes.pdf#page=23)
give three ways to obtain the same residual rows.

```
body(P)     = M(execute, P)
compiler    = M(mix, execute)          compiler(P) = body(P)
generator   = M(mix, mix)              generator(execute) = compiler
```

[The Jones suite](tests/jones.qc) exercises all three.
[Production compilation](qc/mix/project.qc) uses the first directly.
The second offers a way to move repeated work to QX build time. The third
lets QX repeat that construction for another interpreter. Neither equation
guarantees a cheaper compilation.

**Jones optimality.** Pick a direct QC implementation under the same
argument types, representation, effects and calling convention. Compare
the specialized interpreter with that implementation. Equality between
projections alone can leave the same overhead in both. Keep exact
`same-body` checks for canonical small programs. For larger ones count
dispatches, frame accesses, boxing, calls and allocations on the hot path.
Separate the checks needed at entry from the work done per iteration.
A typed result must survive the next call boundary too. A fast arithmetic
body that boxes on every back edge still has work to remove.

**Generalized partial computation.** A condition can have a known answer
while its operands are unknown. [Futamura's GPC](https://fi.ftmr.info/PE-Museum/GPC1987.pdf)
makes this a proof question. Here the language defines truth, the caller
may know a tag interval, and mix proves the branch. On failure emit the
ordinary operation. Use the facts on each branch and retain only shared
conclusions at a join. Machine arithmetic, aliasing and moving memory
limit which conclusions are sound.

**Abstract interpretation and binding time.** [walked](qc/lua/facts.qc)
already calls residual with no output function. It propagates answers to
readers before code is requested. Let a function ask the same question
whether a fact came from a closed program, a checked observation or an
earlier branch. Its origin determines where proof is due. A static proof
costs no guard, an observation needs validation, and a path fact expires
outside its dominating path. A budget can decline an optimization. It
cannot turn an observation into a proof.

## Inventory and direction

The [proof inventory](bench/PROOFS.md) tracks 74 applied ideas with executable
examples, row counts and counterexamples. Use it to distinguish a missing
local rule from a fact lost between the caller and the operation.

Start with a missing proof that affects a measured workload. Check correctness
before pricing the saving. The [benchmark snapshot](bench/RESULTS.md) gives the
current coverage and the cases where the cost targets still fail.

| Question | Evidence available now | Next decision |
| --- | --- | --- |
| Can an input change the answer? | Source liveness eliminates guards for unread arguments. The Jones suite also checks a folded branch. | Count observed guards stronger than the predicate that justified the fold. |
| Which object owns a property? | JS property reads, writes and method filtering use the same owner rule. An escaped function exposes its property table. | Check that joining receiver sets keeps all possible owners while preserving the original receiver as `this`. |
| Which code is reachable? | Whole-program facts wake readers. QX follows blocks and objects. | Compare the method targets observed by the interpreter with those retained by AOT on small polymorphic programs. |
| Is a new version worthwhile? | Function keys and hard limits bound the search. | Count equivalent residuals before changing the version policy. Include the caller's assumptions. |
| Does a call change this load? | Stores know about overlap. Calls have coarser effects. | Measure redundant loads across a closed helper with one known write. |
| Which work belongs in QX? | Direct specialization is in production. Self-application is tested. | Compare native compiler cost and reachable bytes on the same inputs. |

### A reachability test for the design

A JavaScript constructor can be stored in an array, read through a dynamic
index and used to construct an object. There are three identities here.
The value called is the function. Its `prototype` field lives in the function's
property table. The new instance is the receiver of an inherited method.
If the function escapes but the table does not, the AOT analysis can miss a
method reached through the alias. If method filtering looks in the function
instead of its table, it can reject a valid receiver.

[The owner rule](qc/lua/facts.qc) now maps each possible receiver to storage
before joining the alternatives. Method filtering returns the original
receiver. Indexed reads of `arguments` also see the values put in it.
[The regression](tests/owners.js) exercises a dynamic index, a constructor
passed to push, a mixed array and an argument list. The same repair kept
the necessary methods in Richards and RayTrace without retaining every
function in either image.

## How an improvement travels

Put the rule at the earliest point where its inputs have the same
meaning. Pass the result to the next consumer that can use it.

| Question | Definition | Who benefits |
| --- | --- | --- |
| What does this row compute? | [calc](qc/core/rows.qc) | The interpreter, exact folding in mix and path evaluation in the printer |
| Which results remain possible? | [bounds](qc/core/bounds.qc) | Mix with forward facts and the printer with facts local to a path |
| What does an observation justify? | [Guard predicates](qc/lua/rules.qc) | Entry profiling, closure checks and direct calls in the shared Lua and JS runtime |
| Who needs to run again? | [First read and subsequent changes](qc/lua/facts.qc) | Both front ends during whole-program analysis |
| Which payload words need work? | [Layout selection](qc/lua/facts.qc) | Allocation, collection and the budget report |

For example, setting all high bits with an OR makes the result negative.
The sign and the lower bound survive independently of the source
language. Mix can eliminate a comparison. If it survives because the
bound is true only along one path, the printer can ask the same rule
there. An interpreter running a concrete value asks only for the result.
No compiler analysis belongs on that execution path.

A language owns the meaning of a property or a conversion. A machine
owns the price of an instruction. Share the proof between them only
once its assumptions are explicit. Measure extra analysis against work
removed from the resulting program and report both.

## What earns an instruction?

Start with the exact observation the program can make. A byte store
observes eight bits of its input. If those bits match the previous byte,
the wider word containing it is still known. In
[repeat-byte](tests/proofs.qc) that single fact removes both the second
store and a later wide load. Change the byte and both operations matter.
The rule lives where mix already decides what a load would return.

Use that example as a review procedure for the next hot function.

1. Pick a surviving load, branch, conversion or call in its printed code.
   Name the result, side effect or recovery step that requires it.
2. Find the row that produced it. Ask for the weakest condition that would
   allow the operation to disappear. Check the facts at that exact point,
   including the path, the last overlapping write and the caller.
3. If the condition follows, consume it there. If only the run observed it,
   compare the avoided work with the guard and the cost of a miss. When
   two observations yield identical code and result facts, share the body.
4. If the operation must remain, give the printer its proven width, range
   and uses. Check the actual instructions and spills. A saved row can still
   cost a register or an extra move.

For JSON, first separate time spent specializing from time in the generated
parser and table accesses. For NavierStokes, count distinct residual bodies
and the time to produce them before increasing any opening budget. In both
cases use temporary measurements from the existing walk. The program in
the image needs only the surviving code and facts.

## Experiments in order

### 1. Derive the guard and the direct call from one condition

The entry profile, upvalues and direct calls now use the same concrete
predicates for the properties they share. See [rules](qc/lua/rules.qc)
and [heat](qc/lua/heat.qc). [fits-arg?](qc/lua/compiler.qc) can discharge
a guard using ranges and remembered loads. When it cannot, self-guard
describes the check the direct call must perform. Keep static proofs
and runtime checks aligned by testing the values at each boundary.
Never start another residual walk inside this one. It would overwrite
the current walk's scratch state.

Then try weakening one assumption. For choose, bind the existing Lua truth
operation to the entry test. Accept it only if the true path proves every
requirement of the constant body. The diagnostic is a call with an empty
string, which is true in Lua, followed by nil and false. All three must
return correctly and only the last two should leave the constant body.
For `return x + 1`, truth alone must fail the proof.

Track dependencies of committed decisions with the same undo discipline
as [note!](qc/mix/mix.qc). Include facts used to remove checks, select a
callee, choose a raw representation, describe a result or recover a frame
on exit. A discarded trial contributes nothing. If the accounting is
incomplete, keep the original guard. First measure redundant guards on
real workloads before paying for this precision.

### 2. Spend the version budget on distinctions that change work

[version](qc/lua/facts.qc) can copy rows and constants for a new key and
returns zero at the limit. Two receiver layouts can still answer every
question the function asks identically. For a read of `p.x`, try layouts
with the same x slot and different unused fields. Share a version only
when the access, missing-key behavior, metatable assumptions and caller
promises are valid for both.

Use existing fact readers to find candidate distinctions. Start with a
diagnostic that counts distinct keys yielding equal bodies and compatible
summaries. At the limit, join the pair that loses the least useful work,
weighted by call frequency. Reprove under the join before publishing.
A wider input can weaken the result. Wake dependent callers or retain
their original target. Never redirect an existing direct call to a body
with stronger preconditions. Keep the generic entry when no join pays.

### 3. Preserve memory facts through calls

[changed](qc/mix/mix.qc) can already distinguish pure calls and movement
from calls that forget all remembered memory. Start with a closed helper
whose only write is a fixed slot of one argument. Reuse the existing
store overlap test at a call after substituting the actual argument.
Keep the fact for a disjoint slot. An unknown alias, indirect write or
unmodeled effect takes the conservative path.

Test reading x twice across a write to y, across an alias writing x, and
across collection. Expect one load, two loads or forwarding, and a valid
relocated reference respectively. A stable field value does not imply a
stable machine address. Only after this pays should [startup](qc/lua/ahead.qc)
and [round reclamation](qc/lua/rounds.qc) consume the same summary. Both
also need their own proofs about external effects and escape.

### 4. Make QX earn the generated compiler

Build one native compiler from `M(mix, execute)` in a test image. Compare
its cost per function with direct binding under identical facts, opening
budgets and printer settings. Keep the user program, the observations and
the output destination dynamic. Alternate narrow and wide inputs to
catch retained assumptions. Measure the generated compiler's reachable
code and data, including generic helpers it still calls. Removing one
call to mix while retaining its full traversal may cost more than it saves.

Use the same experiment for a facts-only walk if profiling shows
[searched](qc/lua/facts.qc) dominates compilation. QX can bind the absence
of an output destination. Check committed facts and reader wakeups against
the existing walk. Keep one definition even if neither experiment wins.

## How a change earns its place

1. Construct the smallest positive case and one case that invalidates
   the proof. Compare results, residual work and the actual transition
   such as guard miss, direct call, allocation or collection.
2. Count opportunities before building machinery. Estimate the benefit as
   executions times work removed, less compilation, extra checks, exits
   and recompilations. Measure image bytes and peak RSS separately.
3. Run `sh tests/run.sh` for bootstrap, projection, language and AWFY
   regressions. For speed claims use matched baseline and candidate
   builds, alternate order, verify outputs and report per-program medians
   for startup and full work using the [benchmark protocol](README.md#benchmark).
   Keep individual jobs under 60 seconds. A smaller residual is evidence
   about generated work, not a throughput measurement.
4. Delete the older rule once its replacement wins. Keep machine prices
   in [on](qc/on), language semantics in the language, and the general
   proof in mix. A new permanent analysis pass needs a better reason than
   a fact the current walk already computed.

## Work backward from a verified result

1. **Which observations must survive?** Include exception order, identity,
   mutation through aliases, external calls and fallback to the interpreter.
   Give a consumer a fact only if a change to it can change one of those
   observations. Test the nearest case where the fact stops holding.
2. **What can fit?** Divide the runtime and memory targets by the number
   of executions and live objects implied by the program. If the payload
   alone exceeds the target, tuning the collector cannot close the gap.
3. **Where is the first avoidable cost?** Count visits separately from
   rows, bytes cleared separately from bytes scanned, and logical readers
   separately from their storage. Stop at the first failed inequality.
   A smaller representation can expose a new time limit.

For example, the V8 v7 Splay setup builds 8,000 payload trees of depth
five. Each has 32 leaves with ten small integers. Eight bytes per element
alone cost 20,480,000 bytes. A local Bun 1.4.4 sample used 70,624 KiB.
One quarter of that would allow 18,079,744 bytes for the **entire**
process. Recheck this estimate against the required Bun version.

Start at the read of a field. If the whole program proves a field
unobservable, discard the store but keep any effects of computing its
value. Only a further proof of purity and termination can remove the
producer. For observable arrays, keep identity separate from storage.
An unchanged constant payload could be shared until a write. A test
must mutate one of two equal arrays through an alias and verify that
only that array changes. The same proof could tell the collector which
payloads contain no references. These are proposed experiments.

## Evaluate a candidate against a program

The same [definition](bench/goals.py) prices a saved nanosecond, byte,
row, instruction or fact visit. The command fixes the workload, mode,
metric and reference. QX can fold the remaining function when the
saving is known. A result of zero means that particular inequality
holds. Keep different units separate. A faster implementation still
needs the same verified outputs.

After building with `sh tests/run.sh`, run individual probes.

```sh
python3 bench/awfy/board.py --gaps target/lua-goals.qc --strict bounce
python3 bench/v8v7.py --gaps target/js-goals.qc --reference default node --reference default bun target/v8 richards
python3 bench/budgets.py --gaps target/build-goals.qc --costs target/qx.trace target/bounce-aot.trace
python3 bench/budgets.py --gaps target/body-goals.qc bounce <target/bounce.bodies
```

For example, include the generated Lua definitions alongside
`core/write.qc`. A proposal saving 4,096 bytes of peak memory at
the cost of 300 ns of startup has two independent obligations.

```lisp
(def (fits-bounce)
  (and (= (bounce-default-rss-bytes 4096) 0)
       (= (bounce-default-start-ns -300) 0)))
```

A name with `ref1`, `ref2` and so on uses the corresponding reference
in command order. The shorter name uses the tightest measured limit
for that metric. Time uses medians and RSS uses the maximum across
fresh processes. JS startup runs the definitions without the benchmark
driver. AOT uses one executable for both runs. The driver reads the
invocation count from `scriptArgs[1]`. A native JS reference supplied
with `--reference aot` accepts
0 or 1 as the invocation count and must print the verified output
for 1. Use `{name}` in its path to select the program. AOT builds
are outside the timed interval.

Use `--measure-aot` for standalone measurements without a reference.
This produces no performance verdict. With no measurement flags JS
runs the usual three-mode compatibility check. Add `--budgets` to
include reviewed projection and phase limits. A miss returns a
nonzero status and still writes the measured definitions. A failed
verification, a timeout or an absent baseline supplies no numerical
proof of success. Re-run after implementing a candidate to replace
the assumed saving with a measurement.

For missed peaks, `--gaps` also emits a definition for each oversized
event. Its number starts at one within that phase and trace. For
missed totals, the comment preceding a `-replacement` definition
names the largest contributors that together can cover the excess.
Pass their proposed combined size in the metric's units. For example,
`(richards-js-aot-open-total-rows-replacement 2680)` returned 1 when
the largest body's allowance was 2,679 rows. All other bodies are held
fixed. Regenerate after a change to include effects on other bodies.

### From a gap to a bound on a primitive

Every measured gap also gives a QC function with the suffix `-unit`.
Pass the measured amount removed, the fixed replacement cost and the
number of equal-cost units in the replacement. It returns the largest
whole cost per unit that fits, or -1 if even free units cannot fit
or the inputs are invalid. For a 5 ns shortfall, replacing 12 ns
with 1 ns of setup and three operations allows 2 ns per operation.
For RSS, use bytes present together at the peak. Cumulative allocation
does not establish how much of the peak can disappear.

Use repeated `--candidate PATH` arguments with `--gaps` on either runner
to measure alternative Quench binaries in the same trials. Supply
`--cpp-dir` for Lua AOT and include `--static-cpp-dir` to constrain file
size. Run JS compiler budgets separately. Index 0 is the original
build. The alternatives follow in command order.

`(lua-solution)` selects the first build satisfying all requested
measurements together. `(lua-progress)` selects the first that reduces
at least one shortfall without increasing any. Each returns -1 when
there is no match. JS uses the prefix `js-`. Ask a particular bound
how much remains with e.g. `(storage-aot-rss-bytes-left 1)`. The
runners' exit status still checks the original build. These choices
describe measured samples. Repeat the comparison before adopting
a change, especially when timings are close.

### Choose among compiler policies

Verify program outputs first. Keep the original traces in one
directory and use the same filenames for each candidate. For example,

```sh
python3 bench/budgets.py --gaps target/choice.qc --candidate target \
  --costs target/control/{splay,deltablue}-js-aot.trace
```

The original budget gate still fails on a miss. Include the generated
file alongside `core/write.qc` and ask QX for `(compiler-progress)`
or `(compiler-solution)`. Compare reviewed phase metrics across builds.
Event numbers identify work within a trace and can move when an
optimization removes a call. An unreadable trace or a missing phase
invalidates the selection. Use separate runtime measurements to check
the price paid by the resulting programs.

### What fits if the benchmark body disappears?

The runtime runners retain the original build's zero-invocation peak
RSS and median startup time. The generated `-init-rss-bytes` and
`-init-run-ns` definitions apply the full workload limits to that
control. For example, `(splay-js-default-init-rss-bytes-unit 0 0 2560000)`
asks how many additional bytes each element can occupy if startup
stays unchanged and no other work needs memory. A negative result
means the control alone exceeds the target. Scores and build choices
still use the full workloads.

### Hard budgets

[Image policy](qc/qx/blocks.qc) defines the ceilings shared by QX
and Quench. A breach terminates compilation even without `--costs`.
No optional retry can suppress it. The finer per-program limits in
[the budget gate](bench/budgets.py) still apply independently.

| Scope | Hard maximum |
| --- | ---: |
| One mix walk including retries | 8,388,608 visits |
| Whole-program fact searches combined | 134,217,728 visits |
| One ordinary printer dispatch, including fused rows | 1,024 emitted bytes |
| One printed or reached block, including aligned data | 524,288 bytes |
| Relocations per block | 8,192 |

The visit limits reuse the existing large-walk and search allowances.
The printer ceilings are initial engineering choices. The measured
macOS arm64 corpus included blocks around 197 KB and relocation
counts above 3,000. These bounds can reject a legitimate outlier.
Use the reported identifier, spend and ceiling to reduce the case
and test its cause. For a printer row, the identifier is local to
the body. Structural branches are charged through the block.

### Give the specializer an instruction allowance

On Linux x86-64 with Valgrind, run the operation gate or select a
single operation and its loop control.

```sh
python3 bench/operations.py target/quench --mode no-jit --operation 'int +' \
  --gaps target/operations.qc --strict
```

A measured miss still writes definitions. The ordinary gate fails
regressions and excessive total spend in either launch. Strict mode
also fails any unmet target. The Linux x86-64 test gate writes the QC
file automatically. Use `--report` only for calibration.

`(op-no-jit-int-+-repeat-instructions-unit 268000 0 16000)` asks what
each replacement addition may cost. The short and long launch goals
check the entire process, including fixed work. Measure again after
changing a component since its surrounding loop may also change.
