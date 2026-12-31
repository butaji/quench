# Richards

## Workload

The source is [`bench/are-we-fast-yet/benchmarks/Lua/richards.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/richards.lua) at AWFY revision `715573ac44d5`.
The entry is `richards:benchmark` (line 507). It builds a scheduler with six tasks, packet queues and per-task state, then runs the scheduler. The hot path is `Scheduler:schedule` (line 487) and `TaskControlBlock:run_task` (line 254), with packet routing and task state changes in the scheduler's `queue_packet`, `release`, and task-specific closures. The benchmark repeats the scheduler 100 times. Most work is pointer-like table traversal, queue manipulation, indirect task dispatch and allocation of packets/records.

## Native shape and related kernels

A native implementation can store task records in a fixed array, use tagged task data, intrusive packet lists and a dispatch switch. LLVM may inline task handlers once identity and task kind are known, but queue length and scheduler state stay mutable and data-dependent. [`bench/primitives/chain.c`](../../bench/primitives/chain.c) gives a compact linked-node transfer analogue. It does not model Richards' six-task scheduling semantics.

## QC and Linux evidence

At `845d5c54cb`, AOT reached 43,685 peak row visits. The largest function had 510 source rows, 3,646 residual rows and 22,160 instrumented instruction bytes. The AOT trace recorded 394 fact walks and 85 open events, with 43,931 total printed AOT text bytes. Default JIT printed 42,197 text bytes. The AOT image was 125,200 bytes.

In the baseline output directory, `./quench --no-jit awfy/richards.lua 1 1` and `./aot/richards 1 1` both printed `Richards ok 1`.

Next, establish the closed task-kind set at scheduler construction and verify whether `run_task` dispatch specializes to the six concrete task handlers. Trace queue-head and packet-link facts through `queue_packet` to identify remaining generic walks.
