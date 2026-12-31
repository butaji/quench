# Sieve

## Workload

The source is [`bench/are-we-fast-yet/benchmarks/Lua/sieve.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/sieve.lua) at AWFY revision `715573ac44d5`.
`sieve:benchmark` allocates 5,000 true flags and calls `sieve`. The function visits each candidate from 2 through the limit, counts a live candidate, then clears its multiples starting at twice that candidate. The AWFY outer count is 3,000. The hot operations are array reads/writes and the strided inner loop.

## Native shape and related kernels

A direct C/LLVM shape is a byte or boolean array indexed by candidate, initialized over the active prefix, then marked by `for (k = 2*i; k <= n; k += i)`. Stack allocation can avoid per-iteration allocator overhead but retains the same flag traffic. [`bench/primitives/sieve.c`](../../bench/primitives/sieve.c) is the closest matching kernel; its varying bound is deliberate for the kernel microbenchmark, while AWFY uses a fixed bound.

## QC and Linux evidence

At `845d5c54cb`, the AOT trace recorded 14 fact walks and 20 open events. Peak row visits were 40,620. The largest function had 35 source rows, 785 residual rows and 3,610 instrumented instruction bytes. AOT printed 10,146 text bytes versus 3,503 bytes of default JIT text. The AOT image was 46,512 bytes.

In the baseline output directory, `./quench --no-jit awfy/sieve.lua 1 1` and `./aot/sieve 1 1` both printed `Sieve ok 1`.

Next, check the live-flag branch and strided stores at the normal 5,000 limit and the existing 4,097 remainder case. The compiled loop must preserve the final partial stride and return 669 and 564 primes respectively.
