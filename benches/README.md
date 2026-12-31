# What the benchmarks consist of

The inventory behind the goals: each benchmark is taken apart into algorithms, each algorithm is compared with a hand-written C kernel, and the gap from generated machine code is recorded with its state. A round of work starts from a line here and ends with a fact or rule in [qc](../qc) and refreshed numbers.

- [lua](lua): one page for each of the 14 programs of AWFY. [js](js): one for each of the eight programs of V8 v7.
- [primitives.tsv](primitives.tsv): all algorithms, what one step of each is, and which programs share it. Each stands there once.
- [primitives](primitives): their hand-written C beside the same in Lua or JavaScript. Those with the folder `bench` are in
  [bench/primitives](../bench/primitives), where [kernels.py](../bench/kernels.py) counts their instructions.
- [numbers](numbers): ns per step for C, our three modes and the rival, a file for each system.

```sh
benches/run.py pile-move ball-step
benches/run.py --language lua --write
python3 bench/awfy/board.py --lua55 /path/to/lua5.5 --luajit /path/to/luajit > target/board.txt
benches/fill.py linux-x86_64 target/board.txt
```

`fill.py` writes only between the two marks of each page. The algorithm table and differences remain hand-maintained. The current no-JIT references are Lua 5.5 and LuaJIT with `-joff`; default mode uses LuaJIT with JIT on. Existing number tables are historical Linux measurements that used Lua 5.4 for no-JIT. Refresh them with Lua 5.5 before treating them as current. The binaries are `target/quench` and `target/quench-js`, or those in `--quench DIR`. The number of a primitive is what one step costs once the program is warm. Startup and compilation are excluded.

## Current JavaScript references

Use QuickJS `2026-06-04`, Node `v26.15.1` as the current latest stable release, and Bun `1.5.0`. Node no-JIT runs with `--jitless`. Bun no-JIT uses `BUN_JSC_useJIT=0`; default mode leaves JIT enabled. Bun's machine-code AOT build is `bun build --compile --aot`. The output is a standalone executable containing the Bun runtime, unlike a raw C or C++ executable. Compare execution time and RSS, and report file size separately as a packaged artifact.

The Node 24 numbers in [Linux V8 diagnostics](js/linux.md) are historical compatibility diagnostics only. They are not current Node baseline measurements. The V8 compatibility runner still checks output against Node; no current Node or Bun performance result should be inferred from those earlier diagnostics.

## Rules

- C is the best we know how to write, not a translation: if a better method is found, it goes in, even if it moves the goal away.
- No primitive is ever named in `qc`, and nothing is tuned to one. They only show where to look; the programs decide.
- An algorithm of a program with no direct primitive says so in the page. Partial primitives do not stand in for the full benchmark.
- A difference stays in its page when it is closed or when a try was dropped, so that nobody tries it twice.
