# CD receiver and callback controls

Each timed triplet uses a C++ oracle. All except nested reduce by XOR.
The direct and captured cases differ in how the receiver reaches the comparison.
The constant case isolates a simpler capture and moves the varying offset to the input.

| Case | Property under test |
| --- | --- |
| direct | Read the threshold from a record passed to a function |
| constant | Read an exact integer argument captured by a returned closure |
| captured | Read the threshold through a nested callback capturing a record parameter |
| nested | Forward a fresh receiver through synchronous callbacks each round |

Nested sums three pairs of callback results per round. Zero rounds measure startup and 18,000 rounds measure time and RSS. Three and nine rounds still produce 36 and 270. An untimed check doubles the first callback's contribution so index errors cannot cancel. The Wasm twin exports `reduce(rounds)`.

Two untimed controls use the same three languages and check the interpreter, both JIT tiers and each admitted standalone image. The optional case exercises a vector with absent or preallocated storage. Thirteen visits grow its capacity to 20 or 24. Adding the length yields 33 or 37. The choice case reads capacity from either an integer or a fractional field through one access. Comparing against nine yields 1 for 10.5 and 0 for 6. A refused control fails the coverage check.

Run both binaries against the same checkout of these fixtures on an otherwise idle machine.

```sh
python3 tools/cd-pairs.py /path/to/old /tmp/cd-old
python3 tools/cd-pairs.py /path/to/new /tmp/cd-new --baseline /tmp/cd-old/samples.json
```

The runner checks the interpreter, b-JIT and u-JIT against C++ for zero iterations and two threshold inputs. The default runtime checks scale the loop and thresholds down by 1,000. Use `--full-runtime` for the original two million iterations. Standalone verification and measurements always use the original sources. A refusal is recorded separately from a wrong result. A nonzero exit means at least one target failed or verification stopped.

Each accepted image must have a residual image report with engine linkage, JIT, bytecode interpretation and source compilation disabled. The work directory retains reports, images and raw samples. Inspect the reported function sizes and disassemble the images to check whether both languages eliminated the same operation. A shared improvement also needs evidence in the common staged interpreter and its tests. Matching output or faster execution alone cannot establish that.

The runner rotates build and run order. It reports median compilation time (7), zero-work startup (31), peak RSS (9) and elapsed execution including startup (15). The first three ratios divide Quench by C++. Speed divides C++ by Quench. A pair passes only when both languages meet all four goals. These controls do not establish a full CD or JetStream result.

## Primitive order and coverage

Start with the XOR reduction. Then add the threshold branch, the record load,
the direct call and finally the captured call. Each step keeps the checksum
observable. Keep a step open until compilation, startup, peak RSS and speed
all pass for each guest language. A refusal, a skipped language or a runtime
failure leaves that step open.

```sh
python3 tools/cd-pairs.py /path/to/quench /tmp/cd-xor --primitive xor
cargo test -p quench --test cd_fields -- --nocapture
cargo test -p quench --test cd_fields -- --ignored --nocapture
```

The XOR control uses inclusive bounds 0, 2000000 and 999998 with checksums
0, 2000000 and 999999. Its short run uses 0, 2000 and 998. The Rust tests
run JS, Lua and Wasm in the shared VM under each depth cap. The test supplies
the two arguments and checks output in place of Node startup. A depth cap
permits a tier and does not prove that a particular loop entered it.

The timed runner checks JS and Lua standalone images against C++ and preserves
runtime failures in the report even when it can measure those images. Wasm
uses a typed export in the VM tests. Its standalone metrics remain open until
the compiler admits a standalone Wasm image.
