;; LEAVING. What an operation does when its values aren't the usual ones isn't in the code made while the program runs: there the interpreter goes on, in the
;; innermost function from the row of that operation, then in each one around it from behind its call. So ways never meet again and no fact is lost.
;; A row where one of them has happened once keeps this one when it is compiled again. In all other rare cases it is still left.
;; Where code made while the program runs is left: how many functions were on their way, and for each of them, the innermost first, where the
;; interpreter goes on 8 and its registers. A whole number that no register holds as a value yet is left as it is: the last words have a bit for each of them.
(def MOST-LEFT-AT-ONCE 8)
;; Keep the function number in one halfword. Short resumes then need only two nonzero halfwords.
(def LEFT-FUNCTION 48)
(def AS-NUMBERS (* (+ 1 MOST-REGISTERS) 8))
(def LEFT-ROOM (+ AS-NUMBERS (>> MOST-REGISTERS 3)))
(def TO-NOBODY 255)          ; no register gets what the row gives
(def FIRST-OF-IT 256)      ; only the first of it
(def LEFT-ROW 9)
(room LEFT-FRAMES (* MOST-LEFT-AT-ONCE LEFT-ROOM))
(def LEFT-BITS 16384)
(room LEFT-ROWS (>> LEFT-BITS 3))
(def (left-word b) (+ LEFT-ROWS (<< (& (>> b 6) (- (>> LEFT-BITS 6) 1)) 3)))
(def (left-bit r g) (+ (>> (int r) 3) (* g 577)))
(def (left-marked r g) (let (b (left-bit r g) w (left-word b)) (store8 w 0 (| (load8 w 0) (<< 1 (& b 63))))))
;; The interpreter walks a copy of the rows.
(def (row-walked f r) (step-of f (/ (- r (fn-rows f)) ROW)))
;; A row that read beside the list of a table and got nil is noted, for code that is made of it later.
(rare (nil-in-row (pc place) (t val) (k val)) val
  (do (if (and (table? t) (int? k) (not (u< (list-index k) (load4 (list-of t) 8)))) (left-marked (pointer (int pc)) beside)) (val 0)))
(def (left-marked? r g) (let (b (left-bit r g)) (& (>> (load8 (left-word b) 0) (& b 63)) 1)))
(def (by-key op) (case op lua-index index-non-int lua-set-index set-field 0))
(rare (name-in-row (pc place) op) (left-marked (pointer (int pc)) (by-key op)))
;; So does one at whose name the interpreter has met a new field, something that is no table, or objects of many layouts.
(def (usual? site) (and (not (site-turns site)) (< (& (load1 site 20) (- NIL-MET 1)) 4)))
(def (site-before f r) (if (= (row-op (- r ROW)) O-SITE) (row-at (fn-constants f) (pool-place (- r ROW))) 0))
;; Who adds a whole number to a float once does so in other rows too: that is kept for all rows of the function at once.
(def (left-row f r g) (if (or (= g arith) (= g less)) (fn-rows f) r))
;; The next guess at a lookup is found wrong only once all before it are right. So a function whose code has cost much guesses no more there: it asks.
(def (settled-down? n g)
  ;; A non-integer key can recur at many rows. Keep the lookup from the
  ;; first time if rebuilding is expensive. On replacement, the exits
  ;; themselves say which rows need the lookup.
  (and n (case g
    index-non-int (and (= (newest n) 1) (> (entry-cost (fn-count (fn n))) SETTLE-AT))
    (index-behind index-learnt nameless set-learnt index-missed tables-equal) (> (load8 (prof n) COST-SO-FAR) (* 2 SETTLE-AT))
    0)))
;; An indexed store can extend the list, changing later bounds checks in the same loop.
(def (indexed-store? f i) (= (row-op (row-at (fn-rows f) i)) lua-set-index))
(def (list-once-ended? x) (let (e (example x)) (and (!= e NO-EXAMPLE) (call (load8 EXAMPLES 0) e) (table? (val e)) (list-says? (val e) EMPTIED))))
(def (view-shown x)
  (let (e (if (load8 EXAMPLES 0) (example x) NO-EXAMPLE))
    (if (and (!= e NO-EXAMPLE) (> e 0) (<= e LAST-OBJECT) (call (load8 EXAMPLES 0) e) (typed? (val e)) (< (load8 (val e) V-KIND) K-BIG64)) (load8 (val e) V-KIND) 0)))
(ahead (fraction-now? x)
  (if (formed x) (= (made-b x) num-val) (= (| (being x) 1) (| (of-form num-val) 1)) 1 (load8 EXAMPLES 0) (let (e (example x)) (or (= (being x) SOME-FORM) (= (being x) MIXED-FORM) (and (!= e NO-EXAMPLE) (float? (val e))))) 0))
(def (exact-float-key? x)
  (and (formed x) (= (made-b x) num-val)
       (let (y (made-a x) y (if (= (made-op y) 1) (made-a y) y))
         (and (= (made-op y) 48) (range (made-a y) (- 0 (<< 1 47)) (<< 1 47))))))
(closed (part-of v base)
  (let (x (rec root (u v) (if (= (made-op u) 1) (root (made-a u)) u)) k (lo base) end (load8 ROW-COUNT 0))
    (rec go (i (- end 1) depth 0)
      (if (< i 0) (if (= k 3) (const 0 INT) v)
        (let (r (row i) op (row-op r))
          (if (or (= op O-AGAIN) (and (= depth 0) (= op O-LOOP))) (if (= k 3) (const 0 INT) v)
            (= op O-END) (go (- i 1) (+ depth 1))
            (= op O-ELSE) (go (- i 1) (if (= depth 0) 1 depth))
            (or (= op O-IF) (= op O-LOOP)) (go (- i 1) (if (> depth 0) (- depth 1) 0))
            (and (= depth 0) (= op 9) (= (row-a r) str-part) (= (row-d r) x) (< (+ i 1) end) (= (row-op (row (+ i 1))) O-ARGS))
              (let (a (row (+ i 1))) (case k 3 (const 1 INT) 0 (row-d a) 1 (row-a a) (row-b a)))
            (go (- i 1) depth)))))))
;; The site of a name has learnt what it was left for: the next code knows it and may leave again, until all of the function has settled.
(closed (left-before? n f r g x)
  (let (site (site-before f r))
    (if (or (and (= n 0) (or (= g beside) (= g set-beyond) (= g list-beyond) (= g list-ends)) (some-row f 0 indexed-store?)) (and site (case g (nameless index-third index-fourth index-fifth) 0 1) (not (usual? site))) (settled-down? (if n n (load8 OSR-OF 0)) g)) 1
      (or (and (not (and site (= g index-learnt))) (left-marked? (left-row f r g) g)) (left-marked? (fn-rows f) g) (and (or (= g beside) (= g index-missed)) (left-marked? (row-walked f r) beside)) (and (or (= g index-non-int) (= g set-field)) (left-marked? (row-walked f r) g)) (and (= g list-ends) (list-once-ended? x) (do (left-marked r g) 1))))))
;; Nothing stands under a name: code that doesn't answer nil by itself there yet will do so. If it did, this was a rarer case, which is kept.
(def FIRST-NIL 1)
(def (left-for f r g) (let (site (if (= g nameless) (site-before f r) 0)) (if (and site (not (& (load1 site 20) NIL-MET))) FIRST-NIL (max g 0))))
;; 2: also what isn't called but opened everywhere else, since there more is known behind it: the usual ways of an operation stand before it.
(def (leaves? g) (case g beyond-loop 1 (arith arith-meta index-missed less for-first-other) 2 (int-val index-behind index-learnt index-third index-fourth index-fifth nameless set-learnt enters-other index-behind-meta set-further set-other len-other index-other beside list-ends no-index boxed-int arith-fails meta-call-2 text-number no-function set-field index-non-int fills-far set-beyond list-beyond last-whole tables-equal less-fails beyond-index js-add-str js-times-float js-mod-plain js-mod-other js-float js-number-other js-bit-sum-other view-missed view-set-missed) 1 0))
(def (row-act t) (if (or (not t) (u< (- (act-fn t) (fn (+ ROW-READERS 0))) (* (+ ROW-KINDS 1) FN))) t (row-act (load8 t 24))))
(def (run-act t) (if (or (not t) (= (act-fn t) (fn execute))) t (run-act (load8 t 24))))
(def (act-behind t) (let (e (run-act t)) (if e (row-act (load8 e 24)) 0)))
(def (called-by pc) (if (= (row-op pc) O-CALL) (row-a pc) (row-op pc)))   ; the function that a row calls
(def (gives-first? op) (case op (lua-one-0 lua-one-1 lua-one-2 lua-one-3 lua-one-4 lua-one-5 lua-one-6) 1 0))
(def (returns-in? op) (or (gives-first? op) (case op (lua-call-0 lua-call-1 lua-call-2 lua-call-3 lua-call-4 lua-call-5 lua-call-6) 1 0)))
(def (behind-row pc) (+ pc (* ROW (row-width pc))))
(closed (leavable? t k)
  (or (not t)
    (let (pc (value-of t 0) f (bound-to t))
      (and (< k MOST-LEFT-AT-ONCE) (known pc) (steps-of f) (or (= k 0) (returns-in? (called-by (pointer (lo pc))))) (leavable? (act-behind t) (+ k 1))))))
;; Masks belong to the rows throughout this specialization, even when mix retries a loop.
(def (set-words f) (>> (+ (fn-registers f) 63) 6))
(def (live-at f i) (nth (live-masks f) (* i (set-words f))))
(closed (live-masks f)
  (rec go (p (load8 LEAVER 8))
    (if (not p)
      (let (p (own (+ 16 (* 8 (* (set-words f) (fn-count f))))) masks (+ p 16) mark (load8 OWN-AT 0))
        (store8 p 0 f) (store8 p 8 (load8 LEAVER 8)) (store8 LEAVER 8 p)
        (read-later f 0 (int masks)) (store8 OWN-AT 0 mark) masks)
      (= (load8 p 0) f) (+ p 16)
      (go (load8 p 8)))))
;; For a loop's first guesses (slots-in-rounds, mix/mix.qc): 1 if nobody reads register i at the head of the loop at PC before it is written, 2 if it counts the rounds,
;; 3 if it stays and its fields are read there, or the layout word if all those rows have met only tables with that one.
(def (in-rounds f pc i)
  (if (>= i (fn-registers f)) 0
    (not (in-set (live-at f (+ (row-number f pc) 1)) i)) 1
    (rec go (r (+ pc ROW) end (row-at (fn-rows f) (row-place pc)) how 0)
      (if (>= r end) how
        (let (op (row-op r))
          (if (and (writes op) (= (row-d r) i)) (if (= op lua-for-next) 2 0)
            (go (+ r (* ROW (row-width r))) end
              (if (and (= (row-a r) i) (case op (lua-index lua-index-at lua-index-inherited lua-set-index lua-set-at) 1 0))
                (let (w (only-met (site-before f r))) (if (or (= how 0) (= how w)) w 3))
                how))))))))
;; The word of the one layout with its slots inside that a site has met, or 3.
(def (only-met site) (let (w (if (and site (usual? site)) (met-there site 8) 0)) (if (or (<= w 255) (& w OUTSIDE)) 3 w)))
(closed (left-at t k g)
  (if (not t) k
    (let (pc (pointer (lo (value-of t 0))) f (bound-to t) at (value-of t 1) next (if k (behind-row pc) (= g beyond-loop) (+ (row-at (fn-rows f) (row-place pc)) ROW) (= (row-op pc) 5) (+ pc ROW) (= (row-op (- pc ROW)) O-SITE) (- pc ROW) pc) i (/ (- next (fn-rows f)) ROW) d (if k (row-d pc) TO-NOBODY) out (int (+ LEFT-FRAMES (* k LEFT-ROOM)))
          live (live-at f i))
      (rec each (w 0) (if (< w (set-words f)) (do (rec go (bits (& (load8 (nth live w) 0) (if (= (>> d 6) w) (^ (<< 1 (& d 63)) -1) -1)) numbers 0)
        (if bits
          (let (r (+ (<< w 6) (ctz bits)) v (make-load 39 at (<< r 3)) number (unwritten? v))
            (put-last (+ out 8 (<< r 3)) (if number (made-a v) v))
            (go (& bits (- bits 1)) (| numbers (<< number (& r 63)))))
          (if numbers (put-last (+ out AS-NUMBERS (<< w 3)) (int-const numbers))))) (each (+ w 1)))))
      (put-last out (int-const (| (<< (origin (number-of-fn f)) LEFT-FUNCTION) (<< i LEFT-ROW) d (if (and k (gives-first? (called-by pc))) FIRST-OF-IT 0))))
      (left-at (act-behind t) (+ k 1) g))))
;; T calls `arith` with its last two parameters. Known to be numbers they are of two kinds, always.
(def (mixed-here? t u g) (let (n (fn-params (act-fn t))) (and (known-num? (value-of t (- n 1))) (known-num? (value-of t (- n 2))) (do (if u (left-marked (fn-rows (bound-to u)) g)) 1))))
(def (str-here? t) (or (= (& (being (value-of t 0)) 255) K-STR) (= (& (being (value-of t 1)) 255) K-STR)))
;; The values at hand say that this operation goes its rarer way here each time: a name whose table has no layout that is known, a method of a text, an operator that a table defines.
(def (kind-shown x) (let (k (& (being x) 255)) (if k k (known x) (if (and (object-word? (val (lo x))) (call (load8 EXAMPLES 0) (lo x))) (load1 (pointer (lo x)) 0) 0) (kind-at-hand x))))
(def (layout-told? x) (let (l (recall (base-of x) (+ (added-of x) 8) 19)) (and l (known (- l 1)))))
;; A name that is asked at row R was never read there: its site has met nothing, so nobody has come this far.
(def (never-met? f r)
  (let (c (- r ROW))
    (and (= (row-op r) lua-index) (= (row-op c) O-CONST) (= (row-d c) (row-b r))
         (or (not (has-place? f c))
             (let (k (row-at (fn-constants f) (pool-place c))) (and (str? (loadv k 0)) (= (load8 k 8) NOTHING-MET) (= (load8 k 24) NOTHING-MET) (not (load8 k 32)) (not (load1 k 20))))))))
(def (shown-here? t g f r)
  (if JS 0
    (let (x (value-of t 0) y (value-of t 1))
      (case g index-non-int (and (= (kind-shown y) K-STR) (not (never-met? f r))) set-field (and (= (kind-shown y) K-STR) (not (layout-told? x))) index-other (= (kind-shown x) K-STR)
        (arith-meta meta-call-2) (or (= (kind-shown y) K-TABLE) (= (kind-shown (value-of t 2)) K-TABLE)) 0))))
(closed (leave-way t g asked)
  (let (u (row-act t) ce (compiling-entry t) n (if ce (origin (number-of-fn ce)) 0))
    (if (or (not (or (< g 0) (>= (leaves? g) (max asked 1)))) (and (= g int-val) (= (act-fn t) (fn in-fractions))) (and (or (= g arith) (= g less)) (mixed-here? t u g)) (and (= g js-add-str) (str-here? t)) (and (= g js-mod-plain) (or (fraction-now? (value-of t 0)) (fraction-now? (value-of t 1)))) (not u) (shown-here? t g (bound-to u) (pointer (lo (value-of u 0)))) (not (leavable? u 0)) (and (!= g beyond-loop) (left-before? n (bound-to u) (pointer (lo (value-of u 0))) (max g 0) (value-of t 0)))) 0
      (if asked 1 (let (work (load8 WORK 0) many (left-at u 0 g) d (fresh-register VAL 7) args (space 16))
        (store8 args 0 (written-as (int-const (- many 1)) INT)) (store8 args 8 (written-as (int-const (| (<< (left-for (bound-to u) (pointer (lo (value-of u 0))) g) 40) (if n (| n (<< (newest n) 16)) 0))) INT))
        (put 9 d leave-code 2) (put-args args 2)
        (store8 WORK 0 work)
        d)))))
;; The object that the usual way of row R didn't serve is the same in all rows that do this to register A: none of them leaves for it once more. Nor does one that reads or sets
;; a name in the same table, or under the same key.
(closed (same-left f r g i)
  (if (< i (fn-count f))
    (let (q (row-at (fn-rows f) i) op (row-op q) same-table (= (row-a q) (row-a r)))
      (do (if (and (= op (row-op r)) same-table) (left-marked q g))
          (if (and (= (by-key (row-op r)) g) (by-key op) (or same-table (= (row-b q) (row-b r)))) (left-marked q (by-key op)))
          (same-left f r g (+ i (row-width q)))))))
;; BY: the function, which code of it has left, and for which operation. Many calls of it may still go on in code that was replaced since: they say nothing against the newest.
(def (left-note f r by)
  (let (n (& by 65535)) (if (= (>> by 40) beyond-loop) 0 (or (= n 0) (compiled? n)) (left-counted f r n (>> by 40) (and n (= (& (>> by 16) 0xffffff) (newest n)))))))
(room OUTMOST-LEFT 8)
(def (left-outmost) (>> (load8 (+ LEFT-FRAMES (* (load8 OUTMOST-LEFT 0) LEFT-ROOM)) 0) LEFT-FUNCTION))
;; The code of a loop in function N was left. When the newest was left too often, all for N goes.
(def (loops-left n)
  (rec go (at OSR-KEPT worn -1)
    (let (k (load8 at 0))
      (if k
        (if (u< (- (load8 k 16) (int (fn-rows (fn n)))) (* ROW (fn-count (fn n))))
          (if (if (< worn 0) (worn-out? (+ k (+ 16 OSR-SIZE))) worn) (do (store8 at 0 (load8 k 0)) (go at 1)))
          (go k worn))))))
(apart (left-counted f r n g counts)
  (if (= (row-op (- r ROW)) 5) (left-marked (- r ROW) g))
  ;; A name's site and the row that asks it are one step.
  (if (= g FIRST-NIL) (nil-met! (row-at (fn-constants f) (pool-place r)))
    (do (let (r (if (= (row-op r) O-SITE) (+ r ROW) r)) (do (left-marked (left-row f r g) g) (same-left f r g 0)))
        (let (cn (if n n (left-outmost)))
          (if (and cn (or (not n) counts) (not (= g index-behind))
                   (or (> (load8 (prof cn) COST-SO-FAR) SETTLE-AT)
                       (and n (!= g index-missed) (>= (newest n) 2))))
            (left-marked (fn-rows f) g)))))
  (if (= n 0) (loops-left (left-outmost))
    (and counts (affords? n 8) (!= (fn-code (fn n)) (code-of lua-enter)) (!= (fn-code (fn n)) (code-of lua-walk))) (compile-live n (pointer (load8 LEFT-AT 0)))))
;; The function around it stands below on the stack, and all of them are there before the first goes on, and before a large number becomes an object: that
;; may move all others.
(def (left-of from) (fn (>> (load8 from 0) LEFT-FUNCTION)))
(def (each-number from at what)
  (rec each (w 0) (if (< w (set-words (left-of from))) (do (rec go (bits (load8 (nth from w) AS-NUMBERS))
    (if bits (let (r (+ (<< w 6) (ctz bits))) (store8 (nth at r) 0 (call what (load8 (nth from (+ r 1)) 0))) (go (& bits (- bits 1)))))) (each (+ w 1))))))
(closed (nothing-yet n) (- n n))
(closed (number-left n) (int (int-val n)))
(def (numbers-left k at)
  (let (from (+ LEFT-FRAMES (* k LEFT-ROOM)))
    (each-number from at number-left)
    (clear-bytes (+ from 8) (<< (fn-registers (left-of from)) 3))
    (clear-bytes (+ from AS-NUMBERS) (<< (set-words (left-of from)) 3))
    (if (< k (load8 OUTMOST-LEFT 0)) (let (next (+ from LEFT-ROOM)) (numbers-left (+ k 1) (- at (<< (fn-registers (left-of next)) 3)))))))
(apart (left-on k at n) val
  (let (from (+ LEFT-FRAMES (* k LEFT-ROOM)) info (load8 from 0) body (left-of from) size (<< (fn-registers body) 3) r (row-at (fn-rows body) (& (>> info LEFT-ROW) 0xffffffff)))
    (copy at (+ from 8) size)
    (each-number from at nothing-yet)
    (top-at (+ at size))
    (if k (let (v (left-on (- k 1) (+ at size) n)) (store8 (+ at (<< (& info TO-NOBODY) 3)) 0 (if (& info FIRST-OF-IT) (lua-first v) v))))
    (if (not k) (do (numbers-left 0 at) (left-note body r n)))
    (let (step (step-of body (/ (- r (fn-rows body)) ROW)) v (first-step step at body))
      (if (!= v GONE-ON) (val v) (walk-later)))))
(room LEFT-AT 8)           ; where the registers of the outmost begin
;; What the interpreter goes round from there is work that the code was made for: it counts to what makes new code pay.
(apart (left-walk many from) val
  (do (store8 OUTMOST-LEFT 0 many) (store8 LEFT-AT 0 (int (vals)))
    (let (was (load8 FUEL 0) v (left-on many (vals) from) n (& from 65535) ran (& (- (load8 FUEL 0) was) (- LOOP-FUEL 1)))
      (do (if (and ran n (= (& (>> from 16) 0xffffff) (newest n))) (scored! n ran)) v))))
