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

Compared with the push-only inline `field-set`, the shared two-argument helper costs about one extra Callgrind instruction per append (295.37 versus 294.39 AOT) and gives up about 0.3% in the probe. It is simpler and updates the same named field in all supported array-length paths. The Quench image remains 3,162,112 bytes; the probe AOT image is 75,552 bytes versus 75,808 baseline. A timing run measured 10.65/16.13/18.06 ns per element AOT/default/no-JIT; these wall times vary between runs, so the instruction slopes are the comparison used here. The JS number row was added to `linux-x86_64.tsv`; the generated RICE page is left for integration to refresh.
