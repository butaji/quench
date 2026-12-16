# CD receiver and callback controls

Each timed triplet uses a C++ oracle and the same XOR reduction in JavaScript and Lua.
The direct and captured cases differ in how the receiver reaches the comparison.
The constant case isolates a simpler capture and moves the varying offset to the input.

| Case | Property under test |
| --- | --- |
| direct | Read the threshold from a record passed to a function |
| constant | Read an exact integer argument captured by a returned closure |
| captured | Read the threshold through a nested callback capturing a record parameter |

Two untimed controls use the same three languages and check the interpreter, both JIT tiers and each admitted standalone image. The nested case forwards one receiver through synchronous callbacks, then replaces it between rounds. Three and nine rounds produce 36 and 270. The optional case exercises a vector with absent or preallocated storage. Thirteen visits grow its capacity to 20 or 24. Adding the length yields 33 or 37. A refused control fails the coverage check.

Run both binaries against the same checkout of these fixtures on an otherwise idle machine.

```sh
python3 tools/cd-pairs.py /path/to/old /tmp/cd-old
python3 tools/cd-pairs.py /path/to/new /tmp/cd-new --baseline /tmp/cd-old/samples.json
```

The runner checks the interpreter, b-JIT and u-JIT against C++ for zero iterations and two threshold inputs. The default runtime checks scale the loop and thresholds down by 1,000. Use `--full-runtime` for the original two million iterations. Standalone verification and measurements always use the original sources. A refusal is recorded separately from a wrong result. A nonzero exit means at least one target failed or verification stopped.

Each accepted image must have a residual image report with engine linkage, JIT, bytecode interpretation and source compilation disabled. The work directory retains reports, images and raw samples. Inspect the reported function sizes and disassemble the images to check whether both languages eliminated the same operation. A shared improvement also needs evidence in the common staged interpreter and its tests. Matching output or faster execution alone cannot establish that.

The runner rotates build and run order. It reports median compilation time (7), zero-work startup (31), peak RSS (9) and elapsed execution including startup (15). The first three ratios divide Quench by C++. Speed divides C++ by Quench. A pair passes only when both languages meet all four goals. These controls do not establish a full CD or JetStream result.
