# Richards

The scheduler of an operating system with six tasks that send each other packets.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Method of an object chosen by its class | `TaskControlBlock.run`, the four `Task.run` | `virtual-calls` |
| Linked list: put at the end, take off the front | `Packet.addTo`, `Scheduler.schedule` | `chain` |
| State bits set, cleared and asked | `markAsHeld`, `isHeldOrSuspended` | no primitive yet |

## Numbers

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.25x, aot 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | QuickJS, Node and Bun without JIT | 2.1 / 5.2 | 2.53 + | 0.32 + | 708 / 3188 | 0.22 + |
| default | Node, Bun | 2.5 / 7.0 | 2.79 + | 0.17 + | 860 / 19344 | 0.04 + |
| aot | C++ -O3, Bun compiled ahead | 1.4 / 2.4 | 1.77 - | 0.17 + | 500 / 3636 | 0.14 + |

| Primitive, ns per step | C | aot | default | no-jit | Bun | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| default | A function was compiled before its rounds had paid for it: 6.4 ms, 2.6 now | closed: `ROUNDS-PER-VISIT` in heat.qc |
| no-jit | A local was copied before each use in an operation | closed: `uncopied` in parse.qc |
| aot | 1.4 ms with 20 runs; the class of a task is asked at each call where C++ jumps through one table | open |
