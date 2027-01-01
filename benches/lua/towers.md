# Towers

The towers of Hanoi with 13 disks on linked lists.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| A disk moved, with the call | `move_disks` | `pile-move` |
| A node to another stack | `push_disk`, `pop_disk_from` | `chain` |

## Numbers

Current Linux gate cost ratios are in [the Lua section of RICE](../RICE.md#lua-per-workload-gate-cost-ratios). The table below is historical.

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5.1, LuaJIT without JIT | 283.4 / 580.5 | 2.05 + | 0.40 + | 1244 / 2348 | 0.53 + |
| default | Lua 5.5.1, LuaJIT | 45.5 / 94.7 | 2.08 + | 0.57 + | 1648 / 2332 | 0.71 + |
| aot | C++ -O3 | 10.1 / 16.7 | 1.65 - | 0.22 + | 1244 / 3848 | 0.32 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `pile-move` | 3.58 | 3.35 | 18.63 | 59.73 | 10.88 | 0.9 |
| `chain` | 12.20 | 13.39 | 24.30 | 69.00 | 64.01 | 1.1 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | `move_disks` has a version for each pair of piles. A function that calls itself also gets versions for its last rounds, where all calls are opened into one, but not if it had other versions already, or if what it ends with is a call. Both are allowed now, so 7 to 15 moves lie in one piece, and the count of moves stays in a register between them | closed: 10.0 to 7.5-8.0 ms, 2x of C++ is 8.4 |
| aot | By hand in C with the count of moves in memory 8.5 ms, kept in a register 5.6 | |
| default | Three functions were compiled twice, because nil at a list's end was learnt only by leaving the code | closed, 38.8 to 34.2 ms |
| `chain` probe | For known positive `v` and `0 <= a < 2v`, `a % v` became `d + ((d >>> 63) & v)`, where `d = a - v`. This cut the synthetic hot body from 1,328 to 1,175 bytes; GCC `-O3` uses reciprocal multiply for `%3`. The full-suite candidate passed but added 128 bytes across 14 AWFY AOT images (List +64, Richards and Towers unchanged). Paired 15-run Towers timings overlapped (8.108 ms control, 8.004 ms candidate). | rejected |


## Source and QC evidence

The source is [`towers.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/towers.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb`, peak row visits were 13,281. The largest function had 106 source rows, 1,455 residual rows and 6,262 instrumented instruction bytes. The AOT trace recorded 128 fact walks and 31 open events. Printed AOT text totaled 18,257 bytes versus 7,490 bytes of default JIT text. The AOT image was 59,632 bytes.

In the baseline output directory, `./quench --no-jit awfy/towers.lua 1 100` and `./aot/towers 1 100` both printed `Towers ok 1`.

Next, specialize `move_disks` across disk counts 13 through 1, preserve the three pile identities and prove the disk-size guard stays valid after each pop/push. The emitted move counter should still reach 8,191.
