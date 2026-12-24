# Quench: rules for anyone who pushes

- Everything lands on v2-experimental through push.sh. No direct git push to that branch, merges included.
- Push to `v2-experimental` only with `bash push.sh` from your worktree, with everything committed. Never `git push` it by hand.
- push.sh merges the tip and runs the push check (`qx check all lua54 laws heap lua-heap wasm wast test262 --list tests/push-262.txt`) on the merged tree. It pushes only on `check: PASS`, and it queues behind other pushers. If the tip moves after the check passed, it joins the new commits, pushes once the joined tree builds and types (`qx show zero`), and then runs the check on the pushed tip. A join with conflicts stops.
- When push.sh ends with `PUSHED, but the check fails on it`, `v2-experimental` is broken: whoever pushed repairs it at once.
- A row that is red on the tip too is taken before it is repaired: `bash push.sh repairing ROW WHO`. A failed check says who is on each red row; a pushed tip that passes clears the list.
- Limits in `qc/qx/quench-limits.qc` only go down. A check that measured a lower count commits it with your push, and push.sh refuses a limit that rose. A join keeps the tip's limits, because the joined code may not reach a count that one side measured alone; the check on the joined tree lowers them. Never raise one, and never add a margin, a skip list or a flag: fix the cause.
- qx refuses untyped or impure QC on every command (file:line and cause). Fix the place; there is no switch.
- After a merge that touches `src/`, run `cargo build --release` before running qx.
- A cut-off push.sh (for example a 10-minute command limit) keeps its place in the queue: start it again on the same tree. Better still, run it in the background.
- Publish quench.run only with `target/node blog/post.mjs publish` (`target/node` is a link to `quench`). `docs/` holds no posts, so a copy of it to `v2-merged` by hand would take the blog down.
