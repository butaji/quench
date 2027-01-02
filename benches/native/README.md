# Analogues of the eight V8 v7 programs, by clang

`benches/native/build-all DIR` builds all eight into `DIR/NAME` with `clang -O3 -march=x86-64-v3 -ffp-contract=off` (`STATIC=1` for static ones). Each takes the number of rounds, as `bench/v8v7/NAME.js` does; 0 only starts. They are the rivals of aot, and the sources of the WASM modules. `crypto.c` encrypts and decrypts the same number and gets the same ciphertext (`crypto -1` prints it). RegExp is written by `make-regexp.py` from the JavaScript program: every pattern becomes a C function, every operation a line; `-DTRACE` prints each result, and all 247,410 of them are Node's.

# Native Richards reference

`richards.c` is a fixed-storage C adaptation of the V8 7.0.276.38 Richards
benchmark. It uses six task slots and eight packet slots and performs the same
COUNT=1000 schedule, packet routing and worker data updates as V8. Every run
checks the scheduler totals, queue count 2,322 and hold count 928. The driver
accepts 0 and 1 so the board can measure startup and work with the same image.

Build the dynamic binary with `benches/native/build-richards /tmp/richards`.
Use `STATIC=1 benches/native/build-richards /tmp/richards-static` for a static
libc binary. Verify with `/tmp/richards 0` (empty output) and
`/tmp/richards 1` (`Richards 1`). `-Wall -Wextra -Werror` passes.

On Linux x86-64 at Quench `dcafb077bd`, the reproducible one-shot comparison is:

```sh
benches/native/build-richards /tmp/richards-dynamic
STATIC=1 benches/native/build-richards /tmp/richards-static
python3 bench/v8v7.py \
  --reference aot /tmp/richards-dynamic \
  --reference aot /tmp/richards-static \
  --bun-aot /tmp/js-runtimes/bun/package/bin/bun --runs 15 /tmp/v8v7 richards
```

The 15 interleaved samples reported startup/run in milliseconds and peak RSS
in KiB. QX AOT measured 0.130/0.171/384. Dynamic C measured 0.463/0.512/512.
Static C measured 0.363/0.380/620. Bun AOT measured 1.833/1.651/15,508.
The QX AOT image was 128,816 bytes. Bun reported a 70.9 MB compile image.
All four passed output verification. QX matched the dynamic C RSS gate exactly
at 384 KiB, and stayed under the static C and Bun derived RSS limits. Static C
was faster than dynamic C for startup and execution while using more measured
RSS. These are local Linux measurements, not portable speed claims.

The board command uses the V8 suite driver and measures one scheduler run. To
separate body time from process startup, generate a driver that runs the full
V8 `runRichards` schedule 100 times and use the same binary's count-zero launch
as startup:

```sh
benches/native/make-v8-richards-repeat /tmp/v8v7 /tmp/richards-repeat.js
target/quench aot /tmp/richards-repeat.js /tmp/richards-qx-repeat
python3 benches/native/measure-richards-body.py \
  /tmp/richards-qx-repeat /tmp/richards-dynamic /tmp/richards-static \
  --count 100 --runs 15
```

The measured body per scheduler was 37.286 microseconds for QX AOT, 24.404 for
dynamic C and 24.254 for static C. Each process verified the exact 100-run
output and every C scheduler verified 2,322 queues and 928 holds. QX's one-shot
gate pass comes with lower startup; it does not mean the repeated scheduler
body is faster than native C.


## Navier-Stokes reference

`navier-stokes.cpp` is a fixed-storage C++ adaptation of the V8 7.0.276.38
fluid workload. It uses the same 128 x 128 field, 20 pressure iterations,
input points, boundary operations, and one `update` call as the V8 driver.
The driver checks the actual density field after the update by summing
`Math.round(density * 1,000,000)` over all 16,384 cells. Both Node and the
native reference print `320561467` followed by `NavierStokes 1`. Count zero
prints nothing. This preserves the display callback and the real workload
checksum instead of substituting a smaller grid or a partial kernel.

Build both native references and run the V8 workload with 15 fresh-process
samples per candidate/reference:

```sh
benches/native/build-navier-stokes /tmp/navier-stokes-dynamic
STATIC=1 benches/native/build-navier-stokes /tmp/navier-stokes-static
/tmp/navier-stokes-dynamic 0
/tmp/navier-stokes-dynamic 1
/tmp/navier-stokes-static 0
/tmp/navier-stokes-static 1
python3 bench/v8v7.py \
  --reference aot /tmp/navier-stokes-dynamic \
  --reference aot /tmp/navier-stokes-static \
  --bun-aot /tmp/js-runtimes/bun/package/bin/bun --runs 15 /tmp/v8v7 navier-stokes
```

On Linux x86-64 at `0e36d6ec6e`, after the JS fraction-or-nil and related
compiler updates, the QX AOT image was 606,944 bytes. Fifteen fresh processes
measured 0.128 ms startup, 4.887 ms per full update, and 3,016 KiB peak RSS.
Every QX run matched the Node checksum, both native C++ outputs, and Bun AOT.
The normalized rows in `numbers/linux-gates.tsv` are 0.383 startup, 1.695
runtime, and 2.167 RSS relative to the selected static C++ reference. Startup
passes; runtime and RSS still miss against native C++, while RSS passes against
Bun AOT. The exact 15-sample output is preserved in
[`numbers/aot-overrides/board-navier-stokes.log`](../numbers/aot-overrides/board-navier-stokes.log).
AOT compilation is offline and is not included in the startup or update time.

## RayTrace reference

`raytrace.cpp` is a C++17 adaptation of the V8 7.0.276.38 RayTrace algorithm
by Adam Burmister. It renders the original 20 x 20 pixel scene with its plane,
two spheres, two lights, shadows, reflections, diffuse lighting, and highlights.
Every pixel is computed. The native compiler barrier keeps off-diagonal color
results live even though the V8 workload only adds brightness on the diagonal.
The driver checks the original `checkNumber` value of 2,321 before printing
`RayTrace 1`; argument `0` prints nothing.

Build dynamic and static references, check both paths, and run the V8 v7
workload against Node, QX AOT, both native references, and Bun AOT:

```sh
benches/native/build-raytrace /tmp/raytrace-dynamic
STATIC=1 benches/native/build-raytrace /tmp/raytrace-static
/tmp/raytrace-dynamic 0
/tmp/raytrace-dynamic 1
/tmp/raytrace-static 0
/tmp/raytrace-static 1
PATH=/tmp/js-runtimes/node/bin:$PATH python3 bench/v8v7.py \
  --reference aot /tmp/raytrace-dynamic \
  --reference aot /tmp/raytrace-static \
  --bun-aot /tmp/js-runtimes/bun/package/bin/bun --runs 15 /tmp/v8v7 raytrace
```

On Linux x86-64, Node v26.15.1 verified the startup and full render outputs.
The 15-run board measured QX AOT at 0.096 ms startup, 1.602 ms run, and
532 KiB peak RSS, with a 469,904-byte image. The dynamic C++ reference measured
1.154 ms startup, 1.339 ms run, and 1,536 KiB RSS. Static C++ measured
0.346 ms, 0.497 ms, and 724 KiB. Bun AOT measured 2.358 ms, 3.052 ms, and
18,088 KiB. QX AOT passed startup and RSS against both native references and
Bun, while its run time missed the half-reference target for both native
builds and Bun. The exact board output for Quench `b499530514` is in
[`numbers/diagnostics/raytrace-b499530514.log`](../numbers/diagnostics/raytrace-b499530514.log).
Callgrind recorded 3,147,641 instructions with the per-pixel barrier and
3,144,176 in a temporary build without it. The barrier keeps each pixel color
observable; it added about 0.1% to this measured total.

## Splay reference

splay.cpp follows V8 7.0.276.38's seeded Splay workload. It runs the same
Jenkins 32-bit random stream, inserts 8,000 nodes, performs 80 insert/remove
modifications, and leaves 8,000 sorted, unique keys. Each node retains the
depth-5 payload tree: 63 payload objects with 32 leaf arrays containing
0..9 and the original “String for key <String(key)> in leaf node” text.
The shared js-number-string.hpp helper preserves ECMAScript's key text.

The default native build uses a monotonic arena. It keeps dummy splay nodes and
removed payloads until the process exits, matching the benchmark's GC-visible
allocation pattern. An opaque root input keeps payload stores observable while
the timed build performs the original size and sorted-key checks. Use
POOL=0 to compare standard heap allocation. VERIFY=1 builds a separate slow
verification binary that checks every payload array and string.

Build and verify the default pool references:

```sh
benches/native/build-splay /tmp/splay-dynamic
STATIC=1 benches/native/build-splay /tmp/splay-static
VERIFY=1 benches/native/build-splay /tmp/splay-verify
/tmp/splay-dynamic 0
/tmp/splay-dynamic 1
/tmp/splay-static 0
/tmp/splay-static 1
/tmp/splay-verify 1
PATH=/tmp/js-runtimes/node/bin:$PATH python3 bench/v8v7.py \
  --reference aot /tmp/splay-dynamic \
  --reference aot /tmp/splay-static \
  --bun-aot /tmp/js-runtimes/bun/package/bin/bun --runs 15 /tmp/v8v7 splay
```

The pinned f5d4fdc2d0 board passed all native and QX startup/full output
checks with Node v26.15.1. QX AOT measured 0.157 ms startup, 27.243 ms run,
and 46,876 KiB peak RSS. Static C++ measured 0.366 ms, 16.630 ms, and
35,996 KiB. The dynamic C++ reference measured 0.905 ms, 21.481 ms, and
36,736 KiB. Bun AOT measured 1.604 ms, 22.315 ms, and 47,804 KiB. QX passed
startup and missed the half-reference runtime target and three-quarter RSS
target against static C++. The exact 15-run output is in
[numbers/aot-overrides/board-splay.log](../numbers/aot-overrides/board-splay.log).

In 21 alternating single-run native launches, the pool median was 21.95 ms
versus 31.24 ms for standard heap allocation. The pool p90 was 31.56 ms and
the heap p90 was 62.79 ms; both samples had large host-load outliers. The
board uses the pool reference.

# Hand versions for Lua programs

`bounce-rounds.c` and `nbody-pairs.c` are the fastest forms found so far for the finished Bounce and NBody, with AVX2. They show what is still to gain; what they do is told in `benches/lua/bounce.md` and `benches/lua/nbody.md`. Build with `gcc -O3 -march=x86-64-v3 -ffp-contract=off -static FILE -lm`, run with `1 1500` and `1 250000`.

## Earley-Boyer reference

`earley-boyer.c` is a native C reference for the V8 Octane
`earley-boyer.js` driver. Its C implementation is adapted from the archived
Quench analogue at commit `a1e539ce1ae75256260f750b9779b80ea409e6fd`; the
file retains V8's BSD notice and is covered by the repository MIT license.
It reads the same 106 Boyer lemmas, test term, five alist entries, and Earley
grammar. Count `0` initializes the constant data and prints nothing; count `1`
runs both cases and prints `EarleyBoyer 2`. Each case verifies 132 Earley trees
and 95,024 Boyer rewrites before returning success.

Build and check both library variants:

```sh
benches/native/build-earley-boyer target/earley-boyer-dynamic
STATIC=1 benches/native/build-earley-boyer target/earley-boyer-static
for binary in target/earley-boyer-dynamic target/earley-boyer-static; do
  "$binary" 0
  "$binary" 1
done
```

`tests/test_native_earley.py` checks these exact outputs for both binaries.
For the V8 board, pass both paths as AOT references and retain Bun AOT:

```sh
python3 bench/v8v7.py \
  --reference aot target/earley-boyer-dynamic \
  --reference aot target/earley-boyer-static \
  --bun-aot /tmp/js-runtimes-9bf7/bun/bun-linux-x64/bun \
  --runs 3 /tmp/v8v7 earley-boyer
```

The f278 Quench image verified the Node output, both native binaries, and Bun
AOT. At three samples, Quench measured 0.164 ms startup, 8.387 ms run, 11,688
KiB peak RSS, and a 2,956,080-byte AOT image. It passed startup; runtime (8.387
ms vs a 3.209 ms half-reference bound) and RSS (11,688 KiB vs a 9,866 KiB
selected-reference bound) remain above their gates. The runner exits 1 because
those goals miss, although every output verification passed.
