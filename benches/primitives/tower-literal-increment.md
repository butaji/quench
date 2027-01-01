# Towers literal field increment trial

I tried adding a Lua-only six-row step for `CONST, index, CONST, add, CONST,
set-index`, while preserving the existing shared step 164 for both languages.
The source is the `self.moves_done = self.moves_done + 1` update in
`target/awfy/towers.lua:120`; Richards has the same literal field-increment
shape.

A temporary `--costs` probe saw the six rows at function 26442, row 9 of 17.
Without the trial, the planner selected key 197, which decodes to a two-row
constant plus indexed read. With the trial, it selected key 285 and the new
six-row step. The temporary probe was removed before measuring.

The control image was 7abd Quench
`91502fe4ca23c5e252104cb59807f7a38bb7826075ba0c64eb6a050be7a085a8`; the
candidate was `5b4a933af281f8147db68b691c385d5bcbed798dc2135c3294003adbc8b06f5c`.
Both were 5,267,456 bytes and used QX
`2c018a046a80e45a3545184b2451937c4cd7e560bbac76d117bbb1da678a35ba`.
Default, no-JIT, and AOT printed the expected output at 1 and 600 rounds.

The 15-start, 3-run Towers comparison showed no full-workload speed gain:
control medians were 182.904 ms no-JIT and 28.607 ms default; a separate
candidate run measured 183.098 ms and 28.773 ms. Default RSS varied from 1,772
to 1,652 KiB, still above its 1,100 KiB limit. No code change is retained.
