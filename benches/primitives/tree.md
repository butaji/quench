# Tree lookup

## Workload

`tree.js` builds a 31 node tree, then runs 64 lookups per batch. One step is one lookup, including the amortized tree build. The hot JS path uses two constant remainders, `% 31` and `% 41`, to select child links and lookup positions.

## Compiler evidence

At baseline `04aa1b2270`, the loop index is nonnegative but has no useful finite upper bound. The existing constant reciprocal path handles signed values bounded to ±2^61. It emitted 31 and 64 `idiv` operations per batch for the two remainders.

The candidate keeps that bounded path and adds reciprocal strength reduction for nonnegative values through `INT64_MAX`. It extends the existing quotient/remainder generation by one iteration to form `M = ceil(2^(63+n)/v)`, where `n = ceil(log2(v))`. It computes `(mulh_signed(a, M) + a) >> (n - 1)`. Since `a <= INT64_MAX`, the multiplier rounding error is less than `1/2^n`, which is at most `1/v`, so the quotient remains exact. Powers of two stay on the mask path. Seven compiled proof cases cover wide inputs, a high divisor, signed input, power of two, and values immediately around a multiple.

The candidate removed those `idiv` operations from the JS AOT workload. Instruction counts per lookup were unchanged for C and no-JIT. Fifteen alternating paired runs at 10k and 30k rounds gave median ns/lookup ratios (candidate/base) of 1.018 for C, 0.969 for AOT, 0.986 for default JS, and 0.975 for no-JIT. The C control and no-JIT instruction counts were unchanged. These timing movements are not evidence that this transformation caused a speedup in those modes.

## Full workload check

With the candidate, Splay and Earley-Boyer outputs matched Node. Across 15 fresh-process pairs, AOT medians changed from 25.56 to 25.09 ms for Splay and 23.14 to 23.37 ms for Earley-Boyer. No-JIT changed from 49.64 to 49.21 ms and 27.24 to 27.32 ms. Default changed from 50.74 to 50.48 ms and 40.84 to 40.50 ms.

Core image sizes stayed within budget. `qx` was 585,728 bytes, Lua was 2,027,520 bytes, and JS was 2,068,480 bytes. The full Earley-Boyer AOT image exceeds the generic 409.6 KB binary check threshold in both baseline and candidate; the candidate image is 128 bytes larger.

## b135 follow-up

On `b135a9bb5b`, I tested a generic `%` rewrite for nonnegative operands when
`hi(a) < 2*v`. That condition lets a remainder use one conditional subtraction
instead of a reciprocal quotient. The tree's lookup values do not carry that
finite upper bound, so the rule did not match. The generated AOT code already
used reciprocal multiplies for `% 31` and `% 41`; it contained no integer
divide instruction. C and AOT stayed at 61.31 and 256.60 Callgrind
instructions per lookup. Default changed from 438.58 to 438.35 and no-JIT
stayed at 1,434.16. The small default movement is within noise, and the rule
was rejected.
