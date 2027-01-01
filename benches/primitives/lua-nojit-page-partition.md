# Lua no-JIT page partition trial

I measured two private changes on source `2873b716f1`, which includes the `16e9b36c9e` upstream changes. The control image is SHA-256 `26241dc3f356633f8007163acceb7d752b98897b98d7553393bf6203b6c7ff3a` (4,931,584 bytes). The 32 KiB candidate is `a9c0e433222e039fed5e0ca1e346ff36ed73ff1a4887d51159e9ae22487d563d`; the two-call candidate is `fd0fc024a77962fa5be973e91cf4bdc8167908711c9c42b477ced2086b400532`.

Both candidate variants changed only Lua no-JIT startup. The first used this byte-stride selection, leaving JS no-JIT at PAGE and compiled paths at 16 KiB:

```lisp
(all-parted (if (and JS nj) PAGE (if nj (<< 1 15) (<< 1 14))))
(rare (all-parted by) ... (mapped-by near far by)
      (mapped-by (fn FIRST-OWN) (fn (made)) by) ...)
```

The second skipped `all-parted` and called only `small-pieces 1` and `code-away` in Lua no-JIT:

```lisp
(if (and (not JS) nj) (do (small-pieces 1) (code-away))
  (all-parted (if (and JS nj) PAGE (<< 1 14))))
```

Each run used CPU 3, 15 startup samples and 3 full-run samples, with Lua 5.5.0 and LuaJIT 2.1.1737090214 as references. The exact candidate image hashes above were built by QX `063179d3e14bc8d4b9b33230db7573f8d85eddc1a676433d0f54ebaca0755ae1` from the same source base.

## 32 KiB candidate versus control

| Workload | Start ms, control → 32 KiB | Runtime ms, control → 32 KiB | Peak KiB, control → 32 KiB |
| --- | ---: | ---: | ---: |
| JSON | 0.502 → 0.663 | 171.1 → 178.8 | 3076 → 2952 |
| List | 0.186 → 0.286 | 136.0 → 133.1 | 748 → 700 |
| Permute | 0.205 → 0.278 | 151.7 → 156.3 | 748 → 572 |
| Queens | 0.209 → 0.276 | 138.8 → 123.2 | 748 → 700 |
| Storage | 0.314 → 0.416 | 161.8 → 156.9 | 1796 → 1756 |

All candidate startup and RSS measurements met their gates. The control already met all five startup and RSS gates. The first control Queens run narrowly missed runtime at 1.93×; the repeat control run passed at 2.31× and the repeat candidate passed at 2.70×. This variation makes the Queens crossing inconclusive. The candidate increased startup in all five workloads and did not produce a repeatable strict gate win.

## Two-call candidate

Calling `small-pieces 1` and `code-away` without `mapped-by` reduced neither startup nor RSS compared with the paired control. The candidate peaks were 3100, 796, 796, 796, and 1820 KiB for JSON, List, Permute, Queens, and Storage, respectively, against control peaks of 3076, 748, 748, 748, and 1796 KiB. Runtime differences were mixed and stayed within the sample variation.

I rejected both changes. The updated control already passes the five RSS gates that failed on 44a, the 32 KiB change raises startup without a reliable strict win, and the two-call scope does not reduce RSS. No full kept or work gate was run because neither variant remained a candidate. Broader board attempts overlapped unrelated Callgrind jobs and are excluded from this evidence.
