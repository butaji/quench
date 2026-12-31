# RegExp

## Source and hot path

V8 7.0.276.38 `benchmarks/regexp.js` uses `RegExpSetup`, `RegExpRun`, and `RegExpTearDown`. Setup builds inputs and warms the system. The run executes twelve `runBlock` groups that stress pattern matching, captures, and string processing.

## Candidate native shape

Compile each regex once to a reusable program. Use indexed byte or word scans for proven literal prefixes, then a bounded backtracking or state machine for the remaining pattern. Preserve captures and JavaScript match semantics. A raw scan is not a substitute for regex execution.

## QC facts to establish

- Pattern flags and capture count
- Literal prefix and input length
- Candidate read bounds
- Whether a regex program is reused

The [prefix probe](../../bench/primitives/prefix.js), [scan probe](../../bench/primitives/scan.js), and [erase probe](../../bench/primitives/erase.js) cover limited string operations. Their facts include known lengths and literal bytes, or no captures and callbacks. They do not establish semantics for this mixed regex suite.

## Linux baseline

At `845d5c54cb`, `python3 bench/v8v7.py /tmp/v8v7 regexp` passed no-JIT, default, and AOT checks against Node. Single-run times were 178.82, 140.17, and 40.25 ms. AOT build time was 2.590 s. These do not characterize regex engine quality.
