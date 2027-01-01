# One loop, instruction by instruction: the product loop of Crypto

What a C compiler makes of it is the floor, not the goal: quench sees the whole program and defines the lists itself, so it can know more than LLVM is allowed to.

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
| best by hand, the halves kept | 27 |
| best by hand with what quench can know | 11 |

## Best by hand, with what quench can know

```asm
round: mov  eax, [T+i*8]      ; a digit, 28 bits
       imul rax, x
       lea  rax, [rax+c+2^19] ; takes back what the mark left in c
       add  rax, [W+i*8]
       mov  c, rax
       sar  c, 28
       and  eax, 0xfffffff
       add  rax, MARK
       mov  [W+i*8], rax
       inc  i
       jnz  round
```

It gives the same sums in 1.1 to 1.3 ns a digit, where Clang's loop takes 2.8 to 3.2 ([crypto-loop.s](crypto-loop.s), `am3_whole`).

| What quench has or can have | What LLVM may assume | What it does to the loop |
| --- | --- | --- |
| x and each digit have 28 bits and no sign: the language's `&0xfffffff` at the writes, kept as a fact of the list | nothing: a word from memory can be anything, and the source asks for halves | the four products of halves are one: `xl*l + ((m&0x3fff)<<14)` and `(m>>14) + xh*h` are the two ends of `x*d`. 27 to 11 instructions, and every size test goes |
| one list is all whole numbers: quench defines the list, so its head can say so, and a write that ends it pays | no such place in a C array | 16 instructions: no number is asked what it is |
| two lists are the same one or have no word in common | two pointers may overlap by any number of bytes | lengths, bounds and the words of `this.array` are read once in front: 20 instructions |
| `array` of a number is written only where the number is made or grows | any call and any store may change it | 2 instructions: both lists stay in registers |
| i, j and n go in step, and n rounds fit in both lists | the same, once the loads are out of the way | 2 counters and all bounds become one question in front |
| nobody collects or looks at the frame inside the round | the same, as there is no frame | 4 writes to the stack go |
| who calls `am3`: always once per digit of the other number, one row under the other | nothing across such a call through a field | not done by hand: 56 bits of product leave room for 128 rows in a 64-bit word, so a row needs no carry at all and four digits fit in one vector |

## Best by hand, the halves kept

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

## Where the other 45 come from, beside the halves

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

**Tried first, dropped:** a rare way that forgets memory goes on by itself to the end of the round. The usual way kept its facts there, but the eight programs needed
0 to 3 % more instructions, not fewer, and 20 to 90 % more code. Asking where ways meet is too late.

**Next: ask where the value is born.** The head of a list says that all in it are whole numbers. A loop asks the two lists and their lengths once in front, and its round
then has no rare way at all.
