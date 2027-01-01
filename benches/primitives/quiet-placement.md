# Quiet rare-function placement trial

`visit-seldom` retains every `CLOSED` rare function behind other rare
functions. That also retains `OWN-ONLY` functions, including helpers that
write only to their own memory. The trial narrows that retention to
`CLOSED && !OWN-ONLY`, leaving explicit apart functions in the existing queue
and visiting own-only helpers with other rare functions.

The first 39b2b6f918 private comparison was invalid: its candidate included
the rejected JavaScript float-form guard, while its control did not. The final
comparison uses the merged 362e7d0687 source, with the float guard removed and
the exact listed-layout guard in `list-grows` present in both images. Its
no-placement control QX/Quench hashes are `c11c5ca82a2c0a4d4bb802cce333d97947791326c3843b14a554a1fb1156d55b` /
`94d26534adc76147ad7098abd229f36184a98b5b71dd0f63c34578d18fbc91ee`; the
placement QX/Quench hashes are `6274d8a7269ba09743df587e7b917743d4cc1d15dd705e6b6e1df2805c729150` /
`bce9bc1b08faf829d501b887bee417c884233e4a4fe6537bbaa452528217ef1b`.

With the same `kept.py --built 0` check, the control kept 117/118 goals and
RayTrace no-JIT memory was 892/892/892 KiB; placement kept 118/118 and measured
856/856/856 KiB using `target/kept/peak target/quench --no-jit
bench/v8v7/raytrace.js 1`. The RayTrace limit is 879 KiB. The complete release
phase also kept 29/29 built-AOT goals, completed all 97 work rows, passed the
hard operation checks, and passed AWFY outputs in all three modes.
