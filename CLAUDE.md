# Quench: rules for anyone who pushes

- Everything lands on v2-experimental through push.sh. No direct git push to that branch, merges included.
- Push to `v2-experimental` only with `bash push.sh` from your worktree, with everything committed. Never `git push` it by hand.
- push.sh merges the tip and runs the push check (`qx check all lua54 laws heap lua-heap wasm wast test262 --list tests/push-262.txt`) on the merged tree. It pushes only on `check: PASS`, and it queues behind other pushers. If the tip moves after the check passed, it joins the new commits, pushes once the joined tree builds and types (`qx show zero`), and then runs the check on the pushed tip. A join with conflicts stops.
- When push.sh ends with `PUSHED, but the check fails on it`, `v2-experimental` is broken: whoever pushed repairs it at once.
- A speed or size row that is red on the branch is listed with the lowest value measured since it turned red and the push that turned it red. It does not stop a push that measures at or below that value; a push that is worse, a row that is not listed and every other failure stop it. The limit stays, and the row is red until it is back under it.
- A row that is red on the bare tip but not listed came past push.sh: `bash push.sh measure-tip hot-units facts` measures those parts of the check on the bare tip and lists them.
- The purity rows of `pure-laws` (`open-lua`, `open-js`, `open-qc`, `open-tagged`, `open-linked`) expect zero open steps and stay failed until they reach it. They do not stop a push while no count rises above the count in push.sh (`OPEN`) or above the lowest one of a pushed tip. These counts only go down; every other law of `pure-laws` stops a push.
- Take a red row before you repair it: `bash push.sh repairing ROW WHO`. Every push prints the red rows and who is on them; a pushed tip that passes a row unlists it.
- Limits in `qc/qx/quench-limits.qc` only go down. A check that measured a lower count commits it with your push, and push.sh refuses a limit that rose. A join keeps the tip's limits, because the joined code may not reach a count that one side measured alone; the check on the joined tree lowers them. Never raise one, and never add a margin, a skip list or a flag: fix the cause.
- qx refuses untyped or impure QC on every command (file:line and cause). Fix the place; there is no switch.
- After a merge that touches `src/`, run `cargo build --release` before running qx.
- A cut-off push.sh (for example a 10-minute command limit) keeps its place in the queue: start it again on the same tree. Better still, run it in the background.
- `bash push.sh help` in a container that has cores to spare runs slow rows of other pushes: only the rows named in push.sh, on the offered commit, which it fetches and builds itself. It gives its rows back when its own container measures, and ends when its process is stopped. A row whose helper fails or falls silent runs at home.
- Publish quench.run only with `target/node blog/post.mjs publish` (`target/node` is a link to `quench`). `docs/` holds no posts, so a copy of it to `v2-merged` by hand would take the blog down.
