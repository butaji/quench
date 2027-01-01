# Chain probe

The C and Lua probes move the same existing node from one of three stacks to another, update the node value modulo 256, and maintain the same checksum. `benches/round.py --code chain` verified identical output across C, AOT, default, and no-JIT before and after the trial.

On Linux x86-64, CPU 1, at e49cc27563, the baseline measured 45.16 C, 47.09 AOT, 191.25 default, and 618.46 no-JIT instructions per step. Generated AOT code spends most of the step in the node relink and checksum. Its modulo-by-3 sequences use a signed reciprocal multiply and multiply-by-three/subtract; C uses an unsigned reciprocal multiply/shift sequence.

I tried one shared Mix rewrite for positive constant divisors when the known input range proves `0 <= x < 2*y`: compute `d = x - y`, then `d + ((d >>> 63) & y)`. The guard `hi(x) - y < y` avoids doubling the divisor and its overflow. In the chain AOT output, this replaced bounded modulo-by-3 sequences with subtract, sign shift, mask, and add. The measured totals were 45.16 C, 48.23 AOT, 189.06 default, and 618.46 no-JIT instructions per step. AOT became 1.14 instructions per step slower, so the Mix change was rejected and reverted.

Reproduce with `python3 benches/round.py --code chain` on Linux x86-64. The trial changed only the modulo case in `qc/mix/mix.qc`; no benchmark source or runtime behavior was changed.
