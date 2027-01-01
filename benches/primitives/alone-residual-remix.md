# Residual re-mix after scalarization (rejected)

Commit `1444eeabbd` re-mixed a residual function after `alone` scalar replacement freed an object. On the full work gate, `list-shorter.lua` measured 8,417,561 instructions against the recorded 6,413,340. The existing 1.02x ceiling is 6,541,606.8, so this exceeded it by 1,875,954 instructions (1.31x). The `tests/run.sh` work guard failed at this workload. Restoring only the post-`alone` residual re-mix change to its `95a9ffefee` version removes the regression; no work guard changed.
