# Crypto

## Source and hot path

V8 7.0.276.38 `benchmarks/crypto.js` registers `encrypt` and `decrypt`, using `RSAKey` and the bundled BigInteger implementation. Core operations include limb multiplication and squaring, division and reduction, and modular exponentiation. Decrypt also verifies the plaintext.

## Candidate native shape

Use fixed-width unsigned limb loops with explicit carry and borrow. Fuse multiply-accumulate where bounds permit. Keep generic BigInteger behavior when widths or signs are not proven. This is ordinary benchmark execution and implementation analysis, with no cryptanalytic claims.

## QC facts to establish

- Limb radix and unsigned ranges
- Loop trip counts and carry maximum
- Fixed key widths
- Aliasing of source and destination limbs

The [carry probe](../../bench/primitives/carry.js) measures 64 multiply/carry steps. Its pending facts are unsigned 16-bit limbs and bounded carry and product. It omits multi-limb reduction and exponentiation, so it cannot justify a whole-RSA rewrite.

## Linux baseline

At `845d5c54cb`, `python3 bench/v8v7.py /tmp/v8v7 crypto` passed no-JIT, default, and AOT checks against Node. Single-run times were 132.24, 58.67, and 7.62 ms. AOT build time was 2.274 s. These are diagnostics, not an optimality result.
