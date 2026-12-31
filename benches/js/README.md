# JavaScript, V8 v7

One page for each program, in the form of [the Lua pages](../lua).

Use the [benchmark index](../README.md#javascript--v8-v7) for the eight V8 v7 workloads, their algorithm primitives and open differences.

The current Linux references are QuickJS `2026-06-04`, Node `v26.15.1` with JIT disabled through `--jitless` and enabled normally, and Bun `1.5.0` with JIT disabled through `BUN_JSC_useJIT=0` and enabled normally. Bun machine-code AOT uses `bun build --compile --aot`. Its output is a standalone package containing Bun, so its file size is a package size rather than raw code size. Compare its runtime and RSS alongside C and C++ AOT, and report artifact sizes separately.

The Node 24 measurements in [Linux V8 diagnostics](linux.md) are historical compatibility diagnostics only. They are not the current Node baseline. The current Bun and Node reference comparison still needs to be run on the target host.
