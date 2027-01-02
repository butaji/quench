# Linux x86-64 board at 2f7d32f368

The canonical board is the unmodified 2f7d32f368 release image in `control/`. The selector experiment is retained as diagnostic evidence only; it is not a shipping candidate.

The board covers 14 Lua and 8 JavaScript workloads. Each TSV has 198 metric rows: 195 measured, 3 unavailable, and 15 rows with partial or missing references. Across the 61 fully referenced workload/mode groups, 183 individual metrics are comparable. Control passes 18 complete groups; the selector trial passes 20 in the primary run. By mode, complete passes were control→selector: no-JIT 10→9, default 2→5, AOT 6→6. The selector trial’s apparent complete-workload gains were Lua default CD, Havlak and Storage; its complete-workload loss was Lua no-JIT Towers RSS. JavaScript complete-workload totals did not change.

The corrected ABBA retest does not support retaining the selector. Across two repeats, CD remained 2/2 complete passes for both images and Havlak remained 0/2 for both. Storage changed from 2/2 control passes to 0/2 selector passes, with selector startup missing by 100.9 microseconds and 0.5 microseconds in the two repeats. Towers no-JIT remained 1/2 for both; selector RSS was 884 KiB then 820 KiB, while control was 820 KiB in both runs. The primary-board differences therefore did not repeat reliably.

Keep the control TSV as the canonical `benches/numbers/linux-gates.tsv`. Preserve the selector TSV, raw logs and ABBA logs to document the rejected diagnostic, without using them to claim a release win.

## Strict raw mode order

`control/mode-order.tsv` records the candidate's raw startup nanoseconds, full-run nanoseconds, and peak RSS bytes for each workload. It evaluates the two transitions separately: AOT < default and default < no-JIT. A tie fails. `control/mode-order-summary.tsv` combines the three transition results with the existing external-reference gates; a workload only passes that combined row when both checks pass for all three metrics.

Across the 21 workloads with all three measured modes, AOT < default passed 21/21 for startup, 20/21 for runtime, and 20/21 for RSS. Earley-Boyer is the runtime and RSS failure. Crypto has no AOT candidate measurement, so those three AOT comparisons are missing; its default/no-JIT startup and runtime comparisons still run and pass, while RSS fails. Including Crypto, the AOT < default transition has 61 passes, 2 failures, and 3 missing metrics.

Default < no-JIT passed 7/21 startup comparisons, 15/21 runtime comparisons, and 0/21 RSS comparisons. Crypto adds two passing startup/runtime comparisons and one RSS failure, for 24 passes and 42 failures across 66 transition rows. The complete three-mode order passes 22 of 66 metric rows; 42 fail and 2 are missing. These are metric rows: 0 of 22 workloads pass all three strict mode-order metrics. No workload passes the combined external-plus-mode-order summary.

These are raw candidate measurements from the 2f7d control logs, collected in separate mode runs; the table is a historical diagnostic rather than an interleaved paired-trial promotion check. Existing logs predate per-input hashes, so their work signatures identify the pinned board protocol and work arguments, not a byte hash of loaded JavaScript. New board runs emit SHA-256 input metadata for the Lua file and JS full, startup, and AOT source files; malformed or conflicting hashes are rejected by the normalizer.
