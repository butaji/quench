# Json

Reads a text of JSON into objects.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Text read character by character | `Parser:read` | `text-scan` |
| Objects and lists made | `JsonObject:add`, `JsonArray:add`, `Vector:append` | [json-object-append](../primitives/json-object-append.lua) |

## Numbers

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5.1, LuaJIT without JIT | 296.8 / 637.9 | 2.15 + | 0.52 + | 3100 / 5752 | 0.54 + |
| default | LuaJIT | 107.4 / 267.0 | 2.49 + | 0.52 + | 4880 / 9668 | 0.50 + |
| aot | C++ -O3 | 21.4 / 49.8 | 2.33 + | 0.21 + | 1240 / 4172 | 0.30 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `text-scan` | 0.87 | 2.75 | 2.97 | 36.37 | 14.58 | 3.2 |
| `json-object-append` | 2.03 | 301.80 | 20.54 | 123.72 | 64.66 | 148.4 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | A character read and compared takes 3.7x of C | open, all goals met |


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

At source revision `8a32358807` on Linux x86-64, 15 interleaved process samples
of 100 object builds produced matching output `2080100` in every implementation.
The no-JIT Quench process measured 0.429 ms startup, 2.707 ms run and 608 KiB
peak RSS. Lua 5.5 measured 0.784 ms, 8.105 ms and 1,124 KiB. C measured 0.471
ms, 0.521 ms and 512 KiB. The QX AOT image measured 0.200 ms startup, 6.427 ms
run and 632 KiB. The AOT image was 616,624 bytes. C measured 0.451 ms startup,
0.528 ms run and 512 KiB in the separate AOT comparison. These are focused
probe results, not the JSON suite gate.

The per-step numbers use `benches/run.py` with 200 `JsonObject:add` operations
per outer round. That runner subtracts startup with short and long launches.
It measured 2.03 ns per add in C, 301.80 ns in QX AOT, 20.54 ns in default
Quench, 123.72 ns in no-JIT Quench and 64.66 ns in LuaJIT. The output was
checked before timing in each mode.

Reproduce the AOT comparison with these commands.

```sh
cc -O3 -Wall -Wextra benches/primitives/json-object-append.c -o /tmp/json-object-append-c
target/quench aot benches/primitives/json-object-append.lua /tmp/json-object-append-qx
/tmp/json-object-append-qx 100
/tmp/json-object-append-c 100
```

A private QC trial inlined `list-end-in` inside `at-end` for this probe. The
baseline and trial AOT files were byte-identical with SHA-256
`176cbf088a16cbafaa2a088c64a04b6df2b3da4b1dafe7d5a075cbfa483ac201`, and the
checksum matched. That trial was rejected because it generated no code change.

A separate range-fact trial for integer bit masks passed the no-JIT check but
made the AOT program print `lua: nil` before the expected checksum. That fact
was rejected and is not included in the checked-in sources.
