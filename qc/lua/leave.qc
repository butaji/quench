;; LEAVING. What an operation does when its values aren't the usual ones isn't in the code made while the program runs: there the interpreter goes on, in the
;; innermost function from the row of that operation, then in each one around it from behind its call. So ways never meet again and no fact is lost.
;; A row where that has happened once keeps this one rare call when it is compiled again. In all other rare cases it is still left.
;; Where code made while the program runs is left: how many functions were on their way, and for each of them, the innermost first, where the
;; interpreter goes on 8 and its registers.
(def MOST-LEFT-AT-ONCE 8)
(def LEFT-ROOM (* 64 8))
(room LEFT-FRAMES (* MOST-LEFT-AT-ONCE LEFT-ROOM))
(def LEFT-BITS 4096)
(room LEFT-ROWS (>> LEFT-BITS 3))
(def (left-bit r g) (+ (>> r 3) (* g 67)))
(def (left-word b) (+ LEFT-ROWS (<< (& (>> b 6) (- (>> LEFT-BITS 6) 1)) 3)))
(def (left-marked r g) (let (b (left-bit r g) w (left-word b)) (store8 w 0 (| (load8 w 0) (<< 1 (& b 63))))))
;; So does one at whose name the interpreter has met a new field, something that is no table, or objects of many layouts.
(def (usual? site) (< (& (load1 site 20) (- NIL-MET 1)) 4))
(def (site-before f r) (if (= (row-op (- r ROW)) O-SITE) (row-at (fn-constants f) (pool-place (- r ROW))) 0))
(closed (left-before? f r g)
  (let (site (site-before f r) b (left-bit r g))
    (if (and site (= g nameless)) (& (load1 site 20) NIL-BEHIND)
      (and site (not (usual? site))) 1
      (& (>> (load8 (left-word b) 0) (& b 63)) 1))))
(def (leaves? g) (case g (index-behind index-learnt nameless set-learnt enters-other index-behind-meta set-further len-other index-other beside list-grows grows-or-asks list-ends index-missed no-index boxed-int arith-fails meta-call-2 text-number no-function set-field index-non-int) 1 0))
(def (row-act t) (if (or (not t) (= (act-fn t) (fn run-row))) t (row-act (load8 t 24))))
(def (run-act t) (if (or (not t) (= (act-fn t) (fn execute))) t (run-act (load8 t 24))))
(def (act-behind t) (let (e (run-act t)) (if e (row-act (load8 e 24)) 0)))
(def (called-by pc) (if (= (row-op pc) O-CALL) (row-a pc) (row-op pc)))   ; the function that a row calls
(def (gives-first? op) (case op (lua-one-0 lua-one-1 lua-one-2 lua-one-3 lua-one-4 lua-one-5 lua-one-6) 1 0))
(def (returns-in? op) (or (gives-first? op) (case op (lua-call-0 lua-call-1 lua-call-2 lua-call-3 lua-call-4 lua-call-5 lua-call-6) 1 0)))
(def (behind-row pc) (+ pc (* ROW (row-width pc))))
(closed (leavable? t k)
  (or (not t)
    (let (pc (value-of t 0) f (bound-to t))
      (and (< k MOST-LEFT-AT-ONCE) (known pc) (steps-of f) (< (fn-registers f) 63) (or (= k 0) (returns-in? (called-by (lo pc)))) (leavable? (act-behind t) (+ k 1))))))
(closed (left-at t k)
  (if (not t) k
    (let (pc (lo (value-of t 0)) f (bound-to t) at (value-of t 3) next (if k (behind-row pc) (= (row-op pc) 5) (+ pc ROW) (= (row-op (- pc ROW)) O-SITE) (- pc ROW) pc) i (/ (- next (fn-rows f)) ROW) d (if k (row-d pc) 63) out (+ LEFT-FRAMES (* k LEFT-ROOM))
          live (& (live-mask-at f i) (^ (<< 1 d) -1)))
      (rec go (r 0) (if (< r (fn-registers f)) (do (if (& (>> live r) 1) (make-store 23 (int-const (+ out 8 (<< r 3))) 0 (make-load 39 at (<< r 3)))) (go (+ r 1)))))
      (make-store 23 (int-const out) 0 (int-const (| (<< (origin (/ (- f (functions)) FN)) 40) (<< i 8) d (if (and k (gives-first? (called-by pc))) 64 0))))
      (left-at (act-behind t) (+ k 1)))))
(closed (leave-way t g asked)
  (let (u (row-act t))
    (if (or (not (or (< g 0) (leaves? g))) (not u) (not (leavable? u 0)) (left-before? (bound-to u) (lo (value-of u 0)) (max g 0))) 0
      (if asked 1 (let (work (load8 WORK 0) many (left-at u 0) d (fresh-register VAL) args (space 16))
        (store8 args 0 (written-as (int-const (- many 1)) INT)) (store8 args 8 (written-as (int-const (let (n (load8 LIVE-FN 0)) (| (<< (max g 0) 40) (if n (| n (<< (newest n) 16)) 0)))) INT))
        (put 9 d leave-code 2) (put-args args 2)
        (store8 WORK 0 work)
        d)))))
;; BY: the function, which code of it has left, and for which operation. Many calls of it may still go on in code that was replaced since: they say nothing against the newest.
(def (left-note f r by)
  (let (n (& by 65535)) (if (or (= n 0) (compiled? n)) (left-counted f r n (>> by 40) (= (& (>> by 16) 0xffffff) (newest n))))))
(closed (left-counted f r n g counts)
  (if (= (row-op (- r ROW)) 5) (left-marked (- r ROW) 0))
  ;; A name's site and the row that asks it are one step.
  (if (and (= g nameless) (= (row-op r) O-SITE)) (nil-met! (row-at (fn-constants f) (pool-place r)))
    (left-marked (if (= (row-op r) O-SITE) (+ r ROW) r) g))
  (if (= n 0) (if (worn-out? OSR-LEFT) (store8 OSR-KEPT 0 0))
    (and counts (worn-out? (+ (prof n) 1)) (!= (fn-code (fn n)) (code-of lua-enter)) (!= (fn-code (fn n)) (code-of lua-walk))) (compile-live n)))
;; The function around it stands below on the stack, and all of them are there before the first goes on.
(closed (left-on k at n) val
  (let (from (+ LEFT-FRAMES (* k LEFT-ROOM)) info (load8 from 0) body (fn (>> info 40)) size (<< (fn-registers body) 3) r (row-at (fn-rows body) (& (>> info 8) 0xffffffff)))
    (copy at (+ from 8) size)
    (clear-bytes (+ from 8) size)
    (if k (let (v (left-on (- k 1) (+ at size) n)) (store8 (+ at (<< (& info 63) 3)) 0 (if (& info 64) (lua-first v) v))))
    (top-at (+ at size))
    (if (not k) (left-note body r n))
    (let (step (+ (steps-of body) (* (- (step-at body (/ (- r (fn-rows body)) ROW)) 1) ROW)) v (call (row-op step) step at body))
      (if (!= v GONE-ON) (val v) (walk-later)))))
(closed (left-walk many from) val (left-on many (vals) from))
