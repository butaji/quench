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
