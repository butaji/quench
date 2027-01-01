;; A TEXT THAT TELLS. Who names `debug` may ask where the program is, who called whom and what a local holds. Then the rows themselves write it down, so that
;; it is the same whoever runs them, and no other text pays for it: each function makes a frame that leads to all its locals, which are in cells, and in front
;; of each row that calls or may fail stands one that writes the place. What a place means the parser writes into tables (ABOUT).
(def R-TOLD (+ R-METHODS 16))       ; 0, or the block of all that is told
(def T-FRAME 8) (def T-LIST 16) (def T-REGISTRY 24) (def T-SINCE 32) (def T-MASK 40) (def T-COUNT 48) (def T-LEFT 56) (def T-ASIDE 64)
(def T-WORDS 8)
(def (telling?) (and (not JS) (block-on B-TOLD) (!= (loadv ROOTS R-TOLD) 0)))
;; Each coroutine has a block of its own, with the same list and registry.
(def (told-block (list val) (registry val)) val
  (let (b (word-block K-VALS T-WORDS)) (do (store8 b T-LIST list) (store8 b T-REGISTRY registry) (store8 b T-MASK (int-word 0)) b)))
(def (told-word n) val (loadv (loadv ROOTS R-TOLD) n))
(def (told-word! n (v val)) (store8 (loadv ROOTS R-TOLD) n v))

;; ABOUT a function, one block: its text, as given and as shown, its first and last line, how many parameters, `...` or not; the names of its upvalues; then by
;; place its line, what the operands or the function called are named there, and the operation if it is no call; how many places; and of its locals, four each:
;; the name, and the last place before and in its life. Each closure leads to it by a word behind its upvalues.
(def D-SOURCE 8) (def D-SHOWN 16) (def D-FIRST 24) (def D-LAST 32) (def D-PARAMS 40) (def D-DOTS 48) (def D-UPS 56)
(def D-LINES 64) (def D-NAMES 72) (def D-OTHERS 80) (def D-OPS 88) (def D-PLACES 96) (def D-LOCALS 104) (def D-SLOTS 112)
(def D-GONE 120) (def D-TEXT 128) (def D-FN 136)      ; the first slot that nobody has emptied; the whole text, the number of the function, and how many of its text are in front of it
(def D-ORDER 144) (def D-WORDS 18)
(def L-NAME 0) (def L-FROM 1) (def L-TO 2)
(def (about-at (d val) which i) val (raw-get (loadv d which) (int-word i)))
(def (about-at! (d val) which i (v val)) (raw-set (loadv d which) (int-word i) v))
(def (about-count (d val) which) (int-of (loadv d which)))
(def (about-here) val (raw-get (told-word T-LIST) (int-word (g F-ABOUT))))
(def (told-about (i val)) val (raw-get (told-word T-LIST) i))
;; WHERE IT IS: a frame is one block too, and behind these words stand its locals.
(def FR-ABOUT 8) (def FR-SELF 16) (def FR-PARENT 24) (def FR-PLACE 32) (def FR-CALLED 40) (def FR-HOW 48) (def FR-REST 56) (def FR-ARGS 64) (def FR-GAVE 72) (def FR-GUARDED 80)   ; the last: what of the library the one that it has called calls itself
(def FR-WORDS 10)
(def BY-TAIL 1) (def BY-HOOK 2) (def BY-COLLECTOR 3)
(def (local-word slot) (* 8 (+ FR-WORDS slot)))

;; Names that say something of the whole text, which is then read once more.
(def TELLS 1)          ; it asks where it is, or for the text of a function
(def LETS-GO 2)        ; it can see when a value dies, so none may be held for nothing
(room REMARKS 32)       ; what is met, what is known, and the two names for the first
(def (remarkable) (do (store8 REMARKS 16 (name-of "debug")) (store8 REMARKS 24 (name-of "dump"))))
(rare (named-here (name val))
  (if (not JS)
    (let (met (| (if (or (= name (loadv REMARKS 16)) (= name (loadv REMARKS 24))) TELLS 0) (if (asks-collector?) LETS-GO 0)))
      (if (& met (^ (load8 REMARKS 8) -1)) (do (store8 REMARKS 0 (| (load8 REMARKS 0) met)) (s LEARNED 1)) 0))))
(def (text-known)
  (let (all (| (load8 REMARKS 0) (load8 REMARKS 8) (if (asks-collector?) LETS-GO 0)))
    (do (store8 REMARKS 0 0) (store8 REMARKS 8 all)
        (if (and (& all TELLS) (= (loadv ROOTS R-TOLD) 0))
          (do (only-at-run) (store8 ROOTS R-TOLD (told-block (new-table) (new-table))))))))
;; Function F is called by one of the library, for the program's frame: if it belongs to the library too, what goes wrong is its fault. Gives who was before.
(def (guards (f val)) val
  (let (fr (if (telling?) (told-word T-FRAME) (val 0)))
    (if (= fr 0) fr (let (was (loadv fr FR-GUARDED)) (do (store8 fr FR-GUARDED f) was)))))
;; A statement is over: what it held and nobody needs is let go. Only who runs the rows needs this.
(def (nothing-held)
  (let (from (g F-FREE) to (g F-PEAK))
    (do (s F-PEAK from)
        (if (and (& (load8 REMARKS 8) LETS-GO) (< from to))
          (do (rec go (r from) (if (< r to) (do (pool-put r (val 0) 1) (go (+ r 1)))))
              (if (telling?) (slots-empty from))))
        (s F-STATEMENT (row-count)))))
(room AT-LINE 8)       ; the line of the sign or the bracket that is being read, for the row that it ends in
(def (sign-line line) (store8 AT-LINE 0 line))
(room PLACED-LINE 8)   ; that of the last place, if all come by it: each line that is reached has one
(def (told-line line) (if (and (telling?) (!= line (load8 PLACED-LINE 0))) (told-place line (g F-FRAME-AT) -1 -1 0)))
(def (behind-sign) (if (telling?) (s LAST-LINE (g LINE))))      ; what is on the left of a sign is fetched when that has been read
(def (told-end-line) (told-line (g LAST-LINE)))

(rare (told-function first)
  (let (d (word-block K-VALS D-WORDS) n (+ (load8 TOLD-COUNT 0) 1))
    (do
      (raw-set (told-word T-LIST) (int-word n) d) (store8 TOLD-COUNT 0 n) (s F-ABOUT n)
      (if (not first) (store8 TEXT-TOLD 0 n)) (store8 d D-ORDER (int-word (- n (load8 TEXT-TOLD 0))))
      (store8 d D-TEXT (if first (loadv (told-about (int-word (load8 TEXT-TOLD 0))) D-TEXT) (str-of (- (g END) (load8 TOLD-LENGTH 0)) (load8 TOLD-LENGTH 0)))) (store8 PLACED-LINE 0 0)
      (store8 d D-SOURCE (loadv ROOTS R-CHUNK)) (store8 d D-SHOWN (chunk-name (loadv ROOTS R-CHUNK))) (store8 d D-FIRST (int-word first))
      (store8 d D-PARAMS (int-word 0)) (store8 d D-PLACES (int-word 0)) (store8 d D-SLOTS (int-word 0))
      (rec go (w D-UPS) (if (<= w D-LOCALS) (do (if (!= w D-PLACES) (store8 d w (new-table))) (go (+ w 8))))))))
(room TOLD-COUNT 8)
(room TEXT-TOLD 8)     ; the number of the first of this text, which is the text itself
(room TOLD-LENGTH 8)
;; Behind the registers that the caller fills come two: the frame, and the number of the place.
(rare (told-start params many)
  (let (d (about-here) fr (reserve 2))
    (do (s F-FRAME-AT fr) (store8 d D-PARAMS (int-word params)) (store8 d D-DOTS (val (if many TRUE FALSE))) (emit told-begins fr 0 many))))
(rare (told-over)
  (let (d (about-here) ups (loadv d D-UPS))
    (do (store8 PLACED-LINE 0 0) (store8 d D-LAST (int-word (if (= (loadv d D-FIRST) (int-word 0)) 0 (g LAST-LINE))))
        (rec go (k 0) (if (< k (g F-UPS)) (do (raw-set ups (int-word (+ k 1)) (if (load8 STRIPS 0) (str-text "(no name)") (loadv (local (load4 (capture-at (g F-UPVALUES) k) 0)) 0))) (go (+ k 1))))))))

(rare (told-place line called a b op)
  (let (d (about-here) n (+ (about-count d D-PLACES) 1) fr (g F-FRAME-AT))
    (do
      (store8 PLACED-LINE 0 line) (store8 d D-PLACES (int-word n)) (about-at! d D-LINES n (int-word (if (load8 STRIPS 0) -1 line)))
      (if op (about-at! d D-OPS n (int-word op)))
      (told-operand d D-NAMES n a) (told-operand d D-OTHERS n b)
      (pool-put (+ fr 1) (int-word n) 1) (emit tells-place called fr (+ fr 1)))))
(def (told-operand (d val) which n r) (if (and (>= r 0) (= (load8 STRIPS 0) 0)) (let (name (register-name r (row-count))) (if (!= name 0) (about-at! d which n name)))))
;; Rows that may fail, or call what a metatable says.
(def (may-fail? op)
  (and (>= op FIRST-OWN)
    (or (u< (- op lua-add) (+ (- lua-len lua-add) 1)) (case op (lua-eq lua-ne lua-lt lua-le lua-index lua-set-index lua-for-first lua-for-last lua-each lua-open-var lua-close-vars) 1 0))))
(def (told-row op d a b)
  (if (telling?)
    (if (may-fail? op)
          (told-place (if (and (load8 AT-LINE 0) (case op (lua-index lua-set-index lua-open-var lua-close-vars) 0 1)) (load8 AT-LINE 0) (g LAST-LINE))
                      (g F-FRAME-AT) (if (= op lua-close-vars) -1 a) (case op (lua-set-index lua-index lua-len lua-unm lua-bnot lua-open-var lua-close-vars) -1 b) op)
      (case op (O-END O-ELSE O-LOOP) 1 0) (store8 PLACED-LINE 0 0)
      (case op (lua-table lua-closure O-LEAVE) 1 0) (told-end-line))))
;; The call of argument FROM with the N behind it, or with one list of ALL. What an operation has made and waits for this one can be seen, and set, as a local without a name.
(rare (told-call from n all)
  (if (telling?)
    (let (f (arg from) fr (g F-FRAME-AT) d (about-here) free (g F-FREE) before (loadv d D-PLACES))
      (do
        (store8 HELD-BACK 0 (about-count d D-SLOTS))
        (rec go (r (if (load8 WAITING-IN 0) (load8 WAITING-IN 0) (g F-FRESH))) (if (< r (if (load8 WAITING-IN 0) (load8 WAITING-IN 8) free)) (do (if (made-value? r) (let (c (do (s F-FREE (g F-PEAK)) (reg))) (do (emit lua-cell c r 0) (told-slot (name-of "(temporary)") c before) (store2 (+ HELD-BACK (* 2 (& (about-count d D-SLOTS) 255))) 16 r) (s F-FREE free)))) (go (+ r 1)))))
        (store8 HELD-BACK 8 (about-count d D-SLOTS))
        (told-place (load8 AT-LINE 0) f f -1 0) (store8 METHOD-ROW 0 0)
        (temporaries-gone)
        (rec go (i 1) (if (<= i (if all 1 n)) (do (emit told-arg (+ fr 1) fr (arg (+ from i))) (go (+ i 1)))))
        (emit told-given (+ fr 1) fr 0)))))
(room WAITING-IN 16)     ; the registers that may hold such values, if a chunk says so (chunk.qc)
(room HELD-BACK 528)     ; the last slot before those of values that wait, the last of them, and the register of each
(def (made-value? r)
  (rec go (i (row-count))
    (and (> i (g F-STATEMENT)) (let (q (row-of (- i 1)) op (row-op q))
      (if (or (!= (row-d q) r) (not (writes op))) (go (- i 1)) (and (>= op FIRST-OWN) (or (= op lua-index) (u< (- op lua-add) (+ (- lua-len lua-add) 1)))))))))
(def (temporaries-gone)
  (let (d (about-here) p (loadv d D-PLACES)) (rec go (k (load8 HELD-BACK 0)) (if (< k (load8 HELD-BACK 8)) (do (raw-set (loadv d D-LOCALS) (int-word (+ (* 4 (+ k 1)) L-TO)) p) (go (+ k 1)))))))
;; It is back, with what is in register R.
(rare (told-gave r)
  (if (telling?)
    (let (fr (g F-FRAME-AT))
      (do (emit told-results (+ fr 1) fr r)
          (rec go (k (load8 HELD-BACK 0))
            (if (< k (load8 HELD-BACK 8)) (let (to (load2 (+ HELD-BACK (* 2 (& (+ k 1) 255))) 16)) (do (emit O-LOADV (+ fr 1) fr (local-word (+ k 1))) (emit O-LOADV to (+ fr 1) 8) (go (+ k 1))))))
          (store8 HELD-BACK 8 0))))
  r)

;; What the rows in front of row I say that register R holds: `global 'x'`, `local 'x'`, `method 'x'`, `field 'x'`, `upvalue 'x'` or `constant 'x'`. Nil if it is nothing with a name.
(room METHOD-ROW 8)
(def (kind-and-name kind (name val)) val (str-join (str-text kind) (str-join (str-text " '") (str-join name (str-text "'")))))
(closed (register-name r i) val (name-held r i 0))
;; INSIDE: in how many branches that are over by then. What is written there need not be what it holds.
(closed (name-held r i inside) val
  (if (= i 0) (val 0)
    (let (i (- i 1) q (row-of i) op (row-op q))
      (if (= op O-END) (name-held r i (+ inside 1))
        (or (= op O-IF) (= op O-LOOP)) (name-held r i (max 0 (- inside 1)))
        (and (= op O-STORE8) (= (row-a q) r) (= (row-b q) 8) (not inside)) (name-held (row-d q) i 0)      ; a cell without a name of its own
        (or (!= (row-d q) r) (not (writes op)) (= op tells-place) (and (= op O-LOADV) (= (row-a q) (+ (g F-FRAME-AT) 1)))) (name-held r i inside)      ; or it only comes back from the frame
        inside (val 0)
        (= op O-CONST) (let (v (loadv (pool-slot q) 0)) (if (str? v) (kind-and-name "constant" v) (val 0)))
        (= op O-MOVE) (name-held (row-a q) i 0)
        (= op lua-index)
          (let (k (key-of-row (row-b q) i))
            (if (= k 0) k (kind-and-name (if (= (+ i 1 (g F-ROWS)) (load8 METHOD-ROW 0)) "method" (globals-register? (row-a q) i) "global" "field") k)))
        (!= op O-LOADV) (val 0)
        (= (row-a q) 0) (kind-and-name "upvalue" (upvalue-name (row-b q)))
        (let (n (named-cell (row-a q))) (if (= n 0) (name-held (row-a q) i 0) (kind-and-name "local" n)))))))
(def (key-of-row r i) val
  (rec go (i i) (if (= i 0) (val 0) (let (q (row-of (- i 1))) (if (or (!= (row-d q) r) (not (writes (row-op q)))) (go (- i 1)) (= (row-op q) O-CONST) (let (v (loadv (pool-slot q) 0)) (if (str? v) v (val 0))) (val 0))))))
(def (upvalue-name at) val (loadv (local (load4 (capture-at (g F-UPVALUES) (>> (- at 16) 3)) 0)) 0))
(def (named-cell r) val (rec go (i (g LOCAL-TOP)) (if (<= i (g F-LOCALS)) (val 0) (= (load2 (local (- i 1)) 12) r) (loadv (local (- i 1)) 0) (go (- i 1)))))
(def (globals-register? r i)
  (let (name (loadv (local 0) 0))
    (rec go (i i) (and i (let (q (row-of (- i 1)) op (row-op q)) (if (or (!= (row-d q) r) (not (writes op))) (go (- i 1)) (= op O-LOADV) (= (if (= (row-a q) 0) (upvalue-name (row-b q)) (named-cell (row-a q))) name) 0))))))

;; A local that is born gets the next word of the frame, and with it its entry. So do the values that a loop keeps for itself.
(rare (told-slot (name val) cell (from val))
  (let (d (about-here) n (+ (about-count d D-SLOTS) 1) e (* 4 n) l (loadv d D-LOCALS))
    (if (< n 8000)
      (do (store8 d D-SLOTS (int-word n)) (raw-set l (int-word (+ e L-NAME)) (if (load8 STRIPS 0) (name-of "(temporary)") name)) (raw-set l (int-word (+ e L-FROM)) from)
          (emit O-STORE8 cell (g F-FRAME-AT) (local-word n))))))
(def (told-local i) (told-slot (loadv (local i) 0) (load2 (local i) 12) (loadv (about-here) D-PLACES)))
(rare (told-state r) (if (telling?) (let (free (g F-FREE) c (reg)) (do (emit lua-cell c r 0) (told-slot (name-of LOOP-STATE) c (loadv (about-here) D-PLACES)) (s F-FREE free)))))
(def LOOP-STATE "(for state)")
(rare (states-gone n) (if (and n (telling?)) (do (told-gone (name-of LOOP-STATE)) (states-gone (- n 1)))))
(rare (told-gone (name val))
  (let (d (about-here) l (loadv d D-LOCALS) name (if (load8 STRIPS 0) (name-of "(temporary)") name))
    (rec go (n (about-count d D-SLOTS))
      (if n (if (and (= (raw-get l (int-word (+ (* 4 n) L-TO))) 0) (= (raw-get l (int-word (+ (* 4 n) L-NAME))) name))
                (do (raw-set l (int-word (+ (* 4 n) L-TO)) (loadv d D-PLACES)) (if (or (= (loadv d D-GONE) 0) (> (int-of (loadv d D-GONE)) n)) (store8 d D-GONE (int-word n))))
                (go (- n 1)))))))
;; Register NONE holds nil: so do the words of the locals that are gone.
(def (slots-empty none)
  (let (d (about-here) from (loadv d D-GONE) l (loadv d D-LOCALS))
    (if (!= from 0)
      (do (store8 d D-GONE (val 0))
          (rec go (n (int-of from)) (if (<= n (about-count d D-SLOTS)) (do (if (!= (raw-get l (int-word (+ (* 4 n) L-TO))) 0) (emit O-STORE8 none (g F-FRAME-AT) (local-word n))) (go (+ n 1)))))))))
(room STRIPS 8)        ; the text is read for a function without all that is told of it
;; A function that is left. If a call is the last it does, the frame goes before that.
(rare (told-return r)
  (let (at (if (and (= (e-kind) X-CALL) (= (e-b) r)) (e-a) -1) end (row-count) fr (g F-FRAME-AT))
    (if (and (>= at 0) (= (+ at (row-width (row-of at))) end))
      (do (emit told-tail 0 0 0) (rec go (i end) (if (> i at) (do (copy8 (row-of i) (row-of (- i 1)) 1) (go (- i 1))))) (row! (row-of at) told-tail (+ fr 1) fr 0))
      (do (if (not (returned?)) (told-end-line)) (emit told-ends (+ fr 1) fr r)))))
