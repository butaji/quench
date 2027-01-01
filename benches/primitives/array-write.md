# Array-write diagnostic

The `array write` case in [ops.lua](ops.lua) assigns `i` to `t[2]` four times per loop. I rechecked it on Linux x86-64 at `62eacf11b5`, which includes the current runtime table changes.

## Result

The trial split Lua's `lua-set-index` and `set-in` path to omit the JavaScript shared-list check. JavaScript kept the existing path. Output matched for `tests/lua.lua` and `tests/basic.js`.

| Mode | Baseline | Trial | Target limit | Regression limit | Result |
| --- | ---: | ---: | ---: | ---: | --- |
| Default | 9,000,000 instructions | 9,000,000 instructions | 5,200,000 | 7,600,000 | Over both limits |
| No-JIT | 524,000 instructions | 524,000 instructions | 397,600 | 572,000 | Over target, within regression limit |

The no-JIT runner suite remained green; the operation-specific no-JIT array-write budget is still over target as shown above. The trial executable grew from 3,473,408 to 3,502,080 bytes. The Callgrind instruction dump counted 9,686,688 instructions in the hottest generated block for each build. Its address moved by 32 KiB after the duplicate Lua setter was added, with no change in the count. I rejected the trial because the generated hot store path did not improve and the image grew by 28,672 bytes.

Reproduce the operation counts after building `target/quench` from the same source revision:

```sh
PATH=/tmp/vg-trixie/usr/bin:$PATH VALGRIND_LIB=/tmp/vg-trixie/usr/libexec/valgrind \
  python3 bench/operations.py target/quench --operation 'array write' --mode default
PATH=/tmp/vg-trixie/usr/bin:$PATH VALGRIND_LIB=/tmp/vg-trixie/usr/libexec/valgrind \
  python3 bench/operations.py target/quench --operation 'array write' --mode no-jit
```

## C controls

Both C builds use the same four writes per loop, initialized array, key, and return value as the Lua case. The `-DFORCE_STORES` build is a forced-store diagnostic only. The ordinary local array lets the compiler legally remove dead repeated writes. The single source of truth is [array-write.c](array-write.c).

Build the ordinary version with `gcc -O3 -fwrapv benches/primitives/array-write.c -o /tmp/array-write`. Build the diagnostic with the same command plus `-DFORCE_STORES -o /tmp/array-write-forced`. At 200,000 iterations, Callgrind counted 539,570 instructions total (400,036 in `main`) for ordinary C and 1,539,570 total (1,400,036 in `main`) for the forced-store diagnostic. The optimized ordinary C loop has no array stores in its emitted loop body.

Both C versions and Lua in default and no-JIT modes returned 2 for `n = -1` and `n = 0`, 1 for `n = 1`, and 200000 for `n = 200000`.

## Equal-value store trial

`make-store`'s `same-word?` proof applies to native stores within one compiled function. The benchmark's repeated assignments reach `at-set` through `set-in`. It is a hypothesis that the facts needed by `same-word?` do not cross those calls; emitted call sites still need inspection. I tried a shared list-store guard in `set-in` that skips a write only when the current slot already equals the new non-nil value, or when a raw store has equal old and new values. It leaves JS stores alone. The non-nil condition preserves Lua `__newindex` behavior for absent nil slots.

The countertest assigned the existing value, assigned nil to an existing key and then to the now-absent key, and used `rawset` to change 1 to 3. Baseline and trial matched in default and no-JIT modes. The missing nil assignment invoked `__newindex` exactly once, and the raw write retained 3.

| Mode | Baseline repeat instructions | Trial repeat instructions | Target limit | Regression limit | Outcome |
| --- | ---: | ---: | ---: | ---: | --- |
| Default | 9,000,000 | 10,600,000 | 5,200,000 | 7,600,000 | Rejected, +1,600,000 |
| No-JIT | 524,000 | 580,000 | 397,600 | 572,000 | Rejected, +56,000 |

The no-JIT trial is 8,000 instructions over its regression limit. The normal store needs one store; the candidate adds a list load, equality check and branch to every store. It increases the measured work in both modes, so the rule was rejected.

## Fresh unified runtime at `b135a9bb5b`

I bootstrapped `target/qx` from that checkout, then built `target/quench` from `qc/quench/linux.qc`. The exact operation counters pass the repeat-instruction regression ceilings: default 7,400,000 vs 7,600,000 and no-JIT 524,000 vs 572,000. Both still miss the tighter per-operation targets of 5,200,000 and 397,600 respectively. This is a regression-gate pass, not a target pass.

The direct runner commands were:

```sh
PATH=/tmp/vg-trixie/usr/bin:$PATH VALGRIND_LIB=/tmp/vg-trixie/usr/libexec/valgrind \
  python3 bench/operations.py target/quench --operation 'array write' --mode default
PATH=/tmp/vg-trixie/usr/bin:$PATH VALGRIND_LIB=/tmp/vg-trixie/usr/libexec/valgrind \
  python3 bench/operations.py target/quench --operation 'array write' --mode no-jit
```

On the matching `benches/round.py` probe, one store measured C 0.31, AOT 5.25, default 10.50, and no-JIT 39.75 Callgrind instructions. Its AOT machine code retains four same-address stores, each preceded by the list bound comparison and slow-path branch. Output matched across C, AOT, default and no-JIT for rounds 0, 1 and 200,000.
