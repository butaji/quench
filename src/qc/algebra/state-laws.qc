;; legacy: mutates
; state-laws.qc: the laws of state = memo { f(events) } over generated inputs and memos (gen.qc's
; generator). Each (law-m* n) gives nil or a counterexample's text.

; The reactive runtime is the edge (state.qc): its laws drive it with a seed held in a cell.
(define RNG-STATE (list 1))
(define (rng-seed! s) (put! RNG-STATE 1 s))
(define (rnd n) (let ((g (rng (get RNG-STATE 1) n))) (put! RNG-STATE 1 (seed g)) (val g)))

(define INPUTS 6)
(define MEMOS 8)

; A network: INPUTS inputs, MEMOS first-level memos (each the sum of a random subset of inputs),
; and one memo over pairs of them, with each memo's direct function beside it.
(define (subset)
  (let ((s (list)) (i 1))
    (while (<= i INPUTS)
      (if (= (rnd 2) 0) (put! s (+ (len s) 1) i))
      (set! i (+ i 1)))
    s))

; A memo's reader over its read frame: each cell it reads is recorded there.
(define (read-in frame) (fn (x) (read! frame x)))

(define (sum-of cells ix reader)
  (let ((s 0) (i 1))
    (while (<= i (len ix))
      (set! s (+ s (reader (get cells (get ix i)))))
      (set! i (+ i 1)))
    s))

(define (network)
  (let ((xs (list)) (ms (list)) (direct (list)) (deps (list)) (i 1))
    (while (<= i INPUTS) (put! xs i (input (rnd IMM-RANGE))) (set! i (+ i 1)))
    (set! i 1)
    (while (<= i MEMOS)
      (let ((ix (subset)))
        (put! ms i (memo (fn (r) (sum-of xs ix (read-in r)))))
        (put! direct i (fn () (sum-of xs ix peek)))
        (put! deps i ix))
      (set! i (+ i 1)))
    (let ((top (list 1 2 3)))
      (put! ms (+ MEMOS 1) (memo (fn (r) (sum-of ms top (read-in r)))))
      (put! direct (+ MEMOS 1) (fn () (sum-of direct top (fn (f) (f)))))
      (put! deps (+ MEMOS 1) (union-of deps top)))
    (record-of (list "xs" xs "ms" ms "direct" direct "deps" deps))))

(define (union-of deps top)
  (let ((u (list)) (i 1))
    (while (<= i (len top))
      (let ((d (get deps (get top i))) (j 1))
        (while (<= j (len d)) (put! u (+ (len u) 1) (get d j)) (set! j (+ j 1))))
      (set! i (+ i 1)))
    u))

(define (has? t v)
  (let ((hit #f) (i 1))
    (while (<= i (len t)) (if (= (get t i) v) (set! hit #t)) (set! i (+ i 1)))
    hit))

; M2, transparency: after random writes, every memo reads what its function computes.
(define (law-m2 n)
  (let ((net (network)) (bad nil) (i 1))
    (while (and (not bad) (<= i n))
      (write! (get (get net "xs") (+ (rnd INPUTS) 1)) (rnd IMM-RANGE))
      (let ((k (+ (rnd (+ MEMOS 1)) 1)))
        (if (not (= (peek (get (get net "ms") k)) ((get (get net "direct") k))))
            (set! bad (.. "m2: memo " k))))
      (set! i (+ i 1)))
    bad))

(define (read-all net)
  (let ((i 1))
    (while (<= i (len (get net "ms"))) (peek (get (get net "ms") i)) (set! i (+ i 1)))))

(define (counts net)
  (let ((c (list)) (i 1))
    (while (<= i (len (get net "ms"))) (put! c i (recomputes (get (get net "ms") i))) (set! i (+ i 1)))
    c))

; M3, minimality and coalescing: `writes` writes to one input, then a read of every memo
; recomputes exactly the memos that read it, each once. Minimality is stable facts' law: here
; the budget never demotes (a demoted fact trades it for no re-specialization).
(define (law-m3 n writes)
  (put! (get BUDGETS "demote-strikes") "limit" (+ (* n writes) 1))
  (let ((net (network)) (bad nil) (i 1))
    (read-all net)
    (while (and (not bad) (<= i n))
      (let ((j (+ (rnd INPUTS) 1)) (before (counts net)) (w 1))
        (while (<= w writes) (write! (get (get net "xs") j) (rnd IMM-RANGE)) (set! w (+ w 1)))
        (read-all net)
        (set! bad (minimal? net j before (counts net))))
      (set! i (+ i 1)))
    bad))

(define (minimal? net j before after)
  (let ((bad nil) (k 1))
    (while (and (not bad) (<= k (len before)))
      (let ((want (if (has? (get (get net "deps") k) j) 1 0)))
        (if (not (= (- (get after k) (get before k)) want))
            (set! bad (.. "m3: memo " (.. k (.. " recomputed " (.. (- (get after k) (get before k)) (.. " times for input " j))))))))
      (set! k (+ k 1)))
    bad))

; ---- M1: replay ----

(define (sum-init ctx) 0)
(define (sum-step acc e) (+ acc (get e 3)))

; M1: a defstate's running value is the fold of its whole log, checked every REPLAY-EVERY emits
; (a replay is a fold of the whole log) and after the last.
(define REPLAY-EVERY 50)
(define (law-m1 n)
  (let ((s (defstate "sum-init" "sum-step")) (bad nil) (i 1))
    (while (and (not bad) (<= i n))
      (emit! s (event "add" (rnd IMM-RANGE) 0))
      (if (and (or (= (% i REPLAY-EVERY) 0) (= i n)) (not (= (peek s) (replay s)))) (set! bad (.. "m1: after " i)))
      (set! i (+ i 1)))
    bad))

; ---- a shape is a memo of the fold over field-add events ----
;
; The test model of tables' hidden classes: an object is a defstate over its field-add events,
; its value the shape the transitions reach from ROOT; transitions are shared, so two objects
; with one history have one shape. A field's slot is a memo over the object's shape: it is
; recomputed only when that object gains a field.

(define (shape keys) (record-of (list "keys" keys "next" (table) "slots" (table))))
(define ROOT (shape (list)))
(define (root-shape ctx) ROOT)

(define (shape-add sh e)
  (let ((k (get e 3)))
    (or (get (get sh "next") k)
        (let ((keys (list)) (i 1))
          (while (<= i (len (get sh "keys"))) (put! keys i (get (get sh "keys") i)) (set! i (+ i 1)))
          (put! keys i k)
          (let ((child (shape keys)) (j 1))
            (while (<= j i) (put! (get child "slots") (get keys j) j) (set! j (+ j 1)))
            (put! (get sh "next") k child)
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
  (let ((c (input 0)) (bad nil) (i 1))
    (let ((m (memo (fn (r) (* 2 (read! r c))))))
      (while (and (not bad) (<= i n))
        (write! c i)
        (if (not (= (peek m) (* 2 i))) (set! bad (.. "demote: wrong at " i)))
        (set! i (+ i 1))))
    (or bad (registrations c))))
