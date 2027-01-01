# Boxed float form in `seen-what`

Upstream `20a527bd70` added a `proven-form-of` lookup for boxed floats in `seen-what`. The prior merged tree `d331e56ec6` passed the full suite. With that change, `digit-shifts.js` measured 6,484,021 instructions against the recorded 6,225,549. The 1.02x limit is 6,350,059.98, so the suite failed. I reverted only the lookup and its `seen-what` arm. No instruction budget changed. The restored tree passed `sh tests/run.sh`.
