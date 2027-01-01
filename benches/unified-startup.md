# Unified front-end startup probe

The shared binary already builds both token-class tables in one QX-initialized
2,048-byte room. This trial also builds the Lua and JavaScript library snapshots
and their step tables at QX time. At startup, `select-source` chooses a snapshot
from the source suffix, and `resumed` restores the language and active step
base. The source classifier remains shared with QX and recognizes `.js`, `.mjs`
and `.cjs`.

## Linux x86-64 results

Both builds used an independent self-bootstrap from the same source revision,
`a0f4f3f939`, with the seed producing `qx.0`, then `qx.0` producing the QX used
to build Quench. The candidate adds the precomputed snapshots and step tables.
No budgets changed.

| Measure | Baseline | Precomputed candidate |
| --- | ---: | ---: |
| Quench image | 3,489,792 B | 3,149,824 B |
| `--no-jit` JavaScript `console.log(1)` Callgrind Ir | 181,235 | 7,537 |
| `--no-jit` Lua `print("lua")` Callgrind Ir | 4,785 | 4,792 |
| Existing x86-64 image limit | 2,424,832 B | 2,424,832 B |

The candidate removes 339,968 image bytes and 173,698 Ir from the tiny JavaScript
startup. Lua adds 7 Ir. The candidate remains 724,992 bytes above the existing
image limit; the baseline was 1,064,960 bytes above it.

The candidate passes the core proof cases, Python suite, guards, Jones projection
checks, source dispatch in all three modes, and Lua/JavaScript no-JIT and AOT
smoke runs. The full suite reports the same existing row-visit budget misses as
the baseline for Bounce, Storage, JSON, DeltaBlue and Mandelbrot. The trial keeps
the QX-precomputed snapshots and step tables because it improves JavaScript
startup and image size without a new budget failure. The remaining image excess
still needs a separate size reduction.
