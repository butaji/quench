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
| no-jit | Lua 5.4, LuaJIT without JIT | 800.2 / 1694.2 | 2.12 + | 0.30 + | 1248 / 2700 | 0.46 + |
| default | LuaJIT | 145.8 / 733.4 | 5.03 + | 0.34 + | 2092 / 3744 | 0.56 + |
| aot | C++ -O3 | 51.2 / 56.0 | 1.09 - | 0.15 + | 1312 / 3992 | 0.33 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `virtual-calls` | 1.31 | 2.08 | 10.21 | 23.21 | 6.36 | 1.6 |
| `chain` | 8.16 | 9.50 | 17.57 | 48.28 | 44.03 | 1.2 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | The function of a task is one of four, called through its value | open |
| default | Code made at run time lay on a page of its own each; it lies side by side now | closed, 157 to 146 ms |
