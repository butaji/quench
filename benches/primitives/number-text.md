# Number to shortest text

## Workload

One step formats one of 8,192 deterministic Splay keys in `[0, 1)`. The JS probe reproduces the seeded V8 7 `Math.random` generator and calls `String(key)`, matching `GeneratePayloadTree`'s conversion in `splay.js`.

The C++ reference uses `std::to_chars` shortest round-trip formatting. It normalizes only ECMAScript's decimal interval `[1e-6, 1e21)`, exponent sign and zero padding, and `-0`. The rest of the shortest significand comes from `to_chars`.

## Correctness evidence

The C++ and Node 26.15.1 outputs matched line for line for 8,192 generated keys plus boundary values `±0`, `1e-7`, `1e-6`, `1e-5`, `1e20`, `1e21`, and `±` counterparts, a 17 digit value, and the largest exactly represented integer. QC no-JIT matched the same output. The checks included exponent syntax on both sides of ECMAScript's fixed/scientific thresholds.

Reproduce the comparison from the repository root with Node 26 or another Node release:

```sh
g++ -O3 -ffp-contract=off -fwrapv benches/primitives/number-text.cpp -o /tmp/number-text

diff <(/tmp/number-text strings) <(node -e 'globalThis.scriptArgs=[null,process.argv[1]];require("./benches/primitives/number-text.js")' strings)
diff <(/tmp/number-text strings) <(target/quench-js --no-jit benches/primitives/number-text.js strings)
```

## Linux timing

`python3 benches/run.py --language js number-text` reported 43.18 ns/key for the C++ reference, 300.39 ns/key for QC AOT, 360.83 ns/key for default QC, and 399.04 ns/key for QC no-JIT. It consumes each result through a weighted length checksum so the string conversion remains observable. An earlier byte-by-byte checksum raised the QC readings to 438 ns/key AOT, 1,030 ns/key default, and 1,057 ns/key no-JIT, which showed the checksum loop was a large part of the measurement. The current figures are a Linux primitive measurement, not an end-to-end Splay speedup.

`benches/round.py --language js number-text` registers the probe, but Callgrind instruction counts are blocked in this environment. Valgrind 3.24 reports `js: stack overflow` for even a one-call `String(0.5)` JS probe. The same error occurs with `--main-stacksize=200000000` and after trying 16 `START` environment paddings from 16 through 4,096 bytes, so this does not identify a formatter-specific instruction gap.

## Rejected scratch-size trial

`js-num-text` reserves 400 bytes for output and 2,000 bytes for its digit scratch area. The formatter writes at most 17 significant digits, with ECMAScript output at most 24 bytes. I tested reducing both scratch sizes to 32 bytes in a private worktree. The output matched the reference, but timings did not improve: AOT 308.71, default 363.46, and no-JIT 402.47 ns/key, versus 300.39, 360.83, and 399.04 at the baseline. I rejected the change.
