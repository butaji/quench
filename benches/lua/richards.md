# Richards

An operating system's scheduler: tasks with queues of packets.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Method calls on objects of several classes | `Scheduler:schedule`, `TaskControlBlock:run_task` | `virtual-calls` |
| Packets from queue to queue | `RObject:append` | `chain` |

## Numbers

Current Linux gate cost ratios are in [the Lua section of RICE](../RICE.md#lua-per-workload-gate-cost-ratios). The table below is historical.

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5.1, LuaJIT without JIT | 1109.0 / 2340.3 | 2.11 + | 0.50 + | 1248 / 2500 | 0.50 + |
| default | Lua 5.5.1, LuaJIT | 191.9 / 989.5 | 5.16 + | 0.56 + | 1936 / 2452 | 0.79 - |
| aot | C++ -O3 | 69.5 / 77.9 | 1.12 - | 0.20 + | 1248 / 3928 | 0.32 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `virtual-calls` | 1.89 | 2.93 | 14.66 | 34.42 | 8.99 | 1.6 |
| `chain` | 12.20 | 13.39 | 24.30 | 69.00 | 64.01 | 1.1 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | The function of a task is one of four, called through its value | open |
| default | Code made at run time lay on a page of its own each; it lies side by side now | closed, 157 to 146 ms |


## Source and QC evidence

The source is [`richards.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/richards.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb`, AOT reached 43,685 peak row visits. The largest function had 510 source rows, 3,646 residual rows and 22,160 instrumented instruction bytes. The AOT trace recorded 394 fact walks and 85 open events, with 43,931 total printed AOT text bytes. Default JIT printed 42,197 text bytes. The AOT image was 125,200 bytes.

In the baseline output directory, `./quench --no-jit awfy/richards.lua 1 1` and `./aot/richards 1 1` both printed `Richards ok 1`.

Next, establish the closed task-kind set at scheduler construction and verify whether `run_task` dispatch specializes to the six concrete task handlers. Trace queue-head and packet-link facts through `queue_packet` to identify remaining generic walks.
