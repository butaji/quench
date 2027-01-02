The `control/` directory is the canonical 2f7d32f368 full board. Its normalized TSV is also copied to `benches/numbers/linux-gates.tsv` and is the input used to regenerate `benches/RICE.md`.

The `selector/` directory holds an unshipped selector-profile experiment. `selector/linux-gates.tsv` is its full primary comparison and `selector/primary/` contains its raw logs. `selector/abba/` contains the corrected, hash-checked four-workload retest. The failed first ABBA attempt is intentionally excluded. See `summary.md` and `selector/decision.md` for the decision and results.
