; state-laws.qc: the laws of state = memo { f(events) } over generated inputs and memos (gen.qc's
; generator). Each (law-m* n seed) gives nil or a counterexample's text. The seed is an argument and
; each law threads it as a value: a made (payload seed) pair, as gen.qc's generator does.

(define INPUTS 6)
(define MEMOS 8)
(define REPLAY-EVERY 50)

; fold-range: step (i st) for i from lo to hi, threading the state st.
(define (fold-range lo hi step st) (if (> lo hi) st (fold-range (+ lo 1) hi step (step lo st))))

; draw: a state (payload seed) advanced by one draw of n, its payload becoming f(payload, draw).
(define (draw st n f)
  (let ((g (rng (seed st) n)))
    (made (f (val st) (val g)) (seed g))))

; A memo's reader over its read frame: each cell it reads is recorded there.
(define (read-in frame) (fn (x) (read! frame x)))

(define (sum-of cells ix reader)
  (fold-range 1 (len ix) (fn (i s) (+ s (reader (get cells (get ix i))))) 0))

; A subset of the inputs: each drawn in with even odds.
(define (subset seed0)
  (fold-range 1 INPUTS
              (fn (i st) (draw st 2 (fn (s v) (if (= v 0) (conj s i) s))))
              (made (list) seed0)))

; A network: INPUTS inputs, MEMOS first-level memos (each the sum of a random subset of inputs),
; and one memo over pairs of them, with each memo's direct function beside it. Its value is a
; made (net seed): the network record and the seed after it.
(define (network seed0)
  (let ((xs (fold-range 1 INPUTS (fn (i st) (draw st IMM-RANGE (fn (t v) (assoc t i (input v)))))
                        (made (table) seed0))))
    (let ((built (fold-range 1 MEMOS (fn (i st) (network-memo (val st) i st))
                             (made (record-of (list "xs" (val xs) "ms" (table) "direct" (table) "deps" (table)))
                                   (seed xs)))))
      (made (top-net (val built) (list 1 2 3)) (seed built)))))

; Memo i of the network: over a fresh subset of the inputs.
(define (network-memo net i st)
  (let ((drawn (subset (seed st))) (xs (get net "xs")))
    (let ((ix (val drawn)))
      (made (record-of (list "xs" xs
                             "ms" (assoc (get net "ms") i (memo (fn (r) (sum-of xs ix (read-in r)))))
                             "direct" (assoc (get net "direct") i (fn () (sum-of xs ix peek)))
                             "deps" (assoc (get net "deps") i ix)))
            (seed drawn)))))

; The top memo: over the first three memos.
(define (top-net net top)
  (let ((ms (get net "ms")) (direct (get net "direct")) (deps (get net "deps")) (k (+ MEMOS 1)))
    (record-of (list "xs" (get net "xs")
                     "ms" (assoc ms k (memo (fn (r) (sum-of ms top (read-in r)))))
                     "direct" (assoc direct k (fn () (sum-of direct top (fn (f) (f)))))
                     "deps" (assoc deps k (union-of deps top))))))

(define (union-of deps top)
  (fold-range 1 (len top)
              (fn (i u) (let ((d (get deps (get top i))))
                          (fold-range 1 (len d) (fn (j v) (conj v (get d j))) u)))
              (list)))

(define (has? t v) (fold-range 1 (len t) (fn (i hit) (or hit (= (get t i) v))) #f))

; Reads every memo of net, bringing each up to date.
(define (read-all net) (fold-range 1 (len (get net "ms")) (fn (i u) (peek (get (get net "ms") i))) nil))

(define (counts net)
  (fold-range 1 (len (get net "ms")) (fn (i c) (conj c (recomputes (get (get net "ms") i)))) (list)))

; M2, transparency: after one random write, a random memo reads what its function computes. The
; state is (bad seed): bad keeps the first counterexample.
(define (m2-step net st)
  (let ((a (rng (seed st) INPUTS)))
    (let ((b (rng (seed a) IMM-RANGE)))
      (write! (get (get net "xs") (+ (val a) 1)) (val b))
      (let ((c (rng (seed b) (+ MEMOS 1))))
        (made (or (val st) (m2-check net (+ (val c) 1))) (seed c))))))

(define (m2-check net k)
  (if (= (peek (get (get net "ms") k)) ((get (get net "direct") k))) nil (.. "m2: memo " k)))

(define (law-m2 n seed0)
  (let ((built (network seed0)))
    (let ((net (val built)))
      (val (fold-range 1 n (fn (i st) (m2-step net st)) (made nil (seed built)))))))

; M3, minimality and coalescing: `writes` writes to one input, then a read of every memo
; recomputes exactly the memos that read it, each once. Minimality is stable facts' law: here
; the budget never demotes (a demoted fact trades it for no re-specialization).
(define (minimal? net j before after)
  (fold-range 1 (len before)
              (fn (k bad)
                (let ((got (- (get after k) (get before k)))
                      (want (if (has? (get (get net "deps") k) j) 1 0)))
                  (or bad (if (= got want) nil
                              (.. "m3: memo " (.. k (.. " recomputed " (.. got (.. " times for input " j)))))))))
              nil))

(define (write-draws net j writes st)
  (fold-range 1 writes
              (fn (w s) (let ((g (rng (seed s) IMM-RANGE)))
                          (write! (get (get net "xs") j) (val g))
                          (made nil (seed g))))
              st))

; One round: a random input is written `writes` times, then every memo is read. The state is
; (bad seed): bad keeps the first counterexample.
(define (m3-round net writes st)
  (let ((g (rng (seed st) INPUTS)))
    (let ((j (+ (val g) 1)) (before (counts net)))
      (let ((drawn (write-draws net j writes (made nil (seed g)))))
        (read-all net)
        (made (or (val st) (minimal? net j before (counts net))) (seed drawn))))))

(define (law-m3 n writes seed0)
  (let ((built (network seed0)))
    (let ((net (val built)))
      ; The budget row is a heap cell (as state.qc's cells are): heap-set lifts its limit past the run.
      (do (heap-set (get BUDGETS "demote-strikes") "limit" (+ (* n writes) 1))
          (read-all net)
          (val (fold-range 1 n (fn (i st) (m3-round net writes st)) (made nil (seed built))))))))

; ---- M1: replay ----

(define (sum-init ctx) 0)
(define (sum-step acc e) (+ acc (get e 3)))

; M1: a defstate's running value is the fold of its whole log, checked every REPLAY-EVERY emits
; (a replay is a fold of the whole log) and after the last.
(define (m1-step s n i st)
  (let ((g (rng (seed st) IMM-RANGE)))
    (do (emit! s (event "add" (val g) 0))
        (made (or (val st)
                  (if (and (or (= (% i REPLAY-EVERY) 0) (= i n)) (not (= (peek s) (replay s))))
                      (.. "m1: after " i)
                      nil))
              (seed g)))))

(define (law-m1 n seed0)
  (let ((s (defstate "sum-init" "sum-step")))
    (val (fold-range 1 n (fn (i st) (m1-step s n i st)) (made nil seed0)))))

; ---- a shape is a memo of the fold over field-add events ----
;
; The test model of tables' hidden classes: an object is a defstate over its field-add events,
; its value the shape the transitions reach from ROOT; transitions are shared, so two objects
; with one history have one shape. A field's slot is a memo over the object's shape: it is
; recomputed only when that object gains a field.

(define (shape keys slots) (record-of (list "keys" keys "next" (table) "slots" slots)))
(define ROOT (shape (list) (table)))
(define (root-shape ctx) ROOT)

; The shape after field k: the transition is memoized in the shape's "next" table (a hash-cons
; of shapes), so two objects that reach k from one shape share the child.
(define (shape-add sh e)
  (let ((k (get e 3)))
    (or (get (get sh "next") k)
        (let ((keys (conj (get sh "keys") k)))
          (let ((child (shape keys (fold-range 1 (len keys) (fn (j t) (assoc t (get keys j) j)) (table)))))
            (heap-set (get sh "next") k child)
            child)))))

(define (new-object) (defstate "root-shape" "shape-add"))
(define (add-field! o k) (emit! o (event "field-add" k 0)))
(define (slot-memo o k) (memo (fn (r) (get (get (read! r o) "slots") k))))

(define (law-shape)
  (let ((a (new-object)) (b (new-object)))
    (add-field! a "x") (add-field! a "y") (add-field! b "x")
    (let ((ay (slot-memo a "y")) (bx (slot-memo b "x")))
      (peek ay) (peek bx)
      (add-field! b "y")
      (let ((same (= (peek a) (peek b))) (n-ay (recomputes ay)))
        (peek ay) (peek bx)
        (cond ((not same) "shape: one history, two shapes")
              ((not (= (peek a) (replay a))) "shape: not the fold of its log")
              ((not (= (peek ay) 2)) "shape: y is not slot 2")
              ((not (= (recomputes ay) n-ay)) "shape: a's memo recomputed for b's field")
              ((not (= (recomputes bx) 2)) "shape: b's memo not recomputed once")
              (else nil))))))

; ---- demotion ----

; A memo over an input written before every read: exact throughout; the registrations it made.
(define (law-demote n)
  (let ((c (input 0)))
    (let ((m (memo (fn (r) (* 2 (read! r c))))))
      (or (fold-range 1 n
                      (fn (i bad) (do (write! c i)
                                      (or bad (if (= (peek m) (* 2 i)) nil (.. "demote: wrong at " i)))))
                      nil)
          (registrations c)))))

; A child can become volatile on the very read performed by its parent: the child misses, reads a
; demoted input, and therefore returns without a stable value. The parent must observe that
; post-read volatility instead of caching a dependency on the child's old value.
(define (law-nested-demotion)
  (let ((c (input 1)))
    (let ((child (memo (fn (r) (* 2 (read! r c))))))
      (let ((parent (memo (fn (r) (+ 1 (read! r child))))))
        (fold-range 1 (budget-limit "demote-strikes")
                    (fn (i _) (do (peek parent) (write! c i))) nil)
        (peek parent)
        (write! c 7)
        (if (= (peek parent) 15) nil "nested-demotion: parent cached a volatile child")))))
