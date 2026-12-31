# JavaScript, V8 v7

One page for each program, in the form of [the Lua pages](../lua).

Use the [benchmark index](../README.md#javascript--v8-v7-workloads) for the eight V8 v7 workloads, their algorithm primitives and open differences.

The current Linux references are QuickJS `2026-06-04`, Node `v26.15.1` with JIT disabled through `--jitless` and enabled normally, and Bun `1.5.0` with JIT disabled through `BUN_JSC_useJIT=0` and enabled normally. Bun machine-code AOT uses `bun build --compile --aot`. Its output is a standalone package containing Bun, so its file size is a package size rather than raw code size. Compare its runtime and RSS alongside C and C++ AOT, and report artifact sizes separately.

The [Linux reference board](linux.md) records the current Node, QuickJS, and Bun comparison, including Bun standalone machine-code AOT results and compatibility limits.
