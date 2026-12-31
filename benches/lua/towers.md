# Towers

The towers of Hanoi with 13 disks on linked lists.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| A disk moved, with the call | `move_disks` | `pile-move` |
| A node to another stack | `push_disk`, `pop_disk_from` | `chain` |

## Numbers

<!-- numbers -->
Historical Linux sample. Its no-JIT comparison used Lua 5.4 and LuaJIT without JIT. Refresh this table with Lua 5.5 using `bench/awfy/board.py` and `benches/fill.py` before treating it as current. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.4, LuaJIT without JIT | 208.7 / 426.9 | 2.05 + | 0.27 + | 1248 / 2724 | 0.46 + |
| default | LuaJIT | 34.4 / 72.4 | 2.10 + | 0.28 + | 1736 / 2808 | 0.62 + |
| aot | C++ -O3 | 8.1 / 14.3 | 1.78 - | 0.16 + | 1312 / 3980 | 0.33 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `pile-move` | 2.51 | 2.08 | 12.87 | 38.23 | 9.74 | 0.8 |
| `chain` | 8.16 | 9.50 | 17.57 | 48.28 | 44.03 | 1.2 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | A move is as fast as the C version, so what is missing to 2x of C++ lies in the calls: how many levels are opened into one | open, 1.8x |
| default | Three functions were compiled twice, because nil at a list's end was learnt only by leaving the code | closed, 38.8 to 34.2 ms |


## Source and QC evidence

The source is [`towers.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/towers.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb`, peak row visits were 13,281. The largest function had 106 source rows, 1,455 residual rows and 6,262 instrumented instruction bytes. The AOT trace recorded 128 fact walks and 31 open events. Printed AOT text totaled 18,257 bytes versus 7,490 bytes of default JIT text. The AOT image was 59,632 bytes.

In the baseline output directory, `./quench --no-jit awfy/towers.lua 1 100` and `./aot/towers 1 100` both printed `Towers ok 1`.

Next, specialize `move_disks` across disk counts 13 through 1, preserve the three pile identities and prove the disk-size guard stays valid after each pop/push. The emitted move counter should still reach 8,191.
