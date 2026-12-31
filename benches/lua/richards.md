# Richards

An operating system's scheduler: tasks with queues of packets.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Method calls on objects of several classes | `Scheduler:schedule`, `TaskControlBlock:run_task` | `virtual-calls` |
| Packets from queue to queue | `RObject:append` | `chain` |

## Numbers

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5.1, LuaJIT without JIT | 1262.3 / 2478.6 | 1.96 - | 0.42 + | 1176 / 2464 | 0.48 + |
| default | LuaJIT | 201.2 / 1305.3 | 6.49 + | 0.48 + | 2084 / 3724 | 0.56 + |
| aot | C++ -O3 | 86.2 / 81.7 | 0.95 - | 0.19 + | 1240 / 3848 | 0.32 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `virtual-calls` | 1.93 | 3.17 | 15.57 | 38.19 | 8.48 | 1.6 |
| `chain` | 11.66 | 13.36 | 24.73 | 67.95 | 73.86 | 1.1 |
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
