# List

## Workload

The source is [`list.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/list.lua), AWFY revision `715573ac44d5`. `list:benchmark` builds lists of lengths 15, 10 and 6, then recursively compares list lengths and rotates tails until it returns a list. `Element:length` walks the result recursively. The standard harness repeats this fixed test 1,500 times. The work is allocation during construction, pointer chasing, recursive calls and list-length comparisons.

## Native shape and related kernels

A direct C/LLVM version can use node records with `next` pointers and preserve the same recursive control flow. A contiguous array would alter the pointer-chasing behavior. [`bench/primitives/chain.c`](../../bench/primitives/chain.c) is the closest probe for moving a live linked node, but it does not model the recursive `tail` algorithm or repeated length comparison. There is no complete List C probe in `bench/primitives`.

## QC and Linux evidence

At `845d5c54cb` on Linux x86-64, `target/aot/list` was **57,072 bytes**. The AOT trace recorded 145 fact walks and 30 open events, with 15,440 bytes of emitted AOT text. The main list access path is [`qc/lua/lists.qc`](../../qc/lua/lists.qc). Recursive calls and their register/stack behavior are handled by [`qc/print/x86.qc`](../../qc/print/x86.qc). Check the stable node layout and whether recursion reuses the same specialized body. Do not assume list lengths are compile-time facts merely because this input constructs fixed-size lists.

The verified short run `target/aot/list 1 1` printed `List ok 1`. Function-level generated code, timing, RSS and C++ comparison are pending.
