# Startup argument deduplication trial (rejected)

On a private `122ffa7e20` build, I tried parsing `--costs` and `--blocks` once in `qc/quench/main.qc`, reading the run mode and source position there, then calling a closed `quench(sp, mode, at)`. The mode constants lived in `qc/lua/compiler.qc`; `quench` kept its page and mode setup closed and handed off once to `lua-main`. The image remained 3,162,112 bytes.

The flag-path checks passed for default, no-JIT and AOT, `.mjs` and `.cjs`, QX dispatch, `--costs`, `--blocks`, and the standard `say.qc` wrapper. The shared parser did not produce a repeatable RSS improvement. Paired no-JIT runs at 15 startup samples and 7 full-run samples on CPU 2 measured:

| Program | Control start / run ms | Trial start / run ms | Control RSS KiB | Trial RSS KiB |
| --- | ---: | ---: | ---: | ---: |
| Bounce | 0.360 / 192.230 | 0.360 / 192.160 | 1,000 | 1,044 |
| Richards | 0.263 / 656.325 | 0.287 / 663.448 | 716 | 916 |
| Storage | 0.314 / 145.606 | 0.306 / 145.904 | 2,232 | 2,324 |

Five paired V8 checks found no-JIT RSS unchanged for Richards and DeltaBlue; default Richards increased by 8 KiB and default DeltaBlue decreased by 56 KiB. The JavaScript RSS movements were mixed and small. An earlier 10-start/5-run sample suggested lower Lua RSS, but the longer paired rerun did not reproduce it. These results do not justify moving the single `cost-args` and mode parse into `main`; the trial was reverted.
