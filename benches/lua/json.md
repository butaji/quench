# Json

Reads a text of JSON into objects.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Text read character by character | `Parser:read` | `text-scan` |
| Objects and lists made | `JsonObject:add`, `JsonArray:add`, `Vector:append` | [json-object-append](../primitives/json-object-append.lua) |
| List growth and copy | `JsonArray:add`, `Vector:append` | `vector-growth` |

## Numbers

Current Linux gate cost ratios are in [the Lua section of RICE](../RICE.md#lua-per-workload-gate-cost-ratios). The table below is historical.

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5.1, LuaJIT without JIT | 285.6 / 649.9 | 2.28 + | 0.56 + | 3120 / 5772 | 0.54 + |
| default | Lua 5.5.1, LuaJIT | 108.4 / 283.8 | 2.62 + | 0.53 + | 3764 / 5732 | 0.66 + |
| aot | C++ -O3 | 15.2 / 41.5 | 2.73 + | 0.22 + | 1176 / 4112 | 0.29 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `text-scan` | 0.87 | 2.75 | 2.97 | 36.37 | 14.58 | 3.2 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | A character read and compared takes 3.7x of C | open, all goals met |
| no-jit | `x == 'a'` went through the whole of == (numbers, NaN, text, `__eq`), 2.8 million times a run. The parser now says when the literal is equal to nothing but itself (a text of one character, nil, a truth value, on either side), and the row only compares two words | done: 297.7M to 268.5M instructions, 298.8 to about 272 ms; finished program 2.7 % fewer instructions |


## Source and QC evidence

The source is [`json.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/json.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb` on Linux x86-64, `target/aot/json` was **249,360 bytes**. The AOT trace recorded 1,155 fact walks and 93 open events, with 111,816 bytes of emitted AOT text. The image contains integer multiply instructions, but stripped image-wide counts cannot attribute them to the parser.

Text and number handling use [`qc/lua/text.qc`](../../qc/lua/text.qc) and [`qc/lua/number.qc`](../../qc/lua/number.qc). String and container operations flow through [`qc/lua/ops.qc`](../../qc/lua/ops.qc) and [`qc/lua/lists.qc`](../../qc/lua/lists.qc). Inspect whether the fixed document length and literal characters specialize, whether parser state fields keep stable layout, and whether cursor bounds remain visible. Parsed values and object contents remain input-dependent.

The verified short run `target/aot/json 1 1` printed `Json ok 1`. A full-suite native C++ comparison and named parser-body disassembly are pending.

## JSON container append probe

The reduced probe follows the `JsonObject:add` path through two `Vector:append`
calls and `HashIndexTable:add`. It grows separate name and value vectors from
capacity 10 by doubling. Alternating one and two character keys reach two hash
slots. The checksum reads every stored name length, every value and both final
hash slots. This probes container construction and does not include JSON text
parsing. The C reference mirrors those operations and uses the same key lengths
and values.

The initial run.py setup put its deep-recursion prelude before the bit
compatibility `load` call. That ordering selected a much larger AOT fallback
and produced the invalid 301.80 ns/add result and 616,624-byte image. The
probe now puts the explicit `load(...)` call before the first function end, so
run.py inserts its prelude after the bit helper. At source revision
`f1fce2d923` on Linux x86-64, the corrected runner generated a 101,568-byte
AOT image.
The runner checks matching outputs before timing. Its current per-step results
are 1.97 ns in C, 16.06 ns in QX AOT, 18.83 ns in default Quench, 122.14 ns
in no-JIT Quench and 67.97 ns in LuaJIT. These are focused probe results, not
the JSON suite gate.

As a slope cross-check, five-process medians for the generated AOT image were
0.782 ms at 100 outer rounds, 3.604 ms at 1,000 and 9.963 ms at 3,000. Each
round performs 200 adds, so the 1,000-to-3,000 slope is 15.90 ns per add.
The C reference medians were 0.548, 0.903 and 1.916 ms at those lengths.
Their 1,000-to-3,000 slope is 2.53 ns per add. The slope check confirms the
runner result and explains the earlier discrepancy.

Reproduce the AOT comparison with these commands.

```sh
python3 benches/run.py --quench target --language lua json-object-append
target/benches/lua/json-object-append 100
target/benches/lua/json-object-append.gcc 100
```

A private QC trial inlined `list-end-in` inside `at-end` for this probe. The
baseline and trial AOT files were byte-identical with SHA-256
`176cbf088a16cbafaa2a088c64a04b6df2b3da4b1dafe7d5a075cbfa483ac201`, and the
checksum matched. That trial was rejected because it generated no code change.

A separate range-fact trial for integer bit masks passed the no-JIT check but
made the AOT program emit an unexpected `lua: nil` diagnostic before the
checksum. That fact was rejected and is not included in the checked-in sources.
