# From workloads to executable cost questions

The [array-write diagnostic](array-write.md) records a rejected shared-list check trial against a four-store operation and includes one C control with optional forced stores.

Run from the repository root after `sh tests/run.sh` on macOS arm64.

```sh
python3 bench/kernels.py --mc /opt/homebrew/opt/llvm/bin/llvm-mc
python3 bench/kernels.py sieve --max-multiple 1
```

The second command fails if any mode exceeds C's repeat instruction count.
Select one or more kernels by name. Omit `--mc` to skip disassembly.
Each run writes a standalone QC program in `target/kernels/solve.qc`.
Use a separate `--out` per experiment to retain results.

| Round | Workloads sharing the operation | Facts to establish |
| --- | --- | --- |
| affine, 64 multiply/add/store links | DeltaBlue in both languages | stable field offsets, bounded positive residues, private bindings |
| chain, one linked stack transfer | Towers, List and both Richards | node identity survives relinking, bounded stack index, no new node |
| carry, 64 multiply and carry steps | Crypto | unsigned 16-bit limbs, bounded carry and product |
| orbit, up to 50 escape steps | Mandelbrot | an early exit can observe the counter |
| [pairs](pairs.md), 120 squared distances | NBody, Bounce, RayTrace | disjoint triples, invariant outer point, triangular bounds |
| [scalar-impulse](scalar-impulse.md), 8 ring edges and 16 velocity writes | NBody | loop-carried velocity, aliased wraparound pair, fixed body fields |
| [ray-ball](ray-ball.md), sphere and plane hit distances | RayTrace | temporary vector lifetime, fixed field slots, direct intersection arithmetic |
| [ray-nearest](ray-nearest.md), scalar sphere and plane tests with closest-hit selection | RayTrace | mixed hit formulas, miss filtering, loop-carried minimum |
| search, one first-column choice | Queens, Permute | one more occupied column bounds recursive depth |
| [board-lookup](board-occupancy.md), one candidate square | Queens | rows and two diagonal occupancy lists |
| [board-restore](board-occupancy.md), one setter call | Queens | three independent occupancy fields are restored |
| [board-method-search](board-method-search.md), one candidate in recursive method calls | Queens | receiver, list identity and bounds across recursion |
| [inherited-call](inherited-call.md), one inherited method link call | DeltaBlue, Richards | stable base method lookup across two subclasses |
| [receiver-call](receiver-call.md), one call on a stable receiver | DeltaBlue, Richards, RayTrace | receiver identity and method body are known across repeated calls |
| erase, global literal deletion | RegExp, Lua gsub | no captures or callbacks, output length equals input minus matches |
| grid, 1,024 in-place stencil updates | Navier-Stokes | disjoint buffers, fixed stride, numeric cells, loop-carried left value |
| [grid-copy](grid-copy.md), two 128 x 128 fields copied with boundary updates | Navier-Stokes | fixed stride, typed cells, writes to both fields |
| advect, 16,384 backtraces and bilinear samples | Navier-Stokes | clamped coordinates, four fixed-stride corners, typed numeric values |
| project, 16,384 cells over 20 pressure sweeps | Navier-Stokes | bounded grid indices, numeric fields, nonaliasing buffers |
| prefix, repeated start and shifting search offset | Json, RegExp | each disagreement gives a new necessary byte, word reads must fit the candidate |
| [scan](scan.md), one delimiter search | Json, RegExp | one literal byte, known length, no substring allocation |
| [first-character](first-character.md), scan for a pattern's first byte | RegExp | fixed character, absent from 300-byte texts |
| [splice](splice.md), slice and prefix at word boundaries | Splay, Json, RegExp | unaligned source, final word within bounds, fresh result |
| sieve, fill and mark a varying interval | Sieve | growing list, then fixed bounds and boolean stores |
| [vector-append, vector-growth, vector-fields, vector-read](vector-probes.md) | CD, DeltaBlue, Havlak; JSON's `Vector:append` uses `vector-growth` | combined append, explicit growth/copy, first/last index movement, dense element reads |
| tree, 31 inserts and 64 searches | Splay, CD, Havlak, Storage, Earley-Boyer | common node layout, nullable children, common lifetime if no node escapes |

These are partial matches. Tree omits rotations and graph joins. Scan omits
pattern matching. Pairs stops before collision response or force updates.
Carry exercises only small integer arithmetic. These probes never replace
the complete benchmarks in the score.

## Reading the evidence

The [loop form unboxing note](loop-form-unboxing.md) records a measured
default-mode regression in a preheader optimization, its guarded correction,
and the empty-loop trade-off.

Clang builds each handwritten C loop at -O3 with FP contraction disabled.
Sieve uses scalar marking because LLVM's scatter expansion raised retired
instructions from about 77k to 140k per round. These are measured baselines,
with no claim of global optimality. Each guest must match C at zero, one,
the short and the long count. A checksum is a regression check, not a proof.

Alternate short and long launches. Subtract median instructions and divide
by the extra rounds. The intercept estimates startup including compilation
during execution. It excludes offline builds. RSS is the largest sample.
JIT thresholds can make this two-point estimate nonlinear. “Never” means
there is no positive repeat saving in the observed interval.

QX specializes the gap definitions to report the required reduction per
round, evaluate the requested ceiling and estimate JIT payback. The signed
gap, unit price, minimum reach and joint bounds are also available to other
QC queries. This is an offline experiment. Runtime decisions use program
facts and never look up these names or benchmark prices.

`--blocks` records instruction bytes after each type 5 event. Each .tsv
compares static mnemonic counts in Clang's translation unit with all newly
printed bodies, including cold paths and repeated versions. The trace is
before relocation. It excludes literal data and already closed runtime
bodies. Clang's listing excludes library bodies. Use the .s files to inspect
loops. Static differences cannot attribute dynamically retired instructions.

## Inspecting shared code

A guest trace omits functions that QX has already compiled. Get their
bodies from the build trace, using the same source revision and target.

```sh
target/qx --blocks target/lua.blocks quench/mac.qc target/lua-probe
python3 bench/kernels.py --blocks target/lua.blocks --mc /opt/homebrew/opt/llvm/bin/llvm-mc text-in byte-at-or-end
```

Event 10 records a final function number and the byte count of the QC
name immediately following it. The command writes the selected bodies
to target/lua.s and fails if any name has no independently printed body.
These shared bodies are counted separately from guest code.

## Search and allocation experiments

The prefix kernel rotates 96 starting positions. Clang searches for the
last literal byte with memchr and compares two overlapping words. QC
tries the last byte when the first repeats. Each failed comparison then
selects its first mismatching offset for the next search. The offset is
only a necessary condition. The complete candidate must still match.

The erase kernel varies the number of hits, including zero. C writes into
a bounded stack array. Lua and JS share a deletion rule when all matches
are single literal bytes and the replacement is empty. The result fits
exactly after counting survivors. Each output slot can be overwritten
until its byte is kept. Stopping on the output count protects the padding
when the input ends with deleted bytes. A comparison consumed only by
addition can become an ARM64 conditional increment when its operands
are still valid.
