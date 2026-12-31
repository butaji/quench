# Ray and ball intersections

## Workload

Each round builds a ray, normalizes its direction, then tests one sphere and one plane. `Sphere.intersect` and `Plane.intersect` each return the hit distance or zero. The probe sums both distances. The JS source keeps the `Vector` methods and temporary objects used by RayTrace.

## Linux evidence

On the current `3b78bb6005` baseline, `python3 benches/round.py --language js ray-ball` reports 473.93 AOT, 1,091.71 default, and 3,233.07 no-JIT Callgrind instructions per shape test. The C control is 45.12 instructions per test. These counts describe the focused probe, not full RayTrace.

Upstream `3c184ec856` added a fast path for writes to a table slot when no program fact asks for its shape. Against the immediately preceding `0e36d6ec6e` build, the focused no-JIT count fell from 3,264.07 to 3,233.07 instructions per step. AOT and default counts stayed at 473.93 and about 1,091.7. This is a small field-write improvement; it does not establish a full-workload timing win.

## Rejected field-load trial

In a private build, `field-slot` first asked `F-PLACE` for a proven positive slot index and used the existing `home-place` lookup otherwise. Ray-ball produced the exact same instruction counts as the baseline, so the fact did not specialize this workload. The full V8 v7 RayTrace fixture completed and matched Node in default and no-JIT modes. Its 7-run medians were 12.46 ms default and 10.03 ms no-JIT, within the control run's timing spread. The trial is rejected.

The full-workload comparison used Node v24.22.3 on Linux x86-64. The reproducible commands are:

```sh
python3 benches/round.py --language js ray-ball
python3 bench/v8v7.py --reference no-jit 'node --jitless' --reference default node --runs 7 /tmp/v8v7 raytrace
```

## Next experiment

Check whether the `Vector` returned by `Vector.subtract` in `sphereHit` remains allocated after QX's object escape analysis. Compare the generated `sphereHit` body with an equivalent scalar-local probe, then verify the complete RayTrace answer and timing. Avoid inferring an allocation win from the number of constructor calls alone.
