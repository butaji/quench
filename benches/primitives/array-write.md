# Array-write diagnostic

The `array write` case in [ops.lua](ops.lua) assigns `i` to `t[2]` four times per loop. I rechecked it on Linux x86-64 at `62eacf11b5`, which includes the current runtime table changes.

## Result

The trial split Lua's `lua-set-index` and `set-in` path to omit the JavaScript shared-list check. JavaScript kept the existing path. Output matched for `tests/lua.lua` and `tests/basic.js`.

| Mode | Baseline | Trial | Regression limit |
| --- | ---: | ---: | ---: |
| Default | 9,000,000 instructions | 9,000,000 instructions | 7,600,000 |
| No-JIT | 524,000 instructions | 524,000 instructions | 397,600 |

The trial executable grew from 3,473,408 to 3,502,080 bytes. The Callgrind instruction dump counted 9,686,688 instructions in the hottest generated block for each build. Its address moved by 32 KiB after the duplicate Lua setter was added, with no change in the count. I rejected the trial because the generated hot store path did not improve and the image grew by 28,672 bytes.

Reproduce the operation counts after building `target/quench` from the same source revision:

```sh
PATH=/tmp/vg-trixie/usr/bin:$PATH VALGRIND_LIB=/tmp/vg-trixie/usr/libexec/valgrind \
  python3 bench/operations.py target/quench --operation 'array write' --mode default
PATH=/tmp/vg-trixie/usr/bin:$PATH VALGRIND_LIB=/tmp/vg-trixie/usr/libexec/valgrind \
  python3 bench/operations.py target/quench --operation 'array write' --mode no-jit
```

## C controls

Both controls use the same four writes per loop, initialized array, key, and return value as the Lua case. The volatile control is a forced-store diagnostic only. The ordinary local array lets the compiler remove dead repeated writes.

```c
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    int64_t t[4] = {1, 2, 3, 4};  /* use volatile here for the forced-store control */
    const int64_t k = 1;
    int64_t n = argc > 1 ? strtoll(argv[1], NULL, 10) : 200000;
    for (int64_t i = 1; i <= n; ++i) {
        t[k] = i;
        t[k] = i;
        t[k] = i;
        t[k] = i;
    }
    printf("%" PRId64 "\n", t[1]);
}
```

Build the ordinary version with `gcc -O3 -fwrapv`. The forced-store control uses `volatile int64_t t[4]`. At 200,000 iterations, Callgrind counted 539,570 instructions total (400,036 in `main`) for ordinary C and 1,539,570 total (1,400,036 in `main`) for the volatile control. The optimized ordinary C loop has no array stores in its emitted loop body.

Both C versions and Lua in default and no-JIT modes returned 2 for `n = -1` and `n = 0`, 1 for `n = 1`, and 200000 for `n = 200000`.
