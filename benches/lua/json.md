# Json

Reads a text of JSON into objects.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Text read character by character | `Parser:read` | `text-scan` |
| Objects and lists made | `JsonObject:add`, `JsonArray:add` | none yet |

## Numbers

<!-- numbers -->
Historical Linux sample. Its no-JIT comparison used Lua 5.4 and LuaJIT without JIT. Refresh this table with Lua 5.5 using `bench/awfy/board.py` and `benches/fill.py` before treating it as current. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.4, LuaJIT without JIT | 203.4 / 450.0 | 2.21 + | 0.46 + | 3120 / 5452 | 0.57 + |
| default | LuaJIT | 77.8 / 205.0 | 2.64 + | 0.48 + | 4828 / 9676 | 0.50 + |
| aot | C++ -O3 | 13.9 / 31.3 | 2.26 + | 0.17 + | 1248 / 4108 | 0.30 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `text-scan` | 0.54 | 1.98 | 4.43 | 27.38 | 9.48 | 3.7 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | A character read and compared takes 3.7x of C | open, all goals met |


## Source and QC evidence

The source is [`json.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/json.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb` on Linux x86-64, `target/aot/json` was **249,360 bytes**. The AOT trace recorded 1,155 fact walks and 93 open events, with 111,816 bytes of emitted AOT text. The image contains integer multiply instructions, but stripped image-wide counts cannot attribute them to the parser.

Text and number handling use [`qc/lua/text.qc`](../../qc/lua/text.qc) and [`qc/lua/number.qc`](../../qc/lua/number.qc). String and container operations flow through [`qc/lua/ops.qc`](../../qc/lua/ops.qc) and [`qc/lua/lists.qc`](../../qc/lua/lists.qc). Inspect whether the fixed document length and literal characters specialize, whether parser state fields keep stable layout, and whether cursor bounds remain visible. Parsed values and object contents remain input-dependent.

The verified short run `target/aot/json 1 1` printed `Json ok 1`. Linux timing, RSS, a C++ `-O3` comparison, and a named parser-body disassembly are pending.
