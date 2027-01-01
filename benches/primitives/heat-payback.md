# Shared pending JIT price

The JIT heat accounting has two units: `price-of` and the score are rounds, while `unspent` is mix visits. `pending-price` now computes the changed-function price once and is shared by `pays-now?` and `uncounted?`; the admission check converts the full price to visits with `WALKED-PER-ROUND`. This is a factorization of the existing unit-correct rule, not a new threshold.

## Measurements

On the exact 9d07 baseline binary (SHA-256 `51f1ebd4724ec61793ba6a659732441872ffdcab3b050fe9e58550787e5a758b`), the 15-run CPU4 DeltaBlue default check measured 2.668 ms and 1,146,880 B peak RSS. The factored helper candidate measured 2.725 ms and 1,007,616 B. A separate 15-run trial showed a 7 ms outlier, so the small runtime difference is not treated as a stable win; RSS was lower in the reported paired run.

The candidate completed output checks for all eight JS workloads in all modes and all fourteen Lua workloads in default mode. The 3-run JS comparison was noisy (including a large DeltaBlue outlier); it does not support a speed claim. The Lua default board had 32/42 individual start, runtime, and RSS gates pass for the candidate versus 34/42 for the exact baseline run; both had 6/14 full-workload passes. Near-threshold timing variation prevents attributing that 2-gate difference to factoring. The helper is kept to define the pending price calculation in one place and make its units explicit, not as a measured performance improvement.

Raw diagnostic logs are in `/tmp/board-9d07/diagnostics/heat-pending-price-*` and are not part of this commit.
