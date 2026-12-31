# Ray and ball intersections

## Workload

Each round builds a ray, normalizes its direction, then tests one sphere and one plane. `Sphere.intersect` and `Plane.intersect` each return the hit distance or zero. The probe sums both distances. The JS source keeps the `Vector` methods and temporary objects used by RayTrace.

## Linux evidence

On the current `3b78bb6005` baseline, `python3 benches/round.py --language js ray-ball` reports 473.93 AOT, 1,091.71 default, and 3,233.07 no-JIT Callgrind instructions per shape test. The C control is 45.12 instructions per test. These counts describe the focused probe, not full RayTrace.

Upstream `3c184ec856` added a fast path for writes to a table slot when no program fact asks for its shape. Against the immediately preceding `0e36d6ec6e` build, the focused no-JIT count fell from 3,264.07 to 3,233.07 instructions per step. AOT and default counts stayed at 473.93 and about 1,091.7. This is a small field-write improvement; it does not establish a full-workload timing win.

## Rejected field-load trial

In a private build, `field-slot` first asked `F-PLACE` for a proven positive slot index and used the existing `home-place` lookup otherwise. Ray-ball produced the exact same instruction counts as the baseline, so the fact did not specialize this workload. On Node v26.15.1, the full V8 v7 RayTrace fixture matched in both modes. Its 7-run body medians were 12.32 ms default and 10.37 ms no-JIT, compared with 12.62 ms and 10.73 ms for control. Since Callgrind counts were identical and the timings varied across runs, the trial is rejected.

The full-workload comparison used Node v26.15.1 on Linux x86-64. The reproducible commands are:

```sh
python3 benches/round.py --language js ray-ball
PATH=/tmp/js-runtimes/node/bin:$PATH python3 bench/v8v7.py --reference no-jit 'node --jitless' --reference default node --runs 7 /tmp/v8v7 raytrace
```

## Temporary allocation diagnostic

A private probe replaced the fresh `Vector` in `Vector.subtract` with one reused scratch vector, while keeping the helper and `dot` call. Its answers matched the original at 0, 1, 7, and 100 rounds (`0`, `0`, `91`, `557`). Callgrind counts were 479.55 AOT, 1,058.94 default, and 3,159.82 no-JIT instructions per shape, compared with 473.93, 1,091.71, and 3,233.07 for the baseline. This suggests a small no-JIT/default cost around the fresh temporary, while AOT did not improve. The extra field stores in the scratch variant make this an allocation diagnostic rather than a clean allocation-only cost.

I also tried a private `mix.qc` escape-analysis rule that follows a read-only, non-`TOLD-OF` callee while checking whether a temporary can be scalar-replaced. It preserved the ray-ball and full RayTrace answers but produced exactly the baseline instruction counts. The rule is rejected. A scalar-local probe reduced counts to 447.75 AOT, 799.95 default, and 2,866.20 no-JIT, but it also removes helper calls and repeated field accesses, so it does not isolate allocation.

## Next experiment

Inspect the mixed rows around the `Vector.subtract` return and `dst.dot` receiver to determine whether the fresh object reaches `alone` as one allocation lifetime. Only then try a narrower interprocedural escape fact.
