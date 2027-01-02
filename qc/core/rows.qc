;; ROWS: the one form of every program, from the parser to the machine code, for Lua and for QC itself.
;; A value is one 64-bit word: a whole number, the bits of a float, or an address. The core knows no more; tags are Lua's own matter.
;; A function is a list of rows. A row is 8 bytes, four numbers of 2 bytes:   op d a b
;; Parameters arrive in registers 0, 1, .. An op below FIRST-OWN is a core operation.
;; Higher ops call a function in the program table. Its arguments are a, b, d up to its arity (at most three), and its result replaces d.
;; So Lua's operations are functions written in QC, and nobody below the parser knows Lua.
;; A register can be written more than once for locals, loop variables, branch results and virtual frame slots.
(def ROW 8)
(def HALF (<< 1 47))        ; the word of a whole number at hand is the number less this
(def NUMBERS-FROM (+ HALF (<< 1 31)))   ; what row 57 holds is its word and this
(def T-MANY 0xfffd)        ; the upper 16 bits of a value: 0 and this one stand before an address that the collector moves
(def GOLDEN-MULTIPLIER 0x9e3779b97f4a7c15)
(def (row-op (r place)) (load2 r 0))
(def (row-d (r place)) (load2 r 2))
(def (row-a (r place)) (load2 r 4))
(def (row-b (r place)) (load2 r 6))
(def (row-at (rows place) i) place (+ rows (* i ROW)))
(def (pool-place (r place)) (load4 r 4))   ; a and b together, low half first
(def (row-place (r place)) (+ (row-d r) (<< (row-b r) 16)))   ; a place in the same function: the number of a row
;; Start the function records on a 16 KiB boundary, above the common sizes and tags and the letters "_G": a constant must not look like a function by chance.
(def FIRST-OWN 18432)
(def NONE 65535)
(def O-CONST 0) (def O-MOVE 1) (def O-IF 2) (def O-ELSE 3) (def O-END 4) (def O-LOOP 5) (def O-AGAIN 6) (def O-LEAVE 7) (def O-RET 8) (def O-CALL 9)
(def O-ARGS 11) (def O-STORE8 23) (def O-LOADV 39) (def O-SITE 55) (def O-NUMBER 57) (def O-ROUND 58) (def GONE 63) (def O-HAPPENS 188)
(def (align8 n) (& (+ n 7) -8))
(def (arg-rows n) (/ (+ n 2) 3))
(def (row-width (r place)) (if (= (row-op r) O-CALL) (+ 1 (arg-rows (row-b r))) 1))
(def (wide-call? op) (u< (- op O-CALL) 2))
;; System calls also have trailing argument rows.
(def (with-args? op) (or (wide-call? op) (= op 12)))
(def (is-call op) (or (wide-call? op) (>= op FIRST-OWN)))
;; A collector updates a value, never a plain copy of its address.
(def (may-move op) (or (is-call op) (= op 14)))
(def (branch-end (rows place) i) (let (e (row-place (row-at rows i))) (if (= (row-op (row-at rows e)) O-ELSE) (row-place (row-at rows e)) e)))

;; CORE. "place" is d + 65536 * b. A number named n is a plain number, not a register.
;;  0 const d k      d = the function's constant k = a + 65536 * b
;;  1 move  d a      b: bits 0..7 hold the kind, bit 8 says non-nil. Explicit conversions use separate bits.
(def AS-NUMBER 512)
(def AS-ADDRESS 1024)
(def DISTINCT-ELEMENT 2048)  ; self-move immediately after a proven element load
;;  2 if    a place  a is 0: go on behind the `else` (or `end`) at place
;;  3 else    place  end of the first way: go on behind the `end` at place
;;  4 end            closes the `if` or `loop` that is open
;;  5 loop    place  opens a loop; place is its `end`. A loop that is never repeated is a plain block
;;  6 again   place  back to the row behind the open `loop` at place
;;  7 leave   place  on behind the `end` at place of an open `loop`
;;  8 ret   a
;;  9 call  d a n    a = function number (plain); its n arguments stand in the `args` rows behind it, three registers each: d a b,
;;                  and NONE where there is no argument any more
;; 10 calls d a n    the same, a = register that holds the function's number
;;    `call` and `calls` with `ret` of the result right behind are a jump. What `calls` leaves out can be anything, what is too much is dropped.
;; 11 args
;; 12 sys   d n      system call; the first argument is its number
;; 13 fresh d k      k = a + 65536 * b bytes that nobody else knows. Each `fresh` row has its place in the function's frame
;; 14 catch d a b    d = function (in register a) called with b, or the value of a `throw` inside it
;; 15 throw a
;; 16 load1  17 load2  18 load4  19 load8     d a n   d = memory at a + n; short ones are filled up with 0
;; 20 store1 21 store2 22 store4 23 store8    d a n   memory at a + n = d
;; 24 +  25 -  26 *  27 / (signed, towards 0)  28 % (its rest)  29 mulh (upper half, signed)
;; 30 &  31 |  32 ^  33 <<  34 >> (fills with 0)  35 >>> (fills with the sign); shifts take the low 6 bits of b
;; 36 =  37 < (signed)  38 u< (unsigned): 1 or 0
;; 39 loadv  d a n   like load8, but the word is a value that the collector must see; load8 gives a plain number
;; 40 f+  41 f-  42 f*  43 f/  44 fsqrt  45 f=  46 f<  47 f<=  48 float (of a signed whole number)  49 trunc (to one)  50 floor (a float)
;; 51 vals d         the top of the stack of values, which the collector walks from its bottom to there
;; 52 frame d a      room for a values on it, all 0, until the function returns
;; 56 top-at a       the top of the stack of values is a until the function returns; what lies below it now holds values or what once were some
;; 53 functions d    the function table of the program that runs
;; 54 rarely d a    d = a, and the way that comes here is cold
;; 59 top-moves a    the same, but it stays so: who has called gives back his own
;; 60 seldom a       nothing, but the way that comes here is cold, if a isn't known: so it is printed apart from what always runs. It must be what the test
;;                  in front asks: where facts decide that, the way is the only one
;; 188 happens a     nothing, but the row that makes a stays, as it may trap: 60 + 128, so its registers are read as those of 60
;; 57 number d k    only in a step: d = the word of the whole number k - 2^31, k = a + 65536 * b
;; 61 ctz d a       count trailing zero bits, 64 for zero
;; 62 f32 d a b     b is 0: the bits of the float whose 32 bits a holds; 1: the 32 bits of the nearest to float a. What b is must be known
;; 63               stands for no operation
;; PACKED: 40 + 64 n, n from 2: the lanes that lie in one word, two values like `f+` and for all masks the same kind of operation. What a lane is and what it does, its name says: u is
;; for numbers without a sign, -no for 'one of them is no number', -wide doubles the lanes of the lower half and, like -of and -sqrt, takes its value twice; -pack makes
;; bytes of the lanes of a and then of b, each put between 0 and 255. They have no meaning here: only a
;; machine that has PACKS prints them, mix leaves them as they are, and wasm/simd.qc says the same lane by lane.
(def (packed? op) (and (= (& op 63) 40) (u< (- op 128) (- FIRST-OWN 128))))

;; How QC text names them: name, number, how many values. Those from 100 on are forms that the reader writes with the others.
(def NAMES "load1 16 2 load2 17 2 load4 18 2 load8 19 2 store1 20 3 store2 21 3 store4 22 3 store8 23 3 loadv 39 2
  + 24 2 - 25 2 * 26 2 / 27 2 % 28 2 mulh 29 2 & 30 2 | 31 2 ^ 32 2 << 33 2 >> 34 2 >>> 35 2 = 36 2 < 37 2 u< 38 2
  f+ 40 2 f- 41 2 f* 42 2 f/ 43 2 fsqrt 44 1 f= 45 2 f< 46 2 f<= 47 2 float 48 1 trunc 49 1 floor 50 1 rarely 54 1 ctz 61 1 f32 62 2
  vals 51 0 frame 52 1 functions 53 0 top-at 56 1 top-moves 59 1 seldom 60 1 happens 188 1
  call 10 1 sys 12 1 fresh 13 1 catch 14 2 throw 15 1
  let 100 0 rec 101 0 do 102 0 if 103 0 case 104 0 and 105 0 or 106 0 not 107 1 val 108 1 int 109 1 num 110 1 > 111 2 <= 112 2 >= 113 2 != 114 2 pointer 115 1
  f32x4+ 168 2 f32x4- 232 2 f32x4* 296 2 f32x4/ 360 2 f32x4-min 424 2 f32x4-max 488 2 f32x4= 552 2 f32x4< 616 2 f32x4<= 680 2 f32x4-no 744 2 f32x4!= 808 2 i8x16+ 872 2 i16x8+ 936 2 i32x4+ 1000
  2 i8x16- 1064 2 i16x8- 1128 2 i32x4- 1192 2 i16x8* 1256 2 i32x4* 1320 2 i8x16= 1384 2 i16x8= 1448 2 i32x4= 1512 2 i8x16> 1576 2 i16x8> 1640 2 i32x4> 1704 2 i8x16-min 1768 2 i16x8-min 1832 2
  i32x4-min 1896 2 i8x16-minu 1960 2 i16x8-minu 2024 2 i32x4-minu 2088 2 i8x16-max 2152 2 i16x8-max 2216 2 i32x4-max 2280 2 i8x16-maxu 2344 2 i16x8-maxu 2408 2 i32x4-maxu 2472 2 i8x16+sat 2536
  2 i16x8+sat 2600 2 i8x16+satu 2664 2 i16x8+satu 2728 2 i8x16-sat 2792 2 i16x8-sat 2856 2 i8x16-satu 2920 2 i16x8-satu 2984 2 i8x16-avg 3048 2 i16x8-avg 3112 2 i16x8-dot 3176 2 i16x8<< 3240 2
  i32x4<< 3304 2 i16x8>> 3368 2 i32x4>> 3432 2 i16x8>>> 3496 2 i32x4>>> 3560 2 i8x16-zip 3624 2 i16x8-zip 3688 2 i8x16-wide 3752 2 i16x8-wide 3816 2 i8x16-wideu 3880 2 i16x8-wideu 3944 2
  f32x4-of 4008 2 f32x4-sqrt 4072 2 i16x8-pack 4392 2 ")

;; What the operations without memory and effects mean, for whole numbers and floats: the interpreter, mix and the reader all ask here.
;; A division by 0 or of the lowest number by -1 has no result: x86-64 stops there.
(def (gives? op a b) (not (or (packed? op) (and (u< (- op 27) 2) (or (= b 0) (and (= a LOWEST) (= b -1)))))))
(def (calc op a b)
  (case op 24 (+ a b) 25 (- a b) 26 (* a b) 27 (/ a b) 28 (% a b) 29 (mulh a b) 30 (& a b) 31 (| a b) 32 (^ a b) 33 (<< a b) 34 (>> a b)
    35 (>>> a b) 36 (= a b) 37 (< a b) 38 (u< a b) 40 (f+ a b) 41 (f- a b) 42 (f* a b) 43 (f/ a b) 44 (fsqrt a) 45 (f= a b) 46 (f< a b)
    47 (f<= a b) 48 (float a) 49 (trunc a) 50 (floor a) 54 a 61 (ctz a) 62 (if b (f32 a 1) (f32 a 0)) 0))

;; FACTS are a second list, 8 bytes per register, and in front of them 16 per parameter.
;;   last 4       the last row that reads it, moved to the loop's `end` where a loop inside its life reads it: the printer needs no other walk
;;   uses 2       how many rows read it
;;   kind 1       where it may live: 0 a word the collector must see (it may be an address), 1 a plain number, 2 a float
;;   place 1      where mix keeps what it knows of it, + 1: two that never live at the same time share one. Of register 0, whose place is 0: how many
;;                places there are. 0: each has its own.
;; Relations (i < n) are values of rows like any other: mix makes equal rows once and knows which way it stands in.
;; Only parameter ranges survive mix. Other ranges follow from the rows.
(def FACT 8)
(def (fact-lo f) (load8 f 0))
(def (fact-hi f) (load8 f 8))
(def (fact-last f) (load4 f 0))
(def (fact-uses f) (load2 f 4))
(def (fact-kind f) (& (load1 f 6) 3))
;; What the text says of it, for the reader: a PLACE is a plain number that leads into the program which the interpreter goes through,
;; a RESULT one that leads to what mix made, the only thing that is printed.
(def (said-kind f) (load1 f 6))
(def TWINS 4)   ; of an `=` with a constant: the other value is that or its neighbour, 2n and 2n + 1, as true and false are. So its lowest bit answers
(def (twins? f) (& (load1 f 6) TWINS))
(def UNUSED 16)   ; of an address: nothing stood there before, because a function that is `born` writes so into what it makes
(def (unused? f) (& (load1 f 6) UNUSED))
(def (fact-place-in f) (load1 f 7))
(def (fn-places (f place)) (let (n (fn-registers f) k (if n (fact-place-in (fn-facts f)) 0)) (if k k n)))
(def VAL 0)
(def INT 1)
(def NUM 2)
(def TO-PLACE 5) (def TO-RESULT 9)   ; INT and 4 or 8
(def UNWRITTEN 3)
(def LOWEST (<< 1 63))
(def HIGHEST (- LOWEST 1))
;; For unsigned values of at most 53 bits, conversion is exact even just below a power of two.
(def (bits-of n) (if n (- (>> (int (float n)) 52) 1022) 0))
;; The kind of what an operation gives.
(def (result op) (if (or (= op 39) (= op 14)) VAL (or (u< (- op 40) 5) (= op 48) (= op 50) (packed? op)) NUM INT))

;; A FUNCTION is 64 bytes in the program's table; used as a value it is its number there.
;;   rows 8, constants 8, facts 8, code 8 (machine code; 0 = none yet), count 4 (rows), registers 2, params 2, notes 2, what its result is below 0 (as in mix.qc) 2, open image block offset + 1 (4); of a function of the user: where it keeps the globals,
;;   lo 8, hi 8: what its result lies in
;; CLOSED: no user fact can improve it. It is shipped as machine code and the fact of its result; rows = 0.
;; OPEN: user facts can still simplify it. It is shipped as machine code and, in place of its rows, which stay with qx, as what qx mixed from them: rows is
;; then WITH-QX, constants where its words stand (mix/mix.qc), and of its facts only those of the parameters are left. qx works out which; nobody writes it down.
;; Written beside a function by hand is only what can't be proven: RARE (`rare` in place of `def`), the way to it is cold and its call stays a call.
(def FN-BITS 6) (def FN 64)
;; Core operations have no records, so what every run changes stands behind the first two, in their page.
(def SMALL-ROOMS (* 2 FN))
(def SMALL-END 16384)
(def (fn-rows (f place)) place (load8 f 0))
(def (fn-constants (f place)) place (load8 f 8))
(def (fn-facts (f place)) (load8 f 16))
(def WITH-QX 1)
(def (from-qx? f) (= (fn-rows f) WITH-QX))
(def CODE-WORD 24)
(def (fn-code (f place)) (load8 f CODE-WORD))
;; INWARD: it comes from an `own` file, one that works on programs. A function that only such ones name as a value, as what is done with each row, never
;; gets into a program: only the others are GIVEN-AWAY.
;; CLOSED, INWARD and GIVEN-AWAY belong to the definition. The call and frame flags are recomputed when finish replaces the rows.
(def GIVEN-AWAY 0x08000000) (def INWARD 0x10000000) (def CLOSED 0x20000000) (def FRAMES 0x40000000) (def ASKS 0x80000000)
(def PURE-ALLOC 0x00200000) ; `pure`: closed, and it only makes what it gives, so it goes where nobody reads that
(def HAS-LOOP 0x00400000) ; user function contains a loop
(def ASKS-FORM 0x00800000) ; two-argument told call.
;; A promise: its code starts without the constant that steps hand on (see print.qc). Once given, whoever prints it again keeps to it.
(def STARTS-FREE 0x00100000)
;; The count has 20 bits. Of a function that is longer than they tell, which ends in rows that do nothing (lua/parse.qc), they count blocks of 256 from LONG-ROWS on.
(def LONG-ROWS 0xf0000)
(def (count-word (f place)) (& (load4 f 32) (- STARTS-FREE 1)))
(def (count-told n) (if (< n LONG-ROWS) n (+ LONG-ROWS (>> n 8))))
(def (fn-count (f place)) (let (n (count-word f)) (if (< n LONG-ROWS) n (<< (- n LONG-ROWS) 8))))
;; Of functions of the user: SELFLESS, it never reads its first argument. CATCHES, it reads what it has caught.
;; FOR-NUMBER: it was made for one number, which decides what it does.
(def FOR-NUMBER 0x01000000) (def CATCHES 0x02000000) (def SELFLESS 0x04000000)
(def ENDS-TOLD INWARD)
(def IN-PARTS CLOSED)
;; Of steps of the interpreter: code opened at print holds the answer of a question for the form, and there are no rows to make it again. None gets into a
;; finished program, which has a form of its own.
(def HOLDS-FORM HAS-LOOP)
;; Of functions in QC, in a program of two languages: only the second one asks for it.
(def OF-OTHER SELFLESS)
;; The first of its `family`: the one in front of it is no kin.
(def ELDEST FOR-NUMBER)
(def (user-note f n) (store4 f 32 (| (load4 f 32) n)))
(def (user-globals f) (load4 f 44))   ; where in it the table of globals is, or 0
(def (fn-registers (f place)) (load2 f 36))
(def FN-ARITY 38)
(def (fn-params (f place)) (load2 f FN-ARITY))
(def (facts-size regs params) (+ (* regs FACT) (* params 16)))
(def (param-range f i) (- (fn-facts f) (* 16 (- (fn-params f) i))))
(def (body-bytes f) (+ (- (fn-facts f) (fn-rows f)) (* FACT (fn-registers f))))   ; rows, constants and facts, which lie together
(def (fn-notes (f place)) (load4 f 40))
(def (fn-result f) (let (k (said-result f)) (if (> k UNWRITTEN) INT k)))
;; `place`: one if it was given one, else a plain number. `result`, which takes no place.
(def (said-result f) (let (k (& (>> (fn-notes f) 8) 3)) (if (< k UNWRITTEN) k (& (fn-notes f) AT-PLACE) TO-PLACE TO-RESULT)))
(def (fn-lo f) (load8 f 48))
(def (fn-hi f) (load8 f 56))
;; Bits 16 to 31 of the notes say what it gives (mix/mix.qc `what-given`); 0: nothing is known of it. Opened, a form shows the one inside it: what was known before stays.
(def (gives-what f notes) (if (not (& (fn-notes f) 0xffff0000)) (store4 f 40 (| (fn-notes f) (& notes 0xffff0000)))))
(def (gives-between f lo hi) (do (store8 f 48 lo) (store8 f 56 hi)))
(def (note f n) (store4 f 40 (| (fn-notes f) n)))
(def RARE 1)
(def NONTAIL-SELF 2)     ; a non-tail call to itself
(def AT-PLACE 4)   ; one of its arguments is a `place` in the rows of a program
(def MOVER 8)      ; `moves`: closed, and of what stands in objects it changes only where others are: the collector
(def OWN-ONLY 16384)  ; `quiet`: rare, and it writes only into memory of its own, so its way comes back with all that was known
(def OWNS 16)      ; `fresh` or `frame`: it has memory on the stack, so its last call can't take its place
(def LASTS 32)     ; it ends in a call: a jump, so nothing that owns stack memory may be opened in it
(def LISTED 64)    ; its arguments come as one list
(def VALUE 128)    ; its number is used as a value
(def FORM 2048)    ; it writes a plain number as a value; the two functions behind it test for that and take it apart again
(def TOLD-OF 4096) ; `told`: what it gives is what it gets, and a language may say to mix what it knows of that
(def LATE 32768)   ; `late`: qx leaves the call as it is; what a program knows there decides if it is opened
(def FAMILY 1024)  ; its number may be worked out from that of the first of its family
(def MEMBER 33792) ; FAMILY and LATE: made by `family`
;; A family used only through entry-of needs code but no rows after QX.
(def (entry-only? f) (= (& (fn-notes f) (| MEMBER VALUE)) MEMBER))
(def MAKES 8192)    ; `born`: a new object of the kind that its first argument says
;; Bits 8 and 9 are the result kind. The upper 16 bits of QC notes hold the signed result fact.

(def TABLE (* 262144 FN))
;; Its rooms, close enough for its code to name them in 4 bytes, and the stack of values.
(def ROOMS-AT (<< 1 30))
(def VALUES-AT (<< 3 30))
