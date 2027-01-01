# One loop, instruction by instruction: the product loop of Crypto

`am3` in [crypto.js](../../bench/v8v7/crypto.js) multiplies a long number by one digit and adds it to another. It is 62 % of all that the finished program does.
Counted on Linux x86-64 with Callgrind and `--dump-instr=yes`; the rounds that go the usual way, one digit each.

```js
while(--n >= 0) {
  var l = this_array[i]&0x3fff;
  var h = this_array[i++]>>14;
  var m = xh*l+h*xl;
  l = xl*l+((m&0x3fff)<<14)+w_array[j]+c;
  c = (l>>28)+(m>>14)+xh*h;
  w_array[j++] = l&0xfffffff;
}
```

| | instructions a digit |
| --- | --- |
| `quench aot` | 72 |
| Clang 18 -O3 and GCC -O2, the same halves, the same words in memory | 30 |
| best by hand | 27 |

## Best by hand

[crypto-loop.s](crypto-loop.s) prints the same sums as the C version, 27 instructions a digit. T and W point behind the last digit, i goes from -n to 0. A digit in memory carries the mark of a whole number, `-2^47`.

```asm
round: mov  l, [T+i*8]      ; the digit: its low 32 bits hold no mark
       mov  h, l
       and  l, 0x3fff
       shr  h, 14
       mov  m, l
       imul m, xh
       mov  a, h
       imul a, xl
       add  m, a            ; m = xh*l + h*xl
       imul l, xl
       mov  a, m
       and  a, 0x3fff
       shl  a, 14
       add  l, a
       add  l, [W+i*8]      ; l carries the mark now: none of it is in the low 28 bits
       add  l, c
       mov  c, l
       sar  c, 28           ; what is left of the mark is -2^19
       shr  m, 14
       add  c, m
       imul h, xh
       lea  c, [c+h+2^19]
       and  l, 0xfffffff
       add  l, MARK
       mov  [W+i*8], l
       inc  i
       jnz  round
```

## Where the other 45 come from

| Instructions | What they do | Cause | Kind |
| --- | --- | --- | --- |
| 8 | `cmp`, `jcc`: is it a whole number? Asked again of `this_array[i]`, of `l` after `+ w_array[j]`, after `+ c`, and before `l>>28` and `l&0xfffffff` | the usual way knew it; it met a rare way, a call, that doesn't | lost fact |
| 7 | length, bounds and word of `this_array[i]` once more; length and bounds of `w_array[j]` once more before the store | the same: a rare way in between may have changed the list | lost fact |
| 8 | `cmp`, `jcc`: is it a whole number? The first time: `this_array[i]`, `w_array[j]`, `l + w_array[j]`, `l + c` | what the lists hold isn't known: `x_array[i] += am(..)` may grow without end | missing fact |
| 6 | length and bounds of both lists, the first time | i and j grow by 1 for n rounds; asking once in front of the loop would do | missing fact |
| 2 | `this.array` and `w.array` are read in each round | a rare way in the round may write a field | lost fact |
| 3 | `shl`, `sar` where one shift does | that `l` and `m` are not negative and below 2^32 isn't known | missing fact |
| 2 | three counters where one does | i, j and n go in step | missing fact |
| 4 | values written to the stack or read back: `l` twice, `w_array[j]`, `this` | rare ways want them there, so each round puts them there | frame write |
| 2 | n goes to the stack and back | one register too few, because of the above | printer |
| 3 | `test` after `add`; `jmp` back to the head; load and add apart | flags of the sum, a loop that isn't turned, a load not folded | printer |

By kind: 17 facts that were known and got lost, 19 that nobody had, 4 frame writes, 5 of the printer.

**First repair: the 17.** All have one cause. A rare way comes back to the usual one, and behind it only what both know holds. If it went on by itself to the end of
the round, in one general copy of the rest that all rare ways share, the usual way would keep all it knows, and the frame writes would move to the rare ways too.
