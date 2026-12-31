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
target/quench-js aot /tmp/richards-repeat.js /tmp/richards-qx-repeat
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
