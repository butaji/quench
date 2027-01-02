;; QC text to rows, in two walks: the first finds every definition, the second writes each function's rows in one go, straight from the text.
(use "core/write.qc")
(use "core/run.qc")
(use "core/terms.qc")
;; QX builds in a separate arena.
(room PROGRAM 8)
(def (table) (load8 PROGRAM 0))
;; Not at 2^40 itself: the same code of Towers ran 13 % slower there than at four other places (measured, Xeon 2.3 GHz; the cause isn't known).
(def PROGRAM-AT (<< 5 38))
;; A program is made at the addresses it will have when it runs, so nothing is ever moved; its table comes first. Where the program that makes it
;; lies itself, it can't: the places are 8 GB apart, and the first free one is taken.
(def (program at)
  ;; mmap: read and write, private, nothing behind it, exactly there or not at all, no memory until it is touched
  ;; Darwin and older Linux kernels may treat the address as a hint.
  (let (size (<< 1 32) p (sys 9 at size 3 0x104022 -1 0))
    (if (= p at) (program-at at)
      (do (if (>= p 0) (sys 11 p size)) (program (+ at (<< 1 33)))))))
(def (program-at at)
  (store8 PROGRAM 0 at)
  (store8 (fn 0) 0 FIRST-OWN)
  (store8 (fn 0) 8 (+ at TABLE)))

;; Calls in the program being read have rows and no machine code yet.
(def (takes-over? op (f val)) 0)
(def (step-rest n) 0)
(def (usual-of op) 0)
(def (usual-place (x val) y) (int x))
(def (found-again (pc place) at (f place)) val (val 0))
(def (put-like (o val) site (v val)) val (val 0))
(def (chains? op) 0)
(def (counts? op) 0)
(def (counts-whole? (x val) (y val)) 0)
(def (count-made (x val) (y val)) val x)
(def (chain-starts? op (x val) (y val)) 0)
(def (in-chain op (x num) (y num)) num x)
(def (num-in (v val)) num (num (int v)))
(def (chain-ends? (x num)) 0)
(def (done-alone (pc place) at op from (last val)) 0)
(def (chain-val (x num)) val (val 0))
(def (taken-over at (f val) (a val) (b val) (c val) (d val) (e val) (g val)) 0)
(def (step-to (pc place) to) (row-op pc))
(def (steps-at) 0)
(def (gives-last? op) 0)
(def (has-forms? op) 0)
(def (turns? op) 0)
(def (remembers? op) 0)
(def (result-for op (v val)) val v)
(def (op-at (pc place) op (x val) (y val) (z val)) val (val (call op x y z)))
(def (own-before-chain? op) 0)
(def (before-chain (x val) (y val)) val x)
(def (called-at (pc place) op (x val) (y val) (z val) (u val) (v val) (w val)) val (val (call op x y z)))
(def (invoke (pc place) at g n live (x val)) val
  (let (f (fn g) args (frame (frame-size f)))
    (if (!= (fn-params f) n) (wrong "wrong number of arguments"))
    (copy-args (+ pc ROW) at n args 0)
    (interpret f args)))

;; (room NAME bytes fill) is a literal. After numbering, fill receives its address. Only literals used in a relocated image must be position independent.
(room BUILDERS 8)
;; `rooms` makes one for each language, and each is filled as that one means it (place 24: 0 one for all, 1 and SECOND the two).
(def (room-for n) (if (closing) (int (roomed n)) (int (filled n (read-word) 0))))
(rare (filled n w face)
  (let (cold (and (= face 0) (>= n 131072)) t (take (+ (if cold 8 n) 9)) l (own 40))
    (store8 t 0 (if cold 8 n))
    (store8 l 0 (load8 BUILDERS 0)) (store8 l 8 w) (store8 l 16 (+ t 8)) (store8 l 24 face) (store8 l 32 (if cold n 0))
    (store8 BUILDERS 0 l) (+ t 8)))

(room AT 8)                                  ; where in the text we are
(def (text-at) (load8 AT 0))
(def (at! p) (store8 AT 0 p))
(def (here) (load1 (text-at) 0))
(def (on n) (at! (+ (text-at) n)))

;; File names are interned separately. Behind the record of a word stand the text, its end, the previous file and the layer.
(room FILES 8192)
(room LAST-FILE 8)

(def (say p n) (sys 1 2 p n))
(def (say-number n) (do (if (> n 9) (say-number (/ n 10))) (store8 WORD 0 (+ '0' (% n 10))) (say WORD 1)))
(def (lines p to) (rec go (p p n 1) (if (= p to) n (go (+ p 1) (+ n (= (load1 p 0) 10))))))
(def (tell t) (say (+ t 8) (load8 t 0)))
(def (file-here) (rec go (f (load8 LAST-FILE 0)) (if (or (not f) (and (>= (text-at) (load8 f 24)) (<= (text-at) (load8 f 32)))) f (go (load8 f 40)))))
(def (wrong why) (told-wrong 0 why) (sys 231 1)) (def (wrong-word w why) (told-wrong w why) (sys 231 1))
(def (told-wrong w why)
  (let (f (file-here)) (if f (do (say (load8 f 8) (load8 f 16)) (tell ":") (say-number (lines (load8 f 24) (text-at))) (tell ": at ") (say (text-at) 20) (tell "\n"))))
  (if w (say (load8 w 8) (load8 w 16))) (tell why) (tell "\n"))

;; WORDS. Each different word is one record: next 8, start 8, length 8, what 4, placement 1 (1: named without a call), its layer 1, 1 if it is a `room` 2, value 8, local 8.
;; TWO LANGUAGES in one program: `either` gives a constant one value for each. What mentions it, by way of others too, is there twice, and all else once.
;; So a word has a second record behind the first, with what it means to the other language; its last 8 say that the two differ.
;;   what: 0 nothing, 1 a function, 2 a constant, 3 an operation or a form (value: its number, and from bit 16 how many values it takes)
;;   local: 0, or 1 + the register of the variable, or LOOP + the place of the rec's record
(def LOOP (<< 1 32))
(room WORDS 32768)
(room WORD 8)
(def (same p q n) (or (= n 0) (and (= (load1 p 0) (load1 q 0)) (same (+ p 1) (+ q 1) (- n 1)))))
(def (hash p n) (rec go (i 0 h 5381) (if (= i n) h (go (+ i 1) (& (^ (* h 33) (load1 (+ p i) 0)) 0xffffffff)))))
(def (word p n) (intern WORDS 4095 p n))
(rare (intern table mask p n)
  (let (slot (+ table (* 8 (& (hash p n) mask))))
    (rec go (w (load8 slot 0))
      (if (= w 0)
          (let (w (own (* 2 SECOND))) (store8 w 0 (load8 slot 0)) (store8 w 8 p) (store8 w 16 n) (store8 w 24 0) (store8 w 40 0) (store8 w (+ SECOND 40) 0) (to-other w) (store8 slot 0 w))
        (and (= (load8 w 16) n) (same (load8 w 8) p n)) w
        (go (load8 w 0))))))
(def SECOND 48)
(room PARTED 8)        ; 1 if there are two: an `either` was read
(room BEGINS-OTHER 8)  ; the function that `other` calls
(room FACE 8)          ; SECOND while the other language is read
(def (what w) (load4 (+ w (load8 FACE 0)) 24))
(def (meaning w) (load8 (+ w (load8 FACE 0)) 32))
(def (differs w) (load8 w (+ SECOND 40)))
(def (differ! w) (store8 w (+ SECOND 40) 1))
(def (to-other w) (copy8 (+ w SECOND) w 5))
;; Who mentions whom: two words each.
(room MENTIONS (<< 1 23))
(room MENTIONED 8)
(room BY 8)            ; the word that is being defined
(rare (mentions w)
  (let (by (load8 BY 0) n (load8 MENTIONED 0))
    (if by (do (if (>= n (<< 1 23)) (wrong "too many names")) (store8 (+ MENTIONS n) 0 by) (store8 (+ MENTIONS n) 8 w) (store8 MENTIONED 0 (+ n 16))))))
(def (bound w) (load8 w 40))
(def (function-word n)
  (rec go (i 0 w (load8 WORDS 0)) (if (not w) (and (< i 4095) (go (+ i 1) (load8 (+ WORDS (* 8 (+ i 1))) 0))) (and (= (what w) 1) (= (meaning w) n)) w (go i (load8 w 0)))))
;; Names 1, 2, 3 denote a function, constant, operation. A family of n has 4 + n.
;; A plain reference to a family can inspect or bind any member.
(room LAST-OWN 8)      ; where the functions of the last own file begin: what stands in front of them names none of them, whatever numbers are in it
(room OWN-FILE 8)      ; INWARD while an own file is read, and while a function of one is written
;; During the second walk each pending definition links to the next through
;; its unused code slot. A written definition already has a row count.
(room WAITING-TO-WRITE 8)
(room WAITING-OTHER 8)   ; those of the other language come last: what nobody has asked for until then is there for that one only, and OF-OTHER says so
;; Behind those, and behind what the rooms are filled with, comes what only the other language asks of `own` files, and all of `apart` ones: no program takes it along, and few
;; runs read its texts.
(def COMES-LAST FRAMES)   ; of a function that isn't written yet
(room WAITING-LAST 8)
(room ASKED-BY 8)        ; OF-OTHER while one that is there for the other language only is written
(rare (need-body n)
  (let (f (fn n))
    (if (and (not (fn-code f)) (not (fn-count f)))
      (let (to (if (and (& (load4 f 32) INWARD) (or (load8 ASKED-BY 0) (& (load4 f 32) COMES-LAST))) WAITING-LAST (& (load4 f 32) OF-OTHER) WAITING-OTHER WAITING-TO-WRITE))
        (store4 f 32 (| (load4 f 32) (load8 ASKED-BY 0)))
        (store8 f 24 (load8 to 0)) (store8 to 0 n)))))
;; Not every call is seen in the rows: what is given to it can be anything.
(def (given-away! n) (let (f (fn n)) (store4 f 32 (| (load4 f 32) GIVEN-AWAY))))
(def (value-of! n) (let (f (fn n)) (do (need-body n) (note f VALUE) (if (not (load8 OWN-FILE 0)) (given-away! n)))))
(def (named-value w)
  (let (n (meaning w))
    (if (= (what w) 1) (value-of! n)
      (> (what w) 3) (rec go (i 0) (if (< i (- (what w) 4)) (do (value-of! (+ n i)) (go (+ i 1))))))
    n))
(def (value-name? w) (and (what w) (!= (what w) 3)))
(rare (means w a b) (do (if (what w) (wrong "this is defined twice")) (store4 w 24 a) (store1 w 29 (load8 LAYER 0)) (store8 w 32 b) (to-other w)))
(rare (means-other w a b) (if (or (!= (load4 w 24) a) (!= (load8 w 32) b)) (do (store4 (+ w SECOND) 24 a) (store8 (+ w SECOND) 32 b) (differ! w))))
(room OTHER-READ 8)    ; what `constants` read for the other language
(rare (constants)
  (let (p (text-at) v (read-constant))
    (store8 FACE 0 SECOND) (at! p) (store8 OTHER-READ 0 (read-constant)) (store8 FACE 0 0) v))

;; LAYERS. Each directory of qc is one, known by two letters, behind those it builds on. It changes its own rooms, and of a layer in front only what is `given` there:
;; a `room` it just reads. Of a layer behind it names no room, and what compiles (pr, mi, qx) no function either.
(def LAYERS "on co pr mi qx rt gr lu js wa qu ki ..")     ; ..: tests, which may all
(def LAST-LAYER 36) (room LAYER 8)       ; of the file, or of the function that is written
(room CHANGES-AT 8)    ; where in the text a `room` of another layer is named and, as far as is known, not only read
(def (layer-of path) (rec go (i 0) (if (or (= i LAST-LAYER) (= (load2 (+ LAYERS i) 8) (load2 path 0))) i (go (+ i 3)))))
(def (a-room? v) (let (at (- v (table))) (or (u< (- at SMALL-ROOMS) (- SMALL-END SMALL-ROOMS)) (u< (- at ROOMS-AT) (- VALUES-AT ROOMS-AT)))))
(def (compiles? layer) (u< (- layer 6) 9))
(def (in-reach w room)
  (let (of (load1 w 29) me (load8 LAYER 0))
    (if (and (> of me) (or room (and (compiles? me) (> of 12)))) (wrong-word w " is of a layer behind"))
    (if (and (< of me) (load1 w 30) (!= me LAST-LAYER)) (store8 CHANGES-AT 0 (- (text-at) (load8 w 16))))))
(rare (only-read) (let (p (load8 CHANGES-AT 0)) (if p (do (at! p) (wrong "a room of another layer is only read")))))

;; PIECES of text
(def (is-blank c) (and c (<= c 32)))
(def (skip-blank)
  (let (c (here))
    (if (is-blank c) (do (on 1) (skip-blank))
      (= c ';') (do (rec go () (if (and (here) (!= (here) 10)) (do (on 1) (go)))) (skip-blank))
      c)))
(def (ends c) (or (<= c 32) (= c '(') (= c ')') (= c ';') (= c '"')))
(def (read-word) (let (c (skip-blank) p (text-at)) (rec go () (if (ends (here)) (if (= p (text-at)) (wrong "a name is missing") (word p (- (text-at) p))) (do (on 1) (go))))))
(def (digit c) (u< (- c '0') 10))
(def (numeric) (or (digit (here)) (and (= (here) '-') (digit (load1 (text-at) 1)))))
(def (open) (if (= (skip-blank) '(') (on 1) (wrong "( is missing")))
(rare (close) (if (= (skip-blank) ')') (on 1) (wrong ") is missing")))
(rare (closing) (= (skip-blank) ')'))
(def (escaped c) (case c 'n' 10 't' 9 'r' 13 '0' 0 's' 255 c))   ; \s: no text has this byte, so the name of a symbol begins with it
(rare (letter) (let (c (here)) (on 1) (if (= c '\\') (let (c (here)) (on 1) (escaped c)) c)))
(room NAMED-FIRST 8)   ; 2 while a file is read that `first` brings in: what it names without a call comes before all else
;; The first walk marks likely function values for placement. A call head or a
;; bound local needs no entry for that use. Only named-value decides reachability.
(def (pass bare)
  (case (skip-blank)
    '(' (let (mark (depth)) (on 1)
      (rec go (head 1) (if (closing) (on 1) (do (pass (not head)) (go 0))))
      (forget mark))
    '"' (do (on 1) (rec go () (if (= (here) '"') (on 1) (do (letter) (go)))))
    39 (quoted)
    0 (wrong "the text ends too early")
    (let (w (read-word))
      (if (not (bound w)) (mentions w))
      (if bare (if (not (bound w)) (store4 w 28 (| (load4 w 28) 1 (load8 NAMED-FIRST 0))))
        (and (= (what w) 3) (< (bound w) LOOP))
          (case (meaning w) 100 (names skip-value) 101 (let (name (read-word)) (names skip-value) (bind name LOOP)) 0)) 0)))
(def (hex c) (if (digit c) (- c '0') (u< (- c 'a') 6) (- c 87) 99))
(def (digits base n) (let (d (hex (here))) (if (< d base) (do (on 1) (digits base (+ (* n base) d))) n)))
(def (tens-of n) (rec go (n n x 1.0) (if (= n 0) x (go (- n 1) (f* x 10.0)))))
;; A number and its kind. Floats have at most 15 digits, so one division gives the nearest one.
(room KIND-READ 8)
(def (number-read)
  (let (minus (= (here) '-'))
    (if minus (on 1))
    (store8 KIND-READ 0 INT)
    (let (hexed (and (= (here) '0') (= (load1 (text-at) 1) 'x')))
      (if hexed (on 2))
      (let (n (digits (if hexed 16 10) 0))
        (if (= (here) '.')
            (let (from (do (on 1) (text-at)) m (digits 10 n))
              (store8 KIND-READ 0 NUM)
              (let (x (f/ (float m) (num (tens-of (- (text-at) from))))) (if minus (^ (int x) (<< 1 63)) (int x))))
          minus (- 0 n)
          n)))))
;; 'c' is the number of a letter, 'word' that of a word of a language that is read: each word gets one when it is first named, in the first walk. One letter is its own.
(room TOKENS 8)
(closed (token-number p n)
  (if (= n 1) (load1 p 0)
    (let (q (own (+ n 1)) w (do (store1 q 0 39) (copy (+ q 1) p n) (word q (+ n 1))))
      (if (what w) (meaning w) (let (k (+ 128 (load8 TOKENS 0))) (do (if (> k 255) (wrong "too many names")) (store8 TOKENS 0 (- k 127)) (means w 2 k) k))))))
(closed (quoted)
  (let (p (do (on 1) (text-at)) c (letter))
    (if (= (here) 39) (do (on 1) c)
      (rec go () (if (= (here) 39) (let (k (token-number p (- (text-at) p))) (do (on 1) k)) (<= (here) 32) (wrong "this is no constant") (do (on 1) (go)))))))
;; A text is 8 bytes of length and then the bytes, here with a 0 behind them.
;; Decode in place. Import names live only in the reader. Each distinct literal is taken once.
(room LITERALS 8192)
(rare (text-into t)
  (on 1)
  (rec go (n 0)
    (if (= (here) '"') (do (on 1) (store8 t 0 n) n)
      (do (store1 (+ t n) 8 (letter)) (go (+ n 1))))))
(def (own-text) (let (n (text-into (own 0))) (own (+ n 9))))
(def (read-text)
  (let (t (take 0) n (text-into t) p (load8 (intern LITERALS 1023 (+ t 8) n) 8))
    (if (= (+ t 8) p) (take (+ n 9)) (do (clear-bytes t (+ n 8)) (- p 8)))))

;; CONSTANTS are worked out at once.
(def (constant-annotation? op) (or (u< (- op 108) 3) (= op 115)))
(def (read-constant)
  (let (c (skip-blank))
    (if (= c '(')
        (let (w (do (on 1) (read-word)) op (& (meaning w) 0xffff))
          (if (!= (what w) 3) (wrong "a constant is made with operations"))
          (if (two op)
              (rec go (a (read-constant))
                (if (closing) (wrong "a constant is made with operations"))
                (let (b (read-constant) v (if (gives? op a b) (calc op a b) (wrong "a constant has no result")))
                  (if (closing) (do (on 1) v) (go v))))
            (or (one op) (constant-annotation? op))
              (let (v (read-constant)) (close) (if (one op) (calc op v 0) v))
            (wrong "a constant is made with operations")))
      (= c '"') (int (read-text))
      (= c 39) (quoted)
      (numeric) (number-read)
      (let (w (read-word)) (if (value-name? w) (do (in-reach w (and (= (what w) 2) (a-room? (meaning w)))) (named-value w)) (wrong "this is no constant"))))))

(room STACK (<< 1 20))                       ; registers of arguments, and what names meant outside
(room STACK-AT 8)
(def (push v) (let (n (load8 STACK-AT 0)) (store8 (+ STACK (* 8 n)) 0 v) (store8 STACK-AT 0 (+ n 1)) n))
(def (pushed i) (load8 (+ STACK (* 8 i)) 0))
(def (depth) (load8 STACK-AT 0))
(def (depth! n) (store8 STACK-AT 0 n))

;; A register keeps the first kind it gets; a value that the collector must see stays one.
;; PLACES. A number that leads into the program which the interpreter goes through is a `place`. Any number may be taken for one, but a place becomes a
;; plain number only where the text says so, (int p): so whoever gets one says it, and no result of mix may call such a function.
;; RESULTS. What is printed is a `result`, and nothing becomes one: it comes from the one function that makes them, which is mix, or from who was given one.
(def (written-kind r) (said-kind (fact r)))
(def (is-place r) (= (written-kind r) TO-PLACE))
(def (made-in to k) (if (= to NONE) (register k) (= (kind to) UNWRITTEN) (kind! to k) (or (= k VAL) (= k TO-PLACE) (= (written-kind to) TO-RESULT)) (kind! to k) to))
(def (wants) (register UNWRITTEN))
(def (put-constant v k to) (put-const (made-in to k) v))
(def (put-op op a b to)
  (let (from (is-place a) both (and (u< (- op 24) 15) (is-place b)) d (made-in to (if (and (!= from both) (or (u< (- op 24) 2) (= op 30))) TO-PLACE (result op))))
    (if (or (and (or from both) (!= op 30) (u< (- op 26) 10)) (and both (= op (if from 24 25)))) (wrong "this can't be done with a place"))
    (put op d a b) d))

;; EXPRESSIONS. `to`: the register that wants the value, or NONE. `last`: 0 the value is used here, 1 it is the function's result,
;; 2 it is the result of a rec around it. Gives the register that has the value.
(room WRITTEN-FN 8)      ; the function that is written now
(room RESULT-MAKER 8)
(def (result-fits k said)
  (if (and (= k TO-PLACE) (!= said k)) (wrong "a place is given back as a plain number"))
  (if (and (= said TO-RESULT) (!= k said))
    (if (and (load8 RESULT-MAKER 0) (!= (load8 RESULT-MAKER 0) (load8 WRITTEN-FN 0))) (wrong "only mix makes a result") (store8 RESULT-MAKER 0 (load8 WRITTEN-FN 0)))))
(def (done r to last)
  (if (= last 1) (do (result-fits (written-kind r) (said-result (load8 WRITTEN-FN 0))) (put 8 0 r 0) r)
    (or (= to NONE) (= to r)) r
    (do (put 1 (made-in to (written-kind r)) r 0) to)))
(def (used) (ex NONE 0))
(rare (ex to last)
  (let (c (skip-blank) want (if (= last 1) NONE to))
    (if (= c '(') (form to last)
      (let (p (text-at) l (if (= c '"') 0 (bound (read-word))))
        (if (u< (- l 1) LOOP) (done (- l 1) to last)
          (let (v (do (at! p) (store8 KIND-READ 0 INT) (read-constant))) (done (put-constant v (load8 KIND-READ 0) want) to last)))))))

;; The rest of a list, in order; the last one gives the value.
(rare (body to last)
  (if (only) (let (r (ex to last)) (close) r) (do (used) (body to last))))
;; Is the next form the last one of its list?
(def (only) (let (p (text-at)) (if (closing) (wrong "a value is missing")) (pass 1) (let (r (closing)) (at! p) r)))

(rare (in-other to last)
  (let (p (text-at) r (do (store8 FACE 0 SECOND) (open) (store8 BEGINS-OTHER 0 (meaning (read-word))) (at! p) (ex to last))) (close) (store8 FACE 0 0) r))
(closed (form to last)
  (let (w (do (on 1) (read-word)) l (bound w) want (if (= last 1) NONE to))
    (if (u< LOOP (+ l 1)) (round (- l LOOP) last)
      (= (what w) 1) (let (n (arguments) f (fn (meaning w)))
        (if (!= n (fn-params f)) (wrong "wrong number of arguments"))
        (in-reach w 0) (only-there w n (load8 ONLY-RULES 0))
        (let (d (made-in want (let (places (fits f n) k (said-result f)) (if (and (= k TO-PLACE) (not places)) INT k))))
          (need-body (meaning w)) (put 9 d (meaning w) n)
          (put-arguments n)
          (done d to last)))
      (= (what w) 3) (let (op (& (meaning w) 0xffff))
        (if (or (< op 100) (> op 115)) (done (operation op (>> (meaning w) 16) want) to last)
          (< op 107) (let (d (if (= last 1) NONE (= to NONE) (wants) to)) (control op d last) d)
          (done (sugar op want) to last)))
      (= w (word (+ "other" 8) 5))    ; what stands in it is meant in the other language
        (in-other to last)
      (= w (word (+ "entry-of" 8) 8))
        (let (name (read-word))
          (if (< (what name) 4) (wrong "entry-of needs a family"))
          (close) (done (put-constant (meaning name) INT want) to last))
      (wrong "this is no function"))))

;; Values onto the stack, up to the end of the list; gives how many.
(rare (arguments) (rec go (n 0) (if (closing) (do (on 1) n) (do (push (used)) (go (+ n 1))))))
(def (put-arguments n)
  (let (from (- (depth) n))
    (rec go (i 0) (if (< i n) (do (put 11 (pushed (+ from i)) (if (< (+ i 1) n) (pushed (+ from i 1)) NONE) (if (< (+ i 2) n) (pushed (+ from i 2)) NONE)) (go (+ i 3)))))
    (depth! from)))
;; A place in the interpreted program becomes no number and goes to nobody unknown, who is of no family: so all that is made of it is known to mix. `rare` isn't opened, `own` is trusted.
(def (kept-place x) (if (and (is-place x) (not (load8 OWN-FILE 0)) (!= (& (fn-notes (load8 WRITTEN-FN 0)) (| RARE LATE)) RARE)) (wrong "a place would be left in a program")))
(def (kept-places n) (if n (do (kept-place (pushed (- (depth) n))) (kept-places (- n 1)))))
; Gives 1 if it gets a place.
;; A value is no plain number and a float no whole number, unless the text says so. A constant is what is wanted.
(def (fits f n)
  (rec go (i 0 places 0)
    (if (= i n) places
      (let (x (pushed (+ (- (depth) n) i)) k (said-kind (+ (fn-facts f) (* i FACT))))
        (if (not (fit x k)) (wrong "an argument has another type"))
        (go (+ i 1) (or places (and (= k TO-PLACE) (is-place x))))))))
(def (fit x wanted) (or (= (written-kind x) wanted) (and (= wanted TO-PLACE) (= (kind x) INT)) (and (= (kind x) INT) (= wanted VAL) (maker-of x 0))))
;; The newest row that writes X, if it does OP.
(def (maker-of x op) (rec go (i (- (rows) 1)) (and (>= i 0) (let (r (row i)) (if (and (= (row-d r) x) (writes (row-op r))) (if (= (row-op r) op) r 0) (go (- i 1)))))))
(def (constant-known x) (let (c (maker-of x 0)) (if c (load8 (+ POOL (* 8 (pool-place c))) 0) 0)))
(def (of-family? x)
  (let (r (maker-of x 24) n (if r (constant-known (row-a r)) 0)) (and (function-number? n) (!= (& (fn-notes (fn n)) FAMILY) 0))))

(closed (operation op n want)
  (case op
    10 (let (n (arguments) f (pushed (- (depth) n)) d (made-in want INT))
      (if (not (of-family? f)) (kept-places (- n 1)))
      (put 10 d f (- n 1))
      (put-arguments (- n 1))
      (depth! (- (depth) 1))
      d)
    (51 53) (do (close) (put-op op 0 0 want))
    12 (let (n (arguments) d (made-in want INT)) (kept-places n) (put 12 d 0 n) (put-arguments n) d)
    13 (let (k (read-constant) d (made-in want INT)) (close) (put 13 d k (>> k 16)) d)
    15 (let (r (used)) (close) (kept-place r) (put 15 0 r 0) r)
    (let (changes (load8 CHANGES-AT 0) a (used))
      (if (loads op) (let (o (do (store8 CHANGES-AT 0 changes) (offset))) (close) (memory op (made-in want (result op)) a o))
        (stores op) (let (o (offset) v (used)) (close) (if (is-place v) (wrong "a place is written as a plain number")) (memory op v a o))
        (= n 1) (do (close) (put-op op a 0 want))
        (rec go (a a b (used)) (if (closing) (do (on 1) (put-op op a b want)) (go (put-op op a b NONE) (used))))))))
;; What is added to an address: a small number stands in the row, anything else in a register (then from bit 16 on, plus 1).
(def (offset) (let (c (skip-blank) p (text-at)) (if (constant-next) (let (v (read-constant)) (if (u< v 65536) v (do (at! p) (<< (+ (used) 1) 16)))) (<< (+ (used) 1) 16))))
(def (constant-next)
  (or (numeric) (= (here) 39)
    (and (!= (here) '(') (let (p (text-at) w (read-word)) (at! p) (and (= (bound w) 0) (or (= (what w) 2) (>= (what w) 4)))))))
(def (memory op d a o) (do (if (u< o 65536) (put op d a o) (put op d (put-op 24 a (- (>> o 16) 1) NONE) 0)) d))

(def (zero) (put-constant 0 INT NONE))
(def (put-not r want) (put-op 36 r (zero) want))
(def (put-turned a to want) (let (d (made-in want INT)) (put 1 d a to) d))
(closed (sugar op want)
  (let (before (load8 REGISTERS 0) a (used))
    (if (or (< op 111) (> op 114)) (do
          (close)
          (case op 107 (put-not a want)
            ;; A number of an address and an address of a number: a word of its own (KINDS).
            115 (put-turned a AS-ADDRESS want)
            (let (k (do (kept-place a) (- op 108)))
              ;; The value was made just now for this: only its kind is said. Else it gets a register of its own.
              (if (and (= k INT) (= (kind a) INT)) (put-turned a AS-NUMBER want)
                (and (= want NONE) (>= a before)) (kind! a k)
                (let (d (made-in want k)) (put 1 d a 0) d)))))
      (let (b (used))
        (close)
        (case op
          111 (put-op 37 b a want)
          112 (put-not (put-op 37 b a NONE) want)
          113 (put-not (put-op 37 a b NONE) want)
          (put-not (put-op 36 a b NONE) want))))))

(def (control op to last)
  (case op
    100 (let (mark (depth)) (names used) (body to last) (forget mark))
    101 (repeat to last)
    102 (body to last)
    103 (read-ways NONE to last)
    104 (read-ways (used) to last)
    (joined op to last)))
(rare (bind w r) (do (push (int w)) (push (bound w)) (store8 w 40 (+ r 1))))
(rare (forget mark) (if (< mark (depth)) (do (store8 (pointer (pushed (- (depth) 2))) 40 (pushed (- (depth) 1))) (depth! (- (depth) 2)) (forget mark))))
(def (skip-value) (pass 1) 0)
(def (loop-value-in) (ex (wants) 0))
(def (names read-value)
  (open)
  (rec go (n 0)
    (if (closing) (do (on 1) n)
      (let (w (read-word) r (call read-value))
        (bind w r) (go (+ n 1))))))

;; A constant test selects its arm before names in the other arm need definitions.
;; Negative results stand for false (-1) or true (-2), other results are registers.
(def (test-input)
  (let (start (rows) regs (load8 REGISTERS 0) c (used) r (row start))
    (if (and (= (rows) (+ start 1)) (= (row-op r) O-CONST) (= (row-d r) c) (= (kind c) INT))
      (let (n (pool-place r))
        (store8 REGISTERS 0 regs) (store8 ROW-COUNT 0 start) (store8 POOL-COUNT 0 n)
        (- -1 (!= (load8 (+ POOL (* 8 n)) 0) 0)))
      c)))
(rare (skip-rest) (rec go () (if (closing) (on 1) (do (pass 1) (go)))))
;; X (= C) A X (= C) A .. E: the first way whose test is true; a case may name several C in brackets.
(def (read-ways x to last)
  (if (closing) (do (on 1) (done (put-constant 0 INT to) to last))
    (only) (do (ex to last) (close))
    (let (c (if (= x NONE) (test-input) (= (skip-blank) '(') (do (on 1) (keys x (used))) (put-op 36 x (used) NONE)))
      (if (= c -1) (do (pass 1) (read-ways x to last))
        (= c -2) (do (ex to last) (skip-rest))
        (let (i (put 2 0 c 0)) (ex to last) (other i) (read-ways x to last) (end))))))
;; (A B): either of them
(def (keys x k) (let (c (put-op 36 x k NONE)) (if (closing) (do (on 1) c) (put-op 31 c (keys x (used)) NONE))))
;; The rows `else` and `end` close what is open: OPENED says which row waits for its place.
(room OPENED 65536)
(room OPENED-COUNT 8)
(def (opened r) (let (n (load8 OPENED-COUNT 0)) (store8 (+ OPENED (* 8 n)) 0 r) (store8 OPENED-COUNT 0 (+ n 1)) r))
(def (other i) (place! (row i) (opened (put 3 0 0 0))))
(rare (end) (let (n (- (load8 OPENED-COUNT 0) 1)) (store8 OPENED-COUNT 0 n) (place! (row (load8 (+ OPENED (* 8 n)) 0)) (put 4 0 0 0))))

(def (joined op to last)
  (if (only) (do (ex to last) (close))
    (let (c (test-input) stop (= op 106) target (if (= last 1) NONE to))
      (if (< c 0)
        (if (= c (- -1 stop)) (do (skip-rest) (done (put-constant stop INT target) to last)) (joined op to last))
        (let (i (put 2 0 c 0))
          (if stop (do (done (put-constant 1 INT target) to last) (other i) (joined op to last))
            (do (joined op to last) (other i) (done (put-constant 0 INT target) to last)))
          (end))))))

;; A rec's record on the stack: the row of its loop, how many variables, their registers.
(def (repeat to last)
  (let (name (read-word) mark (depth))
    (let (n (names loop-value-in) record (push (opened (put 5 0 0 0))))
      (push n)
      (rec go (i 0) (if (< i n) (do (push (- (bound (pointer (pushed (+ mark (* 2 i))))) 1)) (go (+ i 1)))))
      (let (outside (bound name) inside (depth))
        (store8 name 40 (+ LOOP record))
        (body to (if (= last 1) 1 2))
        (store8 name 40 outside)
        (depth! record))
      (end)
      (forget mark))))
(closed (round record last)
  (if (= last 0) (wrong "a rec goes round only as the last thing"))
  (let (mark (depth) n (pushed (+ record 1)))
    ;; All new values are made before the first is written.
    (rec go (i 0) (if (< i n) (do (push (ex (wants) 0)) (go (+ i 1)))))
    (close)
    (rec go (i 0)
      (if (< i n)
        (let (to (pushed (+ record 2 i)) from (pushed (+ mark i)))
          (if (not (fit from (written-kind to))) (wrong "a variable of a rec gets another type"))
          (put 1 to from 0)
          (go (+ i 1)))))
    (depth! mark)
    (put-place 6 0 (pushed record))
    0))

;; DEFINITIONS, first walk
(rare (type w) (if (= w (word (+ "val" 8) 3)) VAL (= w (word (+ "int" 8) 3)) INT (= w (word (+ "num" 8) 3)) NUM (= w (word (+ "place" 8) 5)) TO-PLACE (= w (word (+ "result" 8) 6)) TO-RESULT NONE))
(def (takes-place n r) (if (= r n) 0 (= (said-kind (fact r)) TO-PLACE) AT-PLACE (takes-place n (+ r 1))))
(closed (declare flag)
  (do (skip-blank)
    (let (w (do (on 1) (read-word)) n (function) f (fn n) mark (depth))
      ;; Until numbering, the code field names the definition.
      (means w 1 n) (store8 f 24 w) (store8 BY 0 w)
      ;; Until write, the first four bytes of each parameter fact hold the name offset in OWN.
      (start)
      (rec go ()
        (if (closing) (on 1)
          (let (typed (= (here) '(') name (do (if typed (on 1)) (read-word))
                r (register (if typed (let (k (type (read-word))) (close) k) INT)))
            (bind name r) (store4 (fact r) 0 (- name OWN)) (go))))
      (let (n (load8 REGISTERS 0) facts (own (* n FACT)))
        (copy8 facts FACTS n) (store8 f 16 facts) (store2 f FN-ARITY n))
      (let (p (do (skip-blank) (text-at)) k (if (or (ends (here)) (only)) NONE (type (read-word))))
        (store4 f 32 (| (& flag (| CLOSED PURE-ALLOC)) (load8 OWN-FILE 0)))
        (store4 f 40 (| (& flag 0xffff) (takes-place (fn-params f) 0) (<< (if (= k NONE) (do (at! p) INT) (min k UNWRITTEN)) 8)))
        (store8 f 0 (text-at)))
      ;; Only executable rules call read-rule. Raw data and words return their terms.
      (if (>= flag RULE) (do (if (< flag ONLY-TERMS) (do (store4 f 40 (<< VAL 8)) (mentions (word (+ READS-RULE 10) 9)))) (store4 f 44 (- 0 (>> flag 40)))))
      (skip-rest)
      (store8 BY 0 0)
      (forget mark))))

(rare (brings-in room v) (let (outside (load8 room 0)) (do (skip-blank) (store8 room 0 v) (load (own-text)) (store8 room 0 outside) (close))))
;; (only (F C) BY ..): a call of F whose first argument is the constant C stands in the functions BY alone. A rule: the one before 8, F 8, C 8, where BY stands 8.
(room ONLY-RULES 8)
(rare (only-rule)
  (let (w (do (open) (read-word)) c (read-constant) l (do (close) (own 32)))
    (store8 l 0 (load8 ONLY-RULES 0)) (store8 l 8 w) (store8 l 16 c) (store8 l 24 (text-at)) (store8 ONLY-RULES 0 l) (skip-rest)))
(def (only-there w n l)
  (if l (if (and (= (load8 l 8) w) (= (load8 l 16) (constant-known (pushed (- (depth) n))))) (let (p (text-at) n (number-of-fn (load8 WRITTEN-FN 0)) is (do (at! (load8 l 24)) (stands-in? n)))
      (do (at! p) (if (not is) (wrong-word (function-word n) ": only others may do this"))))
    (only-there w n (load8 l 0)))))
(rare (stands-in? n) (and (not (closing)) (or (= (meaning (read-word)) n) (stands-in? n))))
(rare (room-read own) (let (w (read-word) n (read-constant)) (means w 2 (room-for n)) (store1 w 30 own) (close)))
(closed (define)
  (case (skip-blank)
    0 0
    (let (w (do (open) (read-word)) c (load1 (load8 w 8) 0))
      (case c
        'u' (brings-in NAMED-FIRST 0)
        'e' (let (w (read-word)) (means w 2 (read-constant)) (means-other w 2 (read-constant)) (store8 PARTED 0 1) (close))   ; either: one value for each language
        'o' (if (= (load1 (load8 w 8) 1) 'w') (do (store8 LAST-OWN 0 (made)) (brings-in OWN-FILE INWARD)) (only-rule))   ; own: use for what quench is for itself
        'r' (if (= (load1 (load8 w 8) 1) 'a') (declare RARE)     ; rare: a function whose call stands on a cold way
              (= (load1 (load8 w 8) 1) 'u') (declare (| RULE CLOSED))   ; rule: nothing that a program says makes its parser quicker
              (= (load8 w 16) 4) (room-read 1)
              (let (w (read-word) n (constants) m (load8 OTHER-READ 0) by (read-word)) (means w 2 (int (filled n by 1))) (if (load8 PARTED 0) (means-other w 2 (int (filled m by SECOND)))) (close)))
        'f' (case (load1 (load8 w 8) 1) 'o' (declare FORM) 'i' (brings-in NAMED-FIRST 2) (family))   ; first: use for a file with the names that few bits must do for
        'g' (room-read 0)
        'k' (declare FAMILY)
        't' (declare TOLD-OF)
        'l' (declare (if (= (load1 (load8 w 8) 1) 'e') LETTERS LATE))
        'b' (declare MAKES)
        'd' (if (= (load1 (load8 w 8) 1) 'a') (declare ONLY-TERMS) (= (skip-blank) '(') (declare 0) (let (w (read-word)) (means w 2 (constants)) (means-other w 2 (load8 OTHER-READ 0)) (only-read) (close)))
        'c' (declare CLOSED)
        'm' (declare (| CLOSED MOVER))
        'q' (declare (| CLOSED RARE OWN-ONLY))
        'w' (declare WORD-TERMS)          ; words: data whose texts are words of a language, each with its number
        'p' (declare (| CLOSED PURE-ALLOC))   ; pure: closed, and all it does is to make what it gives
        'a' (if (= (load1 (load8 w 8) 1) 'h') (declare (| RARE LATE))     ; ahead: open with program facts
              (= (skip-blank) 34) (brings-in OWN-FILE (| INWARD COMES-LAST))   ; apart: closed, few runs ask for it; or a file of such
              (declare (| CLOSED RARE)))
        (wrong "no def, data, words, closed, moves, quiet, pure, apart, ahead, rare, form, told, born, late, kin, family, room, given, rooms, either, use, first, only or own"))
      (define))))
;; (rule (NAME PARAMETERS) TERM ..), or `letters` for one whose texts are letters and no tokens, is a function that is written as data: where the terms stand and the frame with its names are given to the function
;; `read-rule`, which says what they do. So mix makes the code of a rule from that one definition, by the first projection of Futamura, and whoever wants to
;; do something else with a rule, as print what it reads, reads the same terms. A name that is no parameter is there from its first (= name ..) on.
;; What a rule may begin with besides a function: read-rule knows them by their first letter.
(def (form-word? w)
  (let (all (+ "= or maybe sees when if any closes " 8)) (rec go (p all q all)
    (case (load1 q 0) 0 0 ' ' (or (= w (word p (- q p))) (go (+ q 1) (+ q 1))) (go p (+ q 1))))))
;; The terms up to the end of the list, with what their list is in front. Gives where they end.
(def (terms-into at head)
  (let (end (rec go (to (+ at 8) head head) (if (closing) (do (on 1) to) (go (term-into to head) 0))))
    (store8 at 0 (term-for TERM-LIST (- end at 8) (pointer 0))) end))
(closed (term-into at head)
  (if (= (skip-blank) '(') (do (on 1) (terms-into at 1))
    (do (store8 at 0
          (if (= (here) '"') (let (t (if (load8 NUMBERED 0) (read-text) (data-text))) (term-for TERM-TOKEN (if (load8 NUMBERED 0) (token-number (+ t 8) (load8 t 0)) 0) t))
            (let (p (text-at) w (read-word) n (meaning w))
              (if (bound w) (term-for TERM-SLOT (- (bound w) 1) (pointer 0))
                (and head (form-word? w)) (let (k (load1 (load8 w 8) 0)) (do (if (= k '=') (named-next)) (term-for TERM-FORM k (pointer 0))))
                (and head (= (what w) 1)) (do (need-body n) (given-away! n) (term-for TERM-FUNCTION n (pointer 0)))
                (term-for TERM-NUMBER (do (at! p) (read-constant)) (pointer 0))))))
        (+ at 8))))
;; A text of data lies behind the terms, from the end down, and isn't in the image either: what of it is needed there qx puts into a room.
(def (data-text)
  (let (mark (load8 OWN-AT 0) t (own-text) n (+ (load8 t 0) 9) taken (align8 (+ (load8 DATA-TEXTS 0) n)) to (+ (table) (- ROOMS-AT taken)))
    (do (if (> taken DATA-SIZE) (wrong "too many names")) (store8 DATA-TEXTS 0 taken) (copy to t n) (store8 OWN-AT 0 mark) to)))
(room DATA-TEXTS 8)
(def (named-next) (let (p (text-at) name (read-word)) (do (if (not (bound name)) (bind name (register INT))) (at! p))))
;; Its body: the terms, the frame, and then it reads on in a text of ours. (data (NAME) TERM ..) has the address of its terms as its value: it is a table
;; for what qx fills before a program exists. No terms get into the image.
(def READS-RULE (+ "at frame (read-rule at frame letters)) at)" 8))
(room NUMBERED 8)   ; its texts are words
(room DATA 8)    ; how much room the terms take
(def (rule-body f params)
  (let (data (+ (table) (- ROOMS-AT (* 2 DATA-SIZE)) (load8 DATA 0)) end (do (store8 NUMBERED 0 (!= (load4 f 44) 0xfffffffd)) (terms-into data 0)) at (put-constant (int data) INT NONE) frame (put-op 52 (put-constant (max (load8 REGISTERS 0) 1) INT NONE) 0 NONE))
    (store8 DATA 0 (+ (load8 DATA 0) (- end data))) (if (> (load8 DATA 0) DATA-SIZE) (wrong "too many names"))
    (rec go (i 0) (if (< i params) (do (put 23 i frame (* 8 i)) (go (+ i 1)))))
    (at! READS-RULE) (bind (read-word) at) (bind (read-word) frame)
    (bind (word (+ READS-RULE 29) 7) (put-constant (= (load4 f 44) 0xfffffffe) INT NONE))
    (if (= (fn-result f) INT) (at! (+ READS-RULE 38)))))
;; (family NAME F n) gives n consecutive functions. Save the source name and
;; the first argument k in place of rows and constants until F is numbered.
(def (family)
  (let (w (read-word) source (read-word) n (constants))
    (means w (+ n 4) (made)) (means-other w (+ (load8 OTHER-READ 0) 4) (made))
    (store8 BY 0 w) (mentions source) (store8 BY 0 0)
    (close) (members w source n)))
(def (members w source n)
  (let (whole (fn (meaning source)))
    (rec go (k 0)
      (if (< k n) (let (f (fn (function)))
        (store8 f 0 source) (store8 f 8 k) (store8 f 24 w)
        (store2 f FN-ARITY (- (fn-params whole) 1)) (store4 f 40 (| (fn-notes whole) MEMBER)) (if (= k 0) (user-note f ELDEST))
        (go (+ k 1)))))))
;; From here on a name that differs means one function, or family, for each language.
(closed (languages-parted)
  (rec go ()
    (if (rec each (p 0 any 0)
          (if (= p (load8 MENTIONED 0)) any
            (let (by (load8 (+ MENTIONS p) 0))
              (each (+ p 16) (if (and (differs (load8 (+ MENTIONS p) 8)) (not (differs by))) (do (differ! by) 1) any)))))
      (go)))
  (rec each (n FIRST-OWN end (made))
    (if (< n end)
      (let (f (fn n) w (fn-code f) other (+ w SECOND))
        (if (differs w)
          (if (= (what w) 1) (let (o (function)) (do (if (& (fn-notes f) FORM) (wrong-word w " is a form, but there for each language"))   ; facts tell values by the one number of their form
              (copy8 (fn o) f (/ FN 8)) (to-other w) (store8 (fn o) 24 other) (store8 other 32 o) (store4 (fn o) 32 (| (load4 (fn o) 32) OF-OTHER))))
            (= (meaning w) n) (do (store4 other 28 (load4 w 28)) (store8 other 32 (made)) (members other (fn-rows f) (- (load4 other 24) 4))
                                  (rec go (m (load8 other 32)) (if (< m (made)) (do (store4 (fn m) 32 (| (load4 (fn m) 32) OF-OTHER)) (go (+ m 1))))))))
        (each (+ n 1) end)))))
(def (member f k)
  (let (of (meaning (fn-rows f)) whole (fn of) n (fn-params f))
    (start)
    (rec go (i 1) (if (<= i n) (do (register (said-kind (+ (fn-facts whole) (* i FACT)))) (go (+ i 1)))))
    (push (put-constant k INT NONE))
    (rec go (i 0) (if (< i n) (do (push i) (go (+ i 1)))))
    (let (d (register (fn-result whole)))
      (need-body of) (put 9 d of (+ n 1))
      (put-arguments (+ n 1))
      (put 8 0 d 0))
    (finish f 1)))
;; Every run uses what doesn't only compile: its small rooms share the page of the first records, and the first larger one of the runtime, the roots, begins
;; at the end of that page, as few of them are ever used. Large rooms start at 512 MiB so code can name the others in four bytes.
(def RUNTIME 15)
(def SMALL-MOST 384)
(def ROOTS-FROM 3584)
(def SMALL-MED (<< 1 20))
(def LARGE-ROOMS (<< 1 29))
(given ROOMS 48)
(def (roomed n)
  (let (size (if (<= n 1024) (& (+ n 7) -8) (& (+ n 15) -16)) of (load8 LAYER 0)
        cursor (if (and (not (compiles? of)) (<= size SMALL-MOST) (<= (+ (load8 ROOMS 8) size) ROOTS-FROM)) 8
                 (and (= of RUNTIME) (<= (+ (load8 ROOMS 24) size) SMALL-END)) 24
                 (and (<= size 1024) (<= (+ (load8 ROOMS 40) size) SMALL-END)) 40
                 (and (<= size 16384) (<= (+ (load8 ROOMS 32) size) SMALL-MED)) 32
                 (< size (<< 1 24)) 16 0)
        at (load8 ROOMS cursor))
    (if (or (u< size n) (u< (- (if cursor LARGE-ROOMS (- VALUES-AT ROOMS-AT)) at) size)) (wrong "rooms exceed their arena"))
    (store8 ROOMS cursor (+ at size))
    (+ (table) (case cursor (8 24) 0 ROOMS-AT) at)))

;; "a.qc" is read from qc/a.qc, once.
(closed (load name)
  (let (f (intern FILES 1023 (+ name 8) (load8 name 0)))
    (if (load8 f 24) 0
      (let (path (own (+ 4 (load8 name 0))) back (text-at) layer (load8 LAYER 0))
        (store4 path 0 0x2f6371)
        (copy (+ path 3) (+ name 8) (load8 name 0))
        (let (fd (sys 2 path 0 0) text (own 0) n (if (< fd 0) (do (say path (+ 3 (load8 name 0))) (wrong "this file can't be opened")) (sys 0 fd text (<< 1 24))))
          (sys 3 fd)
          (own (& (+ n 16) -8))
          (store8 f 24 text) (store8 f 32 (+ text n))
          (store8 f 40 (load8 LAST-FILE 0)) (store8 LAST-FILE 0 f)
          (at! text) (store8 LAYER 0 (layer-of (+ name 8))) (store8 f 48 (load8 LAYER 0))
          (define)
          (at! back) (store8 LAYER 0 layer))))))

;; Second walk: the rows of function n.
(closed (write n)
  (let (f (fn n) facts (fn-facts f) params (fn-params f) mark (depth))
    (start)
    (store8 OWN-FILE 0 (& (load4 f 32) INWARD)) (store8 WRITTEN-FN 0 f)
    (rec go (i 0)
      (if (< i params)
        (let (p (+ facts (* i FACT)))
          (bind (+ OWN (load4 p 0)) (register (said-kind p)))
          (go (+ i 1)))))
    (at! (load8 f 0)) (store8 LAYER 0 (load8 (file-here) 48))
    (if (rule? f) (rule-body f params))
    (if (closing) (done (zero) NONE 1) (body NONE 1))
    (only-read) (forget mark)
    (finish f 1)))

;; A row or a step has few bits for the function it names. So those that a `first` file names come first, then those that are named without a call, and behind them the families and
;; forms that neither take nor give a value of the language, as no step names those; those of files that others can't name last, as rows that a user
;; program opens call none of them, and of these those last that are only called, as their records say nothing to anyone. The partial page of likely entries goes to the end so new
;; functions share it. Never split a family or form. A constant that already used a function number pins the original order.
(def (rank-of n)
  (let (f (fn n) named (load1 (fn-code f) 28) family (& (fn-notes f) FAMILY) grouped (or (part? n) family))
    (if (and (& (load4 f 32) INWARD) (not grouped) (not (& named 2))) (if (= (load1 (fn-code f) 29) LAST-LAYER) 6 named 4 5)
      (not (or named grouped)) 3
      (and (or family (< (form-part n) 3))
           (not (and (fn-facts f) (or (= (fn-result f) VAL) (rec go (i 0) (and (< i (fn-params f)) (or (= (fact-kind (+ (fn-facts f) (* i FACT))) VAL) (go (+ i 1))))))))) 2
      (& named 2) 0
      1)))
;; From NEXT on stand those of rank WANT, in the order of OLD.
(def (ranked want old next)
  (rec go (f old next next)
    (if (>= f (+ old (* FN (- (made) FIRST-OWN)))) next
      (= (load1 (fn-code f) 28) want) (do (copy8 (fn next) f (/ FN 8)) (go (+ f FN) (+ next 1)))
      (go (+ f FN) next))))
(def STEP-NUMBERS 2048)   ; STEPS-NEXT: numbers for what qx makes of each step (qx/build.qc): the next, and where they end
(closed (number-functions)
  (let (mark (load8 OWN-AT 0) all (* FN (- (made) FIRST-OWN)) old (own all))
    (if (not (rec go (n FIRST-OWN used 0) (if (= n (made)) used (let (f (fn n)) (do (store1 (fn-code f) 28 (rank-of n)) (go (+ n 1) (| used (& (fn-notes f) VALUE))))))))
      (let (next (do (copy old (fn FIRST-OWN) all) (ranked 2 old (ranked 1 old (ranked 0 old FIRST-OWN))))
            cut (& next (- 0 (/ SMALL-END FN)))
            split (if (or (<= cut FIRST-OWN) (= cut next) (& (fn-notes (fn cut)) FAMILY) (< (form-part cut) 3)) next cut)
            tail (* FN (- next split)) kept (own tail))
        (copy kept (fn split) tail)
        ;; Behind a gap come those of files outside qc, as the copied interpreter: nobody asks for their records, so a user program gets their numbers (qx/shared.qc, image-header).
        (let (at (ranked 5 old (ranked 4 old (ranked 3 old split))) last (+ at (/ tail FN)) from (+ last STEP-NUMBERS) end (ranked 6 old from))
          (copy (fn at) kept tail) (clear-bytes (fn last) (* FN STEP-NUMBERS))
          (store8 STEPS-NEXT 0 last) (store8 STEPS-NEXT 8 from) (store8 (fn 0) 0 end))))
    (store8 OWN-AT 0 mark))
  ;; Append the form numbers as one literal while assigning final numbers.
  (let (t (take 8))
    (rec go (n FIRST-OWN)
      (if (< n (made)) (let (f (fn n) w (fn-code f)) (if (= w 0) (go (+ n 1)) (do
        (if (load8 WITH-BLOCKS 0)
          (do (record-cost 10 n (load8 w 16) 0 0) (trace-bytes (load8 w 8) (load8 w 16))))
        (if (& (fn-notes f) FORM) (store8 (take 8) 0 n))
        (if (or (= (load4 w 24) 1) (= (fn-constants f) 0)) (do (store8 w 32 n) (if (not (or (& (load4 f 32) OF-OTHER) (differs w))) (to-other w))))
        (store8 f 24 0)
        (if (or (part? n) (& (fn-notes f) (| VALUE FAMILY))) (need-body n))
        (go (+ n 1)))))))
    (store8 t 0 (- (take 8) (+ t 8)))
    (if (load8 t 0) (store8 (fn 0) 32 (- (+ t 8) (table))))))

;; In the order of the text, so that one may read what an earlier one has filled.
;; The library of each language begins with a page: a run reads that of its own only.
(def (cut-here) (let (n (load8 CUTS 0) at (take 0)) (do (take (- (pages at) at)) (store8 CUTS 0 (+ n 1)) (store8 (nth CUTS (+ n 1)) 0 (take 0)))))
(def (rooms-filled l)
  (if l (do (rooms-filled (load8 l 0))
            (if (= (load8 l 32) 0)
              (do (if (= (load8 l 8) (word (+ "build-library" 8) 13)) (cut-here))
                  (apply-one (meaning (+ (load8 l 8) (& (load8 l 24) SECOND))) (load8 l 16)))))))
(def (cold-rooms-filled l)
  (if l (do (cold-rooms-filled (load8 l 0))
            (let (n (load8 l 32))
              (if n (let (p (take (+ n 8)))
                      (do (store8 (load8 l 16) 0 p)
                          (apply-one (meaning (+ (load8 l 8) (& (load8 l 24) SECOND))) p))))))))
(def (fill-cold-rooms) (cold-rooms-filled (load8 BUILDERS 0)))

;; Reads the program that starts in file NAME (a text) and everything it uses. Gives the number of its main.
(closed (read name)
  (program (pointer PROGRAM-AT))
  (store8 ROOMS 0 LARGE-ROOMS) (store8 ROOMS 16 SMALL-MED) (store8 ROOMS 8 SMALL-ROOMS) (store8 ROOMS 24 ROOTS-FROM) (store8 ROOMS 32 SMALL-END)
  (at! (+ NAMES 8))
  (rec go () (if (skip-blank) (let (w (read-word) n (do (skip-blank) (number-read)) k (do (skip-blank) (number-read))) (store8 w 24 3) (store8 w 32 (+ n (<< k 16))) (to-other w) (go))))
  (load name)
  (store8 WAITING-TO-WRITE 0 -1) (store8 WAITING-OTHER 0 -1) (store8 WAITING-LAST 0 -1)
  (languages-parted)
  (number-functions)
  (let (w (word (+ "main" 8) 4)) (if (= (what w) 1) (need-body (meaning w)) (wrong "no main")))
  (rec go (l (load8 BUILDERS 0))
    (if l (let (w (load8 l 8))
      (if (or (!= (what w) 1) (!= (fn-params (fn (meaning w))) 1)) (wrong "room needs a unary initializer"))
      (if (and (differs w) (not (load8 l 24))) (wrong-word w " differs by language: write rooms for what it fills"))
      (need-body (meaning (+ w (& (load8 l 24) SECOND)))) (go (load8 l 0)))))
  (let (w (word (+ "AT-HAND" 8) 7)) (if (= (what w) 2) (store8 (fn 0) 24 (meaning w))))
  (rec go (filled 0)
    (let (from (if (> (load8 WAITING-TO-WRITE 0) 0) WAITING-TO-WRITE (> (load8 WAITING-OTHER 0) 0) WAITING-OTHER WAITING-LAST) n (load8 from 0)
          filled (if (and (= from WAITING-LAST) (not filled)) (do (rooms-filled (load8 BUILDERS 0)) 1) filled))
      (if (> n 0) (let (f (fn n))
        (store8 from 0 (fn-code f)) (store8 ASKED-BY 0 (& (load4 f 32) OF-OTHER))
        (store8 FACE 0 (if (& (load4 f 32) OF-OTHER) SECOND 0))
        (if (= (& (fn-notes f) MEMBER) MEMBER) (member f (fn-constants f)) (write n))
        (store8 FACE 0 0) (store8 f 24 0) (go filled)))))
  (rec go (n FIRST-OWN)
    (if (< n (made)) (do (if (not (fn-count (fn n))) (gone-rows (fn n))) (go (+ n 1)))))
  (meaning (word (+ "main" 8) 4)))
