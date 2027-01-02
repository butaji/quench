;; WHAT A PROGRAM ASKS OF THE COLLECTOR: that a table doesn't keep its keys or values alive (`__mode`), and that a function is called for what dies (`__gc`).
;; Both are settled before a collection, by a walk of their own that marks what is alive (rt/slide.qc) and moves nothing: it takes what is dead out of the weak
;; tables and the dead objects with a finalizer over to those that are due. Then all that is left is held by somebody, and the collection needs to know nothing
;; of this. Only a program that has one of the two names (ASKED) pays for the walk.
;; R-ASKED leads to one block: a root of its own for each would cost every program something at each collection.
(def A-MODE 8) (def A-GC 16)     ; the two names
(def A-KEPT 24) (def A-DUE 32)   ; lists in tables: who has a finalizer, as they came, and whose is due
(def (gc-word n) val (loadv (loadv ROOTS R-ASKED) n))
(def (gc-word! n (v val)) (store8 (loadv ROOTS R-ASKED) n v))
(given DUE 32)        ; is one due? is one being called? what was made last, as a number: it holds nothing; does the program end?
(room WEAK 24)       ; where the list of weak tables and their modes begins, it grows down, its end; and where the objects to be looked at begin
(def WEAK-KEYS 1) (def WEAK-VALUES 2)
(def GONE-KEY (- AT-HAND 3))     ; stands for a dead key: no word of a program, so nobody finds it, and the next map leaves it out
(def (asks-collector?) (and (block-on B-WEAK) (!= (loadv ROOTS R-ASKED) 0)))
(def (weak-mode (m val))
  (let (l (layout-of m) s (rec go (i (keys-count l)) (if (or (= i 0) (= (gc-word A-MODE) 0)) (val 0) (let (k (at (keys-of l) (- i 1))) (and (str? k) (= (load8 k BYTES) (load8 (gc-word A-MODE) BYTES)))) (nth-slot m (- i 1)) (go (- i 1)))))   ; `field-get` may make an object
    (if (not (str? s)) 0 (rec go (i 0 mode 0) (if (= i (str-len s)) mode (go (+ i 1) (| mode (case (str-byte s i) 'k' WEAK-KEYS 'v' WEAK-VALUES 0))))))))
;; A word that leads to what is dead by now. A text or a number is its value, and that doesn't die, but nobody else may hold the object.
(def (unheld? (v val) from size) (and (u< (- (int v) from) size) (not (alive? (- (int v) from)))))
(def (died? (v val) from size) (and (unheld? v from size) (case (raw-kind v) (K-STR K-INT) 0 1)))
;; Code may count on what the slots of a shared layout hold, so only a map of the table's own loses some (`collector-told` gives it one).
(def (open-slots? (l val)) (and (own? l) (= (load8 l 72) -1) (= (load8 l 88) 0)))

;; Table Q is weak: what holds it goes on the list, and only what it does hold is alive for now.
(closed (weak-met q from size)
  (let (t (val q) m (meta-of t) mode (if (= m 0) 0 (weak-mode m)))
    (if (= mode 0) 0
      (let (l (layout-of t) open (open-slots? l) list (- (load8 WEAK 0) 16))
        (do
          (store8 WEAK 0 list) (store8 list 0 q) (store8 list 8 mode)
          (if (= (inside t) INSIDE) (value-met 0 (+ q 24) from size) (value-met 0 (+ (int l) 80) from size))
          (rec go (i 0)
            (if (< i (keys-count l))
              (do (if (not open) (value-met 0 (slot-at t (+ i 1)) from size))
                  (if (= mode WEAK-VALUES) (value-met 0 (+ (int (keys-of l)) 8 (* 8 i)) from size))
                  (go (+ i 1)))))
          1)))))
;; What to do with the entries of a weak table. LET-LIVE: a key that is alive keeps its value. Gives 1 if that was news.
(def (place-at (b val) i) (+ (int b) (<< i 3) 8))
(def LET-LIVE 0) (def LET-GO 1)
(def (entry-lost (k val) (v val) mode from size)
  (or (and (& mode WEAK-VALUES) (died? v from size)) (and (& mode WEAK-KEYS) (died? k from size))))
(closed (entries-met (t val) mode what from size)
  (let (l (layout-of t) open (open-slots? l) list (list-of t) n (listed t))
    (rec go (i 0 news 0)
      (if (< i n)
          (let (v (at list (+ i 1)))
            (if (= what LET-LIVE) (go (+ i 1) (| news (value-kept (place-at list (+ i 1)) v mode from size)))
              (and (!= v 0) (entry-lost (val 0) v mode from size)) (do (at-set list (+ i 1) (val 0)) (if (= i (- (load4 list 8) 1)) (list-ends list i)) (go (+ i 1) 0))
              (go (+ i 1) 0)))
          (and open (< (- i n) (keys-count l)))
          (let (p (- i n) k (at (keys-of l) p) v (nth-slot t p))
            (if (= what LET-LIVE) (go (+ i 1) (| news (if (died? k from size) 0 (value-kept (slot-at t (+ p 1)) v mode from size))))
              (do (if (and (!= v 0) (entry-lost k v mode from size)) (nth-slot-set t p (val 0)))
                  (if (and (unheld? k from size) (= (nth-slot t p) 0)) (at-set (keys-of l) p (val GONE-KEY)))
                  (go (+ i 1) 0))))
          news))))
(def (value-kept at (v val) mode from size)
  (if (and (not (& mode WEAK-VALUES)) (unheld? v from size)) (do (value-met 0 at from size) 1) 0))
(closed (weak-tables what from size)
  (rec go (p (load8 WEAK 0) news 0) (if (< p (load8 WEAK 8)) (go (+ p 16) (| news (entries-met (val (load8 p 0)) (load8 p 8) what from size))) news)))
;; A coroutine that waits is needed as long as somebody has its object.
(closed (threads-met from size)
  (rec go (c (if (block-on B-THREADS) (load8 THREADS 0) 0) news 0)
    (if (not c) news
      (let (state (load8 c T-STATE))
        (if (or (= state 0) (load8 c T-SEEN) (and (or (= state SUSPENDED) (= state FAILED)) (unheld? (loadv c T-OBJECT) from size))) (go (load8 c T-NEXT) news)
          (do (store8 c T-SEEN 1) (tagged-all-met 0 (+ c T-OBJECT) (+ c T-FUNCTION 8) from size)
              (if (!= c (load8 THREAD 0)) (tagged-all-met 0 (load8 c T-BOTTOM) (load8 c T-TOP) from size))
              (go (load8 c T-NEXT) 1)))))))
(def (threads-unseen) (rec go (c (if (block-on B-THREADS) (load8 THREADS 0) 0)) (if c (do (store8 c T-SEEN 0) (go (load8 c T-NEXT))))))
;; Until nothing more turns out to be alive.
(closed (weak-walk q h from size) (if (and (long-table? h) (weak-met q from size)) 0 (object-met 0 q h from size)))
(closed (all-met from size) (do (drained weak-walk from size) (if (| (| (threads-met from size) (weak-tables LET-LIVE from size)) (if (any-afar?) (afar-met from size) 0)) (all-met from size))))
;; Those of KEPT that are dead are due, and alive until their function has been called. `finalizer-kept` has made room for them.
(closed (dead-due (kept val) from size)
  (let (list (list-of kept) n (load4 list 8) due (list-of (gc-word A-DUE)))
    (rec go (i 1 j 1)
      (if (> i n) (store4 list 8 (- j 1))
        (let (v (at list i) dead (unheld? v from size))
          (do (at-set list i (val 0))
              (if dead (let (m (load4 due 8)) (do (store8 DUE 0 1) (list-end-in due m v) (value-met 0 (place-at due (+ m 1)) from size))) (at-set list j v))
              (go (+ i 1) (+ j (not dead)))))))))
;; Who is alive is put aside and looked at from there, not by a walk over the whole heap: between its parts may lie a large gap.
(closed (weakened)
  (let (from (load8 HEAP 16) size (if (region?) (load8 HEAP 24) (- (max (load8 HEAP 0) (load8 HEAP 64)) from)) lines (* 16 (+ (>> size 9) 1)) bytes (+ lines (* 2 size)) at (map-room bytes) kept (if (asks-collector?) (load8 (loadv ROOTS R-ASKED) A-KEPT) 0))   ; as a number: as a value it would be held from here
    (do
      (store8 SLIDE 0 from) (store8 SLIDE 8 size) (store8 SLIDE 16 at) (store8 SLIDE 24 size) (store8 SLIDE 32 (+ at lines)) (store8 SLIDE 48 (+ at lines))
      (store8 WEAK 0 (+ at bytes)) (store8 WEAK 8 (+ at bytes)) (gc-word! A-KEPT (val 0))
      (roots-met 0 weak-walk from size)
      (all-met from size)
      (if kept (do (weak-tables LET-GO from size) (dead-due (val kept) from size) (all-met from size)))
      (weak-tables LET-GO from size) (threads-unseen)
      (gc-word! A-KEPT (val kept)) (sys 11 at bytes))))

;; A new name of the program may be one of the two; gives 1 if it is the one of finalizers. From now on each metatable is looked at whenever a table gets it (`meta-changes`): none counts as harmless.
(rare (collector-named (k val))
  (let (root (if (reads-as? k "__gc") A-GC (reads-as? k "__mode") A-MODE 0) new (and root (= (loadv ROOTS R-ASKED) 0)))
    (do (if new (store8 ROOTS R-ASKED (word-block K-VALS 4)))
        (if root (gc-word! root k))
        (if new (do
        (harm-possible (load8 HEAP 56) (load8 HEAP 64)) (harm-possible (load8 HEAP 72) (load8 HEAP 80)) (harm-possible (load8 HEAP 96) (load8 HEAP 0))))
        (= root A-GC))))
(def (reads-as? (k val) t) (let (n (load8 t 0)) (and (= (str-len k) n) (rec go (i 0) (or (= i n) (and (= (str-byte k i) (load1 (+ t 8 i) 0)) (go (+ i 1))))))))
(closed (harm-possible p end)
  (if (< p end)
    (do (let (t (val p))
          (if (and (= (raw-kind t) K-TABLE) (not (compact? t)))
            (if (= (list-of t) (loadv ROOTS R-HARMLESS-ARRAY)) (store8 t 16 (loadv ROOTS R-EMPTY-ARRAY))
              (list-says? t HARMLESS) (store4 (list-of t) 12 (& (load4 (list-of t) 12) (^ HARMLESS -1))))))
        (harm-possible (+ p (size-of (val p))) end))))
;; Table T gets metatable M.
(rare (collector-told (t val) (m val))
  (do (if (and (weak-mode m) (not (open-slots? (layout-of t)))) (own-layout t))
      (if (and (!= (gc-word A-GC) 0) (!= (field-get m (gc-word A-GC)) 0)) (finalizer-kept t))))
(def (gc-list n) val (do (if (= (gc-word n) 0) (let (t (new-table)) (gc-word! n t))) (gc-word n)))
(rare (finalizer-kept (t val))
  (let (kept (gc-list A-KEPT) due (gc-list A-DUE) n (count-of kept))
    (if (and (!= (meta-of t) 0) (rec go (i n) (and i (or (= (at (list-of kept) i) t) (go (- i 1)))))) 0
      (let (need (+ n 1 (count-of due)) list (list-of due))
        (do (if (< (room-in-list list) need) (list-set due (block-grown K-ARRAY due list (+ 1 (* 2 need)))))
            (kept-from t) (list-push kept t) 0)))))
