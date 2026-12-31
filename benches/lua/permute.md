# Permute

## Workload

The source is [`bench/are-we-fast-yet/benchmarks/Lua/permute.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/permute.lua) at AWFY revision `715573ac44d5`.
`permute:benchmark` resets a six-slot array and invokes `permute(6)`. That recursive function increments a counter, descends once with `n - 1`, then repeatedly swaps the last slot with each index, recurses, and swaps back. `swap` reads and writes the two array entries. The benchmark's outer count is 1,000, so the measured body repeats the 8,660-call permutation tree 1,000 times.

## Native shape and related kernels

A direct native shape uses `int v[6]`, a recursive function with a small integer depth, and two indexed swaps per loop iteration. The depth and index bounds are tiny and known. LLVM can inline or specialize recursive levels, but must retain traversal and swap-back order. There is no direct primitive twin in `bench/primitives`.

## QC and Linux evidence

At `845d5c54cb`, AOT's largest function had 128 source rows, 15,306 peak row visits, 1,705 residual rows and 7,540 instrumented instruction bytes. The AOT trace recorded 66 fact walks and 40 open events. AOT printed 34,287 text bytes, compared with 10,190 bytes of default JIT text. The AOT image was 77,360 bytes.

In the baseline output directory, `./quench --no-jit awfy/permute.lua 1 1` and `./aot/permute 1 1` both printed `Permute ok 1`.

Next, show recursive `permute(n - 1)` contexts specialize for depths 5 through 0 and that each swap keeps both array indices in 1 through 6. Compare the resulting recursive call and indexed-store rows with the unspecialized seed.
