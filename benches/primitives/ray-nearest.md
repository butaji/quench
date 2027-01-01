# Ray nearest hit

`ray-nearest.js` maps to the scalar arithmetic in `Engine.testIntersection`: for each forward ray it computes one plane and two sphere distances, rejects misses and negative distances, and keeps the closest hit. It uses scalar values rather than virtual shape calls. The ray origin and direction follow the scene camera, and the plane normal is normalized once as in the source. Across the deterministic 10,403-ray period, the plane wins 8,581 times, sphere one 1,619 times, and sphere two 203 times; sphere misses also exercise filtering.

On the pinned 8c Linux image, `python3 benches/round.py --code --language js ray-nearest` matched C in AOT, default, and no-JIT. Instructions per ray over three shape tests were C 116.54, AOT 1,254.59, default 2,710.30, and no-JIT 9,507.55. The C hot loop uses direct dot products and a minimum update. JS retains dynamic numeric comparisons and the guest loop.

The probe measures intersection arithmetic and closest-hit selection. It does not include hit-point, normal, color, shadow, or recursive reflection construction.
