# RegExp

Runs the patterns of 50 popular web pages, 2,000 lines of them.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Character asked against a class | inside the matcher | `text-codes` |
| Pattern replaced in a short text | all `runBlock` | `erase` |
| A text searched for a first character | `exec` | [`first-character`](../../benches/primitives/first-character.md), with partial [`scan`](../../benches/primitives/scan.md) mapping |
| The program itself read | start | no primitive yet |

## Numbers

Current Linux gate cost ratios are in [the JavaScript section of RICE](../RICE.md#javascript-per-workload-gate-cost-ratios). The table below is historical.

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.25x, aot 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | QuickJS, Node and Bun without JIT | 52.3 / 93.0 | 1.78 - | 0.80 - | 8916 / 6716 | 1.33 - |
| default | Node, Bun | 53.8 / 40.6 | 0.75 - | 0.70 + | 9024 / 34564 | 0.26 - |
| aot | C++ -O3, Bun compiled ahead | 53.8 / 32.3 | 0.60 - | 0.13 + | 30028 / 8372 | 3.59 - |

| Primitive, ns per step | C | aot | default | no-jit | Bun | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `text-codes` | 0.42 | 2.33 | 2.16 | 13.82 | 1.62 | 5.5 |
| `erase` | 13.79 | 48.28 | 43.50 | 102.06 | 35.24 | 3.5 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| no-jit | A pattern is a program read by an interpreter that is itself read by one | open |
| all | Start: a body was read twice, 65 to 23 M instructions | closed: notes of the first look |
| aot | 30 MB are taken, 8 in C++ | open |
| aot | Two compares for a range where C takes one: `c - 48 <= 9` without sign | open |

## Source and hot path

V8 7.0.276.38 `benchmarks/regexp.js` uses `RegExpSetup`, `RegExpRun`, and `RegExpTearDown`. Setup builds inputs and warms the system. The run executes twelve `runBlock` groups that stress pattern matching, captures, and string processing.

## Candidate native shape

Compile each regex once to a reusable program. Use indexed byte or word scans for proven literal prefixes, then a bounded backtracking or state machine for the remaining pattern. Preserve captures and JavaScript match semantics. A raw scan is not a substitute for regex execution.

## QC facts to establish

- Pattern flags and capture count
- Literal prefix and input length
- Candidate read bounds
- Whether a regex program is reused

The [first-character probe](../../benches/primitives/first-character.js) measures the absent-byte prefilter. The [scan probe](../../benches/primitives/scan.js) measures one-byte delimiter search, and the [prefix](../../benches/primitives/prefix.js) and [erase](../../benches/primitives/erase.js) probes cover limited operations. They do not establish semantics for this mixed regex suite.

## Linux baseline

At `845d5c54cb`, `python3 bench/v8v7.py /tmp/v8v7 regexp` passed no-JIT, default, and AOT checks against Node. Single-run times were 178.82, 140.17, and 40.25 ms. AOT build time was 2.590 s. These do not characterize regex engine quality.
