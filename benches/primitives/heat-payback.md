# Shared pending JIT price

The JIT heat accounting has two units: `price-of` and the score are rounds, while `unspent` is mix visits. `pending-price` now computes the changed-function price once and is shared by `pays-now?` and `uncounted?`; the admission check converts the full price to visits with `WALKED-PER-ROUND`. This is a factorization of the existing unit-correct rule, not a new threshold.

## Measurements

On the exact 9d07 baseline binary (SHA-256 `51f1ebd4724ec61793ba6a659732441872ffdcab3b050fe9e58550787e5a758b`), the 15-run CPU4 DeltaBlue default check measured 2.668 ms and 1,146,880 B peak RSS. The factored helper candidate measured 2.725 ms and 1,007,616 B. A separate 15-run trial showed a 7 ms outlier, so the small runtime difference is not treated as a stable win; RSS was lower in the reported paired run.

The candidate completed output checks for all eight JS workloads in all modes and all fourteen Lua workloads in default mode. The 3-run JS comparison was noisy (including a large DeltaBlue outlier); it does not support a speed claim. The Lua default board had 32/42 individual start, runtime, and RSS gates pass for the candidate versus 34/42 for the exact baseline run; both had 6/14 full-workload passes. Near-threshold timing variation prevents attributing that 2-gate difference to factoring. The helper is kept to define the pending price calculation in one place and make its units explicit, not as a measured performance improvement.

## Rejected hot-hit LOOPS-ONLY upgrade

The e49 change added a `steps-made` call from `hot-at` when `step-word & 1` and `pays-now?` hold. The low bit marks a fast first plan, not only `LOOPS-ONLY`; this added another planning pass beyond the existing `lua-enter` step path. With the same QX and `benches/kept.py` `measure()` API, Bounce default work was 79,458,779 instructions on e49, 79,452,947 on e49 plus the JS vector candidate, and 79,452,968 after separating the upgrade and compile checks. Separating the checks did not lower work. Restoring only the extra hot-hit upgrade to the 9bf heat rule measured 53,012,726 instructions, below the unchanged 54,474,859 kept ceiling. The e49 `lua-enter` step upgrade remains; only the duplicate hot-hit step pass was removed.
