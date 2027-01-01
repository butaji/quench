# Shared from-before number unboxing trial (rejected)

Commit `980d02b147` stored numeric fields for shared from-before tables in K-SLOTS and changed the table layout/scanner. On Linux x86-64, `benches/work.py depth-walk.lua` measured 9,483,081 instructions against the recorded 9,048,524. The existing 1.02x ceiling is 9,229,474.48, so this is over by 253,606 instructions. Restoring only `qc/lua/facts.qc`, `qc/lua/objects.qc`, and `qc/lua/ops.qc` to their pre-trial versions removes the regression; no work guard changed.
