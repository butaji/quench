# Json

## Workload

The source is [`json.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/json.lua), AWFY revision `715573ac44d5`. The entry parses one fixed minified document. It checks the parsed `head` object and an `operations` array of 156 elements. The parser scans bytes, reads strings and escapes, converts numbers, and creates arrays and objects with hash-index tables. The standard parameter repeats the parse 100 times. Text scanning, numeric conversion, allocation and object lookup are the main operations.

## Native shape and related kernels

A direct C/LLVM parser uses a cursor and explicit byte classification, with object/array builders and string/numeric conversion. [`bench/primitives/scan.c`](../../bench/primitives/scan.c), [`prefix.c`](../../bench/primitives/prefix.c) and [`splice.c`](../../bench/primitives/splice.c) isolate string scanning and copying. They do not cover JSON grammar, escape handling, number parsing or container creation. Their bounds are recorded in [`bench/primitives/README.md`](../../bench/primitives/README.md).

## QC and Linux evidence

At `845d5c54cb` on Linux x86-64, `target/aot/json` was **249,360 bytes**. The AOT trace recorded 1,155 fact walks and 93 open events, with 111,816 bytes of emitted AOT text. The image contains integer multiply instructions, but stripped image-wide counts cannot attribute them to the parser.

Text and number handling use [`qc/lua/text.qc`](../../qc/lua/text.qc) and [`qc/lua/number.qc`](../../qc/lua/number.qc). String and container operations flow through [`qc/lua/ops.qc`](../../qc/lua/ops.qc) and [`qc/lua/lists.qc`](../../qc/lua/lists.qc). Inspect whether the fixed document length and literal characters specialize, whether parser state fields keep stable layout, and whether cursor bounds remain visible. Parsed values and object contents remain input-dependent.

The verified short run `target/aot/json 1 1` printed `Json ok 1`. Linux timing, RSS, a C++ `-O3` comparison, and a named parser-body disassembly are pending.
