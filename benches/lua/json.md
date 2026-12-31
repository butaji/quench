# Json

Reads a text of JSON into objects.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Text read character by character | `Parser:read` | `text-scan` |
| Objects and lists made | `JsonObject:add`, `JsonArray:add` | none yet |

## Numbers

<!-- numbers -->
Linux sample against Lua 5.5.1 and LuaJIT with JIT disabled. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5.1, LuaJIT without JIT | 294.1 / 624.2 | 2.12 + | 0.48 + | 3016 / 5756 | 0.52 + |
| default | LuaJIT | 107.4 / 267.0 | 2.49 + | 0.52 + | 4880 / 9668 | 0.50 + |
| aot | C++ -O3 | 21.4 / 67.9 | 3.17 + | 0.20 + | 1248 / 4212 | 0.30 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `text-scan` | 0.78 | 2.93 | 6.47 | 42.31 | 14.00 | 3.8 |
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
