; laws.qc: the algebra laws as properties over generated Blocks (gen.qc). Each (law-* n) checks n
; cases from the current seed and gives nil, or the first counterexample as text.

(define DEPTH 3)

(define (seq2 a b) (list "seq" a b))
(define (counterexample law a b) (.. law (.. ": " (.. (sexp a) (.. " / " (sexp b))))))

(define (check-cases n law gen-pool)
  (let ((bad nil) (i 1))
    (while (and (not bad) (<= i n))
      (let ((a (gen-block DEPTH gen-pool 0)) (b (gen-block DEPTH gen-pool 0)))
        (if (not ((global-get law) a b)) (set! bad (counterexample law a b))))
      (set! i (+ i 1)))
    bad))

; L1: cost is a monoid homomorphism from Seq to (+, 0).
(define (l1 a b)
  (and (= (cata COST (seq2 a b) nil) (+ (cata COST a nil) (cata COST b nil)))
       (= (cata COST (list "seq") nil) 0)))
(define (law-l1 n) (check-cases n "l1" WHOLE-CALLS))

; L2: the printer is a functor: the text of (seq a b) is made of a's and b's, and reads back as
; the Block.
(define (l2 a b)
  (let ((pa (cata PP a nil)) (pb (cata PP b nil)))
    (and (= (cata PP (seq2 a b) nil) (.. "(seq " (.. pa (.. " " (.. pb ")")))))
         (= pa (sexp a))
         (= (sexp (get (qc-read pa) 1)) pa))))
(define (law-l2 n) (check-cases n "l2" WHOLE-CALLS))

; ---- L3, L4: facts ----

; Registers 1..STATIC-REGS are static (their values fixed), the rest dynamic.
(define STATIC-REGS 3)

(define (vary regs)
  (let ((t (fact-copy regs)) (i (+ STATIC-REGS 1)))
    (while (<= i REGS)
      (put! t i (+ (get t i) 1))
      (set! i (+ i 1)))
    t))

(define (division regs other)
  (let ((t (table)) (i 1))
    (while (<= i REGS)
      (put! t i (| (fact-of (get regs i) (> i STATIC-REGS)) (fact-of (get other i) (> i STATIC-REGS))))
      (set! i (+ i 1)))
    t))

; L3 (Galois soundness): every value a run reaches is in the concretization of its fact, and a
; static fact's value is the same whatever the dynamic registers hold.
(define (l3 a b)
  (let ((r1 (gen-regs)))
    (let ((r2 (vary r1)) (facts (division r1 (vary r1))))
      (let ((f (fact-fixpoint! a facts nil)) (v1 (cata EVAL a r1)) (v2 (cata EVAL a r2)))
        (and (fact-has? f v1) (fact-has? f v2) (registers-sound? facts r1 r2))))))

(define (registers-sound? facts r1 r2)
  (let ((ok #t) (i 1))
    (while (and ok (<= i REGS))
      (set! ok (and (fact-has? (get facts i) (get r1 i)) (fact-has? (get facts i) (get r2 i))
                    (or (= (fact-bt (get facts i)) DYNAMIC) (= (get r1 i) (get r2 i)))))
      (set! i (+ i 1)))
    ok))
(define (law-l3 n) (check-cases n "l3" WHOLE))

; L4: facts only move down the information order: each round's file is above the last.
(define (l4 a b)
  (let ((r1 (gen-regs)) (trace (table)))
    (fact-fixpoint! (seq2 a b) (division r1 (vary r1)) trace)
    (let ((ok #t) (i 2))
      (while (and ok (<= i (len trace)))
        (set! ok (above? (get trace (- i 1)) (get trace i)))
        (set! i (+ i 1)))
      ok)))

(define (above? old new)
  (let ((ok #t) (i 1))
    (while (and ok (<= i REGS))
      (set! ok (= (| (get old i) (get new i)) (get new i)))
      (set! i (+ i 1)))
    ok))
(define (law-l4 n) (check-cases n "l4" WHOLE))

; ---- L6: monoidal commutation ----

; A footprint is sound: a run changes no register outside the Block's writes.
(define (writes-sound? a)
  (let ((r1 (gen-regs)))
    (let ((r0 (fact-copy r1)) (w (fp-writes (cata FOOTPRINT a nil))) (ok #t) (i 1))
      (cata EVAL a r1)
      (while (and ok (<= i REGS))
        (set! ok (or (= (get r0 i) (get r1 i)) (not (= (& w (reg-bit i)) 0))))
        (set! i (+ i 1)))
      ok)))

; Blocks with disjoint footprints commute: (seq a b) and (seq b a) leave the same registers. The
; result counts the disjoint pairs checked, or is the counterexample.
(define (law-l6 n)
  (let ((bad nil) (disjoint 0) (i 1))
    (while (and (not bad) (<= i n))
      (let ((a (gen-block DEPTH LEFT 0)) (b (gen-block DEPTH (if (= (rng 2) 0) RIGHT LEFT) 0)))
        (if (not (and (writes-sound? a) (writes-sound? b))) (set! bad (counterexample "l6 writes" a b)))
        (if (and (not bad) (fp-disjoint? (cata FOOTPRINT a nil) (cata FOOTPRINT b nil)))
            (do (set! disjoint (+ disjoint 1))
                (if (not (commute? a b)) (set! bad (counterexample "l6" a b))))))
      (set! i (+ i 1)))
    (or bad disjoint)))

(define (commute? a b)
  (let ((r1 (gen-regs)))
    (let ((r2 (fact-copy r1)))
      (cata EVAL (seq2 a b) r1)
      (cata EVAL (seq2 b a) r2)
      (same-regs? r1 r2))))

(define (same-regs? r1 r2)
  (let ((ok #t) (i 1))
    (while (and ok (<= i REGS))
      (set! ok (= (get r1 i) (get r2 i)))
      (set! i (+ i 1)))
    ok))

; ---- hylo ----

; Seeds are integers: n < 2 a leaf, else a seq of n - 1 and n - 2 (the Fibonacci tree).
(define (fib-shape n) (if (< n 2) "prim" "seq"))
(define (fib-arity n) 2)
(define (fib-kid n i) (- n i))
(define (fib-leaf n) (list "prim" "move" (list "r" 1) (list "i" n)))
(define FIB (record-of '("shape" "fib-shape" "arity" "fib-arity" "kid" "fib-kid" "leaf" "fib-leaf")))
(define (fib-int-leaf n) n)
(define FIB-SIZE (record-of '("shape" "fib-shape" "arity" "fib-arity" "kid" "fib-kid" "leaf" "fib-int-leaf")))
(define (size-leaf leaf ctx) 1)
(define SIZE (record-of '("prim" "size-leaf" "seq-unit" "cost-unit" "seq-cat" "cost-add")))
