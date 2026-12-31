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
| no-jit | Lua 5.5, LuaJIT without JIT | 1753.2 / 2478.6 | 1.41 - | 0.42 + | 1248 / 2504 | 0.50 + |
| default | LuaJIT | 201.2 / 1305.3 | 6.49 + | 0.48 + | 2084 / 3724 | 0.56 + |
| aot | C++ -O3 | 89.4 / 81.7 | 0.91 - | 0.19 + | 1248 / 3868 | 0.32 + |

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
