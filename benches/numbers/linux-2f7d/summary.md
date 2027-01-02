# Linux x86-64 board at 2f7d32f368

The canonical board is the unmodified 2f7d32f368 release image in `control/`. The selector experiment is retained as diagnostic evidence only; it is not a shipping candidate.

The board covers 14 Lua and 8 JavaScript workloads. Each TSV has 198 metric rows: 195 measured, 3 unavailable, and 15 rows with partial or missing references. Across the 61 fully referenced workload/mode groups, 183 individual metrics are comparable. Control passes 18 complete groups; the selector trial passes 20 in the primary run. By mode, complete passes were control→selector: no-JIT 10→9, default 2→5, AOT 6→6. The selector trial’s apparent complete-workload gains were Lua default CD, Havlak and Storage; its complete-workload loss was Lua no-JIT Towers RSS. JavaScript complete-workload totals did not change.

The corrected ABBA retest does not support retaining the selector. Across two repeats, CD remained 2/2 complete passes for both images and Havlak remained 0/2 for both. Storage changed from 2/2 control passes to 0/2 selector passes, with selector startup missing by 100.9 microseconds and 0.5 microseconds in the two repeats. Towers no-JIT remained 1/2 for both; selector RSS was 884 KiB then 820 KiB, while control was 820 KiB in both runs. The primary-board differences therefore did not repeat reliably.

Keep the control TSV as the canonical `benches/numbers/linux-gates.tsv`. Preserve the selector TSV, raw logs and ABBA logs to document the rejected diagnostic, without using them to claim a release win.
