; layout.qc: the one declaration of how KQ values and objects sit in memory. It is a list of KQ let
; bindings, the first bindings of every program (the heap prelude, heap.qc, follows it), and the Rust
; VM core reads the same text with a const parser (src/kernel/mem.rs), so every tag, offset and size
; below is stated once and both sides derive from it.
;
; A value is one 64-bit word, NaN-boxed: a float is its own bits (NaNs canonical, below every tag);
; any other value has a tag in its top 16 bits and a 48-bit payload. An int payload is signed; an int
; that needs more than 48 bits is a boxed INT64 object. A pointer payload is an object's address. A
; constant's payload is C-NIL, C-FALSE or C-TRUE (the booleans read and print as the symbols #f and #t).
(TAG-SHIFT 48)
(TAG-MIN 65529)
(TAG-CONST 65530)
(C-NIL 0)
(C-FALSE 1)
(C-TRUE 2)
(TAG-PTR 65532)
(TAG-INT 65535)
; An object is a header word, then SIZE words. The header is an int word: its low 8 bits the kind,
; then 32 bits of size, then the mark: the collection epoch that last reached it (0: none yet).
(HDR-SIZE-SHIFT 8)
(HDR-SIZE-MASK 4294967295)
(HDR-MARK-SHIFT 40)
(HDR-LOW-MASK 1099511627775)
(EPOCH-MAX 127)
; The kinds. Every word of a BLOCK, PAIR, CLO or KONT is a value the collector scans; an INT64's one
; word is raw bits, and a STR's words are its byte count, its hash (0 until first asked) and its bytes,
; none scanned. A symbol is a STR: strings are not interned, so %eq? on two STRs compares their bytes.
(K-BLOCK 1)
(K-PAIR 2)
(K-CLO 3)
(K-KONT 4)
(K-INT64 5)
(K-STR 6)
(K-SCANNED-MAX 4)
; A pair: car then cdr. A closure: its code index (an int), then its captured values. A continuation:
; its register count, its frame count, the shift's live frame, then the registers, then the frames.
(PAIR-CAR 1)
(PAIR-CDR 2)
(CLO-CODE 1)
(CLO-CAPS 2)
(KONT-NREGS 1)
(KONT-NFRAMES 2)
(KONT-LIVE 3)
(KONT-REGS 6)
(STR-LEN 1)
(STR-HASH 2)
(STR-BYTES 3)
; An object (a Lua table): its shape (shape.qc), metatable, array part (the values of keys 1..n), n, and
; named values: a block by slot (SLOTS-MIN at first, doubled), or a hash body once the shape is DICT (lang.qc).
(T-SHAPE 0)
(T-META 1)
(T-ARRAY 2)
(T-N 3)
(T-SLOTS 4)
(T-WORDS 5)
(SLOTS-MIN 4)
; A JS object (js.qc) uses words T-SHAPE and T-SLOTS the same way.
(O-WORDS 7)
(SHAPE-MAX 32)
(SHAPE-FANOUT 64)
(SHAPE-LIMIT 65536)
; A frame of the VM's frame stack is 3 value words: its closure, its resume pc (an int), and an int
; packing its register base, the register that receives the return value, and its delimiter flag.
(FRAME-WORDS 3)
(FRAME-BASE-SHIFT 17)
(FRAME-RET-SHIFT 1)
(FRAME-RET-MASK 65535)
; The heap is one contiguous reserved range, allocated by bump between a cursor and a limit. The
; collector marks the 128-byte lines an object covers in a line map (one byte per line, the epoch);
; a run of unmarked lines is a hole the next refill hands out (Immix mark-region, non-moving). The
; range grows by 32 KB blocks from its frontier; a block with no live line goes back to the system.
(WORD-BYTES 8)
(LINE-SHIFT 7)
(LINE-BYTES 128)
(BLOCK-BYTES 32768)
(LINES-PER-BLOCK 256)
(HEAP-RESERVE 17179869184)
(STATIC-RESERVE 268435456)
(REGS-RESERVE 1073741824)
(FRAMES-RESERVE 25165824)
(MARKS-RESERVE 8589934592)
; A call past the register or frame reserve less STACK-SLACK entries is a stack overflow (bcvm.rs):
; FRAMES-RESERVE holds a million frames, about Lua's own limit, reached in well under a second.
(STACK-SLACK 4096)
; A collection is due once the bytes handed out since the last one reach the budget: the bytes the
; last one walked (live objects and the root stacks), at least MIN-BUDGET.
(MIN-BUDGET 1048576)
; The state block: the words the VM core and the collector share, each an int word (an address or a
; count) but S-REFILL and S-OVERFLOW, closures (the collector scans the two).
(S-CURSOR 0)
(S-LIMIT 1)
(S-REFILL 2)
; the language's stack-overflow closure (on-overflow, heap.qc), called with no operand at the limit
(S-OVERFLOW 3)
(S-HEAP-LO 4)
(S-FRONTIER 5)
(S-HEAP-HI 6)
(S-LINES 7)
(S-REGS-LO 8)
(S-REGS-TOP 9)
(S-FRAMES-LO 10)
(S-FRAMES-TOP 11)
(S-MARKS 12)
(S-EPOCH 13)
(S-SCAN 14)
(S-BUDGET 15)
(S-SPENT 16)
(S-LIVE 17)
(S-GCS 18)
(S-IN-REFILL 19)
; the words (headers included) every object of the run took: what escape facts shrink (qx check)
(S-ALLOCATED 20)
; the words S-GLOBALS-LO up to S-GLOBALS-HI (addresses) hold values the collector scans: machine code's
; top-level values, in its static table (qc/kernel/clif.qc); both 0 when there are none
(S-GLOBALS-LO 21)
(S-GLOBALS-HI 22)
(STATE-WORDS 23)
