# Workload inventory

## Target inventory on macOS arm64

Each count is the number of workloads meeting that metric. The measurements
use three fresh full runs, five startup runs for Lua and three for JS.
Times include process launch. These are individual thresholds. A workload
must meet all three against every required reference to win.

| Suite and revision | Reference | Startup | Twice as fast | Peak RSS |
| --- | --- | ---: | ---: | ---: |
| Lua no JIT, `b45f7027e1` | Lua 5.4.8 and LuaJIT off | 3/14 | 10/14 | 5/14 |
| Lua default, same | LuaJIT | 5/14 | 9/14 | 4/14 |
| Lua AOT, same | Individual C++ programs | 0/14 | 5/14 | 0/14 |
| JS no JIT, `7cf71ac2dc` | QuickJS and Node 26.12.1 jitless | 7/8 | 2/8 | 0/8 |
| JS default, same | Node 26.12.1 | 8/8 | 3/8 | 7/8 |

The Lua no-JIT batch reached its time limit after Storage. The displayed
rows include every completed workload and a separate Towers run. The JS
rows exclude Bun. Installed Bun 1.4.4 failed the Crypto startup check and
differs from the required version. No native C programs were available
for the JS AOT comparison.

Two empty controls, a QC executable and a C main returning zero, each
reported 1,425,408 bytes in three launches through the same wait4
launcher. Nine Lua AOT and five JS no-JIT RSS limits were below that
observation. For example, JS Richards allowed 606,208 bytes against
QuickJS. This identifies a process-level obstacle on this host. The
controls do not establish a universal minimum or change the score.

## Earlier measurements

Measured at `c5b9cbc581` on Apple M4, macOS 26.5. These are workload
comparisons. They do not isolate the cost of the property analysis change.

## JavaScript · V8 v7

[The compatibility check](v8v7.py) loads the original base.js and one
workload per file. It runs each case through setup, one invocation and
teardown, then compares output to Node 26.12.1. An AOT pass requires both
compiling and running the image. The counts indicate completion with the
workload's own checks. The timed scoring loop is outside this test.

At `a13a4b7623`, all 24 mode and workload pairs matched Node. The
compiler budget check still failed 21 AOT bounds and two default bounds.
Earley-Boyer also lacks a reviewed projection budget.

### AOT measurements

`python3 bench/v8v7.py --measure-aot DIR NAME` builds one image and
verifies its first full launch. It then checks three fresh processes
per invocation count. Startup runs definitions with zero invocations.
Full time includes startup. The table reports medians and maximum
full-run RSS on Apple Silicon. The two groups ran concurrently, so use
these as diagnostics. No C comparison was made.

| Workload | Build s | First full ms | Startup ms | Full ms | Peak KiB | Image bytes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Richards | 0.323 | 214.04 | 1.482 | 1.493 | 1664 | 231680 |
| DeltaBlue | 2.407 | 214.33 | 1.603 | 1.873 | 1936 | 330176 |
| Crypto | 2.343 | 245.61 | 1.636 | 15.707 | 3024 | 2349344 |
| RayTrace | 0.667 | 242.08 | 1.550 | 12.980 | 2400 | 904736 |
| Earley-Boyer | 8.692 | 274.65 | 1.587 | 37.749 | 10656 | 2808992 |
| RegExp | 2.116 | 263.67 | 1.538 | 38.965 | 9120 | 1544960 |
| Splay | 0.425 | 252.58 | 2.421 | 38.904 | 51440 | 198848 |
| Navier-Stokes | 3.229 | 251.24 | 1.558 | 28.422 | 4640 | 1085312 |

### Earlier compatibility checks

| Workload | No JIT | Default | AOT | Evidence or first blocker |
| --- | --- | --- | --- | --- |
| Richards | pass | pass | pass | Queue and hold counts |
| DeltaBlue | pass | pass | pass | Chain and projection checks |
| RayTrace | pass | pass | pass | Image check |
| Splay | pass | pass | pass | Size and sort order |
| NavierStokes | pass | pass | pass | Density checksum 320561467 |
| Crypto | pass | pass | pass | Follow-up after b723fafd04 with the array growth fix, 36.2 s traced build on M4. An earlier build exceeded 50 s. |
| EarleyBoyer | pass | pass | timeout | Both cases pass in two modes at f0f303d7ec. The AOT build exceeded 50 seconds. |
| RegExp | parse error | parse error | parse error | Regular expression literal |

The initial probe at `05943d82d2` crashed in the Richards and RayTrace
images. Both passed after propagating the property table of an escaped
function. See [the reduced cases](../tests/owners.js). The initial probe
only checked completion for NavierStokes. The current driver observes its
first displayed field and sums the densities rounded to millionths.
A repeat at `ea0528c7a3` after changes to object and array facts gave the
same coverage. NavierStokes AOT compilation exceeded 25 seconds twice.
The standalone check completed in 44 seconds with a 50-second process
limit. The checker prints build and execution times separately so slower
specialization stays visible. Run large cases individually.

Keep unsupported workloads visible. A parser fix may reveal another
missing operation before a program can run.

### Working backward from the targets

At f0f303d7ec, 20 of 24 mode and workload pairs matched Node. The
budget run still failed 16 AOT checks across DeltaBlue (6), Richards
(4), Crypto (4) and Splay (2). Earley-Boyer and RegExp have no reviewed
projection budgets. A timeout says nothing about the resulting image.

The following is a local diagnostic on Apple Silicon. Each cell gives
median elapsed milliseconds over three fresh processes including startup
with [the single invocation driver](v8v7.py). The launcher from AWFY
checks output against Node. Startup alone used the same script without
the driver. Installed Bun 1.4.4 differs from the target version. It
failed to load Crypto in this probe. No JS C comparison was made.

| Workload | Interpreter | QuickJS | Default | Node 26.12.1 | Bun 1.4.4 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Richards | 4.46 | 5.79 | 24.00 | 55.76 | 30.58 |
| DeltaBlue | 4.55 | 7.42 | 33.00 | 52.87 | 23.74 |
| Crypto | 86.61 | 78.48 | 107.26 | 69.52 | — |
| RayTrace | 15.40 | 25.38 | 47.37 | 53.68 | 27.90 |
| Earley-Boyer | 69.70 | 91.84 | 158.95 | 73.34 | 36.29 |
| Splay | 125.83 | 239.88 | 129.81 | 85.03 | 42.46 |
| Navier-Stokes | 39.11 | 43.82 | 79.82 | 60.90 | 30.10 |

Richards default started in 2.05 ms and peaked at 4,320 KiB. Splay
started in 2.19 ms but peaked at 148,048 KiB. See the [payload
calculation](../VISION.md#work-backward-from-a-verified-result).
Default took longer than interpretation in all seven one-shot probes.
Measure the invocation count at which compilation pays for itself before
changing the hot threshold.

The corresponding Lua board sample used Bounce, List, Permute and Sieve,
three runs and five starts, Lua 5.5.1 in place of 5.4, LuaJIT, and the
shared C++ harness startup proxy. Seven of 36 targets passed. Speed
passed on three programs each in interpreter and default modes, startup
on one in default mode and peak RSS on none. These are exploratory
comparisons. The full three-mode correctness gate passed all 14 programs
with the shortened Havlak case.

## Lua · Are We Fast Yet

The [bundler](awfy/bundle) uses AWFY `715573ac44d5`. Each run uses the
[standard inner count](awfy/programs.txt) and one outer iteration. Times
are median elapsed milliseconds across three fresh processes with launch
included and AOT build time excluded. Quench and Lua outputs must match
the expected result. The shared C++ harness checks its own answers.

Each speedup is reference time divided by Quench time. No JIT competes
against the faster of Lua 5.4.9 and LuaJIT 2.1.1795877850 with JIT off.
Default competes against Lua 5.5.1 and LuaJIT with JIT on. AOT competes against the
AWFY C++ harness built with Clang -O3 and floating-point contraction off.

| Program | No JIT ms | Speedup | Default ms | Speedup | AOT ms | Speedup |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| bounce | 278.0 | 2.01× | 42.5 | 3.56× | 12.4 | 1.12× |
| cd | 691.9 | 2.29× | 202.6 | 3.88× | 29.9 | 1.12× |
| deltablue | 165.3 | 2.88× | 135.9 | 2.51× | 17.3 | 1.06× |
| havlak | 865.9 | 3.52× | 384.4 | 5.89× | 13.9 | 6.31× |
| json | 228.7 | 2.45× | 60.2 | 2.73× | 15.7 | 2.29× |
| list | 179.4 | 2.86× | 46.7 | 2.26× | 16.0 | 1.33× |
| mandelbrot | 137.0 | 1.35× | 17.8 | 1.70× | 13.3 | 2.10× |
| nbody | 192.8 | 1.39× | 20.5 | 1.15× | 10.5 | 1.10× |
| permute | 186.5 | 2.05× | 12.0 | 2.10× | 9.1 | 1.32× |
| queens | 198.5 | 2.71× | 38.1 | 1.66× | 9.2 | 1.24× |
| richards | 1059.7 | 2.38× | 127.5 | 5.05× | 44.8 | 1.66× |
| sieve | 224.0 | 1.96× | 51.4 | 1.11× | 17.6 | 1.74× |
| storage | 211.9 | 3.38× | 56.6 | 8.64× | 13.6 | 16.55× |
| towers | 241.0 | 1.88× | 41.6 | 1.15× | 14.5 | 0.96× |

### Where the targets hold

Ratios are geometric means across programs. Counts apply each target per
program before rounding. Startup uses ten fresh zero-iteration processes.
Memory uses median peak resident size during the three workload runs.
For no JIT the better reference is selected independently for each metric.

| Mode | Speedup | ≥2× | Startup ratio | ≤0.75 | RSS ratio | ≤0.75 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| No JIT | 2.28× | 10/14 | 0.91 | 0/14 | 0.88 | 3/14 |
| Default | 2.54× | 9/14 | 0.69 | 12/14 | 1.06 | 4/14 |
| AOT | 1.82× | 4/14 | — | — | 1.09 | 0/14 |

The shared C++ harness has no per-program startup measurement. Standalone
C++ image sizes were also outside this run. Small timing differences can
move borderline results such as Bounce across the threshold.

### Does more work close the gap?

A second experiment varied the outer count between 1 and 10 at the same
inner counts. Each cell estimates milliseconds per additional iteration
as the difference of the two median times divided by nine. Each median
uses three fresh launches. This separates most fixed launch costs but
cannot isolate compilation or distinguish individual JIT transitions.

| Program | Default | LuaJIT on | AOT | C++ |
| --- | ---: | ---: | ---: | ---: |
| NBody | 20.31 | 26.27 | 11.56 | 12.82 |
| Sieve | 48.55 | 59.08 | 14.26 | 28.96 |
| Towers | 29.83 | 42.33 | 12.54 | 12.24 |

Default still misses 2× on all three. AOT reaches about 2× on Sieve.
Towers remains close to parity. Investigate per-iteration work first.

### Next measurements

1. Towers AOT took slightly longer than C++. Compare its recursive residual
   with a direct typed body. Count calls, allocations and tag conversions
   per move before changing the version budget.
2. For NBody and Sieve, measure compilation time separately from repeated
   execution. Check whether loop-carried values keep their representation
   before adding more specializations.
3. Havlak AOT used 18.23 MiB against 7.14 MiB for C++. Compare live bytes
   after collection with the allocation window and mapped image pages.
   Across the smaller programs, measure the fixed cost of an empty image
   before attributing their RSS to the collector.

Run [compare.py](awfy/compare.py) with the [README build instructions](../README.md#benchmark)
and the shared C++ harness described at the top of the script. Use one
program at a time to bound each job.

```sh
python3 bench/awfy/compare.py --lua /path/to/lua5.4 --luajit /path/to/luajit \
  --modes lua,luajit,luajit-on,no-jit,default,aot,cpp towers
python3 bench/v8v7.py /path/to/v8-v7 richards
```

### No-JIT RSS: List and JSON

The d13 Linux gate has a 30 KiB no-JIT RSS miss on both List and JSON. List
peaks at 840 KiB against an 810 KiB limit; JSON peaks at 3336 KiB against
3306 KiB. The gate launches each program with outer iteration counts 0 and 1
for output verification and timing; its timed run uses outer count 1 and the
inner counts from `bench/awfy/programs.txt` (List 1500, JSON 100).

I tested halving the general initial heap size from 16 KiB to 8 KiB in
`qc/qx/blocks.qc`. On the pinned Lua 5.5.0 / LuaJIT 2.1.1737090214 gate,
outputs still passed, but peak RSS did not change (840 / 3336 KiB). List
startup rose from 0.17 to 0.27 ms and runtime from 126.8 to 149.1 ms; JSON
startup was 0.45 to 0.46 ms and runtime 168.3 to 166.7 ms. I reverted the
heap change: its virtual reservation was not the resident-page source of the
miss, and it hurt List. Candidate logs are in `/tmp/board-d13/lua-heap8k/`;
pinned d13 logs are in `/tmp/board-d13/lua/`.
